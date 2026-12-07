#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

# Ensure JAVA_HOME and ANDROID_HOME / build-tools are exported for i-slint-backend-android-activity's build.rs
if [ -n "${JAVA_HOME:-}" ]; then
    export JAVA_HOME
    export PATH="$JAVA_HOME/bin:$PATH"
fi

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
[ -d "$SDK" ] || SDK="$HOME/Library/Android/sdk"
export ANDROID_HOME="$SDK"
export ANDROID_SDK_ROOT="$SDK"

NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
    NDK=$(find "$SDK/ndk" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | sort -V | tail -n1 || true)
fi
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
    echo "Android NDK not found. Set ANDROID_NDK_HOME." >&2
    exit 1
fi
export ANDROID_NDK_HOME="$NDK"
export ANDROID_NDK_ROOT="$NDK"

BT="$SDK/build-tools/34.0.0"
if [ ! -d "$BT" ]; then
    BT=$(find "$SDK/build-tools" -maxdepth 1 -mindepth 1 -type d 2>/dev/null | sort -V | tail -n1 || true)
fi
JAR="$SDK/platforms/android-34/android.jar"
[ -f "$JAR" ] || JAR=$(find "$SDK/platforms" -name "android.jar" 2>/dev/null | sort -V | tail -n1 || true)

SLINT_JAR="$SDK/platforms/android-35/android.jar"
[ -f "$SLINT_JAR" ] || SLINT_JAR="$JAR"

for f in "$BT/aapt2" "$BT/d8" "$JAR"; do
    [ -e "$f" ] || { echo "Missing $f — install Android SDK build-tools and android-34." >&2; exit 1; }
done

export ANDROID_JAR="$SLINT_JAR"
export ANDROID_PLATFORM="$(basename "$(dirname "$SLINT_JAR")")"
if [ -f "$BT/lib/d8.jar" ]; then
    export ANDROID_D8_JAR="$BT/lib/d8.jar"
fi
export PATH="$BT:$SDK/platform-tools:$PATH"

echo "Build env: ANDROID_HOME=$ANDROID_HOME ANDROID_JAR=$ANDROID_JAR ANDROID_PLATFORM=$ANDROID_PLATFORM JAVA_HOME=${JAVA_HOME:-}"

rm -rf build && mkdir -p build/apk/lib build/gen build/classes build/dex

# Build native Rust + Slint UI for 64-bit & 32-bit ARM Android TV devices (Slint 1.19 + Skia requires API 26+)
cargo ndk --platform 26 -t arm64-v8a -t armeabi-v7a -o build/apk/lib build --release

# Bundle libc++_shared.so alongside libferrodeck.so when dynamically linked
LLVM_BIN=$(find "$NDK/toolchains/llvm/prebuilt" -maxdepth 2 -type d -name bin 2>/dev/null | head -n1 || true)
READELF="${LLVM_BIN:+$LLVM_BIN/llvm-readelf}"
SYSROOT_LIB=$(find "$NDK/toolchains/llvm/prebuilt" -path '*/sysroot/usr/lib' -type d 2>/dev/null | head -n1 || true)
if [ -n "$READELF" ] && [ -x "$READELF" ] && [ -n "$SYSROOT_LIB" ]; then
    for abi in arm64-v8a armeabi-v7a; do
        so="build/apk/lib/$abi/libferrodeck.so"
        [ -f "$so" ] || continue
        if "$READELF" -d "$so" | grep -q 'libc++_shared.so'; then
            case "$abi" in
                arm64-v8a)   triple=aarch64-linux-android ;;
                armeabi-v7a) triple=arm-linux-androideabi ;;
            esac
            if [ ! -f "build/apk/lib/$abi/libc++_shared.so" ] && [ -f "$SYSROOT_LIB/$triple/libc++_shared.so" ]; then
                cp "$SYSROOT_LIB/$triple/libc++_shared.so" "build/apk/lib/$abi/libc++_shared.so"
            fi
        fi
    done
fi

# Compile & link Android resources + assets (no Gradle)
"$BT/aapt2" compile --dir res -o build/res.zip
"$BT/aapt2" link -o build/linked.apk -I "$JAR" --manifest AndroidManifest.xml \
    -A assets --java build/gen --min-sdk-version 26 --target-sdk-version 34 \
    --version-code "${VERSION_CODE:-23}" --version-name "${VERSION_NAME:-2.3.0}" build/res.zip

find res -type f -name 'provider_*' | while read -r f; do
    base="$(basename "$f")"
    echo "drawable/${base%.*}#no_collapse"
done > build/aapt2_keep.cfg

"$BT/aapt2" optimize -o build/unsigned.apk \
    --collapse-resource-names --shorten-resource-paths \
    --resources-config-path build/aapt2_keep.cfg build/linked.apk

# Compile Java host classes & R.java -> classes.dex
javac -encoding UTF-8 --release 11 -classpath "$JAR" \
    -d build/classes $(find java build/gen -name '*.java')
"$BT/d8" --release --min-api 26 --lib "$JAR" --output build/dex $(find build/classes -name '*.class')

cp build/dex/classes.dex build/apk/classes.dex
(cd build/apk && zip -q -r ../unsigned.apk classes.dex lib)

"$BT/zipalign" -p -f 4 build/unsigned.apk build/aligned.apk

if [ -n "${RELEASE_KEYSTORE:-}" ]; then
    [ -n "${RELEASE_KEYSTORE_PASS:-}" ] || { echo "Set RELEASE_KEYSTORE_PASS for $RELEASE_KEYSTORE" >&2; exit 1; }
    "$BT/apksigner" sign --ks "$RELEASE_KEYSTORE" --ks-pass env:RELEASE_KEYSTORE_PASS \
        --ks-key-alias "${RELEASE_KEY_ALIAS:-ferrodeck}" --out build/ferrodeck.apk build/aligned.apk
else
    KS=debug.keystore
    if [ ! -f "$KS" ]; then
        keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias debug \
            -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=FerroDeck debug" >/dev/null
    fi
    "$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android \
        --out build/ferrodeck.apk build/aligned.apk
fi

echo "Built build/ferrodeck.apk"
