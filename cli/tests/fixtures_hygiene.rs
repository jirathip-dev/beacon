use std::path::{Path, PathBuf};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn home_paths(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for root in ["/Users/", "/home/"] {
        for (at, _) in text.match_indices(root) {
            let rest = &text[at + root.len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                .collect();
            if name.starts_with(|c: char| c.is_ascii_lowercase()) && name != "user" {
                hits.push(format!("{root}{name}"));
            }
        }
    }
    hits
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn fixtures_hold_no_home_path_but_the_placeholder() {
    let mut all = Vec::new();
    files(Path::new(FIXTURES), &mut all);
    assert_ne!(all.len(), 0, "no fixtures found under {FIXTURES}");
    let leaks: Vec<String> = all
        .iter()
        .flat_map(|path| {
            let text = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
            home_paths(&text)
                .into_iter()
                .map(move |hit| format!("{}: {hit}", path.display()))
        })
        .collect();
    assert!(leaks.is_empty(), "use /Users/user in fixtures: {leaks:#?}");
}

#[test]
fn a_real_home_path_is_flagged_and_the_placeholder_is_not() {
    assert_eq!(
        home_paths(concat!(
            "path = /Users",
            "/owner/Library/LaunchAgents/x.plist"
        )),
        [concat!("/Users", "/owner")]
    );
    assert_eq!(
        home_paths(concat!("cwd /home", "/alice/src")),
        [concat!("/home", "/alice")]
    );
    assert_eq!(
        home_paths("path = /Users/user/Library/LaunchAgents/x.plist"),
        Vec::<String>::new()
    );
}
