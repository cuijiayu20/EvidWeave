//! M2a · 基线实现结构（独立基线、版本树、只读结构快照、lin_ 历史索引、快照外注记与布局、版本差异、静态算子图与 Trace）。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Ui};
use rc_core::derive::version_diff;
use rc_core::fingerprint::fingerprint;
use rc_core::{
    new_id, now_ms, Baseline, BaselineComponent, Db, Id, ImplTarget, Kind, LineageMeta,
    ModelVersion, Pos, Role, StructureSnapshot,
};

#[derive(Default)]
pub struct BaselinesState {
    pub selected_baseline: Option<Id>,
    pub selected_version: Option<Id>,
    pub selected_lineage: Option<Id>,
    pub compare_parent: bool,
    new_bl_name: String,
    new_bl_paper_only: bool,
    new_ver_label: String,
    new_ver_param_key: String,
    new_ver_param_val: String,
    new_comp_title: String,
    edit_note_lin: Option<Id>,
    edit_note_text: String,
    selected_trace: Option<Id>,
    drag_lin: Option<(Id, Pos)>,
}

impl BaselinesState {
    pub fn focus(&mut self, baseline_id: &str, version_id: &str, lineage_id: Option<&str>) {
        self.selected_baseline = Some(baseline_id.to_owned());
        self.selected_version = Some(version_id.to_owned());
        self.selected_lineage = lineage_id.map(str::to_owned);
        self.edit_note_lin = None;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        space_db: &Db,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        if self
            .selected_baseline
            .as_ref()
            .is_none_or(|id| !db.baselines.contains_key(id))
        {
            self.selected_baseline = db.baselines.keys().next().cloned();
        }

        // 顶部新建基线栏
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            ui.label(theme::text("基线实现结构（独立基线 · 只读快照 · 版本差异）", theme::TITLE).strong());
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.new_bl_name)
                    .hint_text("新建基线名，如：DenseRAG")
                    .desired_width(170.0),
            );
            ui.checkbox(&mut self.new_bl_paper_only, "仅论文");
            if ui.button("＋ 新建基线").clicked() && !self.new_bl_name.trim().is_empty() {
                let bl_id = new_id(Kind::Baseline);
                let lin_id = new_id(Kind::Lineage);
                let mut snap = StructureSnapshot {
                    id: new_id(Kind::Snapshot),
                    baseline_id: bl_id.clone(),
                    hash: String::new(),
                    components: vec![BaselineComponent {
                        lineage_id: lin_id.clone(),
                        parent_lineage_id: None,
                        title: "主干模块".into(),
                        component_type: None,
                        ports: vec![],
                        params: Default::default(),
                        code_ref: None,
                        static_graph_id: None,
                        default_pos: Pos::new(40., 50.),
                    }],
                    edges: vec![],
                    graphs: vec![],
                    created_at: now_ms(),
                };
                snap.hash = snap.compute_hash();
                let mv = ModelVersion {
                    id: new_id(Kind::Version),
                    parent_id: None,
                    label: Some(format!("{} v0", self.new_bl_name.trim())),
                    commit: "init".into(),
                    params: serde_json::json!({}),
                    diff_hash: None,
                    dirty: false,
                    fingerprint: fingerprint("init", None, &serde_json::json!({})),
                    note: "基线初版".into(),
                    created_at: now_ms(),
                    baseline_id: Some(bl_id.clone()),
                    snapshot_id: Some(snap.id.clone()),
                    borrows_from: vec![],
                    planned_changes: vec![],
                };
                let bl = Baseline {
                    id: bl_id.clone(),
                    name: self.new_bl_name.trim().to_owned(),
                    summary: String::new(),
                    paper_only: self.new_bl_paper_only,
                    reported_metrics: vec![],
                    root_version_id: Some(mv.id.clone()),
                    created_at: now_ms(),
                };
                let lm = LineageMeta {
                    id: lin_id.clone(),
                    baseline_id: bl_id.clone(),
                    pos: Pos::new(40., 50.),
                    note: String::new(),
                    body: vec![],
                };
                let mv_id = mv.id.clone();
                let cmd = Command::new(
                    db,
                    "新建基线与初版快照",
                    vec![
                        Change::put(db, bl),
                        Change::put(db, snap),
                        Change::put(db, lm),
                        Change::put(db, mv),
                    ],
                );
                submit(db, cmd)?;
                self.selected_baseline = Some(bl_id);
                self.selected_version = Some(mv_id);
                self.selected_lineage = Some(lin_id);
                self.new_bl_name.clear();
            }
            Ok(())
        })
        .inner?;
        ui.add_space(6.0);

        let total_w = ui.available_width();
        let left_w = 225.0;
        let right_w = 325.0;
        let center_w = (total_w - left_w - right_w - 24.0).max(260.0);

        ui.horizontal_top(|ui| -> Result<(), String> {
            // 左栏：基线列表 + 选定基线的版本树 + 派生版本
            ui.vertical(|ui| -> Result<(), String> {
                ui.set_width(left_w);
                egui::ScrollArea::vertical().show(ui, |ui| -> Result<(), String> {
                    ui.strong("基线列表");
                    for bl in db.baselines.values() {
                        let sel = self.selected_baseline.as_deref() == Some(bl.id.as_str());
                        let title = if bl.paper_only {
                            format!("{} [仅论文]", bl.name)
                        } else {
                            bl.name.clone()
                        };
                        if ui.selectable_label(sel, title).clicked() {
                            self.selected_baseline = Some(bl.id.clone());
                            self.selected_version = bl.root_version_id.clone();
                            self.selected_lineage = None;
                            self.edit_note_lin = None;
                        }
                    }

                    let Some(bl_id) = self.selected_baseline.clone() else {
                        return Ok(());
                    };
                    let Some(bl) = db.baselines.get(&bl_id).cloned() else {
                        return Ok(());
                    };
                    ui.separator();
                    ui.small(&bl.summary);
                    // 论文来源（跨层 space_db links）
                    if let Some(proj_id) = db.project.as_ref().map(|p| p.id.as_str()) {
                        let qbl = format!("{proj_id}/{bl_id}");
                        for pid in space_db.links.targets(&qbl, Role::FromPaper) {
                            let pname = space_db
                                .papers
                                .get(pid)
                                .map(|p| p.title.as_str())
                                .unwrap_or(pid.as_str());
                            if ui.small_button(format!("文献 · {pname}")).clicked() {
                                jump = Some(JumpTarget::Paper(pid.clone()));
                            }
                        }
                    }
                    if !bl.reported_metrics.is_empty() {
                        ui.small("论文报告指标：");
                        for rm in &bl.reported_metrics {
                            ui.small(format!("· {} ({}) = {}", rm.metric, rm.slice_label, rm.value.value));
                        }
                    }

                    ui.separator();
                    ui.strong("版本树");
                    let mut versions: Vec<ModelVersion> = db
                        .versions
                        .values()
                        .filter(|v| v.baseline_id.as_deref() == Some(bl_id.as_str()))
                        .cloned()
                        .collect();
                    versions.sort_by_key(|v| v.created_at);
                    if self
                        .selected_version
                        .as_ref()
                        .is_none_or(|id| !versions.iter().any(|v| v.id == *id))
                    {
                        self.selected_version = versions.first().map(|v| v.id.clone());
                    }
                    for v in &versions {
                        let sel = self.selected_version.as_deref() == Some(v.id.as_str());
                        let prefix = if v.parent_id.is_some() { "  · " } else { "● " };
                        let label = format!("{}{}", prefix, v.label.as_deref().unwrap_or(&v.id));
                        if ui.selectable_label(sel, label).clicked() {
                            self.selected_version = Some(v.id.clone());
                            self.edit_note_lin = None;
                        }
                    }

                    // 派生新版本（纯改参数复用只读快照；或新增结构组件生成新快照）
                    if let Some(cur_vid) = self.selected_version.clone() {
                        if let Some(cur_v) = db.versions.get(&cur_vid).cloned() {
                            ui.separator();
                            ui.collapsing("＋ 从当前版本派生", |ui| -> Result<(), String> {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.new_ver_label)
                                        .hint_text("新版本名称"),
                                );
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_ver_param_key)
                                            .hint_text("参数键")
                                            .desired_width(75.0),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_ver_param_val)
                                            .hint_text("新值")
                                            .desired_width(75.0),
                                    );
                                });
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.new_comp_title)
                                        .hint_text("可选：新增组件名（留空则复用原快照）"),
                                );
                                if ui.button("创建派生版本").clicked() {
                                    let mut params = cur_v.params.clone();
                                    if !self.new_ver_param_key.trim().is_empty() {
                                        if let Some(obj) = params.as_object_mut() {
                                            let val = self
                                                .new_ver_param_val
                                                .trim()
                                                .parse::<f64>()
                                                .map(|n| serde_json::json!(n))
                                                .unwrap_or_else(|_| {
                                                    serde_json::json!(self.new_ver_param_val.trim())
                                                });
                                            obj.insert(self.new_ver_param_key.trim().to_owned(), val);
                                        }
                                    }
                                    let mut changes = Vec::new();
                                    let snap_id = if !self.new_comp_title.trim().is_empty() {
                                        let mut snap = cur_v
                                            .snapshot_id
                                            .as_deref()
                                            .and_then(|sid| db.snapshots.get(sid))
                                            .cloned()
                                            .unwrap_or(StructureSnapshot {
                                                id: new_id(Kind::Snapshot),
                                                baseline_id: bl_id.clone(),
                                                hash: String::new(),
                                                components: vec![],
                                                edges: vec![],
                                                graphs: vec![],
                                                created_at: now_ms(),
                                            });
                                        snap.id = new_id(Kind::Snapshot);
                                        snap.created_at = now_ms();
                                        let lin_id = new_id(Kind::Lineage);
                                        let pos = Pos::new(
                                            40. + (snap.components.len() as f32 * 180.0),
                                            160.0,
                                        );
                                        snap.components.push(BaselineComponent {
                                            lineage_id: lin_id.clone(),
                                            parent_lineage_id: None,
                                            title: self.new_comp_title.trim().to_owned(),
                                            component_type: None,
                                            ports: vec![],
                                            params: Default::default(),
                                            code_ref: None,
                                            static_graph_id: None,
                                            default_pos: pos,
                                        });
                                        snap.hash = snap.compute_hash();
                                        let sid = snap.id.clone();
                                        changes.push(Change::put(db, snap));
                                        changes.push(Change::put(
                                            db,
                                            LineageMeta {
                                                id: lin_id,
                                                baseline_id: bl_id.clone(),
                                                pos,
                                                note: String::new(),
                                                body: vec![],
                                            },
                                        ));
                                        Some(sid)
                                    } else {
                                        cur_v.snapshot_id.clone()
                                    };
                                    let next_v = ModelVersion {
                                        id: new_id(Kind::Version),
                                        parent_id: Some(cur_v.id.clone()),
                                        label: Some(if self.new_ver_label.trim().is_empty() {
                                            "新派生版本".into()
                                        } else {
                                            self.new_ver_label.trim().to_owned()
                                        }),
                                        commit: cur_v.commit.clone(),
                                        fingerprint: fingerprint(&cur_v.commit, None, &params),
                                        params,
                                        diff_hash: None,
                                        dirty: false,
                                        note: "界面派生版本".into(),
                                        created_at: now_ms(),
                                        baseline_id: Some(bl_id.clone()),
                                        snapshot_id: snap_id,
                                        borrows_from: vec![],
                                        planned_changes: vec![],
                                    };
                                    let vid = next_v.id.clone();
                                    changes.push(Change::put(db, next_v));
                                    let cmd = Command::new(db, "派生模型版本", changes);
                                    submit(db, cmd)?;
                                    self.selected_version = Some(vid);
                                    self.new_ver_label.clear();
                                    self.new_ver_param_key.clear();
                                    self.new_ver_param_val.clear();
                                    self.new_comp_title.clear();
                                }
                                Ok(())
                            });
                        }
                    }
                    Ok(())
                })
                .inner
            })
            .inner?;

            ui.separator();

            let Some(ver_id) = self.selected_version.clone() else {
                ui.weak("请选择基线与版本。");
                return Ok(());
            };
            let Some(ver) = db.versions.get(&ver_id).cloned() else {
                return Ok(());
            };
            let snap = ver
                .snapshot_id
                .as_deref()
                .and_then(|sid| db.snapshots.get(sid))
                .cloned();
            let diff = if self.compare_parent {
                version_diff(db, &ver.id, None)
            } else {
                None
            };

            // 中栏：只读结构快照画布 + 版本差异
            let mut moved_lin: Option<(Id, Pos)> = None;
            ui.vertical(|ui| {
                ui.set_width(center_w);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(ver.label.as_deref().unwrap_or(&ver.id));
                    badge(
                        ui,
                        &format!("代码版本 {} · 版本指纹 {}", ver.commit, &ver.fingerprint[..ver.fingerprint.len().min(8)]),
                        palette.flow,
                        palette.flow_bg,
                    );
                    if let Some(s) = &snap {
                        badge(
                            ui,
                            &format!("只读快照 {} ({})", s.id, &s.hash[..s.hash.len().min(8)]),
                            palette.muted,
                            palette.bg,
                        );
                    }
                    ui.checkbox(&mut self.compare_parent, "与父版本对比");
                });
                if !ver.borrows_from.is_empty() {
                    let btxt = ver
                        .borrows_from
                        .iter()
                        .map(|b| format!("借用 {}/{} {:?}", b.baseline_id, b.version_id, b.lineage_ids))
                        .collect::<Vec<_>>()
                        .join("；");
                    ui.small(RichText::new(btxt).color(palette.hyp));
                }

                // 版本差异摘要面板
                if let Some(d) = &diff {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(palette.bg)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong("与上一版本的差异");
                                if d.reused_snapshot {
                                    badge(ui, "复用结构快照（无结构改动）", palette.ok, palette.flow_bg);
                                }
                                if !d.added_lineages.is_empty() {
                                    badge(
                                        ui,
                                        &format!("新增组件 {}", d.added_lineages.len()),
                                        palette.ok,
                                        palette.flow_bg,
                                    );
                                }
                                if !d.modified_components.is_empty() {
                                    badge(
                                        ui,
                                        &format!("修改组件 {}", d.modified_components.len()),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                }
                                if !d.removed_lineages.is_empty() {
                                    badge(
                                        ui,
                                        &format!("移除组件 {}", d.removed_lineages.len()),
                                        palette.bad,
                                        palette.warn_bg,
                                    );
                                }
                            });
                            for (k, old, new) in &d.param_diffs {
                                ui.small(format!("参数 {k}: {old} → {new}"));
                            }
                            for (lin, old_snap) in &d.removed_lineages {
                                ui.small(
                                    RichText::new(format!("已移除：{lin}（保留于旧快照 {old_snap}）"))
                                        .color(palette.bad),
                                );
                            }
                            for conflict in &d.plan_conflicts {
                                warn_box(ui, conflict);
                            }
                        });
                }

                ui.add_space(6.0);
                let canvas_h = (ui.available_height() - 24.0).max(260.0);
                let mut content_w = center_w;
                let mut content_h = canvas_h;
                if let Some(s) = &snap {
                    for comp in &s.components {
                        let pos = db
                            .lineages
                            .get(&comp.lineage_id)
                            .map(|m| m.pos)
                            .unwrap_or(comp.default_pos);
                        content_w = content_w.max(pos.x + 220.0);
                        content_h = content_h.max(pos.y + 120.0);
                    }
                }
                egui::ScrollArea::both()
                    .id_salt("bl_canvas_scroll")
                    .max_width(center_w)
                    .max_height(canvas_h)
                    .show(ui, |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(content_w, content_h), Sense::hover());
                        let painter = ui.painter().with_clip_rect(rect);
                        painter.rect_filled(rect, CornerRadius::same(10), palette.bg);
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(10),
                            Stroke::new(1.0, palette.line),
                            egui::StrokeKind::Inside,
                        );

                if let Some(s) = &snap {
                    let card_size = vec2(170.0, 74.0);
                    let mut rects = std::collections::BTreeMap::new();
                    for comp in &s.components {
                        let base_pos = db
                            .lineages
                            .get(&comp.lineage_id)
                            .map(|m| m.pos)
                            .unwrap_or(comp.default_pos);
                        let pos = self
                            .drag_lin
                            .as_ref()
                            .filter(|(id, _)| id == &comp.lineage_id)
                            .map(|(_, p)| *p)
                            .unwrap_or(base_pos);
                        rects.insert(
                            comp.lineage_id.clone(),
                            Rect::from_min_size(rect.min + vec2(pos.x, pos.y), card_size),
                        );
                    }
                    for e in &s.edges {
                        if let (Some(&a), Some(&b)) = (rects.get(&e.from_lin), rects.get(&e.to_lin))
                        {
                            let p0 = a.right_center();
                            let p3 = b.left_center();
                            let mx = (p0.x + p3.x) * 0.5;
                            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                                [p0, pos2(mx, p0.y), pos2(mx, p3.y), p3],
                                false,
                                egui::Color32::TRANSPARENT,
                                Stroke::new(1.6, palette.flow),
                            ));
                            painter.circle_filled(p3, 3.5, palette.flow);
                        }
                    }
                    for comp in &s.components {
                        let r = rects[&comp.lineage_id];
                        let sel = self.selected_lineage.as_deref() == Some(comp.lineage_id.as_str());
                        let is_added = diff
                            .as_ref()
                            .is_some_and(|d| d.added_lineages.contains(&comp.lineage_id));
                        let is_mod = diff.as_ref().is_some_and(|d| {
                            d.modified_components
                                .iter()
                                .any(|m| m.lineage_id == comp.lineage_id)
                        });
                        let border_color = if is_added {
                            palette.ok
                        } else if is_mod {
                            palette.warn
                        } else if sel {
                            palette.flow
                        } else {
                            palette.line
                        };
                        painter.rect_filled(r, CornerRadius::same(10), palette.panel);
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(10),
                            Stroke::new(if sel || is_added || is_mod { 2.0 } else { 1.0 }, border_color),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            r.min + vec2(10.0, 8.0),
                            Align2::LEFT_TOP,
                            &comp.title,
                            FontId::proportional(theme::BODY),
                            palette.ink,
                        );
                        painter.text(
                            r.min + vec2(10.0, 30.0),
                            Align2::LEFT_TOP,
                            &comp.lineage_id,
                            FontId::monospace(theme::META),
                            palette.muted,
                        );
                        let tag = if is_added {
                            "+ 新增"
                        } else if is_mod {
                            "~ 已修改"
                        } else if comp.static_graph_id.is_some() {
                            "含算子计算图"
                        } else {
                            "拖曳只改快照外布局"
                        };
                        painter.text(
                            r.min + vec2(10.0, 50.0),
                            Align2::LEFT_TOP,
                            tag,
                            FontId::proportional(theme::META),
                            if is_added {
                                palette.ok
                            } else if is_mod {
                                palette.warn
                            } else {
                                palette.flow
                            },
                        );

                        let hit = ui.interact(
                            r.intersect(rect),
                            ui.scope_id().with(("bl_comp", &ver.id, &comp.lineage_id)),
                            Sense::click_and_drag(),
                        );
                        if hit.clicked() {
                            self.selected_lineage = Some(comp.lineage_id.clone());
                            self.edit_note_lin = None;
                        }
                        if hit.dragged() {
                            let base_pos = db
                                .lineages
                                .get(&comp.lineage_id)
                                .map(|m| m.pos)
                                .unwrap_or(comp.default_pos);
                            let d = hit.total_drag_delta().unwrap_or_default();
                            self.drag_lin = Some((
                                comp.lineage_id.clone(),
                                Pos::new((base_pos.x + d.x).max(8.0), (base_pos.y + d.y).max(8.0)),
                            ));
                        }
                        if hit.drag_stopped() {
                            if let Some((lid, pos)) = self.drag_lin.take() {
                                if lid == comp.lineage_id {
                                    moved_lin = Some((lid, pos));
                                }
                            }
                        }
                    }
                }
                });
            });

            // 拖动组件只更新 LineageMeta，不修改只读 StructureSnapshot！
            if let Some((lid, pos)) = moved_lin {
                let mut meta = db.lineages.get(&lid).cloned().unwrap_or(LineageMeta {
                    id: lid.clone(),
                    baseline_id: ver.baseline_id.clone().unwrap_or_default(),
                    pos,
                    note: String::new(),
                    body: vec![],
                });
                meta.pos = pos;
                let cmd = Command::new(db, "移动组件布局（不影响快照）", vec![Change::put(db, meta)]);
                submit(db, cmd)?;
            }

            ui.separator();

            // 右栏：组件详情、快照外备注、反向设计出处跳转、静态计算图审查与 Trace
            ui.vertical(|ui| -> Result<(), String> {
                ui.set_width(right_w);
                egui::ScrollArea::vertical().show(ui, |ui| -> Result<(), String> {
                    let Some(lin_id) = self.selected_lineage.clone() else {
                        ui.weak("点击结构画布中的组件以查看代码定位、设计出处、计算图和快照外备注。");
                        return Ok(());
                    };
                    let comp = snap
                        .as_ref()
                        .and_then(|s| s.components.iter().find(|c| c.lineage_id == lin_id))
                        .cloned()
                        .or_else(|| db.resolve_lineage(&lin_id).map(|(_, c)| c.clone()));
                    let Some(comp) = comp else {
                        ui.weak("找不到组件记录。");
                        return Ok(());
                    };

                    ui.strong(format!("{} ({})", comp.title, comp.lineage_id));
                    if let Some(cr) = &comp.code_ref {
                        ui.small(
                            RichText::new(format!(
                                "代码：{}:{} · {} ({})",
                                cr.file, cr.line, cr.symbol, cr.commit
                            ))
                            .monospace(),
                        );
                    }
                    if !comp.params.is_empty() {
                        for (k, v) in &comp.params {
                            ui.small(format!("参数 {k} = {}", v.value));
                        }
                    }

                    // 反向设计出处（返回方法与流程节点）
                    ui.separator();
                    ui.strong("设计出处（方法与流程反向映射）");
                    let mut origins = Vec::new();
                    for mm in db.method_maps.values() {
                        for m in &mm.mappings {
                            if m.version_id == ver.id {
                                if matches!(&m.target, ImplTarget::Component { lineage_id } if lineage_id == &lin_id) {
                                    let ntitle = mm
                                        .nodes
                                        .iter()
                                        .find(|n| n.id == m.node_id)
                                        .map(|n| n.title.clone())
                                        .unwrap_or_else(|| m.node_id.clone());
                                    origins.push((mm.id.clone(), mm.title.clone(), m.node_id.clone(), ntitle));
                                }
                            }
                        }
                    }
                    if origins.is_empty() {
                        ui.weak("暂无反向设计映射。");
                    } else {
                        for (mid, mtitle, nid, ntitle) in origins {
                            if ui
                                .small_button(format!("← 返回设计出处：{mtitle} / {ntitle}"))
                                .clicked()
                            {
                                jump = Some(JumpTarget::MethodNode {
                                    map_id: mid,
                                    node_id: nid,
                                });
                            }
                        }
                    }

                    // 快照外研究备注（写入 LineageMeta，不触碰 StructureSnapshot）
                    ui.separator();
                    ui.strong("研究备注（存于快照外，不改历史快照）");
                    if self.edit_note_lin.as_deref() != Some(lin_id.as_str()) {
                        self.edit_note_lin = Some(lin_id.clone());
                        self.edit_note_text = db
                            .lineages
                            .get(&lin_id)
                            .map(|m| m.note.clone())
                            .unwrap_or_default();
                    }
                    ui.add(
                        egui::TextEdit::multiline(&mut self.edit_note_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if ui.button("保存组件备注").clicked() {
                        let mut meta = db.lineages.get(&lin_id).cloned().unwrap_or(LineageMeta {
                            id: lin_id.clone(),
                            baseline_id: ver.baseline_id.clone().unwrap_or_default(),
                            pos: comp.default_pos,
                            note: String::new(),
                            body: vec![],
                        });
                        meta.note = self.edit_note_text.clone();
                        let cmd = Command::new(
                            db,
                            "保存组件研究备注（不影响快照）",
                            vec![Change::put(db, meta)],
                        );
                        submit(db, cmd)?;
                    }

                    // 静态算子计算图审查 + 动态 Trace 切换
                    if let Some(gid) = &comp.static_graph_id {
                        if let Some(g) = snap
                            .as_ref()
                            .and_then(|s| s.graphs.iter().find(|g| g.id == *gid))
                        {
                            ui.separator();
                            ui.strong(format!("静态计算图 {}（代码版本 {}）", g.id, g.commit));
                            for node in &g.nodes {
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, &node.id, palette.flow, palette.flow_bg);
                                    ui.label(&node.op);
                                });
                                if let Some(cr) = &node.code_ref {
                                    ui.small(
                                        RichText::new(format!("  {}:{} ({})", cr.file, cr.line, cr.symbol))
                                            .monospace()
                                            .weak(),
                                    );
                                }
                            }
                            let traces: Vec<_> = db
                                .traces
                                .values()
                                .filter(|t| t.graph_id == g.id)
                                .collect();
                            if !traces.is_empty() {
                                ui.add_space(4.0);
                                ui.strong("回放执行轨迹（按运行或样本切换）");
                                for tr in &traces {
                                    let sel = self.selected_trace.as_deref() == Some(tr.id.as_str());
                                    if ui
                                        .selectable_label(
                                            sel,
                                            format!("{} · {} · {}", tr.run_id, tr.sample_key, tr.target),
                                        )
                                        .clicked()
                                    {
                                        self.selected_trace = Some(tr.id.clone());
                                    }
                                    if sel || traces.len() == 1 {
                                        ui.small(&tr.summary);
                                        for (nid, stats) in &tr.node_stats {
                                            ui.small(RichText::new(format!("  {nid}: {stats}")).monospace());
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // 反查关联假设与异常
                    let rel_h: Vec<_> = db.links.sources(&lin_id, Role::Concerns).cloned().collect();
                    let rel_an: Vec<_> = db
                        .anomalies
                        .values()
                        .filter(|a| a.observed_lineage_id.as_deref() == Some(lin_id.as_str()))
                        .map(|a| a.id.clone())
                        .collect();
                    if !rel_h.is_empty() || !rel_an.is_empty() {
                        ui.separator();
                        ui.strong("关联证据");
                        ui.horizontal_wrapped(|ui| {
                            for h in rel_h {
                                if id_pill(ui, &h).clicked() {
                                    jump = Some(JumpTarget::Hypothesis(h));
                                }
                            }
                            for a in rel_an {
                                if let Some(anomaly) = db.anomalies.get(&a) {
                                    let phenomenon = db.links.targets(&a, Role::Exhibits).find(|id| db.phenomena.contains_key(*id));
                                    let label = format!("异常样本 {}", anomaly.sample_key);
                                    if id_pill(ui, &label).on_hover_text(&anomaly.description).clicked() {
                                        jump = Some(match phenomenon {
                                            Some(id) => JumpTarget::Phenomenon(id.clone()),
                                            None => JumpTarget::RunEval { run_id: anomaly.run_id.clone(), eval_id: None },
                                        });
                                    }
                                }
                            }
                        });
                    }
                    Ok(())
                })
                .inner
            })
            .inner?;

            Ok(())
        })
        .inner?;

        Ok(jump)
    }
}
