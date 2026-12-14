use std::{path::Path, process::Command};

#[test]
fn login_runtime_self_test_checks_browser_paths_frames_and_windows_storage() {
    let out = Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("login.ts"))
        .arg("runtime-self-test")
        .env_remove("XDG_STATE_HOME")
        .output()
        .expect("install Node.js before running CLI integration tests");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
