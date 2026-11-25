pub mod error;
mod routes;
mod runtime;
pub mod sse;
mod state;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};

pub use error::ApiError;
pub use runtime::RuntimeConfig;
pub use state::{AppState, RETENTION_PERIOD, TICK_PERIOD};

pub const MAX_BODY_BYTES: usize = 64 * 1024;
pub const MAX_URI_BYTES: usize = 2 * 1024;
pub const SSE_QUEUE_CAPACITY: usize = 256;

const CORS_ALLOW_METHODS: &str = "GET, POST, DELETE, OPTIONS";
const CORS_ALLOW_HEADERS: &str = "Authorization, Content-Type, Last-Event-ID";
const CORS_MAX_AGE_SECONDS: &str = "600";

pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(routes::health))
        .route("/health/live", get(routes::health_live))
        .route("/health/ready", get(routes::health_ready))
        .route("/state", get(routes::state))
        .route("/models", get(routes::models))
        .route(
            "/missions",
            get(routes::list_missions).post(routes::create_mission),
        )
        .route("/missions/{id}", get(routes::get_mission))
        .route("/missions/{id}/start", post(routes::start_mission))
        .route("/missions/{id}/messages", post(routes::post_message))
        .route("/missions/{id}/transcript", get(routes::transcript))
        .route("/missions/{id}/pause", post(routes::pause_mission))
        .route("/missions/{id}/resume", post(routes::resume_mission))
        .route("/missions/{id}/cancel", post(routes::cancel_mission))
        .route("/missions/{id}/stream", get(routes::stream))
        .route("/events", get(routes::events))
        .route("/nodes/{id}/retry", post(routes::retry_node))
        .route("/nodes/{id}/abort", post(routes::abort_node))
        .route("/approvals/{id}", get(routes::get_approval))
        .route("/approvals/{id}", post(routes::decide_approval))
        .route("/worktrees", get(routes::list_worktrees))
        .route("/worktrees/{id}/status", get(routes::worktree_status))
        .route("/worktrees/{id}/diff", get(routes::worktree_diff))
        .route("/worktrees/{id}/merge", post(routes::merge_worktree))
        .route("/artifacts/{id}", get(routes::get_artifact))
        .route(
            "/routines",
            get(routes::list_routines).post(routes::create_routine),
        )
        .route(
            "/routines/{id}",
            post(routes::update_routine).delete(routes::delete_routine),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            api_guard,
        ));

    Router::new()
        .nest("/api", api)
        .route("/", get(index))
        .route("/index.html", get(index))
        .with_state(state)
}

async fn index() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(include_str!("../web/index.html").to_owned()))
        .expect("valid html response")
}

async fn api_guard(State(state): State<AppState>, request: Request<Body>, next: Next) -> Response {
    let uri = request.uri().to_string();
    if uri.len() > MAX_URI_BYTES {
        return json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "request URI exceeds 2 KiB",
        );
    }

    let origin = request.headers().get(header::ORIGIN).cloned();
    if let Some(origin) = origin.as_ref() {
        if !origin_allowed(origin, &state) {
            return json_error(
                StatusCode::FORBIDDEN,
                "origin_forbidden",
                "origin is not allowed",
            );
        }
    }

    // CORS preflight never carries Authorization. Handle it before the token
    // check so a valid Tauri origin can complete the browser preflight.
    if matches!(request.method(), &Method::OPTIONS) {
        if let Some(origin) = origin.as_ref() {
            return preflight_response(origin);
        }
    }

    if !is_health_probe(request.uri().path()) {
        if let Some(expected) = state.token() {
            if !bearer_token_matches(request.headers().get(header::AUTHORIZATION), expected) {
                return with_cors(
                    json_error(
                        StatusCode::UNAUTHORIZED,
                        "unauthorized",
                        "missing or invalid bearer token",
                    ),
                    origin.as_ref(),
                );
            }
        }
    }

    if is_write(request.method()) {
        if let Some(content_length) = request.headers().get(header::CONTENT_LENGTH) {
            if let Ok(length) = content_length.to_str().unwrap_or("0").parse::<usize>() {
                if length > MAX_BODY_BYTES {
                    return with_cors(
                        json_error(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "payload_too_large",
                            "request body exceeds 64 KiB",
                        ),
                        origin.as_ref(),
                    );
                }
            }
        }
        if !is_json_content_type(request.headers().get(header::CONTENT_TYPE)) {
            return with_cors(
                json_error(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "unsupported_media_type",
                    "write requests must use application/json",
                ),
                origin.as_ref(),
            );
        }
    }

    let mut response = next.run(request).await.into_response();
    response.headers_mut().insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    if let Some(origin) = origin.as_ref() {
        apply_cors_headers(response.headers_mut(), origin);
    }
    response
}

fn is_write(method: &Method) -> bool {
    matches!(
        method,
        &Method::POST | &Method::PUT | &Method::PATCH | &Method::DELETE
    )
}

fn is_json_content_type(value: Option<&HeaderValue>) -> bool {
    value
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            let value = value.split(';').next().unwrap_or("").trim();
            value == "application/json"
        })
}

fn origin_allowed(origin: &HeaderValue, state: &AppState) -> bool {
    origin_matches(origin, state.port)
}

fn origin_matches(origin: &HeaderValue, expected_port: u16) -> bool {
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let Ok(uri) = origin.parse::<axum::http::Uri>() else {
        return false;
    };
    let Some(scheme) = uri.scheme_str() else {
        return false;
    };
    let Some(host) = uri.host() else {
        return false;
    };
    let host_allowed = match scheme {
        "tauri" => host == "localhost",
        "http" | "https" => matches!(
            host,
            "127.0.0.1" | "localhost" | "::1" | "[::1]" | "tauri.localhost"
        ),
        _ => false,
    };
    if !host_allowed {
        return false;
    }
    if let Some(port) = uri.port_u16() {
        port == expected_port
    } else {
        true
    }
}

fn is_health_probe(path: &str) -> bool {
    matches!(
        path,
        "/health/live" | "/health/ready" | "/api/health/live" | "/api/health/ready"
    )
}

fn preflight_response(origin: &HeaderValue) -> Response {
    let mut response = Response::builder()
        .status(StatusCode::NO_CONTENT)
        .body(Body::empty())
        .expect("valid preflight response");
    apply_cors_headers(response.headers_mut(), origin);
    response
}

fn with_cors(mut response: Response, origin: Option<&HeaderValue>) -> Response {
    if let Some(origin) = origin {
        apply_cors_headers(response.headers_mut(), origin);
    }
    response
}

fn apply_cors_headers(headers: &mut HeaderMap, origin: &HeaderValue) {
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static(CORS_ALLOW_METHODS),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(CORS_ALLOW_HEADERS),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static(CORS_MAX_AGE_SECONDS),
    );
}

fn bearer_token_matches(header: Option<&HeaderValue>, expected: &str) -> bool {
    let Some(value) = header.and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Some((scheme, token)) = value.split_once(' ') else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return false;
    }
    constant_time_eq(token.trim().as_bytes(), expected.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (left_byte, right_byte) in left.iter().zip(right) {
        difference |= *left_byte ^ *right_byte;
    }
    difference == 0
}

fn json_error(status: StatusCode, code: &'static str, message: &str) -> Response {
    json_response(
        status,
        json!({
            "error": {
                "code": code,
                "message": message,
                "details": {},
            }
        }),
    )
}

pub fn json_response(status: StatusCode, body: Value) -> Response {
    let bytes = serde_json::to_vec(&body).expect("json value serializes");
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(bytes))
        .expect("valid response")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_accepts_tauri_and_loopback_hosts() {
        for origin in [
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "http://127.0.0.1",
            "https://localhost",
            "http://localhost:8765",
            "http://[::1]:8765",
        ] {
            assert!(
                origin_matches(&HeaderValue::from_static(origin), 8765),
                "{origin} should be allowed"
            );
        }
    }

    #[test]
    fn origin_rejects_unknown_schemes_hosts_and_ports() {
        for origin in [
            "https://evil.example",
            "http://tauri.localhost.evil",
            "tauri://evil",
            "tauri://localhost.evil",
            "file://localhost",
            "http://127.0.0.1:9999",
            "http://localhost:9999",
            "not a uri",
        ] {
            assert!(
                !origin_matches(&HeaderValue::from_static(origin), 8765),
                "{origin} should be rejected"
            );
        }
    }

    #[test]
    fn bearer_matching_is_exact_and_scheme_insensitive() {
        let bearer = HeaderValue::from_static("Bearer s3cret");
        let lower = HeaderValue::from_static("bearer s3cret");
        let basic = HeaderValue::from_static("Basic s3cret");
        let wrong = HeaderValue::from_static("Bearer other");

        assert!(bearer_token_matches(Some(&bearer), "s3cret"));
        assert!(bearer_token_matches(Some(&lower), "s3cret"));
        assert!(!bearer_token_matches(Some(&basic), "s3cret"));
        assert!(!bearer_token_matches(Some(&wrong), "s3cret"));
        assert!(!bearer_token_matches(None, "s3cret"));
    }

    #[test]
    fn health_probe_paths_are_limited_to_live_and_ready() {
        for path in [
            "/health/live",
            "/health/ready",
            "/api/health/live",
            "/api/health/ready",
        ] {
            assert!(is_health_probe(path), "{path}");
        }
        for path in ["/health", "/api/health", "/api/state", "/api/health/live/x"] {
            assert!(!is_health_probe(path), "{path}");
        }
    }
}
