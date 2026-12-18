//! Plumbing shared by the hypertr0phy database APIs: PostgreSQL pooling, logging,
//! locale negotiation, response caching, forward-auth and the JSON error
//! envelope.

pub mod auth;
pub mod cache;
pub mod database;
pub mod error;
pub mod extract;
pub mod http;
pub mod i18n;
pub mod locale;
pub mod logging;
pub mod server;
pub mod utils;
