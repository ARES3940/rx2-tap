# RX2 Pro WebUI API — endpoint catalog (live-proven)

Firmware: `RX2_PRO_V16.03.30.27(5842)_cn` / user-reported `V16.03.30.27_multi`. Chip: Realtek rtl8197F.
All evidence: static JS (`chunk-common.js` module `5bfe`, HTTP layer `1ab1`) + live replay Dec 2026.

## Auth

| Step | Call | Evidence |
|---|---|---|
| 1. Login | `POST /login/Auth` JSON `{"userName":"admin","password":MD5(pwd).UPPER}` | `errCode:0` + `sign` (16 chars) + `stok` (32 hex) |
| 2. Session cookie | `Set-Cookie: _:USERNAME:_=<hash>; path=/; domain=192.168.0.1` — must be sent on later calls | without cookie → login HTML page |
| 3. Per-request | path prefix `/;stok=<stok>` on every goform call | JS `Http.get/post` |
| 4. `stokCfg` | `GET /goform/stokCfg?rand=<float>` → `{"stokCfg":{"stok":..,"sign":..}}` (empty when logged out) | live |

Password transform only when `CONFIG_SUPPORT_MD5_ENCODE="y"` (this firmware: `y`): uppercase hex MD5.

## Crypto (all goform bodies)

- AES-128-CBC, PKCS7. Key = session `sign` as UTF-8 (16 bytes). IV = ASCII `EU5H62G9ICGRNI43`.
- Bodies are `{"data":"<base64 ciphertext>"}`. GET responses decode the same way.
- Exception: `GET /goform/getRebootStatus` and `GET /goform/loginInfo` are plaintext JSON (JS skips decrypt).
- Reference impl: `rx2api/rx2client.py` (pure stdlib, no pip).

## Read endpoints (GET `/{;stok=}/goform/getModules?modules=<csv>&rand=<float>`)

| Module | Proven fields (live) | Grade |
|---|---|---|
| `deviceList` | array of nodes `{nodeName,nodeType,sn,devModel,onlineList[],offlineList[],guestList[]}`; row: `ip,mac,hostname,manufacturer,connectType(wire/2.4G/5G),deviceRate(Mbps),rssi,upSpeed,downSpeed,upLimit,downLimit,controlEn,connectTime(s),accessEn,hostType,accessNode{mac,ip,sn}` | proven-live |
| `lanCfg` | `lanIP,lanMask,dhcpEn,dhcpLeaseTime,startIP,endIP,lanDnsEn,lanDns1,lanDns2,lanMac,isApDhcp` | proven-live |
| `ipConfig` | `lanIP,guestIp,wanIp,wanMask,...` (WAN IP here) | proven-live |
| `wifiBasicCfg` | `wifiSSID,wifiSSID_5g,wifiEn,wifiEn_5g,wifiMac,wifiMac_5g,wifiSecurityMode,wifiPwd*` — **contains Wi-Fi PSKs; never expose via API** | proven-live, sensitive |
| `workMode` | `workMode:"router"\|"wisp"\|"apclient"` | proven-live |
| `sysStatus` | `{}` on this firmware/config | proven-live (empty) |

Speed semantics: `upSpeed`/`downSpeed` are KB/s integers. Router updates them in bursts (~15–20 s cadence seen live: `1` → `2687` during a 2.5 MB/s download, then held). WebUI polls `deviceList` every 5 s (`updateTimer=setInterval(...,5e3)`).

## Write endpoints (POST `/{;stok=}/goform/setModules?modules=<csv>`, body `{"data":<enc>}`)

| Module | Shape (from JS) | Grade |
|---|---|---|
| `systemReboot` | `{}` (+ optional `sn,mac,ip` for mesh node) → `errCode 100` dispatches reboot view | **proven-live**: `errCode 0`, router down +3 s, HTTP back +78 s (Dec 2026 test) |
| `systemReset` | `{"action":"reset"}` → factory reset | js-proven, dangerous, not exposed |
| `macFilter` | `{macFilterEn,curFilterMode,blackList,whiteList}` | js-proven, not exposed |
| `setDeviceInfo` | device rename (`hostname`) | js-proven, not exposed |

`errCode` map (POST): `0` ok, `1` failed, `2` incorrect old password, `6` port conflict, `100` reboot, `102` reset.

## Other endpoints seen in JS (not probed live)

`GET /goform/loginInfo` (plaintext: lock state), `GET /goform/getRebootStatus` (plaintext), `GET /goform/stokCfg`, mesh extend (`/extend/*`), `wifiApScan` module (scan results: `ssid,mac,channel,signal,...`).

## Unknowns

- Session lifetime / single-session kick behavior — not measured. Client re-logins on failure with backoff.
- `setModules` encryption path proven live via `systemReboot` test. Other write modules (`macFilter`, `setDeviceInfo`) implemented by same path, unused.
- Login throttle: rapid successive logins return login HTML; client backs off (default 15 s × retries). Post-restart first login also HTML — retry succeeds.
- `sysStatus` empty here; WAN aggregate rate not exposed in probed module set. `/stats/wan` in rx2api sums per-device values.
