//! RX2 Pro API (Rust port) — bootstrap, poller spawn, graceful shutdown.
//! Parity: `rx2api/server.py` routes/env; `rx2api/rx2client.py` protocol.

use rx2api_rs::{api, client, config, poller};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing_subscriber::EnvFilter;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let cfg = config::Config::from_env();

    let router_client = Arc::new(client::Rx2Client::new(&cfg.base, &cfg.user, &cfg.password));
    let client_slot: poller::SharedClient = Arc::new(RwLock::new(router_client));
    let cache: poller::SharedCache = Arc::new(RwLock::new(poller::CacheState::default()));

    let poller_handle = tokio::spawn(poller::run_poller(
        client_slot.clone(),
        cache.clone(),
        cfg.poll_s,
        cfg.base.clone(),
        cfg.user.clone(),
        cfg.password.clone(),
    ));

    let state = api::AppState {
        cache: cache.clone(),
        client_slot: client_slot.clone(),
        token: cfg.token.clone(),
        router_base: cfg.base.clone(),
    };
    let app = api::build_router(state);

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| {
            tracing::error!("bind {addr} failed: {e}");
            std::process::exit(1);
        });
    tracing::info!("rx2api-rs listening on {addr} poll={}s base={}", cfg.poll_s, cfg.base);

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let ctrl_c = async {
                tokio::signal::ctrl_c().await.ok();
            };
            #[cfg(unix)]
            let term = async {
                use tokio::signal::unix::{signal, SignalKind};
                if let Ok(mut s) = signal(SignalKind::terminate()) {
                    s.recv().await;
                }
            };
            #[cfg(not(unix))]
            let term = std::future::pending::<()>();
            tokio::select! {
                _ = ctrl_c => {}
                _ = term => {}
            }
            poller_handle.abort();
        })
        .await
        .ok();
}
