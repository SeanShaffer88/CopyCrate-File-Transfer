#[cfg(all(test, windows))]
mod native_copy_proof;
#[cfg(windows)]
mod origin;

use clap::Parser;
use copycrate::exclude;
use copycrate::queue::{MAX_QUEUE_BYTES, Queue, check_entry_limit, check_user_path, parse_queue};
use copycrate::{TRANSFER_SKIPPED, TRANSFER_STOPPED};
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
    /// Save a full transfer report for a later failed-row retry.
    RetryJson,
    /// Save an updated full report after retrying failures.
    RetryNextJson,
    Csv,
    Html,
}

#[derive(Parser)]
#[command(about = "Copy files without overwriting existing data", version)]
struct Args {
    /// JSON queue with files and existing destination directories.
    #[arg(required_unless_present = "sources", conflicts_with_all = ["sources", "destinations"])]
    queue: Option<PathBuf>,
    /// Absolute file or directory path. Repeat for each source.
    #[arg(long = "source", value_name = "PATH", requires = "destinations")]
    sources: Vec<PathBuf>,
    /// Existing absolute destination directory. Repeat for each destination.
    #[arg(long = "destination", value_name = "DIR", requires = "sources")]
    destinations: Vec<PathBuf>,
    /// Format of the report printed to stdout.
    #[arg(long, value_enum, default_value = "json")]
    report: ReportFormat,
    /// Write opt-in JSON-lines progress events to standard error.
    #[arg(long)]
    progress_json: bool,
    /// Inspect the plan without creating or hashing transfer files.
    #[arg(long, conflicts_with_all = ["pause_file", "stop_file", "preserve_origin_marker", "accept_verified_existing"])]
    preview: bool,
    /// Retry failed rows from a complete prior retry report.
    #[arg(long, value_name = "REPORT.json", conflicts_with = "preview")]
    retry_failed: Option<PathBuf>,
    /// Maximum simultaneous transfers.
    #[arg(long,default_value="4",value_parser=clap::value_parser!(u8).range(1..=32))]
    workers: u8,
    /// Retry transient transfers this many times.
    #[arg(long,default_value="2",value_parser=clap::value_parser!(u8).range(0..=8))]
    retries: u8,
    /// While this marker exists, workers pause between chunks. Remove it to resume.
    #[arg(long)]
    pause_file: Option<PathBuf>,
    /// Stop safely when this marker appears. Keep finished transfers.
    #[arg(long)]
    stop_file: Option<PathBuf>,
    /// A marker named with a transfer row ID skips that file cooperatively.
    #[arg(long, value_name = "LOCAL_DIR", conflicts_with = "preview")]
    skip_dir: Option<PathBuf>,
    /// Experimental: preserve and verify a Windows origin marker on new NTFS copies.
    #[arg(long, conflicts_with = "accept_verified_existing")]
    preserve_origin_marker: bool,
    /// Skip matching files or folders inside a selected source folder. Repeatable.
    #[arg(long, value_name = "PATTERN")]
    exclude_name: Vec<String>,
    /// Read and compare an existing file rather than reporting a conflict.
    #[arg(long)]
    accept_verified_existing: bool,
    /// Copy conflicting ordinary files to an unused sibling name. Never replace files.
    #[arg(long, conflicts_with_all = ["accept_verified_existing", "retry_failed"])]
    keep_both: bool,
    /// Limit combined destination writes to this many MiB per second.
    #[arg(long, value_name = "MIB_PER_SEC", value_parser=clap::value_parser!(u32).range(1..=10_000))]
    limit_mib: Option<u32>,
    #[arg(skip)]
    write_limit: Option<tokio::sync::Mutex<tokio::time::Instant>>,
}
#[derive(Clone, Serialize)]
struct Job {
    source: PathBuf,
    target: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    requested_target: Option<PathBuf>,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamProfile {
    Plain,
    OriginMarker,
}

#[cfg(windows)]
fn inspect_streams(path: &Path) -> io::Result<StreamProfile> {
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
    // The string is NUL-terminated and the writable buffer has WIN32_FIND_STREAM_DATA layout.
    let handle = unsafe { FindFirstStreamW(wide_path.as_ptr(), 0, &mut data, 0) };
    if handle as isize == -1 {
        return stream_search_failure(io::Error::last_os_error(), || {
            read_only_cdfs_without_streams(path)
        })
        .map(|()| StreamProfile::Plain);
    }
    let result = (|| {
        let mut seen_default = false;
        let mut seen_origin = false;
        loop {
            let name = data.name.split(|u| *u == 0).next().unwrap_or_default();
            let name = String::from_utf16_lossy(name);
            if name == "::$DATA" && !seen_default {
                seen_default = true;
            } else if name.eq_ignore_ascii_case(":Zone.Identifier:$DATA") && !seen_origin {
                seen_origin = true;
            } else {
                return Err(invalid(
                    "named streams are not supported. This item was left unchanged.",
                ));
            }
            // Unknown or duplicate streams are refused immediately, so at most two are accepted.
            if unsafe { FindNextStreamW(handle, &mut data) } == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(38) {
                    return Err(err);
                }
                break;
            }
        }
        if seen_origin {
            Ok(StreamProfile::OriginMarker)
        } else {
            Ok(StreamProfile::Plain)
        }
    })();
    unsafe {
        FindClose(handle);
    }
    result
}

#[cfg(windows)]
fn ensure_no_named_streams(path: &Path) -> io::Result<()> {
    match inspect_streams(path)? {
        StreamProfile::Plain => Ok(()),
        StreamProfile::OriginMarker => Err(invalid(
            "Windows origin marker (Zone.Identifier) cannot be preserved. This item was left unchanged.",
        )),
    }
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
const ALTERNATE_LIMIT: u16 = 64;

fn alternate_path(target: &Path, index: u16) -> Option<PathBuf> {
    let limit = |name: &str| {
        if cfg!(windows) {
            name.encode_utf16().count()
        } else {
            name.len()
        }
    };
    let stem = target.file_stem()?.to_str()?;
    let ext = target
        .extension()
        .map(|ext| ext.to_str())
        .unwrap_or(Some(""))?;
    let suffix = if ext.is_empty() {
        format!(" (Fluxit {index})")
    } else {
        format!(" (Fluxit {index}).{ext}")
    };
    let room = 255usize.checked_sub(limit(&suffix))?;
    let mut name = String::new();
    let mut used = 0;
    for c in stem.chars() {
        used += if cfg!(windows) {
            c.len_utf16()
        } else {
            c.len_utf8()
        };
        if used > room {
            break;
        }
        name.push(c);
    }
    if name.is_empty() {
        return None;
    }
    name.push_str(&suffix);
    Some(target.with_file_name(name))
}

fn job_paths(plan: &Plan) -> HashSet<PathBuf> {
    plan.dirs
        .iter()
        .chain(&plan.files)
        .flat_map(|job| [target_key(&job.target), target_key(&job.source)])
        .collect()
}

async fn choose_alternates(plan: &mut Plan) -> usize {
    use std::collections::HashMap;
    let mut reserved = job_paths(plan);
    let mut ordinary_parents = HashMap::new();
    let mut renamed = 0;
    for job in &mut plan.files {
        let Some(parent) = job.target.parent() else {
            continue;
        };
        let safe_parent = match ordinary_parents.get(parent) {
            Some(&ok) => ok,
            None => {
                let ok = local_path(parent).await.is_ok()
                    && fs::symlink_metadata(parent)
                        .await
                        .is_ok_and(|meta| ordinary(&meta) && meta.is_dir());
                ordinary_parents.insert(parent.to_owned(), ok);
                ok
            }
        };
        if !safe_parent
            || !fs::symlink_metadata(&job.target)
                .await
                .is_ok_and(|m| ordinary(&m) && m.is_file())
        {
            continue;
        }
        for index in 1..=ALTERNATE_LIMIT {
            let Some(candidate) = alternate_path(&job.target, index) else {
                break;
            };
            let key = target_key(&candidate);
            if reserved.contains(&key) {
                continue;
            }
            match fs::symlink_metadata(&candidate).await {
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    reserved.insert(key);
                    job.requested_target = Some(std::mem::replace(&mut job.target, candidate));
                    renamed += 1;
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }
    renamed
}

fn accept_recorded_target(
    job: &mut Job,
    row: &PriorRow,
    directory: bool,
    reserved: &mut HashSet<PathBuf>,
) -> bool {
    let Some(original) = &row.requested_target else {
        return row.target.as_os_str() == job.target.as_os_str();
    };
    if directory
        || original.as_os_str() != job.target.as_os_str()
        || !(1..=ALTERNATE_LIMIT).any(|i| {
            alternate_path(original, i)
                .is_some_and(|path| path.as_os_str() == row.target.as_os_str())
        })
        || !reserved.insert(target_key(&row.target))
    {
        return false;
    }
    job.requested_target = Some(original.clone());
    job.target = row.target.clone();
    true
}

struct Plan {
    files: Vec<Job>,
    dirs: Vec<Job>,
    excluded: usize,
}
async fn plan(queue: Queue, exclusions: &exclude::Exclusions) -> io::Result<Plan> {
    if queue.files.is_empty() || queue.destinations.is_empty() {
        return Err(invalid(
            "supply one or more source paths and destination directories",
        ));
    }
    check_entry_limit(&queue)?;
    let mut plan = Plan {
        files: Vec::new(),
        dirs: Vec::new(),
        excluded: 0,
    };
    let mut scanned = 0;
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
                let checked = match check_storage_profile(&m) {
                    Ok(()) => check_streams(&path).await,
                    Err(err) => Err(err),
                };
                checked.map_err(|err| {
                    let label = path.to_string_lossy();
                    let label = label.strip_prefix(r"\\?\").unwrap_or(&label);
                    let label: String = label.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
                    io::Error::new(
                        err.kind(),
                        format!("Source folder \"{label}\" blocks this queue. No transfers started. Reason: {err}"),
                    )
                })?;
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
                    requested_target: None,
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
                    let name = entry.file_name();
                    if exclusions.active() {
                        scanned += 1;
                        if scanned > 100_000 {
                            return Err(invalid("exclusion scan exceeds 100,000 entries"));
                        }
                        if exclusions.matches(&name) {
                            plan.excluded += 1;
                            continue;
                        }
                    }
                    if (stack.len() + batch.len() + 1).saturating_mul(roots.len()) + paths.len()
                        > 100_000
                    {
                        return Err(invalid("queue exceeds 100,000 entries"));
                    }
                    let child = entry.path();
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
#[derive(Clone, Copy)]
enum PreviewParent {
    Existing,
    Pending,
    Blocked,
}

async fn preview_target(
    job: &Job,
    directory: bool,
    parent: PreviewParent,
) -> io::Result<(&'static str, PreviewParent)> {
    if matches!(parent, PreviewParent::Blocked) {
        return Err(invalid("a destination parent is blocked"));
    }

    // Check source properties without reading or hashing its bytes.
    if !directory {
        let meta = fs::symlink_metadata(&job.source).await?;
        if !ordinary(&meta) || !meta.is_file() {
            return Err(invalid("source is no longer an ordinary file"));
        }
        check_storage_profile(&meta)?;
        check_streams(&job.source).await?;
    }

    if matches!(parent, PreviewParent::Pending) {
        // Do not inspect a child beneath a parent that is not on disk.
        return Ok((
            if directory {
                "preview-would-create-after-parent"
            } else {
                "preview-would-copy-after-parent"
            },
            PreviewParent::Pending,
        ));
    }

    match fs::symlink_metadata(&job.target).await {
        Ok(meta) if directory && ordinary(&meta) && meta.is_dir() => {
            check_storage_profile(&meta)?;
            Ok(("preview-existing-directory", PreviewParent::Existing))
        }
        Ok(meta) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            if !ordinary(&meta) {
                "destination is a link or reparse point"
            } else if !directory && meta.is_file() {
                "destination file already exists; contents were not verified"
            } else {
                "destination exists with a different entry type"
            },
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((
            if directory {
                "preview-would-create-directory"
            } else {
                "preview-would-copy"
            },
            PreviewParent::Pending,
        )),
        Err(e) => Err(e),
    }
}

async fn preview(plan: Plan, args: &Args) -> io::Result<bool> {
    use std::collections::HashMap;
    let mut parents = HashMap::new();
    let mut rows = Vec::with_capacity(plan.dirs.len() + plan.files.len());
    // The transfer plan lists each directory before its own descendants.
    let entries = plan
        .dirs
        .into_iter()
        .map(|job| (true, job))
        .chain(plan.files.into_iter().map(|job| (false, job)));
    for (id, (directory, job)) in entries.enumerate() {
        let parent = job
            .target
            .parent()
            .ok_or_else(|| invalid("missing destination parent"))?;
        let parent_key = target_key(parent);
        let result = match parents.get(&parent_key).copied() {
            Some(PreviewParent::Blocked) => Err(invalid("a destination parent is blocked")),
            Some(state) => preview_target(&job, directory, state).await,
            None => match fs::symlink_metadata(parent).await {
                Ok(meta) if ordinary(&meta) && meta.is_dir() => {
                    match check_storage_profile(&meta) {
                        Ok(()) => {
                            parents.insert(parent_key, PreviewParent::Existing);
                            preview_target(&job, directory, PreviewParent::Existing).await
                        }
                        Err(e) => Err(e),
                    }
                }
                Ok(_) => Err(invalid("destination root is not an ordinary directory")),
                Err(e) => Err(e),
            },
        };
        let (status, state, error) = match result {
            Ok((status, state)) => (status, state, None),
            Err(e) => (
                if e.kind() == io::ErrorKind::AlreadyExists {
                    "preview-conflict"
                } else {
                    "preview-blocked"
                },
                PreviewParent::Blocked,
                Some(e.to_string()),
            ),
        };
        if directory {
            parents.insert(target_key(&job.target), state);
        }
        let row = Row {
            id,
            job,
            status,
            bytes: 0,
            blake3: None,
            attempts: 0,
            error,
        };
        progress::emit(args.progress_json, "preview-row", &row);
        rows.push(row);
    }
    let clean = rows.iter().all(|r| r.error.is_none());
    output(&rows, args.report)?;
    Ok(clean)
}
async fn create_dir(j: &Job, args: &Args) -> io::Result<&'static str> {
    Control::from(args).wait().await?;
    let parent = j
        .target
        .parent()
        .ok_or_else(|| invalid("missing destination parent"))?;
    local_path(parent).await?;
    check_storage_profile(&fs::symlink_metadata(parent).await?)?;
    Control::from(args).wait().await?;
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

#[derive(Clone, Copy, Default)]
struct Control<'a> {
    pause: Option<&'a Path>,
    stop: Option<&'a Path>,
    skip: Option<&'a Path>,
}

impl<'a> From<&'a Args> for Control<'a> {
    fn from(args: &'a Args) -> Self {
        Self {
            pause: args.pause_file.as_deref(),
            stop: args.stop_file.as_deref(),
            skip: None,
        }
    }
}

impl Control<'_> {
    async fn wait(self) -> io::Result<()> {
        loop {
            if let Some(stop) = self.stop {
                match fs::symlink_metadata(stop).await {
                    Ok(_) => return Err(io::Error::other(TRANSFER_STOPPED)),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            if let Some(skip) = self.skip {
                match fs::symlink_metadata(skip).await {
                    Ok(_) => return Err(io::Error::other(TRANSFER_SKIPPED)),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            match self.pause {
                None => return Ok(()),
                Some(pause) => match fs::symlink_metadata(pause).await {
                    Ok(_) => tokio::time::sleep(Duration::from_millis(150)).await,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => return Err(e),
                },
            }
        }
    }
}
async fn hash(
    path: &Path,
    control: Control<'_>,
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
        control.wait().await?;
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
    let skip = a.skip_dir.as_ref().map(|dir| dir.join(id.to_string()));
    let control = Control {
        skip: skip.as_deref(),
        ..Control::from(a)
    };
    let event = |phase| (a.progress_json, id, attempt, phase);
    control.wait().await?;
    let root = j
        .target
        .parent()
        .ok_or_else(|| invalid("missing destination directory"))?;
    local_path(root).await?;
    check_storage_profile(&fs::symlink_metadata(root).await?)?;
    local_path(&j.source).await?;
    check_storage_profile(&fs::symlink_metadata(&j.source).await?)?;
    #[cfg(windows)]
    let origin = if a.preserve_origin_marker {
        origin::snapshot(&j.source).await?
    } else {
        check_streams(&j.source).await?;
        None
    };
    #[cfg(not(windows))]
    check_streams(&j.source).await?;
    match fs::symlink_metadata(&j.target).await {
        Ok(_) if a.accept_verified_existing => {
            check_streams(&j.target).await?;
            let expected = hash(&j.source, control, event("verify-source")).await?;
            if expected != hash(&j.target, control, event("verify-existing")).await?
                || expected != hash(&j.source, control, event("verify-source")).await?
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
        control.wait().await?;
        let n = source.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        if let Some(limit) = &a.write_limit {
            let mut next = limit.lock().await;
            control.wait().await?;
            let rate = u64::from(a.limit_mib.expect("limit configured")) * 1024 * 1024;
            let delay = Duration::from_secs_f64(n as f64 / rate as f64);
            let end = (*next).max(tokio::time::Instant::now()) + delay;
            // Pace the combined worker feed, with cooperative stop/pause checks.
            while let Some(left) = end.checked_duration_since(tokio::time::Instant::now()) {
                if left.is_zero() {
                    break;
                }
                tokio::time::sleep(left.min(Duration::from_millis(100))).await;
                control.wait().await?;
            }
            *next = tokio::time::Instant::now();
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
        control,
        (a.progress_json, id, attempt),
        #[cfg(windows)]
        (&source, initial_write_time),
        #[cfg(windows)]
        origin,
    )
    .await?;
    Ok((expected.0, expected.1, "copied"))
}

async fn verify_and_commit(
    tmp: tempfile::TempPath,
    j: &Job,
    expected: (u64, blake3::Hash),
    control: Control<'_>,
    events: (bool, usize, u8),
    #[cfg(windows)] ntfs_time: (&fs::File, std::time::SystemTime),
    #[cfg(windows)] origin: Option<origin::Snapshot>,
) -> io::Result<()> {
    let event = |phase| (events.0, events.1, events.2, phase);
    if expected != hash(&tmp, control, event("verify-staged")).await?
        || expected != hash(&j.source, control, event("verify-source")).await?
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
    #[cfg(windows)]
    let _origin_lock = if let Some(origin) = origin {
        Some(origin::stage_and_verify(&j.source, &tmp, origin).await?)
    } else {
        check_streams(&j.source).await?;
        None
    };
    #[cfg(not(windows))]
    check_streams(&j.source).await?;
    #[cfg(windows)]
    preserve_ntfs_write_time(ntfs_time.0, &tmp, ntfs_time.1).await?;
    control.wait().await?;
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
        ReportFormat::RetryJson | ReportFormat::RetryNextJson => {
            Err(invalid("retry report requires a transfer"))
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

async fn read_queue(path: &Path) -> Result<Queue, Box<dyn std::error::Error>> {
    let reader = fs::File::open(path).await?;
    if !reader.metadata().await?.is_file() {
        return Err(invalid("queue must be a regular file").into());
    }
    let mut raw = Vec::new();
    reader
        .take(MAX_QUEUE_BYTES + 1)
        .read_to_end(&mut raw)
        .await?;
    Ok(parse_queue(&raw)?)
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum EntryKind {
    File,
    Directory,
}

fn output_retry(rows: &[Row], directories: usize) -> io::Result<()> {
    use std::io::Write;

    #[derive(Serialize)]
    struct RetryRow<'a> {
        kind: EntryKind,
        #[serde(flatten)]
        row: &'a Row,
    }
    #[derive(Serialize)]
    struct RetryReport<'a> {
        schema: u8,
        rows: Vec<RetryRow<'a>>,
    }

    let rows = rows
        .iter()
        .map(|row| RetryRow {
            kind: if row.id < directories {
                EntryKind::Directory
            } else {
                EntryKind::File
            },
            row,
        })
        .collect();
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &RetryReport { schema: 1, rows })?;
    writeln!(out)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PriorReport {
    schema: u8,
    rows: Vec<PriorRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    not_reverified: Option<Vec<usize>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PriorRow {
    kind: EntryKind,
    id: usize,
    source: PathBuf,
    target: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requested_target: Option<PathBuf>,
    status: String,
    bytes: u64,
    #[serde(deserialize_with = "required_nullable")]
    blake3: Option<String>,
    attempts: u8,
    #[serde(deserialize_with = "required_nullable")]
    error: Option<String>,
}

fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

async fn read_retry(path: &Path, plan: &mut Plan) -> io::Result<PriorReport> {
    const MAX_REPORT_BYTES: u64 = 64 * 1024 * 1024;
    let reader = fs::File::open(path).await?;
    let info = reader.metadata().await?;
    if !info.is_file() {
        return Err(invalid("retry report must be a regular file"));
    }
    if info.len() > MAX_REPORT_BYTES {
        return Err(invalid("retry report exceeds 64 MiB"));
    }
    let mut raw = Vec::new();
    reader
        .take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut raw)
        .await?;
    if raw.len() as u64 > MAX_REPORT_BYTES {
        return Err(invalid("retry report exceeds 64 MiB"));
    }
    let report: PriorReport = serde_json::from_slice(&raw)
        .map_err(|_| invalid("retry report must be a complete prior retry-json report"))?;
    match (report.schema, &report.not_reverified) {
        (1, None) => {}
        (2, Some(ids))
            if ids.windows(2).all(|pair| pair[0] < pair[1])
                && ids.iter().all(|&id| {
                    report
                        .rows
                        .get(id)
                        .is_some_and(|row| row.status != "failed")
                }) => {}
        _ => {
            return Err(invalid(
                "unsupported retry report schema or invalid historical rows",
            ));
        }
    }
    if report.rows.len() != plan.dirs.len() + plan.files.len() {
        return Err(invalid(
            "retry report length does not match the current plan",
        ));
    }
    let mut reserved = job_paths(plan);
    let directories = plan.dirs.len();
    for (id, (job, row)) in plan
        .dirs
        .iter_mut()
        .chain(&mut plan.files)
        .zip(&report.rows)
        .enumerate()
    {
        if row.id != id
            || row.source.as_os_str() != job.source.as_os_str()
            || !accept_recorded_target(job, row, id < directories, &mut reserved)
        {
            return Err(invalid("retry report rows do not match the current plan"));
        }
        let directory = id < directories;
        if (row.kind == EntryKind::Directory) != directory {
            return Err(invalid(
                "retry report entry kind does not match the current plan",
            ));
        }
        let valid_attempts = if directory {
            row.attempts == 1
        } else {
            (1..=9).contains(&row.attempts)
        };
        let blank = row.bytes == 0 && row.blake3.is_none();
        let successful = row.error.is_none();
        let valid_hash = row.blake3.as_ref().is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
        let valid = match row.status.as_str() {
            "failed" => blank && row.error.as_ref().is_some_and(|e| !e.is_empty()),
            "created-directory" | "existing-directory" => directory && blank && successful,
            "copied" | "verified-existing" => !directory && valid_hash && successful,
            _ => false,
        };
        if !valid_attempts || !valid {
            return Err(invalid("retry report contains an invalid transfer result"));
        }
    }
    Ok(report)
}

fn output_next_retry(mut prior: PriorReport, rows: Vec<Row>) -> io::Result<()> {
    use std::io::Write;
    let mut attempts = rows.into_iter();
    let mut not_reverified = Vec::new();
    for row in &mut prior.rows {
        if row.status != "failed" {
            not_reverified.push(row.id);
            continue;
        }
        let attempt = attempts
            .next()
            .filter(|attempt| attempt.id == row.id)
            .ok_or_else(|| invalid("retry result is missing an attempted row"))?;
        row.status = attempt.status.into();
        row.bytes = attempt.bytes;
        row.blake3 = attempt.blake3;
        row.attempts = attempt.attempts;
        row.error = attempt.error;
    }
    if attempts.next().is_some() {
        return Err(invalid("retry result has an unexpected attempted row"));
    }
    prior.schema = 2;
    prior.not_reverified = Some(not_reverified);
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &prior)?;
    writeln!(out)
}

async fn execute(mut args: Args) -> Result<bool, Box<dyn std::error::Error>> {
    if let Some(dir) = &args.skip_dir {
        check_user_path(dir)?;
        let checked = local_path(dir).await?;
        if !fs::symlink_metadata(&checked).await?.is_dir() {
            return Err(
                invalid("skip marker location must be an existing ordinary directory").into(),
            );
        }
        args.skip_dir = Some(checked);
    }
    if !cfg!(windows) && args.preserve_origin_marker {
        return Err(invalid("origin marker preservation is only supported on Windows").into());
    }
    if matches!(args.report, ReportFormat::RetryJson)
        && (args.preview || args.retry_failed.is_some())
    {
        return Err(invalid("retry-json output requires a full transfer").into());
    }
    if matches!(args.report, ReportFormat::RetryNextJson) && args.retry_failed.is_none() {
        return Err(invalid("retry-next-json output requires --retry-failed").into());
    }
    progress::emit(args.progress_json, "scan-start", serde_json::json!({}));
    let queue = if let Some(path) = args.queue.take() {
        read_queue(&path).await?
    } else {
        Queue {
            files: std::mem::take(&mut args.sources),
            destinations: std::mem::take(&mut args.destinations),
            exclude_names: vec![],
        }
    };
    if !queue.exclude_names.is_empty() && !args.exclude_name.is_empty() {
        return Err(invalid("use queue exclusion names or CLI exclusion flags, not both").into());
    }
    let exclusions = exclude::Exclusions::new(if args.exclude_name.is_empty() {
        &queue.exclude_names
    } else {
        &args.exclude_name
    })?;
    let mut plan = plan(queue, &exclusions).await?;
    if args.limit_mib.is_some() {
        args.write_limit = Some(tokio::sync::Mutex::new(tokio::time::Instant::now()));
    }
    let renamed = if args.keep_both {
        choose_alternates(&mut plan).await
    } else {
        0
    };
    if args.progress_json {
        progress::emit(
            true,
            "scan-end",
            serde_json::json!({"files":plan.files.len(),"directories":plan.dirs.len(),"excluded":plan.excluded,"renamed":renamed}),
        );
    } else if plan.excluded > 0 {
        eprintln!("CopyCrate: excluded {} source entries", plan.excluded);
    }
    if args.preview {
        return Ok(preview(plan, &args).await?);
    }
    let retry = if let Some(path) = args.retry_failed.take() {
        let prior = read_retry(&path, &mut plan).await?;
        let eligible = prior
            .rows
            .iter()
            .filter(|row| row.status == "failed")
            .count();
        let skipped = prior.rows.len() - eligible;
        if args.progress_json {
            progress::emit(
                true,
                "retry-selection",
                serde_json::json!({"selected":eligible,"skipped_not_reverified":skipped}),
            );
        } else {
            eprintln!(
                "CopyCrate: retrying {eligible}; skipped {skipped} prior successes without reverifying"
            );
        }
        Some(prior)
    } else {
        None
    };
    let selected = |id: usize| {
        retry
            .as_ref()
            .is_none_or(|prior| prior.rows[id].status == "failed")
    };
    let offset = plan.dirs.len();
    let mut rows = Vec::new();
    for (id, job) in plan.dirs.into_iter().enumerate() {
        if !selected(id) {
            continue;
        }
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
        .map(|(id, job)| (id + offset, job))
        .filter(|(id, _)| selected(*id));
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
    if matches!(args.report, ReportFormat::RetryJson) {
        output_retry(&rows, offset)?;
    } else if matches!(args.report, ReportFormat::RetryNextJson) {
        output_next_retry(retry.ok_or_else(|| invalid("missing prior report"))?, rows)?;
    } else {
        output(&rows, args.report)?;
    }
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

#[cfg(all(test, windows))]
#[tokio::test]
async fn stop_discards_staged_copy_without_committing_it() {
    use std::io::Write;
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, b"correct").unwrap();
    let target = root.path().join("target");
    let file = fs::File::open(&source).await.unwrap();
    let modified = file.metadata().await.unwrap().modified().unwrap();
    let mut staged = tempfile::NamedTempFile::new_in(root.path()).unwrap();
    staged.write_all(b"correct").unwrap();
    staged.as_file().sync_all().unwrap();
    let staging_name = staged.path().to_owned();
    let marker = root.path().join("stop");
    std::fs::write(&marker, []).unwrap();
    let err = verify_and_commit(
        staged.into_temp_path(),
        &Job {
            source: source.clone(),
            target: target.clone(),
            requested_target: None,
        },
        (7, blake3::hash(b"correct")),
        Control {
            pause: None,
            stop: Some(&marker),
            skip: None,
        },
        (false, 0, 1),
        (&file, modified),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.to_string(), TRANSFER_STOPPED);
    assert!(!target.exists());
    assert!(!staging_name.exists());
    assert_eq!(std::fs::read(source).unwrap(), b"correct");
}
