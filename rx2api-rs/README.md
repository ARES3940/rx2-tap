# RX2 Pro API — Rust port (`rx2api-rs`)

Lightweight Axum port of the Python service in `legacy/python/`. Same API
and protocol; deploy files are in `../deploy/`.

## Build & run

```bash
cd rx2api-rs
cargo build --release
export RX2_PASS='router admin password'
export RX2_API_TOKEN='pick-a-token'        # required for non-loopback bind
./target/release/rx2api-rs
```

Binary: ~1.8 MB stripped (musl). Idle RSS measured ~1.7 MB (`VmRSS`), 1 thread.

## Config (identical env names/defaults to Python)

| Env | Default | Meaning |
|---|---|---|
| `RX2_PASS` | — | router admin password (required; exit 2 if empty) |
| `RX2_BASE` | `http://192.168.0.1` | router base URL — **HTTP-only**; `https://` is rejected at startup (exit 2) |
| `RX2_USER` | `admin` | router user |
| `RX2_POLL_S` | `3` (clamped 1–15) | router poll interval |
| `RX2_HOST` / `RX2_PORT` | `0.0.0.0` / `8080` | API bind |
| `RX2_API_TOKEN` | empty = no auth | `Authorization: Bearer <token>` |

One intentional deviation: non-loopback bind with empty token is **refused**
(exit 2). Python binds with a WARN. Loopback without token still allowed.

Runtime is single-threaded (`#[tokio::main(flavor = "current_thread")]`,
tokio `rt` feature only — no `rt-multi-thread`). The HTTP client is
plaintext-only: reqwest is built with `default-features = false` and only
`cookies` + `json` features. There is **no TLS stack at all** in the graph
(no `rustls`, `ring`, `aws-lc-rs`, `webpki`, `openssl`, or `native-tls`) —
see Production deployment below. The router is reached over plaintext LAN
HTTP, so TLS buys nothing here and costs ~1 MB of binary.

## API parity

Same routes, status codes, JSON field names/types as the Python `legacy/python/rx2api/server.py`:

| Route | Behavior |
|---|---|
| `GET /health` | public; `{ok,router_base,clients,last_ok_age_s,error}` |
| `GET /clients` | `{ts,stale_error,clients:[...]}`; 401 `{"error":"unauthorized"}` without valid Bearer |
| `GET /clients/{mac_or_ip}` | single client or 404 `{"error":"client not found: <key>"}` |
| `GET /wifi/clients` | `connect_type ∉ {wire,wired,ethernet}` |
| `GET /stats/wan` | sums of per-device `up_bps/down_bps` + count + note |
| `POST /restart?confirm=true` | 400 without confirm; 200 `{"restart":"sent","raw":...}`; router error → 502 |

Speed units identical: router KB/s integers ×8000 → `up_bps/down_bps`;
`up_raw_kbps/down_raw_kbps` keep raw strings. No smoothing (Python has none;
firmware refreshes counters in ~15–20 s bursts).

## Tests

```bash
cargo test            # crypto vectors + mock-router integration (restart = mock only)
cargo clippy --all-targets -- -D warnings
```

Integration tests spin a wiremock RX2 router (login+cookie, encrypted
`deviceList`, HTML-throttle detection, auth 401/200, route parity, restart
400/200 against mock). **The real router is never rebooted by tests.**

## Production deployment

### Static cross-builds (musl, zero C deps)

```bash
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
# Requires zig + cargo-zigbuild on the build host:
cargo zigbuild --release --target x86_64-unknown-linux-musl
cargo zigbuild --release --target aarch64-unknown-linux-musl
```

Artifacts (both verified statically linked, stripped):

| Target | Path | Size |
|---|---|---|
| x86_64 musl | `target/x86_64-unknown-linux-musl/release/rx2api-rs` | 1.8 MB |
| aarch64 musl | `target/aarch64-unknown-linux-musl/release/rx2api-rs` | 1.7 MB |

HTTP-only build: `cargo tree | grep -iE 'rustls|ring|aws-lc|webpki|openssl|native-tls'`
returns nothing (production edges included). Previously this build carried a
pure-Rust TLS stack via `rustls-tls` (~15 crates); removing it was the single
largest size/RSS win. `https://` in `RX2_BASE` is rejected at startup.

### systemd

No OpenSSL/glibc runtime dependency with the musl binary. Env file shape stays
`/etc/rx2api.env`, mode 600:

```ini
[Service]
Type=simple
EnvironmentFile=/etc/rx2api.env
ExecStart=/opt/rx2api/rx2api-rs
Restart=on-failure
RestartSec=5
KillSignal=SIGTERM
TimeoutStopSec=10
```

`SIGTERM` and `SIGINT` are both handled by
`axum::serve(...).with_graceful_shutdown`; the poller task is aborted in the
shutdown future. Verified: `kill -TERM <pid>` ⇒ exit code 0 in ~1 ms (both
gnu and musl builds). `systemctl stop` needs no timeout override.

Token/password via env only — never in repo or logs (error enum carries no
credential material; no log statement prints password/token/sign/stok/cookie).
