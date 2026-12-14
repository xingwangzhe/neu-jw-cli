#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    process::Command,
};

#[test]
fn prelogin_required_private_permissions_and_local_logout() {
    let temp = tempfile::Builder::new()
        .prefix("neu-jw 状态 ")
        .tempdir()
        .unwrap();
    let dir = temp.path();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_neu-jw"))
            .args(args)
            .env("XDG_STATE_HOME", dir)
            .output()
            .unwrap()
    };
    let missing = run(&["request", "plans"]);
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("neu-jw login"));
    let private = dir.join("neu-jw");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&private)
        .unwrap();
    let state = private.join("login.json");
    fs::write(&state, "demo-private").unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o644)).unwrap();
    let invalid = run(&["status"]);
    assert!(!invalid.status.success());
    let error = String::from_utf8_lossy(&invalid.stderr);
    assert!(error.contains("0600") && !error.contains("demo-private"));
    fs::set_permissions(&state, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(run(&["logout"]).status.success());
    assert!(!state.exists());
    fs::remove_dir(private).unwrap();
    temp.close().unwrap();
}
