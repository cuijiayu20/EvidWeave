//! Space operations share a single job queue and status across both settings tabs.
use super::*;
use crate::theme::{self, text, Palette};
use egui::{vec2, Align, Layout, TextEdit, Ui};

fn action(ui: &mut Ui, title: &str, detail: &str, label: &str, primary: bool) -> bool {
    ui.add_space(10.);
    let compact = ui.available_width() < 380.;
    let mut clicked = false;
    ui.horizontal_top(|ui| {
        let w = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(if compact { w } else { w - 138. });
            ui.label(text(title, 15.).strong());
            ui.weak(detail);
        });
        if !compact {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                clicked = if primary {
                    theme::primary_button(ui, label).clicked()
                } else {
                    ui.button(label).clicked()
                };
            });
        }
    });
    if compact {
        clicked = if primary {
            theme::primary_button(ui, label).clicked()
        } else {
            ui.button(label).clicked()
        };
    }
    ui.add_space(10.);
    clicked
}

impl BackupPage {
    pub(crate) fn controls(
        &mut self,
        ui: &mut Ui,
        space: &Path,
        info: Option<&rc_core::Space>,
        remote: bool,
    ) -> Option<PathBuf> {
        self.receive();
        if let Some(s) = info {
            ui.label(
                text(format!("{}  ·  {} 个项目", s.name, s.projects.len()), 14.)
                    .color(Palette::from_ui(ui).muted),
            );
        }
        if !self.note.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if self.busy.is_some() {
                    ui.spinner();
                }
                ui.label(&self.note);
            });
            if let Some(path) = &self.output {
                ui.add(
                    egui::Label::new(path.display().to_string())
                        .wrap()
                        .selectable(true),
                );
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                if ui
                    .link(if cfg!(target_os = "macos") {
                        "在访达中显示"
                    } else {
                        "在文件资源管理器中显示"
                    })
                    .clicked()
                {
                    if let Err(e) = settings::reveal_in_file_manager(path) {
                        self.note = e;
                    }
                }
            }
            if let Some(path) = &self.restored {
                if ui.button("打开已恢复的空间").clicked() {
                    return Some(path.clone());
                }
            }
        }
        ui.add_enabled_ui(self.busy.is_none(), |ui| {
            ui.set_width(ui.available_width());
            if remote {
                self.remote(ui, space);
            } else {
                self.local(ui, space);
            }
        });
        None
    }
    fn local(&mut self, ui: &mut Ui, space: &Path) {
        if action(
            ui,
            "备份整个空间",
            "包含所有项目的卡片、关系、画布、历史和托管资料。导出后自动校验。",
            "导出备份…",
            true,
        ) {
            if let Some(parent) = settings::pick_folder() {
                let root = space.to_owned();
                self.launch(ui.ctx(), "正在打包并校验备份…", move || {
                    Ok(Completed::Saved(archive::export_local(&root, &parent)?))
                });
            }
        }
        ui.separator();
        if action(
            ui,
            "从备份恢复",
            "选择 .tar.gz 文件和存放位置。恢复为独立空间，原空间保持不变。",
            "选择备份…",
            false,
        ) {
            if let Some(file) = settings::pick_file("选择研脉空间备份（.tar.gz），再选择恢复位置")
            {
                if let Some(parent) = settings::pick_folder() {
                    self.launch(
                        ui.ctx(),
                        "正在校验并恢复到新空间…",
                        move || {
                            Ok(Completed::Restored(archive::restore(
                                &file, &parent, "空间",
                            )?))
                        },
                    );
                }
            }
        }
        ui.separator();
        if action(
            ui,
            "实验数据",
            "导出实验清单、评测明细和错误明细三张表，可用 Excel 或 WPS 打开。",
            "导出 CSV…",
            false,
        ) {
            if let Some(parent) = settings::pick_folder() {
                let root = space.to_owned();
                self.launch(ui.ctx(), "正在导出表格…", move || {
                    let (path, n, m) = tables::export(&root, &parent)?;
                    Ok(Completed::Tables(path, n, m))
                });
            }
        }
        ui.separator();
        ui.weak("外链材料、代码仓库、原始运行目录和模型权重需另行保存。");
    }
    fn remote(&mut self, ui: &mut Ui, space: &Path) {
        ui.add_space(5.);
        let mut changed = false;
        let w = (ui.available_width() - 94.).max(80.);
        egui::Grid::new("backup-connection")
            .num_columns(2)
            .spacing(vec2(12., 10.))
            .show(ui, |ui| {
                ui.label("备份目录");
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut self.config.address)
                            .hint_text("https://nas.example/dav/backup/")
                            .desired_width(w),
                    )
                    .changed();
                ui.end_row();
                ui.label("账号");
                changed |= ui
                    .add(TextEdit::singleline(&mut self.config.username).desired_width(w))
                    .changed();
                ui.end_row();
                ui.label("密码");
                ui.add(
                    TextEdit::singleline(&mut self.password)
                        .password(true)
                        .hint_text("仅在本次使用期间保留")
                        .desired_width(w),
                );
                ui.end_row();
            });
        if changed {
            self.names.clear();
            self.selected = None;
            self.password.clear();
            if self.restored.is_none() && self.output.is_none() {
                self.note.clear();
            }
        }
        ui.weak("填写服务器上已有目录的 HTTPS 地址。");
        ui.add_space(8.);
        ui.separator();
        if action(
            ui,
            "备份到服务器",
            "打包当前空间并上传。外链文件、代码和模型权重需另行保存。",
            "立即备份",
            true,
        ) {
            let root = space.to_owned();
            self.start(
                ui.ctx(),
                "正在打包并上传当前空间…",
                move |server| {
                    let file = tempfile::NamedTempFile::new()?;
                    let space_name = archive::pack(&root, file.path())?;
                    let name = dav::filename(&space_name);
                    server.upload(&name, file.path())?;
                    Ok(Completed::Uploaded(name))
                },
            );
        }
        ui.separator();
        if action(
            ui,
            "从服务器恢复",
            "连接后选择一个备份，恢复到独立的新空间。",
            "列出备份",
            false,
        ) {
            self.start(ui.ctx(), "正在读取远端备份列表…", |server| {
                Ok(Completed::Listed(server.list()?))
            });
        }
        if !self.names.is_empty() {
            egui::ComboBox::from_id_salt("remote-backups")
                .width(ui.available_width())
                .selected_text(
                    self.selected
                        .as_ref()
                        .map(|s| dav::display_name(s))
                        .unwrap_or_else(|| "选择备份".into()),
                )
                .show_ui(ui, |ui| {
                    for name in &self.names {
                        ui.selectable_value(
                            &mut self.selected,
                            Some(name.clone()),
                            dav::display_name(name),
                        )
                        .on_hover_text(name);
                    }
                });
            if ui
                .add_enabled(
                    self.selected.is_some(),
                    egui::Button::new("选择保存位置并恢复…"),
                )
                .clicked()
            {
                if let (Some(name), Some(parent)) = (self.selected.clone(), settings::pick_folder())
                {
                    self.start(
                        ui.ctx(),
                        "正在下载、校验并恢复备份…",
                        move |server| {
                            let file = tempfile::NamedTempFile::new()?;
                            server.download(&name, file.path())?;
                            let path = archive::restore(file.path(), &parent, "空间")?;
                            Ok(Completed::Restored(path))
                        },
                    );
                }
            }
        }
    }
}
