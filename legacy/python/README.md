# RX2 Pro API — Python legacy

> Legacy reference implementation (pure stdlib). New installs should use the Rust service in `rx2api-rs/` — same API, ~1.7 MB RSS. This copy is kept for protocol parity and no-toolchain hosts. Run commands from this directory (`legacy/python/`).

Stock-firmware Tenda RX2 Pro (`V16.03.30.27_multi`) exposed as a small HTTP API.
Pure Python 3 stdlib — no pip installs.

## Run

```bash
export RX2_PASS='router admin password'
export RX2_API_TOKEN='pick-a-token'        # required for LAN exposure
python3 -m rx2api.server
```

| Env | Default | Meaning |
|---|---|---|
| `RX2_PASS` | — | router admin password (required) |
| `RX2_BASE` | `http://192.168.0.1` | router base URL |
| `RX2_USER` | `admin` | router user |
| `RX2_POLL_S` | `3` (clamped 1–15) | router poll interval |
| `RX2_HOST` / `RX2_PORT` | `0.0.0.0` / `8080` | API bind |
| `RX2_API_TOKEN` | empty = no auth (loopback only!) | `Authorization: Bearer <token>` |

## API

All routes except `/health` need the bearer token when `RX2_API_TOKEN` is set.

| Route | Returns |
|---|---|
| `GET /health` | `{ok, router_base, clients, last_ok_age_s, error}` |
| `GET /clients` | `{ts, stale_error, clients:[{ip,mac,hostname,manufacturer,connect_type,device_rate_mbps,rssi,up_bps,down_bps,up_raw_kbps,down_raw_kbps,...}]}` |
| `GET /clients/{mac_or_ip}` | single client or 404 |
| `GET /wifi/clients` | wireless clients only (`connect_type` ≠ wire) |
| `GET /stats/wan` | `{sum_up_bps, sum_down_bps, device_count}` (sums; no native WAN aggregate in probed modules) |
| `POST /restart?confirm=true` | sends `systemReboot` (destructive — router reboots) |

Units: `*_bps` = bits/sec. Router-native values are KB/s (`up_raw_kbps`/`down_raw_kbps`), refreshed by firmware in ~15–20 s bursts — values hold between refreshes. Instantaneous 1 s rates are not what the firmware reports; treat readings as last-sampled rates.

## Notes

- Design: poller logs in once, caches; API clients never touch the router. One login, single-flight, re-login with backoff on expiry/throttle (router returns login HTML while throttled).
- LAN bind with empty token = anyone on LAN can restart router. Set token before binding `0.0.0.0`. Plain HTTP also exposes token on the wire — LAN trade-off, accepted.
- `wifiBasicCfg` (contains Wi-Fi PSKs) is intentionally not exposed.
- Protocol details + evidence grades: `../../docs/endpoints.md`. Verify crypto offline: `python3 probe/test_aes.py`. Live read-only check: `RX2_PASS=... python3 probe/probe.py deviceList`.
