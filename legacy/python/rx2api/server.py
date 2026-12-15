#!/usr/bin/env python3
"""RX2 Pro -> clean HTTP API. Poller caches router data; API serves cache.

Env:
  RX2_PASS       router admin password (required)
  RX2_BASE       default http://192.168.0.1
  RX2_USER       default admin
  RX2_POLL_S     poll interval seconds, default 3, clamped 1..15
  RX2_API_TOKEN  bearer token required on all routes except /health (required for LAN bind)
  RX2_HOST       default 0.0.0.0
  RX2_PORT       default 8080
Run: python3 -m rx2api.server   (or: python3 rx2api/server.py)
"""
import json, os, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
try:
    from rx2api.rx2client import Rx2Client, Rx2Error
except ImportError:
    from rx2client import Rx2Client, Rx2Error

BASE = os.environ.get("RX2_BASE", "http://192.168.0.1")
USER = os.environ.get("RX2_USER", "admin")
PASSWORD = os.environ.get("RX2_PASS", "")
TOKEN = os.environ.get("RX2_API_TOKEN", "")
HOST = os.environ.get("RX2_HOST", "0.0.0.0")
PORT = int(os.environ.get("RX2_PORT", "8080"))
POLL_S = max(1, min(15, int(os.environ.get("RX2_POLL_S", "3"))))

if not PASSWORD:
    print("FATAL: RX2_PASS not set", file=sys.stderr); sys.exit(2)
if not TOKEN:
    print("WARN: RX2_API_TOKEN empty — API unauthenticated (only safe on loopback)", file=sys.stderr)

client = Rx2Client(BASE, USER, PASSWORD)
cache = {"clients": [], "raw": None, "ts": 0.0, "error": None, "last_ok": 0.0}
lock = threading.Lock()

def normalize(raw: dict) -> list:
    out = []
    for node in raw.get("deviceList", []):
        for c in node.get("onlineList", []):
            # router upSpeed/downSpeed are KB/s integers (live-proven:
            # 2687 during 2.5MB/s curl). Convert to bps x8*1000.
            try: up = float(c.get("upSpeed") or 0) * 8000
            except ValueError: up = 0.0
            try: down = float(c.get("downSpeed") or 0) * 8000
            except ValueError: down = 0.0
            out.append({
                "ip": c.get("ip"),
                "mac": (c.get("mac") or "").lower(),
                "hostname": c.get("hostname"),
                "manufacturer": c.get("manufacturer"),
                "connect_type": c.get("connectType"),
                "device_rate_mbps": c.get("deviceRate"),
                "rssi": c.get("rssi"),
                "up_bps": up,
                "down_bps": down,
                "up_raw_kbps": c.get("upSpeed"),
                "down_raw_kbps": c.get("downSpeed"),
                "up_limit": c.get("upLimit"),
                "down_limit": c.get("downLimit"),
                "control_en": c.get("controlEn"),
                "connect_time_s": c.get("connectTime"),
                "access_en": c.get("accessEn"),
            })
    return out

def poll_once():
    global client
    try:
        if not client.stok:
            client.login()
        raw = client.device_list()
        clients = normalize(raw)
        with lock:
            cache.update({"clients": clients, "raw": raw, "ts": time.time(), "error": None, "last_ok": time.time()})
        return True
    except Exception as e:
        # session expired / throttled: drop session, back off, retry next tick
        err = str(e)
        with lock:
            cache["error"] = err
        print(f"poll error: {err}", file=sys.stderr)
        try:
            client.stok = None; client.sign = None
            client.jar.clear()
        except Exception:
            pass
        # fresh client object avoids wedged opener state
        client = Rx2Client(BASE, USER, PASSWORD)
        return False

def poller():
    backoff = 5
    while True:
        ok = poll_once()
        if ok:
            backoff = 5
            time.sleep(POLL_S)
        else:
            time.sleep(backoff)
            backoff = min(backoff * 2, 120)

def authed(handler) -> bool:
    if not TOKEN:
        return True
    return handler.headers.get("Authorization", "") == f"Bearer {TOKEN}"

class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        sys.stderr.write(f"{self.address_string()} {fmt % args}\n")
    def _json(self, code, obj):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        p = urlparse(self.path)
        if p.path == "/health":
            with lock:
                return self._json(200, {"ok": True, "router_base": BASE,
                    "clients": len(cache["clients"]), "last_ok_age_s": round(time.time() - cache["last_ok"], 1) if cache["last_ok"] else None,
                    "error": cache["error"]})
        if not authed(self):
            return self._json(401, {"error": "unauthorized"})
        with lock:
            clients = list(cache["clients"]); err = cache["error"]; ts = cache["ts"]
        if p.path == "/clients":
            return self._json(200, {"ts": ts, "stale_error": err, "clients": clients})
        if p.path.startswith("/clients/"):
            key = p.path.split("/", 2)[2].lower()
            for c in clients:
                if (c["mac"] or "") == key or c["ip"] == key:
                    return self._json(200, c)
            return self._json(404, {"error": not_found_msg(key)})
        if p.path == "/wifi/clients":
            wifi = [c for c in clients if (c["connect_type"] or "").lower() not in ("wire", "wired", "ethernet")]
            return self._json(200, {"ts": ts, "clients": wifi})
        if p.path == "/stats/wan":
            tot_up = sum(c["up_bps"] for c in clients); tot_down = sum(c["down_bps"] for c in clients)
            return self._json(200, {"ts": ts, "sum_up_bps": tot_up, "sum_down_bps": tot_down,
                "device_count": len(clients),
                "note": "sum of per-device values; router-native WAN aggregate module not exposed in probed set"})
        return self._json(404, {"error": "not found", "routes": ["/health", "/clients", "/clients/{mac_or_ip}", "/wifi/clients", "/stats/wan", "POST /restart?confirm=true"]})
    def do_POST(self):
        p = urlparse(self.path)
        if p.path != "/restart":
            return self._json(404, {"error": "not found"})
        if not authed(self):
            return self._json(401, {"error": "unauthorized"})
        if parse_qs(p.query).get("confirm") != ["true"]:
            return self._json(400, {"error": "restart requires ?confirm=true"})
        try:
            if not client.stok:
                client.login()
            res = client.reboot()
            return self._json(200, {"restart": "sent", "raw": res})
        except Exception as e:
            return self._json(502, {"error": str(e)})

def not_found_msg(k): return f"client not found: {k}"

if __name__ == "__main__":
    t = threading.Thread(target=poller, daemon=True)
    t.start()
    srv = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"rx2api listening on {HOST}:{PORT} poll={POLL_S}s base={BASE}", file=sys.stderr)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
