use crate::signal::{Fingerprint, Occurrence, SourceId, unix};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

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
