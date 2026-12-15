//! Environment configuration — parity with `rx2api/server.py` env handling.

use std::net::IpAddr;
use std::process::exit;

#[derive(Debug, Clone)]
pub struct Config {
    pub base: String,
    pub user: String,
    pub password: String,
    pub token: String,
    pub host: String,
    pub port: u16,
    pub poll_s: u64,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

impl Config {
    /// Parse env. On missing/empty `RX2_PASS` prints `FATAL: RX2_PASS not set`
    /// to stderr and exits with code 2 — exact Python parity.
    ///
    /// Deviation (stricter, per plan): binding a non-loopback host without
    /// `RX2_API_TOKEN` is refused (exit 2) instead of Python's warn+open.
    pub fn from_env() -> Self {
        let password = env_or("RX2_PASS", "");
        if password.is_empty() {
            eprintln!("FATAL: RX2_PASS not set");
            exit(2);
        }
        let token = env_or("RX2_API_TOKEN", "");
        let host = env_or("RX2_HOST", "0.0.0.0");
        let port: u16 = match env_or("RX2_PORT", "8080").parse() {
            Ok(p) => p,
            Err(_) => {
                eprintln!("FATAL: RX2_PORT invalid");
                exit(2);
            }
        };
        let poll_raw: i64 = env_or("RX2_POLL_S", "3").parse().unwrap_or(3);
        let poll_s = poll_raw.clamp(1, 15) as u64;

        let base_raw = env_or("RX2_BASE", "http://192.168.0.1");
        if base_raw.to_ascii_lowercase().starts_with("https://") {
            eprintln!(
                "FATAL: HTTPS URLs are not supported — this build is HTTP-only (RX2_BASE must start with http://)"
            );
            exit(2);
        }

        let cfg = Config {
            base: base_raw.trim_end_matches('/').to_string(),
            user: env_or("RX2_USER", "admin"),
            password,
            token,
            host,
            port,
            poll_s,
        };

        if cfg.token.is_empty() {
            if is_loopback_host(&cfg.host) {
                eprintln!("WARN: RX2_API_TOKEN empty — API unauthenticated (loopback only)");
            } else {
                eprintln!(
                    "FATAL: RX2_API_TOKEN empty — refusing to bind non-loopback {} without a token",
                    cfg.host
                );
                exit(2);
            }
        }
        cfg
    }

}

fn is_loopback_host(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => false,
    }
}
