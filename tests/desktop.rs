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

#[test]
fn controller_reopens_latest_report_across_processes() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let sources = ["clean", "left", "right"].map(|name| root.join(name));
    for source in &sources {
        fs::write(source, b"source").unwrap();
    }
    let dest = root.join("destination");
    fs::create_dir(&dest).unwrap();
    let left = dest.join("left");
    let right = dest.join("right");
    fs::write(&left, b"keep left").unwrap();
    fs::write(&right, b"keep right").unwrap();
    let queue = root.join("queue.json");
    fs::write(
        &queue,
        serde_json::to_vec(&json!({"files":sources,"destinations":[dest]})).unwrap(),
    )
    .unwrap();
    let report_a = root.join("a.json");
    let report_b = root.join("b.json");
    let report_c = root.join("c.json");
    let call = |save: &std::path::Path, prior: Option<&std::path::Path>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_copycrate-desktop"));
        command
            .arg("--controller-test")
            .arg(&queue)
            .arg(save)
            .args(prior);
        command.output().unwrap()
    };
    let a = call(&report_a, None);
    assert!(a.status.success(), "{}", String::from_utf8_lossy(&a.stderr));
    assert_eq!(fs::read(&left).unwrap(), b"keep left");
    fs::remove_file(&left).unwrap();
    let b = call(&report_b, Some(&report_a));
    assert!(b.status.success(), "{}", String::from_utf8_lossy(&b.stderr));
    assert_eq!(fs::read(&right).unwrap(), b"keep right");
    fs::remove_file(&right).unwrap();
    fs::write(&left, b"change after completion").unwrap();
    let c = call(&report_c, Some(&report_b));
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&c.stdout).unwrap(),
        json!(["Copied and verified"])
    );
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&report_c).unwrap()).unwrap();
    assert_eq!(report["not_reverified"], json!([0, 1]));
    assert_eq!(fs::read(left).unwrap(), b"change after completion");
    assert_eq!(fs::read(right).unwrap(), b"source");

    let before = fs::read(&report_c).unwrap();
    let attempted_overwrite = call(&report_c, Some(&report_c));
    assert!(!attempted_overwrite.status.success());
    assert_eq!(fs::read(&report_c).unwrap(), before);
}
