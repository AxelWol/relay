use axum::{Json, http::StatusCode, response::{IntoResponse, Response}};
use relay_federation::FedError;
use relay_proto::{ApiError, ErrorCode};
use relay_store::StoreError;

#[derive(Debug)]
pub struct Failure(pub StatusCode, pub ApiError);
pub type Answer<T> = Result<T, Failure>;

pub fn fail(code: ErrorCode, message: impl Into<String>) -> Failure {
    let status = match code {
        ErrorCode::BadRequest => StatusCode::BAD_REQUEST,
        ErrorCode::Unauthorized | ErrorCode::TotpRequired => StatusCode::UNAUTHORIZED,
        ErrorCode::Forbidden | ErrorCode::WrongCode | ErrorCode::ConfirmNeeded => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::Conflict | ErrorCode::ByGroup | ErrorCode::StaleEpoch => StatusCode::CONFLICT,
        ErrorCode::TooLarge | ErrorCode::StorageFull => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCode::RateLimited | ErrorCode::TooManyPeople => StatusCode::TOO_MANY_REQUESTS,
        ErrorCode::PeerUnavailable => StatusCode::BAD_GATEWAY,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    };
    Failure(status, ApiError { code, message: message.into() })
}
/// Details go to the log, never to the client.
pub fn internal(e: impl std::fmt::Display) -> Failure {
    tracing::error!(error = %e, "internal error");
    fail(ErrorCode::Internal, "something went wrong on the server")
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}
impl From<StoreError> for Failure {
    fn from(e: StoreError) -> Self {
        let code = match &e {
            StoreError::NotFound => ErrorCode::NotFound,
            StoreError::Forbidden(_) => ErrorCode::Forbidden,
            StoreError::Conflict(_) => ErrorCode::Conflict,
            StoreError::ByGroup => ErrorCode::ByGroup,
            StoreError::WrongCode => ErrorCode::WrongCode,
            StoreError::StaleEpoch(_) => ErrorCode::StaleEpoch,
            StoreError::TooMany(_) => ErrorCode::TooManyPeople,
            StoreError::NoSpace(_) => ErrorCode::StorageFull,
            StoreError::Invalid(_) => ErrorCode::BadRequest,
            StoreError::Db(_) | StoreError::Corrupt(_) | StoreError::Io(_) => return internal(e),
        };
        fail(code, e.to_string())
    }
}
impl From<FedError> for Failure {
    fn from(e: FedError) -> Self {
        match e {
            FedError::Refused(e) => fail(e.code, e.message),
            FedError::Unavailable(..) => {
                tracing::warn!(error = %e, "other server unavailable");
                fail(ErrorCode::PeerUnavailable, "the other server cannot be reached right now")
            }
            FedError::Signature | FedError::Replay => fail(ErrorCode::Unauthorized, e.to_string()),
        }
    }
}
