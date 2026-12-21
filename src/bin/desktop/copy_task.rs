use super::*;

fn disclosure(ui: &mut egui::Ui, name: &str, open: &mut bool) -> bool {
    let label = if *open {
        format!("Hide {name}")
    } else {
        format!("Show {name}")
    };
    if ui.button(label).clicked() {
        *open = !*open;
    }
    *open
}

impl Model {
    pub(super) fn render_copy_task(&mut self, ctx: &egui::Context, parent: Option<&eframe::Frame>) {
        let stage = self.task_stage();
        egui::TopBottomPanel::top("copy-task-actions").show(ctx, |ui| {
            ui.heading(match stage {
                TaskStage::ChooseTarget | TaskStage::Ready => "Copy Files",
                TaskStage::Running => "Transfer in Progress",
                TaskStage::NeedsAttention => "Transfer Needs Attention",
                TaskStage::Finished => "Transfer Complete",
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} selected items", self.files.len()));
                if let Some(destination) = self.dests.first() {
                    let path = destination.display().to_string();
                    ui.add(egui::Label::new(format!("To: {path}")).truncate())
                        .on_hover_text(path);
                }
            });
            match stage {
                TaskStage::ChooseTarget | TaskStage::Ready => {
                    ui.horizontal_wrapped(|ui| {
                        let destination_action = if self.dests.is_empty() {
                            "Choose Destination"
                        } else {
                            "Change Destination"
                        };
                        self.task_destination_button(ui, destination_action, parent);
                        if ui
                            .add_enabled(
                                !self.files.is_empty() && self.dests.len() == 1,
                                egui::Button::new("Copy and Verify"),
                            )
                            .clicked()
                        {
                            self.launch(self.queue(), false);
                        }
                        if ui.button("Cancel").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
                TaskStage::Running => {
                    ui.horizontal_wrapped(|ui| self.transfer_buttons(ui));
                }
                TaskStage::NeedsAttention | TaskStage::Finished => {
                    ui.horizontal_wrapped(|ui| {
                        if self.task_retry_ready()
                            && ui.button("Retry Unresolved").clicked()
                            && let Some(report) = self.recovery_report.clone()
                        {
                            self.retry_report(report);
                        }
                        if stage == TaskStage::NeedsAttention
                            && self.error.is_some()
                            && self.rows.is_empty()
                            && self.recovery_report.is_none()
                        {
                            self.task_destination_button(ui, "Choose Another Destination", parent);
                        }
                        if ui.button("Close").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
            }
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("copy-task-body")
                .show(ui, |ui| {
                    if let Some(error) = &self.error {
                        ui.label(error);
                    }
                    if matches!(stage, TaskStage::ChooseTarget | TaskStage::Ready)
                        && !self.files.is_empty()
                    {
                        ui.label("Nothing is copied until you choose Copy and Verify.");
                    }
                    if let Some(message) = &self.queue_message {
                        ui.label(message);
                    }
                    if self.close_while_busy {
                        ui.label("Stop or wait for the active transfer before closing.");
                    }
                    if stage == TaskStage::Running {
                        self.copy_task_activity(ui);
                    }
                    if matches!(stage, TaskStage::NeedsAttention | TaskStage::Finished) {
                        self.copy_task_results(ui);
                    }
                    self.copy_task_sources(ui);
                });
        });
    }

    fn task_destination_button(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        parent: Option<&eframe::Frame>,
    ) {
        let response = ui.button(label);
        if response.clicked() {
            let dialog = rfd::FileDialog::new();
            let dialog = if let Some(parent) = parent {
                dialog.set_parent(parent)
            } else {
                dialog
            };
            if let Some(target) = dialog.pick_folder() {
                self.queue_edited();
                self.error = None;
                self.status.clear();
                self.stopped = false;
                self.dests = vec![target];
            } else {
                // Escape and Cancel should return to the control that opened the dialog.
                response.request_focus();
            }
        }
    }

    fn copy_task_sources(&mut self, ui: &mut egui::Ui) {
        if self.files.is_empty() {
            ui.label("No sources were supplied.");
            return;
        }
        if disclosure(ui, "Sources", &mut self.task_sources_open) {
            for path in self.files.iter().take(100) {
                ui.label(path.display().to_string());
            }
            if self.files.len() > 100 {
                ui.label(format!("{} more selected items", self.files.len() - 100));
            }
        }
    }

    fn copy_task_activity(&mut self, ui: &mut egui::Ui) {
        ui.strong(&self.status);
        if let Some(total) = self.total {
            ui.label(format!("{total} file transfers in this run"));
        }
        if let Some(row) = self.active_rows.values().next() {
            if let Some(path) = &row.source {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                ui.label(name).on_hover_text(path.display().to_string());
            }
            if let Some((bytes, total)) = row.progress.filter(|(_, total)| *total > 0) {
                let fraction = (bytes as f64 / total as f64).clamp(0.0, 1.0) as f32;
                let moving = self
                    .run
                    .as_ref()
                    .is_some_and(|r| !r.paused && !r.stop_requested);
                progress_style::paint(ui, fraction, &row.state, moving);
            } else {
                ui.label(&row.state);
            }
        }
        if self.active_rows.is_empty()
            || !disclosure(ui, "Current Transfer", &mut self.task_current_open)
        {
            return;
        }
        let mut skip = None;
        for (id, row) in &self.active_rows {
            ui.push_id(id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(path) = &row.source {
                        ui.label(path.display().to_string());
                    }
                    ui.label(&row.state);
                    if row.skip_pending {
                        ui.label("Skip requested");
                    } else if self.retrying.is_none()
                        && self
                            .run
                            .as_ref()
                            .is_some_and(|run| !run.stop_requested && !run.preview)
                        && ui.button("Skip This File").clicked()
                    {
                        skip = Some(*id);
                    }
                });
            });
        }
        if let Some(id) = skip {
            self.skip_one(id);
        }
    }

    fn copy_task_results(&mut self, ui: &mut egui::Ui) {
        let issues = self.attention_count();
        ui.strong(if issues == 0 && (self.error.is_some() || self.stopped) {
            "Transfer did not finish".to_owned()
        } else if issues == 0 {
            "No items need attention".to_owned()
        } else {
            format!("{issues} items need attention")
        });
        if disclosure(ui, "Results", &mut self.task_results_open) {
            for (_, row) in self.matching_results().take(50) {
                ui.group(|ui| {
                    ui.strong(&row.state);
                    if let Some(source) = &row.source {
                        ui.label(source.display().to_string());
                    }
                    if let Some(target) = &row.target {
                        ui.label(target.display().to_string());
                    }
                    if let Some(detail) = &row.detail {
                        ui.label(detail);
                    }
                });
            }
            let more = (self.rows.len() + self.omitted_rows).saturating_sub(50);
            if more > 0 {
                ui.label(format!("{more} additional result rows not shown"));
            }
        }
    }
}

pub(super) fn copy_task_args(
    args: &[std::ffi::OsString],
) -> std::io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let bad = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Use --copy-task [--destination EXISTING_FOLDER] -- SOURCE [SOURCE ...]",
        )
    };
    let Some(split) = args.iter().position(|a| a == "--") else {
        return Err(bad());
    };
    let destinations = match &args[..split] {
        [] => vec![],
        [flag, value] if flag == "--destination" => {
            let path = PathBuf::from(value);
            copycrate::queue::check_user_path(&path)?;
            if !path.is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Destination must be an existing directory",
                ));
            }
            vec![path]
        }
        _ => return Err(bad()),
    };
    let files = review_sources(&args[split + 1..])?;
    Ok((files, destinations))
}
