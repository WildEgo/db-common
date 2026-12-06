//! Locale negotiation from `Accept-Language`.
//!
//! The resolved locale is stored in the request extensions (for the `Locale`
//! extractor) and in a task-local scope (so error responses can translate
//! themselves without access to the request).

use std::convert::Infallible;
use std::future::Future;

use axum::{
    extract::{FromRequestParts, Request},
    http::{header, request::Parts},
    middleware::Next,
    response::Response,
};

/// Locales the APIs can answer in.
pub const SUPPORTED: &[&str] = &["en", "pt", "es", "fr"];
/// Fallback when the client asks for nothing supported.
pub const DEFAULT: &str = "en";

tokio::task_local! {
    static REQUEST_LOCALE: Locale;
}

/// Locale resolved from the `Accept-Language` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale(pub &'static str);

impl Locale {
    pub fn as_str(&self) -> &'static str {
        self.0
    }
}

impl Default for Locale {
    fn default() -> Self {
        Locale(DEFAULT)
    }
}

/// Locale of the request currently being handled, if any.
pub fn current() -> Locale {
    REQUEST_LOCALE
        .try_with(|locale| *locale)
        .unwrap_or_default()
}

/// Runs `future` with `locale` available to [`current`].
pub fn with_locale<F: Future>(locale: Locale, future: F) -> impl Future<Output = F::Output> {
    REQUEST_LOCALE.scope(locale, future)
}

/// Middleware: resolves the locale and stores it in request extensions.
pub async fn locale_middleware(mut req: Request, next: Next) -> Response {
    let locale = req
        .headers()
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_accept_language)
        .unwrap_or_default();

    req.extensions_mut().insert(locale);
    with_locale(locale, next.run(req)).await
}

/// Extractor: use `locale: Locale` as a handler argument.
impl<S> FromRequestParts<S> for Locale
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<Locale>()
            .copied()
            .unwrap_or_default())
    }
}

/// Picks the highest-q supported language, e.g. "pt-PT,pt;q=0.9,en;q=0.8" -> "pt".
fn parse_accept_language(value: &str) -> Option<Locale> {
    let mut candidates: Vec<(&str, f32)> = value
        .split(',')
        .filter_map(|part| {
            let mut it = part.trim().split(';');
            let tag = it.next()?.trim();
            if tag.is_empty() || tag == "*" {
                return None;
            }
            let q = it
                .find_map(|p| p.trim().strip_prefix("q="))
                .and_then(|q| q.trim().parse::<f32>().ok())
                .unwrap_or(1.0);
            (q > 0.0).then_some((tag, q))
        })
        .collect();

    // Stable sort: header order breaks ties.
    candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    candidates.into_iter().find_map(|(tag, _)| {
        let primary = tag.split(['-', '_']).next()?.to_ascii_lowercase();
        SUPPORTED
            .iter()
            .copied()
            .find(|l| *l == primary)
            .map(Locale)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_best_supported_language() {
        assert_eq!(
            parse_accept_language("pt-PT,pt;q=0.9,en;q=0.8"),
            Some(Locale("pt"))
        );
        assert_eq!(
            parse_accept_language("de;q=1.0,fr;q=0.5"),
            Some(Locale("fr"))
        );
        assert_eq!(parse_accept_language("*"), None);
        assert_eq!(parse_accept_language("de"), None);
    }
}
