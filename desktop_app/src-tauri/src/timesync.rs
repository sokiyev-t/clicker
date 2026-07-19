use serde::Serialize;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// Public NTP servers, tried in order. Pure UDP SNTP works identically on
// macOS, Windows and Linux, so this whole module is cross-platform with no
// per-OS code.
const NTP_SERVERS: &[&str] = &[
    "time.google.com",
    "pool.ntp.org",
    "time.cloudflare.com",
    "time.windows.com",
];
// Seconds between the NTP epoch (1900-01-01) and the Unix epoch (1970-01-01).
const NTP_UNIX_OFFSET_SECS: i64 = 2_208_988_800;

/// Shared, atomically-updated estimate of how far the local clock is from true
/// (NTP) time. `offset_ms` is the number of milliseconds to ADD to the local
/// clock to get true time. Refreshed by a background thread and on demand.
#[derive(Default)]
pub struct TimeSync {
    pub offset_ms: AtomicI64,
    pub rtt_ms: AtomicI64,
    pub have: AtomicBool,
    pub server: Mutex<String>,
}

impl TimeSync {
    /// True time in epoch-millis: the local clock corrected by the last offset.
    pub fn corrected_now_ms(&self) -> i64 {
        chrono::Utc::now().timestamp_millis() + self.offset_ms.load(Ordering::Relaxed)
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TimeInfo {
    pub ok: bool,           // did we ever get a reading
    pub server: String,     // which NTP server answered
    pub offset_ms: i64,     // add to local clock to get true time
    pub rtt_ms: i64,        // round-trip to the NTP server
    pub pc_epoch_ms: i64,   // local clock now
    pub server_epoch_ms: i64, // true time now (pc + offset)
}

fn ntp_ts_to_unix_ms(b: &[u8]) -> i64 {
    let secs = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as i64;
    let frac = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as i64;
    (secs - NTP_UNIX_OFFSET_SECS) * 1000 + (frac * 1000) / (1i64 << 32)
}

/// One SNTP exchange with a server. Returns (offset_ms, rtt_ms) using the
/// standard NTP formula, which cancels out the network delay symmetrically.
fn query_once(server: &str) -> Result<(i64, i64), String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    sock.set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;

    let mut req = [0u8; 48];
    req[0] = 0x1B; // LI = 0, VN = 3, Mode = 3 (client)

    let t1 = chrono::Utc::now().timestamp_millis();
    sock.send_to(&req, (server, 123)).map_err(|e| e.to_string())?;

    let mut resp = [0u8; 48];
    let n = sock.recv(&mut resp).map_err(|e| e.to_string())?;
    let t4 = chrono::Utc::now().timestamp_millis();
    if n < 48 {
        return Err("short NTP reply".into());
    }

    let t2 = ntp_ts_to_unix_ms(&resp[32..40]); // server receive timestamp
    let t3 = ntp_ts_to_unix_ms(&resp[40..48]); // server transmit timestamp
    let offset = ((t2 - t1) + (t3 - t4)) / 2;
    let rtt = (t4 - t1) - (t3 - t2);
    Ok((offset, rtt))
}

/// Queries the NTP servers in order, storing the first success into `state`.
/// On total failure returns the last cached values with `ok: false`.
pub fn refresh(state: &TimeSync) -> TimeInfo {
    for srv in NTP_SERVERS {
        if let Ok((offset, rtt)) = query_once(srv) {
            state.offset_ms.store(offset, Ordering::Relaxed);
            state.rtt_ms.store(rtt, Ordering::Relaxed);
            state.have.store(true, Ordering::Relaxed);
            *state.server.lock().unwrap() = (*srv).to_string();
            let pc = chrono::Utc::now().timestamp_millis();
            return TimeInfo {
                ok: true,
                server: (*srv).to_string(),
                offset_ms: offset,
                rtt_ms: rtt,
                pc_epoch_ms: pc,
                server_epoch_ms: pc + offset,
            };
        }
    }
    status(state)
}

/// The current cached reading, without touching the network (instant).
pub fn status(state: &TimeSync) -> TimeInfo {
    let offset = state.offset_ms.load(Ordering::Relaxed);
    let pc = chrono::Utc::now().timestamp_millis();
    TimeInfo {
        ok: state.have.load(Ordering::Relaxed),
        server: state.server.lock().unwrap().clone(),
        offset_ms: offset,
        rtt_ms: state.rtt_ms.load(Ordering::Relaxed),
        pc_epoch_ms: pc,
        server_epoch_ms: pc + offset,
    }
}

/// Instant, cached reading for the live display (no network call).
#[tauri::command]
pub fn time_status(ts: tauri::State<Arc<TimeSync>>) -> TimeInfo {
    status(&ts)
}

/// Forces a fresh NTP query (used by the manual "refresh" action). Runs on a
/// blocking thread so the UI never stalls on the network round-trip.
#[tauri::command]
pub async fn time_refresh(ts: tauri::State<'_, Arc<TimeSync>>) -> Result<TimeInfo, String> {
    let ts = ts.inner().clone();
    tauri::async_runtime::spawn_blocking(move || refresh(&ts))
        .await
        .map_err(|e| e.to_string())
}
