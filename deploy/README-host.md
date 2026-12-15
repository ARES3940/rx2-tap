# RX2 Pro API — host package (Rust, HTTP-only)

Static musl binaries for Tenda RX2 Pro stock-firmware API. No Python, no OpenSSL, no TLS stack (router is plaintext LAN HTTP).

## Contents

```text
bin/rx2api-rs-aarch64     ARM64 static binary (1.70 MB)
bin/rx2api-rs-x86_64      x86_64 static binary (1.87 MB)
rx2api.service            systemd unit (user rx2api, hardened sandbox)
rx2api.env.example        env template — placeholders only, no secrets
install.sh                arch-detecting installer (root)
```

## Install on the new device

```bash
unzip rx2-tap-host.zip
cd rx2-tap-host
sudo sh install.sh

# Generate API token on-device, edit env (password exactly as in router UI — no trailing space; token = 64 hex):
openssl rand -hex 32
sudo nano /etc/rx2api.env
sudo chmod 600 /etc/rx2api.env

sudo systemctl start rx2api
curl http://127.0.0.1:8081/health
curl -H "Authorization: Bearer <token>" http://<this-host>:8081/clients
```

`install.sh` picks the binary by `uname -m`, creates system user `rx2api`,
installs to `/opt/rx2api/rx2api-rs`, keeps an existing `/etc/rx2api.env`
(never overwrites secrets), and enables the service.

## API

| Route | Notes |
|---|---|
| `GET /health` | public |
| `GET /clients` | Bearer token required |
| `GET /clients/{mac_or_ip}` | single client |
| `GET /wifi/clients` | wireless only |
| `GET /stats/wan` | summed per-device speeds |
| `POST /restart?confirm=true` | guarded; destructive — router reboots |

Default bind `0.0.0.0:8081`, poll 5 s. Single-threaded runtime, ~1.7 MB RSS (x86_64 musl measured). `RX2_BASE` must be `http://…` — `https://` is rejected at startup (HTTP-only build).

Stop: `sudo systemctl stop rx2api` (SIGTERM, exit 0 in ~1 ms).
Logs: `journalctl -u rx2api -f`.
