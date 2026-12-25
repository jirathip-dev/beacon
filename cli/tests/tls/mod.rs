//! Throwaway TLS files for the fake servers, made at test time so no private key is stored in the repo.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Writes `ca.pem`, `cert.pem` and `key.pem` for 127.0.0.1 into `dir`. The certificate lasts `days` days.
pub fn make(dir: &Path, days: u32) {
    std::fs::write(dir.join("ext"), "subjectAltName=IP:127.0.0.1\n").unwrap();
    let days = days.to_string();
    // LibreSSL, the stock macOS openssl, writes 1 in 256 EC keys a byte short, which rustls refuses, so these are RSA.
    let rsa = "-newkey rsa:2048 -sha256 -nodes";
    for args in [
        format!("req -x509 {rsa} -keyout ca.key -out ca.pem -days 3650 -subj /CN=t"),
        format!("req {rsa} -keyout key.pem -out leaf.csr -subj /CN=127.0.0.1"),
        format!(
            "x509 -req -sha256 -in leaf.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days {days} -extfile ext -out cert.pem"
        ),
    ] {
        let ran = Command::new("openssl")
            .args(args.split(' '))
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(ran.status.success(), "openssl {args}: {ran:?}");
    }
}

/// A folder with long-lived files, one per test suite and made afresh on each run.
pub fn dir() -> &'static str {
    static DIR: OnceLock<String> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(concat!("tls-", env!("CARGO_CRATE_NAME")));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        make(&dir, 3650);
        dir.display().to_string()
    })
}
