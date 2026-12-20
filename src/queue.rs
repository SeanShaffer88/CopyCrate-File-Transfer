use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
};

pub const MAX_QUEUE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Queue {
    pub files: Vec<PathBuf>,
    pub destinations: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_names: Vec<String>,
}

pub fn parse_queue(raw: &[u8]) -> io::Result<Queue> {
    if raw.len() as u64 > MAX_QUEUE_BYTES {
        return Err(invalid("queue exceeds 8 MiB"));
    }
    let queue: Queue = serde_json::from_slice(raw)?;
    crate::exclude::Exclusions::new(&queue.exclude_names)?;
    Ok(queue)
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

pub fn check_entry_limit(queue: &Queue) -> io::Result<()> {
    if queue.files.len().saturating_mul(queue.destinations.len()) > 100_000 {
        return Err(invalid("queue exceeds 100,000 entries"));
    }
    Ok(())
}

#[cfg(windows)]
pub fn check_user_path(path: &Path) -> io::Result<()> {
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
pub fn check_user_path(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(all(windows, feature = "desktop"))]
pub mod document {
    use super::*;
    use std::{
        fs,
        io::{Read, Write},
        os::windows::fs::MetadataExt,
    };

    // Allow partial queues, but bound the number of desktop widgets.
    const MAX_DESKTOP_PATHS: usize = 1000;

    fn validate_intent(queue: &Queue) -> io::Result<()> {
        if queue.files.len() + queue.destinations.len() > MAX_DESKTOP_PATHS {
            return Err(invalid("queue exceeds 1,000 desktop paths"));
        }
        check_entry_limit(queue)?;
        crate::exclude::Exclusions::new(&queue.exclude_names)?;
        for path in queue.files.iter().chain(&queue.destinations) {
            check_user_path(path)?;
        }
        Ok(())
    }

    pub(crate) fn check_document_location(path: &Path) -> io::Result<&Path> {
        check_user_path(path)?;
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("json"))
        {
            return Err(invalid("choose a .json queue file"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| invalid("queue file must be in an existing folder"))?;
        for component in parent.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            let metadata = fs::symlink_metadata(component)?;
            if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
                return Err(invalid(
                    "queue file must be in ordinary local folders, not a reparse path",
                ));
            }
        }
        Ok(parent)
    }

    pub(crate) fn read_bytes(path: &Path, limit: u64, limit_message: &str) -> io::Result<Vec<u8>> {
        check_document_location(path)?;
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid("queue must be a regular file, not a reparse point"));
        }
        let reader = fs::File::open(path)?;
        if !reader.metadata()?.is_file() {
            return Err(invalid("queue must be a regular file"));
        }
        let mut bytes = Vec::new();
        reader.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(invalid(limit_message));
        }
        Ok(bytes)
    }

    pub fn read(path: &Path) -> io::Result<Queue> {
        let queue = parse_queue(&read_bytes(path, MAX_QUEUE_BYTES, "queue exceeds 8 MiB")?)?;
        validate_intent(&queue)?;
        Ok(queue)
    }

    pub fn read_retry_report(path: &Path) -> io::Result<Vec<u8>> {
        read_bytes(path, 64 * 1024 * 1024, "retry report exceeds 64 MiB")
    }

    pub fn write_new(path: &Path, queue: &Queue) -> io::Result<()> {
        validate_intent(queue)?;
        let mut bytes = serde_json::to_vec_pretty(queue)?;
        bytes.push(b'\n');
        if bytes.len() as u64 > MAX_QUEUE_BYTES {
            return Err(invalid("queue exceeds 8 MiB"));
        }
        write_new_bytes(path, &bytes)
    }

    const JOB_LIST_VERSION: u8 = 1;
    pub const MAX_PENDING_JOBS: usize = 24;

    #[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct PendingJob {
        pub name: String,
        pub queue: Queue,
        pub keep_both: bool,
        pub limit_mib: u32,
    }

    impl PendingJob {
        pub fn validate(&self) -> io::Result<()> {
            if self.name.trim().is_empty()
                || self.name.chars().count() > 64
                || self.name.chars().any(char::is_control)
            {
                return Err(invalid(
                    "job names must contain 1 to 64 non-control characters",
                ));
            }
            if self.queue.files.is_empty() || self.queue.destinations.is_empty() {
                return Err(invalid("each job needs a source and a destination"));
            }
            if self.limit_mib > 10_000 {
                return Err(invalid("the write limit cannot exceed 10,000 MiB/s"));
            }
            validate_intent(&self.queue)
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct StoredJobList {
        version: u8,
        jobs: Vec<PendingJob>,
    }

    #[derive(Serialize)]
    struct JobListView<'a> {
        version: u8,
        jobs: &'a [PendingJob],
    }

    fn validate_job_list(jobs: &[PendingJob]) -> io::Result<()> {
        if !(1..=MAX_PENDING_JOBS).contains(&jobs.len()) {
            return Err(invalid("save or open 1 to 24 pending jobs"));
        }
        jobs.iter().try_for_each(PendingJob::validate)
    }

    pub fn read_job_list(path: &Path) -> io::Result<Vec<PendingJob>> {
        let bytes = read_bytes(path, MAX_QUEUE_BYTES, "job list exceeds 8 MiB")?;
        let list: StoredJobList = serde_json::from_slice(&bytes)?;
        if list.version != JOB_LIST_VERSION {
            return Err(invalid(
                "unsupported job list version; the file was not changed",
            ));
        }
        validate_job_list(&list.jobs)?;
        Ok(list.jobs)
    }

    pub fn write_new_job_list(path: &Path, jobs: &[PendingJob]) -> io::Result<()> {
        validate_job_list(jobs)?;
        let mut bytes = serde_json::to_vec_pretty(&JobListView {
            version: JOB_LIST_VERSION,
            jobs,
        })?;
        bytes.push(b'\n');
        if bytes.len() as u64 > MAX_QUEUE_BYTES {
            return Err(invalid("job list exceeds 8 MiB"));
        }
        write_new_bytes(path, &bytes)
    }

    const MAX_RECOVERY_SESSION_BYTES: u64 = 16 * 1024 * 1024;

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct RecoverySession {
        version: u8,
        queue: Queue,
        report: String,
    }

    fn validate_session(session: &RecoverySession) -> io::Result<()> {
        if session.version != 1 {
            return Err(invalid("unsupported recovery session version"));
        }
        if session.queue.files.is_empty() || session.queue.destinations.is_empty() {
            return Err(invalid("the recovery session must contain a full queue"));
        }
        validate_intent(&session.queue)?;
        let report: serde_json::Value = serde_json::from_str(&session.report)?;
        if !matches!(report["schema"].as_u64(), Some(1 | 2))
            || !report["rows"]
                .as_array()
                .is_some_and(|rows| (1..=100_000).contains(&rows.len()))
        {
            return Err(invalid(
                "the recovery session does not contain a complete retry report",
            ));
        }
        // The worker still checks every row, ID, kind, status and path against
        // the freshly scanned plan before doing any transfer work.
        Ok(())
    }

    pub fn read_recovery_session(path: &Path) -> io::Result<(Queue, Vec<u8>)> {
        let bytes = read_bytes(
            path,
            MAX_RECOVERY_SESSION_BYTES,
            "recovery session exceeds 16 MiB",
        )?;
        let saved: RecoverySession = serde_json::from_slice(&bytes)?;
        validate_session(&saved)?;
        Ok((saved.queue, saved.report.into_bytes()))
    }

    pub fn write_new_recovery_session(path: &Path, queue: Queue, prior: &[u8]) -> io::Result<()> {
        if prior.len() as u64 >= MAX_RECOVERY_SESSION_BYTES {
            return Err(invalid(
                "this report is too large for a recovery session; save the queue and retry report separately",
            ));
        }
        let session = RecoverySession {
            version: 1,
            queue,
            report: std::str::from_utf8(prior)
                .map_err(|_| invalid("the retry report is not UTF-8"))?
                .to_owned(),
        };
        validate_session(&session)?;
        let mut bytes = serde_json::to_vec(&session)?;
        bytes.push(b'\n');
        if bytes.len() as u64 > MAX_RECOVERY_SESSION_BYTES {
            return Err(invalid(
                "recovery session exceeds 16 MiB; save the queue and retry report separately",
            ));
        }
        write_new_bytes(path, &bytes)
    }

    pub fn write_new_retry_report(path: &Path, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
            return Err(invalid("retry report is empty or exceeds 64 MiB"));
        }
        write_new_bytes(path, bytes)
    }

    pub(crate) fn write_new_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let parent = check_document_location(path)?;
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        staged.write_all(bytes)?;
        staged.as_file().sync_all()?;
        staged.persist_noclobber(path).map_err(|failure| {
            let error = failure.error;
            if error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(
                    error.kind(),
                    "A file already exists. Choose a new file name.",
                )
            } else {
                error
            }
        })?;
        Ok(())
    }
}

#[cfg(all(test, windows, feature = "desktop"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn intent_round_trips_order_without_resolving_paths_or_clobbering() {
        let root = tempfile::tempdir().unwrap();
        let queue_path = root.path().join("queue.json");
        let queue = Queue {
            files: vec![root.path().join("second"), root.path().join("first")],
            destinations: vec![root.path().join("right"), root.path().join("left")],
            exclude_names: vec!["*.tmp".into(), ".git".into()],
        };
        document::write_new(&queue_path, &queue).unwrap();
        let original = fs::read(&queue_path).unwrap();
        assert_eq!(document::read(&queue_path).unwrap(), queue);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        assert_eq!(
            document::write_new(
                &queue_path,
                &Queue {
                    files: vec![],
                    destinations: vec![],
                    exclude_names: vec![]
                }
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&queue_path).unwrap(), original);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn refuses_bad_queue_schema_paths_and_limits() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bad.json");
        for raw in [
            r#"{"files":[],"destinations":[],"progress":[]}"#,
            r#"{"files":["relative"],"destinations":[]}"#,
            r#"{"files":[],"destinations":["C:relative"]}"#,
            r#"{"files":["\\\\server\\share\\name"],"destinations":[]}"#,
            r#"{"files":["C:\\dir\\a:stream"],"destinations":[]}"#,
            r#"{"files":["C:\\dir\\NUL.txt"],"destinations":[]}"#,
            "{",
        ] {
            fs::write(&path, raw).unwrap();
            assert!(document::read(&path).is_err(), "{raw}");
        }
        let repeated = root.path().join("pending");
        let too_many = Queue {
            files: vec![repeated.clone(); 1001],
            destinations: vec![],
            exclude_names: vec![],
        };
        fs::write(&path, serde_json::to_vec(&too_many).unwrap()).unwrap();
        assert!(document::read(&path).is_err());
        let too_many_pairs = Queue {
            files: vec![repeated.clone(); 350],
            destinations: vec![repeated; 350],
            exclude_names: vec![],
        };
        fs::write(&path, serde_json::to_vec(&too_many_pairs).unwrap()).unwrap();
        assert!(document::read(&path).is_err());
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_QUEUE_BYTES + 1)
            .unwrap();
        assert!(
            document::read(&path)
                .unwrap_err()
                .to_string()
                .contains("8 MiB")
        );
        assert!(document::read(&root.path().join("not-a-queue.txt")).is_err());
    }
}

#[cfg(all(test, windows, feature = "desktop"))]
mod job_list_tests {
    use super::{
        Queue,
        document::{self, PendingJob},
    };
    use std::fs;

    #[test]
    fn saved_jobs_preserve_order_destinations_rules_and_speed_without_overwrite() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("jobs.json");
        let jobs = [
            PendingJob {
                name: "first".into(),
                queue: Queue {
                    files: vec![root.path().join("source one")],
                    destinations: vec![root.path().join("target one")],
                    exclude_names: vec!["*.tmp".into()],
                },
                keep_both: true,
                limit_mib: 5,
            },
            PendingJob {
                name: "second".into(),
                queue: Queue {
                    files: vec![root.path().join("source two")],
                    destinations: vec![root.path().join("target two")],
                    exclude_names: vec![],
                },
                keep_both: false,
                limit_mib: 0,
            },
        ];
        document::write_new_job_list(&file, &jobs).unwrap();
        let bytes = fs::read(&file).unwrap();
        assert_eq!(document::read_job_list(&file).unwrap(), jobs);
        assert_eq!(
            document::write_new_job_list(&file, &jobs[1..])
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(file).unwrap(), bytes);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn incomplete_future_and_unsafe_job_lists_remain_untouched() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("jobs.json");
        for raw in [
            "{",
            r#"{"version":2,"jobs":[]}"#,
            r#"{"version":1,"jobs":[]}"#,
            r#"{"version":1,"jobs":[{"name":"Test","queue":{"files":[],"destinations":[]},"keep_both":true,"limit_mib":0}]}"#,
            r#"{"version":1,"jobs":[{"name":"Test","queue":{"files":["C:relative"],"destinations":["C:\\target"]},"keep_both":true,"limit_mib":0}]}"#,
            r#"{"version":1,"jobs":[{"name":"Test","queue":{"files":["C:\\source"],"destinations":["C:\\target"]},"keep_both":true,"limit_mib":10001}]}"#,
        ] {
            fs::write(&file, raw).unwrap();
            assert!(document::read_job_list(&file).is_err(), "{raw}");
            assert_eq!(fs::read_to_string(&file).unwrap(), raw);
        }
    }
}
