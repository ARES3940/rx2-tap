//! Serde models — router payloads (input, loose) and API responses (exact Python schema).

use serde::Serialize;
use serde_json::Value;

// Router payloads are parsed loosely as serde_json::Value (Python parity:
// normalize() reads fields defensively). offlineList/guestList intentionally
// dropped — only onlineList is flattened.

// ---------- API responses (field names/types match server.py normalize + handlers) ----------

#[derive(Debug, Serialize, Clone)]
pub struct ApiClient {
    pub ip: Option<String>,
    pub mac: String,
    pub hostname: Option<String>,
    pub manufacturer: Option<String>,
    pub connect_type: Option<String>,
    pub device_rate_mbps: Option<Value>,
    pub rssi: Option<String>,
    pub up_bps: f64,
    pub down_bps: f64,
    pub up_raw_kbps: Option<String>,
    pub down_raw_kbps: Option<String>,
    pub up_limit: Option<Value>,
    pub down_limit: Option<Value>,
    pub control_en: Option<bool>,
    pub connect_time_s: Option<String>,
    pub access_en: Option<bool>,
}

impl ApiClient {
    /// Mirror Python `normalize()` + `router upSpeed/downSpeed are KB/s` comment:
    /// `up_bps = float(upSpeed) * 8000`, unparseable -> 0.0, mac lowercased.
    pub fn from_raw(c: &Value) -> Self {
        let get_str = |k: &str| c.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
        let rate = |k: &str| -> f64 {
            match c.get(k) {
                Some(v) => v
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| v.as_f64())
                    .unwrap_or(0.0),
                None => 0.0,
            }
        };
        ApiClient {
            ip: get_str("ip"),
            mac: get_str("mac").unwrap_or_default().to_lowercase(),
            hostname: get_str("hostname"),
            manufacturer: get_str("manufacturer"),
            connect_type: get_str("connectType"),
            device_rate_mbps: c.get("deviceRate").cloned(),
            rssi: c.get("rssi").and_then(|v| v.as_str()).map(|s| s.to_string()),
            up_bps: rate("upSpeed") * 8000.0,
            down_bps: rate("downSpeed") * 8000.0,
            up_raw_kbps: c.get("upSpeed").and_then(|v| v.as_str()).map(|s| s.to_string()),
            down_raw_kbps: c.get("downSpeed").and_then(|v| v.as_str()).map(|s| s.to_string()),
            up_limit: c.get("upLimit").cloned(),
            down_limit: c.get("downLimit").cloned(),
            control_en: c.get("controlEn").and_then(|v| v.as_bool()),
            connect_time_s: c.get("connectTime").and_then(|v| v.as_str()).map(|s| s.to_string()),
            access_en: c.get("accessEn").and_then(|v| v.as_bool()),
        }
    }

    pub fn is_wireless(&self) -> bool {
        match &self.connect_type {
            None => true, // Python: (None or "").lower() not in (...) -> wireless
            Some(t) => !matches!(t.to_lowercase().as_str(), "wire" | "wired" | "ethernet"),
        }
    }
}

pub fn normalize(raw: &Value) -> Vec<ApiClient> {
    let mut out = Vec::new();
    if let Some(nodes) = raw.get("deviceList").and_then(|v| v.as_array()) {
        for node in nodes {
            if let Some(list) = node.get("onlineList").and_then(|v| v.as_array()) {
                for c in list {
                    out.push(ApiClient::from_raw(c));
                }
            }
        }
    }
    out
}

// ---------- handler envelopes ----------

#[derive(Debug, Serialize)]
pub struct ClientsResponse {
    pub ts: f64,
    pub stale_error: Option<String>,
    pub clients: Vec<ApiClient>,
}

#[derive(Debug, Serialize)]
pub struct WifiClientsResponse {
    pub ts: f64,
    pub clients: Vec<ApiClient>,
}

#[derive(Debug, Serialize)]
pub struct WanStats {
    pub ts: f64,
    pub sum_up_bps: f64,
    pub sum_down_bps: f64,
    pub device_count: usize,
    pub note: &'static str,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub ok: bool,
    pub router_base: String,
    pub clients: usize,
    pub last_ok_age_s: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RestartResponse {
    pub restart: &'static str,
    pub raw: Value,
}
