#[cfg(windows)]
#[path = "desktop/window_fit.rs"]
mod window_fit;

#[cfg(windows)]
#[path = "desktop/send_to_shortcut.rs"]
mod send_to_shortcut;

#[cfg(windows)]
mod win {
    use copycrate::exclude::Exclusions;
    use copycrate::presets::{
        Entry as SavedPreset, Kind as PresetKind, Library as PresetLibrary, Preset,
    };
    use copycrate::queue::{Queue, check_entry_limit, document};
    use copycrate::{TRANSFER_SKIPPED, TRANSFER_STOPPED};
    use document::{MAX_PENDING_JOBS, PendingJob};
    use eframe::egui;
    use serde::Deserialize;
    use std::sync::Arc;
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        sync::mpsc::{self, Receiver, SyncSender},
        thread,
        time::Duration,
    };

    #[derive(Clone, Debug, Deserialize)]
    struct Event {
        event: String,
        #[serde(default)]
        id: usize,
        source: Option<PathBuf>,
        target: Option<PathBuf>,
        phase: Option<String>,
        status: Option<String>,
        error: Option<String>,
        bytes: Option<u64>,
        expected_bytes: Option<u64>,
        files: Option<u32>,
        directories: Option<u32>,
        excluded: Option<usize>,
        requested_target: Option<PathBuf>,
        selected: Option<usize>,
        skipped_not_reverified: Option<usize>,
    }
    enum Notice {
        Event(Box<Event>),
        Report(Result<Vec<u8>, String>),
        Exit(Result<i32, String>),
    }
    struct Running {
        rx: Receiver<Notice>,
        pause: PathBuf,
        stop: PathBuf,
        paused: bool,
        stop_requested: bool,
        skip_dir: PathBuf,
        preview: bool,
    }
    enum ReportMode {
        None,
        Initial,
        Continue(Arc<Vec<u8>>),
    }

    fn start(
        queue: Queue,
        preview: bool,
        mode: ReportMode,
        keep_both: bool,
        limit: u32,
    ) -> std::io::Result<Running> {
        let exe = std::env::current_exe()?.with_file_name("copycrate.exe");
        if !exe.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Place copycrate.exe next to copycrate-desktop.exe.",
            ));
        }
        let run = tempfile::tempdir()?;
        let manifest = run.path().join("queue.json");
        let pause = run.path().join("pause");
        let stop = run.path().join("stop");
        let skip_dir = run.path().join("skip");
        fs::create_dir(&skip_dir)?;
        fs::write(&manifest, serde_json::to_vec(&queue)?)?;
        let mut command = Command::new(exe);
        command.arg(manifest).arg("--progress-json");
        if keep_both && !matches!(&mode, ReportMode::Continue(_)) {
            command.arg("--keep-both");
        }
        if limit > 0 && !preview {
            command.arg("--limit-mib").arg(limit.to_string());
        }
        if preview {
            command.arg("--preview");
        } else {
            command
                .arg("--pause-file")
                .arg(&pause)
                .arg("--stop-file")
                .arg(&stop)
                .arg("--skip-dir")
                .arg(&skip_dir);
        }
        let report = run.path().join("result.json");
        let stdout = match mode {
            ReportMode::None => Stdio::null(),
            mode => {
                match mode {
                    ReportMode::Initial => {
                        command.args(["--report", "retry-json"]);
                    }
                    ReportMode::Continue(prior) => {
                        let path = run.path().join("prior.json");
                        fs::write(&path, prior.as_slice())?;
                        command
                            .arg("--retry-failed")
                            .arg(path)
                            .args(["--report", "retry-next-json"]);
                    }
                    ReportMode::None => unreachable!(),
                }
                Stdio::from(fs::File::create(&report)?)
            }
        };
        let mut child = command
            .stdout(stdout)
            .stderr(Stdio::piped())
            .creation_flags(0x08000000)
            .spawn()?;
        let (tx, rx) = mpsc::sync_channel(512);
        thread::spawn(move || {
            if let Some(stderr) = child.stderr.take() {
                read_events(BufReader::new(stderr), &tx);
            }
            let status = child
                .wait()
                .map(|s| s.code().unwrap_or(-1))
                .map_err(|err| err.to_string());
            if matches!(status, Ok(0 | 1)) && report.is_file() {
                let result = (|| {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    fs::File::open(&report)?
                        .take(64 * 1024 * 1024 + 1)
                        .read_to_end(&mut bytes)?;
                    if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
                        return Err(std::io::Error::other(
                            "retry report is empty or exceeds 64 MiB",
                        ));
                    }
                    Ok(bytes)
                })()
                .map_err(|err| err.to_string());
                let _ = tx.send(Notice::Report(result));
            }
            let _ = tx.send(Notice::Exit(status));
            drop(run);
        });
        Ok(Running {
            rx,
            pause,
            stop,
            paused: false,
            stop_requested: false,
            skip_dir,
            preview,
        })
    }
    fn read_events(reader: impl BufRead, tx: &SyncSender<Notice>) {
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(event) = serde_json::from_str(&line) {
                let _ = tx.send(Notice::Event(Box::new(event)));
            }
        }
    }
    #[derive(Default)]
    struct Row {
        progress: Option<(u64, u64)>,
        skip_pending: bool,
        source: Option<PathBuf>,
        target: Option<PathBuf>,
        state: String,
        detail: Option<String>,
    }
    impl Row {
        fn needs_attention(&self) -> bool {
            matches!(self.state.as_str(), "Needs attention" | "Skipped")
        }
    }
    const RETAINED_ROWS: usize = 2_000;
    const VISIBLE_RESULTS: usize = 200;
    const MAX_PREVIEW_DETAILS: usize = 50;

    struct PreviewIssue {
        target: String,
        reason: String,
    }

    fn bounded_preview_text(text: &str, cap: usize) -> String {
        let mut chars = text.chars();
        let mut shortened: String = chars.by_ref().take(cap).collect();
        if chars.next().is_some() {
            shortened.push_str("...");
        }
        shortened
    }
    #[derive(Default)]
    struct PreviewSummary {
        expected: Option<usize>,
        seen: usize,
        copies: usize,
        folders: usize,
        existing_folders: usize,
        excluded: usize,
        conflicts: usize,
        blocked: usize,
        renamed: usize,
        details: Vec<PreviewIssue>,
        invalid: bool,
    }
    impl PreviewSummary {
        fn apply(&mut self, e: &Event) {
            match e.event.as_str() {
                "scan-start" => {}
                "scan-end" if self.expected.is_none() => {
                    self.excluded = e.excluded.unwrap_or(0);
                    self.expected = e
                        .files
                        .zip(e.directories)
                        .and_then(|(f, d)| f.checked_add(d))
                        .filter(|n| *n <= 100_000)
                        .map(|n| n as usize);
                    self.invalid |= self.expected.is_none();
                }
                "preview-row"
                    if e.id == self.seen && self.expected.is_some_and(|n| self.seen < n) =>
                {
                    self.seen += 1;
                    match e.status.as_deref() {
                        Some("preview-would-copy" | "preview-would-copy-after-parent") => {
                            self.copies += 1;
                            if e.requested_target.is_some() {
                                self.renamed += 1;
                                self.remember_issue(e, "Keep both: use this alternate name");
                            }
                        }
                        Some(
                            "preview-would-create-directory" | "preview-would-create-after-parent",
                        ) => self.folders += 1,
                        Some("preview-existing-directory") => self.existing_folders += 1,
                        Some("preview-conflict") => {
                            self.conflicts += 1;
                            self.remember_issue(e, "Check the source and destination.");
                        }
                        Some("preview-blocked") => {
                            self.blocked += 1;
                            self.remember_issue(e, "Check the source and destination.");
                        }
                        _ => self.invalid = true,
                    }
                }
                _ => self.invalid = true,
            }
        }
        fn remember_issue(&mut self, e: &Event, fallback: &str) {
            if self.details.len() == MAX_PREVIEW_DETAILS {
                return;
            }
            let path = e.target.as_deref().map_or_else(
                || std::borrow::Cow::Borrowed("Target path not available"),
                Path::to_string_lossy,
            );
            let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
            self.details.push(PreviewIssue {
                target: bounded_preview_text(path, 500),
                reason: bounded_preview_text(e.error.as_deref().unwrap_or(fallback), 300),
            });
        }
        fn complete(&self, code: i32) -> bool {
            !self.invalid
                && self.expected == Some(self.seen)
                && code == i32::from(self.conflicts > 0 || self.blocked > 0)
        }
    }
    #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
    enum Surface {
        #[default]
        Workspace,
        CopyTask,
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum TaskStage {
        ChooseTarget,
        Ready,
        Running,
        NeedsAttention,
        Finished,
    }

    #[derive(Default)]
    struct Model {
        surface: Surface,
        task_sources_open: bool,
        task_current_open: bool,
        task_results_open: bool,
        pending_jobs: Vec<PendingJob>,
        jobs_open: bool,
        advanced_open: bool,
        recovery_open: bool,
        close_while_busy: bool,
        sequence_on: bool,
        active_job: Option<String>,
        jobs_message: Option<String>,
        send_to_message: Option<String>,
        files: Vec<PathBuf>,
        dests: Vec<PathBuf>,
        exclude_names: Vec<String>,
        exclusion_input: String,
        keep_both: bool,
        limit_mib: u32,
        window_fit: super::window_fit::WindowFit,
        excluded: usize,
        run: Option<Running>,
        rows: BTreeMap<usize, Row>,
        active_rows: BTreeMap<usize, Row>,
        evictable_rows: BTreeSet<usize>,
        omitted_attention: usize,
        status: String,
        error: Option<String>,
        total: Option<usize>,
        base: usize,
        failed_only: bool,
        retrying: Option<usize>,
        omitted_rows: usize,
        preview: Option<PreviewSummary>,
        preview_details_open: bool,
        queue_message: Option<String>,
        queue_folder: Option<PathBuf>,
        presets_open: bool,
        preset_name: String,
        saved_presets: Option<Vec<SavedPreset>>,
        recovery_report: Option<Arc<Vec<u8>>>,
        task_report_received: bool,
        saved_session_for_review: bool,
        attempted_summary: Option<(usize, usize)>,
        stopped: bool,
    }
    impl Model {
        fn task_stage(&self) -> TaskStage {
            if self.run.is_some() {
                TaskStage::Running
            } else if self.dests.is_empty() {
                TaskStage::ChooseTarget
            } else if self.error.is_some() || self.stopped || self.attention_count() > 0 {
                TaskStage::NeedsAttention
            } else if self.status == "Finished" {
                TaskStage::Finished
            } else {
                TaskStage::Ready
            }
        }

        fn task_retry_ready(&self) -> bool {
            self.task_stage() == TaskStage::NeedsAttention
                && !self.files.is_empty()
                && self.dests.len() == 1
                && self.recovery_report.is_some()
        }

        fn enqueue(&mut self, name: String, queue: Queue) {
            let job = PendingJob {
                name,
                queue,
                keep_both: self.keep_both,
                limit_mib: self.limit_mib,
            };
            self.jobs_message = if self.pending_jobs.len() >= MAX_PENDING_JOBS {
                Some("The list is full. Remove or run a pending job first.".into())
            } else if let Err(error) = job.validate() {
                Some(format!("Cannot queue this job: {error}"))
            } else {
                self.pending_jobs.push(job);
                Some("Added a pending job. It will not start until you run the list.".into())
            };
        }

        fn open_job_list(&mut self, path: &Path) {
            if self.run.is_some() {
                return;
            }
            self.jobs_message = Some(match document::read_job_list(path) {
                Ok(jobs) => {
                    self.pending_jobs = jobs;
                    self.sequence_on = false;
                    "Pending jobs replaced. Select Run queued jobs to start.".into()
                }
                Err(err) => format!("Cannot open job list: {err}"),
            });
        }

        fn save_job_list(&mut self, path: &Path) {
            self.jobs_message = Some(
                match document::write_new_job_list(path, &self.pending_jobs) {
                    Ok(()) => {
                        "Saved a new job list. It contains only jobs that have not started.".into()
                    }
                    Err(err) => format!("Cannot save job list: {err}"),
                },
            );
        }

        fn start_next_job(&mut self) {
            if self.run.is_some() {
                return;
            }
            let Some(job) = self.pending_jobs.first().cloned() else {
                self.sequence_on = false;
                self.jobs_message = Some("All queued jobs finished.".into());
                return;
            };
            let options = (self.keep_both, self.limit_mib);
            (self.keep_both, self.limit_mib) = (job.keep_both, job.limit_mib);
            self.launch(job.queue.clone(), false);
            if self.run.is_none() {
                (self.keep_both, self.limit_mib) = options;
                self.sequence_on = false;
                self.jobs_message = Some("The next job did not start. It is still pending.".into());
                return;
            }
            self.files = job.queue.files;
            self.dests = job.queue.destinations;
            self.exclude_names = job.queue.exclude_names;
            self.exclusion_input.clear();
            self.pending_jobs.remove(0);
            self.active_job = Some(job.name);
            self.jobs_message = None;
        }

        fn finish_queued_job(&mut self, succeeded: bool) {
            if self.active_job.take().is_none() {
                return;
            }
            if !succeeded || !self.sequence_on {
                self.sequence_on = false;
                self.jobs_message =
                    Some("The sequence is paused. Review the last job before continuing.".into());
            } else {
                self.start_next_job();
            }
        }

        fn jobs_dialog(&mut self, ctx: &egui::Context) {
            let modal = egui::Modal::new(egui::Id::new("pending-jobs")).show(ctx, |ui| {
                ui.set_width(465.0);
                ui.heading("Queued jobs");
                ui.label(
                    "One job at a time. Stops and jobs that need attention pause the sequence.",
                );
                if let Some(name) = &self.active_job {
                    ui.label(format!("Running: {name}"));
                }
                ui.label(
                    "Save a job list to reopen pending jobs after a restart. It never saves or starts the active job.",
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Add saved queue to jobs").clicked()
                        && let Some(path) = self.queue_dialog("Add saved queue to jobs").pick_file()
                    {
                        match document::read(&path) {
                            Ok(queue) => {
                                let label = path
                                    .file_stem()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("Saved queue");
                                self.enqueue(bounded_preview_text(label, 60), queue);
                            }
                            Err(err) => {
                                self.jobs_message = Some(format!("Cannot add saved queue: {err}"))
                            }
                        }
                    }
                    if ui
                        .add_enabled(
                            self.run.is_none(),
                            egui::Button::new("Add current queue to jobs"),
                        )
                        .clicked()
                    {
                        self.enqueue("Current queue".into(), self.queue());
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.pending_jobs.is_empty(), egui::Button::new("Save new job list")).clicked()
                        && let Some(path) = self.queue_dialog("Save new job list").set_file_name("jobs.json").save_file()
                    {
                        self.save_job_list(&path);
                    }
                    if ui.add_enabled(self.run.is_none(), egui::Button::new("Replace pending from job list")).clicked()
                        && let Some(path) = self.queue_dialog("Open saved job list and replace pending jobs").pick_file()
                    {
                        self.open_job_list(&path);
                    }
                });
                let mut edit = None;
                egui::ScrollArea::vertical()
                    .id_salt("pending-job-list")
                    .max_height(160.0)
                    .show(ui, |ui| {
                        for (i, job) in self.pending_jobs.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!(
                                        "{}: {} | {} source(s), {} destination(s)",
                                        i + 1,
                                        job.name,
                                        job.queue.files.len(),
                                        job.queue.destinations.len()
                                    ));
                                    if ui
                                        .add_enabled(i > 0, egui::Button::new("Earlier"))
                                        .clicked()
                                    {
                                        edit = Some((i, Some(i - 1)));
                                    }
                                    if ui
                                        .add_enabled(
                                            i + 1 < self.pending_jobs.len(),
                                            egui::Button::new("Later"),
                                        )
                                        .clicked()
                                    {
                                        edit = Some((i, Some(i + 1)));
                                    }
                                    if ui.button("Remove pending job").clicked() {
                                        edit = Some((i, None));
                                    }
                                });
                            });
                        }
                    });
                if let Some((from, to)) = edit {
                    if let Some(to) = to {
                        self.pending_jobs.swap(from, to);
                    } else {
                        self.pending_jobs.remove(from);
                    }
                }
                if let Some(message) = &self.jobs_message {
                    ui.label(message);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            self.run.is_none() && !self.pending_jobs.is_empty(),
                            egui::Button::new("Run queued jobs"),
                        )
                        .clicked()
                    {
                        self.sequence_on = true;
                        self.start_next_job();
                    }
                    if ui
                        .add_enabled(
                            self.sequence_on && self.active_job.is_some(),
                            egui::Button::new("Pause after this job"),
                        )
                        .clicked()
                    {
                        self.sequence_on = false;
                        self.jobs_message = Some("The sequence will pause after this job.".into());
                    }
                    ui.button("Close queued jobs").clicked()
                })
                .inner
            });
            if modal.inner || modal.should_close() {
                self.jobs_open = false;
            }
        }

        fn advanced_dialog(&mut self, ctx: &egui::Context) {
            let modal = egui::Modal::new(egui::Id::new("advanced-transfer-options")).show(ctx, |ui| {
                let available = ctx.content_rect().size();
                let width = (available.x - 36.0).clamp(280.0, 510.0);
                ui.set_width(width);
                let close = ui.horizontal(|ui| {
                    ui.heading("Advanced");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.button("Close advanced").clicked()
                    }).inner
                }).inner;
                ui.separator();
                if self.recovery_open {
                    ui.heading("Recovery files");
                    ui.label("Open for review. Nothing copies until you choose Retry unresolved.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Open recovery session").clicked()
                            && let Some(path) = self.queue_dialog("Open recovery session").pick_file()
                        {
                            self.open_recovery_session(&path);
                        }
                        if ui.add_enabled(self.recovery_report.is_some(), egui::Button::new("Save new recovery session")).clicked()
                            && let Some(path) = self.queue_dialog("Save new recovery session").set_file_name("recovery.json").save_file()
                        {
                            self.save_recovery_session(&path);
                        }
                    });
                    if let Some(message) = &self.queue_message {
                        ui.label(message);
                    }
                    ui.separator();
                    if ui.button("Back to advanced").clicked() {
                        self.recovery_open = false;
                    }
                    return close;
                }
                if ui.button("Recovery files").clicked() {
                    self.recovery_open = true;
                    ctx.request_repaint();
                }
                egui::ScrollArea::vertical()
                    .id_salt("advanced-body")
                    .max_height((available.y - 80.0).max(135.0))
                    .show(ui, |ui| {
                ui.label("Saved jobs, recovery files, and transfer limits.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button(format!("Queued jobs ({})", self.pending_jobs.len())).clicked() {
                        self.jobs_open = true;
                        self.advanced_open = false;
                    }
                    if let Some(message) = &self.jobs_message {
                        ui.label(message);
                    }
                });
                ui.separator();
                ui.add_enabled_ui(self.run.is_none(), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Open queue…").clicked()
                            && let Some(path) = self.queue_dialog("Open queue").pick_file()
                        {
                            self.open_queue(&path);
                        }
                        if ui.button("Save new queue…").clicked()
                            && let Some(path) = self.queue_dialog("Save new queue").set_file_name("queue.json").save_file()
                        {
                            self.save_queue(&path);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let ready = !self.files.is_empty() && !self.dests.is_empty();
                        let have_report = self.recovery_report.is_some();
                        if ui.add_enabled(have_report, egui::Button::new("Save new retry report")).clicked()
                            && let Some(path) = self.queue_dialog("Save new retry report").set_file_name("retry.json").save_file()
                        {
                            self.save_report(&path);
                        }
                        if ui.add_enabled(ready, egui::Button::new("Retry from saved report")).clicked()
                            && let Some(path) = self.queue_dialog("Select a trusted retry report for this queue").pick_file()
                        {
                            self.advanced_open = false;
                            self.load_retry_report(&path);
                        }
                    });
                    if ui.button("Favorites and presets").clicked() {
                        self.presets_open = true;
                        self.advanced_open = false;
                        self.queue_message = None;
                        self.refresh_presets();
                    }
                    ui.collapsing("Explorer Send To shortcut", |ui| {
                        ui.label("Optional. Opens selected files for review only.");
                        ui.horizontal_wrapped(|ui| {
                            for (label, add) in [
                                ("Add Send To shortcut", true),
                                ("Remove Send To shortcut", false),
                            ] {
                                if ui.button(label).clicked() {
                                    self.send_to_message = Some(
                                        crate::send_to_shortcut::change(add)
                                            .map(str::to_owned)
                                            .unwrap_or_else(|error| format!("Shortcut unchanged: {error}")),
                                    );
                                }
                            }
                        });
                        if let Some(message) = &self.send_to_message {
                            ui.label(message);
                        }
                    });
                    let heading = format!("Exclusions ({})", self.exclude_names.len());
                    ui.collapsing(heading, |ui| {
                        ui.label("Skip matching names inside folders. Explicit source selections stay included.");
                        ui.horizontal(|ui| {
                            let entry = egui::TextEdit::singleline(&mut self.exclusion_input)
                                .hint_text(".git or *.tmp").char_limit(128);
                            ui.add(entry);
                            if ui.add_enabled(!self.exclusion_input.trim().is_empty(), egui::Button::new("Add exclusion")).clicked() {
                                self.add_exclusion();
                            }
                        });
                        let mut remove = None;
                        egui::ScrollArea::vertical().id_salt("exclusions").max_height(72.0).show(ui, |ui| {
                            for (i, pattern) in self.exclude_names.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(pattern);
                                    if ui.small_button(format!("Remove {pattern}")).clicked() {
                                        remove = Some(i);
                                    }
                                });
                            }
                        });
                        if let Some(i) = remove {
                            self.exclude_names.remove(i);
                            self.queue_edited();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut self.keep_both, "Keep both files on name conflicts").changed() {
                            self.invalidate_preview();
                        }
                        let cap = ui.label("Write limit (MiB/s, 0 = none)");
                        ui.add(egui::DragValue::new(&mut self.limit_mib).range(0..=10_000)).labelled_by(cap.id);
                    });
                });
                if let Some(message) = &self.queue_message {
                    ui.label(message);
                }
                    });
                close
            });
            if modal.inner || modal.should_close() {
                self.advanced_open = false;
            }
        }

        fn refresh_presets(&mut self) {
            match PresetLibrary::beside_executable().and_then(|library| library.list()) {
                Ok(entries) => self.saved_presets = Some(entries),
                Err(error) => {
                    self.saved_presets = Some(Vec::new());
                    self.queue_message = Some(format!("Cannot read saved presets: {error}"));
                }
            }
        }

        fn save_preset(&mut self, preset: Preset) {
            match PresetLibrary::beside_executable()
                .and_then(|library| library.save(&self.preset_name, preset))
            {
                Ok(()) => {
                    self.preset_name.clear();
                    self.queue_message = Some("Saved in FluxitPresets beside the app.".into());
                    self.refresh_presets();
                }
                Err(error) => self.queue_message = Some(format!("Cannot save preset: {error}")),
            }
        }

        fn apply_preset(&mut self, preset: Preset) -> Result<&'static str, &'static str> {
            if self.run.is_some() {
                return Err("stop or finish the current operation before changing the queue");
            }
            let mut queue = self.queue();
            let message = match preset {
                Preset::Destinations(paths) => {
                    queue.destinations.clear();
                    unique(&mut queue.destinations, paths);
                    if queue.files.len().saturating_add(queue.destinations.len()) > 1000
                        || check_entry_limit(&queue).is_err()
                    {
                        return Err("those destinations exceed the queue limit");
                    }
                    "Replaced the queue destinations. Preview before copying."
                }
                Preset::Exclusions(patterns) => {
                    queue.exclude_names = patterns;
                    "Replaced the queue exclusions. Preview before copying."
                }
            };
            self.dests = queue.destinations;
            self.exclude_names = queue.exclude_names;
            self.exclusion_input.clear();
            self.queue_edited();
            Ok(message)
        }

        fn load_preset(&mut self, entry: &SavedPreset) {
            self.queue_message = Some(
                match PresetLibrary::beside_executable().and_then(|library| library.load(entry)) {
                    Ok(preset) => match self.apply_preset(preset) {
                        Ok(message) => message.into(),
                        Err(error) => format!("Cannot apply preset: {error}"),
                    },
                    Err(error) => format!("Cannot read preset: {error}"),
                },
            );
        }

        fn preset_dialog(&mut self, ctx: &egui::Context) {
            let dialog = egui::Modal::new(egui::Id::new("saved-presets-dialog")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.heading("Favorites and presets");
                ui.label("Save destinations or exclusions only. Using a saved item replaces that part of this queue.");
                ui.horizontal(|ui| {
                    let label = ui.label("Preset name");
                    ui.add(egui::TextEdit::singleline(&mut self.preset_name)
                        .char_limit(64).desired_width(190.0)).labelled_by(label.id);
                });
                ui.horizontal_wrapped(|ui| {
                    let named = !self.preset_name.trim().is_empty();
                    if ui.add_enabled(named && !self.dests.is_empty(), egui::Button::new("Save destination favorite")).clicked() {
                        self.save_preset(Preset::Destinations(self.dests.clone()));
                    }
                    if ui.add_enabled(named && !self.exclude_names.is_empty(), egui::Button::new("Save exclusion preset")).clicked() {
                        self.save_preset(Preset::Exclusions(self.exclude_names.clone()));
                    }
                });
                let mut load = None;
                let entries = self.saved_presets.as_deref().unwrap_or_default();
                if entries.is_empty() {
                    ui.label("No saved favorites or presets.");
                } else {
                    egui::ScrollArea::vertical().id_salt("saved_presets").max_height(132.0).show(ui, |ui| {
                        for (i, entry) in entries.iter().enumerate() {
                            let action = match entry.kind {
                                PresetKind::Destinations => "Use destinations",
                                PresetKind::Exclusions => "Use exclusions",
                            };
                            if ui.push_id(i, |ui| ui.button(format!("{action}: {}", entry.name))).inner.clicked() {
                                load = Some(entry.clone());
                            }
                        }
                    });
                }
                if let Some(entry) = load {
                    self.load_preset(&entry);
                }
                if let Some(message) = &self.queue_message {
                    ui.label(message);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Refresh saved items").clicked() {
                        self.refresh_presets();
                    }
                    ui.button("Close favorites and presets").clicked()
                }).inner
            });
            if dialog.inner || dialog.should_close() {
                self.presets_open = false;
            }
        }

        fn accept_queue(&mut self, queue: Queue, path: &Path) {
            *self = Self {
                pending_jobs: std::mem::take(&mut self.pending_jobs),
                files: queue.files,
                dests: queue.destinations,
                exclude_names: queue.exclude_names,
                queue_message: Some(
                    "Queue opened. Preview or Copy checks these paths again.".into(),
                ),
                queue_folder: path.parent().map(Path::to_owned),
                ..Self::default()
            };
        }

        fn open_queue(&mut self, path: &Path) {
            match document::read(path) {
                Ok(queue) => self.accept_queue(queue, path),
                Err(err) => self.queue_message = Some(format!("Cannot open queue: {err}")),
            }
        }

        fn queue(&self) -> Queue {
            Queue {
                files: self.files.clone(),
                destinations: self.dests.clone(),
                exclude_names: self.exclude_names.clone(),
            }
        }
        fn add_exclusion(&mut self) {
            let pattern = self.exclusion_input.trim().to_owned();
            if self.exclude_names.contains(&pattern) {
                self.queue_message = Some("This exclusion is already in the queue.".into());
                return;
            }
            let mut next = self.exclude_names.clone();
            next.push(pattern);
            match Exclusions::new(&next) {
                Ok(_) => {
                    self.exclude_names = next;
                    self.exclusion_input.clear();
                    self.queue_edited();
                    self.queue_message = None;
                }
                Err(err) => self.queue_message = Some(format!("Cannot add exclusion: {err}")),
            }
        }
        fn save_queue(&mut self, path: &Path) {
            let queue = self.queue();
            self.queue_message = Some(match document::write_new(path, &queue) {
                Ok(()) => {
                    self.queue_folder = path.parent().map(Path::to_owned);
                    "New queue saved.".into()
                }
                Err(err) => format!("Cannot save queue: {err}"),
            });
        }
        fn open_recovery_session(&mut self, path: &Path) {
            if self.run.is_some() {
                return;
            }
            match document::read_recovery_session(path) {
                Ok((queue, prior)) => {
                    self.accept_queue(queue, path);
                    self.recovery_report = Some(Arc::new(prior));
                    self.saved_session_for_review = true;
                    self.advanced_open = false;
                    self.queue_message = Some("Recovery session opened for review. Use Retry unresolved to retry the prior failed rows.".into());
                }
                Err(err) => {
                    self.queue_message = Some(format!("Cannot open recovery session: {err}"))
                }
            }
        }

        fn save_recovery_session(&mut self, path: &Path) {
            if let Some(prior) = &self.recovery_report {
                self.queue_message = Some(
                    match document::write_new_recovery_session(path, self.queue(), prior) {
                        Ok(()) => {
                            "Saved a new recovery session with this queue and its retry report."
                                .into()
                        }
                        Err(err) => format!("Cannot save recovery session: {err}"),
                    },
                );
            }
        }

        fn save_report(&mut self, path: &Path) {
            if let Some(report) = &self.recovery_report {
                self.queue_message = Some(match document::write_new_retry_report(path, report) {
                    Ok(()) => "Retry report saved. Keep the matching queue.".into(),
                    Err(err) => format!("Cannot save retry report: {err}"),
                });
            }
        }
        fn queue_edited(&mut self) {
            self.invalidate_preview();
            self.recovery_report = None;
            self.saved_session_for_review = false;
        }
        fn load_retry_report(&mut self, path: &Path) {
            match document::read_retry_report(path) {
                Ok(report) => self.retry_report(Arc::new(report)),
                Err(err) => self.queue_message = Some(format!("Cannot open retry report: {err}")),
            }
        }
        fn retry_report(&mut self, report: Arc<Vec<u8>>) {
            let queue = self.queue();
            self.launch_with_report(queue, false, ReportMode::Continue(report));
        }
        fn queue_dialog(&self, title: &str) -> rfd::FileDialog {
            let dialog = rfd::FileDialog::new()
                .set_title(title)
                .add_filter("Queue JSON", &["json"]);
            if let Some(folder) = &self.queue_folder {
                dialog.set_directory(folder)
            } else {
                dialog
            }
        }
        fn invalidate_preview(&mut self) {
            self.preview = None;
            self.preview_details_open = false;
            if self.status.starts_with("Preview") {
                self.status.clear();
                self.error = None;
            }
        }
        fn launch_preview(&mut self) {
            if self.run.is_some() {
                return;
            }
            self.invalidate_preview();
            match start(self.queue(), true, ReportMode::None, self.keep_both, 0) {
                Ok(run) => {
                    self.run = Some(run);
                    self.preview = Some(PreviewSummary::default());
                    self.status = "Preview scanning".into();
                    self.error = None;
                    self.total = None;
                }
                Err(e) => {
                    self.status = "Preview stopped".into();
                    self.error = Some(e.to_string());
                }
            }
        }
        fn preview_notice(&mut self, n: Notice) {
            match n {
                Notice::Event(e) if e.event == "fatal" => {
                    self.error = e.error.map(|text| text.chars().take(400).collect());
                }
                Notice::Event(e) => {
                    if let Some(preview) = &mut self.preview {
                        preview.apply(&e);
                    }
                }
                Notice::Report(_) => {}
                Notice::Exit(code) => {
                    self.run = None;
                    if let Ok(code) = code
                        && self.error.is_none()
                        && self.preview.as_ref().is_some_and(|p| p.complete(code))
                    {
                        self.status = "Preview ready".into();
                    } else {
                        self.preview = None;
                        self.preview_details_open = false;
                        self.status = "Preview stopped".into();
                        if self.error.is_none() {
                            self.error = Some(
                                "The preview did not return a complete result. Check this queue and the matching CLI.".into(),
                            );
                        }
                    }
                }
            }
        }
        fn launch(&mut self, queue: Queue, retry: bool) {
            self.launch_with_report(
                queue,
                retry,
                if retry {
                    ReportMode::None
                } else {
                    ReportMode::Initial
                },
            );
        }
        fn launch_with_report(&mut self, queue: Queue, retry: bool, mode: ReportMode) {
            if self.run.is_some() {
                return;
            }
            self.invalidate_preview();
            let keep_report = matches!(&mode, ReportMode::Continue(_));
            match start(queue, false, mode, self.keep_both && !retry, self.limit_mib) {
                Ok(r) => {
                    if !keep_report {
                        self.recovery_report = None;
                    }
                    self.attempted_summary = None;
                    self.task_report_received = false;
                    self.saved_session_for_review = false;
                    self.excluded = 0;
                    self.stopped = false;
                    self.queue_message = None;
                    self.active_rows.clear();
                    if !retry {
                        self.rows.clear();
                        self.evictable_rows.clear();
                        self.omitted_attention = 0;
                        self.omitted_rows = 0;
                        self.base = 0;
                    } else {
                        self.base = self.rows.keys().next_back().map_or(0, |id| id + 1);
                    }
                    self.run = Some(r);
                    self.total = None;
                    self.status = "Scanning".into();
                    self.error = None;
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        fn retain_result(&mut self, key: usize, row: Row) {
            if self.rows.len() >= RETAINED_ROWS && !self.rows.contains_key(&key) {
                self.omitted_rows += 1;
                if !row.needs_attention() {
                    return;
                }
                let Some(success) = self.evictable_rows.pop_first() else {
                    self.omitted_attention += 1;
                    return;
                };
                self.rows.remove(&success);
            }
            if row.needs_attention() {
                self.evictable_rows.remove(&key);
            } else {
                self.evictable_rows.insert(key);
            }
            self.rows.insert(key, row);
        }
        fn attention_count(&self) -> usize {
            self.rows.len() - self.evictable_rows.len() + self.omitted_attention
        }
        fn matching_results(&self) -> impl Iterator<Item = (&usize, &Row)> {
            self.rows.iter().filter(|(_, r)| r.needs_attention()).chain(
                self.rows
                    .iter()
                    .filter(|(_, r)| !self.failed_only && !r.needs_attention()),
            )
        }
        fn apply(&mut self, e: Event) {
            match e.event.as_str() {
                "scan-start" => self.status = "Scanning".into(),
                "scan-end" => {
                    self.total = e.files.map(|n| n as usize);
                    self.excluded = e.excluded.unwrap_or(0);
                    self.status = "Transferring".into();
                }
                "fatal" => self.error = e.error,
                "retry-selection" => {
                    self.attempted_summary = e.selected.zip(e.skipped_not_reverified)
                }
                "job-start" | "phase-start" | "phase-progress" | "job-end" | "retry" => {
                    self.stopped |=
                        e.event == "job-end" && e.error.as_deref() == Some(TRANSFER_STOPPED);
                    let key = self.base + e.id;
                    let terminal = e.event == "job-end";
                    let mut completed = if terminal {
                        self.active_rows.remove(&key).unwrap_or_default()
                    } else {
                        Row::default()
                    };
                    let row = if terminal {
                        &mut completed
                    } else {
                        self.active_rows.entry(key).or_default()
                    };
                    if let Some(s) = e.source {
                        row.source = Some(s);
                    }
                    if let Some(t) = e.target {
                        row.target = Some(t);
                    }
                    match e.event.as_str() {
                        "job-start" => {
                            row.skip_pending = false;
                            row.progress = None;
                            row.state = "Preparing".into();
                        }
                        "phase-start" | "phase-progress" => {
                            let label = if e.phase.as_deref() == Some("copy") {
                                "Copying"
                            } else {
                                "Verifying"
                            };
                            row.progress = e.bytes.zip(e.expected_bytes);
                            row.state = match row.progress {
                                Some((bytes, expected)) => {
                                    format!("{label} ({bytes} of {expected} bytes in this pass)")
                                }
                                _ => label.into(),
                            };
                        }
                        "retry" => {
                            row.state = "Waiting to retry".into();
                            row.detail = e.error.map(|text| text.chars().take(400).collect());
                        }
                        "job-end" => {
                            row.skip_pending = false;
                            row.state = match e.status.as_deref() {
                                Some("failed") if e.error.as_deref() == Some(TRANSFER_SKIPPED) => {
                                    "Skipped"
                                }
                                Some("copied") => "Copied and verified",
                                Some("verified-existing") => "Already verified",
                                Some("created-directory") => "Folder created",
                                Some("existing-directory") => "Folder exists",
                                _ => "Needs attention",
                            }
                            .into();
                            row.detail = e.error.map(|text| text.chars().take(400).collect());
                        }
                        _ => {}
                    }
                    if terminal {
                        self.retain_result(key, completed);
                    }
                }
                _ => {}
            }
        }
        fn notice(&mut self, n: Notice) {
            if matches!(&n, Notice::Exit(_)) {
                self.close_while_busy = false;
            }
            if self.run.as_ref().is_some_and(|r| r.preview) {
                self.preview_notice(n);
                return;
            }
            match n {
                Notice::Event(e) => self.apply(*e),
                Notice::Report(Ok(report)) => {
                    self.recovery_report = Some(Arc::new(report));
                    self.task_report_received = true;
                }
                Notice::Report(Err(err)) => {
                    self.queue_message = Some(format!("Cannot keep retry report: {err}"))
                }
                Notice::Exit(code) => {
                    let focused = self.surface == Surface::CopyTask;
                    if focused && !self.task_report_received {
                        // A continuation may still hold its previous receipt. It does not
                        // describe files committed by this run, so do not offer it as a retry.
                        self.recovery_report = None;
                        if self.error.is_none() && code.is_ok() {
                            self.error = Some(
                                "No complete transfer report was received. Check the destination before starting again."
                                    .into(),
                            );
                        }
                    }
                    let finished = matches!(&code, Ok(0))
                        && !self.stopped
                        && self.run.as_ref().is_some_and(|run| !run.stop_requested)
                        && self.recovery_report.is_some()
                        && self.error.is_none();
                    self.run = None;
                    self.active_rows.clear();
                    if let Some(id) = self.retrying.take()
                        && matches!(code, Ok(0))
                        && let Some(row) = self.rows.get_mut(&id)
                    {
                        row.state = "Resolved by retry".into();
                        self.evictable_rows.insert(id);
                    }
                    self.status = match code {
                        Ok(0) => "Finished",
                        Ok(1) if self.stopped => "Stopped. Unfinished items can be retried.",
                        Ok(1) => "Finished with items to review",
                        _ => "Stopped before completion",
                    }
                    .into();
                    if let Err(err) = code {
                        self.error = Some(err);
                    }
                    if focused {
                        if !finished
                            && self.error.is_none()
                            && !self.stopped
                            && self.attention_count() == 0
                        {
                            self.error = Some(
                                "Transfer completion could not be confirmed. Check the destination."
                                    .into(),
                            );
                        }
                        self.task_results_open = self.task_stage() == TaskStage::NeedsAttention;
                    }
                    self.finish_queued_job(finished);
                }
            }
        }
        fn skip_one(&mut self, id: usize) {
            let Some(raw_id) = id.checked_sub(self.base) else {
                return;
            };
            let Some(run) = self
                .run
                .as_ref()
                .filter(|run| !run.stop_requested && !run.preview)
            else {
                return;
            };
            let Some(row) = self
                .active_rows
                .get_mut(&id)
                .filter(|row| !row.skip_pending)
            else {
                return;
            };
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(run.skip_dir.join(raw_id.to_string()))
            {
                Ok(_) => row.skip_pending = true,
                Err(error) => self.error = Some(format!("Cannot request skip: {error}")),
            }
        }

        fn retry_one(&mut self, id: usize) {
            if self.run.is_some() {
                return;
            }
            self.invalidate_preview();
            let Some(row) = self.rows.get(&id) else {
                return;
            };
            let (Some(source), Some(target)) = (&row.source, &row.target) else {
                return;
            };
            let (Some(source), Some(target)) = (normal_drive(source), normal_drive(target)) else {
                self.error = Some("Retry this item from the command line.".into());
                return;
            };
            if !source.is_file() || source.file_name() != target.file_name() {
                self.error = Some(
                    "For an alternate filename, use Retry unresolved to keep the recorded name."
                        .into(),
                );
                return;
            }
            let Some(dir) = target.parent().filter(|d| d.is_dir()) else {
                self.error = Some(
                    "The destination folder does not exist. Choose it again after restoring it."
                        .into(),
                );
                return;
            };
            self.launch(
                Queue {
                    files: vec![source],
                    destinations: vec![dir.to_owned()],
                    exclude_names: vec![],
                },
                true,
            );
            if self.run.is_some() {
                self.retrying = Some(id);
            }
        }
    }
    fn normal_drive(path: &Path) -> Option<PathBuf> {
        let text = path.to_str()?;
        let p = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text));
        use std::path::{Component, Prefix};
        matches!(p.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_))).then_some(p)
    }
    fn unique(target: &mut Vec<PathBuf>, incoming: impl IntoIterator<Item = PathBuf>) -> bool {
        let before = target.len();
        for p in incoming {
            if !target.contains(&p) {
                target.push(p);
            }
        }
        target.len() != before
    }
    fn list(ui: &mut egui::Ui, paths: &mut Vec<PathBuf>, id: &str) -> bool {
        let kind = if id == "sources" {
            "source"
        } else {
            "destination"
        };
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(112.0)
            .show(ui, |ui| {
                let mut remove = None;
                for (i, path) in paths.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let button = ui
                            .small_button("Remove")
                            .on_hover_text(path.display().to_string());
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                button.enabled(),
                                format!("Remove {kind} {}", path.display()),
                            )
                        });
                        if button.clicked() {
                            remove = Some(i);
                        }
                        let label = path.display().to_string();
                        ui.add(egui::Label::new(&label).truncate())
                            .on_hover_text(&label);
                    });
                }
                if let Some(i) = remove {
                    paths.remove(i);
                }
                remove.is_some()
            })
            .inner
    }
    impl eframe::App for Model {
        fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
            self.window_fit.observe(ctx, frame);
            self.render(ctx, Some(frame));
        }
    }

    impl Model {
        fn transfer_buttons(&mut self, ui: &mut egui::Ui) {
            if let Some(run) = &mut self.run
                && !run.preview
            {
                if ui
                    .add_enabled(
                        !run.stop_requested,
                        egui::Button::new(if run.paused { "Resume" } else { "Pause" }),
                    )
                    .clicked()
                {
                    let result = if run.paused {
                        fs::remove_file(&run.pause)
                    } else {
                        fs::write(&run.pause, [])
                    };
                    match result {
                        Ok(()) => run.paused = !run.paused,
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if ui
                    .add_enabled(!run.stop_requested, egui::Button::new("Stop"))
                    .clicked()
                {
                    match fs::write(&run.stop, []) {
                        Ok(()) => run.stop_requested = true,
                        Err(err) => self.error = Some(format!("Cannot request stop: {err}")),
                    }
                }
                if run.stop_requested {
                    ui.label("Stop requested. The active I/O operation may still finish.");
                } else if run.paused {
                    ui.label("Pause requested. The active I/O operation may still finish.");
                }
            }
        }

        fn render(&mut self, ctx: &egui::Context, parent: Option<&eframe::Frame>) {
            for _ in 0..512 {
                let Some(run) = &self.run else {
                    break;
                };
                match run.rx.try_recv() {
                    Ok(n) => self.notice(n),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.notice(Notice::Exit(Err("The transfer monitor disconnected. Check the destination before retrying.".into())));
                        break;
                    }
                }
            }
            let running = self.run.is_some();
            if running {
                ctx.request_repaint_after(Duration::from_millis(40));
                if ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.close_while_busy = true;
                }
            }
            if self.surface == Surface::CopyTask {
                self.render_copy_task(ctx, parent);
                return;
            }
            egui::TopBottomPanel::top("transfer-actions").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Fluxit");
                    ui.label("Verified local copies");
                });
                ui.add_enabled_ui(!running, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let ready = !self.files.is_empty() && !self.dests.is_empty();
                        let preview =
                            egui::Button::new("Preview transfer").min_size(egui::vec2(125.0, 34.0));
                        if ui.add_enabled(ready, preview).clicked() {
                            self.launch_preview();
                        }
                        let copy =
                            egui::Button::new(egui::RichText::new("Copy and verify").strong())
                                .min_size(egui::vec2(140.0, 34.0));
                        if ui.add_enabled(ready, copy).clicked() {
                            self.launch(self.queue(), false);
                        }
                        if ui.button("Advanced").clicked() {
                            self.recovery_open = false;
                            self.advanced_open = true;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let retry_ready = !running
                        && !self.files.is_empty()
                        && !self.dests.is_empty()
                        && self.recovery_report.is_some();
                    if ui
                        .add_enabled(retry_ready, egui::Button::new("Retry unresolved"))
                        .clicked()
                        && let Some(report) = self.recovery_report.clone()
                    {
                        self.retry_report(report);
                    }
                    if self.saved_session_for_review {
                        ui.strong("Saved results ready for retry");
                    }
                });
            });
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("workspace-body")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(if self.status.is_empty() {
                        "Ready"
                    } else {
                        &self.status
                    });
                    if self.excluded > 0 {
                        ui.label(format!("Excluded source entries: {}", self.excluded));
                    }
                    if let Some((attempted, skipped)) = self.attempted_summary {
                        ui.label(format!("Retry selected: {attempted}. Not reverified: {skipped}."));
                    } else if let Some(n) = self.total {
                        ui.label(format!("{n} file transfers in this run"));
                    }
                });
                if running && !self.active_rows.is_empty() {
                    ui.heading("Current transfer");
                    let mut skip = None;
                    for (id, row) in &self.active_rows {
                        ui.push_id(id, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if row.progress.is_none() { ui.strong(&row.state); }
                                if let Some(src) = &row.source {
                                    ui.label(src.file_name().unwrap_or(src.as_os_str()).to_string_lossy())
                                        .on_hover_text(src.display().to_string());
                                }
                                if let Some(target) = &row.target {
                                    ui.label(format!("to {}", target.parent().unwrap_or(target).display()));
                                }
                                if row.skip_pending {
                                    ui.label("Skip requested. An active write may still finish.");
                                } else if self.retrying.is_none() && ui.add_enabled(
                                    self.run.as_ref().is_some_and(|run| !run.stop_requested && !run.preview),
                                    egui::Button::new("Skip this file"),
                                ).clicked() {
                                    skip = Some(*id);
                                }
                            });
                            if let Some((bytes, total)) = row.progress.filter(|(_, total)| *total > 0) {
                                let moving = self.run.as_ref().is_some_and(|r| !r.paused && !r.stop_requested);
                                progress_style::paint(ui, (bytes as f64 / total as f64) as f32, &row.state, moving);
                            }
                        });
                    }
                    if let Some(id) = skip {
                        self.skip_one(id);
                    }
                }
                self.transfer_buttons(ui);
                if let Some(error) = &self.error {
                    ui.label(error);
                }
                if self.close_while_busy {
                    ui.label("Stop or wait for the active queue before closing.");
                }
                if let Some(message) = &self.queue_message {
                    ui.label(message);
                }
                if let Some(message) = &self.jobs_message {
                    ui.label(message);
                }
                ui.add_enabled_ui(!running, |ui| {
                    let mut removed = false;
                    ui.columns(2, |cols| {
                        cols[0].group(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.strong("From");
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Add files.").clicked()
                                    && let Some(paths) = rfd::FileDialog::new().pick_files()
                                    && unique(&mut self.files, paths)
                                {
                                    self.queue_edited();
                                }
                                if ui.button("Add source folder.").clicked()
                                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                                    && unique(&mut self.files, [path])
                                {
                                    self.queue_edited();
                                }
                            });
                            if self.files.is_empty() {
                                ui.label("Choose files or a folder.");
                            } else {
                                removed |= list(ui, &mut self.files, "sources");
                            }
                        });
                        cols[1].group(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.strong("To");
                            if ui.button("Add destination.").clicked()
                                && let Some(path) = rfd::FileDialog::new().pick_folder()
                                && unique(&mut self.dests, [path])
                            {
                                self.queue_edited();
                            }
                            if self.dests.is_empty() {
                                ui.label("Choose where the copies go.");
                            } else {
                                removed |= list(ui, &mut self.dests, "destinations");
                            }
                        });
                    });
                    if removed {
                        self.queue_edited();
                    }
                });
                if !self.pending_jobs.is_empty() || self.active_job.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("Queued jobs ({})", self.pending_jobs.len())).clicked() {
                            self.jobs_open = true;
                        }
                        if self.sequence_on
                            && self.active_job.is_some()
                            && ui.button("Pause after this job").clicked()
                        {
                            self.sequence_on = false;
                            self.jobs_message = Some("The sequence will pause after this job.".into());
                        }
                    });
                }
                if self.keep_both || self.limit_mib > 0 || !self.exclude_names.is_empty() {
                    let mut active = Vec::new();
                    if self.keep_both {
                        active.push("Keep both".to_owned());
                    }
                    if self.limit_mib > 0 {
                        active.push(format!("{} MiB/s write limit", self.limit_mib));
                    }
                    if !self.exclude_names.is_empty() {
                        active.push(format!("{} exclusions", self.exclude_names.len()));
                    }
                    ui.label(format!("Active options: {}", active.join(" / ")));
                }
                ui.separator();
                if self.status == "Preview ready"
                    && let Some(p) = &self.preview
                {
                    ui.group(|ui| {
                        ui.strong("Preview only. No transfer files changed.");
                        ui.label(format!(
                            "Planned copies: {} | Planned folders: {} | Existing folders: {}",
                            p.copies, p.folders, p.existing_folders,
                        ));
                        ui.label(format!("Conflicts: {} | Blocked: {}", p.conflicts, p.blocked));
                        if p.excluded > 0 {
                            ui.label(format!("Excluded source entries: {}", p.excluded));
                        }
                        ui.label("Paths can change after preview. Copy checks the queue again.");
                        if p.renamed > 0 {
                            ui.label(format!("Keep both: {} alternate names selected in this preview.", p.renamed));
                        }
                        let issue_count = p.conflicts + p.blocked + p.renamed;
                        if issue_count > 0 {
                            let toggle = if p.renamed > 0 {
                                if self.preview_details_open { "Hide preview details" } else { "Show preview details" }
                            } else if self.preview_details_open {
                                "Hide conflicts and blocked items"
                            } else {
                                "Show conflicts and blocked items"
                            };
                            if ui.button(toggle).clicked() {
                                self.preview_details_open = !self.preview_details_open;
                            }
                            if self.preview_details_open {
                                egui::ScrollArea::vertical()
                                    .id_salt("preview-issues")
                                    .max_height(96.0)
                                    .show(ui, |ui| {
                                        for issue in &p.details {
                                            ui.label(&issue.target);
                                            ui.label(&issue.reason);
                                            ui.separator();
                                        }
                                    });
                                let omitted = issue_count.saturating_sub(p.details.len());
                                if omitted > 0 {
                                    ui.label(format!(
                                        "{omitted} more items not shown. Use the CLI preview report for all items."
                                    ));
                                }
                            }
                        }
                    });
                }
                let attention = self.attention_count();
                ui.heading("Results");
                ui.horizontal_wrapped(|ui| {
                    if self.preview.is_some() {
                        ui.strong(format!("Previous transfer results needing attention: {attention}"));
                    } else {
                        ui.strong(format!("Attention needed: {attention}"));
                    }
                    ui.checkbox(&mut self.failed_only, "Show only items that need attention");
                });
                if self.omitted_rows>0 {ui.label(format!("{} more completed rows not shown. To keep every result, run the CLI with a report.",self.omitted_rows));}
                let mut retry = None;
                for (index,(id,row)) in self.matching_results().enumerate() {
                    if index==VISIBLE_RESULTS {
                        ui.label("Showing up to 200 results, with items needing attention first. Use the report for the full list.");
                        break;
                    }
                        ui.group(|ui| {
                                ui.strong(&row.state);
                                if let (Some(src), Some(dst)) = (&row.source, &row.target) {
                                    ui.label(format!("{}  →  {}", src.display(), dst.display()));
                                }
                                if let Some(detail) = &row.detail {
                                    ui.label(detail);
                                }
                                if row.needs_attention()
                                    && ui
                                        .add_enabled(!running, egui::Button::new("Retry this item"))
                                        .clicked()
                                {
                                    retry = Some(*id);
                                }
                            });
                        }

                if let Some(id) = retry {
                    self.retry_one(id);
                }
                    });
            });
            if self.advanced_open && !running {
                self.advanced_dialog(ctx);
            }
            if self.presets_open && !running {
                self.preset_dialog(ctx);
            }
            if self.jobs_open {
                self.jobs_dialog(ctx);
            }
        }
    }
    mod copy_task {
        include!("desktop/copy_task.rs");
    }
    mod progress_style {
        include!("desktop/progress_style.rs");
    }
    use copy_task::copy_task_args;

    fn review_sources(paths: &[std::ffi::OsString]) -> std::io::Result<Vec<PathBuf>> {
        if !(1..=1000).contains(&paths.len()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Select 1 to 1,000 local files or folders to review.",
            ));
        }
        let mut files = Vec::new();
        for arg in paths {
            let path = PathBuf::from(arg);
            copycrate::queue::check_user_path(&path)?;
            if !files.contains(&path) {
                files.push(path);
            }
        }
        Ok(files)
    }

    fn apply_desktop_style(ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        for size in style.text_styles.values_mut() {
            size.size *= 1.12;
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        ctx.set_style(style);
    }

    pub fn main() -> Result<(), Box<dyn std::error::Error>> {
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        if args.first().is_some_and(|a| a == "--controller-test") {
            let queue_path = Path::new(args.get(1).ok_or("missing test queue")?);
            let queue = document::read(queue_path)?;
            let mut model = Model::default();
            if let Some(prior) = args.get(3) {
                model.accept_queue(queue, queue_path);
                model.load_retry_report(Path::new(prior));
                if model.run.is_none() {
                    return Err(model.queue_message.unwrap_or_default().into());
                }
            } else {
                model.launch(queue, false);
            }
            while let Some(run) = &model.run {
                {
                    let n = run.rx.recv_timeout(Duration::from_secs(20))?;
                    model.notice(n)
                }
            }
            if let Some(err) = &model.error {
                return Err(err.clone().into());
            }
            if let Some(path) = args.get(2) {
                document::write_new_retry_report(
                    Path::new(path),
                    model
                        .recovery_report
                        .as_deref()
                        .ok_or("missing retry report")?,
                )?;
            }
            println!(
                "{}",
                serde_json::to_string(&model.rows.values().map(|r| &r.state).collect::<Vec<_>>())?
            );
            return Ok(());
        }
        let mut model = Model::default();
        if args.first().is_some_and(|a| a == "--open-queue") {
            if args.len() != 2 {
                return Err("supply exactly one queue file to open".into());
            }
            let path = Path::new(&args[1]);
            model.accept_queue(document::read(path)?, path);
        } else if args
            .first()
            .is_some_and(|a| a == "--copy-task" || a == "--review-sources")
        {
            model.surface = Surface::CopyTask;
            let selection = if args[0] == "--copy-task" {
                copy_task_args(&args[1..])
            } else {
                review_sources(&args[1..]).map(|sources| (sources, vec![]))
            };
            match selection {
                Ok((files, destinations)) => {
                    model.files = files;
                    model.dests = destinations;
                }
                Err(err) => model.queue_message = Some(format!("No sources were added: {err}")),
            }
        } else if !args.is_empty() {
            return Err("unknown Fluxit desktop arguments".into());
        }
        let compact = model.surface == Surface::CopyTask;
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size(if compact {
                    [570.0, 330.0]
                } else {
                    [780.0, 540.0]
                })
                .with_min_inner_size([420.0, 285.0]),
            ..Default::default()
        };
        #[cfg(feature = "desktop-dx12-pilot")]
        let options = {
            use eframe::{egui_wgpu, wgpu};
            let mut setup = egui_wgpu::WgpuSetupCreateNew::default();
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
            setup
                .instance_descriptor
                .backend_options
                .dx12
                .shader_compiler = wgpu::Dx12Compiler::Fxc;
            eframe::NativeOptions {
                renderer: eframe::Renderer::Wgpu,
                wgpu_options: egui_wgpu::WgpuConfiguration {
                    wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
                    ..Default::default()
                },
                ..options
            }
        };
        eframe::run_native(
            "Fluxit",
            options,
            Box::new(move |creation| {
                #[cfg(feature = "desktop-dx12-pilot")]
                if let Some(state) = &creation.wgpu_render_state {
                    let adapter = state.adapter.get_info();
                    eprintln!(
                        "FLUXIT_DX12 backend={:?} type={:?}",
                        adapter.backend, adapter.device_type
                    );
                }
                apply_desktop_style(&creation.egui_ctx);
                Ok(Box::new(model))
            }),
        )?;
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        fn event(value: serde_json::Value) -> Event {
            serde_json::from_value(value).unwrap()
        }

        // The same production layout and style, at logical client sizes that correspond
        // to Windows scaling. This does not stand in for a native HWND, Tab or Narrator check.
        #[test]
        fn primary_and_recovery_controls_fit_at_scaled_client_sizes() {
            use egui::accesskit::Role;

            for percent in [100, 125, 150, 200] {
                let scale = percent as f32 / 100.0;
                // 1366x768 minus a conservative allowance for taskbar and non-client chrome;
                // cap at the size a user can start with in the desktop.
                let extent = egui::vec2((1320.0 / scale).min(780.0), (586.0 / scale).min(540.0));
                let url = PathBuf::from(
                    r"C:\Synthetic\Inputs with a deliberately long file label\selected.bin",
                );
                for stage in 0..3 {
                    let mut model = Model {
                        files: vec![url.clone()],
                        dests: vec![PathBuf::from(r"C:\Synthetic\Destination")],
                        preview: (stage == 1).then(|| PreviewSummary {
                            conflicts: 50,
                            ..Default::default()
                        }),
                        preview_details_open: stage == 1,
                        advanced_open: stage == 2,
                        recovery_open: stage == 2,
                        recovery_report: Some(Arc::new(vec![])),
                        ..Model::default()
                    };
                    let ctx = egui::Context::default();
                    apply_desktop_style(&ctx);
                    ctx.enable_accesskit();
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, extent);
                    let mut raw = egui::RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    };
                    raw.viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .expect("root viewport")
                        .native_pixels_per_point = Some(scale);

                    // Modal first-frame geometry still depends on an initial measurement.
                    let mut output = ctx.run(raw.clone(), |ctx| model.render(ctx, None));
                    for _ in 0..3 {
                        output = ctx.run(raw.clone(), |ctx| model.render(ctx, None));
                    }
                    let tree = output
                        .platform_output
                        .accesskit_update
                        .expect("desktop tree");
                    let expected: &[&str] = if stage == 2 {
                        &[
                            "Close advanced",
                            "Open recovery session",
                            "Save new recovery session",
                            "Back to advanced",
                        ]
                    } else {
                        &[
                            "Preview transfer",
                            "Copy and verify",
                            "Advanced",
                            "Retry unresolved",
                        ]
                    };
                    for label in expected {
                        let node = tree
                            .nodes
                            .iter()
                            .map(|(_, node)| node)
                            .find(|node| {
                                node.role() == Role::Button && node.label() == Some(*label)
                            })
                            .unwrap_or_else(|| {
                                panic!("missing {label} at {percent}% stage {stage}")
                            });
                        let b = node.bounds().expect("button geometry");
                        assert!(
                            !node.is_hidden()
                                && b.x0 >= -0.01
                                && b.y0 >= -0.01
                                && b.x1 <= extent.x as f64 + 0.01
                                && b.y1 <= extent.y as f64 + 0.01
                                && b.x1 > b.x0
                                && b.y1 > b.y0,
                            "{label} at {percent}% stage {stage}: {b:?} in {extent:?}"
                        );
                    }
                }
            }
        }

        #[test]
        fn task_handoff_requires_explicit_sources_and_never_starts_a_transfer() {
            use std::ffi::OsString;
            let root = tempfile::tempdir().unwrap();
            let src = root.path().join("report with spaces.txt").into_os_string();
            let dest = root.path().to_path_buf().into_os_string();
            let flag = |s: &str| OsString::from(s);
            let (files, dests) = copy_task_args(&[flag("--"), src.clone(), src.clone()]).unwrap();
            assert_eq!(files.len(), 1);
            assert!(dests.is_empty());
            let (files, dests) =
                copy_task_args(&[flag("--destination"), dest.clone(), flag("--"), src.clone()])
                    .unwrap();
            assert_eq!(dests, [root.path()]);
            for invalid in [
                vec![src.clone()],
                vec![flag("--move"), flag("--"), src.clone()],
                vec![flag("--destination"), dest.clone(), flag("--")],
                vec![flag("--destination"), src.clone(), flag("--"), src],
            ] {
                assert!(copy_task_args(&invalid).is_err(), "accepted {invalid:?}");
            }
            let task = Model {
                surface: Surface::CopyTask,
                files,
                dests,
                ..Default::default()
            };
            assert!(task.run.is_none());
            assert_eq!(task.task_stage(), TaskStage::Ready);
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        }

        fn task_buttons(model: &mut Model) -> Vec<String> {
            let ctx = egui::Context::default();
            apply_desktop_style(&ctx);
            ctx.enable_accesskit();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(570.0, 330.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(raw.clone(), |ctx| model.render(ctx, None));
            ctx.run(raw, |ctx| model.render(ctx, None))
                .platform_output
                .accesskit_update
                .unwrap()
                .nodes
                .into_iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
                .filter_map(|(_, n)| n.label().map(str::to_owned))
                .collect()
        }

        #[test]
        fn task_surface_only_exposes_controls_relevant_to_the_active_phase() {
            let root = tempfile::tempdir().unwrap();
            let mut task = Model {
                surface: Surface::CopyTask,
                files: vec![root.path().join("source.bin")],
                ..Default::default()
            };
            let has = |buttons: &[String], key: &str| buttons.iter().any(|s| s == key);
            let no_workspace = |names: &[String]| {
                for hidden in [
                    "Advanced",
                    "Preview transfer",
                    "Favorites and presets",
                    "Recovery files",
                    "Add destination.",
                ] {
                    assert!(!has(names, hidden), "{hidden} leaked into task surface");
                }
                assert!(!names.iter().any(|n| n.starts_with("Queued jobs")));
            };
            let choosing = task_buttons(&mut task);
            no_workspace(&choosing);
            assert!(has(&choosing, "Choose Destination") && has(&choosing, "Show Sources"));
            assert!(!has(&choosing, "Stop") && !has(&choosing, "Retry Unresolved"));
            task.dests.push(root.path().to_owned());
            let ready = task_buttons(&mut task);
            no_workspace(&ready);
            assert!(has(&ready, "Change Destination") && has(&ready, "Copy and Verify"));

            let (_tx, rx) = mpsc::sync_channel(1);
            task.run = Some(Running {
                rx,
                pause: root.path().join("pause"),
                stop: root.path().join("stop"),
                paused: false,
                stop_requested: false,
                skip_dir: root.path().to_owned(),
                preview: false,
            });
            task.apply(event(serde_json::json!({"event":"job-start","id":0,"source":"source.bin","target":"target.bin"})));
            let copying = task_buttons(&mut task);
            no_workspace(&copying);
            assert!(
                has(&copying, "Pause")
                    && has(&copying, "Stop")
                    && has(&copying, "Show Current Transfer")
            );
            assert!(!has(&copying, "Copy and Verify") && !has(&copying, "Change Destination"));
            assert!(!has(&copying, "Skip This File"));
            task.task_current_open = true;
            assert!(has(&task_buttons(&mut task), "Skip This File"));

            task.apply(event(serde_json::json!({"event":"job-end","id":0,"status":"failed","error":"Destination exists"})));
            task.notice(Notice::Report(Ok(vec![1])));
            task.notice(Notice::Exit(Ok(1)));
            let failure = task_buttons(&mut task);
            no_workspace(&failure);
            assert!(has(&failure, "Retry Unresolved") && has(&failure, "Hide Results"));
            assert!(!has(&failure, "Stop") && !has(&failure, "Copy and Verify"));

            task.rows.clear();
            task.evictable_rows.clear();
            let (_tx, rx) = mpsc::sync_channel(1);
            task.run = Some(Running {
                rx,
                pause: root.path().join("pause"),
                stop: root.path().join("stop"),
                paused: false,
                stop_requested: false,
                skip_dir: root.path().to_owned(),
                preview: false,
            });
            task.notice(Notice::Report(Ok(vec![2])));
            task.notice(Notice::Exit(Ok(0)));
            let success = task_buttons(&mut task);
            no_workspace(&success);
            assert!(has(&success, "Show Results") && has(&success, "Close"));
            assert!(!has(&success, "Retry Unresolved"));
        }

        #[test]
        fn focused_exit_without_fresh_report_never_shows_complete_or_retries_stale_results() {
            let root = tempfile::tempdir().unwrap();
            for code in [Ok(0), Ok(1), Ok(2), Err("Worker disconnected".into())] {
                let (_tx, rx) = mpsc::sync_channel(1);
                let mut task = Model {
                    surface: Surface::CopyTask,
                    files: vec![root.path().join("src")],
                    dests: vec![root.path().join("dest")],
                    recovery_report: Some(Arc::new(vec![1])),
                    run: Some(Running {
                        rx,
                        pause: root.path().join("pause"),
                        stop: root.path().join("stop"),
                        paused: false,
                        stop_requested: false,
                        skip_dir: root.path().to_owned(),
                        preview: false,
                    }),
                    ..Default::default()
                };
                let expect_original = code.is_err();
                task.notice(Notice::Exit(code));
                assert_eq!(task.task_stage(), TaskStage::NeedsAttention);
                assert!(task.task_results_open);
                assert!(!task.task_retry_ready());
                let error = task.error.as_deref().unwrap();
                if expect_original {
                    assert_eq!(error, "Worker disconnected");
                } else {
                    assert!(error.contains("No complete transfer report"));
                }
                let buttons = task_buttons(&mut task);
                assert!(
                    !buttons
                        .iter()
                        .any(|b| b == "Copy and Verify" || b == "Retry Unresolved")
                );
            }
        }

        #[test]
        fn current_transfer_can_be_skipped_past_both_history_caps_with_filter_on() {
            use serde_json::json;

            let root = tempfile::tempdir().unwrap();
            let (_tx, rx) = mpsc::sync_channel(1);
            let mut m = Model {
                failed_only: true,
                run: Some(Running {
                    rx,
                    pause: root.path().join("pause"),
                    stop: root.path().join("stop"),
                    paused: false,
                    stop_requested: false,
                    skip_dir: root.path().to_owned(),
                    preview: false,
                }),
                ..Model::default()
            };
            for id in 0..RETAINED_ROWS {
                m.apply(event(json!({"event":"job-end","id":id,"status":"copied"})));
            }
            let id = RETAINED_ROWS + 1;
            m.apply(event(json!({"event":"job-start","id":id,"source":"queued.bin","target":"dest/queued.bin"})));
            m.apply(event(json!({"event":"phase-progress","id":id,"phase":"copy","bytes":16,"expected_bytes":32})));
            assert!(m.active_rows[&id].state.starts_with("Copying"));
            assert_eq!(m.matching_results().count(), 0);
            assert_eq!(m.rows.len(), RETAINED_ROWS);
            m.skip_one(id);
            assert!(root.path().join(id.to_string()).is_file());
            assert!(m.active_rows[&id].skip_pending);
            m.apply(event(
                json!({"event":"job-end","id":id,"status":"failed","error":TRANSFER_SKIPPED}),
            ));
            assert!(m.active_rows.is_empty());
            assert_eq!(m.attention_count(), 1);
            assert_eq!(m.matching_results().next().unwrap().0, &id);
            assert_eq!(m.rows.len(), RETAINED_ROWS);
            assert_eq!(m.rows[&id].source.as_deref(), Some(Path::new("queued.bin")));
        }

        #[test]
        fn late_failures_stay_visible_and_even_omitted_failures_count() {
            use serde_json::json;

            let mut m = Model::default();
            for id in 0..RETAINED_ROWS {
                m.apply(event(json!({"event":"job-end","id":id,"status":"copied"})));
            }
            let id = RETAINED_ROWS;
            m.apply(event(
                json!({"event":"job-end","id":id,"status":"failed","error":"File locked"}),
            ));
            assert_eq!(m.attention_count(), 1);
            assert_eq!(
                m.matching_results().take(VISIBLE_RESULTS).next().unwrap().0,
                &id
            );
            assert_eq!(m.omitted_rows, 1);
            for id in RETAINED_ROWS + 1..RETAINED_ROWS * 2 + 1 {
                m.apply(event(
                    json!({"event":"job-end","id":id,"status":"failed","error":"File locked"}),
                ));
            }
            assert_eq!(m.rows.len(), RETAINED_ROWS);
            assert_eq!(m.attention_count(), RETAINED_ROWS + 1);
            assert_eq!(m.omitted_attention, 1);
        }

        #[test]
        fn preview_counts_paths_and_rejects_bad_completion() {
            use serde_json::json;

            let mut preview = PreviewSummary::default();
            preview.apply(&event(
                json!({"event":"scan-end","files":3,"directories":2}),
            ));
            for (id, status) in [
                "preview-would-copy-after-parent",
                "preview-existing-directory",
                "preview-would-create-directory",
                "preview-conflict",
                "preview-blocked",
            ]
            .into_iter()
            .enumerate()
            {
                assert!(!preview.complete(1));
                preview.apply(&event(
                    json!({"event":"preview-row","id":id,"status":status}),
                ));
            }
            assert_eq!(
                (
                    preview.copies,
                    preview.folders,
                    preview.existing_folders,
                    preview.conflicts,
                    preview.blocked
                ),
                (1, 1, 1, 1, 1)
            );
            assert!(preview.complete(1));
            assert!(!preview.complete(0));
            preview.apply(&event(
                json!({"event":"preview-row","id":4,"status":"preview-would-copy"}),
            ));
            assert!(!preview.complete(1));
        }

        #[test]
        fn preview_limits_conflict_details_without_losing_counts() {
            use serde_json::json;

            let count = MAX_PREVIEW_DETAILS + 3;
            let mut preview = PreviewSummary::default();
            preview.apply(&event(
                json!({"event":"scan-end","files":count,"directories":0}),
            ));
            for id in 0..count {
                preview.apply(&event(json!({
                    "event":"preview-row","id":id,"status":"preview-conflict",
                    "target":format!(r"C:\Fixture\file-{id}.txt"),
                    "error":"Destination file already exists"
                })));
            }
            assert!(preview.complete(1));
            assert_eq!(preview.conflicts, count);
            assert_eq!(preview.details.len(), MAX_PREVIEW_DETAILS);
            assert_eq!(preview.details[0].target, r"C:\Fixture\file-0.txt");
            assert_eq!(preview.details[0].reason, "Destination file already exists");
            assert_eq!(bounded_preview_text("1234", 3), "123...");
        }

        #[test]
        fn explorer_selection_is_review_only_and_requires_local_paths() {
            let left = std::ffi::OsString::from(r"C:\fixture\with spaces.txt");
            let right = std::ffi::OsString::from(r"D:\fixture\folder");
            let files = review_sources(&[left.clone(), right.clone(), left.clone()]).unwrap();
            assert_eq!(files, vec![PathBuf::from(left), PathBuf::from(right)]);
            assert!(review_sources(&[]).is_err());
            assert!(review_sources(&[std::ffi::OsString::from("--destination")]).is_err());
            assert!(review_sources(&[std::ffi::OsString::from(r"\\share\root\file")]).is_err());
        }

        #[test]
        fn presets_change_only_the_requested_dimension_and_invalidate_stale_preview() {
            let source = PathBuf::from(r"C:\fixture\source");
            let old = PathBuf::from(r"C:\fixture\old");
            let new = PathBuf::from(r"C:\fixture\new");
            let mut model = Model {
                files: vec![source.clone()],
                dests: vec![old],
                exclude_names: vec!["*.old".into()],
                preview: Some(PreviewSummary::default()),
                recovery_report: Some(Arc::new(vec![1])),
                ..Model::default()
            };
            model
                .apply_preset(Preset::Destinations(vec![new.clone(), new.clone()]))
                .unwrap();
            assert_eq!(model.files, vec![source.clone()]);
            assert_eq!(model.dests, vec![new.clone()]);
            assert_eq!(model.exclude_names, ["*.old"]);
            assert!(model.preview.is_none() && model.recovery_report.is_none());
            model
                .apply_preset(Preset::Exclusions(vec!["*.tmp".into()]))
                .unwrap();
            assert_eq!(model.files, vec![source]);
            assert_eq!(model.dests, vec![new]);
            assert_eq!(model.exclude_names, ["*.tmp"]);
        }

        #[test]
        fn a_failed_sequenced_job_does_not_consume_the_next_snapshot() {
            let queue = Queue {
                files: vec![PathBuf::from(r"C:\fixture\source.txt")],
                destinations: vec![PathBuf::from(r"C:\fixture\dest")],
                exclude_names: vec!["*.tmp".into()],
            };
            let mut model = Model {
                keep_both: true,
                limit_mib: 8,
                active_job: Some("Active".into()),
                sequence_on: true,
                ..Model::default()
            };
            model.enqueue("Next".into(), queue.clone());
            model.keep_both = false;
            model.limit_mib = 0;
            model.finish_queued_job(false);
            assert!(!model.sequence_on);
            assert!(model.active_job.is_none());
            assert_eq!(model.pending_jobs.len(), 1);
            assert_eq!(model.pending_jobs[0].queue, queue);
            assert!(model.pending_jobs[0].keep_both);
            assert_eq!(model.pending_jobs[0].limit_mib, 8);
        }

        #[test]
        fn rejecting_a_preset_leaves_existing_queue_and_preview_intact() {
            let mut model = Model {
                files: vec![PathBuf::from(r"C:\fixture\files"); 1_000],
                preview: Some(PreviewSummary::default()),
                ..Model::default()
            };
            let before = model.queue();
            assert!(
                model
                    .apply_preset(Preset::Destinations(vec![PathBuf::from(
                        r"C:\fixture\dest"
                    )]))
                    .is_err()
            );
            assert_eq!(model.queue(), before);
            assert!(model.preview.is_some());
        }

        #[test]
        fn changing_exclusions_only_invalidates_on_a_valid_edit() {
            let mut model = Model {
                exclusion_input: "foo/bar".into(),
                recovery_report: Some(Arc::new(vec![1])),
                preview: Some(PreviewSummary::default()),
                ..Default::default()
            };
            model.add_exclusion();
            assert!(model.recovery_report.is_some() && model.preview.is_some());
            assert!(model.queue().exclude_names.is_empty());
            model.exclusion_input = "*.tmp".into();
            model.add_exclusion();
            assert!(model.recovery_report.is_none() && model.preview.is_none());
            assert_eq!(model.queue().exclude_names, ["*.tmp"]);
        }

        #[test]
        fn opening_a_queue_only_changes_state_after_validation() {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("queue.json");
            let mut model = Model {
                files: vec![root.path().join("old")],
                preview: Some(PreviewSummary::default()),
                preview_details_open: true,
                failed_only: true,
                retrying: Some(2),
                total: Some(2),
                status: "Preview ready".into(),
                ..Model::default()
            };
            model.rows.insert(2, Row::default());
            fs::write(&path, b"{").unwrap();
            model.open_queue(&path);
            assert_eq!(model.files, [root.path().join("old")]);
            assert!(model.preview.is_some());
            assert!(model.rows.contains_key(&2));
            assert_eq!(model.status, "Preview ready");
            assert!(
                model
                    .queue_message
                    .as_ref()
                    .unwrap()
                    .starts_with("Cannot open queue")
            );

            let replacement = Queue {
                files: vec![],
                destinations: vec![root.path().join("new")],
                exclude_names: vec![],
            };
            fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();
            model.open_queue(&path);
            assert!(model.files.is_empty());
            assert_eq!(model.dests, replacement.destinations);
            assert!(model.preview.is_none() && model.rows.is_empty());
            assert!(model.run.is_none() && model.total.is_none() && model.retrying.is_none());
            assert!(!model.preview_details_open && !model.failed_only);
        }

        #[test]
        fn opening_a_preview_result_cannot_admit_a_transfer() {
            let mut model = Model {
                preview: Some(PreviewSummary::default()),
                status: "Preview ready".into(),
                ..Default::default()
            };
            model.rows.insert(
                0,
                Row {
                    state: "Copied and verified".into(),
                    ..Default::default()
                },
            );
            model.invalidate_preview();
            assert!(model.preview.is_none());
            assert!(model.status.is_empty());
            assert!(model.run.is_none());
            assert_eq!(model.rows[&0].state, "Copied and verified");
        }
    }
}
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    win::main()
}
#[cfg(not(windows))]
fn main() {
    eprintln!("The desktop pilot is for Windows. Use the CopyCrate CLI on this operating system.");
}
