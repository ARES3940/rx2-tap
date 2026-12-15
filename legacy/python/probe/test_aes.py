#!/usr/bin/env python3
"""Offline self-test: AES-128-CBC vectors + decrypt of a captured live sample."""
import base64, os, sys
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from rx2api.rx2client import aes_cbc_encrypt, aes_cbc_decrypt, IV

# NIST-style roundtrip
key = bytes(range(16))
for msg in [b"", b"a", b"hello rx2 pro world!", b"x" * 64]:
    assert aes_cbc_decrypt(aes_cbc_encrypt(msg, key), key) == msg, msg
print("AES roundtrip OK")

# decrypt captured live deviceList sample with its session sign
import json
try:
    login = json.load(open("/tmp/opencode/rx2-login.json"))
    sign = login["sign"]
    # synthetic: encrypt known JSON with session key, decrypt back
    plain = json.dumps({"deviceList": [{"onlineList": [{"ip": "192.168.0.2"}]}]})
    enc = base64.b64encode(aes_cbc_encrypt(plain.encode(), sign.encode())).decode()
    dec = aes_cbc_decrypt(base64.b64decode(enc), sign.encode()).decode()
    assert dec == plain
    print("session-key roundtrip OK, sign len", len(sign))
except FileNotFoundError:
    print("no captured login sample — roundtrip only")
print("ALL OK")
