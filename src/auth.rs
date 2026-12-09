//! Forward-auth guard for mutating endpoints.
//!
//! The APIs sit behind a reverse proxy that authenticates the user (Caddy with
//! caddy-security, Traefik, nginx with `auth_request`, ...) and forwards the
//! result as `Remote-User` / `Remote-Groups` headers. Every create, update and delete
//! request must come from a user in the configured admin group; reads stay
//! open.
//!
//! The rejection is deliberately generic: clients are told they lack access,
//! never which internal group name would grant it.

use std::future::Future;
use std::pin::Pin;

use axum::{
    extract::Request,
    http::{HeaderMap, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::error::ApiError;

/// Header the reverse proxy injects with the authenticated user's groups.
const GROUPS_HEADER: &str = "remote-groups";

/// How the guard is configured by each API.
#[derive(Debug, Clone, Copy)]
pub struct AuthConfig {
    /// Group a forward-auth user must belong to in order to mutate data.
    pub admin_group: &'static str,
    /// `POST` endpoints that only compute a result and never touch stored data;
    /// they stay public even though they use a mutating HTTP method.
    pub public_post_paths: &'static [&'static str],
}

impl AuthConfig {
    pub const fn new(admin_group: &'static str) -> Self {
        Self {
            admin_group,
            public_post_paths: &[],
        }
    }

    /// Marks `POST` paths that are read-only and need no authentication.
    pub const fn allow_public_post(mut self, paths: &'static [&'static str]) -> Self {
        self.public_post_paths = paths;
        self
    }
}

/// Middleware: rejects mutating requests unless `Remote-Groups` lists the
/// configured admin group. The proxy must strip these headers from incoming
/// client requests, otherwise a caller could set them itself.
pub fn require_admin(
    config: AuthConfig,
) -> impl Fn(Request, Next) -> Pin<Box<dyn Future<Output = Response> + Send>> + Clone + Send + 'static
{
    move |req, next| {
        Box::pin(async move {
            if !is_mutation(req.method())
                || config.public_post_paths.contains(&req.uri().path())
                || has_group(req.headers(), config.admin_group)
            {
                return next.run(req).await;
            }

            ApiError::forbidden().into_response()
        })
    }
}

fn is_mutation(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

/// `Remote-Groups` is a comma-separated list, e.g. `admins,<group>`.
fn has_group(headers: &HeaderMap, admin_group: &str) -> bool {
    headers
        .get_all(GROUPS_HEADER)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|group| group.trim() == admin_group)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(value: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(GROUPS_HEADER, HeaderValue::from_static(value));
        headers
    }

    #[test]
    fn accepts_group_in_comma_separated_list() {
        assert!(has_group(
            &headers("admins, service-admin"),
            "service-admin"
        ));
        assert!(has_group(&headers("service-admin"), "service-admin"));
    }

    #[test]
    fn rejects_missing_or_unrelated_groups() {
        assert!(!has_group(&HeaderMap::new(), "service-admin"));
        assert!(!has_group(&headers("admins,other-admin"), "service-admin"));
        assert!(!has_group(
            &headers("service-admin-reader"),
            "service-admin"
        ));
    }
}
