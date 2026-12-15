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
