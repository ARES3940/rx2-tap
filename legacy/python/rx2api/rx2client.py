#!/usr/bin/env python3
"""Tenda RX2 Pro WebUI client — pure stdlib.

Protocol (proven live against V16.03.30.27_multi):
  POST /login/Auth {"userName":"admin","password":MD5(pwd).upper()}
    -> {"errCode":0,"stok":"<32 hex>","sign":"<16 chars>"}
    -> Set-Cookie _:USERNAME:_=<session>  (required on later calls)
  GET  /;stok=<stok>/goform/getModules?modules=<csv>&rand=<float>
    -> {"data":"<base64 AES-128-CBC ciphertext>"}
  AES: key = sign (UTF-8 bytes, 16), IV = b"EU5H62G9ICGRNI43", PKCS7.
  POST /;stok=<stok>/goform/setModules?modules=<csv>  body {"data":<b64 enc>}
"""
import base64, hashlib, http.cookiejar, json, socket, ssl, time
import urllib.request, urllib.error

BASE_DEFAULT = "http://192.168.0.1"
IV = b"EU5H62G9ICGRNI43"


# ---------- pure-python AES-128 (encrypt/decrypt, CBC) ----------
_SBOX = []
_INV_SBOX = [0] * 256
def _init_sbox():
    p = q = 1
    sbox = [0] * 256
    while True:
        p = p ^ ((p << 1) & 0xFF) ^ (0x1B if p & 0x80 else 0)
        q ^= q << 1; q ^= q << 2; q ^= q << 4; q &= 0xFF
        if q & 0x80: q ^= 0x09
        q &= 0xFF
        xformed = q ^ ((q << 1 | q >> 7) & 0xFF) ^ ((q << 2 | q >> 6) & 0xFF) ^ ((q << 3 | q >> 5) & 0xFF) ^ ((q << 4 | q >> 4) & 0xFF) ^ 0x63
        sbox[p] = xformed & 0xFF
        if p == 1: break
    sbox[0] = 0x63
    return sbox
_SBOX = _init_sbox()
for i in range(256): _INV_SBOX[_SBOX[i]] = i
_RCON = [1,2,4,8,16,32,64,128,27,54,108,216,171,77,154]

def _key_expansion(key):
    w = list(key)
    for i in range(4, 44):
        t = w[(i-1)*4:i*4]
        if i % 4 == 0:
            t = [_SBOX[t[1]] ^ _RCON[i//4 - 1], _SBOX[t[2]], _SBOX[t[3]], _SBOX[t[0]]]
        w.extend([w[(i-4)*4+j] ^ t[j] for j in range(4)])
    return w

def _gmul(a, b):
    r = 0
    while b:
        if b & 1: r ^= a
        a = ((a << 1) ^ (0x1B if a & 0x80 else 0)) & 0xFF
        b >>= 1
    return r

def _shift_rows(s):
    return [s[0],s[5],s[10],s[15], s[4],s[9],s[14],s[3], s[8],s[13],s[2],s[7], s[12],s[1],s[6],s[11]]

def _inv_shift_rows(s):
    return [s[0],s[13],s[10],s[7], s[4],s[1],s[14],s[11], s[8],s[5],s[2],s[15], s[12],s[9],s[6],s[3]]

def _mix_columns(s, inv=False):
    out = [0]*16
    for c in range(4):
        a = s[c*4:(c+1)*4]
        if not inv:
            out[c*4+0] = _gmul(a[0],2) ^ _gmul(a[1],3) ^ a[2] ^ a[3]
            out[c*4+1] = a[0] ^ _gmul(a[1],2) ^ _gmul(a[2],3) ^ a[3]
            out[c*4+2] = a[0] ^ a[1] ^ _gmul(a[2],2) ^ _gmul(a[3],3)
            out[c*4+3] = _gmul(a[0],3) ^ a[1] ^ a[2] ^ _gmul(a[3],2)
        else:
            out[c*4+0] = _gmul(a[0],14) ^ _gmul(a[1],11) ^ _gmul(a[2],13) ^ _gmul(a[3],9)
            out[c*4+1] = _gmul(a[0],9) ^ _gmul(a[1],14) ^ _gmul(a[2],11) ^ _gmul(a[3],13)
            out[c*4+2] = _gmul(a[0],13) ^ _gmul(a[1],9) ^ _gmul(a[2],14) ^ _gmul(a[3],11)
            out[c*4+3] = _gmul(a[0],11) ^ _gmul(a[1],13) ^ _gmul(a[2],9) ^ _gmul(a[3],14)
    return out

def _add_rk(s, w, rnd):
    return [s[i] ^ w[rnd*16+i] for i in range(16)]

def aes_encrypt_block(block, w):
    s = _add_rk(list(block), w, 0)
    for rnd in range(1, 10):
        s = [_SBOX[x] for x in s]
        s = _shift_rows(s)
        s = _mix_columns(s)
        s = _add_rk(s, w, rnd)
    s = [_SBOX[x] for x in s]
    s = _shift_rows(s)
    s = _add_rk(s, w, 10)
    return bytes(s)

def aes_decrypt_block(block, w):
    s = _add_rk(list(block), w, 10)
    for rnd in range(9, 0, -1):
        s = _inv_shift_rows(s)
        s = [_INV_SBOX[x] for x in s]
        s = _add_rk(s, w, rnd)
        s = _mix_columns(s, inv=True)
    s = _inv_shift_rows(s)
    s = [_INV_SBOX[x] for x in s]
    s = _add_rk(s, w, 0)
    return bytes(s)

def aes_cbc_encrypt(data: bytes, key: bytes) -> bytes:
    w = _key_expansion(key)
    pad_len = 16 - (len(data) % 16)
    data = data + bytes([pad_len]) * pad_len
    out = b""; prev = IV
    for i in range(0, len(data), 16):
        blk = bytes(a ^ b for a, b in zip(data[i:i+16], prev))
        enc = aes_encrypt_block(blk, w)
        out += enc; prev = enc
    return out

def aes_cbc_decrypt(data: bytes, key: bytes) -> bytes:
    w = _key_expansion(key)
    out = b""; prev = IV
    for i in range(0, len(data), 16):
        blk = data[i:i+16]
        dec = aes_decrypt_block(blk, w)
        out += bytes(a ^ b for a, b in zip(dec, prev))
        prev = blk
    if out:
        pad_len = out[-1]
        if 1 <= pad_len <= 16 and out[-pad_len:] == bytes([pad_len]) * pad_len:
            out = out[:-pad_len]
    return out


class Rx2Error(Exception):
    pass

class Rx2Client:
    def __init__(self, base=BASE_DEFAULT, user="admin", password="", timeout=20):
        self.base = base.rstrip("/")
        self.user = user
        self.password = password
        self.timeout = timeout
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(self.jar),
            urllib.request.HTTPSHandler(context=ssl._create_unverified_context()),
        )
        self.stok = None
        self.sign = None

    def _call(self, url, data=None):
        headers = {
            "Content-Type": "application/json; charset=UTF-8",
            "Referer": self.base + "/",
            "User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/159 Safari/537.36",
            "Accept": "application/json, text/plain, */*",
        }
        req = urllib.request.Request(url, data=data, headers=headers)
        try:
            with self.opener.open(req, timeout=self.timeout) as r:
                return r.status, r.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as e:
            body = e.read().decode("utf-8", "replace")
            raise Rx2Error(f"HTTP {e.code} {url}: {body[:200]}")
        except (urllib.error.URLError, socket.timeout, TimeoutError) as e:
            raise Rx2Error(f"network error {url}: {e}") from e

    def login(self, retries=3, backoff=15):
        md5 = hashlib.md5(self.password.encode()).hexdigest().upper()
        body = json.dumps({"userName": self.user, "password": md5}).encode()
        last = None
        for attempt in range(retries):
            try:
                _st, raw = self._call(self.base + "/login/Auth", body)
            except Rx2Error as e:
                last = e
                if attempt + 1 < retries:
                    time.sleep(backoff)
                continue
            if raw.strip().startswith("{"):
                d = json.loads(raw)
                if d.get("errCode") == 0 and d.get("stok"):
                    self.stok, self.sign = d["stok"], d["sign"]
                    return d
                raise Rx2Error(f"login errCode={d.get('errCode')} raw={raw[:300]}")
            # HTML = throttled / session busy
            last = Rx2Error(f"login HTML reply len={len(raw)} (throttled?)")
            if attempt + 1 < retries:
                time.sleep(backoff)
        raise Rx2Error(f"login failed after {retries} attempts: {last}") from last

    def _decrypt(self, enc_b64: str) -> str:
        key = self.sign.encode("utf-8")
        if len(key) != 16:
            raise Rx2Error(f"sign key len {len(key)} != 16")
        plain = aes_cbc_decrypt(base64.b64decode(enc_b64), key)
        return plain.decode("utf-8", "replace")

    def _encrypt(self, text: str) -> str:
        key = self.sign.encode("utf-8")
        return base64.b64encode(aes_cbc_encrypt(text.encode("utf-8"), key)).decode()

    def get_modules(self, modules: str) -> dict:
        if not self.stok:
            raise Rx2Error("not logged in")
        url = f"{self.base}/;stok={self.stok}/goform/getModules?modules={modules}&rand={time.time() % 1:.6f}"
        _st, raw = self._call(url)
        if not raw.strip().startswith("{"):
            raise Rx2Error(f"getModules {modules}: HTML reply (session expired?) len={len(raw)}")
        j = json.loads(raw)
        if not j.get("data"):
            return j
        return json.loads(self._decrypt(j["data"]))

    def set_modules(self, payload: dict) -> dict:
        if not self.stok:
            raise Rx2Error("not logged in")
        mods = ",".join(payload.keys())
        url = f"{self.base}/;stok={self.stok}/goform/setModules?modules={mods}"
        body = json.dumps({"data": self._encrypt(json.dumps(payload))}).encode()
        _st, raw = self._call(url, body)
        if not raw.strip().startswith("{"):
            raise Rx2Error(f"setModules {mods}: HTML reply len={len(raw)}")
        j = json.loads(raw)
        if j.get("data"):
            return json.loads(self._decrypt(j["data"]))
        return j

    # convenience
    def device_list(self):
        return self.get_modules("deviceList")

    def reboot(self):
        return self.set_modules({"systemReboot": {}})
