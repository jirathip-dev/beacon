use crate::out;
use crate::sources::SecretName;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Mutex, PoisonError};

/// `~/.config/beacon/secrets.json` under `home`: serve's `--secrets` when absent.
pub fn default_path(home: &str) -> String {
    format!("{home}/.config/beacon/secrets.json")
}

/// Opens `path`, refusing it unless only its owner can read it.
pub fn open_owner_only(path: &str) -> Result<File, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mode = file.metadata().map_or(0, |m| m.permissions().mode()) & 0o777;
    if mode & 0o077 != 0 {
        return Err(format!("{path}: mode {mode:o}; chmod 600 it"));
    }
    Ok(file)
}

/// The secrets file's values by name; each missing name is logged once.
#[derive(Default)]
pub struct Secrets {
    values: BTreeMap<String, String>,
    missed: Mutex<BTreeSet<String>>,
}

impl Secrets {
    /// Reads an owner-only `{"NAME": "value"}` file; an absent file is empty unless `required`.
    pub fn load(path: &str, required: bool) -> Result<Secrets, String> {
        let file = match open_owner_only(path) {
            Err(_)
                if !required
                    && File::open(path).is_err_and(|e| e.kind() == ErrorKind::NotFound) =>
            {
                return Ok(Secrets::default());
            }
            f => f?,
        };
        let values = serde_json::from_reader(file).map_err(|e| {
            format!(
                "{path}: want {{\"NAME\": \"value\"}} (line {} column {})",
                e.line(),
                e.column()
            )
        })?;
        let missed = Mutex::default();
        Ok(Secrets { values, missed })
    }

    /// The value of `name` for `source`; a missing one is logged once while serve runs.
    pub fn get(&self, source: &str, name: &SecretName) -> Option<&str> {
        let value = self.values.get(&name.0).map(String::as_str);
        let mut missed = self.missed.lock().unwrap_or_else(PoisonError::into_inner);
        if value.is_none() && missed.insert(format!("{source}/{}", name.0)) {
            out::err(&format!(
                "source {source}: the secrets file has no {}; it stays idle",
                name.0
            ));
        }
        value
    }
}
