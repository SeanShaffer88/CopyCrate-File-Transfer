use serde_json::{Value, json};
use std::{
    fs,
    process::{Command, Output},
    thread,
    time::Duration,
};
use tempfile::TempDir;
struct Fixture {
    _dir: TempDir,
    source: std::path::PathBuf,
    dest: std::path::PathBuf,
    dest2: std::path::PathBuf,
    queue: std::path::PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (source, dest, dest2, queue) = (
            dir.path().join("source.txt"),
            dir.path().join("one"),
            dir.path().join("two"),
            dir.path().join("queue.json"),
        );
        fs::write(&source, b"source bytes").unwrap();
        fs::create_dir(&dest).unwrap();
        fs::create_dir(&dest2).unwrap();
        fs::write(
            &queue,
            serde_json::to_vec(&json!({"files":[source],"destinations":[dest,dest2]})).unwrap(),
        )
        .unwrap();
        Self {
            _dir: dir,
            source,
            dest,
            dest2,
            queue,
        }
    }
    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_copycrate"));
        c.arg(&self.queue);
        c
    }
    fn call(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    fn targets(&self) -> [std::path::PathBuf; 2] {
        [self.dest.join("source.txt"), self.dest2.join("source.txt")]
    }
}
fn report(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap()
}
#[test]
fn verifies_each_destination_and_identical_rerun() {
    let f = Fixture::new();
    let o = f.call(&[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    for target in f.targets() {
        assert_eq!(fs::read(target).unwrap(), b"source bytes");
    }
    let r = report(&o);
    assert_eq!(
        r[0]["blake3"],
        blake3::hash(b"source bytes").to_hex().as_str()
    );
    assert_eq!(r[0]["blake3"], r[1]["blake3"]);
    let o = f.call(&["--accept-verified-existing"]);
    assert!(o.status.success());
    assert_eq!(report(&o)[1]["status"], "verified-existing");
}
#[test]
fn conflict_does_not_stop_other_destinations() {
    let f = Fixture::new();
    let [a, b] = f.targets();
    fs::write(&a, b"keep it").unwrap();
    let o = f.call(&["--accept-verified-existing"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(fs::read(a).unwrap(), b"keep it");
    assert!(b.is_file());
    assert_eq!(report(&o)[0]["attempts"], 1);
    assert_eq!(report(&o)[1]["status"], "copied");
}
#[test]
fn same_directory_refused_before_writing() {
    let f = Fixture::new();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[f.source],"destinations":[f.dest,f.source.parent()]}))
            .unwrap(),
    )
    .unwrap();
    let o = f.call(&[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(!f.targets()[0].exists());
}
#[test]
fn pause_then_resume() {
    let f = Fixture::new();
    let marker = f.queue.with_extension("pause");
    fs::write(&marker, []).unwrap();
    let mut child = f
        .command()
        .arg("--pause-file")
        .arg(&marker)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(400));
    let pending = child.try_wait().unwrap().is_none() && !f.targets()[0].exists();
    fs::remove_file(marker).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(pending && f.targets()[0].exists());
}
#[cfg(windows)]
#[test]
fn named_stream_is_refused() {
    let f = Fixture::new();
    let mut p = f.source.as_os_str().to_owned();
    p.push(":TestStream");
    fs::write(p, b"not copied").unwrap();
    let o = f.call(&[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        report(&o)[0]["error"]
            .as_str()
            .unwrap()
            .contains("named stream")
    );
    assert!(!f.targets()[0].exists());
}
#[cfg(windows)]
#[test]
fn sharing_violation_retries_and_recovers() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&f.source)
        .unwrap();
    let child = f
        .command()
        .args(["--retries", "6"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(450));
    drop(lock);
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(report(&o)[0]["attempts"].as_u64().unwrap() > 1);
}

#[test]
fn report_formats_escape_fields() {
    let f = Fixture::new();
    let o = f.call(&["--report", "csv"]);
    assert!(o.status.success());
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.starts_with("id,source,target,status,bytes,blake3,attempts,error\r\n"));
    assert!(s.contains("\"copied\""));
    let o = f.call(&["--accept-verified-existing", "--report", "html"]);
    assert!(o.status.success());
    let h = String::from_utf8(o.stdout).unwrap();
    assert!(h.starts_with("<!doctype html>"));
    assert!(h.contains("<td>verified-existing</td>"));
}
#[cfg(windows)]
#[test]
fn device_namespace_and_ads_paths_refused_before_writing() {
    let f = Fixture::new();
    let device = format!("\\\\?\\{}", f.source.display());
    let ads = format!("{}:data", f.source.display());
    for path in [device, ads] {
        fs::write(
            &f.queue,
            serde_json::to_vec(&json!({"files":[path],"destinations":[f.dest]})).unwrap(),
        )
        .unwrap();
        assert_eq!(f.call(&[]).status.code(), Some(2));
        assert!(!f.targets()[0].exists());
    }
}

#[test]
fn creates_nested_and_empty_directories() {
    let f = Fixture::new();
    let tree = f.queue.with_extension("tree");
    fs::create_dir_all(tree.join("nested").join("empty")).unwrap();
    fs::write(tree.join("nested").join("leaf.bin"), [0, 5, 6]).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[tree],"destinations":[f.dest,f.dest2]})).unwrap(),
    )
    .unwrap();
    let o = f.call(&[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    for dest in [&f.dest, &f.dest2] {
        let nested = dest.join(tree.file_name().unwrap()).join("nested");
        assert_eq!(fs::read(nested.join("leaf.bin")).unwrap(), [0, 5, 6]);
        assert!(nested.join("empty").is_dir());
    }
    let r = report(&o);
    assert_eq!(
        r.as_array()
            .unwrap()
            .iter()
            .filter(|x| x["status"] == "created-directory"
                && x["bytes"] == 0
                && x["blake3"].is_null())
            .count(),
        6
    );
}
#[test]
fn refuses_destination_under_source() {
    let f = Fixture::new();
    let tree = f.queue.with_extension("tree");
    let nested = tree.join("inside");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[tree],"destinations":[nested]})).unwrap(),
    )
    .unwrap();
    assert_eq!(f.call(&[]).status.code(), Some(2));
    assert_eq!(fs::read_dir(nested).unwrap().count(), 0);
}
#[cfg(unix)]
#[test]
fn refuses_source_tree_with_link() {
    let f = Fixture::new();
    let tree = f.queue.with_extension("tree");
    fs::create_dir(&tree).unwrap();
    std::os::unix::fs::symlink(&f.source, tree.join("linked")).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[tree],"destinations":[f.dest]})).unwrap(),
    )
    .unwrap();
    assert_eq!(f.call(&[]).status.code(), Some(2));
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
}
#[test]
fn oversized_queue_is_rejected() {
    let f = Fixture::new();
    let queue = fs::File::create(&f.queue).unwrap();
    queue.set_len(8 * 1024 * 1024 + 1).unwrap();
    let o = f.call(&[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("8 MiB"));
}

#[test]
fn interrupted_job_reverifies_completed_files_and_restarts_missing_one() {
    use std::{process::Stdio, time::Instant};
    let f = Fixture::new();
    let complete = f.dest.join(f.source.file_name().unwrap());
    let large = f.source.with_file_name("unfinished.bin");
    let missing = f.dest.join(large.file_name().unwrap());
    let save_queue = |files: &[&std::path::Path]| {
        fs::write(
            &f.queue,
            serde_json::to_vec(&json!({"files":files,"destinations":[f.dest]})).unwrap(),
        )
        .unwrap();
    };
    save_queue(&[&f.source]);
    assert!(f.call(&[]).status.success());
    let completed_at = fs::metadata(&complete).unwrap().modified().unwrap();
    // Large enough to observe staging on a fast disk, with no real files.
    const LEN: u64 = 128 * 1024 * 1024;
    let file = fs::File::create(&large).unwrap();
    file.set_len(LEN).unwrap();
    drop(file);
    save_queue(&[&f.source, &large]);
    let mut child = f
        .command()
        .args(["--workers", "1", "--accept-verified-existing"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let staging = loop {
        if let Some(path) = fs::read_dir(&f.dest)
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| {
                entry.file_name().to_string_lossy().ends_with(".part")
                    && entry.metadata().is_ok_and(|m| m.len() > 0)
            })
            .map(|entry| entry.path())
        {
            break Some(path);
        }
        if Instant::now() >= deadline || child.try_wait().unwrap().is_some() {
            break None;
        }
        thread::sleep(Duration::from_millis(1));
    };
    let _ = child.kill();
    let _ = child.wait();
    let stale = staging.expect("observed a nonempty staging file before interruption");
    let stale_before = fs::metadata(&stale).unwrap().len();
    assert!((1..=LEN).contains(&stale_before));
    assert!(!missing.exists() && complete.is_file());
    let output = f.call(&["--workers", "1", "--accept-verified-existing"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let r = report(&output);
    assert_eq!(r[0]["status"], "verified-existing");
    assert_eq!(r[1]["status"], "copied");
    assert_eq!(r[1]["bytes"], LEN);
    assert_eq!(
        fs::metadata(&complete).unwrap().modified().unwrap(),
        completed_at
    );
    assert_eq!(fs::metadata(stale).unwrap().len(), stale_before);
    assert_eq!(fs::metadata(missing).unwrap().len(), LEN);
}

#[test]
fn progress_stream_is_structured_and_completed_rows_are_independent() {
    let f = Fixture::new();
    let other = f.source.with_file_name("another file.txt");
    fs::write(&other, b"more data").unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[f.source,other],"destinations":[f.dest,f.dest2]}))
            .unwrap(),
    )
    .unwrap();
    fs::write(f.dest.join("source.txt"), b"keep").unwrap();
    let o = f.call(&["--progress-json"]);
    assert_eq!(o.status.code(), Some(1));
    let events: Vec<Value> = String::from_utf8(o.stderr)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events[0]["event"], "scan-start");
    assert_eq!(events[1]["event"], "scan-end");
    assert_eq!(events[1]["files"], 4);
    for e in &events {
        assert_eq!(e["schema"], 1);
    }
    let failures: Vec<_> = events
        .iter()
        .filter(|e| e["event"] == "job-end" && e["status"] == "failed")
        .collect();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0]["id"], 0);
    assert!(failures[0]["error"].as_str().unwrap().contains("exists"));
    assert_eq!(fs::read(f.dest.join("source.txt")).unwrap(), b"keep");
    for id in [1, 2, 3] {
        let relevant: Vec<_> = events.iter().filter(|e| e["id"] == id).collect();
        assert_eq!(relevant[0]["event"], "job-start");
        let starts: Vec<_> = relevant
            .iter()
            .filter(|e| e["event"] == "phase-start")
            .map(|e| e["phase"].as_str().unwrap())
            .collect();
        assert_eq!(starts, ["copy", "verify-staged", "verify-source"]);
        let last = relevant.last().unwrap();
        assert_eq!(last["event"], "job-end");
        assert_eq!(last["status"], "copied");
        assert!(last["blake3"].as_str().is_some());
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stdout)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        fs::read(f.dest2.join("source.txt")).unwrap(),
        b"source bytes"
    );
}
#[test]
fn progress_scan_error_is_machine_readable() {
    let f = Fixture::new();
    fs::write(&f.queue, b"bad queue").unwrap();
    let o = f.call(&["--progress-json"]);
    assert_eq!(o.status.code(), Some(2));
    let events: Vec<Value> = String::from_utf8(o.stderr)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.first().unwrap()["event"], "scan-start");
    assert_eq!(events.last().unwrap()["event"], "fatal");
    assert!(o.stdout.is_empty());
}

#[cfg(windows)]
#[test]
fn preserves_exact_ntfs_write_time_without_touching_existing_file() {
    use std::time::{Duration, SystemTime};
    let f = Fixture::new();
    let source_stamp = SystemTime::UNIX_EPOCH + Duration::new(1_234_567_001, 123_456_700);
    let existing_stamp = source_stamp + Duration::from_secs(23);
    let set = |p: &std::path::Path, time| {
        fs::OpenOptions::new()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(time)
            .unwrap();
    };
    set(&f.source, source_stamp);
    let [existing, new] = f.targets();
    fs::write(&existing, b"source bytes").unwrap();
    set(&existing, existing_stamp);
    let result = f.call(&["--accept-verified-existing"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert_eq!(
        fs::metadata(&new).unwrap().modified().unwrap(),
        source_stamp
    );
    assert_eq!(
        fs::metadata(&existing).unwrap().modified().unwrap(),
        existing_stamp
    );
    assert_eq!(report(&result)[0]["status"], "verified-existing");
    assert_eq!(report(&result)[1]["status"], "copied");
    assert_eq!(fs::read(&new).unwrap(), b"source bytes");
}
#[cfg(windows)]
#[test]
fn locked_occupied_target_remains_untouched() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let [existing, new] = f.targets();
    fs::write(&existing, b"locked original").unwrap();
    let before = fs::metadata(&existing).unwrap().modified().unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&existing)
        .unwrap();
    let res = f.call(&["--retries", "0"]);
    drop(lock);
    assert_eq!(res.status.code(), Some(1));
    assert_eq!(report(&res)[0]["status"], "failed");
    assert_eq!(report(&res)[1]["status"], "copied");
    assert_eq!(fs::read(existing).unwrap(), b"locked original");
    assert_eq!(fs::read(new).unwrap(), b"source bytes");
    assert_eq!(
        fs::metadata(f.targets()[0].clone())
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}
#[cfg(windows)]
#[test]
fn hardlink_source_makes_independent_destination_bytes() {
    let f = Fixture::new();
    let alias = f.source.with_file_name("alias.txt");
    fs::hard_link(&f.source, &alias).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[alias],"destinations":[f.dest]})).unwrap(),
    )
    .unwrap();
    assert!(f.call(&[]).status.success());
    let copied = f.dest.join("alias.txt");
    assert_eq!(fs::read(&copied).unwrap(), b"source bytes");
    fs::write(copied, b"only destination changed").unwrap();
    assert_eq!(fs::read(&alias).unwrap(), b"source bytes");
    assert_eq!(fs::read(&f.source).unwrap(), b"source bytes");
}
#[cfg(windows)]
#[test]
fn junction_target_is_refused_before_writing() {
    let f = Fixture::new();
    let junction = f.source.with_file_name("junction");
    let quote = |p: &std::path::Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let ps = format!(
        "New-Item -ErrorAction Stop -ItemType Junction -Path {} -Target {} | Out-Null",
        quote(&junction),
        quote(&f.dest)
    );
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(ps)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[f.source],"destinations":[junction]})).unwrap(),
    )
    .unwrap();
    let r = f.call(&[]);
    fs::remove_dir(junction).unwrap();
    assert_eq!(r.status.code(), Some(2));
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
}

#[cfg(windows)]
fn set_fixture_storage(path: &std::path::Path, code: u32, attribute: u32, label: &str) {
    use std::{
        ffi::c_void,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        ptr,
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            file: *mut c_void,
            code: u32,
            input: *mut c_void,
            len: u32,
            output: *mut c_void,
            result_len: u32,
            out_bytes: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    let source = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(0x0200_0000)
        .open(path)
        .unwrap();
    let mut compression_format = 1u16;
    let (input, input_len) = if label == "compressed" {
        ((&raw mut compression_format).cast::<c_void>(), 2)
    } else {
        (ptr::null_mut(), 0)
    };
    let mut out_bytes = 0;
    // Synchronous kernel control with a live local fixture handle and a
    // two-byte compression-format argument only for FSCTL_SET_COMPRESSION.
    let ok = unsafe {
        DeviceIoControl(
            source.as_raw_handle(),
            code,
            input,
            input_len,
            ptr::null_mut(),
            0,
            &mut out_bytes,
            ptr::null_mut(),
        )
    };
    assert_ne!(
        ok,
        0,
        "could not prepare {label} fixture: {}",
        std::io::Error::last_os_error()
    );
    drop(source);
    assert_ne!(fs::metadata(path).unwrap().file_attributes() & attribute, 0);
}

#[cfg(windows)]
#[test]
fn refuses_real_sparse_and_compressed_ntfs_sources() {
    for (code, attribute, label) in [(0x900c4, 0x0200, "sparse"), (0x9c040, 0x0800, "compressed")] {
        let f = Fixture::new();
        set_fixture_storage(&f.source, code, attribute, label);
        let res = f.call(&[]);
        assert_eq!(
            res.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&res.stdout)
        );
        assert!(report(&res)[0]["error"].as_str().unwrap().contains(label));
        assert!(f.targets().iter().all(|p| !p.exists()));
    }
}

#[cfg(windows)]
#[test]
fn refuses_nested_compressed_source_before_creating_any_destination() {
    let f = Fixture::new();
    let tree = f.source.with_file_name("tree");
    let nested = tree.join("empty");
    fs::create_dir_all(&nested).unwrap();
    set_fixture_storage(&nested, 0x9c040, 0x0800, "compressed");
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[tree],"destinations":[f.dest,f.dest2]})).unwrap(),
    )
    .unwrap();
    let res = f.call(&[]);
    assert_eq!(res.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&res.stderr).contains("compressed"));
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&f.dest2).unwrap().count(), 0);
}

#[test]
fn preview_reports_mixed_outcomes_without_transfer_or_hash() {
    let f = Fixture::new();
    let [existing, missing] = f.targets();
    fs::write(&existing, b"source bytes").unwrap(); // Even equal bytes are not proof.
    let before = fs::metadata(&existing).unwrap().modified().unwrap();
    let out = f.call(&["--preview", "--progress-json"]);
    assert_eq!(out.status.code(), Some(1));
    let rows = report(&out);
    assert_eq!(rows[0]["status"], "preview-conflict");
    assert!(rows[0]["error"].as_str().unwrap().contains("not verified"));
    assert_eq!(rows[1]["status"], "preview-would-copy");
    for row in rows.as_array().unwrap() {
        assert_eq!(row["bytes"], 0);
        assert_eq!(row["attempts"], 0);
        assert!(row["blake3"].is_null());
    }
    let events: Vec<Value> = String::from_utf8(out.stderr)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 4);
    assert_eq!(events[0]["event"], "scan-start");
    assert_eq!(events[1]["event"], "scan-end");
    assert!(events[2..].iter().all(|e| e["event"] == "preview-row"));
    assert_eq!(fs::read(&existing).unwrap(), b"source bytes");
    assert_eq!(fs::metadata(&existing).unwrap().modified().unwrap(), before);
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&f.dest2).unwrap().count(), 0);
    assert!(!missing.exists());
    assert_eq!(fs::read(f.source).unwrap(), b"source bytes");
}

#[test]
fn preview_distinguishes_planned_from_blocked_and_existing_parents() {
    let f = Fixture::new();
    let source_dir = f.source.with_file_name("tree");
    fs::create_dir_all(source_dir.join("nested")).unwrap();
    fs::write(source_dir.join("nested").join("entry"), b"untouched").unwrap();
    let blocked = f.dest.join("tree");
    fs::write(&blocked, b"sentinel").unwrap();
    let dest3 = f.source.with_file_name("three");
    fs::create_dir_all(dest3.join("tree")).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[source_dir],"destinations":[f.dest,f.dest2,dest3]}))
            .unwrap(),
    )
    .unwrap();
    let out = f.call(&["--preview"]);
    assert_eq!(out.status.code(), Some(1));
    let rows = report(&out);
    let statuses: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["status"].as_str().unwrap())
        .collect();
    assert_eq!(
        statuses,
        [
            "preview-conflict",
            "preview-would-create-directory",
            "preview-existing-directory",
            "preview-blocked",
            "preview-would-create-after-parent",
            "preview-would-create-directory",
            "preview-blocked",
            "preview-would-copy-after-parent",
            "preview-would-copy-after-parent",
        ]
    );
    assert_eq!(fs::read(blocked).unwrap(), b"sentinel");
    assert!(!f.dest2.join("tree").exists());
    assert!(!dest3.join("tree").join("nested").exists());
    assert_eq!(
        fs::read(source_dir.join("nested").join("entry")).unwrap(),
        b"untouched"
    );
}

#[test]
fn clean_preview_is_bounded_and_refuses_transfer_only_flags() {
    let f = Fixture::new();
    let o = f.call(&["--preview", "--report", "csv"]);
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8(o.stdout)
            .unwrap()
            .matches("preview-would-copy")
            .count(),
        2
    );
    for flag in ["--accept-verified-existing", "--pause-file"] {
        let mut c = f.command();
        c.args(["--preview", flag]);
        if flag == "--pause-file" {
            c.arg(&f.queue); // An existing marker must never make preview wait.
        }
        assert_eq!(c.output().unwrap().status.code(), Some(2));
    }
    let files = vec![&f.source; 317];
    let dests = vec![&f.dest; 317];
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":files,"destinations":dests})).unwrap(),
    )
    .unwrap();
    let o = f.call(&["--preview"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8(o.stderr).unwrap().contains("100,000"));
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&f.dest2).unwrap().count(), 0);
}

#[test]
fn preview_does_not_descend_into_a_destination_link() {
    let f = Fixture::new();
    let source_dir = f.source.with_file_name("tree");
    fs::create_dir(&source_dir).unwrap();
    fs::write(source_dir.join("entry"), b"source").unwrap();
    let outside = f.source.with_file_name("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("entry"), b"outside sentinel").unwrap();
    let link = f.dest.join("tree");
    #[cfg(windows)]
    {
        let response = Command::new(std::env::var_os("COMSPEC").unwrap())
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(
            response.status.success(),
            "could not create test junction: {:?}",
            response
        );
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[source_dir],"destinations":[f.dest]})).unwrap(),
    )
    .unwrap();
    let out = f.call(&["--preview"]);
    #[cfg(windows)]
    fs::remove_dir(link).unwrap(); // Remove the junction, not its contents.
    #[cfg(unix)]
    fs::remove_file(link).unwrap();
    assert_eq!(out.status.code(), Some(1));
    let rows = report(&out);
    assert_eq!(rows[0]["status"], "preview-conflict");
    assert_eq!(rows[1]["status"], "preview-blocked");
    assert_eq!(
        fs::read(outside.join("entry")).unwrap(),
        b"outside sentinel"
    );
}

#[cfg(windows)]
#[test]
fn preview_marks_real_named_stream_source_blocked_before_copy() {
    let f = Fixture::new();
    let mut stream_path = f.source.as_os_str().to_owned();
    stream_path.push(":PreviewFixture");
    fs::write(&stream_path, b"private fixture stream").unwrap();
    let o = f.call(&["--preview"]);
    assert_eq!(o.status.code(), Some(1));
    for row in report(&o).as_array().unwrap() {
        assert_eq!(row["status"], "preview-blocked");
        assert!(row["error"].as_str().unwrap().contains("named stream"));
        assert!(row["blake3"].is_null());
    }
    assert_eq!(fs::read(stream_path).unwrap(), b"private fixture stream");
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&f.dest2).unwrap().count(), 0);
}

#[test]
fn direct_unicode_paths_preview_and_copy_match_queue_order() {
    let f = Fixture::new();
    let source = f._dir.path().join("caf\u{e9} \u{6c34} file.txt");
    let space_dest = f._dir.path().join("out \u{6c34}");
    fs::write(&source, b"second source").unwrap();
    fs::create_dir(&space_dest).unwrap();
    let conflict = space_dest.join("source.txt");
    fs::write(&conflict, b"keep conflict").unwrap();

    let direct = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_copycrate"))
            .arg("--destination")
            .arg(&space_dest)
            .arg("--source")
            .arg(&source)
            .arg("--destination")
            .arg(&f.dest)
            .arg("--source")
            .arg(&f.source)
            .args(options)
            .output()
            .unwrap()
    };
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[source,f.source],"destinations":[space_dest,f.dest]}))
            .unwrap(),
    )
    .unwrap();

    let o = direct(&["--preview", "--progress-json"]);
    let positional = f.call(&["--preview", "--progress-json"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(o.stdout, positional.stdout);
    assert_eq!(o.stderr, positional.stderr);
    assert_eq!(fs::read_dir(&space_dest).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    assert_eq!(fs::read(&source).unwrap(), b"second source");
    let o = direct(&[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stderr.is_empty());
    let rows = report(&o);
    assert_eq!(
        rows[0]["blake3"],
        blake3::hash(b"second source").to_hex().as_str()
    );
    assert_eq!(rows[1]["blake3"], rows[0]["blake3"]);
    assert_eq!(rows[3]["status"], "copied");
    assert_eq!(fs::read(&conflict).unwrap(), b"keep conflict");
    assert_eq!(
        fs::read(f.dest.join("source.txt")).unwrap(),
        b"source bytes"
    );
    for dir in [&space_dest, &f.dest] {
        assert_eq!(
            fs::read(dir.join(source.file_name().unwrap())).unwrap(),
            b"second source"
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    }
}

#[test]
fn direct_mode_rejects_missing_values_and_mixed_queue_before_scanning() {
    let f = Fixture::new();
    let s = f.source.to_str().unwrap();
    let d = f.dest.to_str().unwrap();
    let q = f.queue.to_str().unwrap();
    for args in [
        vec![],
        vec!["--source", s],
        vec!["--destination", d],
        vec!["--source", "--destination", d],
        vec![q, "--source", s, "--destination", d],
        vec!["--source", s, "--destination", d, q],
        vec![
            "--source",
            s,
            "--destination",
            d,
            "--preview",
            "--accept-verified-existing",
        ],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_copycrate"))
            .args(&args)
            .arg("--progress-json")
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty());
        assert!(String::from_utf8_lossy(&o.stderr).starts_with("error:"));
        assert!(!String::from_utf8_lossy(&o.stderr).contains("scan-start"));
    }
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
}

#[cfg(windows)]
#[test]
fn direct_windows_path_over_260_code_units_is_not_truncated() {
    use std::os::windows::ffi::OsStrExt;
    let f = Fixture::new();
    let root = f
        ._dir
        .path()
        .join("long segment".repeat(10))
        .join("nested segment".repeat(10));
    fs::create_dir_all(&root).unwrap();
    let source = root.join("literal \u{6c34}.txt");
    assert!(source.as_os_str().encode_wide().count() > 260);
    fs::write(&source, b"long source bytes").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_copycrate"))
        .arg("--source")
        .arg(&source)
        .arg("--destination")
        .arg(&f.dest)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        fs::read(f.dest.join(source.file_name().unwrap())).unwrap(),
        b"long source bytes"
    );
}

#[cfg(unix)]
#[test]
fn direct_path_with_asterisk_is_literal_not_a_pattern() {
    let f = Fixture::new();
    let literal = f._dir.path().join("source-*.txt");
    fs::write(&literal, b"literal asterisk").unwrap();
    fs::write(f._dir.path().join("source-match.txt"), b"do not copy").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_copycrate"))
        .arg("--source")
        .arg(&literal)
        .arg("--destination")
        .arg(&f.dest)
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        fs::read(f.dest.join("source-*.txt")).unwrap(),
        b"literal asterisk"
    );
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 1);
}

#[test]
fn retry_direct_fails_only_and_does_not_reverify_successes() {
    let f = Fixture::new();
    let [a, b] = f.targets();
    fs::write(&a, b"conflict").unwrap();
    let original = f.call(&["--report", "retry-json"]);
    assert_eq!(original.status.code(), Some(1));
    let prior = f._dir.path().join("prior.json");
    fs::write(&prior, &original.stdout).unwrap();
    fs::remove_file(&a).unwrap();
    fs::write(&b, b"today's different success path").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_copycrate"))
        .arg("--source")
        .arg(&f.source)
        .arg("--destination")
        .arg(&f.dest)
        .arg("--destination")
        .arg(&f.dest2)
        .arg("--retry-failed")
        .arg(&prior)
        .arg("--progress-json")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rows = report(&o);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], 0);
    assert_eq!(rows[0]["status"], "copied");
    assert_eq!(fs::read(&a).unwrap(), b"source bytes");
    assert_eq!(fs::read(&b).unwrap(), b"today's different success path");
    assert_eq!(fs::read(&prior).unwrap(), original.stdout);
    let events: Vec<Value> = String::from_utf8(o.stderr)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(events.iter().any(|e| e["event"] == "retry-selection"
        && e["selected"] == 1
        && e["skipped_not_reverified"] == 1));
    assert!(
        !events
            .iter()
            .any(|e| e["event"] == "job-start" && e["id"] == 1)
    );
    let o = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(report(&o)[0]["status"], "failed");
    assert_eq!(fs::read(&a).unwrap(), b"source bytes");
    let before_write = fs::metadata(&a).unwrap().modified().unwrap();
    let o = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .arg("--accept-verified-existing")
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(report(&o)[0]["status"], "verified-existing");
    assert_eq!(fs::metadata(&a).unwrap().modified().unwrap(), before_write);
    assert_eq!(fs::read(&b).unwrap(), b"today's different success path");
    assert_eq!(fs::read(&prior).unwrap(), original.stdout);
}

#[test]
fn retry_failed_directory_and_child_in_plan_order() {
    let f = Fixture::new();
    let source_dir = f._dir.path().join("Tree");
    fs::create_dir(&source_dir).unwrap();
    fs::write(source_dir.join("child"), b"child").unwrap();
    fs::write(f.dest.join("Tree"), b"obstruction").unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[source_dir],"destinations":[f.dest]})).unwrap(),
    )
    .unwrap();
    let o = f.call(&["--report", "retry-json"]);
    assert_eq!(o.status.code(), Some(1));
    let initial = report(&o);
    let rows = &initial["rows"];
    assert_eq!(rows[0]["status"], "failed");
    assert_eq!(rows[1]["status"], "failed");
    let prior = f._dir.path().join("prior.json");
    fs::write(&prior, o.stdout).unwrap();
    fs::remove_file(f.dest.join("Tree")).unwrap();
    let retry = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .output()
        .unwrap();
    assert!(
        retry.status.success(),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
    let rows = report(&retry);
    assert_eq!(rows[0]["status"], "created-directory");
    assert_eq!(rows[1]["status"], "copied");
    assert_eq!(
        fs::read(f.dest.join("Tree").join("child")).unwrap(),
        b"child"
    );
}

#[test]
fn retry_rejects_unsafe_or_incomplete_reports_before_transfer() {
    let f = Fixture::new();
    let [a, b] = f.targets();
    fs::write(&a, b"first obstruction").unwrap();
    fs::write(&b, b"second obstruction").unwrap();
    let previous = f.call(&["--report", "retry-json"]);
    assert_eq!(previous.status.code(), Some(1));
    fs::remove_file(&a).unwrap();
    fs::remove_file(&b).unwrap();
    let receipt = report(&previous);
    let initial = &receipt["rows"];
    let other = f._dir.path().join("not in the plan.txt");
    let prior = f._dir.path().join("prior.json");
    let mut variants = vec![
        json!([initial[0].clone()]),
        json!([initial[0].clone(), initial[0].clone()]),
    ];
    for (field, value) in [
        ("target", json!(other)),
        ("source", json!(other)),
        ("status", json!("preview-would-copy")),
        ("attempts", json!(0)),
        ("bytes", json!(3)),
        ("blake3", json!("a")),
        ("error", Value::Null),
        ("unexpected", json!(true)),
        ("kind", json!("junction")),
        ("kind", json!("directory")),
    ] {
        let mut edited = (*initial).clone();
        edited[1][field] = value;
        variants.push(edited);
    }
    let mut missing_hash = (*initial).clone();
    missing_hash[1].as_object_mut().unwrap().remove("blake3");
    variants.push(missing_hash);
    variants.push(json!([initial[1].clone(), initial[0].clone()]));
    for edited in variants {
        fs::write(
            &prior,
            serde_json::to_vec(&json!({"schema":1,"rows":edited})).unwrap(),
        )
        .unwrap();
        let o = f
            .command()
            .arg("--retry-failed")
            .arg(&prior)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2), "{edited}");
        assert!(o.stdout.is_empty());
        assert!(String::from_utf8_lossy(&o.stderr).contains("retry report"));
        assert!(!a.exists() && !b.exists() && !other.exists());
    }
    for bad in [json!({"schema":2,"rows":initial}), initial.clone()] {
        fs::write(&prior, serde_json::to_vec(&bad).unwrap()).unwrap();
        let o = f
            .command()
            .arg("--retry-failed")
            .arg(&prior)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2));
        assert!(o.stdout.is_empty());
        assert!(!a.exists() && !b.exists());
    }
    fs::write(&prior, b"[{").unwrap();
    let o = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(!a.exists() && !b.exists());
    fs::write(&prior, previous.stdout).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_copycrate"))
        .arg("--source")
        .arg(&f.source)
        .arg("--destination")
        .arg(&f.dest2)
        .arg("--destination")
        .arg(&f.dest)
        .arg("--retry-failed")
        .arg(&prior)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    let o = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .arg("--preview")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(!a.exists() && !b.exists());
}

#[test]
fn retry_rejects_same_path_that_changed_from_file_to_directory() {
    let f = Fixture::new();
    let [a, b] = f.targets();
    fs::write(&a, b"obstruction").unwrap();
    fs::write(&b, b"obstruction").unwrap();
    let o = f.call(&["--report", "retry-json"]);
    assert_eq!(o.status.code(), Some(1));
    let prior = f._dir.path().join("prior.json");
    fs::write(&prior, &o.stdout).unwrap();
    fs::remove_file(&a).unwrap();
    fs::remove_file(&b).unwrap();
    fs::remove_file(&f.source).unwrap();
    fs::create_dir(&f.source).unwrap();
    let o = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("entry kind"));
    assert!(!a.exists() && !b.exists());
    for flags in [
        vec!["--preview", "--report", "retry-json"],
        vec![
            "--retry-failed",
            prior.to_str().unwrap(),
            "--report",
            "retry-json",
        ],
    ] {
        let o = f.call(&flags);
        assert_eq!(o.status.code(), Some(2));
        assert!(o.stdout.is_empty());
        assert!(!a.exists() && !b.exists());
    }
}

#[test]
fn retry_next_report_carries_only_historical_successes() {
    let f = Fixture::new();
    let more = ["alpha.txt", "beta.txt"].map(|n| f._dir.path().join(n));
    for file in &more {
        fs::write(file, b"fresh source").unwrap();
    }
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[f.source, more[0], more[1]],"destinations":[f.dest]}))
            .unwrap(),
    )
    .unwrap();
    let alpha = f.dest.join("alpha.txt");
    let beta = f.dest.join("beta.txt");
    fs::write(&alpha, b"sentinel A").unwrap();
    fs::write(&beta, b"sentinel B").unwrap();

    let first = f.call(&["--report", "retry-json"]);
    assert_eq!(first.status.code(), Some(1));
    let prior = f._dir.path().join("first.json");
    fs::write(&prior, &first.stdout).unwrap();
    fs::remove_file(&alpha).unwrap();
    let second = f.call(&[
        "--retry-failed",
        prior.to_str().unwrap(),
        "--report",
        "retry-next-json",
    ]);
    assert_eq!(second.status.code(), Some(1));
    let next: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(next["schema"], 2);
    assert_eq!(next["not_reverified"], json!([0]));
    assert_eq!(next["rows"][1]["status"], "copied");
    assert_eq!(next["rows"][2]["status"], "failed");
    assert_eq!(fs::read(&beta).unwrap(), b"sentinel B");

    let updated = f._dir.path().join("second.json");
    fs::remove_file(&beta).unwrap();
    let mut malformed = next.clone();
    malformed["not_reverified"] = json!([2]);
    fs::write(&updated, serde_json::to_vec(&malformed).unwrap()).unwrap();
    let refused = f.call(&["--retry-failed", updated.to_str().unwrap()]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(!beta.exists());
    fs::write(&updated, &second.stdout).unwrap();
    fs::write(&alpha, b"changed since last success").unwrap();

    let third = f.call(&[
        "--retry-failed",
        updated.to_str().unwrap(),
        "--report",
        "retry-next-json",
    ]);
    assert!(
        third.status.success(),
        "{}",
        String::from_utf8_lossy(&third.stderr)
    );
    let final_report: Value = serde_json::from_slice(&third.stdout).unwrap();
    assert_eq!(final_report["not_reverified"], json!([0, 1]));
    assert_eq!(final_report["rows"][1], next["rows"][1]);
    assert_eq!(final_report["rows"][2]["status"], "copied");
    assert_eq!(fs::read(&alpha).unwrap(), b"changed since last success");
    assert_eq!(fs::read(&beta).unwrap(), b"fresh source");
    assert_eq!(fs::read(prior).unwrap(), first.stdout);
    assert_eq!(fs::read(updated).unwrap(), second.stdout);
}

#[cfg(windows)]
#[test]
fn origin_marker_file_reports_reason_and_keeps_sibling_transfer() {
    let f = Fixture::new();
    let clean = f._dir.path().join("plain.txt");
    fs::write(&clean, b"clean").unwrap();
    let mut marker = f.source.as_os_str().to_owned();
    marker.push(":Zone.Identifier");
    let zone = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    fs::write(&marker, zone).unwrap();
    let cli = |opts: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_copycrate"))
            .arg("--source")
            .arg(&f.source)
            .arg("--source")
            .arg(&clean)
            .arg("--destination")
            .arg(&f.dest)
            .args(opts)
            .output()
            .unwrap()
    };
    let preview = cli(&["--preview"]);
    assert_eq!(preview.status.code(), Some(1));
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    assert!(
        String::from_utf8_lossy(&preview.stdout)
            .contains("Windows origin marker (Zone.Identifier)")
    );
    let copy = cli(&[]);
    assert_eq!(copy.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&copy.stdout).contains("Windows origin marker (Zone.Identifier)")
    );
    assert!(!f.targets()[0].exists());
    assert_eq!(fs::read(f.dest.join("plain.txt")).unwrap(), b"clean");
    assert_eq!(fs::read(marker).unwrap(), zone);
}

#[cfg(windows)]
#[test]
fn marked_folder_names_its_path_and_refuses_the_whole_plan() {
    let f = Fixture::new();
    let marked = f._dir.path().join("blocked directory");
    fs::create_dir(&marked).unwrap();
    let mut stream = marked.as_os_str().to_owned();
    stream.push(":ScratchData");
    fs::write(&stream, b"keep metadata").unwrap();
    for flags in [vec!["--preview"], vec![]] {
        let o = Command::new(env!("CARGO_BIN_EXE_copycrate"))
            .arg("--source")
            .arg(&f.source)
            .arg("--source")
            .arg(&marked)
            .arg("--destination")
            .arg(&f.dest)
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2));
        assert!(o.stdout.is_empty());
        let error = String::from_utf8_lossy(&o.stderr);
        assert!(
            error.contains("blocked directory")
                && error.contains("named streams")
                && error.contains("No transfers started."),
            "{error}"
        );
        assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    }
    assert_eq!(fs::read(stream).unwrap(), b"keep metadata");
}

#[test]
fn stop_while_paused_produces_retryable_rows_and_keeps_existing_data() {
    let f = Fixture::new();
    let pause = f.queue.with_extension("pause");
    let stop = f.queue.with_extension("stop");
    let [existing, new] = f.targets();
    fs::write(&pause, []).unwrap();
    fs::write(&existing, b"keep this file").unwrap();
    let mut child = f
        .command()
        .arg("--report")
        .arg("retry-json")
        .arg("--pause-file")
        .arg(&pause)
        .arg("--stop-file")
        .arg(&stop)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(250));
    assert!(child.try_wait().unwrap().is_none());
    fs::write(&stop, []).unwrap();
    let start = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Stop did not interrupt the pause");
        }
        thread::sleep(Duration::from_millis(30));
    }
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let rows = report(&output);
    assert_eq!(rows["rows"].as_array().unwrap().len(), 2);
    for row in rows["rows"].as_array().unwrap() {
        assert_eq!(row["status"], "failed");
        assert_eq!(row["attempts"], 1);
        assert_eq!(row["error"], copycrate::TRANSFER_STOPPED);
    }
    assert_eq!(fs::read(&existing).unwrap(), b"keep this file");
    assert!(!new.exists());
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&f.dest2).unwrap().count(), 0);
    let prior = f.queue.with_extension("report.json");
    fs::write(&prior, output.stdout).unwrap();
    assert_eq!(
        f.call(&["--preview", "--stop-file", stop.to_str().unwrap()])
            .status
            .code(),
        Some(2)
    );
    let retry = f
        .command()
        .arg("--retry-failed")
        .arg(&prior)
        .output()
        .unwrap();
    assert_eq!(retry.status.code(), Some(1));
    assert_eq!(fs::read(&existing).unwrap(), b"keep this file");
    assert_eq!(fs::read(&new).unwrap(), b"source bytes");
}

#[cfg(windows)]
#[test]
fn origin_marker_copy_is_opt_in_exact_and_never_truncates() {
    let f = Fixture::new();
    let marker = |path: &std::path::Path| {
        let mut os = path.as_os_str().to_owned();
        os.push(":Zone.Identifier");
        std::path::PathBuf::from(os)
    };
    let source_marker = marker(&f.source);
    let payload = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    fs::write(&source_marker, payload).unwrap();
    let blocked = f.call(&[]);
    assert_eq!(blocked.status.code(), Some(1));
    assert!(!f.targets()[0].exists() && !f.targets()[1].exists());
    let proof = f.call(&["--preserve-origin-marker"]);
    assert!(
        proof.status.success(),
        "{}",
        String::from_utf8_lossy(&proof.stdout)
    );
    for target in f.targets() {
        assert_eq!(fs::read(&target).unwrap(), b"source bytes");
        assert_eq!(fs::read(marker(&target)).unwrap(), payload);
    }
    let extra = f._dir.path().join("extra-destination");
    fs::create_dir(&extra).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_copycrate"))
            .arg("--source")
            .arg(&f.source)
            .arg("--destination")
            .arg(&extra)
            .arg("--preserve-origin-marker")
            .output()
            .unwrap()
    };
    let mut other = f.source.as_os_str().to_owned();
    other.push(":NotAnOriginMarker");
    fs::write(&other, b"unknown").unwrap();
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(fs::read_dir(&extra).unwrap().count(), 0);
    fs::remove_file(other).unwrap();
    fs::write(&source_marker, vec![b'A'; 64 * 1024 + 1]).unwrap();
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(fs::read_dir(&extra).unwrap().count(), 0);
}

#[test]
fn exclusions_prune_subtrees_and_are_shared_by_preview_and_copy() {
    let f = Fixture::new();
    let root = f._dir.path().join("project");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("include")).unwrap();
    fs::write(root.join(".git").join("private.txt"), b"excluded").unwrap();
    fs::write(root.join("include").join("scratch.tmp"), b"excluded").unwrap();
    fs::write(root.join("include").join("keep.txt"), b"kept").unwrap();
    // An explicitly selected file is kept even if its leaf name matches.
    let explicit = f._dir.path().join("explicit.tmp");
    fs::write(&explicit, b"explicit").unwrap();
    let call = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_copycrate"))
            .arg("--source")
            .arg(&root)
            .arg("--source")
            .arg(&explicit)
            .arg("--destination")
            .arg(&f.dest)
            .args(["--exclude-name", ".git", "--exclude-name", "*.tmp"])
            .args(flags)
            .output()
            .unwrap()
    };
    let p = call(&["--preview", "--progress-json"]);
    assert!(p.status.success());
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 0);
    let records: Vec<Value> = std::str::from_utf8(&p.stderr)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(
        records
            .iter()
            .any(|e| e["event"] == "scan-end" && e["excluded"] == 2)
    );
    let rows = report(&p);
    let sources: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["source"].as_str().unwrap())
        .collect();
    assert!(sources.iter().any(|path| path.ends_with("keep.txt")));
    assert!(sources.iter().any(|path| path.ends_with("explicit.tmp")));
    assert!(
        !sources
            .iter()
            .any(|path| path.contains(".git") || path.ends_with("scratch.tmp"))
    );
    let a = call(&[]);
    assert!(a.status.success(), "{}", String::from_utf8_lossy(&a.stdout));
    assert!(String::from_utf8_lossy(&a.stderr).contains("excluded 2 source entries"));
    assert_eq!(
        fs::read(f.dest.join("project/include/keep.txt")).unwrap(),
        b"kept"
    );
    assert_eq!(fs::read(f.dest.join("explicit.tmp")).unwrap(), b"explicit");
    assert!(
        !f.dest.join("project/.git").exists()
            && !f.dest.join("project/include/scratch.tmp").exists()
    );
}

#[test]
fn invalid_exclusion_never_starts_a_transfer() {
    let f = Fixture::new();
    let p = f.call(&["--exclude-name", "subdir/*.txt"]);
    assert_eq!(p.status.code(), Some(2));
    assert!(p.stdout.is_empty());
    assert!(f.targets().iter().all(|path| !path.exists()));
}

#[test]
fn desktop_queue_exclusions_are_persistent_and_bind_recovery_to_a_fresh_plan() {
    let f = Fixture::new();
    let root = f._dir.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("omit.tmp"), b"omit").unwrap();
    fs::write(root.join("keep.txt"), b"keep").unwrap();
    let target = f.dest.join("project");
    fs::create_dir(&target).unwrap();
    let blocked = target.join("keep.txt");
    fs::write(&blocked, b"sentinel").unwrap();
    let queue = |exclude_names| json!({"files":[root],"destinations":[f.dest],"exclude_names":exclude_names});
    fs::write(&f.queue, serde_json::to_vec(&queue(vec!["*.tmp"])).unwrap()).unwrap();
    let mixed = f.call(&["--exclude-name", "*.txt"]);
    assert_eq!(mixed.status.code(), Some(2));
    assert_eq!(fs::read(&blocked).unwrap(), b"sentinel");
    let prior = f.call(&["--report", "retry-json"]);
    assert_eq!(prior.status.code(), Some(1));
    assert!(!target.join("omit.tmp").exists());
    let receipt = f.queue.with_extension("receipt.json");
    fs::write(&receipt, &prior.stdout).unwrap();
    fs::remove_file(&blocked).unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&queue(Vec::<&str>::new())).unwrap(),
    )
    .unwrap();
    let retry = || {
        f.command()
            .arg("--retry-failed")
            .arg(&receipt)
            .output()
            .unwrap()
    };
    let mismatched = retry();
    assert_eq!(mismatched.status.code(), Some(2));
    assert!(!blocked.exists() && !target.join("omit.tmp").exists());
    fs::write(&f.queue, serde_json::to_vec(&queue(vec!["*.tmp"])).unwrap()).unwrap();
    let matched = retry();
    assert!(
        matched.status.success(),
        "{}",
        String::from_utf8_lossy(&matched.stderr)
    );
    assert_eq!(fs::read(blocked).unwrap(), b"keep");
    assert!(!target.join("omit.tmp").exists());
}

#[test]
fn move_is_not_a_copy_only_beta_command() {
    let f = Fixture::new();
    let before = fs::read(&f.source).unwrap();
    let [a, b] = f.targets();
    for option in ["--move", "--audit-move", "--overwrite"] {
        assert_eq!(f.call(&[option]).status.code(), Some(2));
        assert!(!a.exists() && !b.exists());
        assert_eq!(fs::read(&f.source).unwrap(), before);
    }
}

#[test]
fn keep_both_reserves_queued_names_and_retries_the_recorded_alternate() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    let f = Fixture::new();
    let source = f._dir.path().join("report.txt");
    let sibling = f._dir.path().join("report (Fluxit 1).txt");
    fs::write(&source, b"new").unwrap();
    fs::write(&sibling, b"queued sibling").unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({"files":[source,sibling],"destinations":[f.dest]})).unwrap(),
    )
    .unwrap();
    let original = f.dest.join("report.txt");
    let numbered = f.dest.join("report (Fluxit 1).txt");
    let chosen = f.dest.join("report (Fluxit 2).txt");
    fs::write(&original, b"old").unwrap();
    let o = f.call(&["--preview", "--keep-both"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let planned = report(&o);
    assert!(
        planned[0]["requested_target"]
            .as_str()
            .unwrap()
            .ends_with("report.txt")
    );
    assert!(
        planned[0]["target"]
            .as_str()
            .unwrap()
            .ends_with("report (Fluxit 2).txt")
    );
    assert!(planned[1]["requested_target"].is_null());
    assert!(!numbered.exists() && !chosen.exists());

    let pause = f._dir.path().join("pause");
    fs::write(&pause, []).unwrap();
    let mut child = f
        .command()
        .args([
            "--keep-both",
            "--progress-json",
            "--report",
            "retry-json",
            "--pause-file",
        ])
        .arg(&pause)
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut events = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert_ne!(events.read_line(&mut line).unwrap(), 0);
        if line.contains("\"event\":\"scan-end\"") {
            break;
        }
    }
    // A late external writer claims the alternate after execution planned it.
    fs::write(&chosen, b"late writer").unwrap();
    fs::remove_file(&pause).unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let failed = report(&o);
    assert_eq!(failed["rows"][0]["status"], "failed");
    assert_eq!(failed["rows"][1]["status"], "copied");
    assert_eq!(fs::read(&chosen).unwrap(), b"late writer");
    assert_eq!(fs::read(&original).unwrap(), b"old");
    assert_eq!(fs::read(&numbered).unwrap(), b"queued sibling");

    let prior = f._dir.path().join("prior.json");
    let mut invalid = failed.clone();
    invalid["rows"][0]["target"] = invalid["rows"][1]["target"].clone();
    fs::write(&prior, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert_eq!(
        f.command()
            .arg("--retry-failed")
            .arg(&prior)
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    assert_eq!(fs::read(&chosen).unwrap(), b"late writer");

    fs::write(&prior, o.stdout).unwrap();
    fs::remove_file(&chosen).unwrap();
    let retry = f
        .command()
        .args(["--report", "retry-next-json", "--retry-failed"])
        .arg(&prior)
        .output()
        .unwrap();
    assert!(
        retry.status.success(),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
    assert_eq!(report(&retry)["not_reverified"], json!([1]));
    assert_eq!(fs::read(&chosen).unwrap(), b"new");
    assert_eq!(fs::read(&original).unwrap(), b"old");
    assert!(!f.dest.join("report (Fluxit 3).txt").exists());
    fs::write(&prior, retry.stdout).unwrap();
    let again = f
        .command()
        .args(["--report", "retry-next-json", "--retry-failed"])
        .arg(&prior)
        .output()
        .unwrap();
    assert!(again.status.success());
    assert_eq!(report(&again)["not_reverified"], json!([0, 1]));
    assert!(!f.dest.join("report (Fluxit 3).txt").exists());
}

#[test]
fn write_limit_is_shared_across_destinations() {
    let f = Fixture::new();
    fs::write(&f.source, vec![0x29; 1024 * 1024]).unwrap();
    let clock = std::time::Instant::now();
    let result = f.call(&["--limit-mib", "1", "--workers", "2"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(clock.elapsed() >= Duration::from_millis(1850));
    for target in f.targets() {
        assert_eq!(fs::read(target).unwrap(), vec![0x29; 1024 * 1024]);
    }
}

#[test]
fn skipping_an_active_file_discards_partial_output_and_only_it_retries() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    let f = Fixture::new();
    fs::write(&f.source, vec![0x54; 2 * 1024 * 1024]).unwrap();
    let sibling = f._dir.path().join("sibling.txt");
    fs::write(&sibling, b"continue").unwrap();
    fs::write(
        &f.queue,
        serde_json::to_vec(&json!({
            "files":[f.source,sibling], "destinations":[f.dest]
        }))
        .unwrap(),
    )
    .unwrap();
    let skip = f._dir.path().join("skip");
    fs::create_dir(&skip).unwrap();
    let mut child = f
        .command()
        .args([
            "--workers",
            "1",
            "--limit-mib",
            "1",
            "--progress-json",
            "--report",
            "retry-json",
            "--skip-dir",
        ])
        .arg(&skip)
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut events = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert_ne!(events.read_line(&mut line).unwrap(), 0);
        let event: Value = serde_json::from_str(&line).unwrap();
        if event["event"] == "phase-progress"
            && event["id"] == 0
            && event["phase"] == "copy"
            && event["bytes"].as_u64().unwrap_or(0) > 0
        {
            break;
        }
    }
    fs::write(skip.join("0"), []).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let result = report(&output);
    assert_eq!(result["rows"][0]["error"], copycrate::TRANSFER_SKIPPED);
    assert_eq!(result["rows"][1]["status"], "copied");
    let target = f.dest.join("source.txt");
    let sibling_copy = f.dest.join("sibling.txt");
    assert!(!target.exists());
    assert_eq!(fs::read(&sibling_copy).unwrap(), b"continue");
    assert_eq!(fs::read_dir(&f.dest).unwrap().count(), 1);
    let prior = f._dir.path().join("prior.json");
    fs::write(&prior, output.stdout).unwrap();
    let result = f
        .command()
        .args(["--report", "retry-next-json", "--retry-failed"])
        .arg(&prior)
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(report(&result)["not_reverified"], json!([1]));
    assert_eq!(fs::read(target).unwrap(), fs::read(f.source).unwrap());
    assert_eq!(fs::read(sibling_copy).unwrap(), b"continue");
}
