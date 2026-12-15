//! Background poller — parity with `server.py::poller`:
//! success -> sleep POLL_S, backoff reset to 5; failure -> drop session,
//! fresh client, sleep backoff (5,10,20,... capped 120).

use crate::client::Rx2Client;
use crate::models::{normalize, ApiClient};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;
use tracing::warn;

#[derive(Debug, Clone)]
pub struct CacheState {
    pub clients: Vec<ApiClient>,
    pub raw: Option<Value>,
    pub ts: f64,
    pub error: Option<String>,
    pub last_ok: f64,
}

impl Default for CacheState {
    fn default() -> Self {
        CacheState { clients: Vec::new(), raw: None, ts: 0.0, error: None, last_ok: 0.0 }
    }
}

fn now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub type SharedCache = Arc<RwLock<CacheState>>;
pub type SharedClient = Arc<RwLock<Arc<Rx2Client>>>;

pub async fn run_poller(
    client_slot: SharedClient,
    cache: SharedCache,
    poll_s: u64,
    base: String,
    user: String,
    password: String,
) {
    let mut backoff: u64 = 5;
    loop {
        let client = { client_slot.read().await.clone() };
        match client.device_list().await {
            Ok(raw) => {
                let clients = normalize(&raw);
                let now = now_f64();
                let mut c = cache.write().await;
                c.clients = clients;
                c.raw = Some(raw);
                c.ts = now;
                c.error = None;
                c.last_ok = now;
                drop(c);
                backoff = 5;
                tokio::time::sleep(Duration::from_secs(poll_s)).await;
            }
            Err(e) => {
                let msg = e.to_string();
                warn!("poll error: {msg}");
                {
                    let mut c = cache.write().await;
                    c.error = Some(msg);
                }
                // Fresh client object avoids wedged session/cookie state (Python parity).
                let fresh = Arc::new(Rx2Client::new(&base, &user, &password));
                {
                    let mut slot = client_slot.write().await;
                    *slot = fresh;
                }
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(120);
            }
        }
    }
}
