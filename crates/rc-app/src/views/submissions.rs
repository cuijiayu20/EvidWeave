//! M3 · 增量提交审阅收件箱、材料库（ZIP 只读快照 / 文件夹增量刷新）（设计.md §6、§8）。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::theme::{self, Palette};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use rc_core::materials::{
    import_zip_material, link_folder_material, refresh_material, stale_sources_for_material,
    RefreshReport,
};
use rc_core::submission::{
    apply_submission, list_merged_bundles, list_rejected_reports, reject_submission,
    rollback_submission, scan_submissions, OpResolution, OpStatus, SubmissionReview,
};
use rc_core::{Db, MaterialKind, Store};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone)]
struct PlanChangeSummary {
    id: String,
    action: String,
    parent: Option<String>,
}

#[derive(Clone)]
struct PlanCardSummary {
    id: String,
    title: String,
    kind: String,
    parents: Vec<String>,
    children: Vec<String>,
    inputs: Vec<String>,
    doc: rc_core::studio::Document,
}

#[derive(Clone)]
struct PlanPreview {
    raw: String,
    hash: String,
    next_revision: String,
    changes: Vec<PlanChangeSummary>,
    cards: Vec<PlanCardSummary>,
    touches_overview: bool,
    connection_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum InboxTab {
    #[default]
    Submissions,
    Materials,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum ReviewSelection {
    #[default]
    Submission,
    Plan,
    ExtResult,
    ExtDef,
}

#[derive(Default)]
pub struct SubmissionsState {
    pub tab: InboxTab,
    pending: Vec<SubmissionReview>,
    selected_sub: Option<String>,
    selected_kind: ReviewSelection,
    /// `(submission_id, op_index) -> OpResolution`
    resolutions: BTreeMap<(String, usize), OpResolution>,
    reject_reason: String,
    scanned_once: bool,
    // CLI 计划、外部功能卡定义与结果审阅
    plan_input_open: bool,
    plan_input: String,
    plan_preview: Option<PlanPreview>,
    ext_def_preview: Option<rc_core::studio::external::ExternalDefinition>,
    ext_result_preview: Option<rc_core::studio::external::ExternalResult>,
    plan_error: Option<String>,
    last_applied_hash: Option<String>,
    // 材料导入、刷新与外部运行同步任务
    material_path_input: String,
    remote_runs_source: String,
    last_refresh: Option<RefreshReport>,
    notice: Option<String>,
}

fn short_hash(raw: &str) -> String {
    let hex = blake3::hash(raw.as_bytes()).to_hex().to_string();
    hex.chars().take(12).collect()
}

fn sanitize_filename(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "pasted_submission".into()
    } else {
        clean
    }
}

fn build_plan_preview(raw: &str, out: &serde_json::Value) -> PlanPreview {
    let changes: Vec<PlanChangeSummary> = out["changes"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|v| PlanChangeSummary {
                    id: v["id"].as_str().unwrap_or("").to_owned(),
                    action: v["action"].as_str().unwrap_or("修改").to_owned(),
                    parent: v["parent"].as_str().map(str::to_owned),
                })
                .collect()
        })
        .unwrap_or_default();
    let cards: Vec<PlanCardSummary> = out["cards"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|v| {
                    let refs = |key: &str| {
                        v[key]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|s| s.as_str().map(str::to_owned))
                            .collect()
                    };
                    PlanCardSummary {
                        id: v["id"].as_str().unwrap_or("").to_owned(),
                        title: v["title"].as_str().unwrap_or("").to_owned(),
                        kind: v["type"].as_str().unwrap_or("卡片").to_owned(),
                        parents: refs("parents"),
                        children: refs("children"),
                        inputs: refs("inputs"),
                        doc: serde_json::from_value(v["doc"].clone()).unwrap_or_default(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let touches_overview = changes.iter().any(|c| c.id == "overview");
    let connection_count = out["canvas"]["connections"]
        .as_object()
        .map(|m| {
            m.values()
                .filter_map(|v| v.as_array().map(|a| a.len()))
                .sum()
        })
        .unwrap_or(0);
    PlanPreview {
        raw: raw.to_owned(),
        hash: short_hash(raw),
        next_revision: out["revision"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(12)
            .collect(),
        changes,
        cards,
        touches_overview,
        connection_count,
    }
}

/// Compare values, including edits that do not change the number of blocks or fields.
fn show_document_changes(
    ui: &mut Ui,
    before: Option<&rc_core::studio::Document>,
    after: &rc_core::studio::Document,
) {
    use rc_core::studio::Content;
    let empty = rc_core::studio::Document::default();
    let before = before.unwrap_or(&empty);
    let p = Palette::from_ui(ui);
    let describe = |block: &Content| match block {
        Content::Paragraph(s)
        | Content::Heading(s)
        | Content::Formula(s)
        | Content::Picture(s)
        | Content::Mention(s) => s.clone(),
        Content::Table(rows) => rows
            .iter()
            .map(|r| r.join(" | "))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let mut keys = std::collections::BTreeSet::new();
    for (key, _) in before.properties.iter().chain(&after.properties) {
        if !keys.insert(key) {
            continue;
        }
        let values = |doc: &rc_core::studio::Document| {
            doc.properties
                .iter()
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let (old, new) = (values(before), values(after));
        if old != new {
            ui.label(format!(
                "{key}    {} → {}",
                if old.is_empty() { "未提供" } else { &old },
                if new.is_empty() { "未提供" } else { &new }
            ));
        }
    }
    for n in 0..before.blocks.len().max(after.blocks.len()) {
        let (old, new) = (before.blocks.get(n), after.blocks.get(n));
        if old == new {
            continue;
        }
        if let Some(b) = old {
            ui.colored_label(p.warn, format!("− {}", describe(b)));
        }
        if let Some(b) = new {
            ui.colored_label(p.ok, format!("+ {}", describe(b)));
        }
    }
}

impl SubmissionsState {
    pub fn open_paste_box(&mut self) {
        self.tab = InboxTab::Submissions;
        self.plan_input_open = true;
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
            + usize::from(self.plan_preview.is_some())
            + usize::from(self.ext_def_preview.is_some())
            + usize::from(self.ext_result_preview.is_some())
    }

    /// Unified review ingestion for pasted or dropped JSON payloads:
    /// - `submission_id + operations` -> routed to existing `submissions/` review queue
    /// - `revision + steps` -> validated dry-run via `rc_core::studio::plan::execute_ai(..., false)`
    /// - `request_id + card_id + input_digest` -> validated external function card result preview
    /// - `definition_id + version + inputs + views` -> validated external function card definition preview
    pub fn ingest_json(
        &mut self,
        store: &Store,
        db: &mut Db,
        space_db: &Db,
        raw: &str,
    ) -> Result<String, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("请输入或拖入非空的 JSON 内容".into());
        }
        let parsed: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| format!("JSON 格式无效：{e}"))?;
        let obj = parsed
            .as_object()
            .ok_or_else(|| "顶层必须为 JSON 对象".to_owned())?;
        if obj.contains_key("submission_id") && obj.contains_key("operations") {
            let sid = obj["submission_id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "提议缺少有效的 submission_id".to_owned())?;
            let sub_dir = store.root().join("submissions");
            std::fs::create_dir_all(&sub_dir)
                .map_err(|e| format!("创建 submissions 目录失败：{e}"))?;
            let file_name = format!("{}.json", sanitize_filename(sid));
            let target = sub_dir.join(&file_name);
            if target.exists() {
                if let Ok(existing) = std::fs::read_to_string(&target) {
                    if existing.trim() == trimmed {
                        self.rescan(store, db, space_db)?;
                        self.selected_kind = ReviewSelection::Submission;
                        self.selected_sub = Some(sid.to_owned());
                        self.tab = InboxTab::Submissions;
                        return Ok(format!("提议 `{sid}` 已在待审队列中，未重复写入。"));
                    }
                }
                return Err(
                    "同名提议已存在且内容不同，请核对原提议或使用新的 submission_id".into(),
                );
            }
            let tmp = sub_dir.join(format!(".{file_name}.tmp"));
            std::fs::write(&tmp, trimmed).map_err(|e| format!("写入临时提议失败：{e}"))?;
            std::fs::rename(&tmp, &target).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("保存提议失败：{e}")
            })?;
            self.plan_error = None;
            self.rescan(store, db, space_db)?;
            self.selected_kind = ReviewSelection::Submission;
            self.selected_sub = Some(sid.to_owned());
            self.tab = InboxTab::Submissions;
            let msg = format!("已导入提议 `{sid}` 到待审队列，请核对后裁决。");
            self.notice = Some(msg.clone());
            return Ok(msg);
        }
        if obj.contains_key("revision") && obj.contains_key("steps") {
            let hash = short_hash(trimmed);
            if self.last_applied_hash.as_deref() == Some(hash.as_str()) {
                return Err("这份计划刚刚已经应用过，已阻止重复写入。".into());
            }
            let out = rc_core::studio::plan::execute_ai(store, db, space_db, trimmed, false)?;
            if self.plan_preview.as_ref().is_some_and(|p| p.raw != trimmed) {
                return Err("请先采纳或拒绝上一份待审计划，再导入下一份".into());
            }
            let preview = build_plan_preview(trimmed, &out);
            let step_count = preview.changes.len();
            self.plan_preview = Some(preview);
            self.plan_error = None;
            self.selected_kind = ReviewSelection::Plan;
            self.tab = InboxTab::Submissions;
            let msg = format!("计划校验通过（共 {step_count} 步），请在右侧核对差异后确认应用。");
            self.notice = Some(msg.clone());
            return Ok(msg);
        }
        if obj.contains_key("request_id")
            && obj.contains_key("card_id")
            && obj.contains_key("input_digest")
        {
            let result: rc_core::studio::external::ExternalResult =
                serde_json::from_str(trimmed)
                    .map_err(|e| format!("外部功能卡结果格式错误：{e}"))?;
            let st = &db
                .project
                .as_ref()
                .ok_or_else(|| "请先打开项目".to_owned())?
                .studio;
            rc_core::studio::external::validate_result(db, st, &result.card_id, &result)?;
            if self
                .ext_result_preview
                .as_ref()
                .is_some_and(|pending| pending != &result)
            {
                return Err("尚有未处理的外部结果，请先核对后再导入下一份".into());
            }
            let cid = result.card_id.clone();
            self.ext_result_preview = Some(result);
            self.plan_error = None;
            self.selected_kind = ReviewSelection::ExtResult;
            self.tab = InboxTab::Submissions;
            let msg = format!("外部功能卡 `{cid}` 的派生结果校验通过，请核对后决定是否采纳。");
            self.notice = Some(msg.clone());
            return Ok(msg);
        }
        if obj.contains_key("definition_id")
            && obj.contains_key("inputs")
            && obj.contains_key("views")
        {
            let def: rc_core::studio::external::ExternalDefinition = serde_json::from_str(trimmed)
                .map_err(|e| format!("外部功能卡定义格式错误：{e}"))?;
            def.validate()?;
            if self
                .ext_def_preview
                .as_ref()
                .is_some_and(|pending| pending != &def)
            {
                return Err("尚有未处理的功能卡定义，请先核对后再导入下一份".into());
            }
            let name = def.name.clone();
            self.ext_def_preview = Some(def);
            self.plan_error = None;
            self.selected_kind = ReviewSelection::ExtDef;
            self.tab = InboxTab::Submissions;
            let msg = format!("外部功能卡定义「{name}」校验通过，请确认启用。");
            self.notice = Some(msg.clone());
            return Ok(msg);
        }
        Err("无法识别该 JSON：支持 CLI 计划（revision+steps）、提议（submission_id+operations）、外部功能卡定义（definition_id+inputs+views）或外部计算结果（request_id+card_id+input_digest）。".into())
    }

    pub fn rescan(&mut self, store: &Store, db: &Db, space_db: &Db) -> Result<(), String> {
        let out = scan_submissions(store, db, Some(space_db)).map_err(|e| e.to_string())?;
        self.pending = out.pending;
        self.scanned_once = true;
        if self.selected_sub.as_ref().is_none_or(|id| {
            !self
                .pending
                .iter()
                .any(|p| p.submission.submission_id == *id)
        }) {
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
                "已将 {} 份格式有误的提议归入拒绝记录",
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
        clipboard: &mut crate::clipboard::Clipboard,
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
                    format!("提交与计划审阅 ({})", self.pending_count()),
                ),
                (
                    InboxTab::Materials,
                    format!("材料与运行同步 ({})", db.materials.len()),
                ),
            ] {
                if ui.selectable_label(self.tab == t, lbl).clicked() {
                    self.tab = t;
                }
            }
            ui.separator();
            if ui.small_button("检查新提议").clicked() {
                self.rescan(store, db, space_db)?;
                if self.notice.is_none() {
                    self.notice = Some(format!(
                        "扫描完成：当前待审提交 {} 条。",
                        self.pending.len()
                    ));
                }
            }
            if ui
                .selectable_label(self.plan_input_open, "粘贴计划 / 提议 JSON")
                .clicked()
            {
                self.plan_input_open = !self.plan_input_open;
                self.tab = InboxTab::Submissions;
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
                self.show_materials_tab(ui, store, db, &palette, &mut jump, clipboard)?;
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
        let mut do_preview_plan = false;
        let mut do_apply_plan = false;
        let mut do_reject_plan = false;
        let mut do_apply_ext_result = false;
        let mut do_reject_ext_result = false;
        let mut do_apply_ext_def = false;
        let mut do_reject_ext_def = false;

        if self.plan_input_open {
            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("粘贴或拖入 JSON（计划 / 提议 / 外部功能卡定义 / 外部计算结果）");
                        ui.weak("（自动识别格式并先预览校验，确认后原子写入）");
                    });
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::multiline(&mut self.plan_input)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .code_editor()
                            .hint_text("粘贴 JSON 内容，或直接将 .json 文件拖入主窗口…"),
                    );
                    if let Some(err) = &self.plan_error {
                        ui.colored_label(palette.bad, err);
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "预览校验").clicked() {
                            do_preview_plan = true;
                        }
                        if ui.small_button("清空").clicked() {
                            self.plan_input.clear();
                            self.plan_error = None;
                        }
                        if ui.small_button("收起").clicked() {
                            self.plan_input_open = false;
                        }
                    });
                });
            ui.add_space(8.0);
        }

        if do_preview_plan {
            let raw = self.plan_input.clone();
            match self.ingest_json(store, db, space_db, &raw) {
                Ok(_) => {
                    self.plan_error = None;
                }
                Err(err) => {
                    self.plan_error = Some(err);
                }
            }
        }

        ui.columns(2, |cols| {
            // 左栏：待审计划 + 待审提议 + 已合并（支持整批撤回）+ 已拒绝报告
            let left = &mut cols[0];
            egui::ScrollArea::vertical()
                .id_salt("sub_left_scroll")
                .auto_shrink([false, false])
                .show(left, |ui| {
                    if let Some(res) = &self.ext_result_preview {
                        let sel = self.selected_kind == ReviewSelection::ExtResult;
                        ui.strong("待审外部功能卡结果 (1)");
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(format!("计算结果 · {}", res.card_id))
                                                .strong(),
                                        )
                                        .clicked()
                                    {
                                        self.selected_kind = ReviewSelection::ExtResult;
                                    }
                                    badge(ui, res.status.label(), palette.ok, palette.flow_bg);
                                    badge(
                                        ui,
                                        &format!("{} 个块", res.blocks.len()),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                });
                                ui.weak(format!(
                                    "{} v{} · 脚本 {}",
                                    res.definition_id, res.definition_version, res.script_version
                                ));
                            });
                        ui.add_space(8.0);
                        ui.separator();
                    }
                    if let Some(def) = &self.ext_def_preview {
                        let sel = self.selected_kind == ReviewSelection::ExtDef;
                        ui.strong("待审外部功能卡定义 (1)");
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(format!("定义 · {}", def.name)).strong(),
                                        )
                                        .clicked()
                                    {
                                        self.selected_kind = ReviewSelection::ExtDef;
                                    }
                                    badge(
                                        ui,
                                        &format!("v{}", def.version),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                });
                                ui.weak(format!(
                                    "{} · {}",
                                    def.definition_id, def.implementation_ref
                                ));
                            });
                        ui.add_space(8.0);
                        ui.separator();
                    }
                    if let Some(preview) = &self.plan_preview {
                        let sel = self.selected_kind == ReviewSelection::Plan;
                        ui.strong("待确认 CLI 计划 (1)");
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(format!("待审计划 · {}", preview.hash))
                                                .strong(),
                                        )
                                        .clicked()
                                    {
                                        self.selected_kind = ReviewSelection::Plan;
                                    }
                                    badge(
                                        ui,
                                        &format!("{} 步", preview.changes.len()),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                    if preview.touches_overview {
                                        badge(ui, "含总览", palette.ok, palette.flow_bg);
                                    }
                                });
                                ui.weak(format!(
                                    "涉及 {} 张卡片 · 应用后修订 {}",
                                    preview.cards.len(),
                                    preview.next_revision
                                ));
                            });
                        ui.add_space(8.0);
                        ui.separator();
                    }
                    ui.strong(format!("待审提交 ({})", self.pending.len()));
                    if self.pending.is_empty()
                        && self.plan_preview.is_none()
                        && self.ext_def_preview.is_none()
                        && self.ext_result_preview.is_none()
                    {
                        ui.weak("还没有待审项。可将提议放进项目 submissions 目录，或粘贴/拖入 CLI 计划、外部功能卡定义/结果 JSON 预览校验。");
                    }
                    for rev in &self.pending {
                        let sid = &rev.submission.submission_id;
                        let sel = self.selected_kind == ReviewSelection::Submission
                            && self.selected_sub.as_deref() == Some(sid.as_str());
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
                                        self.selected_kind = ReviewSelection::Submission;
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

            // 右栏：选中外部结果 / 外部定义 / CLI 计划 / 提议的逐项 Diff 与确认
            let right = &mut cols[1];
            if self.selected_kind == ReviewSelection::ExtResult {
                if let Some(res) = self.ext_result_preview.as_ref() {
                    let prev_summary = db
                        .project
                        .as_ref()
                        .and_then(|p| p.studio.external_instances.get(&res.card_id))
                        .and_then(|i| i.result.as_ref())
                        .map(|r| r.summary.clone());
                    right.horizontal_wrapped(|ui| {
                        ui.label(
                            theme::text(
                                format!("审阅外部功能卡派生结果 · {}", res.card_id),
                                theme::TITLE,
                            )
                            .strong(),
                        );
                        badge(ui, "派生计算 · 非正式判定", palette.flow, palette.flow_bg);
                    });
                    right.add_space(4.0);
                    right.horizontal_wrapped(|ui| {
                        if theme::primary_button(ui, "采纳结果（保留手写备注）").clicked() {
                            do_apply_ext_result = true;
                        }
                        if ui.button("拒绝并保留原结果").clicked() {
                            do_reject_ext_result = true;
                        }
                    });
                    if let Some(err) = &self.plan_error {
                        right.colored_label(palette.bad, err);
                    }
                    right.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("ext_result_right_diff")
                        .auto_shrink([false, false])
                        .show(right, |ui| {
                            ui.small(format!(
                                "定义：{} v{} · 脚本版本：{} · 输入指纹：{}",
                                res.definition_id,
                                res.definition_version,
                                res.script_version,
                                res.input_digest
                            ));
                            ui.small(format!(
                                "结果状态：{} · 块数：{} · 来源引用：{} 条",
                                res.status.label(),
                                res.blocks.len(),
                                res.evidence_refs.len()
                            ));
                            ui.separator();
                            if let Some(old) = prev_summary {
                                ui.strong("旧结果摘要");
                                ui.weak(old);
                                ui.add_space(4.0);
                            }
                            ui.strong("新结果摘要");
                            ui.label(&res.summary);
                            if let Some(reason) = &res.missing_reason {
                                ui.colored_label(palette.warn, format!("缺失说明：{reason}"));
                            }
                            if let Some(project) = &db.project {
                                let graph = rc_core::studio::Library::new(db, space_db, &project.studio);
                                if let Some(id) = super::external_result::show(ui, store, &graph, res) {
                                    *jump = Some(JumpTarget::LibraryCard(id));
                                }
                            }
                        });
                    return;
                } else {
                    self.selected_kind = ReviewSelection::Submission;
                }
            }
            if self.selected_kind == ReviewSelection::ExtDef {
                if let Some(def) = self.ext_def_preview.as_ref() {
                    right.horizontal_wrapped(|ui| {
                        ui.label(
                            theme::text(
                                format!("审阅外部功能卡定义 · {} v{}", def.name, def.version),
                                theme::TITLE,
                            )
                            .strong(),
                        );
                    });
                    right.add_space(4.0);
                    right.horizontal_wrapped(|ui| {
                        if theme::primary_button(ui, "确认启用并加入功能卡栏").clicked() {
                            do_apply_ext_def = true;
                        }
                        if ui.button("拒绝并丢弃").clicked() {
                            do_reject_ext_def = true;
                        }
                    });
                    if let Some(err) = &self.plan_error {
                        right.colored_label(palette.bad, err);
                    }
                    right.add_space(6.0);
                    right.small(format!(
                        "definition_id: {} · 实现引用: {}",
                        def.definition_id, def.implementation_ref
                    ));
                    if !def.summary.is_empty() {
                        right.label(&def.summary);
                    }
                    let slots: Vec<String> = def
                        .inputs
                        .iter()
                        .map(|s| format!("{} ({}, 至少 {})", s.label, s.kind, s.min))
                        .collect();
                    right.small(format!("输入槽：{}", slots.join("、")));
                    let views: Vec<&str> = def.views.iter().map(|v| v.label()).collect();
                    right.small(format!("允许的展示组件：{}", views.join(" · ")));
                    if let Some(ex) = &def.example {
                        right.weak(format!("示例：{ex}"));
                    }
                    return;
                } else {
                    self.selected_kind = ReviewSelection::Submission;
                }
            }
            if self.selected_kind == ReviewSelection::Plan {
                if let Some(preview) = self.plan_preview.as_ref() {
                    right.horizontal_wrapped(|ui| {
                        ui.label(
                            theme::text(
                                format!("审阅 CLI 计划 · {}", preview.hash),
                                theme::TITLE,
                            )
                            .strong(),
                        );
                        ui.weak(format!("应用后修订 {}", preview.next_revision));
                    });
                    right.add_space(4.0);
                    right.horizontal_wrapped(|ui| {
                        if theme::primary_button(ui, "确认应用此计划").clicked() {
                            do_apply_plan = true;
                        }
                        if ui.button("拒绝并丢弃").clicked() {
                            do_reject_plan = true;
                        }
                        ui.weak(format!(
                            "共 {} 步 · {} 张卡片 · {} 条连线",
                            preview.changes.len(),
                            preview.cards.len(),
                            preview.connection_count
                        ));
                    });
                    if let Some(err) = &self.plan_error {
                        right.colored_label(palette.bad, err);
                    }
                    right.add_space(6.0);
                    let cur_st = db.project.as_ref().map(|p| &p.studio);
                    egui::ScrollArea::vertical()
                        .id_salt("plan_right_diff")
                        .auto_shrink([false, false])
                        .show(right, |ui| {
                            ui.collapsing("核对完整计划与连线", |ui| { ui.monospace(&preview.raw); });
                        ui.strong("计划步骤明细");
                            for (i, ch) in preview.changes.iter().enumerate() {
                                ui.horizontal_wrapped(|ui| {
                                    badge(
                                        ui,
                                        &format!("第 {} 步", i + 1),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                    ui.strong(&ch.action);
                                    ui.weak(&ch.id);
                                    if let Some(parent) = &ch.parent {
                                        ui.weak(format!("（子层：{parent}）"));
                                    }
                                });
                            }
                            if preview.touches_overview {
                                ui.add_space(4.0);
                                badge(ui, "包含项目总览布局更新", palette.ok, palette.flow_bg);
                            }
                            if !preview.cards.is_empty() {
                                ui.add_space(8.0);
                                ui.separator();
                                ui.strong("受影响卡片与字段/连线差异");
                                for card in &preview.cards {
                                    let existed = cur_st.is_some_and(|st| {
                                        st.names.contains_key(&card.id)
                                            || db.contains(&card.id)
                                    });
                                    let old_title = cur_st
                                        .and_then(|st| st.names.get(&card.id))
                                        .map(String::as_str);
                                    let old_doc = cur_st.and_then(|st| st.documents.get(&card.id));
                                    Frame::new()
                                        .fill(palette.panel)
                                        .stroke(Stroke::new(1.0, palette.line))
                                        .corner_radius(theme::CARD_RADIUS)
                                        .inner_margin(8)
                                        .show(ui, |ui| {
                                            ui.set_min_width(
                                                (ui.available_width() - 16.0).max(160.0),
                                            );
                                            ui.horizontal_wrapped(|ui| {
                                                badge(
                                                    ui,
                                                    if existed { "更新" } else { "新建" },
                                                    if existed { palette.flow } else { palette.ok },
                                                    palette.flow_bg,
                                                );
                                                ui.strong(&card.title);
                                                ui.weak(format!("{} · {}", card.kind, card.id));
                                            });
                                            if let Some(prev) = old_title {
                                                if prev != card.title {
                                                    ui.small(format!(
                                                        "标题：{prev} → {}",
                                                        card.title
                                                    ));
                                                }
                                            }
                                            show_document_changes(ui, old_doc, &card.doc);
                                            if !card.inputs.is_empty() {
                                                ui.small(format!(
                                                    "输入连线：{}",
                                                    card.inputs.join("、")
                                                ));
                                            }
                                            if !card.parents.is_empty() {
                                                ui.small(format!(
                                                    "所属父卡：{}",
                                                    card.parents.join("、")
                                                ));
                                            }
                                            if !card.children.is_empty() {
                                                ui.small(format!(
                                                    "子卡：{} 项",
                                                    card.children.len()
                                                ));
                                            }
                                        });
                                    ui.add_space(5.0);
                                }
                            }
                        });
                    return;
                } else {
                    self.selected_kind = ReviewSelection::Submission;
                }
            }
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
                right.weak("选择左侧的一条待审提议或 CLI 计划，逐项对照改动后确认或拒绝。");
                return;
            };

            let sid = rev.submission.submission_id.clone();
            right.horizontal_wrapped(|ui| {
                ui.label(
                    theme::text(format!("审阅提交：{sid}"), theme::TITLE).strong(),
                );
                ui.weak(format!("内容指纹 {}", rev.content_hash));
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

        if do_apply_ext_result {
            if let Some(res) = self.ext_result_preview.as_ref() {
                let st = db.project.as_ref().map(|p| p.studio.clone());
                if let Some(st) = st {
                    let g = rc_core::studio::Library::new(db, space_db, &st);
                    let cid = res.card_id.clone();
                    match st
                        .apply(
                            db,
                            &g,
                            rc_core::studio::Scene::Mixed,
                            None,
                            rc_core::studio::Edit::ApplyExternalResult {
                                id: cid.clone(),
                                result: res.clone(),
                            },
                        )
                        .and_then(|cmd| rc_core::history::History::default().submit(store, db, cmd))
                    {
                        Ok(()) => {
                            self.ext_result_preview = None;
                            self.selected_kind = ReviewSelection::Submission;
                            self.plan_input.clear();
                            self.plan_error = None;
                            self.notice = Some(format!(
                                "已采纳外部功能卡 `{cid}` 的派生结果（手写备注与历史已完整保留）。"
                            ));
                        }
                        Err(err) => {
                            self.plan_error = Some(format!("采纳失败（已保留原结果）：{err}"));
                        }
                    }
                }
            }
        } else if do_reject_ext_result {
            self.ext_result_preview = None;
            self.selected_kind = ReviewSelection::Submission;
            self.plan_error = None;
            self.notice = Some("已拒绝该外部计算结果，保留卡片上次已确认结果。".into());
        } else if do_apply_ext_def {
            if let Some(def) = self.ext_def_preview.clone() {
                let st = db.project.as_ref().map(|p| p.studio.clone());
                if let Some(st) = st {
                    let g = rc_core::studio::Library::new(db, space_db, &st);
                    let name = def.name.clone();
                    match st
                        .apply(
                            db,
                            &g,
                            rc_core::studio::Scene::Mixed,
                            None,
                            rc_core::studio::Edit::ImportExternalDef(def),
                        )
                        .and_then(|cmd| rc_core::history::History::default().submit(store, db, cmd))
                    {
                        Ok(()) => {
                            self.ext_def_preview = None;
                            self.selected_kind = ReviewSelection::Submission;
                            self.plan_input.clear();
                            self.plan_error = None;
                            self.notice = Some(format!(
                                "已启用外部功能卡定义「{name}」，可在画布功能卡栏拖放使用。"
                            ));
                        }
                        Err(err) => {
                            self.plan_error = Some(format!("导入定义失败：{err}"));
                        }
                    }
                }
            }
        } else if do_reject_ext_def {
            self.ext_def_preview = None;
            self.selected_kind = ReviewSelection::Submission;
            self.plan_error = None;
            self.notice = Some("已拒绝该外部功能卡定义，未修改任何项目文件。".into());
        } else if do_apply_plan {
            if let Some(preview) = self.plan_preview.clone() {
                if self.last_applied_hash.as_deref() == Some(preview.hash.as_str()) {
                    self.plan_error = Some("这份计划已经应用过，已阻止重复写入。".into());
                } else {
                    match rc_core::studio::plan::execute_ai(store, db, space_db, &preview.raw, true)
                    {
                        Ok(_) => {
                            self.last_applied_hash = Some(preview.hash.clone());
                            self.plan_preview = None;
                            self.selected_kind = ReviewSelection::Submission;
                            self.plan_input.clear();
                            self.plan_error = None;
                            self.notice = Some(format!(
                                "已应用 CLI 计划 `{}`（共 {} 步）。",
                                preview.hash,
                                preview.changes.len()
                            ));
                        }
                        Err(err) => {
                            self.plan_error = Some(format!("应用失败（未写入）：{err}"));
                        }
                    }
                }
            }
        } else if do_reject_plan {
            self.plan_preview = None;
            self.selected_kind = ReviewSelection::Submission;
            self.plan_error = None;
            self.notice = Some("已拒绝并丢弃待审 CLI 计划，未修改任何项目文件。".into());
        } else if let Some((rev, res)) = do_apply {
            let sid = rev.submission.submission_id.clone();
            let bundle = apply_submission(store, db, &rev, &res).map_err(|e| e.to_string())?;
            self.notice = None;
            self.rescan(store, db, space_db)?;
            let mut msg = if let Some(file) = bundle.deferred {
                if let Some(id) = file.strip_suffix(".json") {
                    self.selected_sub = self
                        .pending
                        .iter()
                        .find(|r| r.submission.submission_id == id)
                        .map(|r| r.submission.submission_id.clone())
                        .or_else(|| self.selected_sub.clone());
                }
                format!("已处理提交 {sid}。仍有冲突待人工核对，已保存在待审队列 {file}。")
            } else {
                format!("已合并提交 {sid}，已保存本次变更的撤回记录。")
            };
            if let Some(scan_notice) = self.notice.take() {
                msg.push('\n');
                msg.push_str(&scan_notice);
            }
            self.notice = Some(msg);
        } else if let Some((rev, reason)) = do_reject {
            let sid = rev.submission.submission_id.clone();
            reject_submission(store, &rev, &reason).map_err(|e| e.to_string())?;
            self.reject_reason.clear();
            self.notice = Some(format!("已拒绝提交 `{sid}` 并归入拒绝记录。"));
            self.rescan(store, db, space_db)?;
        } else if let Some(sid) = do_rollback {
            rollback_submission(store, db, &sid).map_err(|e| e.to_string())?;
            self.notice = Some(format!(
                "已整批撤回提交 `{sid}`，受影响实体与关系已完全恢复。"
            ));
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
        clipboard: &mut crate::clipboard::Clipboard,
    ) -> Result<(), String> {
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            ui.label("材料路径（ZIP 文件或本地文件夹）：");
            ui.add(
                egui::TextEdit::singleline(&mut self.material_path_input)
                    .hint_text("粘贴 .zip 文件或文件夹绝对路径")
                    .desired_width(320.0),
            );
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if ui.small_button("选择 ZIP…").clicked() {
                if let Some(p) = crate::settings::pick_file("选择 ZIP 材料文件") {
                    self.material_path_input = p.display().to_string();
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if ui.small_button("选择文件夹…").clicked() {
                if let Some(p) = crate::settings::pick_folder() {
                    self.material_path_input = p.display().to_string();
                }
            }
            if ui.button("导入 ZIP 只读快照").clicked()
                && !self.material_path_input.trim().is_empty()
            {
                let p = PathBuf::from(self.material_path_input.trim());
                let m = import_zip_material(store, db, &p).map_err(|e| e.to_string())?;
                self.notice = Some(format!(
                    "已解压 ZIP 为只读快照 `{}`（内容指纹 {}），未修改原文件。",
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
                    "已关联文件夹材料 `{}`（内容指纹 {}），原目录只读不改。",
                    m.id, m.snapshot_hash
                ));
                self.material_path_input.clear();
            }
            Ok(())
        })
        .inner?;

        ui.add_space(8.0);
        Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(1.0, palette.line))
            .corner_radius(theme::CARD_RADIUS)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("外部运行同步任务");
                    ui.weak("（由外部 rsync / scp 工具将远端 runs 传至当前项目接收目录，研脉仅识别完整的新运行并去重）");
                });
                ui.add_space(4.0);
                let recv_dir = store.root().join("runs");
                ui.small(format!("当前项目接收目录：{}", recv_dir.display()));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.remote_runs_source)
                            .hint_text("远端来源路径，例如 user@gpu:/data/exp/runs/")
                            .desired_width(340.0),
                    );
                    if ui.button("复制同步命令").clicked() {
                        let cmd = crate::cli_panel::sync_runs_command(
                            &self.remote_runs_source,
                            store.root(),
                        );
                        clipboard.copy(ui.ctx(), cmd, "外部运行同步任务");
                        self.notice = Some(
                            "已复制同步命令（未自动执行）。在外部终端同步完成后点击「扫描导入新运行」。"
                                .into(),
                        );
                    }
                    if theme::primary_button(ui, "扫描导入新运行").clicked() {
                        match store.import_rc_runs(db) {
                            Ok(ids) => {
                                let msg = if ids.is_empty() {
                                    "扫描完成：没有新的完整运行记录（已有运行已自动去重）。".into()
                                } else {
                                    format!("已导入 {} 条完整的新运行记录（重复运行已去重）。", ids.len())
                                };
                                self.notice = Some(msg);
                            }
                            Err(e) => {
                                self.notice = Some(format!("扫描导入运行失败：{e}"));
                            }
                        }
                    }
                });
            });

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
                                ui.weak(format!("内容指纹 {}", m.snapshot_hash));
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
                                            "· {}「{}」字段 `{}`（原 内容指纹 {} → 现 {}）",
                                            af.entity_kind,
                                            af.entity_title,
                                            af.field_key,
                                            af.old_hash,
                                            af.new_hash
                                        ));
                                        if id_pill(ui, &af.entity_id).clicked() {
                                            *jump =
                                                Some(JumpTarget::DomainCard(af.entity_id.clone()));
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
                        if ui.button("复制变更清单").clicked() {
                            let mut changes = vec![format!(
                                "材料 {} · {} → {}",
                                rep.material_id, rep.old_hash, rep.new_hash
                            )];
                            changes.extend(rep.added.iter().map(|s| format!("新增 · {s}")));
                            changes.extend(rep.modified.iter().map(|s| format!("修改 · {s}")));
                            changes.extend(rep.removed.iter().map(|s| format!("删除 · {s}")));
                            changes.extend(
                                rep.affected_fields.iter().map(|a| {
                                    format!("涉及 · {} · {}", a.entity_title, a.entity_id)
                                }),
                            );
                            clipboard.copy(ui.ctx(), changes.join("\n"), "材料变更清单");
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
}
