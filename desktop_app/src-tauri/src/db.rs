use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

pub const DEFAULT_CLICK_COUNT: u16 = 4;
pub const DEFAULT_CLICK_DELAY_MS: u16 = 10;

pub struct StaticDevice {
    pub mac: &'static str,
    pub name: &'static str,
}

/// The known boards. Edit this list to match your hardware — `mac` is the WiFi
/// MAC printed in the Serial log at boot. The MQTT device id is derived from
/// it exactly like the firmware does (strip colons, keep the last 6 hex chars),
/// so the id never needs to be written down separately.
pub const STATIC_DEVICES: &[StaticDevice] = &[
    StaticDevice {
        mac: "44:B1:76:CF:22:F0",
        name: "Clicker 1",
    },
    StaticDevice {
        mac: "44:B1:76:CD:D3:50",
        name: "Clicker 2",
    },
    StaticDevice {
        mac: "44:B1:76:CD:CC:B8",
        name: "Clicker 3",
    },
    StaticDevice {
        mac: "44:B1:76:CD:D7:38",
        name: "Clicker 4",
    },
    StaticDevice {
        mac: "44:B1:76:CF:19:C0",
        name: "Clicker 5",
    },
];

/// Mirrors `initDeviceIdentity()` in the firmware: MAC without colons,
/// last 6 hex chars, uppercase.
pub fn id_from_mac(mac: &str) -> String {
    let hex: String = mac.chars().filter(|c| *c != ':').collect();
    let start = hex.len().saturating_sub(6);
    hex[start..].to_uppercase()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlarmDto {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub ms: u16,
    pub enabled: bool,
}

impl Default for AlarmDto {
    fn default() -> Self {
        AlarmDto {
            hour: 0,
            minute: 0,
            second: 0,
            ms: 0,
            enabled: false,
        }
    }
}

/// The whole per-device configuration: one alarm, plus how many clicks to
/// send when it fires and how far apart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClickerConfig {
    #[serde(rename = "utcOffsetMinutes")]
    pub utc_offset_minutes: i32,
    pub alarm: AlarmDto,
    #[serde(rename = "clickCount")]
    pub click_count: u16,
    #[serde(rename = "clickDelayMs")]
    pub click_delay_ms: u16,
    /// When true the device presses Enter instead of sending mouse clicks.
    #[serde(rename = "useEnter", default)]
    pub use_enter: bool,
    /// Priority WiFi network the device should prefer over the built-in
    /// "Clicker" fallback hotspot. None means only the fallback is used.
    #[serde(rename = "wifiSsid", default)]
    pub wifi_ssid: Option<String>,
    #[serde(rename = "wifiPassword", default)]
    pub wifi_password: Option<String>,
}

impl Default for ClickerConfig {
    fn default() -> Self {
        ClickerConfig {
            utc_offset_minutes: 0,
            alarm: AlarmDto::default(),
            click_count: DEFAULT_CLICK_COUNT,
            click_delay_ms: DEFAULT_CLICK_DELAY_MS,
            use_enter: false,
            wifi_ssid: None,
            wifi_password: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: Option<String>,
    pub mac: Option<String>,
    pub selected: bool,
    #[serde(rename = "utcOffsetMinutes")]
    pub utc_offset_minutes: i32,
    #[serde(rename = "lastSeenEpoch")]
    pub last_seen_epoch: Option<i64>,
    #[serde(rename = "configSavedEpoch")]
    pub config_saved_epoch: Option<i64>,
    #[serde(rename = "configDeliveredEpoch")]
    pub config_delivered_epoch: Option<i64>,
    #[serde(rename = "wifiSsid")]
    pub wifi_ssid: Option<String>,
}

#[derive(Clone)]
pub struct Db(pub Arc<Mutex<Connection>>);

pub fn init(app: &AppHandle) -> Db {
    let dir = app
        .path()
        .app_data_dir()
        .expect("could not resolve app data dir");
    fs::create_dir_all(&dir).ok();
    let path = dir.join("clicker.sqlite3");

    let conn = Connection::open(path).expect("failed to open sqlite database");
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS devices (
            id TEXT PRIMARY KEY,
            name TEXT,
            utc_offset_minutes INTEGER NOT NULL DEFAULT 0,
            last_seen_epoch INTEGER
        );
        CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        ",
    )
    .expect("failed to initialize schema");

    migrate_to_single_alarm(&conn);
    migrate_device_columns(&conn);
    seed_static_devices(&conn);

    Db(Arc::new(Mutex::new(conn)))
}

/// This app instance's stable unique ID, generated once and persisted. Used to
/// give each desktop app a distinct mDNS identity so several can coexist on one
/// network. Random (OS-seeded) so two machines don't collide.
pub fn get_or_create_instance_id(conn: &Connection) -> String {
    if let Ok(v) = conn.query_row(
        "SELECT value FROM meta WHERE key='instance_id'",
        [],
        |r| r.get::<_, String>(0),
    ) {
        return v;
    }
    use std::hash::{BuildHasher, Hasher};
    let rand = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    let id = format!("{:08x}", (rand & 0xffff_ffff) as u32);
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('instance_id', ?1)",
        [&id],
    )
    .expect("failed to store instance_id");
    id
}

/// IDs of the devices this app "owns" — i.e. the selected ones. Only these are
/// advertised over mDNS, so only they connect to this app's broker.
pub fn owned_device_ids(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT id FROM devices WHERE selected = 1 AND mac IS NOT NULL ORDER BY id")
        .expect("prepare owned failed");
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .expect("query owned failed");
    rows.filter_map(|r| r.ok()).collect()
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .expect("pragma failed");
    let mut rows = stmt.query([]).expect("pragma query failed");
    while let Some(row) = rows.next().expect("pragma row failed") {
        let name: String = row.get(1).unwrap_or_default();
        if name == column {
            return true;
        }
    }
    false
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

/// Moves from the old multi-alarm model (separate `alarms` table) to a single
/// alarm stored inline on `devices`. Carries over each device's first alarm
/// so existing configuration isn't silently lost.
fn migrate_to_single_alarm(conn: &Connection) {
    let add_columns = [
        ("alarm_hour", "INTEGER NOT NULL DEFAULT 0"),
        ("alarm_minute", "INTEGER NOT NULL DEFAULT 0"),
        ("alarm_second", "INTEGER NOT NULL DEFAULT 0"),
        ("alarm_ms", "INTEGER NOT NULL DEFAULT 0"),
        ("alarm_enabled", "INTEGER NOT NULL DEFAULT 0"),
        (
            "click_count",
            &format!("INTEGER NOT NULL DEFAULT {DEFAULT_CLICK_COUNT}"),
        ),
        (
            "click_delay_ms",
            &format!("INTEGER NOT NULL DEFAULT {DEFAULT_CLICK_DELAY_MS}"),
        ),
    ];

    for (name, decl) in add_columns {
        if !column_exists(conn, "devices", name) {
            conn.execute(&format!("ALTER TABLE devices ADD COLUMN {name} {decl}"), [])
                .unwrap_or_else(|e| panic!("failed adding column {name}: {e}"));
        }
    }

    // Carry over the first alarm of each device from the old table, then retire it.
    if table_exists(conn, "alarms") {
        conn.execute(
            "
            UPDATE devices SET
                alarm_hour    = COALESCE((SELECT hour    FROM alarms a WHERE a.device_id = devices.id ORDER BY a.id LIMIT 1), alarm_hour),
                alarm_minute  = COALESCE((SELECT minute  FROM alarms a WHERE a.device_id = devices.id ORDER BY a.id LIMIT 1), alarm_minute),
                alarm_second  = COALESCE((SELECT second  FROM alarms a WHERE a.device_id = devices.id ORDER BY a.id LIMIT 1), alarm_second),
                alarm_ms      = COALESCE((SELECT ms      FROM alarms a WHERE a.device_id = devices.id ORDER BY a.id LIMIT 1), alarm_ms),
                alarm_enabled = COALESCE((SELECT enabled FROM alarms a WHERE a.device_id = devices.id ORDER BY a.id LIMIT 1), alarm_enabled)
            WHERE EXISTS (SELECT 1 FROM alarms a WHERE a.device_id = devices.id)
            ",
            [],
        )
        .expect("failed migrating alarms into devices");
        conn.execute("DROP TABLE alarms", [])
            .expect("failed dropping alarms table");
    }
}

/// Adds the columns backing the static device list and the enter-key mode.
fn migrate_device_columns(conn: &Connection) {
    let add_columns = [
        ("mac", "TEXT"),
        ("selected", "INTEGER NOT NULL DEFAULT 0"),
        ("use_enter", "INTEGER NOT NULL DEFAULT 0"),
        ("config_saved_epoch", "INTEGER"),
        ("config_delivered_epoch", "INTEGER"),
        ("wifi_ssid", "TEXT"),
        ("wifi_password", "TEXT"),
    ];
    for (name, decl) in add_columns {
        if !column_exists(conn, "devices", name) {
            conn.execute(&format!("ALTER TABLE devices ADD COLUMN {name} {decl}"), [])
                .unwrap_or_else(|e| panic!("failed adding column {name}: {e}"));
        }
    }
}

/// Makes sure every device from STATIC_DEVICES exists in the database, and
/// keeps mac/name in sync with the list (a name set in the list wins only when
/// the row has none yet, so the list can be edited without wiping user data).
fn seed_static_devices(conn: &Connection) {
    for d in STATIC_DEVICES {
        let id = id_from_mac(d.mac);
        ensure_device(conn, &id);
        conn.execute(
            "UPDATE devices SET mac = ?2, name = COALESCE(NULLIF(name, ''), ?3) WHERE id = ?1",
            rusqlite::params![id, d.mac, d.name],
        )
        .ok();
    }

    // Rows with a mac were seeded from an earlier version of STATIC_DEVICES;
    // drop the ones no longer in the list. Rows without a mac (devices that
    // announced themselves over MQTT) are left alone.
    let ids: Vec<String> = STATIC_DEVICES.iter().map(|d| id_from_mac(d.mac)).collect();
    let placeholders = vec!["?"; ids.len()].join(",");
    conn.execute(
        &format!("DELETE FROM devices WHERE mac IS NOT NULL AND id NOT IN ({placeholders})"),
        rusqlite::params_from_iter(ids.iter()),
    )
    .ok();
}

pub fn set_selected(conn: &Connection, device_id: &str, selected: bool) {
    ensure_device(conn, device_id);
    conn.execute(
        "UPDATE devices SET selected = ?2 WHERE id = ?1",
        rusqlite::params![device_id, selected as i64],
    )
    .ok();
}

pub fn ensure_device(conn: &Connection, device_id: &str) {
    conn.execute(
        "INSERT OR IGNORE INTO devices (id, utc_offset_minutes) VALUES (?1, 0)",
        [device_id],
    )
    .ok();
}

pub fn touch_device(conn: &Connection, device_id: &str) {
    ensure_device(conn, device_id);
    let now = chrono::Utc::now().timestamp();
    conn.execute(
        "UPDATE devices SET last_seen_epoch = ?2 WHERE id = ?1",
        rusqlite::params![device_id, now],
    )
    .ok();
}

pub fn list_devices(conn: &Connection) -> Vec<DeviceSummary> {
    let mut stmt = conn
        .prepare("SELECT id, name, mac, selected, utc_offset_minutes, last_seen_epoch,
                         config_saved_epoch, config_delivered_epoch, wifi_ssid
                  FROM devices ORDER BY name, id")
        .unwrap();
    let rows = stmt
        .query_map([], |row| {
            Ok(DeviceSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                mac: row.get(2)?,
                selected: row.get::<_, i64>(3)? != 0,
                utc_offset_minutes: row.get(4)?,
                last_seen_epoch: row.get(5)?,
                config_saved_epoch: row.get(6)?,
                config_delivered_epoch: row.get(7)?,
                wifi_ssid: row.get(8)?,
            })
        })
        .unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn get_config(conn: &Connection, device_id: &str) -> ClickerConfig {
    conn.query_row(
        "SELECT utc_offset_minutes, alarm_hour, alarm_minute, alarm_second, alarm_ms,
                alarm_enabled, click_count, click_delay_ms, use_enter, wifi_ssid, wifi_password
         FROM devices WHERE id = ?1",
        [device_id],
        |row| {
            Ok(ClickerConfig {
                utc_offset_minutes: row.get(0)?,
                alarm: AlarmDto {
                    hour: row.get(1)?,
                    minute: row.get(2)?,
                    second: row.get(3)?,
                    ms: row.get(4)?,
                    enabled: row.get::<_, i64>(5)? != 0,
                },
                click_count: row.get(6)?,
                click_delay_ms: row.get(7)?,
                use_enter: row.get::<_, i64>(8)? != 0,
                wifi_ssid: row.get(9)?,
                wifi_password: row.get(10)?,
            })
        },
    )
    .unwrap_or_default()
}

pub fn save_config(conn: &Connection, device_id: &str, cfg: &ClickerConfig) {
    ensure_device(conn, device_id);
    conn.execute(
        "UPDATE devices SET
            utc_offset_minutes = ?2,
            alarm_hour = ?3,
            alarm_minute = ?4,
            alarm_second = ?5,
            alarm_ms = ?6,
            alarm_enabled = ?7,
            click_count = ?8,
            click_delay_ms = ?9,
            use_enter = ?10,
            config_saved_epoch = ?11
         WHERE id = ?1",
        rusqlite::params![
            device_id,
            cfg.utc_offset_minutes,
            cfg.alarm.hour,
            cfg.alarm.minute,
            cfg.alarm.second,
            cfg.alarm.ms,
            cfg.alarm.enabled as i64,
            cfg.click_count,
            cfg.click_delay_ms,
            cfg.use_enter as i64,
            chrono::Utc::now().timestamp(),
        ],
    )
    .expect("failed saving config");
}

/// Stores the priority WiFi network for a device. An empty ssid clears it
/// (device then only uses the built-in fallback hotspot). save_config leaves
/// these columns alone, so schedule edits never clobber WiFi settings.
pub fn set_wifi(conn: &Connection, device_id: &str, ssid: &str, password: &str) {
    ensure_device(conn, device_id);
    let ssid_val = if ssid.is_empty() { None } else { Some(ssid) };
    let pass_val = if ssid.is_empty() { None } else { Some(password) };
    conn.execute(
        "UPDATE devices SET wifi_ssid = ?2, wifi_password = ?3, config_saved_epoch = ?4 WHERE id = ?1",
        rusqlite::params![device_id, ssid_val, pass_val, chrono::Utc::now().timestamp()],
    )
    .expect("failed saving wifi settings");
}

/// Marks the stored config as having reached the device (it was pushed while
/// the device was connected, or the device explicitly requested it).
pub fn mark_config_delivered(conn: &Connection, device_id: &str) {
    conn.execute(
        "UPDATE devices SET config_delivered_epoch = ?2 WHERE id = ?1",
        rusqlite::params![device_id, chrono::Utc::now().timestamp()],
    )
    .ok();
}

/// True when the device has sent a status recently enough to be considered
/// online (and therefore subscribed, so broker publishes reach it).
pub fn recently_seen(conn: &Connection, device_id: &str, within_secs: i64) -> bool {
    conn.query_row(
        "SELECT last_seen_epoch FROM devices WHERE id = ?1",
        [device_id],
        |row| row.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
    .map(|seen| chrono::Utc::now().timestamp() - seen <= within_secs)
    .unwrap_or(false)
}

pub fn delete_device(conn: &Connection, device_id: &str) {
    conn.execute("DELETE FROM devices WHERE id = ?1", [device_id])
        .ok();
}

pub fn rename_device(conn: &Connection, device_id: &str, name: &str) {
    ensure_device(conn, device_id);
    conn.execute(
        "UPDATE devices SET name = ?2 WHERE id = ?1",
        rusqlite::params![device_id, name],
    )
    .ok();
}
