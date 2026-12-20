use beacon::service::{Polled, Tail};
use beacon::signal::{Occurrence, SourceId};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const T: u64 = 1_800_000_000;
const AT: &str = "2026-12-14T09:12:03Z";

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("service-{name}"));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn tail(dir: &Path) -> Tail {
    let source = SourceId::try_from("drover".to_string()).unwrap();
    Tail::open(&dir.join("state"), source, dir.join("drover.log"))
}

fn append(dir: &Path, text: &str) {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("drover.log"))
        .unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

fn panic(fp: &str) -> String {
    format!(
        "{{\"beacon\":1,\"kind\":\"panic\",\"service\":\"drover\",\"at\":\"{AT}\",\"fingerprint\":\"{fp}\",\"message\":\"index out of bounds\",\"pid\":4121,\"version\":\"0.41.2\"}}\n"
    )
}

fn fingerprints(p: &Polled) -> Vec<&str> {
    p.occurrences
        .iter()
        .map(|o| o.fingerprint.as_str())
        .collect()
}

fn saved(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.join("state/tail/drover.json")).unwrap()).unwrap()
}

#[test]
fn the_first_start_begins_at_the_end_and_an_append_is_one_occurrence_per_record() {
    let dir = scratch("append");
    append(&dir, &panic("old.rs:1"));
    let mut t = tail(&dir);
    assert_eq!(fingerprints(&t.poll(T)), Vec::<&str>::new());
    assert_eq!(
        saved(&dir)["offset"],
        fs::metadata(dir.join("drover.log")).unwrap().len()
    );
    append(
        &dir,
        &format!("plain text\n{}{}", panic("a.rs:2"), panic("a.rs:2")),
    );
    let p = t.poll(T);
    assert_eq!(fingerprints(&p), ["a.rs:2", "a.rs:2"]);
    let o: &Occurrence = &p.occurrences[0];
    assert_eq!(o.source.as_str(), "drover");
    assert_eq!(o.title, "panic at a.rs:2: index out of bounds");
    assert!(
        o.detail.contains("pid 4121, version 0.41.2"),
        "{}",
        o.detail
    );
    assert_eq!((o.at, o.recovered), (1_797_239_523, false));
    assert_eq!(fingerprints(&t.poll(T)), Vec::<&str>::new());
}

#[test]
fn a_half_written_line_waits_for_its_newline() {
    let dir = scratch("half");
    append(&dir, "");
    let mut t = tail(&dir);
    t.poll(T);
    let line = panic("b.rs:3");
    let (head, rest) = line.split_at(30);
    append(&dir, head);
    assert_eq!(fingerprints(&t.poll(T)), Vec::<&str>::new());
    append(&dir, rest);
    assert_eq!(fingerprints(&t.poll(T)), ["b.rs:3"]);
}

#[test]
fn a_rotation_to_a_new_inode_reads_the_new_file_from_0() {
    let dir = scratch("rotate");
    append(&dir, &panic("old.rs:1"));
    let mut t = tail(&dir);
    t.poll(T);
    fs::rename(dir.join("drover.log"), dir.join("drover.log.1")).unwrap();
    append(&dir, &format!("{}{}", panic("new.rs:1"), panic("new.rs:2")));
    assert_eq!(fingerprints(&t.poll(T)), ["new.rs:1", "new.rs:2"]);
}

#[test]
fn a_truncated_file_reads_from_0() {
    let dir = scratch("truncate");
    append(&dir, &"x".repeat(4000));
    append(&dir, "\n");
    let mut t = tail(&dir);
    t.poll(T);
    fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(dir.join("drover.log"))
        .unwrap();
    append(&dir, &panic("c.rs:4"));
    assert_eq!(fingerprints(&t.poll(T)), ["c.rs:4"]);
}

#[test]
fn a_restart_resumes_from_the_saved_offset() {
    let dir = scratch("restart");
    append(&dir, &panic("old.rs:1"));
    let mut t = tail(&dir);
    t.poll(T);
    append(&dir, &panic("d.rs:5"));
    assert_eq!(fingerprints(&t.poll(T)), ["d.rs:5"]);
    drop(t);
    append(&dir, &format!("noise\n{}", panic("missed.rs:6")));
    let mut t = tail(&dir);
    assert_eq!(fingerprints(&t.poll(T)), ["missed.rs:6"]);
    assert_eq!(fingerprints(&t.poll(T)), Vec::<&str>::new());
}

#[test]
fn a_missing_log_at_the_first_start_is_read_from_0_once_it_appears() {
    let dir = scratch("missing");
    let mut t = tail(&dir);
    assert_eq!(fingerprints(&t.poll(T)), Vec::<&str>::new());
    append(&dir, &panic("e.rs:7"));
    assert_eq!(fingerprints(&t.poll(T)), ["e.rs:7"]);
}

#[test]
fn no_fingerprint_uses_kind_and_message_with_digit_runs_as_hash_and_timing_is_skipped() {
    let dir = scratch("nofp");
    append(&dir, "");
    let mut t = tail(&dir);
    t.poll(T);
    append(
        &dir,
        &format!(
            "{}\n{}\n{}\n",
            r#"{"beacon":1,"kind":"error","service":"shed","at":"2026-12-14T09:12:03.250Z","message":"pid 4121 lost 12 of 300 rows"}"#,
            r#"{"beacon":1,"kind":"timing","service":"shed","at":"2026-12-14T09:12:03Z","name":"pass","ms":12}"#,
            r#"{"beacon":2,"kind":"panic","service":"shed","at":"2026-12-14T09:12:03Z","message":"later version"}"#,
        ),
    );
    let p = t.poll(T);
    assert_eq!(fingerprints(&p), ["error pid # lost # of # rows"]);
    assert_eq!(
        p.occurrences[0].title,
        "error: pid 4121 lost 12 of 300 rows"
    );
    assert!(p.warning.is_none());
}

#[test]
fn a_malformed_record_is_skipped_and_logged_at_most_once_an_hour() {
    let dir = scratch("malformed");
    append(&dir, "");
    let mut t = tail(&dir);
    t.poll(T);
    let bad = "{\"beacon\":1,\"kind\":\"panic\",\"service\":\"drover\"}\n";
    append(&dir, &format!("{bad}{}", panic("f.rs:8")));
    let p = t.poll(T);
    assert_eq!(fingerprints(&p), ["f.rs:8"]);
    let w = p.warning.unwrap();
    assert!(
        w.starts_with("tail drover: malformed record skipped: "),
        "{w}"
    );
    append(&dir, "{\"beacon\":1,\"kind\":\"panic\" cut\n");
    assert!(t.poll(T + 3599).warning.is_none());
    append(&dir, bad);
    assert!(t.poll(T + 3600).warning.is_some());
}
