//! Pure-Rust loopback ADB client (`127.0.0.1:5555`) with persistent RSA-2048 auth.
//!
//! Replaces `LocalAdb.java` (104 KB) and `AdbWifi.java` (85 KB) with a lean blocking
//! TCP client using zero Tokio runtime bloat.

#![allow(dead_code)]

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand_core::OsRng;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};
use sha1::Sha1;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_ADB_PORT: u16 = 5555;
const CMD_CNXN: u32 = 0x4e58_4e43;
const CMD_AUTH: u32 = 0x4854_5541;
const CMD_OPEN: u32 = 0x4e45_504f;
const CMD_OKAY: u32 = 0x5941_4b4f;
const CMD_WRTE: u32 = 0x4554_5257;
const CMD_CLSE: u32 = 0x4553_4c43;

const A_VERSION: u32 = 0x0100_0000;
const MAX_PAYLOAD: u32 = 4096 * 4;
const AUTH_TOKEN: u32 = 1;
const AUTH_SIGNATURE: u32 = 2;
const AUTH_RSAPUBLICKEY: u32 = 3;

const ADB_KEY_BYTES: usize = 2048 / 8;

/// Persistent ADB RSA-2048 keypair stored inside the app's private files directory.
pub struct AdbKeyPair {
    priv_key: RsaPrivateKey,
    pub_android: String,
}

impl AdbKeyPair {
    pub fn load_or_generate(dir: &Path) -> Result<Self, String> {
        let key_path: PathBuf = dir.join("adbkey.pem");
        let priv_key = if key_path.is_file() {
            let pem = fs::read_to_string(&key_path)
                .map_err(|e| format!("read adbkey.pem: {e}"))?;
            RsaPrivateKey::from_pkcs8_pem(&pem)
                .map_err(|e| format!("parse adbkey.pem: {e}"))?
        } else {
            let _ = fs::create_dir_all(dir);
            let k = RsaPrivateKey::new(&mut OsRng, 2048)
                .map_err(|e| format!("generate RSA-2048 key: {e}"))?;
            let pem = k
                .to_pkcs8_pem(LineEnding::LF)
                .map_err(|e| format!("encode PKCS8 PEM: {e}"))?;
            let _ = fs::write(&key_path, pem.as_bytes());
            k
        };

        let pub_key = RsaPublicKey::from(&priv_key);
        let pub_android = encode_android_pubkey(&pub_key)?;
        Ok(Self { priv_key, pub_android })
    }

    fn sign_token(&self, token: &[u8]) -> Result<Vec<u8>, String> {
        // Android ADB protocol expects PKCS#1 v1.5 SHA-1 DigestInfo over the raw 20-byte token.
        let scheme = Pkcs1v15Sign::new::<Sha1>();
        self.priv_key
            .sign(scheme, token)
            .map_err(|e| format!("RSA sign failed: {e}"))
    }
}

/// Encode an RSA-2048 public key into Android's `RSAPublicKey` base64 wire format.
fn encode_android_pubkey(pub_key: &RsaPublicKey) -> Result<String, String> {
    let n_bytes = pub_key.n().to_bytes_le();
    if n_bytes.len() > ADB_KEY_BYTES {
        return Err("RSA modulus exceeds 2048 bits".into());
    }
    let mut n = [0u8; ADB_KEY_BYTES];
    n[..n_bytes.len()].copy_from_slice(&n_bytes);

    let n0 = u32::from_le_bytes([n[0], n[1], n[2], n[3]]);
    let n0inv = (0u32).wrapping_sub(mod_inv_u32(n0));

    // Compute rr = (2^(2048))^2 mod n using schoolbook big-int modulo (zero extra crates).
    let rr = compute_rr_2048(&n);

    let e_bytes = pub_key.e().to_bytes_le();
    let e_u32 = {
        let mut tmp = [0u8; 4];
        let copy = e_bytes.len().min(4);
        tmp[..copy].copy_from_slice(&e_bytes[..copy]);
        u32::from_le_bytes(tmp)
    };

    // struct RSAPublicKey { int len; uint32_t n0inv; uint32_t n[64]; uint32_t rr[64]; uint32_t e; }
    let mut buf = Vec::with_capacity(4 + 4 + ADB_KEY_BYTES + ADB_KEY_BYTES + 4);
    buf.extend_from_slice(&((ADB_KEY_BYTES / 4) as u32).to_le_bytes());
    buf.extend_from_slice(&n0inv.to_le_bytes());
    buf.extend_from_slice(&n);
    buf.extend_from_slice(&rr);
    buf.extend_from_slice(&e_u32.to_le_bytes());

    Ok(format!("{} ferrodeck@android-tv\0", B64.encode(&buf)))
}

fn mod_inv_u32(a: u32) -> u32 {
    // Newton-Raphson modular inverse mod 2^32 (valid for odd `a`, which RSA modulus always is).
    let mut x = a;
    for _ in 0..5 {
        x = x.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(x)));
    }
    x
}

fn compute_rr_2048(modulus_le: &[u8; ADB_KEY_BYTES]) -> [u8; ADB_KEY_BYTES] {
    // 2^4096 mod n via 4096 doublings and conditional subtraction (fast: <1ms even on Cortex-A53).
    let mut val = [0u8; ADB_KEY_BYTES];
    val[0] = 1;
    for _ in 0..(ADB_KEY_BYTES * 8 * 2) {
        let mut carry = 0u16;
        for b in val.iter_mut() {
            let v = ((*b as u16) << 1) | carry;
            *b = v as u8;
            carry = v >> 8;
        }
        if carry != 0 || cmp_le(&val, modulus_le) != std::cmp::Ordering::Less {
            let mut borrow = 0i16;
            for i in 0..ADB_KEY_BYTES {
                let d = (val[i] as i16) - (modulus_le[i] as i16) - borrow;
                if d < 0 {
                    val[i] = (d + 256) as u8;
                    borrow = 1;
                } else {
                    val[i] = d as u8;
                    borrow = 0;
                }
            }
        }
    }
    val
}

fn cmp_le(a: &[u8; ADB_KEY_BYTES], b: &[u8; ADB_KEY_BYTES]) -> std::cmp::Ordering {
    for i in (0..ADB_KEY_BYTES).rev() {
        match a[i].cmp(&b[i]) {
            std::cmp::Ordering::Equal => continue,
            ord => return ord,
        }
    }
    std::cmp::Ordering::Equal
}

#[derive(Clone, Debug)]
struct AdbPacket {
    cmd: u32,
    arg0: u32,
    arg1: u32,
    payload: Vec<u8>,
}

fn packet_checksum(payload: &[u8]) -> u32 {
    payload.iter().fold(0u32, |acc, &b| acc.wrapping_add(b as u32))
}

fn write_packet(stream: &mut TcpStream, cmd: u32, arg0: u32, arg1: u32, payload: &[u8]) -> Result<(), String> {
    let mut hdr = [0u8; 24];
    hdr[0..4].copy_from_slice(&cmd.to_le_bytes());
    hdr[4..8].copy_from_slice(&arg0.to_le_bytes());
    hdr[8..12].copy_from_slice(&arg1.to_le_bytes());
    hdr[12..16].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    hdr[16..20].copy_from_slice(&packet_checksum(payload).to_le_bytes());
    hdr[20..24].copy_from_slice(&(!cmd).to_le_bytes());
    stream.write_all(&hdr).map_err(|e| format!("adb write hdr: {e}"))?;
    if !payload.is_empty() {
        stream.write_all(payload).map_err(|e| format!("adb write payload: {e}"))?;
    }
    stream.flush().map_err(|e| format!("adb flush: {e}"))
}

fn read_packet(stream: &mut TcpStream) -> Result<AdbPacket, String> {
    let mut hdr = [0u8; 24];
    stream.read_exact(&mut hdr).map_err(|e| format!("adb read hdr: {e}"))?;
    let cmd = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let arg0 = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
    let arg1 = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    let len = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]) as usize;
    let magic = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
    if magic != !cmd {
        return Err("adb invalid packet magic".into());
    }
    if len > 2 * 1024 * 1024 {
        return Err("adb packet too large".into());
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        stream.read_exact(&mut payload).map_err(|e| format!("adb read payload: {e}"))?;
    }
    Ok(AdbPacket { cmd, arg0, arg1, payload })
}

/// Pure-Rust ADB status summary for Settings UI.
#[derive(Clone, Debug, Default)]
pub struct AdbStatus {
    pub connected: bool,
    pub port: u16,
    pub label: String,
    pub last_error: String,
}

/// Check if loopback ADB TCP port `127.0.0.1:5555` is reachable.
pub fn probe_port(port: u16) -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    TcpStream::connect_timeout(&addr, Duration::from_millis(450)).is_ok()
}

/// Connect, authenticate using the persistent RSA-2048 keypair, and run a shell command.
pub fn exec_shell(files_dir: &Path, port: u16, cmd: &str) -> Result<String, String> {
    let keys = AdbKeyPair::load_or_generate(files_dir)?;
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1200))
        .map_err(|e| format!("ADB {port} unreachable: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));

    // 1. Handshake
    write_packet(&mut stream, CMD_CNXN, A_VERSION, MAX_PAYLOAD, b"host::ferrodeck\0")?;

    let mut sent_pubkey = false;
    loop {
        let pkt = read_packet(&mut stream)?;
        match pkt.cmd {
            CMD_CNXN => break,
            CMD_AUTH if pkt.arg0 == AUTH_TOKEN => {
                if !sent_pubkey {
                    let sig = keys.sign_token(&pkt.payload)?;
                    write_packet(&mut stream, CMD_AUTH, AUTH_SIGNATURE, 0, &sig)?;
                    sent_pubkey = true;
                } else {
                    write_packet(
                        &mut stream,
                        CMD_AUTH,
                        AUTH_RSAPUBLICKEY,
                        0,
                        keys.pub_android.as_bytes(),
                    )?;
                }
            }
            other => return Err(format!("Unexpected ADB handshake cmd: 0x{other:08x}")),
        }
    }

    // 2. Open shell stream
    let local_id = 1u32;
    let open_payload = format!("shell:{cmd}\0");
    write_packet(&mut stream, CMD_OPEN, local_id, 0, open_payload.as_bytes())?;

    let mut remote_id = 0u32;
    let mut out = Vec::new();
    let mut chunks = 0usize;
    loop {
        let pkt = read_packet(&mut stream)?;
        match pkt.cmd {
            CMD_OKAY => {
                remote_id = pkt.arg0;
            }
            CMD_WRTE => {
                remote_id = pkt.arg0;
                out.extend_from_slice(&pkt.payload);
                write_packet(&mut stream, CMD_OKAY, local_id, remote_id, &[])?;
                chunks += 1;
                if chunks > 512 || out.len() > 256 * 1024 {
                    break;
                }
            }
            CMD_CLSE => {
                let _ = write_packet(&mut stream, CMD_CLSE, local_id, remote_id, &[]);
                break;
            }
            _ => continue,
        }
    }
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

pub fn grant_launcher_permissions(files_dir: &Path, pkg: &str) -> Result<String, String> {
    let cmds = [
        format!("pm grant {pkg} android.permission.WRITE_SECURE_SETTINGS"),
        format!("pm grant {pkg} android.permission.PACKAGE_USAGE_STATS"),
        format!("pm grant {pkg} android.permission.DUMP"),
        format!("settings put secure enabled_accessibility_services {pkg}/{pkg}.PowerService"),
        "settings put secure accessibility_enabled 1".to_string(),
        format!("cmd notification allow_listener {pkg}/{pkg}.MediaWatchService"),
    ];
    let mut ok_count = 0usize;
    let mut last_err = String::new();
    for c in &cmds {
        match exec_shell(files_dir, DEFAULT_ADB_PORT, c) {
            Ok(_) => ok_count += 1,
            Err(e) => last_err = e,
        }
    }
    if ok_count == 0 {
        Err(if last_err.is_empty() { "ADB unavailable".into() } else { last_err })
    } else {
        Ok(format!("Granted {ok_count}/{} permissions via Local ADB", cmds.len()))
    }
}

pub fn set_default_home(files_dir: &Path, pkg: &str) -> Result<String, String> {
    exec_shell(
        files_dir,
        DEFAULT_ADB_PORT,
        &format!("cmd package set-home-activity {pkg}/{pkg}.MainActivity"),
    )
    .map(|_| "FerroDeck set as default Home launcher".into())
}

pub fn force_stop(files_dir: &Path, pkg: &str) -> Result<(), String> {
    exec_shell(files_dir, DEFAULT_ADB_PORT, &format!("am force-stop {pkg}")).map(|_| ())
}

pub fn disable_package(files_dir: &Path, pkg: &str) -> Result<String, String> {
    exec_shell(files_dir, DEFAULT_ADB_PORT, &format!("pm disable-user --user 0 {pkg}"))
}

pub fn enable_package(files_dir: &Path, pkg: &str) -> Result<String, String> {
    exec_shell(files_dir, DEFAULT_ADB_PORT, &format!("pm enable {pkg}"))
}

pub fn uninstall_package_user0(files_dir: &Path, pkg: &str) -> Result<String, String> {
    exec_shell(files_dir, DEFAULT_ADB_PORT, &format!("pm uninstall -k --user 0 {pkg}"))
}

pub fn status(port: u16) -> AdbStatus {
    let ok = probe_port(port);
    AdbStatus {
        connected: ok,
        port,
        label: if ok {
            format!("Connected (:{port})")
        } else {
            "Not connected".into()
        },
        last_error: String::new(),
    }
}
