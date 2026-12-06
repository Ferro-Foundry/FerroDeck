# FerroDeck

A fast, GPU-accelerated Apple tvOS-inspired Android TV & Jio STB launcher built with **Rust + Slint** (OpenGL ES) and pure Android SDK Java bridges (zero Gradle).

## Key Highlights
- **Zero-Lag GPU Slint UI**: Migrated from software `tiny-skia` to Slint (`backend-android-activity-06`) with pre-blurred Liquid Glass textures, GPU-composited spring animations, and ~0.0% idle CPU usage.
- **Full tvOS-Launcher v2.3.0 Parity**:
  - **Night Scenes & Classic Modes**: 5 depth-layered scenes (Night, Golden Hour, Waterline, Fog, Rainforest Dawn) with foreground depth cutouts behind the Duo / Rounded / Tall glass clock (`Dynamic / Left / Center / Right` alignment), plus Classic 6-col grid gradients, custom wallpapers, Folder Shuffle, and Reddit Wallpapers.
  - **Multi-Row Resizable Liquid Glass Dock**: 1–3 configurable dock rows, 50%–150% scaling, Other Apps 5-col grid, Hidden Apps, custom app icons & bundled app artwork.
  - **11-Widget Home Dashboard**: Prayer Times, Live Football, Latest Releases, 5-Day Apple Weather (`Open-Meteo` / `MET Norway` / `wttr.in`), Live Cricket, Live News RSS, Top Movies & Series, Now in Cinemas (+ trailer playback), Shared Notes, Calendar (Android + `.ics`), and Memory Cleanup.
  - **Universal Search & Continue Watching**: JustWatch + Stremio/Cinemeta + Nuvio/Stremio cloud watch queues + app search + speech dictation.
  - **Fixed Voice Assistant**: Explicit `RecognitionService` discovery via `<queries>`, Activity context binding, automatic `RecognizerIntent` `VoiceCaptureActivity` fallback for stripped Jio STB firmwares, Bluetooth SCO mic warmup, and Neural TTS + DuckDuckGo/Wikipedia/Math Q&A.
  - **iOS-Style Inline Control Center**: Toggle, scan, pair, and connect Wi-Fi networks (including inline password entry) and Bluetooth audio/peripherals plus adjust Media Audio directly inside Control Center instead of jumping out to System Settings.
  - **Power Tools**: Recent Apps Switcher, TV Inputs Picker, Multi-User Profiles (*Who's Watching?*), 5-Step Setup Wizard, 2-Pane Home Settings (11 categories), Multi-tap Button Mapper (`1x / 2x / 3x` + Home & Volume Hold Fixes), Pure-Java Local ADB & Android 11–14 ADB WiFi auto-pair, `CleanYourTv` debloater, Presentation signage server (port 8080), AirPlayGuard, Caffeine Mode, GitHub `AppUpdater`, and 19 languages with RTL support.

## Building
Builds automatically via `.github/workflows/build.yml` (Ubuntu + Rust + NDK r27 + Slint + `aapt2` + `d8`), producing `build/ferrodeck.apk`:

```bash
./build.sh
```
