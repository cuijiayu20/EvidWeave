//! M2a · 方法与流程（抽象架构图 & 流程图，支持无基线起草、条件分支/回路退出检查、与基线实现双向映射）。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Ui};
use rc_core::{
    new_id, now_ms, CodeRef, Db, Id, ImplMapping, ImplTarget, Kind, MethodEdge, MethodMap,
    MethodMapKind, MethodNode, MethodNodeKind, Pos, ProvenanceOrigin,
};

#[derive(Default)]
pub struct MethodMapsState {
    pub selected_map: Option<Id>,
    pub selected_node: Option<Id>,
    new_map_title: String,
    new_map_kind: MethodMapKind,
    new_node_title: String,
    new_node_kind: MethodNodeKind,
    new_edge_to: String,
    new_edge_label: String,
    new_edge_loop: bool,
    new_edge_exit: String,
    // 映射表单
    map_baseline_idx: usize,
    map_version_idx: usize,
    map_target_kind: usize, // 0=Component, 1=Script, 2=Code, 3=Service
    map_target_lin: String,
    map_target_path: String,
    map_target_detail: String,
    map_note: String,
    drag_node: Option<(Id, Pos)>,
}

impl MethodMapsState {
    pub fn focus(&mut self, map_id: &str, node_id: &str) {
        self.selected_map = Some(map_id.to_owned());
        self.selected_node = Some(node_id.to_owned());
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
            .selected_map
            .as_ref()
            .is_none_or(|id| !db.method_maps.contains_key(id))
        {
            self.selected_map = db.method_maps.keys().next().cloned();
        }

        // 顶部新建栏（无任何基线时也能独立创建并保存流程图/架构图）
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            ui.label(theme::text("抽象方法与流程（可先于基线独立起草）", theme::TITLE).strong());
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.new_map_title)
                    .hint_text("新图名称，如：多跳检索流程")
                    .desired_width(180.0),
            );
            egui::ComboBox::from_id_salt("mm_new_kind")
                .selected_text(self.new_map_kind.label())
                .show_ui(ui, |ui| {
                    for k in [
                        MethodMapKind::Flowchart,
                        MethodMapKind::Architecture,
                        MethodMapKind::Hybrid,
                    ] {
                        ui.selectable_value(&mut self.new_map_kind, k, k.label());
                    }
                });
            if ui.button("＋ 新建图").clicked() {
                let title = if self.new_map_title.trim().is_empty() {
                    "新检索流程图".to_owned()
                } else {
                    self.new_map_title.trim().to_owned()
                };
                let mm = MethodMap {
                    id: new_id(Kind::MethodMap),
                    title,
                    kind: self.new_map_kind,
                    paper_ids: vec![],
                    solution_ids: vec![],
                    nodes: vec![
                        MethodNode {
                            id: format!("mn_{}", now_ms() % 100000),
                            title: "输入".into(),
                            kind: MethodNodeKind::Start,
                            summary: String::new(),
                            origin: ProvenanceOrigin::PaperExplicit,
                            source_ref: None,
                            exit_condition: None,
                            pos: Pos::new(40., 80.),
                        },
                        MethodNode {
                            id: format!("mn_{}", (now_ms() + 1) % 100000),
                            title: "核心步骤".into(),
                            kind: MethodNodeKind::Step,
                            summary: String::new(),
                            origin: ProvenanceOrigin::Inferred,
                            source_ref: None,
                            exit_condition: None,
                            pos: Pos::new(240., 80.),
                        },
                    ],
                    edges: vec![],
                    mappings: vec![],
                    created_at: now_ms(),
                    updated_at: now_ms(),
                };
                let id = mm.id.clone();
                let cmd = Command::new(db, "新建方法与流程图", vec![Change::put(db, mm)]);
                submit(db, cmd)?;
                self.selected_map = Some(id);
                self.selected_node = None;
                self.new_map_title.clear();
            }
            Ok(())
        })
        .inner?;
        ui.add_space(6.0);

        // 左：列表；中：交互画布；右：节点属性与实现映射
        let total_w = ui.available_width();
        let left_w = 195.0;
        let right_w = 310.0;
        let center_w = (total_w - left_w - right_w - 24.0).max(260.0);

        ui.horizontal_top(|ui| -> Result<(), String> {
            // 左栏：图列表
            ui.vertical(|ui| {
                ui.set_width(left_w);
                ui.strong("方法与流程图列表");
                ui.add_space(4.0);
                if db.method_maps.is_empty() {
                    ui.weak("尚未创建；可直接新建流程图，无需先建基线。");
                }
                for mm in db.method_maps.values() {
                    let selected = self.selected_map.as_deref() == Some(mm.id.as_str());
                    let warn_cnt = mm.unspecified_loop_exits().len();
                    let label = if warn_cnt > 0 {
                        format!("{}  ⚠{}", mm.title, warn_cnt)
                    } else {
                        mm.title.clone()
                    };
                    if ui.selectable_label(selected, label).clicked() {
                        self.selected_map = Some(mm.id.clone());
                        self.selected_node = mm.nodes.first().map(|n| n.id.clone());
                    }
                    ui.small(format!(
                        "{} · {} 节点 · {} 映射",
                        mm.kind.label(),
                        mm.nodes.len(),
                        mm.mappings.len()
                    ));
                    ui.add_space(4.0);
                }
            });

            ui.separator();

            let Some(map_id) = self.selected_map.clone() else {
                ui.vertical(|ui| {
                    ui.weak("请选择或新建一张方法与流程图。");
                });
                return Ok(());
            };
            let Some(mut mm) = db.method_maps.get(&map_id).cloned() else {
                return Ok(());
            };
            let mut dirty = false;

            // 中栏：画布 + 回路未说明警告 + 快速添加节点/边
            ui.vertical(|ui| {
                ui.set_width(center_w);
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&mm.title);
                    badge(ui, mm.kind.label(), palette.flow, palette.flow_bg);
                    for pid in &mm.paper_ids {
                        let title = space_db
                            .papers
                            .get(pid)
                            .map(|p| p.title.as_str())
                            .unwrap_or(pid.as_str());
                        if ui.small_button(format!("文献 · {title}")).clicked() {
                            jump = Some(JumpTarget::Paper(pid.clone()));
                        }
                    }
                    for sid in &mm.solution_ids {
                        if ui.small_button(format!("方案 · {sid}")).clicked() {
                            jump = Some(JumpTarget::Solution(sid.clone()));
                        }
                    }
                });

                let unspec = mm.unspecified_loop_exits();
                if !unspec.is_empty() {
                    ui.add_space(4.0);
                    let msgs: Vec<String> = unspec
                        .iter()
                        .map(|(e, n)| {
                            format!(
                                "回路 {}（从「{}」出发）缺少停止重试条件 —— 退出条件未说明",
                                e.id,
                                n.map(|x| x.title.as_str()).unwrap_or(&e.from)
                            )
                        })
                        .collect();
                    warn_box(ui, &msgs.join("；"));
                }

                ui.add_space(6.0);
                let canvas_h = (ui.available_height() - 120.0).max(260.0);
                let mut content_w = center_w;
                let mut content_h = canvas_h;
                for n in &mm.nodes {
                    content_w = content_w.max(n.pos.x + 200.0);
                    content_h = content_h.max(n.pos.y + 120.0);
                }
                egui::ScrollArea::both()
                    .id_salt("mm_canvas_scroll")
                    .max_width(center_w)
                    .max_height(canvas_h)
                    .show(ui, |ui| {
                        let (rect, _resp) =
                            ui.allocate_exact_size(vec2(content_w, content_h), Sense::hover());
                        let painter = ui.painter().with_clip_rect(rect);
                        painter.rect_filled(rect, CornerRadius::same(10), palette.bg);
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(10),
                            Stroke::new(1.0, palette.line),
                            egui::StrokeKind::Inside,
                        );

                // 计算节点矩形
                let node_size = vec2(150.0, 56.0);
                let mut node_rects = std::collections::BTreeMap::new();
                for n in &mm.nodes {
                    let pos = self
                        .drag_node
                        .as_ref()
                        .filter(|(id, _)| id == &n.id)
                        .map(|(_, p)| *p)
                        .unwrap_or(n.pos);
                    let r = Rect::from_min_size(rect.min + vec2(pos.x, pos.y), node_size);
                    node_rects.insert(n.id.clone(), r);
                }

                // 画连线（支持条件分支标签与回路弧线 + 退出条件未说明标红/橙）
                for e in &mm.edges {
                    let (Some(&a), Some(&b)) = (node_rects.get(&e.from), node_rects.get(&e.to))
                    else {
                        continue;
                    };
                    let missing_exit = e.is_loop
                        && e.exit_condition
                            .as_deref()
                            .is_none_or(|s| s.trim().is_empty());
                    let color = if missing_exit {
                        palette.warn
                    } else if e.is_loop {
                        palette.hyp
                    } else {
                        palette.flow
                    };
                    let p0 = if e.is_loop {
                        a.center_bottom()
                    } else {
                        a.right_center()
                    };
                    let p3 = if e.is_loop {
                        b.center_bottom()
                    } else {
                        b.left_center()
                    };
                    let (p1, p2) = if e.is_loop {
                        let y = p0.y.max(p3.y) + 52.0;
                        (pos2(p0.x, y), pos2(p3.x, y))
                    } else {
                        let mx = (p0.x + p3.x) * 0.5;
                        (pos2(mx, p0.y), pos2(mx, p3.y))
                    };
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [p0, p1, p2, p3],
                        false,
                        egui::Color32::TRANSPARENT,
                        Stroke::new(if e.is_loop { 1.8 } else { 1.4 }, color),
                    ));
                    // 箭头终点小圆点
                    painter.circle_filled(p3, 3.5, color);
                    let mid = pos2(
                        (p0.x + p1.x + p2.x + p3.x) * 0.25,
                        (p0.y + p1.y + p2.y + p3.y) * 0.25,
                    );
                    let mut txt = e.label.clone().unwrap_or_default();
                    if let Some(cond) = &e.condition {
                        if !cond.is_empty() {
                            if !txt.is_empty() {
                                txt.push_str(" · ");
                            }
                            txt.push_str(cond);
                        }
                    }
                    if missing_exit {
                        txt.push_str(" [⚠ 退出条件未说明]");
                    } else if let Some(ex) = &e.exit_condition {
                        if !ex.is_empty() {
                            txt.push_str(&format!(" [退出: {ex}]"));
                        }
                    }
                    if !txt.is_empty() {
                        let galley = painter.layout_no_wrap(
                            txt,
                            FontId::proportional(theme::META),
                            color,
                        );
                        let bg = Rect::from_center_size(mid, galley.size() + vec2(8.0, 4.0));
                        painter.rect_filled(bg, CornerRadius::same(4), palette.panel);
                        painter.galley(bg.min + vec2(4.0, 2.0), galley, color);
                    }
                }

                // 画节点并支持点选与拖拽
                for idx in 0..mm.nodes.len() {
                    let nid = mm.nodes[idx].id.clone();
                    let r = node_rects[&nid];
                    let selected = self.selected_node.as_deref() == Some(nid.as_str());
                    let mapped_cnt = mm.mappings.iter().filter(|m| m.node_id == nid).count();
                    let fill = match mm.nodes[idx].kind {
                        MethodNodeKind::Decision => palette.hyp_bg,
                        _ => palette.panel,
                    };
                    let stroke = if selected {
                        Stroke::new(2.0, palette.flow)
                    } else {
                        Stroke::new(1.0, palette.line)
                    };
                    painter.rect_filled(r, CornerRadius::same(10), fill);
                    painter.rect_stroke(r, CornerRadius::same(10), stroke, egui::StrokeKind::Inside);
                    painter.text(
                        r.min + vec2(10.0, 8.0),
                        Align2::LEFT_TOP,
                        &mm.nodes[idx].title,
                        FontId::proportional(theme::BODY),
                        palette.ink,
                    );
                    let sub = format!(
                        "{} · {} · {}",
                        mm.nodes[idx].kind.label(),
                        mm.nodes[idx].origin.label(),
                        if mapped_cnt > 0 {
                            format!("{mapped_cnt} 实现")
                        } else {
                            "未映射".into()
                        }
                    );
                    painter.text(
                        r.min + vec2(10.0, 32.0),
                        Align2::LEFT_TOP,
                        sub,
                        FontId::proportional(theme::META),
                        if mapped_cnt > 0 {
                            palette.ok
                        } else {
                            palette.muted
                        },
                    );
                    let hit = ui.interact(
                        r.intersect(rect),
                        ui.scope_id().with(("mm_node", &mm.id, &nid)),
                        Sense::click_and_drag(),
                    );
                    if hit.clicked() {
                        self.selected_node = Some(nid.clone());
                    }
                    if hit.dragged() {
                        let d = hit.total_drag_delta().unwrap_or_default();
                        let np = Pos::new(
                            (mm.nodes[idx].pos.x + d.x).max(8.0),
                            (mm.nodes[idx].pos.y + d.y).max(8.0),
                        );
                        self.drag_node = Some((nid.clone(), np));
                        self.selected_node = Some(nid.clone());
                    }
                    if hit.drag_stopped() {
                        if let Some((did, np)) = self.drag_node.take() {
                            if did == nid {
                                mm.nodes[idx].pos = np;
                                mm.updated_at = now_ms();
                                dirty = true;
                            }
                        }
                    }
                }
                });

                // 底部快捷增节点 / 增边
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_node_title)
                            .hint_text("新增节点名称")
                            .desired_width(130.0),
                    );
                    egui::ComboBox::from_id_salt("mm_node_kind")
                        .selected_text(self.new_node_kind.label())
                        .show_ui(ui, |ui| {
                            for k in [
                                MethodNodeKind::Step,
                                MethodNodeKind::Decision,
                                MethodNodeKind::Module,
                                MethodNodeKind::Start,
                                MethodNodeKind::End,
                            ] {
                                ui.selectable_value(&mut self.new_node_kind, k, k.label());
                            }
                        });
                    if ui.button("＋ 添加节点").clicked() && !self.new_node_title.trim().is_empty() {
                        let n = MethodNode {
                            id: format!("mn_{}", now_ms() % 1_000_000),
                            title: self.new_node_title.trim().to_owned(),
                            kind: self.new_node_kind,
                            summary: String::new(),
                            origin: ProvenanceOrigin::Inferred,
                            source_ref: None,
                            exit_condition: None,
                            pos: Pos::new(40. + (mm.nodes.len() as f32 % 4.0) * 180., 60. + (mm.nodes.len() / 4) as f32 * 96.),
                        };
                        self.selected_node = Some(n.id.clone());
                        mm.nodes.push(n);
                        mm.updated_at = now_ms();
                        self.new_node_title.clear();
                        dirty = true;
                    }
                });
            });

            ui.separator();

            // 右栏：选中节点编辑 + 添加连线/回路 + 实现映射（双向跳转基线版本组件/脚本/代码）
            ui.vertical(|ui| {
                ui.set_width(right_w);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let Some(sel_id) = self.selected_node.clone() else {
                        ui.weak("点击画布中的节点以编辑属性、连线或查看实现映射。");
                        return;
                    };
                    let Some(nidx) = mm.nodes.iter().position(|n| n.id == sel_id) else {
                        ui.weak("节点已不存在。");
                        return;
                    };
                    ui.strong(format!("节点：{}", mm.nodes[nidx].title));
                    ui.add_space(4.0);
                    let mut edit_title = mm.nodes[nidx].title.clone();
                    let mut edit_summary = mm.nodes[nidx].summary.clone();
                    let mut edit_origin = mm.nodes[nidx].origin;
                    let mut edit_exit = mm.nodes[nidx].exit_condition.clone().unwrap_or_default();

                    ui.horizontal(|ui| {
                        ui.label("名称");
                        if ui.text_edit_singleline(&mut edit_title).lost_focus()
                            && edit_title != mm.nodes[nidx].title
                        {
                            mm.nodes[nidx].title = edit_title;
                            dirty = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("出处");
                        egui::ComboBox::from_id_salt("mm_node_origin")
                            .selected_text(edit_origin.label())
                            .show_ui(ui, |ui| {
                                for o in [
                                    ProvenanceOrigin::PaperExplicit,
                                    ProvenanceOrigin::Inferred,
                                    ProvenanceOrigin::Unspecified,
                                ] {
                                    if ui.selectable_value(&mut edit_origin, o, o.label()).clicked() {
                                        mm.nodes[nidx].origin = edit_origin;
                                        dirty = true;
                                    }
                                }
                            });
                    });
                    ui.label("说明");
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut edit_summary)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        )
                        .lost_focus()
                        && edit_summary != mm.nodes[nidx].summary
                    {
                        mm.nodes[nidx].summary = edit_summary;
                        dirty = true;
                    }
                    ui.horizontal(|ui| {
                        ui.label("退出条件");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut edit_exit)
                                    .hint_text("留空则在回路上警示未说明"),
                            )
                            .lost_focus()
                        {
                            let next = (!edit_exit.trim().is_empty()).then_some(edit_exit.trim().to_owned());
                            if next != mm.nodes[nidx].exit_condition {
                                mm.nodes[nidx].exit_condition = next;
                                dirty = true;
                            }
                        }
                    });

                    ui.separator();
                    ui.strong("添加出边 / 回路");
                    egui::ComboBox::from_id_salt("mm_edge_to")
                        .selected_text(
                            mm.nodes
                                .iter()
                                .find(|n| n.id == self.new_edge_to)
                                .map(|n| n.title.as_str())
                                .unwrap_or("选择目标节点"),
                        )
                        .show_ui(ui, |ui| {
                            for n in &mm.nodes {
                                if n.id != sel_id {
                                    ui.selectable_value(&mut self.new_edge_to, n.id.clone(), &n.title);
                                }
                            }
                        });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_edge_label)
                            .hint_text("分支标签/条件，如：不足"),
                    );
                    ui.checkbox(&mut self.new_edge_loop, "标记为回路（返回上一步）");
                    if self.new_edge_loop {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_edge_exit)
                                .hint_text("退出条件（留空=未说明）"),
                        );
                    }
                    if ui.button("＋ 添加连线").clicked() && !self.new_edge_to.is_empty() {
                        mm.edges.push(MethodEdge {
                            id: format!("me_{}", now_ms() % 1_000_000),
                            from: sel_id.clone(),
                            to: self.new_edge_to.clone(),
                            label: (!self.new_edge_label.trim().is_empty())
                                .then(|| self.new_edge_label.trim().to_owned()),
                            condition: None,
                            is_loop: self.new_edge_loop,
                            exit_condition: (!self.new_edge_exit.trim().is_empty())
                                .then(|| self.new_edge_exit.trim().to_owned()),
                            origin: if self.new_edge_loop && self.new_edge_exit.trim().is_empty() {
                                ProvenanceOrigin::Unspecified
                            } else {
                                ProvenanceOrigin::Inferred
                            },
                        });
                        self.new_edge_label.clear();
                        self.new_edge_exit.clear();
                        self.new_edge_loop = false;
                        dirty = true;
                    }

                    ui.separator();
                    ui.strong("实现映射（跨版本跳转到具体基线 / 脚本 / 代码）");
                    let mappings: Vec<ImplMapping> = mm
                        .mappings
                        .iter()
                        .filter(|m| m.node_id == sel_id)
                        .cloned()
                        .collect();
                    if mappings.is_empty() {
                        badge(ui, "未映射（尚无实现）", palette.muted, palette.bg);
                    } else {
                        for m in mappings {
                            egui::Frame::new()
                                .fill(palette.bg)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(8)
                                .show(ui, |ui| {
                                    let bname = db
                                        .baselines
                                        .get(&m.baseline_id)
                                        .map(|b| b.name.as_str())
                                        .unwrap_or(&m.baseline_id);
                                    let vlabel = db
                                        .versions
                                        .get(&m.version_id)
                                        .and_then(|v| v.label.as_deref())
                                        .unwrap_or(&m.version_id);
                                    ui.label(RichText::new(format!("{bname} · {vlabel}")).strong());
                                    ui.small(m.target.label());
                                    if !m.note.is_empty() {
                                        ui.small(&m.note);
                                    }
                                    ui.horizontal(|ui| {
                                        let lin = match &m.target {
                                            ImplTarget::Component { lineage_id } => Some(lineage_id.clone()),
                                            _ => None,
                                        };
                                        if ui.small_button("跳到实现 →").clicked() {
                                            jump = Some(JumpTarget::BaselineComponent {
                                                baseline_id: m.baseline_id.clone(),
                                                version_id: m.version_id.clone(),
                                                lineage_id: lin,
                                            });
                                        }
                                        if id_pill(ui, &m.version_id).clicked() {
                                            jump = Some(JumpTarget::BaselineComponent {
                                                baseline_id: m.baseline_id.clone(),
                                                version_id: m.version_id.clone(),
                                                lineage_id: None,
                                            });
                                        }
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    }

                    // 新增映射表单
                    let baselines: Vec<_> = db.baselines.values().collect();
                    if !baselines.is_empty() {
                        ui.add_space(4.0);
                        ui.collapsing("＋ 新增实现映射", |ui| {
                            self.map_baseline_idx = self.map_baseline_idx.min(baselines.len() - 1);
                            let bl = baselines[self.map_baseline_idx];
                            egui::ComboBox::from_id_salt("mm_map_bl")
                                .selected_text(&bl.name)
                                .show_ui(ui, |ui| {
                                    for (i, b) in baselines.iter().enumerate() {
                                        ui.selectable_value(&mut self.map_baseline_idx, i, &b.name);
                                    }
                                });
                            let versions: Vec<_> = db
                                .versions
                                .values()
                                .filter(|v| v.baseline_id.as_deref() == Some(bl.id.as_str()))
                                .collect();
                            if !versions.is_empty() {
                                self.map_version_idx = self.map_version_idx.min(versions.len() - 1);
                                let ver = versions[self.map_version_idx];
                                egui::ComboBox::from_id_salt("mm_map_ver")
                                    .selected_text(ver.label.as_deref().unwrap_or(&ver.id))
                                    .show_ui(ui, |ui| {
                                        for (i, v) in versions.iter().enumerate() {
                                            ui.selectable_value(
                                                &mut self.map_version_idx,
                                                i,
                                                v.label.as_deref().unwrap_or(&v.id),
                                            );
                                        }
                                    });
                                let target_kinds = ["基线组件 (lin_)", "脚本条件", "代码位置", "服务调用"];
                                egui::ComboBox::from_id_salt("mm_map_tk")
                                    .selected_text(target_kinds[self.map_target_kind])
                                    .show_ui(ui, |ui| {
                                        for (i, label) in target_kinds.iter().enumerate() {
                                            ui.selectable_value(&mut self.map_target_kind, i, *label);
                                        }
                                    });
                                if self.map_target_kind == 0 {
                                    let comps: Vec<_> = db
                                        .snapshot_of_version(&ver.id)
                                        .map(|s| s.components.as_slice())
                                        .unwrap_or(&[])
                                        .iter()
                                        .collect();
                                    egui::ComboBox::from_id_salt("mm_map_lin")
                                        .selected_text(if self.map_target_lin.is_empty() {
                                            "选择组件"
                                        } else {
                                            &self.map_target_lin
                                        })
                                        .show_ui(ui, |ui| {
                                            for c in comps {
                                                ui.selectable_value(
                                                    &mut self.map_target_lin,
                                                    c.lineage_id.clone(),
                                                    format!("{} ({})", c.title, c.lineage_id),
                                                );
                                            }
                                        });
                                } else {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.map_target_path)
                                            .hint_text("文件/脚本/接口路径"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.map_target_detail)
                                            .hint_text("函数符号或说明"),
                                    );
                                }
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.map_note)
                                        .hint_text("映射备注"),
                                );
                                if ui.button("保存映射").clicked() {
                                    let target = match self.map_target_kind {
                                        0 if !self.map_target_lin.is_empty() => {
                                            Some(ImplTarget::Component {
                                                lineage_id: self.map_target_lin.clone(),
                                            })
                                        }
                                        1 if !self.map_target_path.trim().is_empty() => {
                                            Some(ImplTarget::Script {
                                                path: self.map_target_path.trim().to_owned(),
                                                detail: self.map_target_detail.trim().to_owned(),
                                            })
                                        }
                                        2 if !self.map_target_path.trim().is_empty() => {
                                            Some(ImplTarget::Code {
                                                code_ref: CodeRef {
                                                    repo: bl.name.clone(),
                                                    commit: ver.commit.clone(),
                                                    file: self.map_target_path.trim().to_owned(),
                                                    symbol: self.map_target_detail.trim().to_owned(),
                                                    line: 1,
                                                },
                                            })
                                        }
                                        3 if !self.map_target_path.trim().is_empty() => {
                                            Some(ImplTarget::Service {
                                                endpoint: self.map_target_path.trim().to_owned(),
                                                detail: self.map_target_detail.trim().to_owned(),
                                            })
                                        }
                                        _ => None,
                                    };
                                    if let Some(target) = target {
                                        mm.mappings.push(ImplMapping {
                                            id: format!("map_{}", now_ms() % 1_000_000),
                                            node_id: sel_id.clone(),
                                            baseline_id: bl.id.clone(),
                                            version_id: ver.id.clone(),
                                            target,
                                            note: self.map_note.trim().to_owned(),
                                        });
                                        self.map_note.clear();
                                        dirty = true;
                                    }
                                }
                            }
                        });
                    }
                });
            });

            if dirty {
                mm.updated_at = now_ms();
                let cmd = Command::new(db, "更新方法与流程图", vec![Change::put(db, mm)]);
                submit(db, cmd)?;
            }
            Ok(())
        })
        .inner?;

        Ok(jump)
    }
}
