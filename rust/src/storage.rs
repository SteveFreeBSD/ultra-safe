#[cfg(feature = "persistence_sqlite")]
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

#[cfg(feature = "persistence_sqlite")]
use rusqlite::{params, Connection, Result as SqlResult};

#[cfg(feature = "persistence_sqlite")]
#[derive(Debug, Clone)]
pub struct SqliteStore {
    path: Arc<PathBuf>,
    retention_seconds: Option<i64>,
    prune_stride: usize,
    insert_counter: Arc<AtomicUsize>,
}

#[cfg(feature = "persistence_sqlite")]
#[derive(Debug)]
pub struct AttemptRecord<'a> {
    pub id: u64,
    pub ts: i64,
    pub round: u64,
    pub ip: &'a str,
    pub msg: &'a str,
    pub ok: bool,
    pub blocked: bool,
    pub method: &'a str,
    pub proto: &'a str,
    pub ua: Option<&'a str>,
    pub port: Option<u16>,
    pub too_low: Option<bool>,
    pub too_high: Option<bool>,
    pub bulls: Option<u8>,
    pub cows: Option<u8>,
}

#[cfg(feature = "persistence_sqlite")]
impl SqliteStore {
    const SCHEMA_VERSION: i32 = 2;

    pub fn new(
        path: impl AsRef<Path>,
        retention_seconds: Option<i64>,
        prune_stride: usize,
    ) -> SqlResult<Self> {
        let path_buf: PathBuf = path.as_ref().to_path_buf();
        let conn = Connection::open(&path_buf)?;
        configure_connection(&conn)?;
        migrate_schema(&conn)?;
        let store = Self {
            path: Arc::new(path_buf),
            retention_seconds,
            prune_stride: prune_stride.max(1),
            insert_counter: Arc::new(AtomicUsize::new(0)),
        };
        Ok(store)
    }

    pub fn record_attempt(&self, rec: &AttemptRecord<'_>) -> SqlResult<()> {
        let mut conn = Connection::open(&*self.path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO guesses (id, ts, round, ip, msg, ok, blocked, method, proto, ua, port, too_low, too_high, bulls, cows)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                rec.id as i64,
                rec.ts,
                rec.round as i64,
                rec.ip,
                rec.msg,
                if rec.ok { 1 } else { 0 },
                if rec.blocked { 1 } else { 0 },
                rec.method,
                rec.proto,
                rec.ua,
                rec.port.map(|p| p as i64),
                rec.too_low.map(|b| if b { 1 } else { 0 }),
                rec.too_high.map(|b| if b { 1 } else { 0 }),
                rec.bulls.map(|v| v as i64),
                rec.cows.map(|v| v as i64),
            ],
        )?;
        let mut ran_prune = false;
        if let Some(retention) = self.retention_seconds {
            if retention > 0 {
                let tick = self.insert_counter.fetch_add(1, Ordering::Relaxed) + 1;
                if tick.is_multiple_of(self.prune_stride) {
                    let cutoff = rec.ts.saturating_sub(retention);
                    tx.execute("DELETE FROM guesses WHERE ts < ?1", params![cutoff])?;
                    ran_prune = true;
                }
            }
        }
        tx.commit()?;
        if ran_prune {
            conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")?;
        }
        Ok(())
    }
}

#[cfg(feature = "persistence_sqlite")]
fn ensure_column(conn: &Connection, name: &str, decl: &str) -> SqlResult<()> {
    let sql = format!("ALTER TABLE guesses ADD COLUMN {name} {decl}");
    match conn.execute(&sql, []) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(_err, Some(msg)))
            if msg.contains("duplicate column name") =>
        {
            Ok(())
        }
        Err(err) => Err(err),
    }
}

#[cfg(feature = "persistence_sqlite")]
fn configure_connection(conn: &Connection) -> SqlResult<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;\
         PRAGMA synchronous=NORMAL;\
         PRAGMA wal_autocheckpoint=250;\
         PRAGMA journal_size_limit=67108864;\
         PRAGMA temp_store=MEMORY;",
    )
}

#[cfg(feature = "persistence_sqlite")]
fn migrate_schema(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS guesses (
             id INTEGER PRIMARY KEY,
             ts INTEGER NOT NULL,
             round INTEGER NOT NULL,
             ip TEXT NOT NULL,
             msg TEXT NOT NULL,
             ok INTEGER NOT NULL,
             blocked INTEGER NOT NULL,
             method TEXT NOT NULL,
             proto TEXT NOT NULL,
             ua TEXT,
             port INTEGER,
             too_low INTEGER,
             too_high INTEGER,
             bulls INTEGER,
             cows INTEGER
         );",
    )?;
    ensure_column(conn, "bulls", "INTEGER")?;
    ensure_column(conn, "cows", "INTEGER")?;

    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

    if version < 2 {
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_guesses_ts ON guesses(ts);
             CREATE INDEX IF NOT EXISTS idx_guesses_round ON guesses(round);
             CREATE INDEX IF NOT EXISTS idx_guesses_ip_ts ON guesses(ip, ts);",
        )?;
    }

    conn.pragma_update(None, "user_version", SqliteStore::SCHEMA_VERSION)?;
    Ok(())
}

#[cfg(all(test, feature = "persistence_sqlite"))]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn migration_sets_version_and_indexes() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("legacy.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute(
                "CREATE TABLE guesses (
                    id INTEGER PRIMARY KEY,
                    ts INTEGER NOT NULL,
                    round INTEGER NOT NULL,
                    ip TEXT NOT NULL,
                    msg TEXT NOT NULL,
                    ok INTEGER NOT NULL,
                    blocked INTEGER NOT NULL,
                    method TEXT NOT NULL,
                    proto TEXT NOT NULL
                )",
                [],
            )
            .unwrap();
        }

        let _store = SqliteStore::new(&db_path, None, 10).unwrap();

        let conn = Connection::open(&db_path).unwrap();
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SqliteStore::SCHEMA_VERSION);

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='index' AND name=?1")
            .unwrap();
        assert!(stmt.exists(["idx_guesses_ts"]).unwrap());
        assert!(stmt.exists(["idx_guesses_round"]).unwrap());
        assert!(stmt.exists(["idx_guesses_ip_ts"]).unwrap());
    }

    #[test]
    fn retention_prunes_older_rows() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("retention.db");
        let store = SqliteStore::new(&db_path, Some(60), 1).unwrap();

        let old = AttemptRecord {
            id: 1,
            ts: 100,
            round: 1,
            ip: "1.2.3.4",
            msg: "PIN 000000",
            ok: false,
            blocked: false,
            method: "POST",
            proto: "HTTP/1.1",
            ua: None,
            port: Some(8080),
            too_low: None,
            too_high: None,
            bulls: None,
            cows: None,
        };
        store.record_attempt(&old).unwrap();

        let recent = AttemptRecord {
            id: 2,
            ts: 100 + 61,
            round: 1,
            ip: "1.2.3.4",
            msg: "PIN 000001",
            ok: false,
            blocked: false,
            method: "POST",
            proto: "HTTP/1.1",
            ua: None,
            port: Some(8080),
            too_low: None,
            too_high: None,
            bulls: None,
            cows: None,
        };
        store.record_attempt(&recent).unwrap();

        let conn = Connection::open(&db_path).unwrap();
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM guesses", [], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 1);
        let latest_id: i64 = conn
            .query_row("SELECT id FROM guesses", [], |row| row.get(0))
            .unwrap();
        assert_eq!(latest_id, 2);
    }
}
