//! M2a / 架构学习升级 · 方法与流程：
//! - 无限平移/缩放画布 + 可折叠左右栏（默认收起右栏，大画布阅读架构）
//! - 多层级嵌套下钻（双击进入子流程/子模块，顶部面包屑逐层返回）
//! - 节点直接挂载代码位置 `code_ref` 与本地源码片段预览 + 双向基线实现映射
//! - 明确交互提示：悬停手型光标与提示、无下层节点双击时给出原因与一键操作

use super::graph_canvas::{paint_interactive_card, GraphCamera};
use super::source_code;
use super::{badge, id_pill, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Frame, Rect, RichText, Sense, Stroke, Ui};
use rc_core::{
    new_id, now_ms, CodeRef, Db, Id, ImplMapping, ImplTarget, Kind, MethodEdge, MethodMap,
    MethodMapKind, MethodNode, MethodNodeKind, Pos, ProvenanceOrigin,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

const NODE_SIZE: egui::Vec2 = vec2(174.0, 82.0);

pub struct MethodMapsState {
    pub selected_map: Option<Id>,
    pub selected_node: Option<Id>,
    pub current_parent: Option<Id>,
    pub project_root: Option<PathBuf>,
    pub show_left: bool,
    pub show_right: bool,
    pub status_hint: Option<String>,
    camera: GraphCamera,
    last_view_key: (Option<Id>, Option<Id>),
    new_map_title: String,
    new_map_kind: MethodMapKind,
    new_node_title: String,
    new_node_kind: MethodNodeKind,
    new_edge_to: String,
    new_edge_label: String,
    new_edge_loop: bool,
    new_edge_exit: String,
    // 节点编辑缓冲
    edit_node_id: Option<Id>,
    edit_title: String,
    edit_summary: String,
    edit_exit: String,
    edit_source: Option<rc_core::SourceRef>,
    edit_locator: String,
    edit_code: source_code::Draft,
    // 映射表单
    map_baseline_idx: usize,
    map_version_idx: usize,
    map_target_kind: usize, // 0=Component, 1=Script, 2=Code, 3=Service
    map_target_lin: String,
    map_line: u32,
    map_target_path: String,
    map_target_detail: String,
    map_note: String,
    drag_node: Option<(Id, Pos)>,
}

impl Default for MethodMapsState {
    fn default() -> Self {
        Self {
            selected_map: None,
            selected_node: None,
            current_parent: None,
            project_root: None,
            show_left: true,
            show_right: false,
            status_hint: None,
            camera: GraphCamera::default(),
            last_view_key: (None, None),
            new_map_title: String::new(),
            new_map_kind: MethodMapKind::Hybrid,
            new_node_title: String::new(),
            new_node_kind: MethodNodeKind::Module,
            new_edge_to: String::new(),
            new_edge_label: String::new(),
            new_edge_loop: false,
            new_edge_exit: String::new(),
            edit_node_id: None,
            edit_title: String::new(),
            edit_summary: String::new(),
            edit_exit: String::new(),
            edit_source: None,
            edit_locator: String::new(),
            edit_code: source_code::Draft::default(),
            map_baseline_idx: 0,
            map_version_idx: 0,
            map_target_kind: 0,
            map_target_lin: String::new(),
            map_line: 1,
            map_target_path: String::new(),
            map_target_detail: String::new(),
            map_note: String::new(),
            drag_node: None,
        }
    }
}

impl MethodMapsState {
    pub fn set_project_root(&mut self, root: PathBuf) {
        self.project_root = Some(root);
    }

    pub fn focus(&mut self, map_id: &str, node_id: &str) {
        // 同一张图内也可能从别的组件反查到完全不同的子层。
        self.last_view_key = (None, None);
        self.edit_node_id = None;
        self.selected_map = Some(map_id.to_owned());
        if node_id.is_empty() {
            self.selected_node = None;
            self.current_parent = None;
        } else {
            self.selected_node = Some(node_id.to_owned());
            self.show_right = true;
        }
        self.status_hint = None;
        self.camera.request_fit();
    }

    fn sync_edit_buffers(&mut self, node: &MethodNode) {
        if self.edit_node_id.as_deref() != Some(node.id.as_str()) {
            self.edit_node_id = Some(node.id.clone());
            self.edit_source = node.source_ref.clone();
            self.edit_locator = node.source_ref.as_ref().and_then(|s| s.locator.clone()).unwrap_or_default();
            self.map_target_lin.clear();
            self.map_target_path.clear();
            self.map_target_detail.clear();
            self.map_line = 1;
            self.map_note.clear();
            self.new_edge_to.clear();
            self.edit_title = node.title.clone();
            self.edit_summary = node.summary.clone();
            self.edit_exit = node.exit_condition.clone().unwrap_or_default();
            self.edit_code = source_code::Draft::from_ref(node.code_ref.as_ref());
        }
    }

    /// 计算当前层的面包屑路径（根 -> ... -> current_parent）。
    fn breadcrumb_chain<'a>(&self, mm: &'a MethodMap) -> Vec<&'a MethodNode> {
        let mut chain = Vec::new();
        let mut cur = self.current_parent.as_deref();
        let mut guard = 0;
        while let Some(id) = cur {
            if guard > 16 {
                break;
            }
            guard += 1;
            if let Some(n) = mm.nodes.iter().find(|x| x.id == id) {
                chain.push(n);
                cur = n.parent_id.as_deref();
            } else {
                break;
            }
        }
        chain.reverse();
        chain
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
            self.current_parent = None;
            self.selected_node = None;
            self.camera.request_fit();
        }

        // 顶部精简工具栏：侧栏折叠开关 + 新建图
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            let left_btn = if self.show_left {
                "◂ 收起列表"
            } else {
                "▸ 图列表"
            };
            if ui
                .button(left_btn)
                .on_hover_text("折叠/展开左侧架构图列表以扩大画布")
                .clicked()
            {
                self.show_left = !self.show_left;
            }
            let right_btn = if self.show_right {
                "收起详情 ▸"
            } else {
                "◂ 节点详情与代码"
            };
            if ui
                .button(right_btn)
                .on_hover_text("折叠/展开右侧代码预览与实现映射面板")
                .clicked()
            {
                self.show_right = !self.show_right;
            }
            if ui
                .small_button(if !self.show_left && !self.show_right {
                    "退出专注画布"
                } else {
                    "专注大画布"
                })
                .on_hover_text("一键隐藏两侧边栏，全宽浏览架构图")
                .clicked()
            {
                if !self.show_left && !self.show_right {
                    self.show_left = true;
                } else {
                    self.show_left = false;
                    self.show_right = false;
                }
            }
            ui.separator();
            ui.label(theme::text("抽象架构与方法流程", theme::TITLE).strong());
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.new_map_title)
                    .hint_text("新图名称，如：多跳检索架构")
                    .desired_width(175.0),
            );
            egui::ComboBox::from_id_salt("mm_new_kind")
                .selected_text(self.new_map_kind.label())
                .show_ui(ui, |ui| {
                    for k in [
                        MethodMapKind::Hybrid,
                        MethodMapKind::Architecture,
                        MethodMapKind::Flowchart,
                    ] {
                        ui.selectable_value(&mut self.new_map_kind, k, k.label());
                    }
                });
            if ui.button("＋ 新建图").clicked() {
                let title = if self.new_map_title.trim().is_empty() {
                    "新架构与流程图".to_owned()
                } else {
                    self.new_map_title.trim().to_owned()
                };
                let now = now_ms();
                let mm = MethodMap {
                    id: new_id(Kind::MethodMap),
                    title,
                    kind: self.new_map_kind,
                    baseline_id: None,
                    version_id: None,
                    paper_ids: vec![],
                    solution_ids: vec![],
                    nodes: vec![
                        MethodNode {
                            id: format!("mn_{}", now % 100000),
                            parent_id: None,
                            title: "输入层".into(),
                            kind: MethodNodeKind::Start,
                            summary: String::new(),
                            origin: ProvenanceOrigin::Unspecified,
                            source_ref: None,
                            code_ref: None,
                            exit_condition: None,
                            pos: Pos::new(40., 80.),
                        },
                        MethodNode {
                            id: format!("mn_{}", (now + 1) % 100000),
                            parent_id: None,
                            title: "核心模块".into(),
                            kind: MethodNodeKind::Module,
                            summary: String::new(),
                            origin: ProvenanceOrigin::Inferred,
                            source_ref: None,
                            code_ref: None,
                            exit_condition: None,
                            pos: Pos::new(280., 80.),
                        },
                    ],
                    edges: vec![],
                    mappings: vec![],
                    created_at: now,
                    updated_at: now,
                };
                let id = mm.id.clone();
                let cmd = Command::new(db, "新建方法与架构图", vec![Change::put(db, mm)]);
                submit(db, cmd)?;
                self.selected_map = Some(id);
                self.selected_node = None;
                self.current_parent = None;
                self.new_map_title.clear();
                self.camera.request_fit();
            }
            Ok(())
        })
        .inner?;
        ui.add_space(4.0);

        // 动态计算三栏宽度（折叠后释放给中间无限画布）
        let total_w = ui.available_width();
        let left_w = if self.show_left { 188.0 } else { 0.0 };
        let right_w = if self.show_right { 320.0 } else { 0.0 };
        let sep_w = (if self.show_left { 12.0 } else { 0.0 })
            + (if self.show_right { 12.0 } else { 0.0 });
        let center_w = (total_w - left_w - right_w - sep_w).max(320.0);

        ui.horizontal_top(|ui| -> Result<(), String> {
            // 左栏：图列表（可折叠）
            if self.show_left {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    egui::ScrollArea::vertical()
                        .id_salt("mm_left_list")
                        .show(ui, |ui| {
                            ui.strong("架构与流程图列表");
                            ui.add_space(4.0);
                            if db.method_maps.is_empty() {
                                ui.weak("尚未创建；可直接新建架构图或流程图，无需先建基线。");
                            }
                            for mm in db.method_maps.values() {
                                let selected =
                                    self.selected_map.as_deref() == Some(mm.id.as_str());
                                let warn_cnt = mm.unspecified_loop_exits().len();
                                let label = if warn_cnt > 0 {
                                    format!("{}  ⚠{}", mm.title, warn_cnt)
                                } else {
                                    mm.title.clone()
                                };
                                if ui.selectable_label(selected, label).clicked() {
                                    self.selected_map = Some(mm.id.clone());
                                    self.edit_node_id = None;
                                    self.current_parent = None;
                                    self.selected_node = None;
                                    self.status_hint = None;
                                    self.camera.request_fit();
                                }
                                let mut meta = format!(
                                    "{} · {} 节点 · {} 实现",
                                    mm.kind.label(),
                                    mm.nodes.len(),
                                    mm.mappings.len()
                                );
                                if let Some(bid) = &mm.baseline_id {
                                    let bname = db
                                        .baselines
                                        .get(bid)
                                        .map(|b| b.name.as_str())
                                        .unwrap_or(bid.as_str());
                                    meta.push_str(&format!(" · {bname}"));
                                }
                                ui.small(meta);
                                ui.add_space(4.0);
                            }
                        });
                });
                ui.separator();
            }

            let Some(map_id) = self.selected_map.clone() else {
                ui.vertical(|ui| {
                    ui.weak("请选择或新建一张方法与架构图。");
                });
                return Ok(());
            };
            let Some(mut mm) = db.method_maps.get(&map_id).cloned() else {
                return Ok(());
            };
            let mut dirty = false;

            // 若聚焦的节点位于某个子层，自动定位到其父层
            if let Some(sel) = &self.selected_node {
                if let Some(n) = mm.nodes.iter().find(|x| &x.id == sel) {
                    if self.last_view_key.0.as_deref() != Some(map_id.as_str()) {
                        self.current_parent = n.parent_id.clone();
                    }
                }
            }
            // 确保 current_parent 仍然有效
            if let Some(pid) = &self.current_parent {
                if !mm.nodes.iter().any(|n| &n.id == pid) {
                    self.current_parent = None;
                }
            }
            let view_key = (Some(map_id.clone()), self.current_parent.clone());
            if self.last_view_key != view_key {
                self.last_view_key = view_key;
                self.camera.request_fit();
            }

            // 中栏：面包屑 + 关联基线/文献胶囊 + 无限画布 + 底部快捷操作
            ui.vertical(|ui| {
                ui.set_width(center_w);

                // 第 1 行：图标题 + 关联基线/版本 + 关联文献/方案
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&mm.title);
                    badge(ui, mm.kind.label(), palette.flow, palette.flow_bg);
                    if let Some(bid) = &mm.baseline_id {
                        let bname = db
                            .baselines
                            .get(bid)
                            .map(|b| b.name.as_str())
                            .unwrap_or(bid.as_str());
                        let vid = mm
                            .version_id
                            .clone()
                            .or_else(|| {
                                db.baselines
                                    .get(bid)
                                    .and_then(|b| b.root_version_id.clone())
                            })
                            .unwrap_or_default();
                        let name = if vid.is_empty() { bname.to_owned() } else { super::version_label(db, &vid) };
                        if ui
                            .add_enabled(!vid.is_empty(), egui::Button::new(format!("对应基线 · {name} →")).small())
                            .on_disabled_hover_text("尚未绑定具体版本")
                            .on_hover_text("跳转到该抽象架构对应的具体基线版本结构")
                            .clicked()
                            && !vid.is_empty()
                        {
                            jump = Some(JumpTarget::BaselineComponent {
                                baseline_id: bid.clone(),
                                version_id: vid,
                                lineage_id: None,
                            });
                        }
                    }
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

                // 第 2 行：层级面包屑导航（顶层架构 › 子模块 › ...）
                let crumbs = self.breadcrumb_chain(&mm);
                let mut next_parent: Option<Option<Id>> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("层级：")
                            .size(theme::META)
                            .color(palette.muted),
                    );
                    let at_root = self.current_parent.is_none();
                    if ui
                        .selectable_label(at_root, "顶层架构")
                        .on_hover_text("返回顶层架构视图")
                        .clicked()
                    {
                        next_parent = Some(None);
                    }
                    for (i, node) in crumbs.iter().enumerate() {
                        ui.label(RichText::new("›").color(palette.muted));
                        let is_last = i + 1 == crumbs.len();
                        if ui.selectable_label(is_last, &node.title).clicked() && !is_last {
                            next_parent = Some(Some(node.id.clone()));
                        }
                    }
                    if let Some(last) = crumbs.last() {
                        ui.separator();
                        if ui.small_button("↑ 返回上层").clicked() {
                            next_parent = Some(last.parent_id.clone());
                        }
                    }
                    ui.separator();
                    ui.label(
                        RichText::new("提示：拖拽空白平移 · 双指/⌘滚轮缩放 · 双击模块进入子层")
                            .size(theme::CAPTION)
                            .color(palette.muted),
                    );
                });
                if let Some(target_p) = next_parent {
                    self.current_parent = target_p;
                    self.status_hint = None;
                    self.camera.request_fit();
                }

                // 回路退出条件未说明警示
                let unspec = mm.unspecified_loop_exits();
                if !unspec.is_empty() {
                    ui.add_space(3.0);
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

                // 非阻塞交互反馈条（解释为什么点击/双击没下钻，并给出一键操作！）
                if let Some(hint) = self.status_hint.clone() {
                    ui.add_space(3.0);
                    Frame::new()
                        .fill(palette.flow_bg)
                        .stroke(Stroke::new(1.0, palette.flow))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(&hint)
                                        .size(theme::SMALL)
                                        .color(palette.ink),
                                );
                                if let Some(sel_id) = self.selected_node.clone() {
                                    if ui
                                        .small_button("＋ 进入并新建子模块")
                                        .clicked()
                                    {
                                        let now = now_ms();
                                        let child = MethodNode {
                                            id: format!("mn_{}", now),
                                            parent_id: Some(sel_id.clone()),
                                            title: "新子模块".into(),
                                            kind: MethodNodeKind::Module,
                                            summary: String::new(),
                                            origin: ProvenanceOrigin::Inferred,
                                            source_ref: None,
                                            code_ref: None,
                                            exit_condition: None,
                                            pos: Pos::new(60., 80.),
                                        };
                                        let cid = child.id.clone();
                                        mm.nodes.push(child);
                                        self.current_parent = Some(sel_id.clone());
                                        self.selected_node = Some(cid);
                                        self.show_right = true;
                                        self.status_hint = None;
                                        self.camera.request_fit();
                                        dirty = true;
                                    }
                                    if let Some(m) =
                                        mm.mappings.iter().find(|m| m.node_id == sel_id)
                                    {
                                        if ui.small_button("跳到对应基线实现 →").clicked() {
                                            let lin = match &m.target {
                                                ImplTarget::Component { lineage_id } => {
                                                    Some(lineage_id.clone())
                                                }
                                                _ => None,
                                            };
                                            jump = Some(JumpTarget::BaselineComponent {
                                                baseline_id: m.baseline_id.clone(),
                                                version_id: m.version_id.clone(),
                                                lineage_id: lin,
                                            });
                                        }
                                    }
                                }
                                if ui.small_button("关闭提示").clicked() {
                                    self.status_hint = None;
                                }
                            });
                        });
                }

                ui.add_space(4.0);

                // 筛出当前层级的可见节点与子节点计数
                let mut child_counts: BTreeMap<Id, usize> = BTreeMap::new();
                for n in &mm.nodes {
                    if let Some(pid) = &n.parent_id {
                        *child_counts.entry(pid.clone()).or_default() += 1;
                    }
                }
                let visible_indices: Vec<usize> = mm
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.parent_id == self.current_parent)
                    .map(|(i, _)| i)
                    .collect();

                let canvas_h = (ui.available_height() - 48.0).max(340.0);
                let (rect, bg_resp) = ui.allocate_exact_size(
                    vec2(center_w, canvas_h),
                    Sense::click_and_drag(),
                );

                let layout_nodes: Vec<(Pos, egui::Vec2)> = visible_indices
                    .iter()
                    .map(|&i| (mm.nodes[i].pos, NODE_SIZE))
                    .collect();
                if self.camera.needs_fit {
                    self.camera.fit_nodes(rect, &layout_nodes);
                }

                let painter = ui.painter().with_clip_rect(rect);
                self.camera.draw_background(&painter, rect, &palette);

                // 预先计算当前层每个节点的屏幕矩形
                let mut node_rects: BTreeMap<Id, Rect> = BTreeMap::new();
                for &idx in &visible_indices {
                    let nid = &mm.nodes[idx].id;
                    let pos = self
                        .drag_node
                        .as_ref()
                        .filter(|(id, _)| id == nid)
                        .map(|(_, p)| *p)
                        .unwrap_or(mm.nodes[idx].pos);
                    node_rects.insert(nid.clone(), self.camera.node_rect(rect, pos, NODE_SIZE));
                }

                // 空子层引导提示
                if visible_indices.is_empty() {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "当前层级尚无子模块，可在下方「＋ 添加节点」直接构建该模块内部结构",
                        FontId::proportional(theme::BODY),
                        palette.muted,
                    );
                }

                // 绘制连线（含条件分支与回路退出标注）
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
                        let y = p0.y.max(p3.y) + 56.0 * self.camera.zoom;
                        (pos2(p0.x, y), pos2(p3.x, y))
                    } else {
                        let mx = (p0.x + p3.x) * 0.5;
                        (pos2(mx, p0.y), pos2(mx, p3.y))
                    };
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [p0, p1, p2, p3],
                        false,
                        egui::Color32::TRANSPARENT,
                        Stroke::new(
                            (if e.is_loop { 2.0 } else { 1.6 }) * self.camera.zoom.clamp(0.7, 1.4),
                            color,
                        ),
                    ));
                    painter.circle_filled(p3, 3.8 * self.camera.zoom.clamp(0.7, 1.4), color);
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
                            FontId::proportional((theme::META * self.camera.zoom).clamp(9.0, 15.0)),
                            color,
                        );
                        let bg = Rect::from_center_size(mid, galley.size() + vec2(8.0, 4.0));
                        painter.rect_filled(bg, CornerRadius::same(4), palette.panel);
                        painter.galley(bg.min + vec2(4.0, 2.0), galley, color);
                    }
                }

                // 绘制节点 + 悬停抬起 + 单击选中展开详情 + 双击下钻或清晰说明
                let mut any_node_hovered = false;
                let mut drill_into: Option<Id> = None;
                for &idx in &visible_indices {
                    let nid = mm.nodes[idx].id.clone();
                    let r = node_rects[&nid];
                    if !rect.intersects(r) {
                        continue;
                    }
                    let selected = self.selected_node.as_deref() == Some(nid.as_str());
                    let c_cnt = child_counts.get(&nid).copied().unwrap_or(0);
                    let mapped_cnt = mm.mappings.iter().filter(|m| m.node_id == nid).count();
                    let has_code = mm.nodes[idx].code_ref.is_some();

                    let hit = ui.interact(
                        r.intersect(rect),
                        ui.scope_id().with(("mm_node", &mm.id, &nid)),
                        Sense::click_and_drag(),
                    );
                    let hovered = hit.hovered();
                    let dragging = hit.dragged();
                    if hovered || dragging {
                        any_node_hovered = true;
                        ui.ctx().set_cursor_icon(if dragging {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::PointingHand
                        });
                    }

                    let draw_r = paint_interactive_card(
                        &painter,
                        r,
                        self.camera.zoom,
                        selected,
                        hovered,
                        dragging,
                        &palette,
                    );
                    // 判断节点用淡紫底区分，有子层的模块左边缘给一条主题色竖条提示“可下钻”
                    if mm.nodes[idx].kind == MethodNodeKind::Decision {
                        painter.rect_filled(
                            draw_r.shrink(1.5),
                            CornerRadius::same((8.0 * self.camera.zoom).round() as u8),
                            palette.hyp_bg,
                        );
                    }
                    if c_cnt > 0 {
                        let accent = Rect::from_min_size(
                            draw_r.min + vec2(2.0, 6.0 * self.camera.zoom),
                            vec2(3.5 * self.camera.zoom, draw_r.height() - 12.0 * self.camera.zoom),
                        );
                        painter.rect_filled(accent, CornerRadius::same(2), palette.flow);
                    }

                    let z = self.camera.zoom;
                    let pad_x = 12.0 * z;
                    painter.text(
                        draw_r.min + vec2(pad_x, 8.0 * z),
                        Align2::LEFT_TOP,
                        &mm.nodes[idx].title,
                        FontId::proportional((theme::BODY * z).clamp(10.0, 18.0)),
                        palette.ink,
                    );
                    let line2 = if let Some(cr) = &mm.nodes[idx].code_ref {
                        source_code::compact(cr)
                    } else {
                        format!(
                            "{} · {}",
                            mm.nodes[idx].kind.label(),
                            mm.nodes[idx].origin.label()
                        )
                    };
                    painter.text(
                        draw_r.min + vec2(pad_x, 30.0 * z),
                        Align2::LEFT_TOP,
                        line2,
                        FontId::proportional((theme::CAPTION * z).clamp(9.0, 14.0)),
                        if has_code { palette.flow } else { palette.muted },
                    );
                    let line3 = if c_cnt > 0 {
                        format!("▸ 含 {c_cnt} 子模块 · 双击下钻")
                    } else if mapped_cnt > 0 {
                        format!("● 已映射 {mapped_cnt} 处实现")
                    } else {
                        "单击看代码 · 双击建子层".into()
                    };
                    painter.text(
                        draw_r.min + vec2(pad_x, 52.0 * z),
                        Align2::LEFT_TOP,
                        line3,
                        FontId::proportional((theme::CAPTION * z).clamp(9.0, 14.0)),
                        if c_cnt > 0 {
                            palette.flow
                        } else if mapped_cnt > 0 {
                            palette.ok
                        } else {
                            palette.subtle
                        },
                    );

                    // 悬停说明（彻底解决“点不动也不知道为什么”）
                    let tip = if c_cnt > 0 {
                        format!(
                            "「{}」包含 {} 个内部子模块。\n单击：右侧查看代码与实现映射\n双击：进入下一层结构",
                            mm.nodes[idx].title, c_cnt
                        )
                    } else {
                        format!(
                            "「{}」目前是最底层节点（无下级子模块）。\n单击：打开右侧编辑代码位置与实现映射\n双击：查看原因或直接为其新建子层",
                            mm.nodes[idx].title
                        )
                    };
                    hit.clone().on_hover_text(tip);

                    if hit.double_clicked() {
                        self.selected_node = Some(nid.clone());
                        if c_cnt > 0 {
                            drill_into = Some(nid.clone());
                            self.status_hint = None;
                        } else {
                            self.show_right = true;
                            self.status_hint = Some(format!(
                                "「{}」当前没有下级子模块，因此双击未展开子层；已在右侧打开其代码与实现映射，你也可以点击「＋ 进入并新建子模块」继续向下拆分。",
                                mm.nodes[idx].title
                            ));
                        }
                    } else if hit.clicked() {
                        self.selected_node = Some(nid.clone());
                        self.show_right = true;
                        self.status_hint = None;
                    }
                    if dragging {
                        let d = hit.total_drag_delta().unwrap_or_default() / self.camera.zoom.max(0.1);
                        let np = Pos::new(mm.nodes[idx].pos.x + d.x, mm.nodes[idx].pos.y + d.y);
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

                if let Some(target_id) = drill_into {
                    self.current_parent = Some(target_id);
                    self.camera.request_fit();
                }

                if !any_node_hovered {
                    self.camera.handle_interaction(ui, rect, &bg_resp);
                }
                self.camera
                    .show_controls(ui, rect, &layout_nodes, &palette);

                // 底部快捷添加当前层节点
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_node_title)
                            .hint_text(if self.current_parent.is_some() {
                                "在当前子层新增模块/步骤"
                            } else {
                                "在顶层新增模块/步骤"
                            })
                            .desired_width(170.0),
                    );
                    egui::ComboBox::from_id_salt("mm_node_kind")
                        .selected_text(self.new_node_kind.label())
                        .show_ui(ui, |ui| {
                            for k in [
                                MethodNodeKind::Module,
                                MethodNodeKind::Step,
                                MethodNodeKind::Decision,
                                MethodNodeKind::Start,
                                MethodNodeKind::End,
                            ] {
                                ui.selectable_value(&mut self.new_node_kind, k, k.label());
                            }
                        });
                    if ui.button("＋ 添加到当前层").clicked()
                        && !self.new_node_title.trim().is_empty()
                    {
                        let sib = visible_indices.len();
                        let n = MethodNode {
                            id: format!("mn_{}", now_ms()),
                            parent_id: self.current_parent.clone(),
                            title: self.new_node_title.trim().to_owned(),
                            kind: self.new_node_kind,
                            summary: String::new(),
                            origin: ProvenanceOrigin::Inferred,
                            source_ref: None,
                            code_ref: None,
                            exit_condition: None,
                            pos: Pos::new(
                                40. + (sib % 4) as f32 * 220.,
                                60. + (sib / 4) as f32 * 116.,
                            ),
                        };
                        self.selected_node = Some(n.id.clone());
                        self.show_right = true;
                        mm.nodes.push(n);
                        mm.updated_at = now_ms();
                        self.new_node_title.clear();
                        dirty = true;
                    }
                });
            });

            // 右栏：节点详情、层级操作、源码预览与基线实现映射（可折叠）
            if self.show_right {
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    egui::ScrollArea::vertical()
                        .id_salt("mm_right_inspector")
                        .show(ui, |ui| {
                            // 图级绑定：将此抽象架构图绑定到指定基线/版本
                            ui.collapsing("图属性与关联基线", |ui| {
                                let cur_bl = mm
                                    .baseline_id
                                    .as_deref()
                                    .and_then(|id| db.baselines.get(id))
                                    .map(|b| b.name.as_str())
                                    .unwrap_or("未绑定基线");
                                let mut chosen_bl = mm.baseline_id.clone();
                                egui::ComboBox::from_id_salt("mm_bind_bl")
                                    .selected_text(cur_bl)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut chosen_bl, None, "不绑定基线");
                                        for b in db.baselines.values() {
                                            ui.selectable_value(
                                                &mut chosen_bl,
                                                Some(b.id.clone()),
                                                &b.name,
                                            );
                                        }
                                    });
                                if chosen_bl != mm.baseline_id {
                                    mm.baseline_id = chosen_bl.clone();
                                    mm.version_id = chosen_bl
                                        .as_deref()
                                        .and_then(|id| db.baselines.get(id))
                                        .and_then(|b| b.root_version_id.clone());
                                    dirty = true;
                                }
                                if let Some(bid) = &mm.baseline_id {
                                    let vers: Vec<_> = db
                                        .versions
                                        .values()
                                        .filter(|v| v.baseline_id.as_deref() == Some(bid.as_str()))
                                        .collect();
                                    let cur_v = mm
                                        .version_id
                                        .as_deref()
                                        .and_then(|id| db.versions.get(id))
                                        .and_then(|v| v.label.as_deref())
                                        .unwrap_or("选择对应版本");
                                    let mut chosen_v = mm.version_id.clone();
                                    egui::ComboBox::from_id_salt("mm_bind_ver")
                                        .selected_text(cur_v)
                                        .show_ui(ui, |ui| {
                                            for v in vers {
                                                ui.selectable_value(
                                                    &mut chosen_v,
                                                    Some(v.id.clone()),
                                                    v.label.as_deref().unwrap_or(&v.id),
                                                );
                                            }
                                        });
                                    if chosen_v != mm.version_id {
                                        mm.version_id = chosen_v;
                                        dirty = true;
                                    }
                                }
                            });
                            ui.separator();

                            let Some(sel_id) = self.selected_node.clone() else {
                                ui.weak("单击画布上的模块/步骤，在此查看源码、层级与基线实现映射。");
                                return;
                            };
                            let Some(nidx) = mm.nodes.iter().position(|n| n.id == sel_id) else {
                                ui.weak("节点已不存在。");
                                return;
                            };
                            let node_snapshot = mm.nodes[nidx].clone();
                            self.sync_edit_buffers(&node_snapshot);

                            let c_cnt = mm
                                .nodes
                                .iter()
                                .filter(|n| n.parent_id.as_deref() == Some(sel_id.as_str()))
                                .count();

                            ui.horizontal_wrapped(|ui| {
                                ui.strong(format!("模块：{}", node_snapshot.title));
                                badge(
                                    ui,
                                    node_snapshot.kind.label(),
                                    palette.flow,
                                    palette.flow_bg,
                                );
                            });

                            // 层级下钻按钮
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if c_cnt > 0 {
                                    if ui
                                        .button(format!("▸ 进入内部子层（{c_cnt} 个子模块）"))
                                        .clicked()
                                    {
                                        self.current_parent = Some(sel_id.clone());
                                        self.status_hint = None;
                                        self.camera.request_fit();
                                    }
                                } else if ui.button("＋ 为此节点创建子层").clicked() {
                                    let now = now_ms();
                                    let child = MethodNode {
                                        id: format!("mn_{}", now),
                                        parent_id: Some(sel_id.clone()),
                                        title: format!("{} · 子步骤 1", node_snapshot.title),
                                        kind: MethodNodeKind::Module,
                                        summary: String::new(),
                                        origin: ProvenanceOrigin::Inferred,
                                        source_ref: None,
                                        code_ref: node_snapshot.code_ref.clone(),
                                        exit_condition: None,
                                        pos: Pos::new(60., 80.),
                                    };
                                    let cid = child.id.clone();
                                    mm.nodes.push(child);
                                    self.current_parent = Some(sel_id.clone());
                                    self.selected_node = Some(cid);
                                    self.camera.request_fit();
                                    dirty = true;
                                }
                            });

                            ui.separator();
                            // 基本属性编辑
                            ui.horizontal(|ui| {
                                ui.label("名称");
                                ui.text_edit_singleline(&mut self.edit_title);
                            });
                            let mut edit_origin = mm.nodes[nidx].origin;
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
                                            if ui
                                                .selectable_value(&mut edit_origin, o, o.label())
                                                .clicked()
                                            {
                                                mm.nodes[nidx].origin = edit_origin;
                                                dirty = true;
                                            }
                                        }
                                    });
                            });
                            ui.collapsing("原文定位 · 页码、图或公式", |ui| {
                                let current = self.edit_source.as_ref().map(|s| s.path.as_str())
                                    .unwrap_or("选择已导入的材料");
                                egui::ComboBox::from_id_salt("mm_node_source")
                                    .selected_text(current)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.edit_source, None, "清除材料关联");
                                        for material in db.materials.values().chain(space_db.materials.values()) {
                                            let source = rc_core::SourceRef {
                                                material_id: material.id.clone(),
                                                snapshot_hash: material.snapshot_hash.clone(),
                                                path: material.path.clone(),
                                                locator: None,
                                            };
                                            let selected = self.edit_source.as_ref().is_some_and(|s|
                                                s.material_id == material.id && s.snapshot_hash == material.snapshot_hash);
                                            if ui.selectable_label(selected, &material.path).clicked() {
                                                self.edit_source = Some(source);
                                            }
                                        }
                                    });
                                if let Some(source) = &self.edit_source {
                                    ui.small(format!("材料 · {}", source.path));
                                    ui.add(egui::TextEdit::singleline(&mut self.edit_locator)
                                        .hint_text("例如第 4 页，图 2，公式 (5)"));
                                } else if db.materials.is_empty() && space_db.materials.is_empty() {
                                    ui.weak("可先在材料页导入文献，或在下方笔记中记录出处。");
                                }
                            });
                            ui.label("架构笔记 / 设计意图");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.edit_summary)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.horizontal(|ui| {
                                ui.label("退出条件");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.edit_exit)
                                        .hint_text("留空则在回路上警示未说明"),
                                );
                            });

                            ui.separator();
                            ui.strong("对应源码");
                            self.edit_code.fields(ui, self.project_root.as_deref());
                            let old = node_snapshot.code_ref.as_ref();
                            let repo = old.map(|r| r.repo.as_str())
                                .or_else(|| mm.baseline_id.as_ref().and_then(|id| db.baselines.get(id)).map(|b| b.name.as_str()))
                                .unwrap_or("local");
                            let commit = old.map(|r| r.commit.as_str())
                                .or_else(|| mm.version_id.as_ref().and_then(|id| db.versions.get(id)).map(|v| v.commit.as_str()))
                                .unwrap_or("HEAD");
                            let draft = self.edit_code.parse(self.project_root.as_deref(), old, repo, commit);
                            if let Err(msg) = draft.as_ref() { warn_box(ui, msg); }
                            if ui.add_enabled(draft.is_ok(), egui::Button::new("保存节点属性与代码位置")).clicked() {
                                let locator = self.edit_locator.trim();
                                mm.nodes[nidx].source_ref = self.edit_source.clone().map(|mut source| {
                                    source.locator = (!locator.is_empty()).then(|| locator.to_owned());
                                    source
                                });
                                mm.nodes[nidx].title = self.edit_title.trim().to_owned();
                                mm.nodes[nidx].summary = self.edit_summary.clone();
                                mm.nodes[nidx].exit_condition =
                                    (!self.edit_exit.trim().is_empty())
                                        .then(|| self.edit_exit.trim().to_owned());
                                if let Ok(code) = draft {
                                    self.edit_code = source_code::Draft::from_ref(code.as_ref());
                                    mm.nodes[nidx].code_ref = code;
                                }
                                dirty = true;
                            }
                            if let Some(cr) = &mm.nodes[nidx].code_ref {
                                ui.collapsing("已保存的源码位置", |ui| source_code::show(ui, self.project_root.as_deref(), cr));
                            }

                            ui.separator();
                            ui.collapsing("添加同层连线 / 回路", |ui| {
                                let siblings: Vec<&MethodNode> = mm
                                    .nodes
                                    .iter()
                                    .filter(|n| {
                                        n.parent_id == mm.nodes[nidx].parent_id && n.id != sel_id
                                    })
                                    .collect();
                                egui::ComboBox::from_id_salt("mm_edge_to")
                                    .selected_text(
                                        siblings
                                            .iter()
                                            .find(|n| n.id == self.new_edge_to)
                                            .map(|n| n.title.as_str())
                                            .unwrap_or("选择同层目标节点"),
                                    )
                                    .show_ui(ui, |ui| {
                                        for n in siblings {
                                            ui.selectable_value(
                                                &mut self.new_edge_to,
                                                n.id.clone(),
                                                &n.title,
                                            );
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
                                if ui.button("＋ 添加连线").clicked() && !self.new_edge_to.is_empty()
                                {
                                    mm.edges.push(MethodEdge {
                                        id: format!("me_{}", now_ms()),
                                        from: sel_id.clone(),
                                        to: self.new_edge_to.clone(),
                                        label: (!self.new_edge_label.trim().is_empty())
                                            .then(|| self.new_edge_label.trim().to_owned()),
                                        condition: None,
                                        is_loop: self.new_edge_loop,
                                        exit_condition: (!self.new_edge_exit.trim().is_empty())
                                            .then(|| self.new_edge_exit.trim().to_owned()),
                                        origin: if self.new_edge_loop
                                            && self.new_edge_exit.trim().is_empty()
                                        {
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
                            });

                            ui.separator();
                            ui.strong("基线实现映射（跨版本跳转）");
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
                                    Frame::new()
                                        .fill(palette.bg)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(8)
                                        .show(ui, |ui| {
                                            ui.label(RichText::new(super::version_label(db, &m.version_id)).strong());
                                            source_code::mapping(ui, self.project_root.as_deref(), db, &m);
                                            if ui.small_button("解除此映射").on_hover_text("保留设计节点和具体实现").clicked() {
                                                mm.mappings.retain(|entry| entry != &m);
                                                dirty = true;
                                            }
                                            if !m.note.is_empty() {
                                                ui.small(&m.note);
                                            }
                                            ui.horizontal(|ui| {
                                                let lin = match &m.target {
                                                    ImplTarget::Component { lineage_id } => {
                                                        Some(lineage_id.clone())
                                                    }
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
                                    self.map_baseline_idx =
                                        self.map_baseline_idx.min(baselines.len() - 1);
                                    let previous = self.map_baseline_idx;
                                    egui::ComboBox::from_id_salt("mm_map_bl")
                                        .selected_text(&baselines[previous].name)
                                        .show_ui(ui, |ui| {
                                            for (i, b) in baselines.iter().enumerate() {
                                                ui.selectable_value(
                                                    &mut self.map_baseline_idx,
                                                    i,
                                                    &b.name,
                                                );
                                            }
                                        });
                                    if previous != self.map_baseline_idx {
                                        self.map_version_idx = 0;
                                        self.map_target_lin.clear();
                                    }
                                    let bl = baselines[self.map_baseline_idx];
                                    let versions: Vec<_> = db
                                        .versions
                                        .values()
                                        .filter(|v| v.baseline_id.as_deref() == Some(bl.id.as_str()))
                                        .collect();
                                    if !versions.is_empty() {
                                        self.map_version_idx =
                                            self.map_version_idx.min(versions.len() - 1);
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
                                        let ver = versions[self.map_version_idx];
                                        let comps = db.snapshot_of_version(&ver.id)
                                            .map(|snap| snap.components.as_slice()).unwrap_or(&[]);
                                        if !comps.iter().any(|c| c.lineage_id == self.map_target_lin) {
                                            self.map_target_lin.clear();
                                        }
                                        let target_kinds =
                                            ["基线版本中的组件", "脚本条件", "代码位置", "服务调用"];
                                        egui::ComboBox::from_id_salt("mm_map_tk")
                                            .selected_text(target_kinds[self.map_target_kind])
                                            .show_ui(ui, |ui| {
                                                for (i, label) in target_kinds.iter().enumerate() {
                                                    ui.selectable_value(
                                                        &mut self.map_target_kind,
                                                        i,
                                                        *label,
                                                    );
                                                }
                                            });
                                        if self.map_target_kind == 0 {
                                            egui::ComboBox::from_id_salt("mm_map_lin")
                                                .selected_text(comps.iter()
                                                    .find(|c| c.lineage_id == self.map_target_lin)
                                                    .map(|c| c.title.as_str()).unwrap_or("选择组件"))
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
                                            if self.map_target_kind != 3 {
                                                source_code::root_label(ui, self.project_root.as_deref());
                                                ui.label("相对路径");
                                            }
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.map_target_path)
                                                    .hint_text(if self.map_target_kind == 3 { "服务地址" } else { "例如 src/model.py" }),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.map_target_detail,
                                                )
                                                .hint_text("函数符号或说明"),
                                            );
                                            if self.map_target_kind == 2 {
                                                ui.add(egui::DragValue::new(&mut self.map_line)
                                                    .prefix("行号 ").range(1..=u32::MAX));
                                            }
                                        }
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.map_note)
                                                .hint_text("映射备注"),
                                        );
                                        let path = if matches!(self.map_target_kind, 1 | 2) && !self.map_target_path.trim().is_empty() {
                                            source_code::relative(self.project_root.as_deref(), &self.map_target_path)
                                        } else {
                                            Ok(self.map_target_path.trim().to_owned())
                                        };
                                        if let Err(msg) = path.as_ref() { warn_box(ui, msg); }
                                        let ready = if self.map_target_kind == 0 {
                                            !self.map_target_lin.is_empty()
                                        } else {
                                            !self.map_target_path.trim().is_empty()
                                        };
                                        if ui.add_enabled(ready && path.is_ok(), egui::Button::new("保存映射"))
                                            .on_disabled_hover_text("请先选择当前版本中的组件，或填写脚本、代码、服务的位置。")
                                            .clicked()
                                        {
                                            let Ok(path) = path else { return };
                                            let target = match self.map_target_kind {
                                                0 if !self.map_target_lin.is_empty() => {
                                                    Some(ImplTarget::Component {
                                                        lineage_id: self.map_target_lin.clone(),
                                                    })
                                                }
                                                1 if !self.map_target_path.trim().is_empty() => {
                                                    Some(ImplTarget::Script {
                                                        path,
                                                        detail: self
                                                            .map_target_detail
                                                            .trim()
                                                            .to_owned(),
                                                    })
                                                }
                                                2 if !self.map_target_path.trim().is_empty() => {
                                                    Some(ImplTarget::Code {
                                                        code_ref: CodeRef {
                                                            repo: bl.name.clone(),
                                                            commit: ver.commit.clone(),
                                                            file: path,
                                                            symbol: self
                                                                .map_target_detail
                                                                .trim()
                                                                .to_owned(),
                                                            line: self.map_line,
                                                        },
                                                    })
                                                }
                                                3 if !self.map_target_path.trim().is_empty() => {
                                                    Some(ImplTarget::Service {
                                                        endpoint: self
                                                            .map_target_path
                                                            .trim()
                                                            .to_owned(),
                                                        detail: self
                                                            .map_target_detail
                                                            .trim()
                                                            .to_owned(),
                                                    })
                                                }
                                                _ => None,
                                            };
                                            if let Some(target) = target {
                                                if mm.mappings.iter().any(|m| m.node_id == sel_id
                                                    && m.version_id == ver.id && m.target == target) {
                                                    self.status_hint = Some("此实现已与当前节点关联。".into());
                                                    return;
                                                }
                                                mm.mappings.push(ImplMapping {
                                                    id: format!("map_{}", now_ms()),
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
            }

            if dirty {
                mm.updated_at = now_ms();
                let cmd = Command::new(db, "更新方法与架构图", vec![Change::put(db, mm)]);
                submit(db, cmd)?;
            }
            Ok(())
        })
        .inner?;

        Ok(jump)
    }
}
