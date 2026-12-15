#[cfg(all(test, windows))]
mod native_copy_proof;

use clap::Parser;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    task::JoinSet,
};

#[derive(Clone, Copy, clap::ValueEnum)]
enum ReportFormat {
    Json,
    Csv,
    Html,
}

#[derive(Parser)]
#[command(about = "Copy files without overwriting existing data", version)]
struct Args {
    /// JSON queue with files and existing destination directories.
    queue: PathBuf,
    /// Format of the report printed to stdout.
    #[arg(long, value_enum, default_value = "json")]
    report: ReportFormat,
    /// Write opt-in JSON-lines progress events to standard error.
    #[arg(long)]
    progress_json: bool,
    /// Maximum simultaneous transfers.
    #[arg(long,default_value="4",value_parser=clap::value_parser!(u8).range(1..=32))]
    workers: u8,
    /// Retry transient transfers this many times.
    #[arg(long,default_value="2",value_parser=clap::value_parser!(u8).range(0..=8))]
    retries: u8,
    /// While this marker exists, workers pause between chunks. Remove it to resume.
    #[arg(long)]
    pause_file: Option<PathBuf>,
    /// Read and compare an existing file rather than reporting a conflict.
    #[arg(long)]
    accept_verified_existing: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Queue {
    files: Vec<PathBuf>,
    destinations: Vec<PathBuf>,
}
#[derive(Clone, Serialize)]
struct Job {
    source: PathBuf,
    target: PathBuf,
}
#[derive(Serialize)]
struct Row {
    id: usize,
    #[serde(flatten)]
    job: Job,
    status: &'static str,
    bytes: u64,
    blake3: Option<String>,
    attempts: u8,
    error: Option<String>,
}

mod progress {
    use serde::Serialize;
    use std::{
        io::Write,
        time::{Duration, Instant},
    };

    pub fn emit(enabled: bool, event: &'static str, data: impl Serialize) {
        if !enabled {
            return;
        }
        #[derive(Serialize)]
        struct Envelope<T> {
            schema: u8,
            event: &'static str,
            #[serde(flatten)]
            data: T,
        }
        let Ok(line) = serde_json::to_vec(&Envelope {
            schema: 1,
            event,
            data,
        }) else {
            return;
        };
        // Keep each record together and ignore a disconnected diagnostics reader.
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(&line);
        let _ = stderr.write_all(b"\n");
    }
    pub struct Phase {
        enabled: bool,
        id: usize,
        attempt: u8,
        phase: &'static str,
        total: Option<u64>,
        last: Instant,
    }
    impl Phase {
        pub fn start(
            enabled: bool,
            id: usize,
            attempt: u8,
            phase: &'static str,
            total: Option<u64>,
        ) -> Self {
            let p = Self {
                enabled,
                id,
                attempt,
                phase,
                total,
                last: Instant::now(),
            };
            p.send("phase-start", 0);
            p
        }
        pub fn update(&mut self, bytes: u64) {
            if self.enabled && self.last.elapsed() >= Duration::from_millis(150) {
                self.send("phase-progress", bytes);
                self.last = Instant::now();
            }
        }
        pub fn finish(self, bytes: u64) {
            self.send("phase-end", bytes);
        }
        fn send(&self, event: &'static str, bytes: u64) {
            if self.enabled {
                emit(
                    true,
                    event,
                    serde_json::json!({"id":self.id,"attempt":self.attempt,"phase":self.phase,"bytes":bytes,"expected_bytes":self.total}),
                );
            }
        }
    }
}

const CHUNK: usize = 1024 * 1024;
fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}
fn ordinary(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.file_type().is_symlink()
}
#[cfg(windows)]
fn check_user_path(path: &Path) -> io::Result<()> {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !matches!(components.next(), Some(Component::RootDir))
    {
        return Err(invalid(
            "use an absolute local drive path (not UNC or a device namespace)",
        ));
    }
    for segment in path
        .to_str()
        .ok_or_else(|| invalid("expected a Unicode path"))?[3..]
        .split(['\\', '/'])
        .filter(|s| !s.is_empty())
    {
        let base = segment
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let reserved = matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            matches!(
                base.strip_prefix(p),
                Some(
                    "0" | "1"
                        | "2"
                        | "3"
                        | "4"
                        | "5"
                        | "6"
                        | "7"
                        | "8"
                        | "9"
                        | "\u{00b9}"
                        | "\u{00b2}"
                        | "\u{00b3}"
                )
            )
        });
        if reserved
            || segment.ends_with([' ', '.'])
            || segment
                .chars()
                .any(|c| c.is_control() || "<>:\"|?*".contains(c))
        {
            return Err(invalid("ambiguous or unsupported Windows path component"));
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn check_user_path(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(windows)]
fn volume_from_handle(file: &std::fs::File) -> io::Result<(Vec<u16>, u32)> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumeInformationByHandleW(
            file: *mut c_void,
            volume_name: *mut u16,
            volume_name_size: u32,
            serial: *mut u32,
            max_component: *mut u32,
            flags: *mut u32,
            fs_name: *mut u16,
            fs_name_size: u32,
        ) -> i32;
    }

    let mut flags = 0;
    let mut name = [0u16; 261];
    // The owned file handle is live, and both output buffers are writable.
    if unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut flags,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let name = name.split(|c| *c == 0).next().unwrap_or_default();
    Ok((name.to_vec(), flags))
}
#[cfg(windows)]
fn read_only_cdfs_without_streams(path: &Path) -> io::Result<bool> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    // Resolve capability from the already checked file's handle, not a drive-letter guess.
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let (name, flags) = volume_from_handle(&file)?;
    Ok(known_streamless_volume(&name, flags))
}

#[cfg(windows)]
fn known_streamless_volume(name: &[u16], flags: u32) -> bool {
    const CDFS: &[u16] = &[67, 68, 70, 83];
    const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
    const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;
    name == CDFS && (flags & (FILE_NAMED_STREAMS | FILE_READ_ONLY_VOLUME)) == FILE_READ_ONLY_VOLUME
}

#[cfg(windows)]
fn stream_search_failure(
    error: io::Error,
    query: impl FnOnce() -> io::Result<bool>,
) -> io::Result<()> {
    match error.raw_os_error() {
        Some(38) => Ok(()), // ERROR_HANDLE_EOF: no streams.
        Some(87) if matches!(query(), Ok(true)) => Ok(()), // Only proved streamless CDFS.
        _ => Err(error),
    }
}

#[cfg(all(test, windows))]
#[test]
fn stream_search_failure_requires_known_read_only_streamless_volume() {
    let cdfs = "CDFS".encode_utf16().collect::<Vec<_>>();
    let ntfs = "NTFS".encode_utf16().collect::<Vec<_>>();
    assert!(known_streamless_volume(&cdfs, 0x0008_0000));
    assert!(!known_streamless_volume(&cdfs, 0x000c_0000));
    assert!(!known_streamless_volume(&cdfs, 0));
    assert!(!known_streamless_volume(&ntfs, 0x0008_0000));
    assert!(stream_search_failure(io::Error::from_raw_os_error(87), || Ok(true)).is_ok());
    for query in [Ok(false), Err(io::Error::from_raw_os_error(5))] {
        assert_eq!(
            stream_search_failure(io::Error::from_raw_os_error(87), || query)
                .unwrap_err()
                .raw_os_error(),
            Some(87)
        );
    }
    assert_eq!(
        stream_search_failure(io::Error::from_raw_os_error(5), || panic!())
            .unwrap_err()
            .raw_os_error(),
        Some(5)
    );
    assert!(stream_search_failure(io::Error::from_raw_os_error(38), || panic!()).is_ok());
}
#[cfg(windows)]
fn ensure_no_named_streams(path: &Path) -> io::Result<()> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    #[repr(C)]
    struct Data {
        bytes: i64,
        name: [u16; 296],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstStreamW(
            path: *const u16,
            level: i32,
            data: *mut Data,
            flags: u32,
        ) -> *mut c_void;
        fn FindNextStreamW(handle: *mut c_void, data: *mut Data) -> i32;
        fn FindClose(handle: *mut c_void) -> i32;
    }
    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut data = Data {
        bytes: 0,
        name: [0; 296],
    };
    // The string is NUL-terminated, and the output buffer has WIN32_FIND_STREAM_DATA layout.
    let handle = unsafe { FindFirstStreamW(wide_path.as_ptr(), 0, &mut data, 0) };
    if handle as isize == -1 {
        return stream_search_failure(io::Error::last_os_error(), || {
            read_only_cdfs_without_streams(path)
        });
    }
    let first = data.name.split(|u| *u == 0).next().unwrap_or_default();
    let default = "::$DATA".encode_utf16().collect::<Vec<_>>();
    let result = if first != default || unsafe { FindNextStreamW(handle, &mut data) } != 0 {
        Err(invalid("named streams are not supported"))
    } else {
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(38) {
            Ok(())
        } else {
            Err(e)
        }
    };
    unsafe {
        FindClose(handle);
    }
    result
}
async fn check_streams(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || ensure_no_named_streams(&path))
            .await
            .map_err(io::Error::other)?
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

fn check_storage_profile(meta: &std::fs::Metadata) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attributes = meta.file_attributes();
        let reason = if attributes & 0x4000 != 0 {
            Some("encrypted (EFS) items are not supported")
        } else if attributes & 0x0200 != 0 {
            Some("sparse files are not supported")
        } else if attributes & 0x0800 != 0 {
            Some("compressed items are not supported")
        } else if attributes & (0x1000 | 0x0040_0000) != 0 {
            Some("offline or recall-on-access items are not supported")
        } else {
            None
        };
        if let Some(reason) = reason {
            return Err(invalid(reason));
        }
    }
    #[cfg(not(windows))]
    let _ = meta;
    Ok(())
}
#[cfg(windows)]
async fn preserve_ntfs_write_time(
    source: &fs::File,
    staged: &Path,
    initial: std::time::SystemTime,
) -> io::Result<()> {
    if source.metadata().await?.modified()? != initial {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "source last-write time changed",
        ));
    }
    let staged = staged.to_owned();
    tokio::task::spawn_blocking(move || {
        let initial_stage = std::fs::symlink_metadata(&staged)?;
        if !ordinary(&initial_stage) || !initial_stage.is_file() {
            return Err(invalid("staging must be a regular file"));
        }
        check_storage_profile(&initial_stage)?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&staged)?;
        let (fs, _) = volume_from_handle(&file)?;
        const NTFS: &[u16] = &[78, 84, 70, 83];
        if fs != NTFS {
            return Ok(());
        }
        file.set_times(std::fs::FileTimes::new().set_modified(initial))?;
        file.sync_all()?;
        drop(file);
        let readback = std::fs::symlink_metadata(&staged)?;
        if !ordinary(&readback) || !readback.is_file() || readback.modified()? != initial {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "NTFS staging last-write time did not match",
            ));
        }
        Ok(())
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn changed_source_time_prevents_staged_timestamp_update() {
    use std::time::{Duration, SystemTime};
    let d = tempfile::tempdir().unwrap();
    let source = d.path().join("source.txt");
    let staged = d.path().join("stage.txt");
    std::fs::write(&source, b"same bytes").unwrap();
    std::fs::write(&staged, b"same bytes").unwrap();
    let stage_before = std::fs::metadata(&staged).unwrap().modified().unwrap();
    let writable = std::fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap();
    let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_001_001);
    writable.set_modified(stamp).unwrap();
    drop(writable);
    let source_handle = fs::File::open(&source).await.unwrap();
    let initial = source_handle.metadata().await.unwrap().modified().unwrap();
    let writable = std::fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap();
    writable
        .set_modified(stamp + Duration::from_secs(10))
        .unwrap();
    drop(writable);
    let result = preserve_ntfs_write_time(&source_handle, &staged, initial)
        .await
        .unwrap_err();
    assert_eq!(result.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        std::fs::metadata(staged).unwrap().modified().unwrap(),
        stage_before
    );
}

async fn local_path(path: &Path) -> io::Result<PathBuf> {
    let abs = std::path::absolute(path)?;
    for p in abs.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        if !ordinary(&fs::symlink_metadata(p).await?) {
            return Err(invalid("reparse point or symbolic link"));
        }
    }
    fs::canonicalize(abs).await
}
fn target_key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_owned()
    }
}
struct Plan {
    files: Vec<Job>,
    dirs: Vec<Job>,
}
async fn plan(queue: Queue) -> io::Result<Plan> {
    if queue.files.is_empty() || queue.destinations.is_empty() {
        return Err(invalid(
            "supply one or more source paths and destination directories",
        ));
    }
    if queue.files.len().saturating_mul(queue.destinations.len()) > 100_000 {
        return Err(invalid("queue exceeds 100,000 entries"));
    }
    let mut plan = Plan {
        files: Vec::new(),
        dirs: Vec::new(),
    };
    let mut roots = Vec::new();
    let mut root_keys = HashSet::new();
    let mut paths = HashSet::new();
    for dest in queue.destinations {
        check_user_path(&dest)?;
        let root = local_path(&dest).await?;
        if !fs::metadata(&root).await?.is_dir() {
            return Err(invalid("destination must be an existing directory"));
        }
        if root_keys.insert(target_key(&root)) {
            roots.push(root);
        }
    }
    for input in queue.files {
        check_user_path(&input)?;
        let source = local_path(&input).await?;
        let root_name = source
            .file_name()
            .ok_or_else(|| invalid("copying a filesystem root is not supported"))?;
        let metadata = fs::symlink_metadata(&source).await?;
        if metadata.is_dir()
            && root_keys
                .iter()
                .any(|dest| dest.starts_with(target_key(&source)))
        {
            return Err(invalid("destination is inside the source tree"));
        }
        let mut stack = vec![(source.clone(), PathBuf::from(root_name), 0, metadata)];
        while let Some((path, rel, depth, m)) = stack.pop() {
            if depth > 128 {
                return Err(invalid("source tree exceeds 128 levels"));
            }
            if !ordinary(&m) || !(m.is_dir() || m.is_file()) {
                return Err(invalid(
                    "a source tree entry is a link, reparse point or non-file",
                ));
            }
            if m.is_dir() {
                check_storage_profile(&m)?;
                check_streams(&path).await?;
            }
            for root in &roots {
                let target = root.join(&rel);
                let key = target_key(&target);
                if key == target_key(&path) || !paths.insert(key) {
                    return Err(invalid(
                        "a destination is the source or two transfers have the same target",
                    ));
                }
                if paths.len() > 100_000 {
                    return Err(invalid("queue exceeds 100,000 entries"));
                }
                let j = Job {
                    source: path.clone(),
                    target,
                };
                if m.is_dir() {
                    plan.dirs.push(j);
                } else {
                    plan.files.push(j);
                }
            }
            if m.is_dir() {
                let mut entries = fs::read_dir(&path).await?;
                let mut batch = Vec::new();
                while let Some(entry) = entries.next_entry().await? {
                    if (stack.len() + batch.len() + 1).saturating_mul(roots.len()) + paths.len()
                        > 100_000
                    {
                        return Err(invalid("queue exceeds 100,000 entries"));
                    }
                    let child = entry.path();
                    let name = entry.file_name();
                    #[cfg(windows)]
                    {
                        let check = PathBuf::from("C:\\").join(&name);
                        check_user_path(&check)?;
                    }
                    let metadata = fs::symlink_metadata(&child).await?;
                    batch.push((child, rel.join(name), depth + 1, metadata));
                }
                batch.sort_by(|a, b| b.1.cmp(&a.1));
                stack.extend(batch);
            }
        }
    }
    Ok(plan)
}
async fn create_dir(j: &Job, args: &Args) -> io::Result<&'static str> {
    wait(args.pause_file.as_deref()).await?;
    let parent = j
        .target
        .parent()
        .ok_or_else(|| invalid("missing destination parent"))?;
    local_path(parent).await?;
    check_storage_profile(&fs::symlink_metadata(parent).await?)?;
    match fs::create_dir(&j.target).await {
        Ok(()) => Ok("created-directory"),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let m = fs::symlink_metadata(&j.target).await?;
            if m.is_dir() && ordinary(&m) {
                check_storage_profile(&m)?;
                Ok("existing-directory")
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

async fn wait(pause: Option<&Path>) -> io::Result<()> {
    if let Some(p) = pause {
        loop {
            match fs::symlink_metadata(p).await {
                Ok(_) => tokio::time::sleep(Duration::from_millis(150)).await,
                Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}
async fn hash(
    path: &Path,
    pause: Option<&Path>,
    event: (bool, usize, u8, &'static str),
) -> io::Result<(u64, blake3::Hash)> {
    let m = fs::symlink_metadata(path).await?;
    check_storage_profile(&m)?;
    if !ordinary(&m) || !m.is_file() {
        return Err(invalid("cannot verify a link or non-file"));
    }
    let mut f = fs::File::open(path).await?;
    check_storage_profile(&f.metadata().await?)?;
    let mut phase = progress::Phase::start(event.0, event.1, event.2, event.3, Some(m.len()));
    let mut h = blake3::Hasher::new();
    let mut bytes = 0;
    let mut buffer = vec![0; CHUNK];
    loop {
        wait(pause).await?;
        let n = f.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        h.update(&buffer[..n]);
        phase.update(bytes);
    }
    phase.finish(bytes);
    Ok((bytes, h.finalize()))
}
async fn transfer(
    j: &Job,
    a: &Args,
    id: usize,
    attempt: u8,
) -> io::Result<(u64, blake3::Hash, &'static str)> {
    let pause = a.pause_file.as_deref();
    let event = |phase| (a.progress_json, id, attempt, phase);
    wait(pause).await?;
    let root = j
        .target
        .parent()
        .ok_or_else(|| invalid("missing destination directory"))?;
    local_path(root).await?;
    check_storage_profile(&fs::symlink_metadata(root).await?)?;
    local_path(&j.source).await?;
    check_storage_profile(&fs::symlink_metadata(&j.source).await?)?;
    check_streams(&j.source).await?;
    match fs::symlink_metadata(&j.target).await {
        Ok(_) if a.accept_verified_existing => {
            check_streams(&j.target).await?;
            let expected = hash(&j.source, pause, event("verify-source")).await?;
            if expected != hash(&j.target, pause, event("verify-existing")).await?
                || expected != hash(&j.source, pause, event("verify-source")).await?
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "existing data differs or source changed",
                ));
            }
            return Ok((expected.0, expected.1, "verified-existing"));
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination exists",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let dir = root.to_owned();
    let (file, tmp) = tokio::task::spawn_blocking(move || {
        tempfile::Builder::new()
            .prefix(".copycrate-")
            .suffix(".part")
            .tempfile_in(dir)
            .map(tempfile::NamedTempFile::into_parts)
    })
    .await
    .map_err(io::Error::other)??;
    let mut target = fs::File::from_std(file);
    check_storage_profile(&target.metadata().await?)?;
    let mut source = fs::File::open(&j.source).await?;
    let source_meta = source.metadata().await?;
    check_storage_profile(&source_meta)?;
    #[cfg(windows)]
    let initial_write_time = source_meta.modified()?;
    let mut phase = progress::Phase::start(
        a.progress_json,
        id,
        attempt,
        "copy",
        Some(source_meta.len()),
    );
    let mut h = blake3::Hasher::new();
    let mut bytes = 0;
    let mut buffer = vec![0; CHUNK];
    loop {
        wait(pause).await?;
        let n = source.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        target.write_all(&buffer[..n]).await?;
        bytes += n as u64;
        h.update(&buffer[..n]);
        phase.update(bytes);
    }
    target.flush().await?;
    target.sync_all().await?;
    drop(target);
    phase.finish(bytes);
    let expected = (bytes, h.finalize());
    verify_and_commit(
        tmp,
        j,
        expected,
        pause,
        (a.progress_json, id, attempt),
        #[cfg(windows)]
        (&source, initial_write_time),
    )
    .await?;
    Ok((expected.0, expected.1, "copied"))
}

async fn verify_and_commit(
    tmp: tempfile::TempPath,
    j: &Job,
    expected: (u64, blake3::Hash),
    pause: Option<&Path>,
    events: (bool, usize, u8),
    #[cfg(windows)] ntfs_time: (&fs::File, std::time::SystemTime),
) -> io::Result<()> {
    let event = |phase| (events.0, events.1, events.2, phase);
    if expected != hash(&tmp, pause, event("verify-staged")).await?
        || expected != hash(&j.source, pause, event("verify-source")).await?
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "verification failed or source changed",
        ));
    }
    let root = j
        .target
        .parent()
        .ok_or_else(|| invalid("missing destination directory"))?;
    local_path(root).await?;
    check_storage_profile(&fs::symlink_metadata(root).await?)?;
    check_storage_profile(&fs::symlink_metadata(&j.source).await?)?;
    check_streams(&j.source).await?;
    #[cfg(windows)]
    preserve_ntfs_write_time(ntfs_time.0, &tmp, ntfs_time.1).await?;
    let dest = j.target.clone();
    tokio::task::spawn_blocking(move || tmp.persist_noclobber(dest))
        .await
        .map_err(io::Error::other)?
        .map_err(|err| err.error)?;
    Ok(())
}
async fn run(id: usize, job: Job, args: Arc<Args>) -> Row {
    if args.progress_json {
        progress::emit(
            true,
            "job-start",
            serde_json::json!({"id":id,"source":job.source,"target":job.target}),
        );
    }
    let mut attempts = 0;
    let result = loop {
        attempts += 1;
        match transfer(&job, &args, id, attempts).await {
            Err(e) if attempts <= args.retries && transient(&e) => {
                if args.progress_json {
                    progress::emit(
                        true,
                        "retry",
                        serde_json::json!({"id":id,"attempt":attempts,"error":e.to_string()}),
                    );
                }
                tokio::time::sleep(Duration::from_millis(100 * 2u64.pow(attempts as u32 - 1))).await
            }
            r => break r,
        }
    };
    let row = match result {
        Ok((bytes, digest, status)) => Row {
            id,
            job,
            status,
            bytes,
            blake3: Some(digest.to_hex().to_string()),
            attempts,
            error: None,
        },
        Err(e) => Row {
            id,
            job,
            status: "failed",
            bytes: 0,
            blake3: None,
            attempts,
            error: Some(e.to_string()),
        },
    };
    progress::emit(args.progress_json, "job-end", &row);
    row
}
fn transient(e: &io::Error) -> bool {
    (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
        || matches!(
            e.kind(),
            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        )
}
fn html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn csv(value: &str) -> String {
    // Prefix formula-like cells before quoting them for spreadsheet consumers.
    let guard = value.starts_with(['\t', '\r', '\n'])
        || value.trim_start().starts_with(['=', '+', '-', '@']);
    format!(
        "\"{}{}\"",
        if guard { "'" } else { "" },
        value.replace('"', "\"\"")
    )
}
fn output(rows: &[Row], format: ReportFormat) -> io::Result<()> {
    use std::io::Write;
    let mut w = std::io::stdout().lock();
    let columns = [
        "id", "source", "target", "status", "bytes", "blake3", "attempts", "error",
    ];
    match format {
        ReportFormat::Json => {
            serde_json::to_writer_pretty(&mut w, rows)?;
            writeln!(w)
        }
        ReportFormat::Csv | ReportFormat::Html => {
            let is_html = matches!(format, ReportFormat::Html);
            if is_html {
                writeln!(
                    w,
                    "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>CopyCrate report</title><h1>CopyCrate report</h1><table><thead><tr>"
                )?;
                for col in columns {
                    write!(w, "<th scope=\"col\">{col}</th>")?;
                }
                writeln!(w, "</tr></thead><tbody>")?;
            } else {
                write!(w, "{}\r\n", columns.join(","))?;
            }
            for r in rows {
                let cells = [
                    r.id.to_string(),
                    r.job.source.display().to_string(),
                    r.job.target.display().to_string(),
                    r.status.into(),
                    r.bytes.to_string(),
                    r.blake3.clone().unwrap_or_default(),
                    r.attempts.to_string(),
                    r.error.clone().unwrap_or_default(),
                ];
                if is_html {
                    write!(w, "<tr>")?;
                    for cell in &cells {
                        write!(w, "<td>{}</td>", html(cell))?;
                    }
                    writeln!(w, "</tr>")?;
                } else {
                    write!(
                        w,
                        "{}\r\n",
                        cells.iter().map(|v| csv(v)).collect::<Vec<_>>().join(",")
                    )?;
                }
            }
            if is_html {
                writeln!(w, "</tbody></table></html>")?;
            }
            Ok(())
        }
    }
}

async fn execute(args: Args) -> Result<bool, Box<dyn std::error::Error>> {
    progress::emit(args.progress_json, "scan-start", serde_json::json!({}));
    const MAX_QUEUE_BYTES: u64 = 8 * 1024 * 1024;
    let reader = fs::File::open(&args.queue).await?;
    if !reader.metadata().await?.is_file() {
        return Err(invalid("queue must be a regular file").into());
    }
    let mut raw = Vec::new();
    reader
        .take(MAX_QUEUE_BYTES + 1)
        .read_to_end(&mut raw)
        .await?;
    if raw.len() as u64 > MAX_QUEUE_BYTES {
        return Err(invalid("queue exceeds 8 MiB").into());
    }
    let plan = plan(serde_json::from_slice(&raw)?).await?;
    if args.progress_json {
        progress::emit(
            true,
            "scan-end",
            serde_json::json!({"files":plan.files.len(),"directories":plan.dirs.len()}),
        );
    }
    let offset = plan.dirs.len();
    let mut rows = Vec::new();
    for (id, job) in plan.dirs.into_iter().enumerate() {
        let result = create_dir(&job, &args).await;
        let (status, error) = match result {
            Ok(status) => (status, None),
            Err(e) => ("failed", Some(e.to_string())),
        };
        let row = Row {
            id,
            job,
            status,
            bytes: 0,
            blake3: None,
            attempts: 1,
            error,
        };
        progress::emit(args.progress_json, "job-end", &row);
        rows.push(row);
    }
    let mut jobs = plan
        .files
        .into_iter()
        .enumerate()
        .map(|(id, job)| (id + offset, job));
    let workers = args.workers as usize;
    let args = Arc::new(args);
    let mut set = JoinSet::new();
    loop {
        while set.len() < workers {
            if let Some((id, job)) = jobs.next() {
                set.spawn(run(id, job, Arc::clone(&args)));
            } else {
                break;
            }
        }
        match set.join_next().await {
            Some(row) => rows.push(row?),
            None => break,
        }
    }
    rows.sort_by_key(|r| r.id);
    let clean = rows.iter().all(|r| r.error.is_none());
    output(&rows, args.report)?;
    Ok(clean)
}
#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args = Args::parse();
    let json = args.progress_json;
    match execute(args).await {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::from(1),
        Err(e) => {
            if json {
                progress::emit(true, "fatal", serde_json::json!({"error":e.to_string()}));
            } else {
                eprintln!("CopyCrate: {e}");
            }
            std::process::ExitCode::from(2)
        }
    }
}
