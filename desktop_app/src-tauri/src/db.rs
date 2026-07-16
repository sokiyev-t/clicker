use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

pub const DEFAULT_CLICK_COUNT: u16 = 4;
pub const DEFAULT_CLICK_DELAY_MS: u16 = 10;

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
}

impl Default for ClickerConfig {
    fn default() -> Self {
        ClickerConfig {
            utc_offset_minutes: 0,
            alarm: AlarmDto::default(),
            click_count: DEFAULT_CLICK_COUNT,
            click_delay_ms: DEFAULT_CLICK_DELAY_MS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "utcOffsetMinutes")]
    pub utc_offset_minutes: i32,
    #[serde(rename = "lastSeenEpoch")]
    pub last_seen_epoch: Option<i64>,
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
        ",
    )
    .expect("failed to initialize schema");

    migrate_to_single_alarm(&conn);

    Db(Arc::new(Mutex::new(conn)))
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
        .prepare("SELECT id, name, utc_offset_minutes, last_seen_epoch FROM devices ORDER BY id")
        .unwrap();
    let rows = stmt
        .query_map([], |row| {
            Ok(DeviceSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                utc_offset_minutes: row.get(2)?,
                last_seen_epoch: row.get(3)?,
            })
        })
        .unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn get_config(conn: &Connection, device_id: &str) -> ClickerConfig {
    conn.query_row(
        "SELECT utc_offset_minutes, alarm_hour, alarm_minute, alarm_second, alarm_ms,
                alarm_enabled, click_count, click_delay_ms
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
            click_delay_ms = ?9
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
        ],
    )
    .expect("failed saving config");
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
