//! SQLite persistence.
//!
//! One connection guarded by a mutex: every statement is tiny (single-row
//! updates, a periodic batched checkpoint), so contention is negligible and we
//! avoid a connection pool. WAL + `synchronous=NORMAL` keeps writes cheap while
//! staying consistent after a crash; checkpoints of resume state use explicit
//! transactions so a power loss leaves either the old or the new state.

use crate::manager::StoredShare;
use crate::model::*;
use crate::stats::{StatEntry, Statistics, TOP_HOSTS, Total};
use crate::traffic::{Amount, RegionTotal, Slot, TrafficHistory, TrafficPoint, WayTotal};
use crate::usage::{Hour, UsageBy, UsageHistory, UsagePoint};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::{Path, PathBuf};

pub type DbResult<T> = Result<T, rusqlite::Error>;

const SCHEMA_VERSION: i64 = 3;

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> DbResult<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Writes the WAL back into the main database file (on shutdown).
    pub fn checkpoint(&self) {
        let conn = self.conn.lock();
        if let Err(e) = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
            tracing::warn!("database checkpoint failed: {e}");
        }
    }

    pub fn open_in_memory() -> DbResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> DbResult<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA busy_timeout=5000;",
        )?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        if db.migrate()? {
            db.count_finished_downloads()?;
        }
        Ok(db)
    }

    /// New statistics start with the finished downloads that are in the list (and the trash).
    fn count_finished_downloads(&self) -> DbResult<()> {
        let entries: Vec<StatEntry> = self
            .downloads()?
            .iter()
            .filter(|d| d.status == Status::Completed)
            .map(StatEntry::of)
            .collect();
        self.add_stats(&entries)
    }

    /// Updates the tables to this version. True when the statistics table is new.
    fn migrate(&self) -> DbResult<bool> {
        let conn = self.conn.lock();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        let version: i64 = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if version < 1 {
            conn.execute_batch(
                "BEGIN;
                CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                CREATE TABLE categories (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, icon TEXT NOT NULL,
                    extensions TEXT NOT NULL, save_dir TEXT, builtin INTEGER NOT NULL,
                    position INTEGER NOT NULL);
                CREATE TABLE queues (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, max_concurrent INTEGER NOT NULL,
                    speed_limit INTEGER NOT NULL, position INTEGER NOT NULL, builtin INTEGER NOT NULL,
                    schedule TEXT NOT NULL, running INTEGER NOT NULL DEFAULT 0);
                CREATE TABLE downloads (
                    id TEXT PRIMARY KEY, kind TEXT NOT NULL, url TEXT NOT NULL, final_url TEXT,
                    file_name TEXT NOT NULL, save_dir TEXT NOT NULL, size INTEGER,
                    downloaded INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL, error TEXT,
                    category TEXT NOT NULL, queue_id TEXT, description TEXT NOT NULL DEFAULT '',
                    referer TEXT, added_at INTEGER NOT NULL, last_try_at INTEGER, finished_at INTEGER,
                    resumable INTEGER, connections INTEGER NOT NULL, speed_limit INTEGER NOT NULL DEFAULT 0,
                    checksum TEXT, trashed INTEGER NOT NULL DEFAULT 0, position INTEGER NOT NULL DEFAULT 0,
                    mirrors TEXT NOT NULL DEFAULT '[]', grabber_project TEXT,
                    request TEXT, resume TEXT, media TEXT);
                CREATE INDEX downloads_status ON downloads(status);
                CREATE INDEX downloads_queue ON downloads(queue_id, position);
                CREATE TABLE grabber_projects (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, config TEXT NOT NULL,
                    results TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                COMMIT;",
            )?;
        }
        // 2: "Keep in list" (#217). Checked by name, not by version: an older Prism run in between
        // writes version 1 back but keeps the column.
        let has_pinned = conn
            .prepare("SELECT 1 FROM pragma_table_info('downloads') WHERE name = 'pinned'")?
            .exists([])?;
        if !has_pinned {
            conn.execute_batch(
                "ALTER TABLE downloads ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        // 4: the server a download came from (address and country, for its flag).
        let has_server = conn
            .prepare("SELECT 1 FROM pragma_table_info('downloads') WHERE name = 'server'")?
            .exists([])?;
        if !has_server {
            conn.execute_batch("ALTER TABLE downloads ADD COLUMN server TEXT;")?;
        }
        // 3: download statistics, totals per day, site and category (Settings › Statistics).
        let has_stats = conn
            .prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'stats'")?
            .exists([])?;
        if !has_stats {
            conn.execute_batch(
                "CREATE TABLE stats (
                    day TEXT NOT NULL, host TEXT NOT NULL, category TEXT NOT NULL,
                    files INTEGER NOT NULL, bytes INTEGER NOT NULL,
                    PRIMARY KEY (day, host, category));",
            )?;
        }
        // 5: what the app takes of this computer, a row an hour (Settings › Resource usage). The
        // averages are sums over the seconds measured.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS usage (
                hour TEXT PRIMARY KEY, secs REAL NOT NULL,
                memory REAL NOT NULL, memory_peak INTEGER NOT NULL, memory_peak_at INTEGER NOT NULL,
                cpu REAL NOT NULL, cpu_peak REAL NOT NULL, cpu_peak_at INTEGER NOT NULL,
                download REAL NOT NULL, download_peak INTEGER NOT NULL,
                upload REAL NOT NULL, upload_peak INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS shares (
                info_hash TEXT PRIMARY KEY, name TEXT NOT NULL, item_id TEXT, path TEXT NOT NULL,
                size INTEGER NOT NULL, uploaded INTEGER NOT NULL, secs REAL NOT NULL);
            -- 6: what the relay and the whole-device tunnel carried (Settings > Relay usage).
            CREATE TABLE IF NOT EXISTS traffic (
                hour TEXT NOT NULL, kind TEXT NOT NULL, way TEXT NOT NULL, region TEXT NOT NULL,
                received INTEGER NOT NULL, sent INTEGER NOT NULL, requests INTEGER NOT NULL,
                PRIMARY KEY (hour, kind, way, region));",
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('schema_version', ?1)",
            params![SCHEMA_VERSION.to_string()],
        )?;
        Ok(!has_stats)
    }

    // ----- statistics -----------------------------------------------------------------------

    /// Counts finished downloads into the statistics.
    pub fn add_stats(&self, entries: &[StatEntry]) -> DbResult<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut add = tx.prepare(
                "INSERT INTO stats(day, host, category, files, bytes) VALUES (?1, ?2, ?3, 1, ?4)
                 ON CONFLICT(day, host, category)
                 DO UPDATE SET files = files + 1, bytes = bytes + excluded.bytes",
            )?;
            for e in entries {
                let bytes = i64::try_from(e.bytes).unwrap_or(i64::MAX);
                add.execute(params![e.day, e.host, e.category, bytes])?;
            }
        }
        tx.commit()
    }

    pub fn statistics(&self) -> DbResult<Statistics> {
        let conn = self.conn.lock();
        let totals = |sql: &str| -> DbResult<Vec<Total>> {
            let mut stmt = conn.prepare(sql)?;
            stmt.query_map([], |r| {
                Ok(Total {
                    key: r.get(0)?,
                    files: r.get::<_, i64>(1)?.max(0) as u64,
                    bytes: r.get::<_, i64>(2)?.max(0) as u64,
                })
            })?
            .collect()
        };
        let days =
            totals("SELECT day, SUM(files), SUM(bytes) FROM stats GROUP BY day ORDER BY day")?;
        let hosts = totals(&format!(
            "SELECT host, SUM(files), SUM(bytes) FROM stats GROUP BY host
             ORDER BY SUM(bytes) DESC, host LIMIT {TOP_HOSTS}"
        ))?;
        let categories = totals(
            "SELECT category, SUM(files), SUM(bytes) FROM stats GROUP BY category
             ORDER BY SUM(bytes) DESC, category",
        )?;
        let total = Total {
            key: String::new(),
            files: days.iter().map(|d| d.files).sum(),
            bytes: days.iter().map(|d| d.bytes).sum(),
        };
        Ok(Statistics {
            days,
            hosts,
            categories,
            total,
        })
    }

    /// Settings › Statistics › Clear: they count again from now on.
    pub fn clear_stats(&self) -> DbResult<()> {
        self.conn.lock().execute("DELETE FROM stats", [])?;
        Ok(())
    }

    // ----- resource usage -------------------------------------------------------------------

    /// Adds measurements to the hours they belong to.
    pub fn add_usage(&self, hours: &[Hour]) -> DbResult<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            // In an upsert the right-hand sides see the row as it was: the times go by the old peaks.
            let mut add = tx.prepare(
                "INSERT INTO usage VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(hour) DO UPDATE SET
                    secs = secs + excluded.secs,
                    memory = memory + excluded.memory,
                    memory_peak_at = CASE WHEN excluded.memory_peak > memory_peak
                        THEN excluded.memory_peak_at ELSE memory_peak_at END,
                    memory_peak = MAX(memory_peak, excluded.memory_peak),
                    cpu = cpu + excluded.cpu,
                    cpu_peak_at = CASE WHEN excluded.cpu_peak > cpu_peak
                        THEN excluded.cpu_peak_at ELSE cpu_peak_at END,
                    cpu_peak = MAX(cpu_peak, excluded.cpu_peak),
                    download = download + excluded.download,
                    download_peak = MAX(download_peak, excluded.download_peak),
                    upload = upload + excluded.upload,
                    upload_peak = MAX(upload_peak, excluded.upload_peak)",
            )?;
            for h in hours {
                add.execute(params![
                    h.hour,
                    h.secs,
                    h.memory,
                    h.memory_peak as i64,
                    h.memory_peak_at,
                    h.cpu,
                    h.cpu_peak,
                    h.cpu_peak_at,
                    h.download,
                    h.download_peak as i64,
                    h.upload,
                    h.upload_peak as i64,
                ])?;
            }
        }
        tx.commit()
    }

    /// The days `from` to `to`, both included, grouped by hour, day or month.
    pub fn usage(&self, from: &str, to: &str, by: UsageBy) -> DbResult<UsageHistory> {
        let conn = self.conn.lock();
        let points = |key: &str| -> DbResult<Vec<UsagePoint>> {
            let mut stmt = conn.prepare(&format!(
                "SELECT {key} AS k, SUM(secs), SUM(memory), MAX(memory_peak), SUM(cpu),
                    MAX(cpu_peak), SUM(download), MAX(download_peak), SUM(upload), MAX(upload_peak)
                 FROM usage WHERE substr(hour, 1, 10) BETWEEN ?1 AND ?2 GROUP BY k ORDER BY k"
            ))?;
            stmt.query_map(params![from, to], |r| {
                let secs: f64 = r.get(1)?;
                let average = |sum: f64| if secs > 0.0 { sum / secs } else { 0.0 };
                Ok(UsagePoint {
                    key: r.get(0)?,
                    secs,
                    memory: average(r.get(2)?),
                    memory_peak: r.get::<_, i64>(3)?.max(0) as u64,
                    cpu: average(r.get(4)?),
                    cpu_peak: r.get(5)?,
                    download: average(r.get(6)?),
                    download_peak: r.get::<_, i64>(7)?.max(0) as u64,
                    upload: average(r.get(8)?),
                    upload_peak: r.get::<_, i64>(9)?.max(0) as u64,
                    ..Default::default()
                })
            })?
            .collect()
        };
        let mut total = points("''")?.pop().unwrap_or_default();
        let peak_at = |what: &str| -> DbResult<i64> {
            Ok(conn
                .query_row(
                    &format!(
                        "SELECT {what}_at FROM usage WHERE substr(hour, 1, 10) BETWEEN ?1 AND ?2
                         ORDER BY {what} DESC, hour LIMIT 1"
                    ),
                    params![from, to],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0))
        };
        total.memory_peak_at = peak_at("memory_peak")?;
        total.cpu_peak_at = peak_at("cpu_peak")?;
        Ok(UsageHistory {
            points: points(&format!("substr(hour, 1, {})", by.key_len()))?,
            total,
            since: conn.query_row("SELECT substr(MIN(hour), 1, 10) FROM usage", [], |r| {
                r.get(0)
            })?,
        })
    }

    pub fn clear_usage(&self) -> DbResult<()> {
        self.conn.lock().execute("DELETE FROM usage", [])?;
        Ok(())
    }

    /// Forgets the hours before `day`.
    pub fn forget_usage(&self, day: &str) -> DbResult<()> {
        self.conn
            .lock()
            .execute("DELETE FROM usage WHERE hour < ?1", params![day])?;
        Ok(())
    }

    // ----- relay usage ----------------------------------------------------------------------

    /// Adds amounts to the hours they belong to.
    pub fn add_traffic(&self, rows: &[(Slot, Amount)]) -> DbResult<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut add = tx.prepare(
                "INSERT INTO traffic VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(hour, kind, way, region) DO UPDATE SET
                    received = received + excluded.received,
                    sent = sent + excluded.sent,
                    requests = requests + excluded.requests",
            )?;
            for (s, a) in rows {
                add.execute(params![
                    s.hour,
                    s.kind.name(),
                    s.way,
                    s.region,
                    a.received as i64,
                    a.sent as i64,
                    a.requests as i64,
                ])?;
            }
        }
        tx.commit()
    }

    /// The days `from` to `to`, both included, grouped by hour, day or month. Requests are counted
    /// from the hour `requests_from` on.
    pub fn traffic(
        &self,
        from: &str,
        to: &str,
        by: UsageBy,
        requests_from: &str,
    ) -> DbResult<TrafficHistory> {
        const DAYS: &str = "FROM traffic WHERE substr(hour, 1, 10) BETWEEN ?1 AND ?2";
        let conn = self.conn.lock();
        // A name, received and sent, for each group.
        let sums = |what: &str,
                    only: &str,
                    order: &str|
         -> DbResult<Vec<(String, String, Amount)>> {
            let mut stmt = conn.prepare(&format!(
                "SELECT {what}, SUM(received), SUM(sent) {DAYS} {only} GROUP BY 1, 2 ORDER BY {order}"
            ))?;
            stmt.query_map(params![from, to], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    Amount {
                        received: r.get::<_, i64>(2)?.max(0) as u64,
                        sent: r.get::<_, i64>(3)?.max(0) as u64,
                        requests: 0,
                    },
                ))
            })?
            .collect()
        };
        let mut history = TrafficHistory::default();
        for (key, kind, amount) in
            sums(&format!("substr(hour, 1, {}), kind", by.key_len()), "", "1")?
        {
            if history.points.last().is_none_or(|p| p.key != key) {
                history.points.push(TrafficPoint {
                    key,
                    ..Default::default()
                });
            }
            if let Some(p) = history.points.last_mut() {
                p.of(&kind).add(amount);
            }
            history.total.of(&kind).add(amount);
        }
        const MOST: &str = "SUM(received + sent) DESC, 1";
        history.ways = sums("way, ''", "AND kind = 'device'", MOST)?
            .into_iter()
            .map(|(way, _, a)| WayTotal {
                way,
                received: a.received,
                sent: a.sent,
            })
            .collect();
        history.regions = sums("region, ''", "AND way = 'relay'", MOST)?
            .into_iter()
            .map(|(region, _, a)| RegionTotal {
                region,
                bytes: a.received + a.sent,
            })
            .collect();
        history.since =
            conn.query_row("SELECT substr(MIN(hour), 1, 10) FROM traffic", [], |r| {
                r.get(0)
            })?;
        history.requests_today = conn
            .query_row(
                "SELECT COALESCE(SUM(requests), 0) FROM traffic WHERE hour >= ?1",
                params![requests_from],
                |r| r.get::<_, i64>(0),
            )?
            .max(0) as u64;
        Ok(history)
    }

    pub fn clear_traffic(&self) -> DbResult<()> {
        self.conn.lock().execute("DELETE FROM traffic", [])?;
        Ok(())
    }

    /// Forgets the hours before `day`.
    pub fn forget_traffic(&self, day: &str) -> DbResult<()> {
        self.conn
            .lock()
            .execute("DELETE FROM traffic WHERE hour < ?1", params![day])?;
        Ok(())
    }

    // ----- settings -------------------------------------------------------------------------

    /// The torrents to go on sharing after a restart, by info-hash.
    pub(crate) fn shares(&self) -> DbResult<Vec<(String, StoredShare)>> {
        let conn = self.conn.lock();
        let mut q = conn
            .prepare("SELECT info_hash, name, item_id, path, size, uploaded, secs FROM shares")?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get(0)?,
                StoredShare {
                    name: r.get(1)?,
                    item_id: r.get(2)?,
                    path: PathBuf::from(r.get::<_, String>(3)?),
                    size: r.get::<_, i64>(4)? as u64,
                    uploaded: r.get::<_, i64>(5)? as u64,
                    secs: r.get(6)?,
                },
            ))
        })?;
        rows.collect()
    }

    pub(crate) fn put_share(&self, info_hash: &str, s: &StoredShare) -> DbResult<()> {
        self.conn.lock().execute(
            "INSERT OR REPLACE INTO shares(info_hash, name, item_id, path, size, uploaded, secs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                info_hash,
                s.name,
                s.item_id,
                s.path.to_string_lossy(),
                s.size as i64,
                s.uploaded as i64,
                s.secs
            ],
        )?;
        Ok(())
    }

    pub(crate) fn drop_share(&self, info_hash: &str) -> DbResult<()> {
        self.conn
            .lock()
            .execute("DELETE FROM shares WHERE info_hash=?1", params![info_hash])?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> DbResult<Option<String>> {
        self.conn
            .lock()
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> DbResult<()> {
        self.conn.lock().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ----- categories -----------------------------------------------------------------------

    pub fn categories(&self) -> DbResult<Vec<Category>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, icon, extensions, save_dir, builtin, position FROM categories ORDER BY position",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                name: r.get(1)?,
                icon: r.get(2)?,
                extensions: json_col(r, 3)?,
                save_dir: r.get::<_, Option<String>>(4)?.map(PathBuf::from),
                builtin: r.get(5)?,
                position: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    pub fn upsert_category(&self, c: &Category) -> DbResult<()> {
        self.conn.lock().execute(
            "INSERT INTO categories(id, name, icon, extensions, save_dir, builtin, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, icon=excluded.icon,
               extensions=excluded.extensions, save_dir=excluded.save_dir, position=excluded.position",
            params![
                c.id,
                c.name,
                c.icon,
                to_json(&c.extensions),
                c.save_dir.as_ref().map(|p| p.to_string_lossy().into_owned()),
                c.builtin,
                c.position
            ],
        )?;
        Ok(())
    }

    pub fn delete_category(&self, id: &str) -> DbResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE downloads SET category='other' WHERE category=?1",
            params![id],
        )?;
        conn.execute(
            "DELETE FROM categories WHERE id=?1 AND builtin=0",
            params![id],
        )?;
        Ok(())
    }

    // ----- queues ---------------------------------------------------------------------------

    pub fn queues(&self) -> DbResult<Vec<Queue>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, max_concurrent, speed_limit, position, builtin, schedule, running
             FROM queues ORDER BY position",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Queue {
                id: r.get(0)?,
                name: r.get(1)?,
                max_concurrent: r.get(2)?,
                speed_limit: r.get::<_, i64>(3)? as u64,
                position: r.get(4)?,
                builtin: r.get(5)?,
                schedule: json_col(r, 6)?,
                running: r.get(7)?,
            })
        })?;
        rows.collect()
    }

    pub fn upsert_queue(&self, q: &Queue) -> DbResult<()> {
        self.conn.lock().execute(
            "INSERT INTO queues(id, name, max_concurrent, speed_limit, position, builtin, schedule, running)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, max_concurrent=excluded.max_concurrent,
               speed_limit=excluded.speed_limit, position=excluded.position, schedule=excluded.schedule,
               running=excluded.running",
            params![
                q.id,
                q.name,
                q.max_concurrent,
                q.speed_limit as i64,
                q.position,
                q.builtin,
                to_json(&q.schedule),
                q.running
            ],
        )?;
        Ok(())
    }

    pub fn delete_queue(&self, id: &str) -> DbResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE downloads SET queue_id=NULL WHERE queue_id=?1",
            params![id],
        )?;
        conn.execute("DELETE FROM queues WHERE id=?1 AND builtin=0", params![id])?;
        Ok(())
    }

    // ----- downloads ------------------------------------------------------------------------

    pub fn downloads(&self) -> DbResult<Vec<DownloadItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLUMNS} FROM downloads ORDER BY added_at"
        ))?;
        let rows = stmt.query_map([], row_to_item)?;
        rows.collect()
    }

    pub fn download(&self, id: &str) -> DbResult<Option<DownloadItem>> {
        let conn = self.conn.lock();
        conn.query_row(
            &format!("SELECT {DOWNLOAD_COLUMNS} FROM downloads WHERE id=?1"),
            params![id],
            row_to_item,
        )
        .optional()
    }

    pub fn upsert_download(&self, d: &DownloadItem) -> DbResult<()> {
        let conn = self.conn.lock();
        upsert_download_on(&conn, d)
    }

    /// Persist several items atomically (used by the periodic checkpoint).
    pub fn upsert_downloads(&self, items: &[DownloadItem]) -> DbResult<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for d in items {
            upsert_download_on(&tx, d)?;
        }
        tx.commit()
    }

    pub fn delete_download(&self, id: &str) -> DbResult<()> {
        self.conn
            .lock()
            .execute("DELETE FROM downloads WHERE id=?1", params![id])?;
        Ok(())
    }

    // ----- grabber --------------------------------------------------------------------------

    pub fn grabber_projects(&self) -> DbResult<Vec<GrabberProject>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, config, results, created_at, updated_at FROM grabber_projects ORDER BY created_at",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(GrabberProject {
                id: r.get(0)?,
                name: r.get(1)?,
                config: json_col(r, 2)?,
                results: json_col(r, 3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn upsert_grabber_project(&self, p: &GrabberProject) -> DbResult<()> {
        self.conn.lock().execute(
            "INSERT INTO grabber_projects(id, name, config, results, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, config=excluded.config,
               results=excluded.results, updated_at=excluded.updated_at",
            params![
                p.id,
                p.name,
                p.config.to_string(),
                p.results.to_string(),
                p.created_at,
                p.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn delete_grabber_project(&self, id: &str) -> DbResult<()> {
        self.conn
            .lock()
            .execute("DELETE FROM grabber_projects WHERE id=?1", params![id])?;
        Ok(())
    }
}

const DOWNLOAD_COLUMNS: &str = "id, kind, url, final_url, file_name, save_dir, size, downloaded, status, error,
    category, queue_id, description, referer, added_at, last_try_at, finished_at, resumable, connections,
    speed_limit, checksum, trashed, position, mirrors, grabber_project, request, resume, media, pinned, server";

fn upsert_download_on(conn: &Connection, d: &DownloadItem) -> DbResult<()> {
    conn.execute(
        "INSERT INTO downloads(id, kind, url, final_url, file_name, save_dir, size, downloaded, status, error,
            category, queue_id, description, referer, added_at, last_try_at, finished_at, resumable, connections,
            speed_limit, checksum, trashed, position, mirrors, grabber_project, request, resume, media, pinned, server)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30)
         ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, url=excluded.url, final_url=excluded.final_url,
            file_name=excluded.file_name, save_dir=excluded.save_dir, size=excluded.size,
            downloaded=excluded.downloaded, status=excluded.status, error=excluded.error,
            category=excluded.category, queue_id=excluded.queue_id, description=excluded.description,
            referer=excluded.referer, last_try_at=excluded.last_try_at, finished_at=excluded.finished_at,
            resumable=excluded.resumable, connections=excluded.connections, speed_limit=excluded.speed_limit,
            checksum=excluded.checksum, trashed=excluded.trashed, position=excluded.position,
            mirrors=excluded.mirrors, grabber_project=excluded.grabber_project, request=excluded.request,
            resume=excluded.resume, media=excluded.media, pinned=excluded.pinned,
            server=excluded.server",
        params![
            d.id,
            d.kind.as_str(),
            d.url,
            d.final_url,
            d.file_name,
            d.save_dir.to_string_lossy(),
            d.size.map(|s| s as i64),
            d.downloaded as i64,
            d.status.as_str(),
            d.error,
            d.category,
            d.queue_id,
            d.description,
            d.referer,
            d.added_at,
            d.last_try_at,
            d.finished_at,
            d.resumable,
            d.connections,
            d.speed_limit as i64,
            d.checksum,
            d.trashed,
            d.position,
            to_json(&d.mirrors),
            d.grabber_project,
            d.request.as_ref().map(|v| v.to_string()),
            d.resume.as_ref().map(|v| v.to_string()),
            d.media.as_ref().map(to_json),
            d.pinned,
            d.server.as_ref().map(to_json),
        ],
    )?;
    Ok(())
}

fn row_to_item(r: &Row<'_>) -> DbResult<DownloadItem> {
    Ok(DownloadItem {
        id: r.get(0)?,
        kind: ItemKind::parse(&r.get::<_, String>(1)?),
        url: r.get(2)?,
        final_url: r.get(3)?,
        file_name: r.get(4)?,
        save_dir: PathBuf::from(r.get::<_, String>(5)?),
        size: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
        downloaded: r.get::<_, i64>(7)? as u64,
        status: Status::parse(&r.get::<_, String>(8)?),
        error: r.get(9)?,
        category: r.get(10)?,
        queue_id: r.get(11)?,
        description: r.get(12)?,
        referer: r.get(13)?,
        added_at: r.get(14)?,
        last_try_at: r.get(15)?,
        finished_at: r.get(16)?,
        resumable: r.get(17)?,
        connections: r.get(18)?,
        speed_limit: r.get::<_, i64>(19)? as u64,
        checksum: r.get(20)?,
        trashed: r.get(21)?,
        position: r.get(22)?,
        mirrors: json_col(r, 23)?,
        grabber_project: r.get(24)?,
        request: opt_json_col(r, 25)?,
        resume: opt_json_col(r, 26)?,
        media: opt_json_col(r, 27)?,
        pinned: r.get(28)?,
        server: opt_json_col(r, 29)?,
    })
}

fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

fn json_col<T: serde::de::DeserializeOwned + Default>(r: &Row<'_>, idx: usize) -> DbResult<T> {
    let s: String = r.get(idx)?;
    Ok(serde_json::from_str(&s).unwrap_or_default())
}

fn opt_json_col<T: serde::de::DeserializeOwned>(r: &Row<'_>, idx: usize) -> DbResult<Option<T>> {
    let s: Option<String> = r.get(idx)?;
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let mut item = DownloadItem {
            id: "a".into(),
            url: "https://example.com/f.zip".into(),
            file_name: "f.zip".into(),
            save_dir: "C:/tmp".into(),
            category: "compressed".into(),
            connections: 8,
            mirrors: vec!["https://mirror/f.zip".into()],
            resume: Some(serde_json::json!({"segments": [[0, 10, 20]]})),
            ..Default::default()
        };
        db.upsert_download(&item).unwrap();
        item.status = Status::Paused;
        item.downloaded = 42;
        db.upsert_downloads(std::slice::from_ref(&item)).unwrap();
        let loaded = db.download("a").unwrap().unwrap();
        assert_eq!(loaded.status, Status::Paused);
        assert_eq!(loaded.downloaded, 42);
        assert_eq!(loaded.mirrors, item.mirrors);
        assert_eq!(loaded.resume, item.resume);
        db.delete_download("a").unwrap();
        assert!(db.downloads().unwrap().is_empty());
    }

    #[test]
    fn a_database_from_before_keep_in_list_opens_and_keeps_it() {
        // #217 added a column. A database written by an older Prism (schema 1, no column) gets
        // it; one where an older Prism ran again in between (column there, version 1) keeps it.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prism.db");
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock();
            conn.execute_batch(
                "ALTER TABLE downloads DROP COLUMN pinned;
                 UPDATE meta SET value='1' WHERE key='schema_version';",
            )
            .unwrap();
        }
        let item = DownloadItem {
            id: "a".into(),
            url: "https://example.com/f.zip".into(),
            file_name: "f.zip".into(),
            ..Default::default()
        };
        {
            let db = Db::open(&path).unwrap();
            assert!(!db.download("a").unwrap().is_some_and(|i| i.pinned));
            db.upsert_download(&DownloadItem {
                pinned: true,
                ..item.clone()
            })
            .unwrap();
            db.conn
                .lock()
                .execute_batch("UPDATE meta SET value='1' WHERE key='schema_version';")
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert!(db.download("a").unwrap().unwrap().pinned);
    }

    #[test]
    fn server_column_is_added_and_kept() {
        // A database from before the server flags gets the column; the server survives a reload.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prism.db");
        {
            let db = Db::open(&path).unwrap();
            db.conn
                .lock()
                .execute_batch("ALTER TABLE downloads DROP COLUMN server;")
                .unwrap();
        }
        let server = crate::model::ServerInfo {
            ip: Some("203.0.113.7".into()),
            country: Some("DE".into()),
            host: Some("dl.example.com".into()),
            ..Default::default()
        };
        {
            let db = Db::open(&path).unwrap();
            db.upsert_download(&DownloadItem {
                id: "a".into(),
                url: "https://example.com/f.zip".into(),
                server: Some(server.clone()),
                ..Default::default()
            })
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.download("a").unwrap().unwrap().server, Some(server));
    }

    #[test]
    fn usage_is_added_up_by_hour_day_and_month() {
        let db = Db::open_in_memory().unwrap();
        let hour = |hour: &str, secs: f64, memory: f64, peak: u64, at: i64| Hour {
            hour: hour.into(),
            secs,
            memory: memory * secs,
            memory_peak: peak,
            memory_peak_at: at,
            cpu: 2.0 * secs,
            cpu_peak: 9.0,
            cpu_peak_at: at,
            ..Default::default()
        };
        db.add_usage(&[
            hour("2026-11-30T23", 100.0, 100.0, 150, 1),
            hour("2026-12-01T00", 100.0, 200.0, 400, 2),
        ])
        .unwrap();
        // The same hour again: a lower peak keeps the time of the higher one.
        db.add_usage(&[hour("2026-12-01T00", 300.0, 400.0, 390, 3)])
            .unwrap();
        let all = db
            .usage("2026-11-01", "2026-12-31", UsageBy::Month)
            .unwrap();
        assert_eq!(all.since.as_deref(), Some("2026-11-30"));
        let keys: Vec<&str> = all.points.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["2026-11", "2026-12"]);
        assert_eq!((all.points[1].secs, all.points[1].memory), (400.0, 350.0));
        assert_eq!((all.total.memory_peak, all.total.memory_peak_at), (400, 2));
        assert_eq!((all.total.memory, all.total.cpu), (300.0, 2.0));
        let day = db.usage("2026-12-01", "2026-12-01", UsageBy::Hour).unwrap();
        assert_eq!(day.points.len(), 1);
        assert_eq!(day.points[0].key, "2026-12-01T00");
        db.forget_usage("2026-12-01").unwrap();
        assert_eq!(
            db.usage("2026-01-01", "2026-12-31", UsageBy::Day)
                .unwrap()
                .points
                .len(),
            1
        );
        db.clear_usage().unwrap();
        let none = db.usage("2026-01-01", "2026-12-31", UsageBy::Day).unwrap();
        assert_eq!(none, UsageHistory::default());
    }

    #[test]
    fn relay_usage_is_added_up_by_kind_way_and_region() {
        use crate::traffic::Kind;
        let db = Db::open_in_memory().unwrap();
        let row = |hour: &str, kind, way, region: &str, received| {
            (
                Slot {
                    hour: hour.into(),
                    kind,
                    way,
                    region: region.into(),
                },
                Amount {
                    received,
                    sent: 1,
                    requests: 2,
                },
            )
        };
        let rows = [
            row("2026-11-30T23", Kind::Link, "relay", "", 10),
            row("2026-12-01T05", Kind::Link, "relay", "tokyo", 100),
            row("2026-12-01T06", Kind::Torrent, "relay", "tokyo", 50),
            row("2026-12-01T06", Kind::Device, "relay", "", 30),
            row("2026-12-01T07", Kind::Device, "direct", "", 7),
        ];
        db.add_traffic(&rows).unwrap();
        db.add_traffic(&rows[..2]).unwrap();
        let h = db
            .traffic("2026-11-01", "2026-12-31", UsageBy::Day, "2026-12-01T06")
            .unwrap();
        assert_eq!(h.points.len(), 2);
        assert_eq!(h.points[1].key, "2026-12-01");
        assert_eq!((h.points[1].link.received, h.points[1].link.sent), (200, 2));
        assert_eq!(h.points[1].device.received, 37);
        assert_eq!((h.total.link.received, h.total.torrent.received), (220, 50));
        let ways: Vec<_> = h
            .ways
            .iter()
            .map(|w| (w.way.as_str(), w.received))
            .collect();
        assert_eq!(ways, [("relay", 30), ("direct", 7)]);
        let regions: Vec<_> = h
            .regions
            .iter()
            .map(|r| (r.region.as_str(), r.bytes))
            .collect();
        assert_eq!(regions, [("tokyo", 253), ("", 53)]);
        assert_eq!(h.since.as_deref(), Some("2026-11-30"));
        assert_eq!(h.requests_today, 6);
        let day = |by| db.traffic("2026-12-01", "2026-12-01", by, "2027").unwrap();
        assert_eq!(day(UsageBy::Hour).points.len(), 3);
        assert_eq!(day(UsageBy::Month).points.len(), 1);
        db.forget_traffic("2026-12-01").unwrap();
        assert_eq!(day(UsageBy::Day).since.as_deref(), Some("2026-12-01"));
        db.clear_traffic().unwrap();
        assert_eq!(day(UsageBy::Day), TrafficHistory::default());
    }

    #[test]
    fn statistics_count_finished_downloads_and_keep_them() {
        // A database from before the statistics starts them with the finished downloads it has.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prism.db");
        let finished = |id: &str, url: &str, size: u64, category: &str| DownloadItem {
            id: id.into(),
            url: url.into(),
            file_name: format!("{id}.bin"),
            category: category.into(),
            size: Some(size),
            downloaded: size,
            status: Status::Completed,
            finished_at: Some(now_ms()),
            ..Default::default()
        };
        {
            let db = Db::open(&path).unwrap();
            db.upsert_download(&finished("a", "https://www.example.com/a", 100, "video"))
                .unwrap();
            db.upsert_download(&finished("b", "https://example.com/b", 50, "music"))
                .unwrap();
            db.upsert_download(&DownloadItem {
                status: Status::Paused,
                ..finished("c", "https://other.org/c", 70, "video")
            })
            .unwrap();
            db.conn
                .lock()
                .execute_batch(
                    "DROP TABLE stats; UPDATE meta SET value='2' WHERE key='schema_version';",
                )
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let s = db.statistics().unwrap();
        assert_eq!((s.total.files, s.total.bytes), (2, 150));
        assert_eq!(s.days.len(), 1);
        assert_eq!(s.hosts[0].key, "example.com");
        assert_eq!(s.categories[0].key, "video");

        // Counted once: opening it again doesn't add them again, removing them keeps them.
        drop(db);
        let db = Db::open(&path).unwrap();
        db.delete_download("a").unwrap();
        db.add_stats(&[StatEntry::of(&finished(
            "d",
            "https://other.org/d",
            25,
            "video",
        ))])
        .unwrap();
        let s = db.statistics().unwrap();
        assert_eq!((s.total.files, s.total.bytes), (3, 175));
        assert_eq!(s.hosts.len(), 2);
        db.clear_stats().unwrap();
        assert_eq!(db.statistics().unwrap(), Statistics::default());
    }

    #[test]
    fn shared_torrents_are_kept() {
        let db = Db::open_in_memory().unwrap();
        let mut share = StoredShare {
            name: "Film".into(),
            item_id: Some("a1".into()),
            path: PathBuf::from("Film"),
            size: 10,
            uploaded: 25,
            secs: 60.5,
        };
        db.put_share("ab12", &share).unwrap();
        share.uploaded = 40;
        db.put_share("ab12", &share).unwrap();
        assert_eq!(db.shares().unwrap(), [("ab12".to_string(), share)]);
        db.drop_share("ab12").unwrap();
        assert!(db.shares().unwrap().is_empty());
    }

    #[test]
    fn queues_and_settings() {
        let db = Db::open_in_memory().unwrap();
        let q = Queue {
            id: "main".into(),
            name: "Main queue".into(),
            max_concurrent: 3,
            builtin: true,
            ..Default::default()
        };
        db.upsert_queue(&q).unwrap();
        assert_eq!(db.queues().unwrap()[0].max_concurrent, 3);
        db.set_setting("k", "v1").unwrap();
        db.set_setting("k", "v2").unwrap();
        assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("v2"));
    }
}
