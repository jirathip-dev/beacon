use crate::notify::sign;
use crate::signal::{Fingerprint, Occurrence, SourceId, unix};
use serde::Deserialize;
use std::net::IpAddr;

/// The largest body `POST /signals/in/<source>` reads.
pub const BODY_MAX: usize = 16 * 1024;
/// How far `at` may be from the hub's clock, either way.
pub const SKEW_S: u64 = 300;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    fingerprint: Fingerprint,
    title: String,
    #[serde(default)]
    detail: String,
    at: String,
    #[serde(default)]
    recovered: bool,
}

/// Whether `header` is `notify::sign`'s `X-Signature-256` of `body` under `secret`, compared in constant time.
pub fn signed(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let (want, got) = (sign(secret.as_bytes(), body), header.unwrap_or_default());
    let differ = want
        .bytes()
        .zip(got.bytes())
        .fold(0, |d, (a, b)| d | (a ^ b));
    !want.is_empty() && want.len() == got.len() && differ == 0
}

/// A signed body's occurrence of `source`; an error for a bad body or an `at` more than 300 s from `now`.
pub fn occurrence(source: &SourceId, body: &[u8], now: u64) -> Result<Occurrence, String> {
    let b: Body = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let at = unix(&b.at).ok_or_else(|| format!("invalid at {:?} (want RFC 3339 UTC)", b.at))?;
    if at.abs_diff(now) > SKEW_S {
        return Err(format!("at {} is more than {SKEW_S} s from now", b.at));
    }
    if b.title.trim().is_empty() {
        return Err("empty title".into());
    }
    Ok(Occurrence {
        source: source.clone(),
        fingerprint: b.fingerprint,
        title: b.title,
        detail: b.detail,
        at,
        recovered: b.recovered,
    })
}

/// Loopback or a tailnet address (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`): where a `hook` source may listen.
pub fn tailnet(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback() || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            v6.is_loopback() || (a, b, c) == (0xfd7a, 0x115c, 0xa1e0)
        }
    }
}
