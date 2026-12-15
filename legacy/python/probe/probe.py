#!/usr/bin/env python3
"""Live read-only probe. Usage: RX2_PASS=... python3 probe/probe.py [modules_csv]
Decrypts via rx2client pure-python AES. GET only — never calls setModules."""
import os, sys
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from rx2api.rx2client import Rx2Client

mods = sys.argv[1] if len(sys.argv) > 1 else "deviceList,lanCfg,ipConfig,wifiBasicCfg,workMode"
c = Rx2Client(os.environ.get("RX2_BASE", "http://192.168.0.1"),
              os.environ.get("RX2_USER", "admin"),
              os.environ.get("RX2_PASS", ""))
if not c.password:
    print("RX2_PASS required", file=sys.stderr); sys.exit(2)
c.login()
data = c.get_modules(mods)
import json
print(json.dumps(data, indent=2)[:6000])
