use super::Hub;
use super::signals::error;
use crate::clock::unix_now;
use crate::hook::{self, BODY_MAX};
use crate::signal::{SignalId, SourceId};
use crate::sources::SourceKind;
use crate::status::Rendered;

impl Hub {
    /// The answer to `POST /signals/in/<source>`; `open` is a loopback or tailnet listener, `body` `None` when unreadable.
    pub fn hook(
        &self,
        source: &str,
        open: bool,
        signature: Option<&str>,
        body: Option<&[u8]>,
    ) -> (u16, Option<Rendered>) {
        let config = self.config();
        let id = SourceId::try_from(source.to_string()).ok();
        let found = id.and_then(|id| {
            let (id, s) = config.signals.as_ref()?.sources.get_key_value(&id)?;
            let SourceKind::Hook { secret } = &s.kind else {
                return None;
            };
            Some((id, self.secrets.get(id.as_str(), secret)?))
        });
        let Some((id, secret)) = found.filter(|_| open) else {
            return (404, None);
        };
        let Some(body) = body else {
            return (400, Some(error("unreadable body")));
        };
        if body.len() > BODY_MAX {
            return (413, None);
        }
        if !hook::signed(secret, body, signature) {
            return (401, None);
        }
        let o = match hook::occurrence(id, body, unix_now()) {
            Ok(o) => o,
            Err(e) => return (400, Some(error(&e))),
        };
        let signal = SignalId::of(&o.source, &o.fingerprint);
        match self.signals_in(&config, |s| s.ingest(o)) {
            Some(_) => {
                let id = serde_json::json!({ "id": signal.as_str() });
                (202, Some(Rendered::json(&id)))
            }
            None => (404, None),
        }
    }
}
