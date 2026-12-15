#![cfg(all(windows, feature = "desktop"))]
use serde_json::json;
use std::{fs, process::Command};

#[test]
fn controller_tracks_real_worker_with_partial_failure() {
    let fixture = tempfile::tempdir().unwrap();
    let alpha = fixture.path().join("alpha.txt");
    let beta = fixture.path().join("beta document.txt");
    fs::write(&alpha, b"alpha").unwrap();
    fs::write(&beta, b"beta").unwrap();
    let first = fixture.path().join("first");
    let second = fixture.path().join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    fs::write(first.join("alpha.txt"), b"preserve").unwrap();
    let queue = fixture.path().join("queue.json");
    fs::write(
        &queue,
        serde_json::to_vec(&json!({"files":[alpha,beta],"destinations":[first,second]})).unwrap(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_copycrate-desktop"))
        .arg("--controller-test")
        .arg(queue)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let states: Vec<String> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        states,
        [
            "Needs attention",
            "Copied and verified",
            "Copied and verified",
            "Copied and verified"
        ]
    );
    assert_eq!(fs::read(first.join("alpha.txt")).unwrap(), b"preserve");
    assert_eq!(fs::read(second.join("alpha.txt")).unwrap(), b"alpha");
    assert_eq!(fs::read(first.join("beta document.txt")).unwrap(), b"beta");
    assert_eq!(fs::read(second.join("beta document.txt")).unwrap(), b"beta");
}
