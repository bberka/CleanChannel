//! Loopback-only HTTP API over the shared control state.

use crate::ops::{apply_eq_patch, core_error_parts, normalize_output, EqPatch};
use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use cleanchannel_core::{Core, CoreError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{Ipv4Addr, SocketAddr};

/// Fixed loopback interface used by the HTTP control API.
pub const LOOPBACK_HOST: Ipv4Addr = Ipv4Addr::LOCALHOST;
/// Default port used when settings do not override `api_port`.
pub const DEFAULT_API_PORT: u16 = 47831;

/// Build the complete API router. The caller decides the listener address,
/// but [`loopback_addr`] is the only supported production binding.
pub fn router(core: Core) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/state", get(state))
        .route("/v1/channels/{id}/volume", post(set_volume))
        .route("/v1/channels/{id}/mute", post(set_mute))
        .route("/v1/channels/{id}/output", post(set_output))
        .route("/v1/channels/{id}/eq", post(set_eq))
        .route("/v1/full-mute", post(set_full_mute))
        .route("/v1/full-off", post(set_full_off))
        .route("/v1/profiles/{id}/apply", post(apply_profile))
        .route("/v1/profiles", post(save_profile))
        .route("/v1/devices", get(list_devices))
        .route("/v1/tone", post(set_tone))
        .route("/v1/mic-preview", post(set_mic_preview))
        .with_state(core)
}

/// Compute the loopback socket address for a configured port.
pub fn loopback_addr(port: u16) -> SocketAddr {
    SocketAddr::from((LOOPBACK_HOST, port))
}

/// The port configured in the shared settings snapshot.
pub fn configured_port(core: &Core) -> u16 {
    let port = core.snapshot().settings.api_port;
    if port == 0 {
        DEFAULT_API_PORT
    } else {
        port
    }
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: ErrorBodyDetail,
}

#[derive(Debug, Serialize)]
struct ErrorBodyDetail {
    code: String,
    message: String,
}

fn error_response(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            error: ErrorBodyDetail {
                code: code.to_owned(),
                message: message.into(),
            },
        }),
    )
        .into_response()
}

fn core_error_response(error: &CoreError) -> Response {
    let (code, message) = core_error_parts(error);
    let status = match code {
        "unknown_channel" | "unknown_profile" => StatusCode::NOT_FOUND,
        "invalid_argument" => StatusCode::BAD_REQUEST,
        "configuration_error" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    error_response(status, code, message)
}

fn json_error(rejection: JsonRejection) -> Response {
    error_response(
        StatusCode::BAD_REQUEST,
        "invalid_request",
        rejection.body_text(),
    )
}

async fn health(State(core): State<Core>) -> Json<Value> {
    let snapshot = core.snapshot();
    Json(json!({
        "status": "ok",
        "service": "cleanchannel-control",
        "version": env!("CARGO_PKG_VERSION"),
        "api_port": snapshot.settings.api_port,
    }))
}

async fn state(State(core): State<Core>) -> Json<cleanchannel_core::Snapshot> {
    Json(core.snapshot())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeRequest {
    volume: f32,
}

async fn set_volume(
    State(core): State<Core>,
    Path(id): Path<String>,
    payload: Result<Json<VolumeRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let _ = core.reload_if_changed();
    match core.set_volume(&id, request.volume) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MuteRequest {
    muted: bool,
}

async fn set_mute(
    State(core): State<Core>,
    Path(id): Path<String>,
    payload: Result<Json<MuteRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let _ = core.reload_if_changed();
    match core.set_mute(&id, request.muted) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutputRequest {
    /// `null`, `""`, or `"none"` clears the selected output.
    output: Option<String>,
}

async fn set_output(
    State(core): State<Core>,
    Path(id): Path<String>,
    payload: Result<Json<OutputRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let output = normalize_output(request.output.as_deref());
    let _ = core.reload_if_changed();
    match core.set_output(&id, output) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

/// Accepts a full [`cleanchannel_core::EqSettings`] object or a partial patch
/// containing any of the EQ fields. Unknown fields are rejected.
async fn set_eq(
    State(core): State<Core>,
    Path(id): Path<String>,
    payload: Result<Json<EqPatch>, JsonRejection>,
) -> Response {
    let Json(patch) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let _ = core.reload_if_changed();
    match apply_eq_patch(&core, &id, patch) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ToggleRequest {
    #[serde(default)]
    value: Option<bool>,
    #[serde(default)]
    muted: Option<bool>,
    #[serde(default)]
    off: Option<bool>,
}

fn resolve_toggle(
    body: Option<ToggleRequest>,
    value_field: &str,
    alternate_field: &str,
) -> Result<bool, String> {
    let Some(request) = body else {
        // An absent body means "enable the recovery state".
        return Ok(true);
    };
    let control = if value_field == "muted" {
        request.muted
    } else {
        request.off
    };
    let _ = alternate_field;
    match (control, request.value) {
        (Some(control), Some(value)) if control != value => Ok(true),
        (Some(control), _) => Ok(control),
        (None, Some(value)) => Ok(value),
        (None, None) => Ok(true),
    }
}

async fn set_full_mute(
    State(core): State<Core>,
    payload: Result<Json<ToggleRequest>, JsonRejection>,
) -> Response {
    let body = match payload {
        Ok(Json(body)) => Some(body),
        Err(JsonRejection::MissingJsonContentType(_)) => None,
        Err(rejection) => return json_error(rejection),
    };
    let value = match resolve_toggle(body, "muted", "value") {
        Ok(value) => value,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, "invalid_request", message),
    };
    let _ = core.reload_if_changed();
    match core.set_full_mute(value) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

async fn set_full_off(
    State(core): State<Core>,
    payload: Result<Json<ToggleRequest>, JsonRejection>,
) -> Response {
    let body = match payload {
        Ok(Json(body)) => Some(body),
        Err(JsonRejection::MissingJsonContentType(_)) => None,
        Err(rejection) => return json_error(rejection),
    };
    let value = match resolve_toggle(body, "off", "value") {
        Ok(value) => value,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, "invalid_request", message),
    };
    let _ = core.reload_if_changed();
    match core.set_full_off(value) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

async fn apply_profile(State(core): State<Core>, Path(id): Path<String>) -> Response {
    let _ = core.reload_if_changed();
    match core.activate_profile(&id) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

async fn list_devices() -> Response {
    match cleanchannel_audio::enumerate_devices() {
        Ok(devices) => Json(devices).into_response(),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "device_error",
            error.to_string(),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToneRequest {
    channel: Option<String>,
}

async fn set_tone(
    State(core): State<Core>,
    payload: Result<Json<ToneRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let _ = core.reload_if_changed();
    match core.set_test_channel(request.channel) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MicPreviewRequest {
    enabled: bool,
}

async fn set_mic_preview(
    State(core): State<Core>,
    payload: Result<Json<MicPreviewRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let _ = core.reload_if_changed();
    match core.set_preview_mic(request.enabled) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

async fn save_profile(
    State(core): State<Core>,
    payload: Result<Json<cleanchannel_core::Profile>, JsonRejection>,
) -> Response {
    let Json(profile) = match payload {
        Ok(value) => value,
        Err(rejection) => return json_error(rejection),
    };
    let _ = core.reload_if_changed();
    match core.set_profile(profile) {
        Ok(()) => Json(core.snapshot()).into_response(),
        Err(error) => core_error_response(&error),
    }
}

/// Serve the API on `127.0.0.1:<settings.api_port>` until cancelled.
pub async fn serve(core: Core) -> anyhow::Result<()> {
    let port = configured_port(&core);
    let address = loopback_addr(port);
    let listener = tokio::net::TcpListener::bind(address).await?;
    let bound = listener.local_addr()?;
    tracing::info!(%bound, "CleanChannel control API listening on loopback");
    axum::serve(listener, router(core))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{header, Method, Request};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn send_json(app: Router, request: Request<Body>) -> (StatusCode, Value) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&bytes)}));
        (status, value)
    }

    fn json_request(method: Method, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[test]
    fn loopback_address_is_always_ipv4_loopback() {
        let address = loopback_addr(47831);
        assert!(address.ip().is_loopback());
        assert_eq!(address.to_string(), "127.0.0.1:47831");
        assert_ne!(loopback_addr(0).ip().to_string(), "0.0.0.0");
    }

    #[tokio::test]
    async fn health_is_ok_and_state_is_snapshot() {
        let app = router(Core::new(Default::default(), None));
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let health: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(health["status"], "ok");

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/state")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let state: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(state["settings"]["channels"]["sound"]["volume"], 0.8);
        assert_eq!(state["runtime"]["full_mute"], false);
    }

    #[tokio::test]
    async fn volume_and_mute_round_trip() {
        let app = router(Core::new(Default::default(), None));
        let (status, body) = send_json(
            app.clone(),
            json_request(
                Method::POST,
                "/v1/channels/sound/volume",
                json!({"volume": 0.35}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["settings"]["channels"]["sound"]["volume"], 0.35);

        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/sound/mute",
                json!({"muted": true}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["settings"]["channels"]["sound"]["muted"], true);
    }

    #[tokio::test]
    async fn invalid_volume_returns_structured_validation_error() {
        let app = router(Core::new(Default::default(), None));
        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/sound/volume",
                json!({"volume": 2.5}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], "invalid_argument");
        assert!(body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("volume"));
    }

    #[tokio::test]
    async fn malformed_json_is_rejected_with_error_envelope() {
        let app = router(Core::new(Default::default(), None));
        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/sound/volume",
                json!({"volume": "loud", "extra": true}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], "invalid_request");
    }

    #[tokio::test]
    async fn unknown_channel_is_not_found() {
        let app = router(Core::new(Default::default(), None));
        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/nope/volume",
                json!({"volume": 0.5}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "unknown_channel");
    }

    #[tokio::test]
    async fn output_none_clears_selection() {
        let app = router(Core::new(Default::default(), None));
        let (status, _) = send_json(
            app.clone(),
            json_request(
                Method::POST,
                "/v1/channels/chat/output",
                json!({"output": "Speakers"}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/chat/output",
                json!({"output": "none"}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body["settings"]["channels"]["chat"]["output"].is_null());
    }

    #[tokio::test]
    async fn eq_accepts_partial_patch_and_preserves_other_bands() {
        let app = router(Core::new(Default::default(), None));
        let (status, _) = send_json(
            app.clone(),
            json_request(
                Method::POST,
                "/v1/channels/game/eq",
                json!({"low_gain_db": 3.0, "mid_gain_db": -2.0}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/game/eq",
                json!({"enabled": false, "high_gain_db": 1.5}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let eq = &body["settings"]["channels"]["game"]["eq"];
        assert_eq!(eq["enabled"], false);
        assert_eq!(eq["low_gain_db"], 3.0);
        assert_eq!(eq["mid_gain_db"], -2.0);
        assert_eq!(eq["high_gain_db"], 1.5);
    }

    #[tokio::test]
    async fn eq_rejects_out_of_range_gain() {
        let app = router(Core::new(Default::default(), None));
        let (status, body) = send_json(
            app,
            json_request(
                Method::POST,
                "/v1/channels/game/eq",
                json!({"high_gain_db": 100.0}),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], "invalid_argument");
    }

    #[tokio::test]
    async fn full_mute_and_full_off_toggle() {
        let app = router(Core::new(Default::default(), None));

        let (status, body) = send_json(
            app.clone(),
            json_request(Method::POST, "/v1/full-mute", json!({"muted": true})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["runtime"]["full_mute"], true);

        let (status, body) = send_json(
            app.clone(),
            json_request(Method::POST, "/v1/full-mute", json!({"muted": false})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["runtime"]["full_mute"], false);

        let (status, body) = send_json(
            app.clone(),
            json_request(Method::POST, "/v1/full-off", json!({"off": true})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["runtime"]["full_off"], true);

        // Empty POST enables the recovery state.
        let (status, body) = send_json(
            app,
            Request::builder()
                .method(Method::POST)
                .uri("/v1/full-off")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["runtime"]["full_off"], true);
    }

    #[tokio::test]
    async fn apply_profile_updates_channel_settings_and_unknown_is_404() {
        let mut settings = cleanchannel_core::Settings::default();
        let mut desired = cleanchannel_core::ChannelSettings {
            volume: 0.2,
            muted: true,
            eq: cleanchannel_core::EqSettings::default(),
            output: Some("Headphones".into()),
        };
        desired.eq.low_gain_db = 4.0;
        settings.profiles.insert(
            "game".into(),
            cleanchannel_core::Profile {
                id: "game".into(),
                name: "Game".into(),
                executable: Some("game.exe".into()),
                priority: 0,
                enabled: true,
                channels: std::collections::BTreeMap::from([("sound".into(), desired)]),
            },
        );
        let app = router(Core::new(settings, None));

        let (status, body) = send_json(
            app.clone(),
            Request::builder()
                .method(Method::POST)
                .uri("/v1/profiles/game/apply")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["settings"]["active_profile"], "game");
        assert_eq!(body["runtime"]["active_profile"], "game");
        assert_eq!(body["settings"]["channels"]["sound"]["volume"], 0.2);

        let (status, body) = send_json(
            app,
            Request::builder()
                .method(Method::POST)
                .uri("/v1/profiles/missing/apply")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "unknown_profile");
    }
}
