//! What must never be in the repository, and so in nobody's download: the key that reads the reports, the reports themselves, and
//! what belongs to the account they are kept on. It runs before every release.
use std::path::Path;
use std::process::Command;

fn private(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    ["owner.key", "wrangler.toml", "address.txt", ".dev.vars"].contains(&name.as_str()) || name.ends_with(".sqlite") || path.contains(".wrangler/")
}
/// `name = "value"` with an id of the account in it. The example has `<database>` there.
fn has_id(text: &str) -> bool {
    text.lines().filter_map(|l| l.split_once('=')).any(|(k, v)| {
        let v = v.trim().trim_matches('"').replace('-', "");
        ["account_id", "database_id", "id", "OWNER", "SALT"].contains(&k.trim()) && v.len() >= 32 && v.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

#[test]
fn nothing_private_is_in_the_repository() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Somebody may build from a plain copy of the source.
    let Some(out) = Command::new("git").arg("-C").arg(&root).args(["ls-files", "-z"]).output().ok().filter(|o| o.status.success()) else { return };
    let files = String::from_utf8_lossy(&out.stdout).into_owned();
    let files: Vec<&str> = files.split('\0').filter(|f| !f.is_empty()).collect();
    assert!(files.contains(&"Cargo.toml"), "this looks at the wrong place");
    let bad: Vec<_> = files.iter().filter(|f| private(f) || f.starts_with("service/") && std::fs::read_to_string(root.join(f)).is_ok_and(|t| has_id(&t))).collect();
    assert!(bad.is_empty(), "these are private: {bad:?}");
}
#[test]
fn it_knows_what_is_private() {
    for f in ["owner.key", "x/OWNER.KEY", "service/reports/wrangler.toml", "service/reports/address.txt", "service/reports/.wrangler/state/x"] {
        assert!(private(f), "{f}");
    }
    assert!(!private("service/reports/wrangler.example.toml") && !private("crates/core/src/reports.rs"));
    assert!(has_id("id = \"0123456789abcdef0123456789abcdef\"") && has_id("database_id = \"01234567-89ab-cdef-0123-456789abcdef\""));
    assert!(!has_id("id = \"<files>\"") && !has_id("name = \"smoove-reports\""));
}
