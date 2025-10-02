#[cfg(feature = "persistence_sqlite")]
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(feature = "persistence_sqlite")]
use rusqlite::{params, Connection, Result as SqlResult};

#[cfg(feature = "persistence_sqlite")]
#[derive(Debug, Clone)]
pub struct SqliteStore {
    path: Arc<PathBuf>,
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
    pub fn new(path: impl AsRef<Path>) -> SqlResult<Self> {
        let path_buf: PathBuf = path.as_ref().to_path_buf();
        let conn = Connection::open(&path_buf)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;\
             PRAGMA synchronous=NORMAL;\
             CREATE TABLE IF NOT EXISTS guesses (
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
        ensure_column(&conn, "bulls", "INTEGER")?;
        ensure_column(&conn, "cows", "INTEGER")?;
        Ok(Self {
            path: Arc::new(path_buf),
        })
    }

    pub fn record_attempt(&self, rec: &AttemptRecord<'_>) -> SqlResult<()> {
        let conn = Connection::open(&*self.path)?;
        conn.execute(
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
        Ok(())
    }
}

#[cfg(feature = "persistence_sqlite")]
fn ensure_column(conn: &Connection, name: &str, decl: &str) -> SqlResult<()> {
    let sql = format!("ALTER TABLE guesses ADD COLUMN {} {}", name, decl);
    match conn.execute(&sql, []) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(err, Some(msg)))
            if msg.contains("duplicate column name") =>
        {
            Ok(())
        }
        Err(err) => Err(err),
    }
}
