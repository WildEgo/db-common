//! PostgreSQL connection tuning shared by the service databases.

use std::time::Duration;

use sea_orm::ConnectOptions;

/// Connection options with a bounded pool and connect timeout. Each API adds
/// its own schema bootstrap on top of the returned connection.
pub fn postgres_options(database_url: &str) -> ConnectOptions {
    let mut options = ConnectOptions::new(database_url);

    options
        .max_connections(10)
        .min_connections(1)
        .connect_timeout(Duration::from_secs(10))
        .sqlx_logging(false);

    options
}
