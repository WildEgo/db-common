//! SQLite connection tuning shared by the service databases.

use std::time::{Duration, Instant};

use sea_orm::{
    ConnectOptions, ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, Statement,
    sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
};
use tracing::info;

/// Byte cap for the page cache (64 MiB); the catalogues are only a few MiB
/// today, so the hot tables stay resident.
const CACHE_SIZE_KIB: &str = "-65536";

/// Address space mapped for the database file (256 MiB); reads go through the
/// mapping instead of `read()` syscalls. Kept small on 32-bit targets, where
/// the mapping is multiplied by the pool size inside a ~3 GiB address space.
#[cfg(not(target_pointer_width = "32"))]
const MMAP_SIZE_BYTES: &str = "268435456";
#[cfg(target_pointer_width = "32")]
const MMAP_SIZE_BYTES: &str = "67108864";

/// Upper bound for the WAL file, so a long write burst cannot grow it without
/// limit before the next checkpoint truncates it.
const JOURNAL_SIZE_LIMIT_BYTES: &str = "67108864";

/// Connection options with WAL, tuned caches and a bounded pool. Each API adds
/// its own schema bootstrap on top of the returned connection.
pub fn sqlite_options(database_url: &str) -> ConnectOptions {
    let mut options = ConnectOptions::new(database_url);

    options
        .max_connections(5)
        .min_connections(1)
        .connect_timeout(Duration::from_secs(10))
        .sqlx_logging(false)
        // Per-connection settings. WAL lets readers proceed while an import is
        // writing, NORMAL drops the per-commit fsync that FULL requires, and the
        // larger caches keep the active tables in memory.
        .map_sqlx_sqlite_opts(|opts: SqliteConnectOptions| {
            opts.journal_mode(SqliteJournalMode::Wal)
                .synchronous(SqliteSynchronous::Normal)
                .busy_timeout(Duration::from_secs(5))
                .foreign_keys(true)
                .pragma("cache_size", CACHE_SIZE_KIB)
                .pragma("mmap_size", MMAP_SIZE_BYTES)
                .pragma("temp_store", "MEMORY")
                .pragma("journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)
                .pragma("wal_autocheckpoint", "1000")
                // Refresh the planner's statistics when the pool closes.
                .optimize_on_close(true, Some(400))
        });

    options
}

/// Runs [`analyze_if_needed`] on a background task, so a first boot that has to
/// analyse a large database does not delay the server becoming ready.
pub fn spawn_analyze_if_needed(db: DatabaseConnection) {
    tokio::spawn(async move {
        if let Err(err) = analyze_if_needed(&db).await {
            tracing::warn!(error = %err, "query planner analysis failed");
        }
    });
}

/// The query planner works without statistics, but picks its indexes poorly.
/// `ANALYZE` is only run when the database has never been analysed; afterwards
/// `PRAGMA optimize` (on close) keeps the statistics fresh.
pub async fn analyze_if_needed(db: &DatabaseConnection) -> Result<(), DbErr> {
    let has_stats = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_stat1'".to_owned(),
        ))
        .await?
        .is_some();

    if has_stats {
        return Ok(());
    }

    let started = Instant::now();
    db.execute_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "ANALYZE".to_owned(),
    ))
    .await?;
    info!(
        elapsed_ms = started.elapsed().as_millis(),
        "no query planner statistics found, ANALYZE completed"
    );

    Ok(())
}
