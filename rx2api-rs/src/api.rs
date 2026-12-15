//! Axum router — route/status/body parity with `server.py::Handler`.
//! Auth: when `RX2_API_TOKEN` set, all routes except `/health` require
//! `Authorization: Bearer <token>` (constant-time compare via `subtle`);
//! missing/invalid -> 401 `{"error":"unauthorized"}`. Empty token -> open
//! (config layer refuses non-loopback bind in that case).

use crate::models::{ClientsResponse, HealthResponse, RestartResponse, WanStats, WifiClientsResponse};
use crate::poller::{SharedCache, SharedClient};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;

#[derive(Clone)]
pub struct AppState {
    pub cache: SharedCache,
    pub client_slot: SharedClient,
    pub token: String,
    pub router_base: String,
}

#[allow(dead_code)]
pub const ROUTES: [&str; 6] = [
    "/health",
    "/clients",
    "/clients/{mac_or_ip}",
    "/wifi/clients",
    "/stats/wan",
    "POST /restart?confirm=true",
];

fn now_f64() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn token_ok(headers: &HeaderMap, expected: &str) -> bool {
    if expected.is_empty() {
        return true;
    }
    let got = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let want = format!("Bearer {expected}");
    // Constant-time over equal-length slices; length mismatch still compares
    // against itself-length dummy to avoid early-exit timing on length.
    let (a, b): (&[u8], &[u8]) = if got.len() == want.len() {
        (got.as_bytes(), want.as_bytes())
    } else {
        (got.as_bytes(), got.as_bytes())
    };
    let eq = a.ct_eq(b);
    eq.into() && got.len() == want.len()
}

async fn require_auth(State(state): State<AppState>, headers: HeaderMap, req: axum::http::Request<axum::body::Body>, next: Next) -> Response {
    if !token_ok(&headers, &state.token) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))).into_response();
    }
    next.run(req).await
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    let c = state.cache.read().await;
    let age = if c.last_ok > 0.0 {
        Some(((now_f64() - c.last_ok) * 10.0).round() / 10.0)
    } else {
        None
    };
    Json(HealthResponse {
        ok: true,
        router_base: state.router_base.clone(),
        clients: c.clients.len(),
        last_ok_age_s: age,
        error: c.error.clone(),
    })
}

async fn list_clients(State(state): State<AppState>) -> impl IntoResponse {
    let c = state.cache.read().await;
    Json(ClientsResponse { ts: c.ts, stale_error: c.error.clone(), clients: c.clients.clone() })
}

async fn wifi_clients(State(state): State<AppState>) -> impl IntoResponse {
    let c = state.cache.read().await;
    let wifi: Vec<_> = c.clients.iter().filter(|x| x.is_wireless()).cloned().collect();
    Json(WifiClientsResponse { ts: c.ts, clients: wifi })
}

async fn one_client(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    let key_l = key.to_lowercase();
    let c = state.cache.read().await;
    for cl in &c.clients {
        if cl.mac == key_l || cl.ip.as_deref() == Some(key.as_str()) {
            return Json(cl.clone()).into_response();
        }
    }
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": format!("client not found: {key}") })),
    )
        .into_response()
}

async fn wan_stats(State(state): State<AppState>) -> impl IntoResponse {
    let c = state.cache.read().await;
    let (mut up, mut down) = (0.0f64, 0.0f64);
    for cl in &c.clients {
        up += cl.up_bps;
        down += cl.down_bps;
    }
    Json(WanStats {
        ts: c.ts,
        sum_up_bps: up,
        sum_down_bps: down,
        device_count: c.clients.len(),
        note: "sum of per-device values; router-native WAN aggregate module not exposed in probed set",
    })
}

#[derive(Debug, Deserialize)]
pub struct RestartQuery {
    confirm: Option<String>,
}

async fn restart(State(state): State<AppState>, Query(q): Query<RestartQuery>) -> Response {
    if q.confirm.as_deref() != Some("true") {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "restart requires ?confirm=true" })),
        )
            .into_response();
    }
    let client = { state.client_slot.read().await.clone() };
    match client.reboot().await {
        Ok(raw) => Json(RestartResponse { restart: "sent", raw }).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub fn build_router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/clients", get(list_clients))
        .route("/clients/{key}", get(one_client))
        .route("/wifi/clients", get(wifi_clients))
        .route("/stats/wan", get(wan_stats))
        .route("/restart", post(restart))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    Router::new()
        .route("/health", get(health))
        .merge(protected)
        .with_state(state)
}


