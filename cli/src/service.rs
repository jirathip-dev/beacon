use crate::signal::{Fingerprint, Occurrence, SourceId, unix};
use crate::status::Status;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::Agent;

const TIMEOUT: Duration = Duration::from_secs(5);
const LIMIT: u64 = 16 << 10;
pub const RESTART: &str = "restart";

/// A service's `GET /status` answer, contract.md part 2; unknown fields are allowed.
#[derive(Debug, Deserialize)]
pub struct Heartbeat {
    pub beacon: u8,
    pub service: String,
    pub version: String,
    #[serde(deserialize_with = "at")]
    pub started_at: u64,
    pub status: Said,
    #[serde(default)]
    pub message: String,
}

/// The service's own verdict.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Said {
    Ok,
    Degraded,
    Down,
}

impl Heartbeat {
    /// The `svc-<source>` row: up on `ok`, else down with the service's reason.
    pub fn verdict(&self) -> (Status, String) {
        let said = match self.status {
            Said::Ok => return (Status::Up, format!("{} {}", self.service, self.version)),
            Said::Degraded => "degraded",
            Said::Down => "down",
        };
        (Status::Down, format!("{said}: {}", self.message))
    }
}

/// GETs `url` within 5 s and decodes its heartbeat; the error is the row's reason.
pub fn poll(agent: &Agent, url: &str) -> Result<Heartbeat, String> {
    let got = agent.get(url).config().timeout_global(Some(TIMEOUT));
    let mut r = got
        .build()
        .call()
        .map_err(|e| format!("unreachable: {e}"))?;
    let code = r.status().as_u16();
    if !(200..300).contains(&code) {
        return Err(format!("HTTP {code}"));
    }
    let body = r.body_mut().with_config().limit(LIMIT).read_to_vec();
    let body = body.map_err(|e| format!("unreadable: {e}"))?;
    let beat: Heartbeat = serde_json::from_slice(&body).map_err(|e| format!("undecodable: {e}"))?;
    if beat.beacon != 1 {
        return Err(format!("undecodable: contract version {}", beat.beacon));
    }
    Ok(beat)
}

/// The `started_at` last seen of one service.
#[derive(Default)]
pub struct Restarts {
    last: Option<u64>,
}

impl Restarts {
    /// A later `started_at` than the last seen is one `restart` occurrence, unless `recorded(last)` saw a record since.
    pub fn seen(
        &mut self,
        source: &SourceId,
        beat: &Heartbeat,
        now: u64,
        recorded: impl FnOnce(u64) -> bool,
    ) -> Option<Occurrence> {
        let last = self.last.replace(beat.started_at)?;
        if beat.started_at <= last {
            self.last = Some(last);
            return None;
        }
        (!recorded(last)).then(|| Occurrence {
            source: source.clone(),
            fingerprint: Fingerprint::cut(RESTART),
            title: "restarted without a record (killed?)".into(),
            detail: format!("{} {} started again", beat.service, beat.version),
            at: now,
            recovered: false,
        })
    }
}

fn at<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let s = String::deserialize(d)?;
    unix_of(&s).ok_or_else(|| serde::de::Error::custom(format!("not an RFC 3339 UTC time: {s:?}")))
}

/// Unix seconds of an RFC 3339 UTC time, `YYYY-MM-DDTHH:MM:SS[.fraction]Z`.
pub fn unix_of(s: &str) -> Option<u64> {
    let s = s.strip_suffix('Z')?;
    let (s, fraction) = s.split_once('.').unwrap_or((s, "0"));
    let (date, time) = s.split_once('T')?;
    let number = |p: &str| {
        let digits = !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit());
        digits.then(|| p.parse::<i64>().ok()).flatten()
    };
    number(fraction)?;
    let mut date = date.splitn(3, '-').map(number);
    let mut time = time.splitn(3, ':').map(number);
    let (y, m, d) = (date.next()??, date.next()??, date.next()??);
    let (h, mi, sec) = (time.next()??, time.next()??, time.next()??);
    let fits = (1..=12).contains(&m) && (1..=31).contains(&d) && h < 24 && mi < 60 && sec <= 60;
    if !fits {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + mi * 60 + sec).ok()
}

pub const EVERY_S: u64 = 10;
const WARN_S: u64 = 3600;
const RECORD: &[u8] = b"{\"beacon\":";

/// A `panic`, `crash` or `error` record of `contract.md` part 1; `timing` records never decode into one.
#[derive(Debug, Deserialize)]
pub struct CrashRecord {
    pub kind: Fault,
    pub service: String,
    pub at: String,
    pub message: String,
    pub fingerprint: Option<Fingerprint>,
    pub detail: Option<String>,
    pub pid: Option<u64>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    Panic,
    Crash,
    Error,
}

impl Fault {
    fn name(self) -> &'static str {
        match self {
            Fault::Panic => "panic",
            Fault::Crash => "crash",
            Fault::Error => "error",
        }
    }
}

impl CrashRecord {
    /// One log line: `Ok(None)` for a `timing` record or another contract version, `Err` for a malformed record.
    pub fn parse(line: &[u8]) -> Result<Option<CrashRecord>, String> {
        let v: Value = serde_json::from_slice(line).map_err(|e| e.to_string())?;
        if v.get("beacon") != Some(&Value::from(1)) || v.get("kind") == Some(&"timing".into()) {
            return Ok(None);
        }
        serde_json::from_value(v)
            .map(Some)
            .map_err(|e| e.to_string())
    }

    /// The occurrence of `(source, fingerprint)` this record is; `None` when `at` is no RFC 3339 UTC time.
    pub fn occurrence(self, source: &SourceId) -> Option<Occurrence> {
        let at = self.at.strip_suffix('Z')?.get(..19)?;
        let at = unix(&format!("{at}Z"))?;
        let kind = self.kind.name();
        let (fingerprint, title) = match &self.fingerprint {
            Some(f) => (
                f.clone(),
                format!("{kind} at {}: {}", f.as_str(), self.message),
            ),
            None => (
                Fingerprint::cut(&format!("{kind} {}", hashed(&self.message))),
                format!("{kind}: {}", self.message),
            ),
        };
        let mut detail = self.detail.unwrap_or_default();
        let shown = [
            self.pid.map(|p| format!("pid {p}")),
            self.version.map(|v| format!("version {v}")),
        ];
        let shown: Vec<_> = shown.into_iter().flatten().collect();
        if !shown.is_empty() {
            detail = format!("{}, {}\n{detail}", self.service, shown.join(", "));
        }
        Some(Occurrence {
            source: source.clone(),
            fingerprint,
            title,
            detail,
            at,
            recovered: false,
        })
    }
}

fn hashed(s: &str) -> String {
    let mut out = String::new();
    let mut digits = false;
    for c in s.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !digits {
            out.push('#');
        }
        digits = c.is_ascii_digit();
    }
    out
}

/// Where a log was read to, saved as `tail/<source>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offset {
    pub inode: u64,
    pub offset: u64,
}

/// One service source's log, read from its saved offset.
pub struct Tail {
    source: SourceId,
    log: PathBuf,
    saved: PathBuf,
    at: Option<Offset>,
    warned: Option<u64>,
}

/// What one poll found: the occurrences, and a line for serve's log at most once an hour.
#[derive(Default)]
pub struct Polled {
    pub occurrences: Vec<Occurrence>,
    pub warning: Option<String>,
}

impl Tail {
    /// The tail of `log` for `source`, resuming at the offset saved under `state`; with none, the next poll starts at the end.
    pub fn open(state: &Path, source: SourceId, log: PathBuf) -> Tail {
        let saved = state.join(format!("tail/{}.json", source.as_str()));
        let at = fs::read(&saved)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        Tail {
            source,
            log,
            saved,
            at,
            warned: None,
        }
    }

    /// Reads the whole new lines when the size or inode changed; a new inode or a shorter file reads from 0.
    pub fn poll(&mut self, now: u64) -> Polled {
        let mut polled = Polled::default();
        let (lines, mut why) = self.read().unwrap_or_else(|e| (Vec::new(), Some(e)));
        for line in lines
            .split(|&b| b == b'\n')
            .filter(|l| l.starts_with(RECORD))
        {
            let r = CrashRecord::parse(line).and_then(|r| {
                r.map(|r| r.occurrence(&self.source).ok_or("invalid at"))
                    .transpose()
                    .map_err(String::from)
            });
            match r {
                Ok(o) => polled.occurrences.extend(o),
                Err(e) => why = why.or(Some(format!("malformed record skipped: {e}"))),
            }
        }
        if let Some(why) = why
            && self.warned.is_none_or(|w| now >= w + WARN_S)
        {
            self.warned = Some(now);
            polled.warning = Some(format!("tail {}: {why}", self.source.as_str()));
        }
        polled
    }

    fn read(&mut self) -> Result<(Vec<u8>, Option<String>), String> {
        let log = self.log.display();
        let mut file = match fs::File::open(&self.log) {
            Err(e) if e.kind() == ErrorKind::NotFound && self.at.is_none() => {
                let at = Offset {
                    inode: 0,
                    offset: 0,
                };
                return Ok((Vec::new(), self.keep(at)));
            }
            r => r.map_err(|e| format!("{log}: {e}"))?,
        };
        let meta = file.metadata().map_err(|e| format!("{log}: {e}"))?;
        let (inode, len) = (meta.ino(), meta.len());
        let Some(at) = self.at else {
            return Ok((Vec::new(), self.keep(Offset { inode, offset: len })));
        };
        let start = if at.inode != inode || len < at.offset {
            0
        } else {
            at.offset
        };
        if at.inode == inode && start == len {
            return Ok((Vec::new(), None));
        }
        let mut buf = Vec::new();
        file.seek(SeekFrom::Start(start))
            .and_then(|_| file.take(len - start).read_to_end(&mut buf))
            .map_err(|e| format!("{log}: {e}"))?;
        let whole = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        buf.truncate(whole);
        let offset = start + u64::try_from(whole).unwrap_or(0);
        let next = Offset { inode, offset };
        let unsaved = if at.inode != inode || buf.windows(RECORD.len()).any(|w| w == RECORD) {
            self.keep(next)
        } else {
            self.at = Some(next);
            None
        };
        Ok((buf, unsaved))
    }

    fn keep(&mut self, at: Offset) -> Option<String> {
        self.at = Some(at);
        let tmp = self.saved.with_extension("json.tmp");
        let bytes = serde_json::to_vec(&at).ok()?;
        self.saved
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&tmp, bytes))
            .and_then(|()| fs::rename(&tmp, &self.saved))
            .err()
            .map(|e| format!("{}: {e}", self.saved.display()))
    }
}
