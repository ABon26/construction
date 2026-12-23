//! The ways a request can fail, and the JSON the browser gets for each.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

#[derive(Debug)]
pub enum Failure {
    Bad(String),
    NotFound,
    Server(String),
}

pub type Res<T> = Result<T, Failure>;

pub fn bad<T>(message: &str) -> Res<T> {
    Err(Failure::Bad(message.to_string()))
}

impl From<rusqlite::Error> for Failure {
    fn from(problem: rusqlite::Error) -> Self {
        Failure::Server(format!("database: {problem}"))
    }
}

pub fn error_response(message: &str, status: StatusCode) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Failure::Bad(message) => error_response(&message, StatusCode::BAD_REQUEST),
            Failure::NotFound => error_response("That is no longer there. Reload the page.", StatusCode::NOT_FOUND),
            Failure::Server(detail) => {
                eprintln!("error: {detail}");
                error_response("Something went wrong on the server.", StatusCode::INTERNAL_SERVER_ERROR)
            }
        }
    }
}
