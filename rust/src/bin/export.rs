#[cfg(not(feature = "persistence_sqlite"))]
fn main() {
    eprintln!("SQLite export tooling requires the `persistence_sqlite` feature");
    std::process::exit(1);
}

#[cfg(feature = "persistence_sqlite")]
fn main() -> anyhow::Result<()> {
    use clap::{Parser, ValueEnum};
    use rusqlite::{params_from_iter, Connection, Result as SqlResult};
    use serde::Serialize;
    use std::io::Write;
    use std::path::PathBuf;

    #[derive(Parser)]
    #[command(
        about = "Export UltraSafe SQLite attempts to JSONL or CSV",
        version,
        author = "UltraSafe"
    )]
    struct Args {
        /// Path to the SQLite database (ULTRASAFE_DB_PATH)
        #[arg(long = "db", value_name = "PATH")]
        db_path: PathBuf,

        /// Output format (json = JSONL, csv = comma-separated)
        #[arg(long, default_value = "json")]
        format: OutputFormat,

        /// Only export rows with ts >= value (UNIX seconds)
        #[arg(long)]
        since: Option<i64>,

        /// Only export rows with ts <= value (UNIX seconds)
        #[arg(long)]
        until: Option<i64>,
    }

    #[derive(Copy, Clone, ValueEnum)]
    enum OutputFormat {
        Json,
        Csv,
    }

    #[derive(Serialize)]
    struct ExportRow {
        id: i64,
        ts: i64,
        round: i64,
        ip: String,
        msg: String,
        ok: bool,
        blocked: bool,
        method: String,
        proto: String,
        ua: Option<String>,
        port: Option<i64>,
        too_low: Option<bool>,
        too_high: Option<bool>,
        bulls: Option<i64>,
        cows: Option<i64>,
    }

    let args = Args::parse();
    let conn = Connection::open(&args.db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;

    let mut sql = String::from(
        "SELECT id, ts, round, ip, msg, ok, blocked, method, proto, ua, port, too_low, too_high, bulls, cows FROM guesses WHERE 1=1",
    );
    let mut params: Vec<i64> = Vec::new();

    if let Some(since) = args.since {
        sql.push_str(" AND ts >= ?");
        params.push(since);
    }
    if let Some(until) = args.until {
        sql.push_str(" AND ts <= ?");
        params.push(until);
    }
    sql.push_str(" ORDER BY ts ASC");

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        params_from_iter(params.iter()),
        |row| -> SqlResult<ExportRow> {
            Ok(ExportRow {
                id: row.get(0)?,
                ts: row.get(1)?,
                round: row.get(2)?,
                ip: row.get(3)?,
                msg: row.get(4)?,
                ok: row.get::<_, i64>(5)? != 0,
                blocked: row.get::<_, i64>(6)? != 0,
                method: row.get(7)?,
                proto: row.get(8)?,
                ua: row.get(9)?,
                port: row.get(10)?,
                too_low: row.get::<_, Option<i64>>(11)?.map(|v| v != 0),
                too_high: row.get::<_, Option<i64>>(12)?.map(|v| v != 0),
                bulls: row.get(13)?,
                cows: row.get(14)?,
            })
        },
    )?;

    match args.format {
        OutputFormat::Json => {
            let stdout = std::io::stdout();
            let mut handle = stdout.lock();
            for row in rows {
                let row = row?;
                serde_json::to_writer(&mut handle, &row)?;
                handle.write_all(b"\n")?;
            }
        }
        OutputFormat::Csv => {
            let stdout = std::io::stdout();
            let mut writer = csv::Writer::from_writer(stdout.lock());
            for row in rows {
                let row = row?;
                writer.serialize(&row)?;
            }
            writer.flush()?;
        }
    }

    Ok(())
}
