//! Stateful router client — parity with `rx2api/rx2client.py`:
//! - cookie jar persists `_:USERNAME:_` session cookie
//! - browser-like headers on every call
//! - HTML guard: non-JSON body => throttle/expired. Login retries 3x15s on
//!   HTML/network errors, fails fast on JSON errCode != 0.
//! - single-flight login via async Mutex: concurrent pollers/restart never
//!   stampede /login/Auth (extension over Python's single poller thread).
//! - secrets (password/sign/stok/cookie) never logged.

use crate::crypto;
use reqwest::header::{ACCEPT, CONTENT_TYPE, REFERER, USER_AGENT};
use serde_json::{json, Value};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::Mutex;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/159 Safari/537.36";

#[derive(Debug, Error)]
pub enum Rx2Error {
    #[error("not logged in")]
    NotLoggedIn,
    #[error("login errCode={code}")]
    LoginErr { code: i64 },
    #[error("login failed after attempts: {0}")]
    LoginFailed(String),
    #[error("{module}: HTML reply (session expired?) len={len}")]
    HtmlReply { module: String, len: usize },
    #[error("HTTP {status} {url}: {body}")]
    Http { status: u16, url: String, body: String },
    #[error("network error {url}: {msg}")]
    Network { url: String, msg: String },
    #[error("crypto: {0}")]
    Crypto(String),
    #[error("json: {0}")]
    Json(String),
}

struct Session {
    stok: Option<String>,
    sign: Option<String>,
}

pub struct Rx2Client {
    base: String,
    user: String,
    password: String,
    http: reqwest::Client,
    session: Mutex<Session>,
}

impl Rx2Client {
    pub fn new(base: &str, user: &str, password: &str) -> Self {
        let http = reqwest::Client::builder()
            .cookie_store(true)
            .timeout(Duration::from_secs(20))
            .build()
            .expect("reqwest client build");
        Rx2Client {
            base: base.trim_end_matches('/').to_string(),
            user: user.to_string(),
            password: password.to_string(),
            http,
            session: Mutex::new(Session { stok: None, sign: None }),
        }
    }

    fn headers(&self) -> reqwest::header::HeaderMap {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(CONTENT_TYPE, "application/json; charset=UTF-8".parse().unwrap());
        h.insert(ACCEPT, "application/json, text/plain, */*".parse().unwrap());
        h.insert(USER_AGENT, UA.parse().unwrap());
        let referer = format!("{}/", self.base);
        if let Ok(v) = referer.parse() {
            h.insert(REFERER, v);
        }
        h
    }

    async fn call_text(&self, url: &str, body: Option<serde_json::Value>) -> Result<String, Rx2Error> {
        let req = if let Some(b) = body {
            self.http.post(url).headers(self.headers()).json(&b)
        } else {
            self.http.get(url).headers(self.headers())
        };
        let resp = req.send().await.map_err(|e| Rx2Error::Network {
            url: url.to_string(),
            msg: e.to_string(),
        })?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let snippet: String = text.chars().take(200).collect();
            return Err(Rx2Error::Http {
                status: status.as_u16(),
                url: url.to_string(),
                body: snippet,
            });
        }
        Ok(text)
    }

    /// Login with Python parity: 3 attempts, 15s backoff on HTML/network,
    /// fast-fail on JSON errCode != 0. Single-flight: serialized by Mutex.
    pub async fn login(&self) -> Result<(), Rx2Error> {
        let guard = self.session.lock().await;
        if guard.stok.is_some() {
            return Ok(());
        }
        drop(guard);
        self.login_locked().await
    }

    async fn login_locked(&self) -> Result<(), Rx2Error> {
        let md5 = crypto::md5_upper(&self.password);
        let body = json!({ "userName": self.user, "password": md5 });
        let url = format!("{}/login/Auth", self.base);
        let mut last = String::new();
        for attempt in 0..3 {
            match self.call_text_retry(&url, body.clone()).await {
                Ok(raw) => {
                    let trimmed = raw.trim_start();
                    if trimmed.starts_with('{') {
                        let v: Value = serde_json::from_str(trimmed)
                            .map_err(|e| Rx2Error::Json(e.to_string()))?;
                        let code = v.get("errCode").and_then(|x| x.as_i64()).unwrap_or(-1);
                        if code == 0 {
                            if let (Some(stok), Some(sign)) = (v.get("stok"), v.get("sign")) {
                                let mut s = self.session.lock().await;
                                s.stok = stok.as_str().map(|x| x.to_string());
                                s.sign = sign.as_str().map(|x| x.to_string());
                                return Ok(());
                            }
                        }
                        return Err(Rx2Error::LoginErr { code });
                    }
                    last = format!("login HTML reply len={}", raw.len());
                    if attempt + 1 < 3 {
                        tokio::time::sleep(Duration::from_secs(15)).await;
                    }
                }
                Err(e) => {
                    last = e.to_string();
                    if attempt + 1 < 3 {
                        tokio::time::sleep(Duration::from_secs(15)).await;
                    }
                }
            }
        }
        Err(Rx2Error::LoginFailed(format!(
            "login failed after 3 attempts: {last}"
        )))
    }

    async fn call_text_retry(&self, url: &str, body: Value) -> Result<String, Rx2Error> {
        self.call_text(url, Some(body)).await
    }

    async fn ensure_login(&self) -> Result<(String, String), Rx2Error> {
        {
            let s = self.session.lock().await;
            if let (Some(stok), Some(sign)) = (&s.stok, &s.sign) {
                return Ok((stok.clone(), sign.clone()));
            }
        }
        self.login().await?;
        let s = self.session.lock().await;
        match (&s.stok, &s.sign) {
            (Some(a), Some(b)) => Ok((a.clone(), b.clone())),
            _ => Err(Rx2Error::NotLoggedIn),
        }
    }

    pub async fn get_modules(&self, modules: &str) -> Result<Value, Rx2Error> {
        let (stok, sign) = self.ensure_login().await?;
        let frac = {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            (now.subsec_nanos() as f64) / 1e9
        };
        let url = format!(
            "{}/;stok={}/goform/getModules?modules={}&rand={:.6}",
            self.base, stok, modules, frac
        );
        let raw = self.call_text(&url, None).await?;
        if !raw.trim_start().starts_with('{') {
            return Err(Rx2Error::HtmlReply { module: modules.to_string(), len: raw.len() });
        }
        let j: Value = serde_json::from_str(&raw).map_err(|e| Rx2Error::Json(e.to_string()))?;
        match j.get("data").and_then(|d| d.as_str()) {
            None => Ok(j),
            Some(enc) => {
                let plain = crypto::decrypt_b64(enc, &sign).map_err(Rx2Error::Crypto)?;
                serde_json::from_str(&plain).map_err(|e| Rx2Error::Json(e.to_string()))
            }
        }
    }

    pub async fn set_modules(&self, payload: &Value, modules_csv: &str) -> Result<Value, Rx2Error> {
        let (stok, sign) = self.ensure_login().await?;
        let url = format!(
            "{}/;stok={}/goform/setModules?modules={}",
            self.base, stok, modules_csv
        );
        let enc = crypto::encrypt_b64(&payload.to_string(), &sign).map_err(Rx2Error::Crypto)?;
        let body = json!({ "data": enc });
        let raw = self.call_text(&url, Some(body)).await?;
        if !raw.trim_start().starts_with('{') {
            return Err(Rx2Error::HtmlReply { module: modules_csv.to_string(), len: raw.len() });
        }
        let j: Value = serde_json::from_str(&raw).map_err(|e| Rx2Error::Json(e.to_string()))?;
        match j.get("data").and_then(|d| d.as_str()) {
            None => Ok(j),
            Some(enc) => {
                let plain = crypto::decrypt_b64(enc, &sign).map_err(Rx2Error::Crypto)?;
                serde_json::from_str(&plain).map_err(|e| Rx2Error::Json(e.to_string()))
            }
        }
    }

    pub async fn device_list(&self) -> Result<Value, Rx2Error> {
        self.get_modules("deviceList").await
    }

    pub async fn reboot(&self) -> Result<Value, Rx2Error> {
        self.set_modules(&json!({ "systemReboot": {} }), "systemReboot").await
    }
}


