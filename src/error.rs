//! The JSON error envelope shared by the APIs.
//!
//! Every failure becomes `{"error": "<localized message>", "code": "<stable code>"}`.
//! The message is translated with the request's locale; technical details are
//! kept for the logs and never leak implementation specifics (role names,
//! entity names, SQL) to the caller.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use tracing::{debug, error};

use crate::locale::{self, Locale};

/// Class of failure. Also the machine-readable `code` sent to clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiErrorKind {
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    BadGateway,
    ServiceUnavailable,
    Internal,
}

impl ApiErrorKind {
    pub fn status(self) -> StatusCode {
        match self {
            ApiErrorKind::BadRequest => StatusCode::BAD_REQUEST,
            ApiErrorKind::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiErrorKind::Forbidden => StatusCode::FORBIDDEN,
            ApiErrorKind::NotFound => StatusCode::NOT_FOUND,
            ApiErrorKind::Conflict => StatusCode::CONFLICT,
            ApiErrorKind::BadGateway => StatusCode::BAD_GATEWAY,
            ApiErrorKind::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            ApiErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ApiErrorKind::BadRequest => "bad_request",
            ApiErrorKind::Unauthorized => "unauthorized",
            ApiErrorKind::Forbidden => "forbidden",
            ApiErrorKind::NotFound => "not_found",
            ApiErrorKind::Conflict => "conflict",
            ApiErrorKind::BadGateway => "bad_gateway",
            ApiErrorKind::ServiceUnavailable => "service_unavailable",
            ApiErrorKind::Internal => "internal",
        }
    }

    /// Localized, user-facing message. Deliberately generic: the caller learns
    /// what kind of failure happened, not which internal rule or role caused it.
    fn message(self, locale: Locale) -> &'static str {
        use ApiErrorKind::*;

        match locale.as_str() {
            "pt" => match self {
                BadRequest => "O pedido é inválido",
                Unauthorized => "Precisa de iniciar sessão",
                Forbidden => "Não tem acesso a este recurso",
                NotFound => "O recurso pedido não foi encontrado",
                Conflict => "O recurso já existe",
                BadGateway => "Um serviço externo falhou",
                ServiceUnavailable => "O serviço está temporariamente indisponível",
                Internal => "Algo correu mal",
            },
            "es" => match self {
                BadRequest => "La solicitud no es válida",
                Unauthorized => "Debes iniciar sesión",
                Forbidden => "No tienes acceso a este recurso",
                NotFound => "No se encontró el recurso solicitado",
                Conflict => "El recurso ya existe",
                BadGateway => "Un servicio externo falló",
                ServiceUnavailable => "El servicio no está disponible temporalmente",
                Internal => "Algo salió mal",
            },
            "fr" => match self {
                BadRequest => "La requête est invalide",
                Unauthorized => "Vous devez vous connecter",
                Forbidden => "Vous n'avez pas accès à cette ressource",
                NotFound => "La ressource demandée est introuvable",
                Conflict => "La ressource existe déjà",
                BadGateway => "Un service en amont a échoué",
                ServiceUnavailable => "Le service est temporairement indisponible",
                Internal => "Une erreur est survenue",
            },
            _ => match self {
                BadRequest => "The request is invalid",
                Unauthorized => "You need to sign in",
                Forbidden => "You do not have access to this resource",
                NotFound => "The requested resource was not found",
                Conflict => "The resource already exists",
                BadGateway => "An upstream service failed",
                ServiceUnavailable => "The service is temporarily unavailable",
                Internal => "Something went wrong",
            },
        }
    }
}

/// An API failure with a localized response body.
#[derive(Debug)]
pub struct ApiError {
    kind: ApiErrorKind,
    /// Technical context for the logs; never serialized.
    detail: Option<String>,
}

impl ApiError {
    pub fn new(kind: ApiErrorKind) -> Self {
        Self { kind, detail: None }
    }

    pub fn bad_request() -> Self {
        Self::new(ApiErrorKind::BadRequest)
    }

    pub fn unauthorized() -> Self {
        Self::new(ApiErrorKind::Unauthorized)
    }

    pub fn forbidden() -> Self {
        Self::new(ApiErrorKind::Forbidden)
    }

    pub fn not_found() -> Self {
        Self::new(ApiErrorKind::NotFound)
    }

    pub fn conflict() -> Self {
        Self::new(ApiErrorKind::Conflict)
    }

    pub fn bad_gateway() -> Self {
        Self::new(ApiErrorKind::BadGateway)
    }

    pub fn service_unavailable() -> Self {
        Self::new(ApiErrorKind::ServiceUnavailable)
    }

    pub fn internal() -> Self {
        Self::new(ApiErrorKind::Internal)
    }

    /// Attaches technical context, which is logged but not returned.
    pub fn with_detail(self, detail: impl Into<String>) -> Self {
        Self {
            detail: Some(detail.into()),
            ..self
        }
    }

    pub fn kind(&self) -> ApiErrorKind {
        self.kind
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let detail = self.detail.as_deref().unwrap_or_default();

        if self.kind == ApiErrorKind::Internal {
            error!(code = self.kind.code(), detail, "request failed");
        } else {
            debug!(code = self.kind.code(), detail, "request failed");
        }

        let body = json!({
            "error": self.kind.message(locale::current()),
            "code": self.kind.code(),
        });

        (self.kind.status(), Json(body)).into_response()
    }
}

impl From<sea_orm::DbErr> for ApiError {
    fn from(err: sea_orm::DbErr) -> Self {
        match err {
            sea_orm::DbErr::RecordNotFound(_) => ApiError::not_found().with_detail(err.to_string()),
            sea_orm::DbErr::Custom(msg) => ApiError::bad_request().with_detail(msg),
            other => {
                let message = other.to_string();

                if message.contains("UNIQUE constraint failed") {
                    ApiError::conflict().with_detail(message)
                } else if message.contains("FOREIGN KEY constraint failed") {
                    ApiError::bad_request().with_detail(message)
                } else {
                    ApiError::internal().with_detail(message)
                }
            }
        }
    }
}

/// Failure modes of a create, update or delete operation. Services map these
/// onto `400`, `404` and `409` responses through the [`ApiError`] conversion.
#[derive(Debug, thiserror::Error)]
pub enum MutationError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error(transparent)]
    Db(#[from] sea_orm::DbErr),
}

impl From<MutationError> for ApiError {
    fn from(err: MutationError) -> Self {
        match err {
            MutationError::NotFound(msg) => ApiError::not_found().with_detail(msg),
            MutationError::Invalid(msg) => ApiError::bad_request().with_detail(msg),
            MutationError::Conflict(msg) => ApiError::conflict().with_detail(msg),
            MutationError::Db(err) => err.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_translated() {
        assert_eq!(
            ApiErrorKind::Forbidden.message(Locale("en")),
            "You do not have access to this resource"
        );
        assert_eq!(
            ApiErrorKind::Forbidden.message(Locale("pt")),
            "Não tem acesso a este recurso"
        );
        assert_eq!(
            ApiErrorKind::NotFound.message(Locale("fr")),
            "La ressource demandée est introuvable"
        );
        assert_eq!(
            ApiErrorKind::Internal.message(Locale("es")),
            "Algo salió mal"
        );
    }
}
