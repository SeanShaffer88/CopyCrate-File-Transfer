#[cfg(windows)]
mod win {
    use eframe::egui;
    use serde::{Deserialize, Serialize};
    use std::{
        collections::BTreeMap,
        fs,
        io::{BufRead, BufReader},
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        sync::mpsc::{self, Receiver, SyncSender},
        thread,
        time::Duration,
    };

    #[derive(Clone, Serialize, Deserialize)]
    struct Queue {
        files: Vec<PathBuf>,
        destinations: Vec<PathBuf>,
    }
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
        files: Option<usize>,
    }
    enum Notice {
        Event(Event),
        Exit(Result<i32, String>),
    }
    struct Running {
        rx: Receiver<Notice>,
        pause: PathBuf,
        paused: bool,
    }
    fn start(queue: Queue) -> std::io::Result<Running> {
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
        fs::write(&manifest, serde_json::to_vec(&queue)?)?;
        let mut child = Command::new(exe)
            .arg(manifest)
            .args(["--progress-json", "--pause-file"])
            .arg(&pause)
            .stdout(Stdio::null())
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
            let _ = tx.send(Notice::Exit(status));
            drop(run);
        });
        Ok(Running {
            rx,
            pause,
            paused: false,
        })
    }
    fn read_events(reader: impl BufRead, tx: &SyncSender<Notice>) {
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(event) = serde_json::from_str(&line) {
                let _ = tx.send(Notice::Event(event));
            }
        }
    }
    #[derive(Default)]
    struct Row {
        source: Option<PathBuf>,
        target: Option<PathBuf>,
        state: String,
        detail: Option<String>,
    }
    #[derive(Default)]
    struct Model {
        files: Vec<PathBuf>,
        dests: Vec<PathBuf>,
        run: Option<Running>,
        rows: BTreeMap<usize, Row>,
        status: String,
        error: Option<String>,
        total: Option<usize>,
        base: usize,
        failed_only: bool,
        retrying: Option<usize>,
        omitted_rows: usize,
    }
    impl Model {
        fn launch(&mut self, queue: Queue, retry: bool) {
            match start(queue) {
                Ok(r) => {
                    if !retry {
                        self.rows.clear();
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
        fn apply(&mut self, e: Event) {
            match e.event.as_str() {
                "scan-start" => self.status = "Scanning".into(),
                "scan-end" => {
                    self.total = e.files;
                    self.status = "Transferring".into();
                }
                "fatal" => self.error = e.error,
                "job-start" | "phase-start" | "phase-progress" | "job-end" | "retry" => {
                    const RETAINED_ROWS: usize = 2_000;
                    let key = self.base + e.id;
                    if self.rows.len() >= RETAINED_ROWS && !self.rows.contains_key(&key) {
                        if e.event == "job-end" {
                            self.omitted_rows += 1;
                        }
                        return;
                    }
                    let row = self.rows.entry(key).or_default();
                    if let Some(s) = e.source {
                        row.source = Some(s);
                    }
                    if let Some(t) = e.target {
                        row.target = Some(t);
                    }
                    match e.event.as_str() {
                        "job-start" => row.state = "Preparing".into(),
                        "phase-start" | "phase-progress" => {
                            let label = if e.phase.as_deref() == Some("copy") {
                                "Copying"
                            } else {
                                "Verifying"
                            };
                            row.state = match (e.bytes, e.expected_bytes) {
                                (Some(bytes), Some(expected)) => {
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
                            row.state = match e.status.as_deref() {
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
                }
                _ => {}
            }
        }
        fn notice(&mut self, n: Notice) {
            match n {
                Notice::Event(e) => self.apply(e),
                Notice::Exit(code) => {
                    self.run = None;
                    if let Some(id) = self.retrying.take()
                        && matches!(code, Ok(0))
                        && let Some(row) = self.rows.get_mut(&id)
                    {
                        row.state = "Resolved by retry".into();
                    }
                    self.status = match code {
                        Ok(0) => "Finished",
                        Ok(1) => "Finished with items to review",
                        _ => "Stopped before completion",
                    }
                    .into();
                    if let Err(err) = code {
                        self.error = Some(err);
                    }
                }
            }
        }
        fn retry_one(&mut self, id: usize) {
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
                    "Review this item's source and destination, then start a new queue.".into(),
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
    fn unique(target: &mut Vec<PathBuf>, incoming: impl IntoIterator<Item = PathBuf>) {
        for p in incoming {
            if !target.contains(&p) {
                target.push(p);
            }
        }
    }
    fn list(ui: &mut egui::Ui, paths: &mut Vec<PathBuf>, id: &str) {
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(112.0)
            .show(ui, |ui| {
                let mut remove = None;
                for (i, path) in paths.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("Remove")
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        ui.label(path.display().to_string());
                    });
                }
                if let Some(i) = remove {
                    paths.remove(i);
                }
            });
    }
    impl eframe::App for Model {
        fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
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
                    self.error = Some("Wait for the active queue to finish before closing.".into());
                }
            }
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("CopyCrate File Transfer");
                ui.label("Verified local copies. Existing files are never overwritten.");
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong(if self.status.is_empty() {
                        "Ready"
                    } else {
                        &self.status
                    });
                    if let Some(n) = self.total {
                        ui.label(format!("{n} file transfers in this run"));
                    }
                });
                if let Some(run) = &mut self.run {
                    if ui
                        .button(if run.paused { "Resume" } else { "Pause" })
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
                    if run.paused {
                        ui.label("Pause requested. The active I/O operation may still finish.");
                    }
                }
                if let Some(error) = &self.error {
                    ui.label(error);
                }
                ui.separator();
                ui.add_enabled_ui(!running, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Add files…").clicked()
                            && let Some(paths) = rfd::FileDialog::new().pick_files()
                        {
                            unique(&mut self.files, paths);
                        }
                        if ui.button("Add source folder…").clicked()
                            && let Some(path) = rfd::FileDialog::new().pick_folder()
                        {
                            unique(&mut self.files, [path]);
                        }
                        if ui.button("Add destination…").clicked()
                            && let Some(path) = rfd::FileDialog::new().pick_folder()
                        {
                            unique(&mut self.dests, [path]);
                        }
                        let ready = !self.files.is_empty() && !self.dests.is_empty();
                        if ui
                            .add_enabled(ready, egui::Button::new("Copy and verify"))
                            .clicked()
                        {
                            self.launch(
                                Queue {
                                    files: self.files.clone(),
                                    destinations: self.dests.clone(),
                                },
                                false,
                            );
                        }
                    });
                    ui.columns(2, |cols| {
                        cols[0].strong("Sources");
                        list(&mut cols[0], &mut self.files, "sources");
                        cols[1].strong("Destinations");
                        list(&mut cols[1], &mut self.dests, "destinations");
                    });
                });
                ui.separator();
                let attention = self
                    .rows
                    .values()
                    .filter(|r| r.state == "Needs attention")
                    .count();
                ui.horizontal(|ui| {
                    ui.strong(format!("Attention needed: {attention}"));
                    ui.checkbox(&mut self.failed_only, "Show only items that need attention");
                });
                if self.omitted_rows>0 {ui.label(format!("{} more completed rows not shown. To keep every result, run the CLI with a report.",self.omitted_rows));}
                let mut retry = None;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut shown=0;
                    for (id,row) in &self.rows {
                            if self.failed_only && row.state != "Needs attention" {
                                continue;
                            }
                            if shown==200 {ui.label("Showing the first 200 matching rows. Use the report for the full list.");break;}
                        shown+=1;
                        ui.group(|ui| {
                                ui.strong(&row.state);
                                if let (Some(src), Some(dst)) = (&row.source, &row.target) {
                                    ui.label(format!("{}  →  {}", src.display(), dst.display()));
                                }
                                if let Some(detail) = &row.detail {
                                    ui.label(detail);
                                }
                                if row.state == "Needs attention"
                                    && ui
                                        .add_enabled(!running, egui::Button::new("Retry this item"))
                                        .clicked()
                                {
                                    retry = Some(*id);
                                }
                            });
                        }
                    });
                if let Some(id) = retry {
                    self.retry_one(id);
                }
            });
        }
    }
    pub fn main() -> Result<(), Box<dyn std::error::Error>> {
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        if args.first().is_some_and(|a| a == "--controller-test") {
            let queue: Queue =
                serde_json::from_slice(&fs::read(args.get(1).ok_or("missing test queue")?)?)?;
            let mut model = Model::default();
            model.launch(queue, false);
            while let Some(run) = &model.run {
                {
                    let n = run.rx.recv_timeout(Duration::from_secs(20))?;
                    model.notice(n)
                }
            }
            if let Some(err) = model.error {
                return Err(err.into());
            }
            println!(
                "{}",
                serde_json::to_string(&model.rows.values().map(|r| &r.state).collect::<Vec<_>>())?
            );
            return Ok(());
        }
        let mut model = Model::default();
        if args.first().is_some_and(|a| a == "--open-queue") {
            use std::io::Read;
            let path = args.get(1).ok_or("missing queue path")?;
            let input = fs::File::open(path)?;
            const CAP: u64 = 8 * 1024 * 1024;
            let mut raw = Vec::new();
            input.take(CAP + 1).read_to_end(&mut raw)?;
            if raw.len() as u64 > CAP {
                return Err("queue exceeds 8 MiB".into());
            }
            let queue: Queue = serde_json::from_slice(&raw)?;
            model.files = queue.files;
            model.dests = queue.destinations;
        }
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([780.0, 540.0])
                .with_min_inner_size([650.0, 480.0]),
            ..Default::default()
        };
        eframe::run_native(
            "CopyCrate File Transfer",
            options,
            Box::new(move |_| Ok(Box::new(model))),
        )?;
        Ok(())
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
