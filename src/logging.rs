//! Process-wide logging setup.
//!
//! Logging is configured once from `RUST_LOG` (falling back to a default that
//! enables the given crate target and `tower-http` request traces) so both the
//! service's events and the HTTP traces reach the same subscriber.

use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

/// Installs the global subscriber. `crate_target` is the crate's `tracing`
/// target, e.g. `food_db`, enabled at `debug` unless `RUST_LOG` says otherwise.
/// Calling it more than once is harmless: later calls are ignored.
pub fn init(crate_target: &str) {
    let default_filter = format!("warn,{crate_target}=debug,tower_http=debug");
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_target(true))
        .try_init();
}
