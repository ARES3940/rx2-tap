<p align="center">
  <img src="assets/icon.svg" alt="rx2-tap logo" width="108" height="108" />
</p>

<h1 align="center">rx2-tap</h1>

<p align="center">
  <strong>Tiny, self-hosted HTTP API for stock Tenda RX2 Pro routers.</strong><br/>
  Query connected devices, hostnames, speeds, Wi-Fi clients, and trigger guarded restarts — no custom firmware, no OpenWrt, no router mods.
</p>

<p align="center">
  <a href="https://github.com/ARES3940/rx2-tap/releases/latest"><img src="https://img.shields.io/github/v/release/ARES3940/rx2-tap?style=flat-square&color=f97316" alt="Latest release" /></a>
  <a href="https://github.com/ARES3940/rx2-tap/actions/workflows/ci.yml"><img src="https://github.com/ARES3940/rx2-tap/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-Axum%20%2B%20Tokio-0f172a?style=flat-square&logo=rust" alt="Rust Axum Tokio" />
  <img src="https://img.shields.io/badge/Arch-aarch64%20%7C%20x86__64%20musl-0891b2?style=flat-square" alt="Architectures" />
  <img src="https://img.shields.io/badge/Binary-1.7%20MB%20static-22c55e?style=flat-square" alt="Binary size" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-64748b?style=flat-square" alt="MIT License" /></a>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> ·
  <a href="#how-it-works">How It Works</a> ·
  <a href="#api-reference">API</a> ·
  <a href="#configuration">Config</a> ·
  <a href="#security">Security</a> ·
  <a href="#troubleshooting">Troubleshooting</a>
</p>

Local HTTP API for stock Tenda RX2 Pro routers: devices, hostnames, per-device speeds, Wi-Fi clients and restart — tiny Rust service for your home LAN.

> [!NOTE]
> Unofficial project. Not affiliated with Tenda. Uses only the router's stock WebUI protocol — **no custom firmware, no OpenWrt, no router modification required**.
>
> Tested live on the **Tenda RX2 Pro** (`RX2_PRO_V16.03.30.27(5842)_cn`, reported as `V16.03.30.27_multi`, Realtek `rtl8197F`). Other Tenda models that share this WebUI (e.g. TX2 Pro) may work, but are **unverified** — the protocol is firmware-specific and may differ.

## Why rx2-tap?

| Footprint | Runtime | Compatibility | Safety |
|---|---|---|---|
| `1.70 MB` (aarch64) / `1.87 MB` (x86_64), ~1.7 MB idle RSS | Single static musl binary, **0 runtime dependencies** | Stock Tenda **RX2 Pro** (`V16.03.30.27`) — no OpenWrt | Guarded restart, Bearer auth, Wi-Fi passwords never exposed |

## How it works

<p align="center">
  <img src="assets/architecture.svg" alt="rx2-tap architecture: manual WebUI clicks versus the self-hosted rx2-tap API polling your stock Tenda RX2 Pro" width="100%" />
</p>

| | Tenda WebUI (manual) | `rx2-tap` (self-hosted API) |
|---|---|---|
| Access | Browser clicks only | Standard REST + JSON (`curl`, Home Assistant, scripts) |
| Auth | Re-login via WebUI form | Bearer token (`RX2_API_TOKEN`) |
| Load on router | Every open tab hits the router | Single background poller + in-memory cache |
| Concurrent requests | Risks login throttle | Single-flight re-auth with backoff |
| Router restart | Click through menus | `POST /restart?confirm=true` |

The service logs in once, polls the client list in the background, caches it, and serves API clients from cache. Your scripts never hammer the router directly, and concurrent API calls never stampede the router login (single-flight re-authentication with backoff when the router throttles logins).

<details>
<summary><strong>Protocol sequence (Mermaid)</strong></summary>

```mermaid
sequenceDiagram
  participant App as Your App / Script
  participant API as rx2-tap (LAN Host)
  participant Router as Tenda RX2 Pro (Stock)

  loop Every RX2_POLL_S (default 5s)
    Note over API,Router: Single-flight login with backoff
    API->>Router: MD5 login + session cookie
    API->>Router: GET deviceList (AES-128-CBC)
    Router-->>API: Encrypted client snapshot
    API->>API: Decrypt & update in-memory cache
  end

  App->>API: GET /clients (Authorization: Bearer)
  API-->>App: Instant cached JSON

  App->>API: POST /restart?confirm=true (Bearer)
  API->>Router: Authenticated reboot command
  Router-->>API: Reboot accepted
  API-->>App: 200 OK
```

</details>

## Prerequisites

- Tenda RX2 Pro with **stock firmware** and its WebUI admin password. The WebUI must be reachable over HTTP on your LAN (default `http://192.168.0.1`).
- A small always-on Linux host on the **same LAN** as the router: Raspberry Pi, Armbian SBC, mini-PC, VM, or similar (systemd-based for the recommended install). Arch: `aarch64` or `x86_64`.
- Nothing else. Binaries are static (musl), no Python/Rust/OpenSSL needed at runtime.

## Features

| Feature | Endpoint | Auth |
|---|---|---|
| Router restart (guarded) | `POST /restart?confirm=true` | Bearer |
| Hostname lookup for every device | `GET /clients` (`hostname`, `ip`, `mac`) | Bearer |
| Current uplink/downlink per device | `GET /clients` (`up_bps`/`down_bps`, plus raw KB/s) | Bearer |
| Wi-Fi client list | `GET /wifi/clients` (2.4G/5G vs wired) | Bearer |
| WAN totals | `GET /stats/wan` (sum of per-device values) | Bearer |
| Health check | `GET /health` | Public |

> [!NOTE]
> **Speed caveat:** the firmware reports `upSpeed`/`downSpeed` in KB/s and refreshes them in bursts of roughly 15–20 seconds. Values hold between refreshes — this is last-sampled rate, not true 1-second instantaneous throughput. Polling faster than ~15 s does not produce smoother data.

## Quick start

### Binary install (recommended)

1. Download `rx2-tap-host.zip` from the [latest release](https://github.com/ARES3940/rx2-tap/releases), copy it to the host, and unpack:

   ```bash
   unzip rx2-tap-host.zip
   cd rx2-tap-host
   sudo sh install.sh
   ```

   The installer picks the right binary for your CPU, creates the `rx2api` system user, installs to `/opt/rx2api/`, drops in the systemd unit, and creates `/etc/rx2api.env` from the template — **without overwriting an existing env file**.

2. Generate your API token **on the host** and edit the env file:

   ```bash
   openssl rand -hex 32
   sudo nano /etc/rx2api.env
   sudo chmod 600 /etc/rx2api.env
   ```

   ```ini
   RX2_PASS=<your router admin password — exact, no trailing space>
   RX2_API_TOKEN=<64 hex chars from openssl rand -hex 32>
   RX2_BASE=http://192.168.0.1
   RX2_USER=admin
   RX2_HOST=0.0.0.0
   RX2_PORT=8081
   RX2_POLL_S=5
   ```

3. Start and verify:

   ```bash
   sudo systemctl start rx2api
   curl http://127.0.0.1:8081/health
   curl -H "Authorization: Bearer <your-token>" http://127.0.0.1:8081/clients
   ```

<details>
<summary><strong>Build from source & cross-compile</strong></summary>

```bash
git clone https://github.com/ARES3940/rx2-tap.git
cd rx2-tap/rx2api-rs
cargo build --release
export RX2_PASS='router admin password'
export RX2_API_TOKEN='pick-a-token'
./target/release/rx2api-rs
```

For static cross-built binaries (used in the release zip):

```bash
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
cargo zigbuild --release --target x86_64-unknown-linux-musl
cargo zigbuild --release --target aarch64-unknown-linux-musl
```

</details>

<details>
<summary><strong>Legacy Python implementation</strong></summary>

Pure stdlib, no toolchain needed — see [`legacy/python/`](legacy/python/README.md):

```bash
cd legacy/python
RX2_PASS='…' RX2_API_TOKEN='…' python3 -m rx2api.server
```

</details>

<details>
<summary><strong>Updating, uninstalling & logs</strong></summary>

Update: download the new release zip, then

```bash
sudo systemctl stop rx2api
sudo sh install.sh        # existing /etc/rx2api.env is kept
sudo systemctl start rx2api
```

Uninstall: `sudo systemctl disable --now rx2api`, remove `/etc/systemd/system/rx2api.service` and `/opt/rx2api/`, then delete `/etc/rx2api.env` (contains secrets) and optionally `sudo userdel rx2api`.

Logs: `journalctl -u rx2api -f`.

</details>

## Configuration

| Env var | Default | Meaning |
|---|---|---|
| `RX2_PASS` | — (required) | Router admin password. **Exact value** — a trailing space breaks login (`errCode=4`). |
| `RX2_API_TOKEN` | empty | Bearer token for all routes except `/health`. Required to bind non-loopback (service refuses to start otherwise). |
| `RX2_BASE` | `http://192.168.0.1` | Router URL. **HTTP only** — `https://` is rejected at startup (this build has no TLS stack). |
| `RX2_USER` | `admin` | Router username |
| `RX2_HOST` / `RX2_PORT` | `0.0.0.0` / `8080` (template: `8081`) | API bind address/port |
| `RX2_POLL_S` | `3` in code, `5` in template (clamped 1–15) | Router poll interval in seconds |

## API reference

All routes except `GET /health` require `Authorization: Bearer <RX2_API_TOKEN>` when a token is set.

```bash
HOST=http://<service-host>:8081
TOKEN=<your-token>

curl $HOST/health
curl -H "Authorization: Bearer $TOKEN" $HOST/clients
curl -H "Authorization: Bearer $TOKEN" $HOST/clients/aa:bb:cc:dd:ee:ff   # or by IP
curl -H "Authorization: Bearer $TOKEN" $HOST/wifi/clients
curl -H "Authorization: Bearer $TOKEN" $HOST/stats/wan
curl -X POST -H "Authorization: Bearer $TOKEN" "$HOST/restart?confirm=true"  # reboots the router!
```

> [!WARNING]
> `POST /restart?confirm=true` **reboots the router** — every connected device drops for ~1–2 minutes. The `confirm=true` parameter and a valid Bearer token are both required; without them the service returns `400`/`401` and sends nothing.

Status codes: `401` missing/wrong token · `400` restart without `?confirm=true` · `404` unknown client/route · `502` router error on restart.

Per-device fields also include `up_limit`/`down_limit`, `control_en`, and `access_en`. Only **online** clients are exposed. `up_bps = upSpeed(KB/s) × 8000`.

<details>
<summary><strong>Example <code>GET /clients</code> response</strong></summary>

```json
{
  "ts": 1796935687.56,
  "stale_error": null,
  "clients": [
    {
      "ip": "192.168.1.50",
      "mac": "02:11:22:33:44:55",
      "hostname": "example-laptop",
      "manufacturer": "unknown",
      "connect_type": "wire",
      "device_rate_mbps": 100,
      "rssi": "0",
      "up_bps": 0.0,
      "down_bps": 0.0,
      "up_raw_kbps": "0",
      "down_raw_kbps": "0",
      "connect_time_s": "2207"
    }
  ]
}
```

</details>

## Security

> [!CAUTION]
> Traffic is **plaintext HTTP** on your LAN (router↔service and service↔clients). Anyone on the LAN who can sniff traffic can steal the token, and anyone with the token can restart your router. **Never port-forward this service to the internet** — bind `0.0.0.0` on a trusted LAN/VLAN only.

- Only bind `0.0.0.0` on a **trusted LAN/VLAN**. A non-loopback bind without a token is refused at startup.
- Keep `/etc/rx2api.env` mode `600`. Rotate tokens with `openssl rand -hex 32` + `sudo systemctl restart rx2api`.
- Wi-Fi passwords stored on the router (`wifiBasicCfg`) are **intentionally never exposed** by this API.
- Never paste `RX2_PASS` or `RX2_API_TOKEN` values into issues, logs, or screenshots.
- Treat the token like the router password.

## Troubleshooting

| Symptom | Likely cause / fix |
|---|---|
| `errCode=4` on login | Wrong password or username, often a trailing space. In the router browser UI confirm login works; check length without printing: `awk -F= '/^RX2_PASS=/{print length(substr($0,index($0,"=")+1))}' /etc/rx2api.env` — must match your real password length. Do not retry in a loop: repeated failures can lock router login (`leftTimes` in `GET /goform/loginInfo`). |
| Login returns HTML / keeps retrying | Router login throttle. The service backs off automatically (15 s login retries, poller 5→120 s). Wait a minute; avoid parallel logins. |
| `401` from API | Token mismatch. Check `Authorization: Bearer …` header and token in `/etc/rx2api.env` (64 hex chars). |
| `clients: 0` / stale data | Router unreachable: check `RX2_BASE` IP, host is on same LAN, router WebUI loads in browser. Check `journalctl -u rx2api`. |
| Speeds stay `0` or jump every ~15–20 s | Normal firmware burst refresh (see caveat above). |
| `FATAL: HTTPS URLs are not supported` | `RX2_BASE` starts with `https://`. This build is HTTP-only — use `http://`. |
| Service fails to start | `journalctl -u rx2api -n 50`; check env file permissions (600) and that port 8081 is free (`ss -ltnp \| grep 8081`). |
| `Unsupported arch` in installer | Use the matching release binary for `uname -m` (aarch64/x86_64), or build from source. |

## Limitations

- Firmware-specific WebUI protocol (AES-CBC + `stok` session path). A router firmware update can change endpoints or crypto and break the client until updated.
- No router-native WAN aggregate rate is exposed by the tested firmware (`sysStatus` returned `{}`); `/stats/wan` sums per-device values.
- Session lifetime was not measured; the client re-authenticates with backoff on expiry/throttle.
- Tested on RX2 Pro only. TX2 Pro and other models are unverified.

Full protocol catalog with evidence grades: [`docs/endpoints.md`](docs/endpoints.md).

## Project layout & development

```text
assets/          icon.svg · architecture.svg · social-preview.png
rx2api-rs/       Rust service (Axum + tokio current_thread, HTTP-only reqwest, musl static)
  src/           main.rs · config.rs · client.rs · crypto.rs · poller.rs · api.rs · models.rs
  tests/         mock-router integration tests (restart is mock-only — never the real router)
deploy/          install.sh · rx2api.service · rx2api.env.example · README-host.md
legacy/python/   original Python implementation (parity reference, stdlib only)
docs/            endpoints.md — live-proven protocol catalog
```

```bash
cd rx2api-rs
cargo test                                      # crypto vectors + mock-router tests
cargo clippy --all-targets -- -D warnings
cargo zigbuild --release --target aarch64-unknown-linux-musl
```

> [!CAUTION]
> Safety rule for contributors: **never test `POST /restart` against a real router.** Restart behavior is covered against a local mock router only.

Release binary sizes: aarch64-musl 1.70 MB, x86_64-musl 1.87 MB (stripped). Idle RSS ~1.7 MB (x86_64 musl), single thread.

## Acknowledgements

Protocol discovery and evidence review were assisted by the `rea` agent (REVERSE-engineering analysis), corroborated with live read-only probes against stock firmware. Original source recovery is not claimed.

## License

MIT — see [`LICENSE`](LICENSE). Unofficial community project; not affiliated with Tenda.
