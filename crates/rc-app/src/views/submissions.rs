//! M3 · 增量提交审阅收件箱、材料库（ZIP 只读快照 / 文件夹增量刷新）与内置提示词库（设计.md §6、§8）。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::theme::{self, Palette};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use rc_core::materials::{
    import_zip_material, link_folder_material, refresh_material, stale_sources_for_material,
    RefreshReport,
};
use rc_core::prompts::{build_prompt, PromptContext, PromptTemplate, TEMPLATE_VERSION};
use rc_core::submission::{
    apply_submission, list_merged_bundles, list_rejected_reports, reject_submission,
    rollback_submission, scan_submissions, OpResolution, OpStatus, SubmissionReview,
};
use rc_core::{Db, MaterialKind, Store};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum InboxTab {
    #[default]
    Submissions,
    Materials,
    Prompts,
}

#[derive(Default)]
pub struct SubmissionsState {
    pub tab: InboxTab,
    pending: Vec<SubmissionReview>,
    selected_sub: Option<String>,
    /// `(submission_id, op_index) -> OpResolution`
    resolutions: BTreeMap<(String, usize), OpResolution>,
    reject_reason: String,
    scanned_once: bool,
    // 材料导入与刷新
    material_path_input: String,
    last_refresh: Option<RefreshReport>,
    // 提示词库
    selected_template: usize,
    prompt_extra_note: String,
    prompt_changed_files: Vec<String>,
    prompt_preview: String,
    notice: Option<String>,
}

impl SubmissionsState {
    pub fn trigger_prompt(
        &mut self,
        template: PromptTemplate,
        store: &Store,
        db: &Db,
        ctx: PromptContext,
    ) -> String {
        self.selected_template = PromptTemplate::ALL
            .iter()
            .position(|t| *t == template)
            .unwrap_or(0);
        let text = build_prompt(template, store.root(), db, &ctx);
        self.prompt_preview = text.clone();
        self.notice = Some(format!(
            "已生成「{}」提示词（模板 {} {}）并复制到剪贴板。",
            template.title(),
            template.id(),
            TEMPLATE_VERSION
        ));
        text
    }

    pub fn rescan(&mut self, store: &Store, db: &Db, space_db: &Db) -> Result<(), String> {
        let out = scan_submissions(store, db, Some(space_db)).map_err(|e| e.to_string())?;
        self.pending = out.pending;
        self.scanned_once = true;
        if self
            .selected_sub
            .as_ref()
            .is_none_or(|id| !self.pending.iter().any(|p| p.submission.submission_id == *id))
        {
            self.selected_sub = self
                .pending
                .first()
                .map(|p| p.submission.submission_id.clone());
        }
        let mut notes = Vec::new();
        if !out.duplicates_skipped.is_empty() {
            notes.push(format!(
                "已自动去重跳过 {} 份重复提交（{}）",
                out.duplicates_skipped.len(),
                out.duplicates_skipped.join("、")
            ));
        }
        if !out.newly_rejected.is_empty() {
            notes.push(format!(
                "已自动拦截 {} 份不合规提交并归入 rejected/",
                out.newly_rejected.len()
            ));
        }
        if !notes.is_empty() {
            self.notice = Some(notes.join("；"));
        }
        Ok(())
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        space_db: &Db,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        if !self.scanned_once {
            let _ = self.rescan(store, db, space_db);
        }

        // 顶部子标签
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            for (t, lbl) in [
                (
                    InboxTab::Submissions,
                    format!("提交审阅 ({})", self.pending.len()),
                ),
                (
                    InboxTab::Materials,
                    format!("材料库 ({})", db.materials.len()),
                ),
                (InboxTab::Prompts, "整理提示词库 (8)".into()),
            ] {
                if ui.selectable_label(self.tab == t, lbl).clicked() {
                    self.tab = t;
                }
            }
            ui.separator();
            if ui.small_button("扫描 submissions/").clicked() {
                self.rescan(store, db, space_db)?;
                if self.notice.is_none() {
                    self.notice = Some(format!(
                        "扫描完成：当前待审提交 {} 条。",
                        self.pending.len()
                    ));
                }
            }
            Ok(())
        })
        .inner?;

        if let Some(msg) = &self.notice {
            ui.add_space(4.0);
            warn_box(ui, msg);
        }
        ui.add_space(6.0);

        match self.tab {
            InboxTab::Submissions => {
                self.show_submissions_tab(ui, store, db, space_db, &palette, &mut jump)?;
            }
            InboxTab::Materials => {
                self.show_materials_tab(ui, store, db, &palette, &mut jump)?;
            }
            InboxTab::Prompts => {
                self.show_prompts_tab(ui, store, db, &palette);
            }
        }

        Ok(jump)
    }

    fn show_submissions_tab(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        space_db: &Db,
        palette: &Palette,
        jump: &mut Option<JumpTarget>,
    ) -> Result<(), String> {
        let merged = list_merged_bundles(store);
        let rejected = list_rejected_reports(store);
        let mut do_apply: Option<(SubmissionReview, Vec<OpResolution>)> = None;
        let mut do_reject: Option<(SubmissionReview, String)> = None;
        let mut do_rollback: Option<String> = None;

        ui.columns(2, |cols| {
            // 左栏：待审 + 已合并（支持整批撤回）+ 已拒绝报告
            let left = &mut cols[0];
            egui::ScrollArea::vertical()
                .id_salt("sub_left_scroll")
                .auto_shrink([false, false])
                .show(left, |ui| {
                    ui.strong(format!("待审提交 ({})", self.pending.len()));
                    if self.pending.is_empty() {
                        ui.weak("submissions/ 目录下暂无待审提交。可点击上方「整理提示词库」复制给 Codex，或放入提交 JSON 后点击「扫描」。");
                    }
                    for rev in &self.pending {
                        let sid = &rev.submission.submission_id;
                        let sel = self.selected_sub.as_deref() == Some(sid.as_str());
                        let conflicts = rev.conflict_count();
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if conflicts > 0 {
                                    palette.warn
                                } else if sel {
                                    palette.flow
                                } else {
                                    palette.line
                                },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(sel, RichText::new(sid).strong())
                                        .clicked()
                                    {
                                        self.selected_sub = Some(sid.clone());
                                    }
                                    badge(
                                        ui,
                                        &format!("{} 项", rev.ops.len()),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                    if conflicts > 0 {
                                        badge(
                                            ui,
                                            &format!("冲突 {conflicts}"),
                                            palette.warn,
                                            palette.warn_bg,
                                        );
                                    }
                                });
                                if let Some(tid) = &rev.submission.template_id {
                                    ui.weak(format!(
                                        "模板：{} {}",
                                        tid,
                                        rev.submission
                                            .template_version
                                            .as_deref()
                                            .unwrap_or("")
                                    ));
                                }
                            });
                        ui.add_space(5.0);
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.strong(format!("已合并记录 ({}) · 支持整批撤回", merged.len()));
                    if merged.is_empty() {
                        ui.weak("暂无已合并的提交。");
                    }
                    for b in &merged {
                        Frame::new()
                            .fill(palette.panel)
                            .stroke(Stroke::new(1.0, palette.line))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, "已合并", palette.ok, palette.flow_bg);
                                    ui.strong(&b.submission_id);
                                    ui.small(format!("改动 {} 项", b.entities.len()));
                                    if ui.small_button("整批撤回").clicked() {
                                        do_rollback = Some(b.submission_id.clone());
                                    }
                                });
                            });
                        ui.add_space(4.0);
                    }

                    if !rejected.is_empty() {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.strong(format!("已拒绝提交 ({})", rejected.len()));
                        for r in &rejected {
                            Frame::new()
                                .fill(palette.warn_bg)
                                .stroke(Stroke::new(1.0, palette.warn))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(8)
                                .show(ui, |ui| {
                                    ui.strong(&r.submission_id);
                                    for err in &r.errors {
                                        ui.small(format!("· {err}"));
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    }
                });

            // 右栏：选中提交的逐项 Diff 与冲突裁决
            let right = &mut cols[1];
            let selected = self
                .selected_sub
                .as_ref()
                .and_then(|sid| {
                    self.pending
                        .iter()
                        .find(|p| p.submission.submission_id == *sid)
                })
                .cloned();
            let Some(rev) = selected else {
                right.weak("选择左侧一条待审提交以查看逐项 diff 与冲突裁决。");
                return;
            };

            let sid = rev.submission.submission_id.clone();
            right.horizontal_wrapped(|ui| {
                ui.label(
                    theme::text(format!("审阅提交：{sid}"), theme::TITLE).strong(),
                );
                ui.weak(format!("hash {}", rev.content_hash));
            });
            right.add_space(4.0);

            // 批量操作栏
            right.horizontal_wrapped(|ui| {
                if ui.button("按当前裁决合并").clicked() {
                    let res: Vec<OpResolution> = rev
                        .ops
                        .iter()
                        .map(|o| {
                            self.resolutions
                                .get(&(sid.clone(), o.index))
                                .copied()
                                .unwrap_or(if o.status == OpStatus::Conflict { OpResolution::MarkConflict } else { OpResolution::Accept })
                        })
                        .collect();
                    do_apply = Some((rev.clone(), res));
                }
                if ui.small_button("全部接受新值").clicked() {
                    let res = vec![OpResolution::TakeIncoming; rev.ops.len()];
                    do_apply = Some((rev.clone(), res));
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.reject_reason)
                        .hint_text("拒绝原因（可选）")
                        .desired_width(140.0),
                );
                if ui.small_button("拒绝整批").clicked() {
                    let reason = if self.reject_reason.trim().is_empty() {
                        "研究者人工拒绝".into()
                    } else {
                        self.reject_reason.trim().to_owned()
                    };
                    do_reject = Some((rev.clone(), reason));
                }
            });
            right.add_space(6.0);

            egui::ScrollArea::vertical()
                .id_salt("sub_right_diff")
                .auto_shrink([false, false])
                .show(right, |ui| {
                    for op in &rev.ops {
                        let key = (sid.clone(), op.index);
                        let cur_res = self
                            .resolutions
                            .entry(key)
                            .or_insert(if op.status == OpStatus::Conflict {
                                OpResolution::MarkConflict
                            } else {
                                OpResolution::Accept
                            });
                        let is_conflict = op.status == OpStatus::Conflict;
                        Frame::new()
                            .fill(if is_conflict {
                                palette.warn_bg
                            } else {
                                palette.panel
                            })
                            .stroke(Stroke::new(
                                if is_conflict { 1.3 } else { 1.0 },
                                if is_conflict { palette.warn } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(160.0));
                                ui.horizontal_wrapped(|ui| {
                                    let (fg, bg) = match op.status {
                                        OpStatus::Create => (palette.ok, palette.flow_bg),
                                        OpStatus::Update => (palette.flow, palette.flow_bg),
                                        OpStatus::Conflict => (palette.warn, palette.warn_bg),
                                        OpStatus::NoopDuplicate => (palette.muted, palette.panel),
                                    };
                                    badge(ui, op.status.label(), fg, bg);
                                    ui.strong(&op.summary);
                                    if db.cards.contains_key(&op.target_id)
                                        && id_pill(ui, &op.target_id).clicked()
                                    {
                                        *jump = Some(JumpTarget::DomainCard(op.target_id.clone()));
                                    } else {
                                        ui.weak(&op.target_id);
                                    }
                                });

                                // 逐字段 Diff / 冲突并列展示
                                for fd in &op.field_diffs {
                                    ui.horizontal_wrapped(|ui| {
                                        if fd.is_conflict {
                                            badge(ui, "冲突", palette.warn, palette.panel);
                                        }
                                        ui.strong(&fd.key);
                                        ui.small(format!(
                                            "当前：{}  →  提议：{}",
                                            fd.current
                                                .as_ref()
                                                .map(|v| v.to_string())
                                                .unwrap_or_else(|| "null".into()),
                                            fd.incoming
                                        ));
                                    });
                                }

                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.small("裁决：");
                                    if is_conflict {
                                        for (r, lbl) in [
                                            (OpResolution::TakeIncoming, "采用提议值"),
                                            (OpResolution::KeepCurrent, "保留当前值"),
                                            (OpResolution::MarkConflict, "保留冲突待核对"),
                                            (OpResolution::Reject, "拒绝此项"),
                                        ] {
                                            ui.selectable_value(cur_res, r, lbl);
                                        }
                                    } else {
                                        for (r, lbl) in [
                                            (OpResolution::Accept, "接受"),
                                            (OpResolution::Reject, "拒绝此项"),
                                        ] {
                                            ui.selectable_value(cur_res, r, lbl);
                                        }
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
        });

        if let Some((rev, res)) = do_apply {
            let sid = rev.submission.submission_id.clone();
            let bundle = apply_submission(store, db, &rev, &res).map_err(|e| e.to_string())?;
            self.notice=None;
            self.rescan(store, db, space_db)?;
            let mut msg = if let Some(file) = bundle.deferred {
                if let Some(id) = file.strip_suffix(".json") {
                    self.selected_sub = self.pending.iter().find(|r| r.submission.submission_id==id)
                        .map(|r|r.submission.submission_id.clone()).or_else(||self.selected_sub.clone());
                }
                format!("已处理提交 {sid}。仍有冲突待人工核对，已保存在待审队列 {file}。")
            } else {
                format!("已合并提交 {sid}，已保存本次变更的撤回记录。")
            };
            if let Some(scan_notice) = self.notice.take() {
                msg.push('\n');
                msg.push_str(&scan_notice);
            }
            self.notice=Some(msg);
        } else if let Some((rev, reason)) = do_reject {
            let sid = rev.submission.submission_id.clone();
            reject_submission(store, &rev, &reason).map_err(|e| e.to_string())?;
            self.reject_reason.clear();
            self.notice = Some(format!("已拒绝提交 `{sid}` 并归档至 rejected/。"));
            self.rescan(store, db, space_db)?;
        } else if let Some(sid) = do_rollback {
            rollback_submission(store, db, &sid).map_err(|e| e.to_string())?;
            self.notice = Some(format!("已整批撤回提交 `{sid}`，受影响实体与关系已完全恢复。"));
            self.rescan(store, db, space_db)?;
        }

        Ok(())
    }

    fn show_materials_tab(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        palette: &Palette,
        jump: &mut Option<JumpTarget>,
    ) -> Result<(), String> {
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            ui.label("材料路径（ZIP 文件或本地文件夹）：");
            ui.add(
                egui::TextEdit::singleline(&mut self.material_path_input)
                    .hint_text("粘贴 .zip 文件或文件夹绝对路径")
                    .desired_width(320.0),
            );
            #[cfg(target_os = "macos")]
            if ui.small_button("选择文件夹…").clicked() {
                if let Some(p) = crate::settings::pick_folder() {
                    self.material_path_input = p.display().to_string();
                }
            }
            if ui.button("导入 ZIP 只读快照").clicked() && !self.material_path_input.trim().is_empty()
            {
                let p = PathBuf::from(self.material_path_input.trim());
                let m = import_zip_material(store, db, &p).map_err(|e| e.to_string())?;
                self.notice = Some(format!(
                    "已解压 ZIP 为只读快照 `{}`（hash={}），未修改原文件。",
                    m.id, m.snapshot_hash
                ));
                self.material_path_input.clear();
            }
            if ui.button("关联文件夹（增量刷新）").clicked()
                && !self.material_path_input.trim().is_empty()
            {
                let p = PathBuf::from(self.material_path_input.trim());
                let m = link_folder_material(store, db, &p).map_err(|e| e.to_string())?;
                self.notice = Some(format!(
                    "已关联文件夹材料 `{}`（hash={}），原目录只读不改。",
                    m.id, m.snapshot_hash
                ));
                self.material_path_input.clear();
            }
            Ok(())
        })
        .inner?;

        ui.add_space(8.0);
        let mats: Vec<_> = db.materials.values().cloned().collect();
        let mut do_refresh_id: Option<String> = None;

        egui::ScrollArea::vertical()
            .id_salt("mats_list_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if mats.is_empty() {
                    ui.weak("尚未关联任何材料。支持导入 ZIP 只读快照或链接本地研究文件夹。");
                }
                for m in &mats {
                    let stale = stale_sources_for_material(db, m);
                    Frame::new()
                        .fill(if !stale.is_empty() {
                            palette.warn_bg
                        } else {
                            palette.panel
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if !stale.is_empty() {
                                palette.warn
                            } else {
                                palette.line
                            },
                        ))
                        .corner_radius(theme::CARD_RADIUS)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 20.0).max(160.0));
                            ui.horizontal_wrapped(|ui| {
                                badge(
                                    ui,
                                    match m.kind {
                                        MaterialKind::Zip => "ZIP 只读快照",
                                        MaterialKind::Folder => "文件夹链接",
                                    },
                                    palette.flow,
                                    palette.flow_bg,
                                );
                                ui.strong(&m.id);
                                ui.weak(format!("hash {}", m.snapshot_hash));
                                if ui.small_button("增量刷新").clicked() {
                                    do_refresh_id = Some(m.id.clone());
                                }
                            });
                            ui.small(format!("路径：{}", m.path));
                            if !stale.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "⚠ 来源已变更，影响 {} 个字段：",
                                        stale.len()
                                    ))
                                    .color(palette.warn),
                                );
                                for af in &stale {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.small(format!(
                                            "· {}「{}」字段 `{}`（原 hash {} → 现 {}）",
                                            af.entity_kind,
                                            af.entity_title,
                                            af.field_key,
                                            af.old_hash,
                                            af.new_hash
                                        ));
                                        if id_pill(ui, &af.entity_id).clicked() {
                                            *jump = Some(JumpTarget::DomainCard(
                                                af.entity_id.clone(),
                                            ));
                                        }
                                    });
                                }
                            }
                        });
                    ui.add_space(6.0);
                }

                if let Some(rep) = &self.last_refresh {
                    ui.separator();
                    ui.strong(format!(
                        "最近一次刷新结果（{}：{} → {}）",
                        rep.material_id, rep.old_hash, rep.new_hash
                    ));
                    ui.small(format!(
                        "新增文件 {} · 修改文件 {} · 删除文件 {} · 受影响字段 {}",
                        rep.added.len(),
                        rep.modified.len(),
                        rep.removed.len(),
                        rep.affected_fields.len()
                    ));
                    for f in &rep.added {
                        ui.small(format!("  + {f}"));
                    }
                    for f in &rep.modified {
                        ui.small(format!("  ~ {f}"));
                    }
                    for f in &rep.removed {
                        ui.small(format!("  - {f}"));
                    }
                    if rep.has_changes() || !rep.affected_fields.is_empty() {
                        if ui.button("生成增量整理提示词并复制").clicked() {
                            let mut changed = Vec::new();
                            changed.extend(rep.added.iter().map(|s| format!("[新增] {s}")));
                            changed.extend(rep.modified.iter().map(|s| format!("[修改] {s}")));
                            changed.extend(rep.removed.iter().map(|s| format!("[删除] {s}")));
                            self.prompt_changed_files = changed.clone();
                            let ctx = PromptContext {
                                page_name: "材料增量刷新".into(),
                                entity_ids: rep
                                    .affected_fields
                                    .iter()
                                    .map(|a| (a.entity_title.clone(), a.entity_id.clone()))
                                    .collect(),
                                material_paths: vec![],
                                changed_files: changed,
                                extra_note: format!(
                                    "材料 {} 哈希已由 {} 更新为 {}，请仅增量核对受影响字段。",
                                    rep.material_id, rep.old_hash, rep.new_hash
                                ),
                            };
                            let prompt = self.trigger_prompt(
                                PromptTemplate::MaterialExtract,
                                store,
                                db,
                                ctx,
                            );
                            ui.ctx().copy_text(prompt);
                            self.tab = InboxTab::Prompts;
                        }
                    }
                }
            });

        if let Some(mid) = do_refresh_id {
            let rep = refresh_material(store, db, &mid).map_err(|e| e.to_string())?;
            self.notice = Some(format!(
                "材料 `{mid}` 刷新完成：新增 {}、修改 {}、删除 {}，标出受影响字段 {} 项。",
                rep.added.len(),
                rep.modified.len(),
                rep.removed.len(),
                rep.affected_fields.len()
            ));
            self.last_refresh = Some(rep);
        }

        Ok(())
    }

    fn show_prompts_tab(&mut self, ui: &mut Ui, store: &Store, db: &Db, palette: &Palette) {
        if self.selected_template >= PromptTemplate::ALL.len() {
            self.selected_template = 0;
        }
        let tpl = PromptTemplate::ALL[self.selected_template];

        ui.horizontal_wrapped(|ui| {
            ui.strong("选择内置场景模板：");
            for (idx, t) in PromptTemplate::ALL.iter().enumerate() {
                if ui
                    .selectable_label(self.selected_template == idx, t.title())
                    .clicked()
                {
                    self.selected_template = idx;
                    self.prompt_preview.clear();
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("补充说明：");
            ui.add(
                egui::TextEdit::singleline(&mut self.prompt_extra_note)
                    .hint_text("可选：指定目标论文、切片口径或需要关注的算子函数")
                    .desired_width(360.0),
            );
            if ui.button("生成并复制整理提示词").clicked() {
                let ctx = PromptContext {
                    page_name: "整理提示词库".into(),
                    entity_ids: collect_key_entity_ids(db),
                    material_paths: vec![],
                    changed_files: self.prompt_changed_files.clone(),
                    extra_note: self.prompt_extra_note.clone(),
                };
                let text = self.trigger_prompt(tpl, store, db, ctx);
                ui.ctx().copy_text(text);
            }
        });
        ui.add_space(6.0);

        if self.prompt_preview.is_empty() {
            let ctx = PromptContext {
                page_name: "整理提示词库".into(),
                entity_ids: collect_key_entity_ids(db),
                material_paths: vec![],
                changed_files: self.prompt_changed_files.clone(),
                extra_note: self.prompt_extra_note.clone(),
            };
            self.prompt_preview = build_prompt(tpl, store.root(), db, &ctx);
        }

        Frame::new()
            .fill(palette.bg)
            .stroke(Stroke::new(1.0, palette.line))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(10)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt("prompt_preview_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&self.prompt_preview)
                                .monospace()
                                .size(theme::SMALL)
                                .color(palette.ink),
                        );
                    });
            });
    }
}

pub fn collect_key_entity_ids(db: &Db) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for b in db.baselines.values().take(3) {
        out.push((format!("基线 {}", b.name), b.id.clone()));
    }
    for h in db.hypotheses.values().take(3) {
        out.push((format!("假设 H{}", h.seq), h.id.clone()));
    }
    for e in db.experiments.values().take(2) {
        out.push((format!("实验 E{}", e.seq), e.id.clone()));
    }
    for s in db.slices.values().take(2) {
        out.push((format!("切片 {}", s.name), s.id.clone()));
    }
    out
}
