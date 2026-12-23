#![cfg(windows)]

use serde_json::{Value, json};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const STABLE: &[u8] = b"already copied";
const PENDING: &[u8] = b"retried after the interruption";
const SCENARIO: &str = "transfer-replay/locked-source-stop-reopen/v1";

fn run(step: &str, queue: &Path, args: &[&str], code: i32) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_copycrate"))
        .arg(queue)
        .args(["--workers", "1", "--retries", "0", "--progress-json"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{SCENARIO} {step}: launch failed: {e}"));
    // This watchdog only bounds a broken worker; it never drives scenario events.
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                thread::park_timeout(Duration::from_millis(5));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{SCENARIO} {step}: CLI did not finish in 15 seconds: {result:?}");
            }
        }
    }
    let output = child
        .wait_with_output()
        .unwrap_or_else(|e| panic!("{SCENARIO} {step}: capture failed: {e}"));
    assert_eq!(
        output.status.code(),
        Some(code),
        "{SCENARIO} {step}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn receipt(step: &str, output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{SCENARIO} {step}: invalid receipt: {e}"))
}

fn started(step: &str, output: &Output) -> Vec<u64> {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|e| panic!("{SCENARIO} {step}: invalid event: {e}: {line}"))
        })
        .filter(|event| event["event"] == "job-start")
        .map(|event| event["id"].as_u64().expect("job-start ID"))
        .collect()
}

#[test]
fn replay_locked_source_stop_reopen_reject_stale_queue_and_retry_only_pending() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let stable = root.join("stable.txt");
    let pending = root.join("pending.txt");
    let dest = root.join("out");
    let stable_out = dest.join("stable.txt");
    let pending_out = dest.join("pending.txt");
    let queue = root.join("queue.json");
    let stale = root.join("stale.json");
    let pause = root.join("pause");
    let stop = root.join("stop");
    let r1 = root.join("first.json");
    let r2 = root.join("stopped.json");

    fs::create_dir(&dest).unwrap();
    fs::write(&stable, STABLE).unwrap();
    fs::write(&pending, PENDING).unwrap();
    for (path, files) in [(&queue, [&stable, &pending]), (&stale, [&pending, &stable])] {
        fs::write(
            path,
            serde_json::to_vec(&json!({"files": files, "destinations": [&dest]})).unwrap(),
        )
        .unwrap();
    }

    // Epoch 1: one real Win32 sharing violation; keep its handle until the receipt is emitted.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&pending)
        .unwrap();
    let step = "1/locked-source";
    let original = run(step, &queue, &["--report", "retry-json"], 1);
    let initial = receipt(step, &original);
    assert_eq!(started(step, &original), [0, 1], "{step}");
    assert_eq!(initial["rows"][0]["status"], "copied", "{step}");
    assert_eq!(initial["rows"][1]["status"], "failed", "{step}");
    assert!(
        initial["rows"][1]["error"]
            .as_str()
            .is_some_and(|s| s.contains("(os error 32)")),
        "{step}: {}",
        initial["rows"][1]
    );
    assert!(!pending_out.exists(), "{step}");
    fs::write(&r1, &original.stdout).unwrap();
    drop(lock);

    let stable_before = (
        fs::read(&stable_out).unwrap(),
        fs::metadata(&stable_out).unwrap().modified().unwrap(),
    );
    let assert_untouched = |step: &str| {
        assert_eq!(fs::read(&stable_out).unwrap(), STABLE, "{step}");
        assert_eq!(fs::read(&stable_out).unwrap(), stable_before.0, "{step}");
        assert_eq!(
            fs::metadata(&stable_out).unwrap().modified().unwrap(),
            stable_before.1,
            "{step}"
        );
    };

    // Epoch 2: both signals are present at entry; Stop must win over Pause with no timing race.
    fs::write(&pause, []).unwrap();
    fs::write(&stop, []).unwrap();
    let step = "2/stop-before-retry";
    let stopped = run(
        step,
        &queue,
        &[
            "--retry-failed",
            r1.to_str().unwrap(),
            "--report",
            "retry-next-json",
            "--pause-file",
            pause.to_str().unwrap(),
            "--stop-file",
            stop.to_str().unwrap(),
        ],
        1,
    );
    let interrupted = receipt(step, &stopped);
    assert_eq!(started(step, &stopped), [1], "{step}");
    assert_eq!(interrupted["not_reverified"], json!([0]), "{step}");
    assert_eq!(interrupted["rows"][0], initial["rows"][0], "{step}");
    assert_eq!(
        interrupted["rows"][1]["error"],
        copycrate::TRANSFER_STOPPED,
        "{step}"
    );
    assert!(!pending_out.exists(), "{step}");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1, "{step}");
    assert_untouched(step);
    fs::write(&r2, &stopped.stdout).unwrap();

    // Epoch 3: restart with a reordered queue of the same size. IDs alone aren't identity.
    let step = "3/stale-queue";
    let refused = run(step, &stale, &["--retry-failed", r2.to_str().unwrap()], 2);
    assert!(refused.stdout.is_empty(), "{step}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("retry report"),
        "{step}"
    );
    assert!(!pending_out.exists(), "{step}");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1, "{step}");
    assert_untouched(step);

    // Epoch 4: correct queue and receipt: only the failed row may start or write.
    let step = "4/retry-pending";
    let recovered = run(
        step,
        &queue,
        &[
            "--retry-failed",
            r2.to_str().unwrap(),
            "--report",
            "retry-next-json",
        ],
        0,
    );
    let done = receipt(step, &recovered);
    assert_eq!(started(step, &recovered), [1], "{step}");
    assert_eq!(done["not_reverified"], json!([0]), "{step}");
    assert_eq!(done["rows"][0], initial["rows"][0], "{step}");
    assert_eq!(done["rows"][1]["status"], "copied", "{step}");
    assert_eq!(
        done["rows"][1]["blake3"],
        blake3::hash(PENDING).to_hex().as_str(),
        "{step}"
    );
    assert_eq!(fs::read(&pending_out).unwrap(), PENDING, "{step}");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 2, "{step}");
    assert_untouched(step);
    assert_eq!(fs::read(&r1).unwrap(), original.stdout, "{step}");
    assert_eq!(fs::read(&r2).unwrap(), stopped.stdout, "{step}");
    assert_eq!(fs::read(&stable).unwrap(), STABLE, "{step}");
    assert_eq!(fs::read(&pending).unwrap(), PENDING, "{step}");
}
