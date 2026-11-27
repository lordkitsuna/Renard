//! Repo hygiene: every `#[ignore]` in the workspace carries a reason string,
//! so the ignored suites stay self-documenting (see docs/inventory/tests.md).
//! Plain file scanning, no dependencies.

/// The attribute token to look for. Built by concat so that this file's own
/// source never contains the literal and cannot flag itself.
const IGNORE_ATTR: &str = concat!("#[ignore", "]");

/// The attribute prefix, for counting every ignore (with or without reason).
const IGNORE_PREFIX: &str = concat!("#[", "ignore");

fn collect_rs_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            collect_rs_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn every_ignore_attribute_has_a_reason() {
    let workspace_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let crates_dir = workspace_root.join("crates");
    assert!(
        crates_dir.is_dir(),
        "scan root {} must exist, otherwise this test proves nothing",
        crates_dir.display()
    );

    let mut files = Vec::new();
    collect_rs_files(&crates_dir, &mut files);
    assert!(
        files.len() > 100,
        "expected to scan the whole workspace, only found {} .rs files",
        files.len()
    );

    let mut violations: Vec<String> = Vec::new();
    let mut total_ignores = 0_usize;
    for file in &files {
        let text = std::fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            // Doc and plain comments may mention the attribute freely.
            if trimmed.starts_with("//") {
                continue;
            }
            if !trimmed.contains(IGNORE_PREFIX) {
                continue;
            }
            total_ignores += 1;
            if trimmed.contains(IGNORE_ATTR) {
                violations.push(format!("{}:{}", file.display(), number + 1));
            }
        }
    }
    assert!(
        total_ignores >= 380,
        "found only {total_ignores} ignored tests; the scan or the test count changed \
         without updating this floor"
    );
    assert!(
        violations.is_empty(),
        "{IGNORE_ATTR} without a reason string at: {}",
        violations.join(", ")
    );
}
