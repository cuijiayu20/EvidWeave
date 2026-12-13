//! M2a / 架构学习升级 · 方法与流程：
//! - 无限平移/缩放画布 + 可折叠左右栏（默认收起右栏，大画布阅读架构）
//! - 多层级嵌套下钻（双击进入子流程/子模块，顶部面包屑逐层返回）
//! - 节点直接挂载代码位置 `code_ref` 与本地源码片段预览 + 双向基线实现映射
//! - 明确交互提示：悬停手型光标与提示、无下层节点双击时给出原因与一键操作

use super::graph_canvas::{paint_interactive_card, paint_node_text, GraphCamera};
use super::{source_code, tree_names};
use super::tree_names::component_name;
use super::{badge, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Frame, Rect, RichText, Sense, Stroke, Ui};
use rc_core::{
    new_id, now_ms, CodeRef, Db, Id, ImplMapping, ImplTarget, Kind, MethodEdge, MethodMap,
    MethodMapKind, MethodNode, MethodNodeKind, Pos, ProvenanceOrigin,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) const NODE_SIZE: egui::Vec2 = vec2(174.0, 82.0);

fn add_edge(map: &mut MethodMap, edge: MethodEdge, quick: bool) -> bool {
    let Some(from) = map.nodes.iter().find(|n| n.id == edge.from) else {
        return false;
    };
    if edge.from == edge.to
        || !map
            .nodes
            .iter()
            .any(|n| n.id == edge.to && n.parent_id == from.parent_id)
    {
        return false;
    }
    // Keep distinct conditional branches, but never add a second plain arrow
    // just because the user clicks two already connected modules.
    if map.edges.iter().any(|e| {
        e.from == edge.from
            && e.to == edge.to
            && (quick
                || (e.is_loop == edge.is_loop
                    && e.label == edge.label
                    && e.condition == edge.condition
                    && e.exit_condition == edge.exit_condition))
    }) {
        return false;
    }
    map.edges.push(edge);
    true
}

// All three choices describe the same abstract architecture view.
fn map_style(kind: MethodMapKind) -> &'static str {
    match kind {
        MethodMapKind::Architecture => "模块关系",
        MethodMapKind::Flowchart => "执行步骤",
        MethodMapKind::Hybrid => "模块与步骤",
    }
}

#[derive(Default)]
struct MapDraft {
    editing: Option<Id>,
    title: String,
    kind: MethodMapKind,
    parent: Option<Id>,
}

pub(super) fn new_version_map(db: &Db, version: &Id, title: &str) -> Result<Command, String> {
    if !db.versions.contains_key(version) {
        return Err("所属模型或版本已移除，请重新选择。".into());
    }
    MapDraft {
        title: title.trim().to_owned(),
        kind: MethodMapKind::Architecture,
        parent: Some(version.clone()),
        ..Default::default()
    }.command(db).map(|(_, command)| command)
}

impl MapDraft {
    fn edit(map: &MethodMap) -> Self {
        Self {
            editing: Some(map.id.clone()),
            title: map.title.clone(),
            kind: map.kind,
            parent: None,
        }
    }

    fn needs_parent(&self, db: &Db) -> bool {
        self.editing.as_ref().and_then(|id| db.method_maps.get(id))
            .is_none_or(|m| !tree_names::has_parent(db, m))
    }

    fn check(&self, db: &Db) -> Result<(), String> {
        if self.editing.as_ref().is_some_and(|id| !db.method_maps.contains_key(id)) {
            return Err("该方法流程已移除，请重新选择。".into());
        }
        if self.needs_parent(db) {
            if db.versions.is_empty() && db.solutions.is_empty() {
                return Err("请先在项目树里新建模型，或在「提出假设与方案」中记录方案。".into());
            }
            let Some(id) = &self.parent else {
                return Err("请选择此方法流程所属的模型、版本或方案。".into());
            };
            if !db.versions.contains_key(id) && !db.solutions.contains_key(id) {
                return Err("原选项已移除，请重新选择归属。".into());
            }
        }
        tree_names::check_map_title(db, self.title.trim(), self.editing.as_deref())
    }

    fn command(&self, db: &Db) -> Result<(Id, Command), String> {
        self.check(db)?;
        let now = now_ms();
        // 保存时读取最新内容，只修改名称和缺失的归属，不覆盖画布编辑。
        let mut map = match &self.editing {
            Some(id) => db.method_maps[id].clone(),
            None => MethodMap {
                id: new_id(Kind::MethodMap),
                title: String::new(),
                kind: self.kind,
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
            },
        };
        map.title = self.title.trim().to_owned();
        map.updated_at = now;
        let id = map.id.clone();
        let mut changes = Vec::new();
        if self.needs_parent(db) {
            let parent = self.parent.as_ref().ok_or("请选择归属。")?;
            if let Some(version) = db.versions.get(parent) {
                map.baseline_id = version.baseline_id.clone();
                map.version_id = Some(version.id.clone());
                // 版本的单值字段只存默认图，其他图从 version_id 反查。
                if version.method_map_id.is_none() {
                    let mut version = version.clone();
                    version.method_map_id = Some(id.clone());
                    changes.push(Change::put(db, version));
                }
            } else {
                map.solution_ids.push(parent.clone());
            }
        }
        changes.insert(0, Change::put(db, map));
        let label = if self.editing.is_some() { "整理方法流程名称与归属" } else { "新建方法流程" };
        Ok((id, Command::new(db, label, changes)))
    }

    fn fields(&mut self, ui: &mut Ui, db: &Db) {
        ui.label("方法流程名称");
        ui.add(egui::TextEdit::singleline(&mut self.title)
            .hint_text("如 多跳检索 · 候选重排").desired_width(205.0));
        if self.editing.is_none() {
            egui::ComboBox::from_id_salt("mm_new_kind")
                .selected_text(map_style(self.kind))
                .show_ui(ui, |ui| {
                    for k in [MethodMapKind::Hybrid, MethodMapKind::Architecture, MethodMapKind::Flowchart] {
                        ui.selectable_value(&mut self.kind, k, map_style(k));
                    }
                });
        }
        if self.needs_parent(db) {
            let options = db.versions.keys()
                .map(|id| {
                    let label = tree_names::version_title(db, id);
                    let name = if tree_names::is_model_root(db, id) { label } else { format!("版本 · {label}") };
                    (id, name)
                })
                .chain(db.solutions.values().map(|s| (&s.id, format!("方案 · {}", s.title))))
                .collect::<Vec<_>>();
            if !options.is_empty() {
                let selected = options.iter().find(|(id, _)| Some(*id) == self.parent.as_ref())
                    .map_or("选择所属模型、版本或方案", |(_, label)| label.as_str());
                egui::ComboBox::from_id_salt("mm_parent")
                    .width(235.0)
                    .truncate()
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.set_max_width(390.0);
                        for (id, name) in options {
                            ui.selectable_value(&mut self.parent, Some(id.clone()), name);
                        }
                    });
            }
        } else {
            ui.weak("已有关联，仅修改名称。");
        }
    }
}

pub struct MethodMapsState {
    pub(crate) active_version:Option<Id>,
    grouping:Option<(Id,Id,Id,String)>,
    pub selected_map: Option<Id>,
    pub selected_node: Option<Id>,
    pub current_parent: Option<Id>,
    pub project_root: Option<PathBuf>,
    // The tree target stays fixed while users drill down within this canvas.
    tree_target: Option<(Id, Option<Id>)>,
    pub(crate) framework_mode: bool,
    pub show_left: bool,
    pub show_right: bool,
    pub status_hint: Option<String>,
    camera: GraphCamera,
    last_view_key: (Option<Id>, Option<Id>),
    draft: Option<MapDraft>,
    new_node_title: String,
    new_node_kind: MethodNodeKind,
    connecting: bool,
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
            active_version:None,
            grouping:None,
            selected_map: None,
            selected_node: None,
            current_parent: None,
            project_root: None,
            tree_target: None,
            framework_mode:false,
            show_left: true,
            show_right: false,
            status_hint: None,
            camera: GraphCamera::default(),
            last_view_key: (None, None),
            draft: None,
            new_node_title: String::new(),
            new_node_kind: MethodNodeKind::Module,
            connecting: false,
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
    pub(crate) fn organize(&mut self, db: &Db) {
        self.restrict_to(None, None);
        self.show_left = true;
        self.show_right = false;
        let target = db.method_maps.values().find(|mm| !tree_names::has_parent(db, mm))
            .or_else(|| self.selected_map.as_ref().and_then(|id| db.method_maps.get(id)))
            .or_else(|| db.method_maps.values().next());
        if let Some(map) = target {
            self.focus(&map.id, "");
            self.draft = Some(MapDraft::edit(map));
        } else {
            self.draft = Some(MapDraft { kind: MethodMapKind::Hybrid, ..Default::default() });
        }
    }

    fn edit_map(&mut self, ui: &mut Ui, db: &mut Db, submit: &mut Submit) -> Result<(), String> {
        let Some(draft) = &mut self.draft else { return Ok(()) };
        let create = draft.editing.is_none();
        let mut cancel = false;
        let mut save = false;
        ui.horizontal_wrapped(|ui| {
            draft.fields(ui, db);
            let check = draft.check(db);
            save = ui.add_enabled(check.is_ok(), egui::Button::new(
                if create { "创建" } else { "保存" }
            )).clicked();
            cancel = ui.button("取消").clicked();
            if let Err(message) = check {
                ui.colored_label(Palette::from_ui(ui).warn, message);
            }
        });
        if save {
            let (id, cmd) = draft.command(db)?;
            submit(db, cmd)?;
            if create {
                self.focus(&id, "");
            }
        }
        if cancel || save {
            self.draft = None;
            self.camera.request_fit();
        }
        Ok(())
    }

    pub fn set_project_root(&mut self, root: PathBuf) {
        self.project_root = Some(root);
    }

    pub(crate) fn restrict_to(&mut self, map: Option<&str>, node: Option<&str>) {
        let node = node.filter(|id| !id.is_empty());
        let previous = self.tree_target.as_ref().map(|(m, n)| (m.as_str(), n.as_deref()));
        if previous == map.map(|m| (m, node)) {
            return;
        }
        self.tree_target = map.map(|m| (m.to_owned(), node.map(str::to_owned)));
        if let Some(id) = map {
            self.focus(id, node.unwrap_or_default());
        } else {
            self.camera.request_fit();
        }
    }

    pub fn focus(&mut self, map_id: &str, node_id: &str) {
        self.draft = None;
        // 同一张图内也可能从别的组件反查到完全不同的子层。
        self.last_view_key = (None, None);
        self.edit_node_id = None;
        self.connecting = false;
        self.selected_map = Some(map_id.to_owned());
        if node_id.is_empty() {
            self.show_right = false;
            self.selected_node = None;
            self.current_parent = None;
        } else {
            self.selected_node = Some(node_id.to_owned());
            self.show_right = false;
        }
        self.status_hint = None;
        self.camera.request_fit();
    }

    fn sync_edit_buffers(&mut self, node: &MethodNode) {
        if self.edit_node_id.as_deref() != Some(node.id.as_str()) {
            self.edit_node_id = Some(node.id.clone());
            self.edit_source = node.source_ref.clone();
            self.edit_locator = node
                .source_ref
                .as_ref()
                .and_then(|s| s.locator.clone())
                .unwrap_or_default();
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

    fn diagram_controls(&mut self,ui:&mut Ui,db:&Db,space_db:&Db,mm:&MethodMap,restricted:bool,jump:&mut Option<JumpTarget>){
        let palette=Palette::from_ui(ui);
        if !restricted {ui.strong(tree_names::map_title(db, mm));
            badge(ui, map_style(mm.kind), palette.flow, palette.flow_bg);}
        if restricted && ui.small_button("图名与归属").clicked(){self.draft=Some(MapDraft::edit(mm));}
        if let Some(vid) = mm.version_id.as_ref().filter(|id| db.versions.contains_key(*id)) {
            if super::evaluation_tools::is_tool(db, vid) {
                if ui.small_button("评测工具 · 查看实现与源码").clicked() {
                    *jump = Some(JumpTarget::BaselineComponent {
                        baseline_id: db.versions[vid].baseline_id.clone().unwrap_or_default(),
                        version_id: vid.clone(), lineage_id: None,
                    });
                }
            } else {
                let name = tree_names::version_title(db, vid);
                let root = tree_names::is_model_root(db, vid);
                let owner = if root { "对应模型" } else { "对应版本" };
                let caption=if restricted {format!("{owner}详情")}else{format!("{owner} · {name} →")};
                if ui.small_button(caption).on_hover_text(&name).clicked() {
                    *jump = if let Some(model) = db.versions[vid].baseline_id.as_ref().filter(|_| root) {
                        Some(JumpTarget::ModelTree(model.clone()))
                    } else { Some(JumpTarget::VersionDetails(vid.clone())) };
                }
            }
        } else if let Some(base) = mm.baseline_id.as_ref().and_then(|id| db.baselines.get(id)) {
            let name = tree_names::baseline_title(db, &base.id);
            if ui.small_button(format!("对应模型 · {name} →")).clicked() {
                *jump = Some(JumpTarget::ModelTree(base.id.clone()));
            }
        }
        for pid in &mm.paper_ids {
            let pid=pid.strip_prefix("space/").unwrap_or(pid);
            let title = space_db
                .papers
                .get(pid)
                .map(|p| p.title.as_str())
                .unwrap_or("原文献已移除");
            if ui.small_button(format!("文献 · {title}")).clicked() {
                *jump = Some(JumpTarget::Paper(pid.to_owned()));
            }
        }
        for sid in &mm.solution_ids {
            let name = db.solutions.get(sid).map_or("未找到方案", |s| s.title.as_str());
            if ui.small_button(format!("方案 · {name}")).clicked() {
                *jump = Some(JumpTarget::Solution(sid.clone()));
            }
        }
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

        let restricted = self.tree_target.is_some();
        if let Some((id, node)) = &self.tree_target {
            let Some(map) = db.method_maps.get(id) else {
                ui.weak("找不到此方法流程，请返回项目总览重新选择。");
                return Ok(None);
            };
            if node.as_ref().is_some_and(|nid| !map.nodes.iter().any(|n| n.id == *nid)) {
                ui.weak("此方法流程中没有指定的模块。");
                return Ok(None);
            }
            self.selected_map = Some(id.clone());
        } else if self
            .selected_map
            .as_ref()
            .is_none_or(|id| !db.method_maps.contains_key(id))
        {
            self.selected_map = rc_core::card_library::frameworks(db,space_db).values().next().map(|f|f.main.clone());
            self.current_parent = None;
            self.selected_node = None;
            self.camera.request_fit();
        }

        let narrow = ui.available_width() < 925.0;
        if self.show_right && narrow && !restricted {
            self.show_left = false;
        }

        // 顶部精简工具栏：侧栏折叠开关 + 新建图
        if !restricted {
        theme::toolbar_card(&palette).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if let Some(map) = self.selected_map.as_ref().and_then(|id| db.method_maps.get(id)) {
                    if ui.button("整理归属").on_hover_text("修改方法流程名称，补充所属模型、版本或方案").clicked() {
                        if !restricted {
                            self.show_left = true;
                            if narrow {
                                self.show_right = false;
                            }
                        }
                        self.draft = Some(MapDraft::edit(map));
                    }
                }
                let left_btn = if self.show_left {
                    "◂ 收起列表"
                } else {
                    "▸ 方法流程列表"
                };
                if ui
                    .button(left_btn)
                    .on_hover_text("显示或收起方法流程列表")
                    .clicked()
                {
                    self.show_left = !self.show_left;
                    if self.show_left && narrow {
                        self.show_right = false;
                    }
                    self.camera.request_fit();
                }
                if ui
                    .button(if !self.show_left && !self.show_right {
                        "退出专注画布"
                    } else {
                        "专注大画布"
                    })
                    .on_hover_text("收起两侧边栏，全宽查看方法流程")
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
                ui.label(theme::text("从输入到输出", theme::TITLE).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "＋ 新建方法流程").clicked() {
                        self.draft = Some(MapDraft { kind: MethodMapKind::Hybrid, ..Default::default() });
                    }
                });
            });
        });
        ui.add_space(8.0);
        }
        self.edit_map(ui, db, submit)?;

        // 动态计算三栏宽度（折叠后释放给中间无限画布）
        if self.show_right && narrow && !restricted {
            self.show_left = false;
        }
        let show_left = self.show_left && !restricted;
        let (left_w, center_w, right_w) =
            super::graph_canvas::column_widths(ui, show_left, self.show_right);

        ui.horizontal_top(|ui| -> Result<(), String> {
            // 左栏：图列表（可折叠，独立卡片容器）
            if show_left {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    theme::sub_card_frame(&palette)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_width((left_w - 22.0).max(80.0));
                            egui::ScrollArea::vertical()
                                .id_salt("mm_left_list")
                                .show(ui, |ui| {
                                ui.strong("方法流程列表");
                                ui.add_space(4.0);
                                if db.method_maps.is_empty() {
                                    ui.weak("先选择模型、版本或方案，再创建方法流程。");
                                }
                                for (key,group) in rc_core::card_library::frameworks(db,space_db) {
                                    let current=self.selected_map.as_ref().is_some_and(|m|group.maps.contains(m));
                                    let label=format!("{}  ·  {} 张图",group.title,group.maps.len());
                                    egui::CollapsingHeader::new(label).id_salt(key).default_open(current).show(ui,|ui| {
                                        for id in &group.maps {
                                            let mm=&db.method_maps[id];
                                            let mut name=tree_names::map_title(db,mm);
                                            if !mm.unspecified_loop_exits().is_empty(){name.push_str("  ⚠");}
                                            if !tree_names::has_parent(db,mm){name.push_str(" · 待归属");}
                                            let active=self.selected_map.as_ref()==Some(id);
                                            if ui.selectable_label(active,name).clicked(){
                                                let editing = self.draft.as_ref().is_some_and(|d| d.editing.is_some());
                                                self.focus(id,"");
                                                if editing || !tree_names::has_parent(db,mm) {
                                                    self.draft=Some(MapDraft::edit(mm));
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                    });
                });
                ui.add_space(6.0);
            }

            let Some(map_id) = self.selected_map.clone() else {
                ui.vertical(|ui| {
                    ui.weak("请选择或新建方法流程。");
                });
                return Ok(());
            };
            let Some(mut mm) = db.method_maps.get(&map_id).cloned() else {
                return Ok(());
            };
            let mut dirty = false;
            let scoped_version=self.active_version.clone().filter(|v|rc_core::card_library::relations::mapped(db,&mm,v)).or_else(||mm.version_id.clone());
            if let Some((mid,a,b,title))=&mut self.grouping {
                if mid==&mm.id{
                    let mut save=false;
                    let mut cancel=false;
                    let response=theme::modal(ui.ctx(),egui::Id::unique("method-group")).show(ui.ctx(),|ui|{
                        ui.set_width(335.);
                        ui.heading("组成一张卡片");
                        let r=ui.add(egui::TextEdit::singleline(title).desired_width(f32::INFINITY).hint_text("组合名称"));
                        if title.is_empty(){r.request_focus();}
                        for k in [&*a,&*b]{
                            if let Some(n)=mm.nodes.iter().find(|n|&n.id==k){ui.weak(&n.title);}
                        }
                        ui.horizontal(|ui|{
                            cancel=ui.button("取消").clicked();
                            save=!title.trim().is_empty()&&(theme::primary_button(ui,"创建组合卡").clicked()||r.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter)));
                        });
                    });
                    if save{
                        self.selected_node=Some(mm.group_steps(a,b,title)?);
                        self.show_right=false;
                        self.grouping=None;
                        dirty=true;
                    }else if cancel||response.should_close(){self.grouping=None;}
                }else{self.grouping=None;}
            }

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
                self.connecting=false;
                self.last_view_key = view_key;
                self.camera.request_fit();
            }

            // 中栏：面包屑 + 关联基线/文献胶囊 + 无限画布 + 底部快捷操作
            ui.vertical(|ui| {
                ui.set_width(center_w);

                // 第 1 行：图标题 + 关联基线/版本 + 关联文献/方案
                let framework_mode=self.framework_mode && restricted;
                if !framework_mode {
                    ui.horizontal_wrapped(|ui|self.diagram_controls(ui,db,space_db,&mm,restricted,&mut jump));
                }

                // 第 2 行：层级面包屑导航（顶层 › 子模块 › ...）
                let crumbs = self.breadcrumb_chain(&mm);
                let mut next_parent: Option<Option<Id>> = None;
                ui.horizontal_wrapped(|ui| {
                    if framework_mode {
                        ui.menu_button("图表操作",|ui|{
                            ui.set_width(196.);
                            self.diagram_controls(ui,db,space_db,&mm,restricted,&mut jump);
                        });
                        ui.separator();
                    } else {ui.label(
                        RichText::new("层级：")
                            .size(theme::META)
                            .color(palette.muted),
                    );
                    }
                    let at_root = self.current_parent.is_none();
                    if ui
                        .selectable_label(at_root, "整体框架")
                        .on_hover_text("返回方法流程顶层")
                        .clicked()
                    {
                        next_parent = Some(None);
                    }
                    for (i, node) in crumbs.iter().enumerate() {
                        ui.label(RichText::new("›").color(palette.muted));
                        let is_last = i + 1 == crumbs.len();
                        if ui.selectable_label(is_last, component_name(&node.title)).clicked() && !is_last {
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
                    if let Some(version)=scoped_version.as_ref().filter(|k|db.versions.get(*k).is_some_and(|v|v.parent_id.is_some())) {
                        let changes=rc_core::studio::version_changes(db,version);
                        let preview=changes.iter().find(|(k,_)|matches!(k.as_str(),"新增"|"移除"|"修改"|"参数"));
                        let label=preview.map_or("查看本版改动".to_string(),|(k,d)|format!("{k} · {}",d.chars().take(30).collect::<String>()));
                        if ui.link(label).on_hover_text("查看相对父版本的组件和参数变化").clicked() {
                            super::graph_canvas::request(ui,super::graph_canvas::Inspect::Read(version.clone()));
                        }
                    }else{ui.weak("拖动端口连线 · 双击线写关系 · 双击卡片进入子层");}
                });
                if let Some(target_p) = next_parent {
                    super::graph_canvas::request(ui,super::graph_canvas::Inspect::Close);
                    self.connecting=false;
                    self.current_parent = target_p;
                    self.show_right=false;
                    self.selected_node=None;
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
                            let from = n.map(|x| component_name(&x.title)).unwrap_or_else(|| "起点".into());
                            let to = mm.nodes.iter().find(|x| x.id == e.to)
                                .map(|x| component_name(&x.title)).unwrap_or_else(|| "上游模块".into());
                            format!("从「{from}」返回「{to}」时，尚未说明何时停止重试")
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
                                        if ui.small_button("查看实现架构 →").clicked() {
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

                let canvas_h = (ui.available_height() - 4.0).max(150.0);
                let (rect, bg_resp) = ui.allocate_exact_size(
                    vec2(center_w, canvas_h),
                    Sense::click_and_drag(),
                );

                let layout_nodes: Vec<(Pos, egui::Vec2)> = visible_indices
                    .iter()
                    .map(|&i| (mm.nodes[i].pos, NODE_SIZE))
                    .collect();
                if self.camera.needs_fit(rect) {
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
                        "右键空白处，添加模块或步骤",
                        FontId::proportional(theme::BODY),
                        palette.muted,
                    );
                }

                use super::graph_canvas::{self as canvas,Inspect,Wiring};
                let describe=|map:&rc_core::MethodMap,a:&str,b:&str|{
                    let label=|id:&str|map.nodes.iter().find(|n|n.id==id).map_or("未命名节点",|n|n.title.as_str());
                    format!("{} → {}",label(a),label(b))
                };
                let projected=mm.visible_edges(self.current_parent.as_deref());
                let sockets=projected.iter().filter(|e|node_rects.contains_key(&e.from)&&node_rects.contains_key(&e.to))
                    .map(|e|(e.id.clone(),e.from.clone(),e.to.clone())).collect::<Vec<_>>();
                // 绘制连线（含条件分支与回路退出标注）
                for e in &projected {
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
                    let incoming=sockets.iter().filter(|wire|wire.2==e.to).collect::<Vec<_>>();
                    let port=incoming.iter().position(|edge|edge.0==e.id).unwrap_or(0);
                    let p3=canvas::port_at(b,port,incoming.len());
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
                    let edge_key=ui.make_persistent_id(("flow-edge-text",&mm.id,&e.id));
                    if let Some(change)=canvas::edge_text(ui,&painter,edge_key,[p0,p1,p2,p3],&txt,e.label.as_deref().unwrap_or(""),color,false,true,||describe(&mm,&e.from,&e.to)){
                        match change {
                            canvas::WireEdit::Disconnect=>mm.edges.retain(|edge|edge.id!=e.id),
                            canvas::WireEdit::Label(next)=>if let Some(original)=mm.edges.iter_mut().find(|edge|edge.id==e.id){
                                original.label=(!next.is_empty()).then_some(next);
                            }
                        }
                        mm.updated_at=now_ms();
                        dirty=true;
                    }
                }

                if self.connecting {
                    if let (Some(start),Some(mouse))=(self.selected_node.as_ref().and_then(|id|node_rects.get(id)),ui.input(|i|i.pointer.hover_pos()).filter(|p|rect.contains(*p))){
                        if start.center().distance(mouse)>0.5 {
                            painter.arrow(start.center(),mouse-start.center(),Stroke::new(1.6,palette.flow));
                        }
                    }
                }
                // 绘制节点 + 悬停抬起 + 单击选中展开详情 + 双击下钻或清晰说明
                let mut drill_into: Option<Id> = None;
                let grouping=self.drag_node.as_ref().and_then(|(source,_)|canvas::overlap(&node_rects,source));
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

                    let (hint,color)=if c_cnt>0 {
                        (format!("{c_cnt} 个子模块 · 双击进入"),palette.flow)
                    } else if mapped_cnt>0 {
                        (format!("{} · {mapped_cnt} 处实现",mm.nodes[idx].kind.label()), palette.ok)
                    } else if has_code {
                        ("已关联源码".to_string(),palette.muted)
                    } else {
                        (mm.nodes[idx].kind.label().to_owned(),palette.muted)
                    };
                    let title = component_name(&mm.nodes[idx].title);
                    let card_id=rc_core::card_library::step_card_id(&mm.id,&nid);
                    let hint=canvas::hint(db,&card_id,hint);
                    let mut menu=0;
                    hit.context_menu(|ui|{menu=canvas::node_menu(ui,db,space_db,&card_id,scoped_version.as_deref());});
                    if hit.secondary_clicked() {self.selected_node=Some(nid.clone());}
                    if menu==2{self.selected_node=Some(nid.clone());self.show_right=true;}
                    paint_node_text(&painter,draw_r,self.camera.zoom,&title,&hint,palette.ink,color);
                    if self.connecting {
                        hit.clone().on_hover_text(if selected{"已选起点，点击另一模块"}else if self.selected_node.is_some(){"选为终点"}else{"选为起点"});
                    }else{
                        hit.clone().on_hover_ui(|ui|{
                            ui.set_max_width(340.);
                            ui.strong(&title);
                            if !mm.nodes[idx].summary.trim().is_empty(){ui.label(&mm.nodes[idx].summary);}
                            if c_cnt>0 { ui.weak("单击写笔记，双击进入子模块"); }
                        });
                    }

                    if hit.double_clicked() || menu==1 {
                        drill_into=Some(nid.clone());
                        self.status_hint=None;
                        canvas::request(ui,Inspect::Close);
                    }else if hit.clicked(){
                        self.selected_node=Some(nid.clone());
                        self.show_right=false;
                        canvas::preview_in(ui,card_id,scoped_version.clone());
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
                                if let Some(dst)=&grouping{
                                    self.grouping=Some((mm.id.clone(),nid.clone(),dst.clone(),String::new()));
                                    canvas::request(ui,Inspect::Close);
                                }else{
                                    mm.nodes[idx].pos = np;
                                    mm.updated_at = now_ms();
                                    dirty = true;
                                }
                            }
                        }
                    }
                }

                if let Some(dst)=&grouping{canvas::group_hint(&painter,node_rects[dst],palette);}
                if let Some(change)=canvas::wire_handles(ui,rect,&node_rects,&sockets,true,|a,b|describe(&mm,a,b)){
                    match change {
                        Wiring::New(from,to)=>{
                            let edge=MethodEdge{id:format!("me_{}",now_ms()),from,to,label:None,condition:None,is_loop:false,exit_condition:None,origin:ProvenanceOrigin::Inferred};
                            dirty|=add_edge(&mut mm,edge,true);
                        }
                        Wiring::Remove(key)=>{mm.edges.retain(|e|e.id!=key);dirty=true;}
                        Wiring::Move(key,to)=>{
                            let duplicate=mm.edges.iter().find(|e|e.id==key).is_some_and(|src|mm.edges.iter().any(|e|e.from==src.from&&e.to==to));
                            if !duplicate { if let Some(edge)=mm.edges.iter_mut().find(|e|e.id==key){edge.to=to;dirty=true;} }
                        }
                    }
                    if dirty{mm.updated_at=now_ms();}
                }
                let drop_key=ui.make_persistent_id(("method-add-point",&mm.id,&self.current_parent));
                if bg_resp.secondary_clicked(){
                    let at=bg_resp.interact_pointer_pos().unwrap_or(rect.center());
                    ui.data_mut(|d|d.insert_temp(drop_key,at));
                }
                let drop_at=self.camera.screen_to_world(rect,ui.data(|d|d.get_temp::<egui::Pos2>(drop_key)).unwrap_or(rect.center()));
                bg_resp.context_menu(|ui|{
                ui.menu_button("添加模块或步骤",|ui| {
                    ui.set_max_width(300.0);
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
                            pos: drop_at,
                        };
                        self.selected_node = Some(n.id.clone());
                        self.show_right = false;
                        super::graph_canvas::request(ui,super::graph_canvas::Inspect::Edit(rc_core::card_library::step_card_id(&mm.id,&n.id)));
                        mm.nodes.push(n);
                        mm.updated_at = now_ms();
                        self.new_node_title.clear();
                        dirty = true;
                        ui.close();
                    }
                });

                    if ui.button("适配画布").clicked(){self.camera.request_fit();ui.close();}
                    if let Some(id)=self.current_parent.as_ref(){
                        if ui.button("上层节点详情").clicked(){canvas::request(ui,Inspect::Read(rc_core::card_library::step_card_id(&mm.id,id)));ui.close();}
                    }
                    canvas::related_in(ui,db,space_db,node_rects.keys().map(|n|rc_core::card_library::step_card_id(&mm.id,n)).chain(std::iter::once(mm.id.clone())).collect(),scoped_version.as_deref());
                });
                if let Some(target_id) = drill_into {
                    self.current_parent = Some(target_id);
                    self.show_right=false;
                    self.selected_node=None;
                    self.camera.request_fit();
                }

                if bg_resp.clicked() {
                    canvas::request(ui,Inspect::Close);
                    self.selected_node = None;
                    self.show_right = false;
                    self.camera.request_fit();
                }
                self.camera.handle_interaction(ui, rect, &bg_resp);
                self.camera
                    .show_controls(ui, rect, &layout_nodes, &palette);

            });

            // 右栏：节点属性、层级操作、源码预览与基线实现映射（可折叠，独立卡片容器）
            if self.show_right && right_w>0.0 {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    theme::sub_card_frame(&palette)
                        .inner_margin(10)
                        .show(ui, |ui| {
                        ui.set_width((right_w - 22.0).max(100.0));
                    ui.horizontal(|ui| {
                        ui.strong("编辑结构与映射");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                            if ui.small_button("收起").clicked() { self.show_right = false; }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt(("mm_right_inspector", &map_id, &self.selected_node))
                        .show(ui, |ui| {
                            // 图级绑定：将此方法流程绑定到指定模型或版本
                            ui.collapsing("关联模型与版本", |ui| {
                                let cur_bl = mm
                                    .baseline_id
                                    .as_deref()
                                    .and_then(|id| db.baselines.get(id))
                                    .map(|b| tree_names::baseline_title(db, &b.id))
                                    .unwrap_or_else(|| "未关联模型".into());
                                let mut chosen_bl = mm.baseline_id.clone();
                                egui::ComboBox::from_id_salt("mm_bind_bl")
                                    .selected_text(cur_bl)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut chosen_bl, None, "不关联模型");
                                        for b in db.baselines.values() {
                                            ui.selectable_value(
                                                &mut chosen_bl,
                                                Some(b.id.clone()),
                                                tree_names::baseline_title(db, &b.id),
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
                                        .map(|v| tree_names::version_title(db, &v.id))
                                        .unwrap_or_else(|| "选择所属模型或版本".into());
                                    let mut chosen_v = mm.version_id.clone();
                                    egui::ComboBox::from_id_salt("mm_bind_ver")
                                        .selected_text(cur_v)
                                        .show_ui(ui, |ui| {
                                            for v in vers {
                                                ui.selectable_value(
                                                    &mut chosen_v,
                                                    Some(v.id.clone()),
                                                    tree_names::version_title(db, &v.id),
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
                                ui.weak("点击模块或步骤，查看设计笔记、子模块和对应实现。");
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
                                ui.strong(component_name(&node_snapshot.title));
                                badge(
                                    ui,
                                    node_snapshot.kind.label(),
                                    palette.flow,
                                    palette.flow_bg,
                                );
                            });

                            if !node_snapshot.summary.trim().is_empty() {
                                ui.label(&node_snapshot.summary);
                            }
                            if let Some(exit) = &node_snapshot.exit_condition {
                                ui.small(format!("退出条件 · {exit}"));
                            }

                            // 层级下钻按钮
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if c_cnt > 0 {
                                    if ui
                                        .button(format!("▸ 查看 {c_cnt} 个子模块"))
                                        .clicked()
                                    {
                                        self.current_parent = Some(sel_id.clone());
                                        self.show_right = false;
                                        self.selected_node = None;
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
                            if let Some(cr) = &mm.nodes[nidx].code_ref {
                                ui.collapsing("对应源码与预览", |ui| {
                                    source_code::show(ui, self.project_root.as_deref(), cr);
                                });
                            }
                            ui.collapsing("编辑名称和笔记", |ui| {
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
                            ui.label("设计意图与笔记");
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
                            ui.collapsing("编辑源码位置", |ui| {
                                self.edit_code.fields(ui, self.project_root.as_deref());
                            });
                            let old = node_snapshot.code_ref.as_ref();
                            let repo = old.map(|r| r.repo.as_str())
                                .or_else(|| mm.baseline_id.as_ref().and_then(|id| db.baselines.get(id)).map(|b| b.name.as_str()))
                                .unwrap_or("local");
                            let commit = old.map(|r| r.commit.as_str())
                                .or_else(|| mm.version_id.as_ref().and_then(|id| db.versions.get(id)).map(|v| v.commit.as_str()))
                                .unwrap_or("HEAD");
                            let draft = self.edit_code.parse(self.project_root.as_deref(), old, repo, commit);
                            if let Err(msg) = draft.as_ref() { warn_box(ui, msg); }
                            if ui.add_enabled(draft.is_ok(), egui::Button::new("保存修改")).clicked() {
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
                            });

                            ui.separator();

                            for edge in mm.edges.iter().filter(|e|e.from==sel_id || e.to==sel_id) {
                                let target=if edge.from==sel_id {&edge.to}else{&edge.from};
                                let Some(other)=mm.nodes.iter().find(|n| &n.id==target) else{continue};
                                let direction=if edge.from==sel_id {"连向"}else{"来自"};
                                ui.horizontal_wrapped(|ui|{
                                    ui.label(format!("{direction} · {}",component_name(&other.title)));
                                    if let Some(label)=edge.label.as_deref().or(edge.condition.as_deref()){ui.small(label);}
                                    if edge.is_loop {ui.small("回路");}

                                });
                            }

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
                                            .map(|n| component_name(&n.title))
                                            .unwrap_or_else(|| "选择同层目标节点".into()),
                                    )
                                    .show_ui(ui, |ui| {
                                        for n in siblings {
                                            ui.selectable_value(
                                                &mut self.new_edge_to,
                                                n.id.clone(),
                                                component_name(&n.title),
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
                                    let edge=MethodEdge {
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
                                    };
                                    if add_edge(&mut mm,edge,false){
                                        self.new_edge_label.clear();
                                        self.new_edge_exit.clear();
                                        self.new_edge_loop = false;
                                        dirty = true;
                                    }else{
                                        ui.weak("该连线已存在或节点不在同一层。");
                                    }
                                }
                            });

                            ui.separator();
                            let mappings: Vec<ImplMapping> = mm
                                .mappings
                                .iter()
                                .filter(|m| m.node_id == sel_id)
                                .cloned()
                                .collect();
                            ui.collapsing(format!("对应实现 · {} 处", mappings.len()), |ui| {
                            if mappings.is_empty() {
                                badge(ui, "尚未关联实现", palette.muted, palette.bg);
                            } else {
                                for m in mappings {
                                    Frame::new()
                                        .fill(palette.bg)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(8)
                                        .show(ui, |ui| {
                                            ui.strong(tree_names::version_title(db, &m.version_id));
                                            let details = match &m.target {
                                                ImplTarget::Component { lineage_id } => {
                                                    if let Some(c) = db.snapshot_of_version(&m.version_id)
                                                        .and_then(|s| s.components.iter().find(|c| &c.lineage_id == lineage_id)) {
                                                        ui.label(component_name(&c.title));
                                                    }
                                                    "查看组件源码"
                                                }
                                                ImplTarget::Script { .. } => "查看脚本与路径",
                                                ImplTarget::Code { .. } => "查看源码与位置",
                                                ImplTarget::Service { .. } => "查看服务地址",
                                            };
                                            ui.push_id(&m.id, |ui| {
                                                ui.collapsing(details, |ui| {
                                                    source_code::mapping(ui, self.project_root.as_deref(), db, &m);
                                                });
                                            });
                                            if ui.small_button("解除关联").on_hover_text("保留设计节点和具体实现").clicked() {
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
                                                if ui.small_button("查看实现架构 →").clicked() {
                                                    jump = Some(JumpTarget::BaselineComponent {
                                                        baseline_id: m.baseline_id.clone(),
                                                        version_id: m.version_id.clone(),
                                                        lineage_id: lin,
                                                    });
                                                }
                                                if tree_names::is_model_root(db, &m.version_id) {
                                                    if !super::evaluation_tools::is_tool(db, &m.version_id)
                                                        && ui.small_button("查看模型").clicked() {
                                                        jump = Some(JumpTarget::ModelTree(m.baseline_id.clone()));
                                                    }
                                                } else if ui.small_button("查看版本").clicked() {
                                                    jump = Some(JumpTarget::VersionDetails(m.version_id.clone()));
                                                }
                                            });
                                        });
                                    ui.add_space(4.0);
                                }
                            }

                            });

                            // 新增映射表单
                            let baselines: Vec<_> = db.baselines.values().collect();
                            if !baselines.is_empty() {
                                ui.add_space(4.0);
                                ui.collapsing("＋ 关联具体实现", |ui| {
                                    self.map_baseline_idx =
                                        self.map_baseline_idx.min(baselines.len() - 1);
                                    let previous = self.map_baseline_idx;
                                    egui::ComboBox::from_id_salt("mm_map_bl")
                                        .selected_text(tree_names::baseline_title(db, &baselines[previous].id))
                                        .show_ui(ui, |ui| {
                                            for (i, b) in baselines.iter().enumerate() {
                                                ui.selectable_value(
                                                    &mut self.map_baseline_idx,
                                                    i,
                                                    tree_names::baseline_title(db, &b.id),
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
                                            .selected_text(tree_names::version_title(db, &ver.id))
                                            .show_ui(ui, |ui| {
                                                for (i, v) in versions.iter().enumerate() {
                                                    ui.selectable_value(
                                                        &mut self.map_version_idx,
                                                        i,
                                                        tree_names::version_title(db, &v.id),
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
                                            ["模型组件", "脚本", "代码位置", "服务调用"];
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
                                                    .map(|c| component_name(&c.title)).unwrap_or_else(|| "选择组件".into()))
                                                .show_ui(ui, |ui| {
                                                    for c in comps {
                                                        ui.selectable_value(
                                                            &mut self.map_target_lin,
                                                            c.lineage_id.clone(),
                                                            component_name(&c.title),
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
                                                .hint_text("函数名或说明"),
                                            );
                                            if self.map_target_kind == 2 {
                                                ui.add(egui::DragValue::new(&mut self.map_line)
                                                    .prefix("行号 ").range(1..=u32::MAX));
                                            }
                                        }
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.map_note)
                                                .hint_text("关联说明"),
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
                                        if ui.add_enabled(ready && path.is_ok(), egui::Button::new("保存关联"))
                                            .on_disabled_hover_text("请先选择实现架构中的组件，或填写脚本、代码、服务的位置。")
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
                });
            }

            if dirty {
                if db.method_maps.get(&mm.id).is_some_and(|old| tree_names::has_parent(db, old))
                    && !tree_names::has_parent(db, &mm)
                {
                    return Err("请先为此方法流程选择另一项归属，再移除原有归属。".into());
                }
                mm.updated_at = now_ms();
                let cmd = Command::new(db, "更新方法流程", vec![Change::put(db, mm)]);
                submit(db, cmd)?;
            }
            Ok(())
        })
        .inner?;

        Ok(jump)
    }
}

#[test]
fn project_tree_method_links_are_distinct_and_stay_on_one_level() {
    let temp = tempfile::tempdir().unwrap();
    let (space, _) = rc_core::Store::init_space(temp.path(), "方法图").unwrap();
    let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
    let mut map = db.method_maps["mm_retrieval_flow"].clone();
    let mut edge = MethodEdge {
        id: "me_test".into(),
        from: "mn_start".into(),
        to: "mn_end".into(),
        label: None,
        condition: None,
        is_loop: false,
        exit_condition: None,
        origin: ProvenanceOrigin::Inferred,
    };
    assert!(add_edge(&mut map, edge.clone(), true));
    assert!(!add_edge(&mut map, edge.clone(), true));
    edge.to = "mn_ret_topk".into();
    assert!(!add_edge(&mut map, edge, true));
}

#[test]
fn home45_one_version_can_own_multiple_maps_without_replacing_its_default() {
    let temp = tempfile::tempdir().unwrap();
    let (space, _) = rc_core::Store::init_space(temp.path(), "图的归属").unwrap();
    let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
    let mut history = crate::history::History::default();
    let mut draft = MapDraft { title: "问题向量生成流程".into(), ..Default::default() };
    assert!(draft.command(&db).is_err());
    draft.parent = Some("mv_a0".into());
    let (id, command) = draft.command(&db).unwrap();
    history.submit(&store, &mut db, command).unwrap();
    assert_eq!(db.method_maps[&id].version_id.as_deref(), Some("mv_a0"));
    assert_eq!(db.method_maps[&id].baseline_id.as_deref(), Some("bl_dense"));
    assert_eq!(db.versions["mv_a0"].method_map_id.as_deref(), Some("mm_retrieval_flow"));
    assert!(draft.command(&db).is_err()); // 同名

    draft.parent = Some("mv_b0".into());
    draft.title.clear();
    assert!(draft.command(&db).is_err());
    draft.title = "稀疏检索的倒排索引".into();
    let (other, command) = draft.command(&db).unwrap();
    history.submit(&store, &mut db, command).unwrap();
    assert_eq!(db.versions["mv_b0"].method_map_id.as_ref(), Some(&other));
    history.step(false, &store, &mut db).unwrap();
    assert!(!db.method_maps.contains_key(&other));
    assert!(db.versions["mv_b0"].method_map_id.is_none());
    assert!(db.method_maps.contains_key(&id));
}

#[test]
fn home45_organize_repairs_one_legacy_map_and_preserves_existing_bindings() {
    let temp = tempfile::tempdir().unwrap();
    let (space, _) = rc_core::Store::init_space(temp.path(), "整理旧图").unwrap();
    let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
    let mut history = crate::history::History::default();
    let mut old = db.method_maps["mm_retrieval_flow"].clone();
    old.id = "mm_unbound".into();
    old.version_id = None;
    old.baseline_id = None;
    old.solution_ids.clear();
    old.paper_ids.clear();
    old.mappings.clear();
    db.put(old.clone());
    let mut state = MethodMapsState::default();
    state.restrict_to(Some("mm_retrieval_flow"), None);
    state.organize(&db);
    assert!(state.show_left && state.tree_target.is_none());
    assert_eq!(state.selected_map.as_ref(), Some(&old.id));
    let mut draft = state.draft.unwrap();
    draft.parent = Some("sol_1".into());
    assert!(draft.command(&db).is_err()); // 与原图重名，需先改名
    draft.title = "查询分解与证据合并".into();
    let (id, command) = draft.command(&db).unwrap();
    history.submit(&store, &mut db, command).unwrap();
    assert_eq!(db.method_maps[&id].solution_ids, vec!["sol_1"]);
    assert_eq!(db.method_maps[&id].nodes, old.nodes);
    let mut rename = MapDraft::edit(&db.method_maps[&id]);
    rename.parent = Some("mv_b0".into());
    rename.title = "多跳查询分解与证据合并".into();
    let (_, command) = rename.command(&db).unwrap();
    history.submit(&store, &mut db, command).unwrap();
    assert_eq!(db.method_maps[&id].solution_ids, vec!["sol_1"]);
    assert!(db.method_maps[&id].version_id.is_none());
    assert!(db.versions["mv_b0"].method_map_id.is_none());
    history.step(false, &store, &mut db).unwrap();
    history.step(false, &store, &mut db).unwrap();
    assert_eq!(db.method_maps[&id], old);
}
