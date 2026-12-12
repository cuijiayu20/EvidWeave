//! M2a / 架构与研究链升级 · 基线实现结构：
//! - 独立基线、版本树（含时间与改动记录）、只读结构快照、lin_ 历史索引、默认展示与父版本差异
//! - 每个版本绑定独立抽象架构图（MethodMap），支持一键打开或为当前版本新建
//! - 无限平移/缩放画布 + 可折叠左右栏 + 三层下钻（顶层组件 → 子模块 → 静态算子计算图与 Trace 回放）
//! - 版本研究链直达条：当前版本关联的方案、实验（支持一键基于此版本新建实验并关联假设）、假设、判定与结论

use super::graph_canvas::{paint_interactive_card, GraphCamera};
use super::source_code;
use super::{badge, id_pill, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Frame, Rect, RichText, Sense, Stroke, Ui};
use rc_core::derive::{version_diff, version_research_chain};
use rc_core::fingerprint::fingerprint;
use rc_core::{
    format_timestamp_ms, new_id, now_ms, Baseline, BaselineComponent, Db, Experiment,
    ExperimentKind, ExperimentPurpose, Id, ImplTarget, Kind, Layer, LineageMeta, Link, MethodMap,
    MethodMapKind, MethodNode, MethodNodeKind, ModelVersion, Pos, ProvenanceOrigin, Role,
    StructureSnapshot, Trace,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

const COMP_SIZE: egui::Vec2 = vec2(176.0, 82.0);
const OP_SIZE: egui::Vec2 = vec2(210.0, 74.0);

#[derive(Clone, Debug, PartialEq, Eq)]
enum CompareBase {
    Off,
    Parent,
    Version(Id),
}

impl CompareBase {
    fn resolve<'a>(&self, db: &'a Db, target: &ModelVersion) -> Option<&'a ModelVersion> {
        let id = match self {
            Self::Off => return None,
            Self::Parent => target.parent_id.as_ref()?,
            Self::Version(id) => id,
        };
        db.versions.get(id).filter(|v| {
            v.id != target.id && v.baseline_id.is_some() && v.baseline_id == target.baseline_id
        })
    }
}

// 同一个算子图可在多个版本复用。只有当前版本的运行才能为它提供动态统计。
fn graph_traces<'a>(db: &'a Db, version: &str, graph: &str) -> Vec<&'a Trace> {
    db.traces
        .values()
        .filter(|tr| {
            tr.graph_id == graph
                && db.runs.get(&tr.run_id).is_some_and(|r| r.version_id == version)
        })
        .collect()
}

fn select_trace<'a>(ui: &mut Ui, selected: &mut Option<Id>, traces: &[&'a Trace]) -> Option<&'a Trace> {
    let Some(first) = traces.first() else {
        ui.weak("本版本未记录此图的运行轨迹，仅展示静态结构。");
        return None;
    };
    let current = traces.iter().find(|t| selected.as_ref() == Some(&t.id)).unwrap_or(first);
    let label = |tr: &Trace| format!("{} · {} · {}", tr.run_id, tr.sample_key, tr.target);
    egui::ComboBox::from_id_salt("graph_trace")
        .selected_text(label(current))
        .width(ui.available_width().min(410.0))
        .show_ui(ui, |ui| {
            for tr in traces {
                if ui.selectable_label(tr.id == current.id, label(tr)).clicked() {
                    *selected = Some(tr.id.clone());
                }
            }
        }).response.on_hover_text("选择运行、样本与目标，切换时保留同一静态结构。");
    traces.iter().find(|t| selected.as_ref() == Some(&t.id)).copied().or(Some(*first))
}

fn version_mappings<'a>(
    db: &'a Db,
    version: &'a ModelVersion,
) -> impl Iterator<Item = (&'a MethodMap, &'a rc_core::ImplMapping)> {
    db.method_maps.values().flat_map(move |map| {
        map.mappings.iter().filter(move |m| {
            m.version_id == version.id && version.baseline_id.as_ref() == Some(&m.baseline_id)
        }).map(move |m| (map, m))
    })
}

fn show_design_origin(ui: &mut Ui, map: &MethodMap, mapping: &rc_core::ImplMapping, jump: &mut Option<JumpTarget>) {
    let Some(node) = map.nodes.iter().find(|node| node.id == mapping.node_id) else {
        ui.weak(format!("设计节点已移除 · {}", mapping.node_id));
        return;
    };
    if ui.small_button(format!("← {} / {}", map.title, node.title))
        .on_hover_text("返回对应的架构模块或流程步骤")
        .clicked()
    {
        *jump = Some(JumpTarget::MethodNode {
            map_id: map.id.clone(),
            node_id: node.id.clone(),
        });
    }
}

fn show_version_changes(ui: &mut Ui, db: &Db, base: &ModelVersion, target: &ModelVersion,
                        diff: &rc_core::derive::VersionDiff, jump: &mut Option<JumpTarget>) {
    let name = |v: &ModelVersion| v.label.clone().unwrap_or_else(|| v.id.clone());
    ui.small(format!("参照 {}  →  当前 {}", name(base), name(target)));
    ui.small(format!("代码提交 {}  →  {}", base.commit, target.commit));
    if base.diff_hash != target.diff_hash || base.dirty || target.dirty {
        let working_tree = |v: &ModelVersion| v.diff_hash.clone()
            .unwrap_or_else(|| if v.dirty { "未记录差异".into() } else { "无未提交改动".into() });
        ui.small(format!("工作区差异 {}  →  {}", working_tree(base), working_tree(target)));
    }
    for (key, old, new) in &diff.param_diffs {
        ui.small(format!("参数 {key} · {old} → {new}"));
    }
    let (Some(old), Some(new)) = (db.snapshot_of_version(&base.id), db.snapshot_of_version(&target.id)) else {
        ui.weak("缺少结构快照，只能查看代码提交与参数差异。");
        return;
    };
    ui.small(format!("组件连接增加 {} 条、移除 {} 条", diff.edges_added, diff.edges_removed));
    for (snapshot, version, lineage, change) in
        diff.removed_lineages.iter().map(|(id, _)| (old, base, id, "移除"))
            .chain(diff.added_lineages.iter().map(|id| (new, target, id, "新增")))
    {
        let title = snapshot.components.iter().find(|c| c.lineage_id == *lineage)
            .map(|c| c.title.as_str()).unwrap_or(lineage);
        if ui.small_button(format!("{change} · {title}")).on_hover_text("在所属快照中查看组件").clicked() {
            *jump = Some(JumpTarget::BaselineComponent {
                baseline_id: snapshot.baseline_id.clone(),
                version_id: version.id.clone(),
                lineage_id: Some(lineage.clone()),
            });
        }
    }
    for c in &diff.modified_components {
        let mut changes = Vec::new();
        if c.title_changed { changes.push("名称".to_owned()); }
        if c.code_changed { changes.push("代码位置".to_owned()); }
        if c.ports_changed { changes.push("端口".to_owned()); }
        changes.extend(c.param_keys_changed.iter().map(|k| format!("参数 {k}")));
        ui.small(format!("{} · {}", c.title, changes.join("、")));
    }
    if !target.planned_changes.is_empty() {
        ui.strong("原计划");
        for plan in &target.planned_changes {
            ui.small(&plan.description);
        }
    }
}

fn edit_motivations(
    ui: &mut Ui,
    db: &mut Db,
    version: &ModelVersion,
    submit: &mut Submit,
    jump: &mut Option<JumpTarget>,
) -> Result<(), String> {
    let mut toggle = None;
    let mut options = Vec::new();
    for p in db.phenomena.values() {
        options.push((&p.id, format!("现象 · {}", p.title), JumpTarget::Phenomenon(p.id.clone())));
    }
    for h in db.hypotheses.values() {
        options.push((&h.id, format!("假设 H{} · {}", h.seq, h.statement), JumpTarget::Hypothesis(h.id.clone())));
    }
    for s in db.solutions.values() {
        options.push((&s.id, format!("方案 S{} · {}", s.seq, s.title), JumpTarget::Solution(s.id.clone())));
    }
    ui.horizontal_wrapped(|ui| {
        ui.strong("为什么改动");
        ui.menu_button("＋ 关联依据", |ui| {
            ui.set_max_width(320.0);
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                if options.is_empty() {
                    ui.weak("项目中暂无可关联的现象、假设或方案。");
                }
                for (id, label, _) in &options {
                    let linked = db.links.find(&version.id, Role::MotivatedBy, id).is_some();
                    if ui.selectable_label(linked, label).clicked() {
                        toggle = Some((*id).clone());
                        ui.close();
                    }
                }
            });
        }).response.on_hover_text("只记录改动动机，不会把方案标记为已经实现。");
    });
    if !version.note.is_empty() {
        ui.small(&version.note);
    }
    for id in db.links.targets(&version.id, Role::MotivatedBy) {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("×").on_hover_text("仅解除关联").clicked() {
                toggle = Some(id.clone());
            }
            if let Some((_, label, link)) = options.iter().find(|(key, _, _)| *key == id) {
                if ui.link(label).clicked() {
                    *jump = Some(link.clone());
                }
            } else {
                ui.weak(format!("原记录不可用 · {id}"));
            }
        });
    }
    if let Some(id) = toggle {
        let mut after = db.links.clone();
        if after.remove(&version.id, Role::MotivatedBy, &id).is_none() {
            after.insert_checked(Link::new(&version.id, Role::MotivatedBy, id), Layer::Project)
                .map_err(|e| e.to_string())?;
        }
        let change = Change::Links { before: db.links.clone(), after };
        submit(db, Command::new(db, "更新版本改动动机", vec![change]))?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum DrillLevel {
    #[default]
    Root,
    SubComponents(Id),
    ComputeGraph {
        graph_id: Id,
        lineage_id: Id,
    },
}

pub struct BaselinesState {
    pub selected_baseline: Option<Id>,
    pub selected_version: Option<Id>,
    pub selected_lineage: Option<Id>,
    pub drill: DrillLevel,
    compare: CompareBase,
    pending_component_focus: bool,
    pub show_left: bool,
    pub show_right: bool,
    pub project_root: Option<PathBuf>,
    pub status_hint: Option<String>,
    camera: GraphCamera,
    last_view_key: (Option<Id>, DrillLevel),
    // 新建基线
    new_bl_name: String,
    new_bl_paper_only: bool,
    // 派生版本
    new_ver_label: String,
    new_ver_note: String,
    new_ver_param_key: String,
    new_ver_param_val: String,
    new_comp_title: String,
    new_comp_parent_lin: Option<Id>,
    // 改动记录行内新增
    new_change_bullet: String,
    // 基于当前版本快速新建实验
    show_new_exp: bool,
    new_exp_title: String,
    new_exp_hyp: String,
    // 备注编辑
    edit_note_lin: Option<Id>,
    edit_note_text: String,
    selected_trace: Option<Id>,
    selected_operator: Option<Id>,
    source_draft: Option<((Id, Id, Option<Id>), source_code::Draft)>,
    new_comp_code: source_code::Draft,
    drag_lin: Option<(Id, Pos)>,
}

impl Default for BaselinesState {
    fn default() -> Self {
        Self {
            selected_baseline: None,
            selected_version: None,
            selected_lineage: None,
            drill: DrillLevel::Root,
            compare: CompareBase::Parent,
            pending_component_focus: false,
            show_left: true,
            show_right: false,
            project_root: None,
            status_hint: None,
            camera: GraphCamera::default(),
            last_view_key: (None, DrillLevel::Root),
            new_bl_name: String::new(),
            new_bl_paper_only: false,
            new_ver_label: String::new(),
            new_ver_note: String::new(),
            new_ver_param_key: String::new(),
            new_ver_param_val: String::new(),
            new_comp_title: String::new(),
            new_comp_parent_lin: None,
            new_change_bullet: String::new(),
            show_new_exp: false,
            new_exp_title: String::new(),
            new_exp_hyp: String::new(),
            edit_note_lin: None,
            edit_note_text: String::new(),
            selected_trace: None,
            selected_operator: None,
            source_draft: None,
            new_comp_code: source_code::Draft::default(),
            drag_lin: None,
        }
    }
}

fn source_version(
    db: &Db, parent: &ModelVersion, lineage: &str, operator: Option<&str>,
    reference: Option<rc_core::CodeRef>,
) -> Result<(ModelVersion, StructureSnapshot), String> {
    let mut snap = db.snapshot_of_version(&parent.id).ok_or("找不到版本快照")?.clone();
    let component = snap.components.iter_mut().find(|c| c.lineage_id == lineage).ok_or("找不到组件")?;
    let name = if let Some(id) = operator {
        let node = snap.graphs.iter_mut().find(|g| g.lineage_id == lineage &&
            Some(&g.id) == component.static_graph_id.as_ref())
            .and_then(|g| g.nodes.iter_mut().find(|n| n.id == id)).ok_or("找不到算子")?;
        node.code_ref = reference;
        &node.op
    } else {
        component.code_ref = reference;
        &component.title
    };
    let note = format!("更新 {name} 的源码位置");
    snap.id = new_id(Kind::Snapshot);
    snap.created_at = now_ms();
    snap.hash = snap.compute_hash();
    let version = ModelVersion {
        id: new_id(Kind::Version), parent_id: Some(parent.id.clone()),
        label: Some(format!("{} · 源码定位", parent.label.as_deref().unwrap_or(&parent.id))),
        changes_summary: vec![note.clone()], note, created_at: snap.created_at,
        snapshot_id: Some(snap.id.clone()), planned_changes: vec![], borrows_from: vec![],
        ..parent.clone()
    };
    Ok((version, snap))
}

impl BaselinesState {
    pub fn set_project_root(&mut self, root: PathBuf) {
        self.project_root = Some(root);
    }

    pub fn focus(&mut self, baseline_id: &str, version_id: &str, lineage_id: Option<&str>) {
        self.pending_component_focus = lineage_id.is_some();
        self.new_comp_parent_lin = None;
        self.selected_baseline = Some(baseline_id.to_owned());
        self.selected_version = Some(version_id.to_owned());
        self.selected_lineage = lineage_id.map(str::to_owned);
        self.drill = DrillLevel::Root;
        self.edit_note_lin = None;
        self.status_hint = None;
        self.show_right = true;
        self.camera.request_fit();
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
            self.drill = DrillLevel::Root;
            self.camera.request_fit();
        }

        // 顶部栏：侧栏开关 + 新建基线
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            if ui
                .button(if self.show_left {
                    "◂ 收起版本树"
                } else {
                    "▸ 基线与版本树"
                })
                .on_hover_text("折叠/展开左侧基线与版本树面板")
                .clicked()
            {
                self.show_left = !self.show_left;
            }
            if ui
                .button(if self.show_right {
                    "收起详情 ▸"
                } else {
                    "◂ 组件代码与研究链"
                })
                .on_hover_text("折叠/展开右侧组件详情、源码与研究链面板")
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
                .on_hover_text("一键收起两侧边栏，全宽查看架构与算子图")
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
            ui.label(theme::text("基线与版本架构管理", theme::TITLE).strong());
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.new_bl_name)
                    .hint_text("新建基线名，如：DenseRAG")
                    .desired_width(165.0),
            );
            ui.checkbox(&mut self.new_bl_paper_only, "仅论文");
            if ui.button("＋ 新建基线").clicked() && !self.new_bl_name.trim().is_empty() {
                let now = now_ms();
                let bl_id = new_id(Kind::Baseline);
                let lin_id = new_id(Kind::Lineage);
                let mm_id = new_id(Kind::MethodMap);
                let mv_id = new_id(Kind::Version);
                let name = self.new_bl_name.trim().to_owned();
                let mut snap = StructureSnapshot {
                    id: new_id(Kind::Snapshot),
                    baseline_id: bl_id.clone(),
                    hash: String::new(),
                    components: vec![BaselineComponent {
                        lineage_id: lin_id.clone(),
                        parent_lineage_id: None,
                        title: format!("{name} 主干模块"),
                        component_type: Some("主干".into()),
                        ports: vec![],
                        params: Default::default(),
                        code_ref: None,
                        static_graph_id: None,
                        default_pos: Pos::new(40., 60.),
                    }],
                    edges: vec![],
                    graphs: vec![],
                    created_at: now,
                };
                snap.hash = snap.compute_hash();
                let mm = MethodMap {
                    id: mm_id.clone(),
                    title: format!("{name} 抽象架构与流程"),
                    kind: MethodMapKind::Hybrid,
                    baseline_id: Some(bl_id.clone()),
                    version_id: Some(mv_id.clone()),
                    paper_ids: vec![],
                    solution_ids: vec![],
                    nodes: vec![MethodNode {
                        id: format!("mn_{}", now % 100000),
                        parent_id: None,
                        title: format!("{name} 核心流程"),
                        kind: MethodNodeKind::Module,
                        summary: String::new(),
                        origin: ProvenanceOrigin::PaperExplicit,
                        source_ref: None,
                        code_ref: None,
                        exit_condition: None,
                        pos: Pos::new(60., 80.),
                    }],
                    edges: vec![],
                    mappings: vec![],
                    created_at: now,
                    updated_at: now,
                };
                let mv = ModelVersion {
                    id: mv_id.clone(),
                    parent_id: None,
                    label: Some(format!("{name} v0")),
                    commit: "init".into(),
                    params: serde_json::json!({}),
                    diff_hash: None,
                    dirty: false,
                    fingerprint: fingerprint("init", None, &serde_json::json!({})),
                    note: "基线初版".into(),
                    created_at: now,
                    baseline_id: Some(bl_id.clone()),
                    snapshot_id: Some(snap.id.clone()),
                    method_map_id: Some(mm_id),
                    changes_summary: vec!["创建基线初始版本与对应抽象架构".into()],
                    borrows_from: vec![],
                    planned_changes: vec![],
                };
                let bl = Baseline {
                    id: bl_id.clone(),
                    name,
                    summary: String::new(),
                    paper_only: self.new_bl_paper_only,
                    reported_metrics: vec![],
                    root_version_id: Some(mv_id.clone()),
                    created_at: now,
                };
                let lm = LineageMeta {
                    id: lin_id.clone(),
                    baseline_id: bl_id.clone(),
                    pos: Pos::new(40., 60.),
                    note: String::new(),
                    body: vec![],
                };
                let cmd = Command::new(
                    db,
                    "新建基线、初版快照与抽象架构",
                    vec![
                        Change::put(db, bl),
                        Change::put(db, snap),
                        Change::put(db, lm),
                        Change::put(db, mm),
                        Change::put(db, mv),
                    ],
                );
                submit(db, cmd)?;
                self.selected_baseline = Some(bl_id);
                self.selected_version = Some(mv_id);
                self.selected_lineage = Some(lin_id);
                self.drill = DrillLevel::Root;
                self.new_bl_name.clear();
                self.camera.request_fit();
            }
            Ok(())
        })
        .inner?;
        ui.add_space(4.0);

        // 动态三栏宽度
        let total_w = ui.available_width();
        let left_w = if self.show_left { 210.0 } else { 0.0 };
        let right_w = if self.show_right { 328.0 } else { 0.0 };
        let sep_w = (if self.show_left { 12.0 } else { 0.0 })
            + (if self.show_right { 12.0 } else { 0.0 });
        let center_w = (total_w - left_w - right_w - sep_w).max(320.0);

        // 确保 selected_version 与当前选中基线同步（即使左栏被折叠）
        if let Some(bl_id) = self.selected_baseline.clone() {
            let mut versions: Vec<&ModelVersion> = db
                .versions
                .values()
                .filter(|v| v.baseline_id.as_deref() == Some(bl_id.as_str()))
                .collect();
            versions.sort_by_key(|v| v.created_at);
            if self
                .selected_version
                .as_ref()
                .is_none_or(|id| !versions.iter().any(|v| v.id == *id))
            {
                self.selected_version = versions.first().map(|v| v.id.clone());
                self.drill = DrillLevel::Root;
                self.camera.request_fit();
            }
        }

        ui.horizontal_top(|ui| -> Result<(), String> {
            // 左栏：基线列表 + 带时间戳与改动摘要的版本树 + 派生版本
            if self.show_left {
                ui.vertical(|ui| -> Result<(), String> {
                    ui.set_width(left_w);
                    egui::ScrollArea::vertical()
                        .id_salt("bl_left_tree")
                        .show(ui, |ui| -> Result<(), String> {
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
                                    self.new_comp_parent_lin = None;
                                    self.selected_lineage = None;
                                    self.drill = DrillLevel::Root;
                                    self.edit_note_lin = None;
                                    self.status_hint = None;
                                    self.camera.request_fit();
                                }
                            }

                            let Some(bl_id) = self.selected_baseline.clone() else {
                                return Ok(());
                            };
                            let Some(bl) = db.baselines.get(&bl_id).cloned() else {
                                return Ok(());
                            };
                            ui.separator();
                            if !bl.summary.is_empty() {
                                ui.small(&bl.summary);
                            }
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

                            ui.separator();
                            ui.strong("版本树（按时间）");
                            let mut versions: Vec<ModelVersion> = db
                                .versions
                                .values()
                                .filter(|v| v.baseline_id.as_deref() == Some(bl_id.as_str()))
                                .cloned()
                                .collect();
                            versions.sort_by_key(|v| v.created_at);
                            for v in &versions {
                                let sel = self.selected_version.as_deref() == Some(v.id.as_str());
                                let prefix = if v.parent_id.is_some() { "  · " } else { "● " };
                                let label =
                                    format!("{}{}", prefix, v.label.as_deref().unwrap_or(&v.id));
                                if ui.selectable_label(sel, label).clicked() {
                                    self.selected_version = Some(v.id.clone());
                                    self.selected_lineage = None;
                                    self.new_comp_parent_lin = None;
                                    self.drill = DrillLevel::Root;
                                    self.edit_note_lin = None;
                                    self.status_hint = None;
                                    self.camera.request_fit();
                                }
                                if let Some(parent) = v.parent_id.as_ref().and_then(|id| db.versions.get(id)) {
                                    ui.small(format!("源自 {}", parent.label.as_deref().unwrap_or(&parent.id)));
                                }
                                let ts = format_timestamp_ms(v.created_at);
                                let first_change = v
                                    .changes_summary
                                    .first()
                                    .map(String::as_str)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(v.note.as_str());
                                ui.label(
                                    RichText::new(format!("    {ts}"))
                                        .monospace()
                                        .size(theme::CAPTION)
                                        .color(palette.muted),
                                );
                                if !first_change.is_empty() {
                                    let short: String = first_change.chars().take(20).collect();
                                    let ellipsis = if first_change.chars().count() > 20 {
                                        "…"
                                    } else {
                                        ""
                                    };
                                    ui.label(
                                        RichText::new(format!("    改：{short}{ellipsis}"))
                                            .size(theme::CAPTION)
                                            .color(palette.subtle),
                                    );
                                }
                                ui.add_space(3.0);
                            }

                            // 派生新版本（记录改动说明与参数/组件变动）
                            if let Some(cur_vid) = self.selected_version.clone() {
                                if let Some(cur_v) = db.versions.get(&cur_vid).cloned() {
                                    ui.separator();
                                    ui.collapsing("＋ 从当前版本派生", |ui| -> Result<(), String> {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_ver_label)
                                                .hint_text("新版本名，如：v3 稀疏重排"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_ver_note)
                                                .hint_text("改动原因及预期效果"),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.new_ver_param_key,
                                                )
                                                .hint_text("参数键")
                                                .desired_width(78.0),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.new_ver_param_val,
                                                )
                                                .hint_text("新值")
                                                .desired_width(78.0),
                                            );
                                        });
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_comp_title)
                                                .hint_text("可选：新增组件名（留空复用快照）"),
                                        );
                                        if let Some(parent_lin) = self.new_comp_parent_lin.clone() {
                                            ui.horizontal(|ui| {
                                                ui.small(format!("归属父组件：{parent_lin}"));
                                                if ui.small_button("×").clicked() {
                                                    self.new_comp_parent_lin = None;
                                                }
                                            });
                                        }
                                        let new_code = if !self.new_comp_title.trim().is_empty() {
                                            ui.collapsing("组件源码位置（可选）", |ui| {
                                                self.new_comp_code.fields(ui, self.project_root.as_deref());
                                            });
                                            self.new_comp_code.parse(self.project_root.as_deref(), None,
                                                &db.baselines[&bl_id].name, &cur_v.commit)
                                        } else { Ok(None) };
                                        if let Err(msg) = new_code.as_ref() { warn_box(ui, msg); }
                                        if ui.add_enabled(new_code.is_ok(), egui::Button::new("创建派生版本")).clicked() {
                                            let now = now_ms();
                                            let mut params = cur_v.params.clone();
                                            let mut summary_items = Vec::new();
                                            if !self.new_ver_note.trim().is_empty() {
                                                summary_items
                                                    .push(self.new_ver_note.trim().to_owned());
                                            }
                                            if !self.new_ver_param_key.trim().is_empty() {
                                                if let Some(obj) = params.as_object_mut() {
                                                    let val = self
                                                        .new_ver_param_val
                                                        .trim()
                                                        .parse::<f64>()
                                                        .map(|n| serde_json::json!(n))
                                                        .unwrap_or_else(|_| {
                                                            serde_json::json!(
                                                                self.new_ver_param_val.trim()
                                                            )
                                                        });
                                                    obj.insert(
                                                        self.new_ver_param_key.trim().to_owned(),
                                                        val,
                                                    );
                                                    summary_items.push(format!(
                                                        "参数 {} = {}",
                                                        self.new_ver_param_key.trim(),
                                                        self.new_ver_param_val.trim()
                                                    ));
                                                }
                                            }
                                            let mut changes = Vec::new();
                                            let snap_id = if !self.new_comp_title.trim().is_empty()
                                            {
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
                                                        created_at: now,
                                                    });
                                                snap.id = new_id(Kind::Snapshot);
                                                snap.created_at = now;
                                                let lin_id = new_id(Kind::Lineage);
                                                let pos = Pos::new(
                                                    40. + (snap.components.len() as f32 % 4.0)
                                                        * 220.0,
                                                    150.0,
                                                );
                                                snap.components.push(BaselineComponent {
                                                    lineage_id: lin_id.clone(),
                                                    parent_lineage_id: self
                                                        .new_comp_parent_lin
                                                        .clone(),
                                                    title: self.new_comp_title.trim().to_owned(),
                                                    component_type: Some(
                                                        if self.new_comp_parent_lin.is_some() {
                                                            "子模块"
                                                        } else {
                                                            "模块"
                                                        }
                                                        .into(),
                                                    ),
                                                    ports: vec![],
                                                    params: Default::default(),
                                                    code_ref: new_code?,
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
                                                summary_items.push(format!(
                                                    "新增组件：{}",
                                                    self.new_comp_title.trim()
                                                ));
                                                Some(sid)
                                            } else {
                                                cur_v.snapshot_id.clone()
                                            };
                                            let note_str = if !self.new_ver_note.trim().is_empty() {
                                                self.new_ver_note.trim().to_owned()
                                            } else if !summary_items.is_empty() {
                                                summary_items.join("；")
                                            } else {
                                                "界面派生版本".into()
                                            };
                                            let next_v = ModelVersion {
                                                id: new_id(Kind::Version),
                                                parent_id: Some(cur_v.id.clone()),
                                                label: Some(
                                                    if self.new_ver_label.trim().is_empty() {
                                                        "新派生版本".into()
                                                    } else {
                                                        self.new_ver_label.trim().to_owned()
                                                    },
                                                ),
                                                commit: cur_v.commit.clone(),
                                                fingerprint: fingerprint(
                                                    &cur_v.commit,
                                                    None,
                                                    &params,
                                                ),
                                                params,
                                                diff_hash: None,
                                                dirty: false,
                                                note: note_str,
                                                created_at: now,
                                                baseline_id: Some(bl_id.clone()),
                                                snapshot_id: snap_id,
                                                method_map_id: cur_v.method_map_id.clone(),
                                                changes_summary: summary_items,
                                                borrows_from: vec![],
                                                planned_changes: vec![],
                                            };
                                            let vid = next_v.id.clone();
                                            changes.push(Change::put(db, next_v));
                                            let cmd = Command::new(db, "派生模型版本", changes);
                                            submit(db, cmd)?;
                                            self.selected_version = Some(vid);
                                            self.drill = DrillLevel::Root;
                                            self.selected_lineage = None;
                                            self.compare = CompareBase::Parent;
                                            self.new_ver_label.clear();
                                            self.new_ver_note.clear();
                                            self.new_ver_param_key.clear();
                                            self.new_ver_param_val.clear();
                                            self.new_comp_title.clear();
                                            self.new_comp_code = source_code::Draft::default();
                                            self.new_comp_parent_lin = None;
                                            self.camera.request_fit();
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
            }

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
            if self.pending_component_focus {
                self.pending_component_focus = false;
                self.drill = snap.as_ref().and_then(|s| s.components.iter()
                    .find(|c| Some(&c.lineage_id) == self.selected_lineage.as_ref()))
                    .and_then(|c| c.parent_lineage_id.clone())
                    .map(DrillLevel::SubComponents)
                    .unwrap_or_default();
            }
            if matches!(self.compare, CompareBase::Version(_)) && self.compare.resolve(db, &ver).is_none() {
                self.compare = CompareBase::Parent;
            }
            let base = self.compare.resolve(db, &ver);
            let diff = base.and_then(|v| {
                let mut diff = version_diff(db, &ver.id, Some(&v.id))?;
                // 缺少参照快照不能判定所有组件都是新加的。
                if db.snapshot_of_version(&v.id).is_none() || snap.is_none() {
                    diff.added_lineages.clear();
                    diff.plan_conflicts.clear();
                }
                if ver.parent_id.as_ref() != Some(&v.id) {
                    diff.plan_conflicts.clear();
                }
                Some(diff)
            });
            let chain = version_research_chain(db, &ver.id);

            let view_key = (Some(ver.id.clone()), self.drill.clone());
            if self.last_view_key != view_key {
                self.selected_operator = None;
                self.last_view_key = view_key;
                self.camera.request_fit();
            }

            // 中栏：版本元信息 + 独立抽象架构 + 研究链条 + 改动记录与差异 + 无限可下钻画布
            let mut moved_lin: Option<(Id, Pos)> = None;
            let mut create_method_map_for_ver = false;
            let mut add_change_bullet: Option<String> = None;
            let mut create_exp_req: Option<(String, Option<Id>)> = None;

            ui.vertical(|ui| {
                ui.set_width(center_w);

                // 第 1 行：版本名 + 创建时间 + 代码版本 + 独立抽象架构入口
                ui.horizontal_wrapped(|ui| {
                    ui.strong(ver.label.as_deref().unwrap_or(&ver.id));
                    badge(
                        ui,
                        &format!("时间 {}", format_timestamp_ms(ver.created_at)),
                        palette.ink,
                        palette.bg,
                    );
                    badge(
                        ui,
                        &format!(
                            "代码 {} · 指纹 {}",
                            ver.commit,
                            &ver.fingerprint[..ver.fingerprint.len().min(8)]
                        ),
                        palette.flow,
                        palette.flow_bg,
                    );
                    if let Some(s) = &snap {
                        badge(
                            ui,
                            &format!("快照 {}", &s.hash[..s.hash.len().min(8)]),
                            palette.muted,
                            palette.bg,
                        );
                    }
                    let label = match (&self.compare, base) {
                        (CompareBase::Off, _) => "关闭版本对比".to_owned(),
                        (_, Some(v)) => format!("参照 · {}", v.label.as_deref().unwrap_or(&v.id)),
                        _ => "选择参照版本".to_owned(),
                    };
                    egui::ComboBox::from_id_salt("baseline_compare_version")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.compare, CompareBase::Off, "关闭对比");
                            ui.selectable_value(&mut self.compare, CompareBase::Parent, "默认使用父版本");
                            let mut versions: Vec<_> = db.versions.values()
                                .filter(|v| v.id != ver.id && v.baseline_id == ver.baseline_id)
                                .collect();
                            versions.sort_by_key(|v| v.created_at);
                            for v in versions {
                                ui.selectable_value(&mut self.compare, CompareBase::Version(v.id.clone()),
                                    v.label.as_deref().unwrap_or(&v.id)).on_hover_text(&v.id);
                            }
                        });
                    if let (Some(base), Some(diff)) = (base, &diff) {
                        ui.menu_button("差异明细", |ui| {
                            ui.set_max_width(400.0);
                            egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                                show_version_changes(ui, db, base, &ver, diff, &mut jump);
                            });
                        });
                    }
                    if ui.small_button("改动动机与出处").clicked() {
                        self.show_right = true;
                    }
                });

                // 第 2 行：独立抽象架构 + 版本研究链（方案 / 实验 / 假设 / 判定 / 结论）
                Frame::new()
                    .fill(palette.bg)
                    .stroke(Stroke::new(1.0, palette.line))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        // 抽象架构入口
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("独立抽象架构：")
                                    .size(theme::META)
                                    .color(palette.muted),
                            );
                            if chain.method_map_ids.is_empty() {
                                ui.weak("尚未关联");
                            } else {
                                for mid in &chain.method_map_ids {
                                    let title = db
                                        .method_maps
                                        .get(mid)
                                        .map(|m| m.title.as_str())
                                        .unwrap_or(mid.as_str());
                                    if ui
                                        .small_button(format!("打开：{title} →"))
                                        .on_hover_text("跳转到该基线版本对应的抽象架构与流程图")
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::MethodNode {
                                            map_id: mid.clone(),
                                            node_id: String::new(),
                                        });
                                    }
                                }
                            }
                            if ui
                                .small_button("＋ 为此版本新建抽象架构")
                                .on_hover_text("从当前基线组件自动生成一张绑定到此版本的独立抽象架构图")
                                .clicked()
                            {
                                create_method_map_for_ver = true;
                            }
                        });

                        // 研究链：对应实验 · 检验假设 · 方案 · 判定/结论
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("研究关联：")
                                    .size(theme::META)
                                    .color(palette.muted),
                            );
                            if !chain.solutions.is_empty() {
                                for (sid, title, role) in &chain.solutions {
                                    let tag = match role {
                                        rc_core::ImplRole::Full => "完整",
                                        rc_core::ImplRole::Ablation => "消融",
                                    };
                                    let seq = db.solutions.get(sid).map(|s| s.seq).unwrap_or(0);
                                    if ui
                                        .small_button(format!("S{seq}[{tag}] {title}"))
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Solution(sid.clone()));
                                    }
                                }
                            }
                            if chain.experiments.is_empty() {
                                badge(ui, "暂无关联实验", palette.muted, palette.panel);
                            } else {
                                for (eid, title, role) in &chain.experiments {
                                    if ui
                                        .small_button(format!("实验 · {title} [{role}]"))
                                        .on_hover_text("点击跳转到该实验详情与指标对比")
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Experiment(eid.clone()));
                                    }
                                }
                            }
                            if ui
                                .small_button("＋ 基于此版本新建实验")
                                .clicked()
                            {
                                self.show_new_exp = !self.show_new_exp;
                            }
                            if !chain.hypotheses.is_empty() {
                                ui.separator();
                                ui.label(
                                    RichText::new("对应假设：")
                                        .size(theme::META)
                                        .color(palette.muted),
                                );
                                for (hid, seq, stmt, status) in &chain.hypotheses {
                                    if ui
                                        .small_button(format!("H{seq} [{status}]"))
                                        .on_hover_text(stmt)
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Hypothesis(hid.clone()));
                                    }
                                }
                            }
                            if !chain.verdicts.is_empty() {
                                ui.separator();
                                for (vid, kind, note) in &chain.verdicts {
                                    let htag = db
                                        .verdicts
                                        .get(vid)
                                        .and_then(|v| db.hypotheses.get(&v.hypothesis_id))
                                        .map(|h| format!("H{}", h.seq))
                                        .unwrap_or_else(|| "判定".into());
                                    if ui
                                        .small_button(format!("{htag}·{}", kind.label()))
                                        .on_hover_text(note)
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Verdict(vid.clone()));
                                    }
                                }
                            }
                            if !chain.claims.is_empty() {
                                for (cid, seq, stmt) in &chain.claims {
                                    if ui
                                        .small_button(format!("结论 C{seq}"))
                                        .on_hover_text(stmt)
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Claim(cid.clone()));
                                    }
                                }
                            }
                        });

                        // 展开：一键基于当前版本创建实验并关联假设
                        if self.show_new_exp {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.new_exp_title)
                                        .hint_text("实验名称，如：验证重排器跨段召回")
                                        .desired_width(210.0),
                                );
                                let h_label = db
                                    .hypotheses
                                    .get(&self.new_exp_hyp)
                                    .map(|h| format!("H{} {}", h.seq, h.statement))
                                    .unwrap_or_else(|| "可选：检验哪条假设".into());
                                egui::ComboBox::from_id_salt("bl_new_exp_hyp")
                                    .selected_text(h_label.chars().take(22).collect::<String>())
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut self.new_exp_hyp,
                                            String::new(),
                                            "暂不关联假设",
                                        );
                                        for h in db.hypotheses.values() {
                                            ui.selectable_value(
                                                &mut self.new_exp_hyp,
                                                h.id.clone(),
                                                format!("H{} {}", h.seq, h.statement),
                                            );
                                        }
                                    });
                                if ui.button("创建并关联").clicked() {
                                    let title = if self.new_exp_title.trim().is_empty() {
                                        format!(
                                            "{} 验证实验",
                                            ver.label.as_deref().unwrap_or(&ver.id)
                                        )
                                    } else {
                                        self.new_exp_title.trim().to_owned()
                                    };
                                    let hyp = (!self.new_exp_hyp.is_empty())
                                        .then(|| self.new_exp_hyp.clone());
                                    create_exp_req = Some((title, hyp));
                                }
                            });
                        }

                        // 本次版本改动记录 + 自动结构/参数差异
                        let has_changes = !ver.changes_summary.is_empty()
                            || !ver.note.trim().is_empty()
                            || diff.is_some();
                        if has_changes {
                            ui.add_space(3.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("改动记录：")
                                        .size(theme::META)
                                        .color(palette.muted),
                                );
                                if !ver.changes_summary.is_empty() {
                                    for item in &ver.changes_summary {
                                        badge(ui, item, palette.ink, palette.panel);
                                    }
                                } else if !ver.note.trim().is_empty() {
                                    ui.small(&ver.note);
                                }
                                if let Some(d) = &diff {
                                    if d.reused_snapshot {
                                        badge(
                                            ui,
                                            "共用结构快照",
                                            palette.ok,
                                            palette.flow_bg,
                                        );
                                    }
                                    if !d.added_lineages.is_empty() {
                                        badge(
                                            ui,
                                            &format!("+{} 组件", d.added_lineages.len()),
                                            palette.ok,
                                            palette.flow_bg,
                                        );
                                    }
                                    if !d.modified_components.is_empty() {
                                        badge(
                                            ui,
                                            &format!("~{} 修改", d.modified_components.len()),
                                            palette.warn,
                                            palette.warn_bg,
                                        );
                                    }
                                    if !d.removed_lineages.is_empty() {
                                        badge(
                                            ui,
                                            &format!("-{} 移除", d.removed_lineages.len()),
                                            palette.bad,
                                            palette.warn_bg,
                                        );
                                    }
                                    for (k, old, new) in &d.param_diffs {
                                        badge(
                                            ui,
                                            &format!("{k}: {old}→{new}"),
                                            palette.flow,
                                            palette.flow_bg,
                                        );
                                    }
                                }
                            });
                            if let Some(d) = &diff {
                                for conflict in &d.plan_conflicts {
                                    warn_box(ui, conflict);
                                }
                            }
                        }
                    });

                // 第 3 行：层级面包屑导航（顶层组件 › 子模块 › 静态算子图）
                ui.add_space(3.0);
                let mut next_drill: Option<DrillLevel> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("层级：")
                            .size(theme::META)
                            .color(palette.muted),
                    );
                    let at_root = self.drill == DrillLevel::Root;
                    if ui
                        .selectable_label(at_root, ver.label.as_deref().unwrap_or(&ver.id))
                        .clicked()
                    {
                        next_drill = Some(DrillLevel::Root);
                    }
                    match &self.drill {
                        DrillLevel::Root => {}
                        DrillLevel::SubComponents(parent_lin) => {
                            let pname = snap
                                .as_ref()
                                .and_then(|s| {
                                    s.components
                                        .iter()
                                        .find(|c| c.lineage_id == *parent_lin)
                                })
                                .map(|c| c.title.as_str())
                                .unwrap_or(parent_lin.as_str());
                            ui.label(RichText::new("›").color(palette.muted));
                            let _ = ui.selectable_label(true, format!("子模块：{pname}"));
                            ui.separator();
                            if ui.small_button("↑ 返回顶层架构").clicked() {
                                next_drill = Some(DrillLevel::Root);
                            }
                        }
                        DrillLevel::ComputeGraph {
                            graph_id,
                            lineage_id,
                        } => {
                            let comp = snap.as_ref().and_then(|s| {
                                s.components
                                    .iter()
                                    .find(|c| c.lineage_id == *lineage_id)
                            });
                            if let Some(parent_lin) = comp.and_then(|c| c.parent_lineage_id.as_ref())
                            {
                                let pname = snap
                                    .as_ref()
                                    .and_then(|s| {
                                        s.components
                                            .iter()
                                            .find(|c| c.lineage_id == *parent_lin)
                                    })
                                    .map(|c| c.title.as_str())
                                    .unwrap_or(parent_lin.as_str());
                                ui.label(RichText::new("›").color(palette.muted));
                                if ui.selectable_label(false, pname).clicked() {
                                    next_drill =
                                        Some(DrillLevel::SubComponents(parent_lin.clone()));
                                }
                            }
                            let cname = comp.map(|c| c.title.as_str()).unwrap_or(lineage_id.as_str());
                            ui.label(RichText::new("›").color(palette.muted));
                            let _ = ui.selectable_label(true, format!("{cname} · 算子图 {graph_id}"));
                            ui.separator();
                            if ui.small_button("↑ 返回上层").clicked() {
                                next_drill = Some(
                                    comp.and_then(|c| c.parent_lineage_id.clone())
                                        .map(DrillLevel::SubComponents)
                                        .unwrap_or(DrillLevel::Root),
                                );
                            }
                        }
                    }
                    ui.separator();
                    ui.label(
                        RichText::new("提示：拖拽平移 · 双指/⌘滚轮缩放 · 双击组件下钻子模块/算子图")
                            .size(theme::CAPTION)
                            .color(palette.muted),
                    );
                });
                if let Some(nd) = next_drill {
                    self.drill = nd;
                    self.status_hint = None;
                    self.camera.request_fit();
                }

                // 非阻塞交互反馈条（无下级组件或计算图时明确解释并给出操作入口）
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
                                if let Some(lin_id) = self.selected_lineage.clone() {
                                    if ui
                                        .small_button("去左侧派生新版本并添加子模块")
                                        .clicked()
                                    {
                                        self.show_left = true;
                                        self.new_comp_parent_lin = Some(lin_id);
                                        self.status_hint = Some(
                                            "已在左侧「＋ 从当前版本派生」选中该父组件，填入新子模块名即可派生包含内部结构的新版本快照。".into(),
                                        );
                                    }
                                }
                                if ui.small_button("关闭提示").clicked() {
                                    self.status_hint = None;
                                }
                            });
                        });
                }

                ui.add_space(4.0);

                // 无限画布主体：根据 DrillLevel 渲染「组件层级画布」或「全画布静态算子图 + Trace」
                let canvas_h = (ui.available_height() - 8.0).max(320.0);
                match self.drill.clone() {
                    DrillLevel::ComputeGraph {
                        graph_id,
                        lineage_id,
                    } => {
                        let graph = snap
                            .as_ref()
                            .and_then(|s| s.graphs.iter().find(|g| g.id == graph_id));
                        let traces = graph_traces(db, &ver.id, &graph_id);
                        let active_trace = ui.horizontal_wrapped(|ui| {
                            ui.label("运行 / 样本 / 目标");
                            select_trace(ui, &mut self.selected_trace, &traces)
                        }).inner;
                        let (rect, bg_resp) = ui.allocate_exact_size(
                            vec2(center_w, (canvas_h - 28.0).max(260.0)),
                            Sense::click_and_drag(),
                        );
                        let mut op_positions: Vec<(Pos, egui::Vec2)> = Vec::new();
                        if let Some(g) = graph {
                            for (i, _) in g.nodes.iter().enumerate() {
                                op_positions.push((Pos::new(50. + i as f32 * 260., 90.), OP_SIZE));
                            }
                        }
                        if self.camera.needs_fit {
                            self.camera.fit_nodes(rect, &op_positions);
                        }
                        let painter = ui.painter().with_clip_rect(rect);
                        self.camera.draw_background(&painter, rect, &palette);

                        if let Some(g) = graph {
                            let mut op_rects: BTreeMap<Id, Rect> = BTreeMap::new();
                            for (i, node) in g.nodes.iter().enumerate() {
                                let pos = Pos::new(50. + i as f32 * 260., 90.);
                                op_rects
                                    .insert(node.id.clone(), self.camera.node_rect(rect, pos, OP_SIZE));
                            }
                            for (from, to) in &g.edges {
                                if let (Some(&a), Some(&b)) = (op_rects.get(from), op_rects.get(to))
                                {
                                    let p0 = a.right_center();
                                    let p3 = b.left_center();
                                    let mx = (p0.x + p3.x) * 0.5;
                                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                                        [p0, pos2(mx, p0.y), pos2(mx, p3.y), p3],
                                        false,
                                        egui::Color32::TRANSPARENT,
                                        Stroke::new(2.0 * self.camera.zoom.clamp(0.7, 1.4), palette.hyp),
                                    ));
                                    painter.circle_filled(p3, 4.0, palette.hyp);
                                }
                            }
                            for node in &g.nodes {
                                let r = op_rects[&node.id];
                                let hit = ui.interact(
                                    r.intersect(rect),
                                    ui.scope_id().with(("cg_op", &g.id, &node.id)),
                                    Sense::click(),
                                );
                                if hit.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let draw_r = paint_interactive_card(
                                    &painter,
                                    r,
                                    self.camera.zoom,
                                    false,
                                    hit.hovered(),
                                    false,
                                    &palette,
                                );
                                let z = self.camera.zoom;
                                painter.text(
                                    draw_r.min + vec2(10.0 * z, 8.0 * z),
                                    Align2::LEFT_TOP,
                                    &node.op,
                                    FontId::proportional((theme::BODY * z).clamp(10.0, 17.0)),
                                    palette.ink,
                                );
                                if let Some(cr) = &node.code_ref {
                                    painter.text(
                                        draw_r.min + vec2(10.0 * z, 30.0 * z),
                                        Align2::LEFT_TOP,
                                        source_code::compact(cr),
                                        FontId::monospace((theme::CAPTION * z).clamp(9.0, 13.0)),
                                        palette.flow,
                                    );
                                }
                                if let Some(tr) = active_trace {
                                    if let Some(stats) = tr.node_stats.get(&node.id) {
                                        painter.text(
                                            draw_r.min + vec2(10.0 * z, 50.0 * z),
                                            Align2::LEFT_TOP,
                                            format!("Trace: {stats}"),
                                            FontId::monospace((theme::CAPTION * z).clamp(9.0, 13.0)),
                                            palette.warn,
                                        );
                                    }
                                }
                                if hit.clicked() {
                                    self.selected_lineage = Some(lineage_id.clone());
                                    self.selected_operator = Some(node.id.clone());
                                    self.show_right = true;
                                }
                            }
                        } else {
                            painter.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                "未在当前快照中找到该算子计算图",
                                FontId::proportional(theme::BODY),
                                palette.muted,
                            );
                        }
                        self.camera.handle_interaction(ui, rect, &bg_resp);
                        self.camera
                            .show_controls(ui, rect, &op_positions, &palette);
                    }
                    DrillLevel::Root | DrillLevel::SubComponents(_) => {
                        let active_parent = match &self.drill {
                            DrillLevel::SubComponents(p) => Some(p.as_str()),
                            _ => None,
                        };
                        let (rect, bg_resp) = ui.allocate_exact_size(
                            vec2(center_w, canvas_h),
                            Sense::click_and_drag(),
                        );

                        let mut child_counts: BTreeMap<Id, usize> = BTreeMap::new();
                        let mut visible_comps: Vec<BaselineComponent> = Vec::new();
                        if let Some(s) = &snap {
                            for c in &s.components {
                                if let Some(pid) = &c.parent_lineage_id {
                                    *child_counts.entry(pid.clone()).or_default() += 1;
                                }
                            }
                            for c in &s.components {
                                if c.parent_lineage_id.as_deref() == active_parent {
                                    visible_comps.push(c.clone());
                                }
                            }
                        }

                        let layout_nodes: Vec<(Pos, egui::Vec2)> = visible_comps
                            .iter()
                            .map(|c| {
                                let pos = db
                                    .lineages
                                    .get(&c.lineage_id)
                                    .map(|m| m.pos)
                                    .unwrap_or(c.default_pos);
                                (pos, COMP_SIZE)
                            })
                            .collect();
                        if self.camera.needs_fit {
                            self.camera.fit_nodes(rect, &layout_nodes);
                        }

                        let painter = ui.painter().with_clip_rect(rect);
                        self.camera.draw_background(&painter, rect, &palette);

                        let mut rects: BTreeMap<Id, Rect> = BTreeMap::new();
                        for comp in &visible_comps {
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
                                self.camera.node_rect(rect, pos, COMP_SIZE),
                            );
                        }

                        // 绘制同层连线
                        if let Some(s) = &snap {
                            for e in &s.edges {
                                if let (Some(&a), Some(&b)) =
                                    (rects.get(&e.from_lin), rects.get(&e.to_lin))
                                {
                                    let p0 = a.right_center();
                                    let p3 = b.left_center();
                                    let mx = (p0.x + p3.x) * 0.5;
                                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                                        [p0, pos2(mx, p0.y), pos2(mx, p3.y), p3],
                                        false,
                                        egui::Color32::TRANSPARENT,
                                        Stroke::new(
                                            1.8 * self.camera.zoom.clamp(0.7, 1.4),
                                            palette.flow,
                                        ),
                                    ));
                                    painter.circle_filled(p3, 3.8, palette.flow);
                                    if let Some(lbl) = &e.label {
                                        let mid = pos2(mx, (p0.y + p3.y) * 0.5);
                                        let galley = painter.layout_no_wrap(
                                            lbl.clone(),
                                            FontId::proportional(
                                                (theme::CAPTION * self.camera.zoom).clamp(9.0, 14.0),
                                            ),
                                            palette.muted,
                                        );
                                        let bg = Rect::from_center_size(
                                            mid,
                                            galley.size() + vec2(6.0, 3.0),
                                        );
                                        painter.rect_filled(bg, CornerRadius::same(4), palette.panel);
                                        painter.galley(bg.min + vec2(3.0, 1.5), galley, palette.muted);
                                    }
                                }
                            }
                        }

                        let mut any_hovered = false;
                        let mut drill_req: Option<DrillLevel> = None;

                        for comp in &visible_comps {
                            let r = rects[&comp.lineage_id];
                            if !rect.intersects(r) {
                                continue;
                            }
                            let sel =
                                self.selected_lineage.as_deref() == Some(comp.lineage_id.as_str());
                            let c_cnt = child_counts.get(&comp.lineage_id).copied().unwrap_or(0);
                            let is_added = diff
                                .as_ref()
                                .is_some_and(|d| d.added_lineages.contains(&comp.lineage_id));
                            let is_mod = diff.as_ref().is_some_and(|d| {
                                d.modified_components
                                    .iter()
                                    .any(|m| m.lineage_id == comp.lineage_id)
                            });

                            let hit = ui.interact(
                                r.intersect(rect),
                                ui.scope_id().with(("bl_comp", &ver.id, &comp.lineage_id)),
                                Sense::click_and_drag(),
                            );
                            let hovered = hit.hovered();
                            let dragging = hit.dragged();
                            if hovered || dragging {
                                any_hovered = true;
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
                                sel,
                                hovered,
                                dragging,
                                &palette,
                            );
                            // 差异边框或可下钻左竖条
                            if is_added || is_mod {
                                let bc = if is_added { palette.ok } else { palette.warn };
                                painter.rect_stroke(
                                    draw_r,
                                    CornerRadius::same((10.0 * self.camera.zoom).round() as u8),
                                    Stroke::new(2.0, bc),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if c_cnt > 0 || comp.static_graph_id.is_some() {
                                let ac = if c_cnt > 0 { palette.flow } else { palette.hyp };
                                let accent = Rect::from_min_size(
                                    draw_r.min + vec2(2.0, 6.0 * self.camera.zoom),
                                    vec2(
                                        3.5 * self.camera.zoom,
                                        draw_r.height() - 12.0 * self.camera.zoom,
                                    ),
                                );
                                painter.rect_filled(accent, CornerRadius::same(2), ac);
                            }

                            let z = self.camera.zoom;
                            let pad_x = 12.0 * z;
                            let title_txt = if is_added {
                                format!("+ {}", comp.title)
                            } else if is_mod {
                                format!("~ {}", comp.title)
                            } else {
                                comp.title.clone()
                            };
                            painter.text(
                                draw_r.min + vec2(pad_x, 8.0 * z),
                                Align2::LEFT_TOP,
                                title_txt,
                                FontId::proportional((theme::BODY * z).clamp(10.0, 18.0)),
                                palette.ink,
                            );
                            let line2 = if let Some(cr) = &comp.code_ref {
                                source_code::compact(cr)
                            } else {
                                comp.lineage_id.clone()
                            };
                            painter.text(
                                draw_r.min + vec2(pad_x, 31.0 * z),
                                Align2::LEFT_TOP,
                                line2,
                                FontId::monospace((theme::CAPTION * z).clamp(9.0, 13.0)),
                                palette.muted,
                            );
                            let (tag, tag_color) = if c_cnt > 0 {
                                (format!("▸ 含 {c_cnt} 个子模块 · 双击进入"), palette.flow)
                            } else if let Some(gid) = &comp.static_graph_id {
                                (format!("▸ 算子计算图 {gid} · 双击审查"), palette.hyp)
                            } else if is_added {
                                ("+ 本版本新增 · 单击看代码".into(), palette.ok)
                            } else if is_mod {
                                ("~ 本版本已修改 · 单击看差异".into(), palette.warn)
                            } else {
                                ("叶组件 · 单击看代码与备注".into(), palette.subtle)
                            };
                            painter.text(
                                draw_r.min + vec2(pad_x, 54.0 * z),
                                Align2::LEFT_TOP,
                                tag,
                                FontId::proportional((theme::CAPTION * z).clamp(9.0, 13.0)),
                                tag_color,
                            );

                            let tip = if c_cnt > 0 {
                                format!(
                                    "「{}」包含 {} 个内部子模块。\n单击：右侧查看代码与设计出处\n双击：进入子模块画布",
                                    comp.title, c_cnt
                                )
                            } else if let Some(gid) = &comp.static_graph_id {
                                format!(
                                    "「{}」挂载了静态算子计算图 {}。\n单击：右侧查看详情\n双击：全画布打开算子图与 Trace 回放",
                                    comp.title, gid
                                )
                            } else {
                                format!(
                                    "「{}」当前为最底层组件（无子模块，也未挂载算子计算图）。\n单击：右侧查看源码、参数与研究备注\n双击：查看说明并可派生版本添加子模块",
                                    comp.title
                                )
                            };
                            hit.clone().on_hover_text(tip);

                            if hit.double_clicked() {
                                self.selected_lineage = Some(comp.lineage_id.clone());
                                self.edit_note_lin = None;
                                if c_cnt > 0 {
                                    drill_req =
                                        Some(DrillLevel::SubComponents(comp.lineage_id.clone()));
                                    self.status_hint = None;
                                } else if let Some(gid) = &comp.static_graph_id {
                                    drill_req = Some(DrillLevel::ComputeGraph {
                                        graph_id: gid.clone(),
                                        lineage_id: comp.lineage_id.clone(),
                                    });
                                    self.status_hint = None;
                                } else {
                                    self.show_right = true;
                                    self.status_hint = Some(format!(
                                        "「{}」当前快照内没有子模块，也没有挂载静态算子图，因此双击未下钻；已在右侧展示其代码位置与参数。如需拆分内部结构，可派生新版本添加子模块（历史快照保持只读）。",
                                        comp.title
                                    ));
                                }
                            } else if hit.clicked() {
                                self.selected_lineage = Some(comp.lineage_id.clone());
                                self.edit_note_lin = None;
                                self.show_right = true;
                                self.status_hint = None;
                            }

                            if dragging {
                                let base_pos = db
                                    .lineages
                                    .get(&comp.lineage_id)
                                    .map(|m| m.pos)
                                    .unwrap_or(comp.default_pos);
                                let d = hit.total_drag_delta().unwrap_or_default()
                                    / self.camera.zoom.max(0.1);
                                self.drag_lin = Some((
                                    comp.lineage_id.clone(),
                                    Pos::new(base_pos.x + d.x, base_pos.y + d.y),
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

                        if let Some(req) = drill_req {
                            self.drill = req;
                            self.camera.request_fit();
                        }

                        if !any_hovered {
                            self.camera.handle_interaction(ui, rect, &bg_resp);
                        }
                        self.camera
                            .show_controls(ui, rect, &layout_nodes, &palette);
                    }
                }
            });

            // 处理：拖动组件仅更新 LineageMeta，不触碰只读 StructureSnapshot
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

            // 处理：为当前基线版本新建独立抽象架构图（MethodMap）
            if create_method_map_for_ver {
                let now = now_ms();
                let mm_id = new_id(Kind::MethodMap);
                let vlabel = ver.label.as_deref().unwrap_or(&ver.id);
                let mut nodes = Vec::new();
                let mut mappings = Vec::new();
                if let Some(s) = &snap {
                    for (i, c) in s
                        .components
                        .iter()
                        .filter(|c| c.parent_lineage_id.is_none())
                        .enumerate()
                    {
                        let nid = format!("mn_{}_{}", now % 100000, i);
                        nodes.push(MethodNode {
                            id: nid.clone(),
                            parent_id: None,
                            title: c.title.clone(),
                            kind: MethodNodeKind::Module,
                            summary: String::new(),
                            origin: ProvenanceOrigin::Inferred,
                            source_ref: None,
                            code_ref: c.code_ref.clone(),
                            exit_condition: None,
                            pos: Pos::new(40. + i as f32 * 230., 80.),
                        });
                        if let Some(bid) = &ver.baseline_id {
                            mappings.push(rc_core::ImplMapping {
                                id: format!("im_{}_{}", now % 100000, i),
                                node_id: nid,
                                baseline_id: bid.clone(),
                                version_id: ver.id.clone(),
                                target: ImplTarget::Component {
                                    lineage_id: c.lineage_id.clone(),
                                },
                                note: format!("由 {vlabel} 自动生成"),
                            });
                        }
                    }
                }
                let mm = MethodMap {
                    id: mm_id.clone(),
                    title: format!("{vlabel} · 抽象架构"),
                    kind: MethodMapKind::Architecture,
                    baseline_id: ver.baseline_id.clone(),
                    version_id: Some(ver.id.clone()),
                    paper_ids: vec![],
                    solution_ids: vec![],
                    nodes,
                    edges: vec![],
                    mappings,
                    created_at: now,
                    updated_at: now,
                };
                let mut next_ver = ver.clone();
                next_ver.method_map_id = Some(mm_id.clone());
                let cmd = Command::new(
                    db,
                    "为版本创建独立抽象架构",
                    vec![Change::put(db, mm), Change::put(db, next_ver)],
                );
                submit(db, cmd)?;
                jump = Some(JumpTarget::MethodNode {
                    map_id: mm_id,
                    node_id: String::new(),
                });
            }

            // 处理：基于当前版本快速新建实验并绑定 Plans / Tests
            if let Some((exp_title, hyp_id)) = create_exp_req {
                let eid = new_id(Kind::Experiment);
                let exp = Experiment {
                    id: eid.clone(),
                    seq: db.next_seq(Kind::Experiment),
                    kind: ExperimentKind::Comparison,
                    title: exp_title,
                    purpose: format!(
                        "检验版本 {} 的改动效果",
                        ver.label.as_deref().unwrap_or(&ver.id)
                    ),
                    purpose_kind: ExperimentPurpose::Compare,
                    design: vec![],
                    result: vec![],
                    figures: vec![],
                    updated_at: now_ms(),
                };
                let mut next_links = db.links.clone();
                next_links
                    .insert_checked(Link::new(&eid, Role::Plans, &ver.id), Layer::Project)
                    .map_err(|e| e.to_string())?;
                if let Some(hid) = hyp_id {
                    next_links
                        .insert_checked(Link::new(&eid, Role::Tests, hid), Layer::Project)
                        .map_err(|e| e.to_string())?;
                }
                let cmd = Command::new(
                    db,
                    "基于基线版本创建实验",
                    vec![
                        Change::put(db, exp),
                        Change::Links {
                            before: db.links.clone(),
                            after: next_links,
                        },
                    ],
                );
                submit(db, cmd)?;
                self.new_exp_title.clear();
                self.show_new_exp = false;
                jump = Some(JumpTarget::Experiment(eid));
            }

            // 右栏：组件详情、本地源码预览、算子图、版本改动记录维护与反向出处（可折叠）
            if self.show_right {
                ui.separator();
                ui.vertical(|ui| -> Result<(), String> {
                    ui.set_width(right_w);
                    egui::ScrollArea::vertical()
                        .id_salt("bl_right_inspector")
                        .show(ui, |ui| -> Result<(), String> {
                            edit_motivations(ui, db, &ver, submit, &mut jump)?;
                            for source in &ver.borrows_from {
                                let label = db.versions.get(&source.version_id)
                                    .and_then(|v| v.label.as_deref()).unwrap_or(&source.version_id);
                                ui.small(format!("借鉴 · {label} · {}", source.note));
                                for lin in &source.lineage_ids {
                                    let name = db.snapshot_of_version(&source.version_id)
                                        .and_then(|s| s.components.iter().find(|c| c.lineage_id == *lin))
                                        .map(|c| c.title.as_str()).unwrap_or(lin);
                                    if ui.small_button(format!("查看借用组件 · {name}")).clicked() {
                                        jump = Some(JumpTarget::BaselineComponent {
                                            baseline_id: source.baseline_id.clone(),
                                            version_id: source.version_id.clone(),
                                            lineage_id: Some(lin.clone()),
                                        });
                                    }
                                }
                            }
                            // 脚本、源码和服务可直接对应流程步骤，无须人造组件。
                            for (map, mapping) in version_mappings(db, &ver)
                                .filter(|(_, m)| !matches!(m.target, ImplTarget::Component { .. }))
                            {
                                ui.separator();
                                source_code::mapping(ui, self.project_root.as_deref(), db, mapping);
                                show_design_origin(ui, map, mapping, &mut jump);
                            }
                            // 区域 1：版本改动记录追加（随时补记“改了什么”）
                            ui.collapsing("维护本次版本改动记录", |ui| {
                                ui.small(format!(
                                    "创建时间：{}",
                                    format_timestamp_ms(ver.created_at)
                                ));
                                for item in &ver.changes_summary {
                                    ui.small(format!("· {item}"));
                                }
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_change_bullet)
                                            .hint_text("补充一条改动记录…")
                                            .desired_width(210.0),
                                    );
                                    if ui.small_button("＋ 记录").clicked()
                                        && !self.new_change_bullet.trim().is_empty()
                                    {
                                        add_change_bullet =
                                            Some(self.new_change_bullet.trim().to_owned());
                                        self.new_change_bullet.clear();
                                    }
                                });
                            });
                            ui.separator();

                            let Some(lin_id) = self.selected_lineage.clone() else {
                                ui.weak(
                                    "单击画布中的组件，可在此查看源码位置、算子计算图、设计出处与快照外备注。",
                                );
                                return Ok(());
                            };
                            let comp = snap
                                .as_ref()
                                .and_then(|s| {
                                    s.components.iter().find(|c| c.lineage_id == lin_id)
                                })
                                .cloned();
                            let Some(comp) = comp else {
                                ui.weak("当前版本的快照里没有此组件。");
                                return Ok(());
                            };

                            ui.strong(format!("{} ({})", comp.title, comp.lineage_id));
                            // 下钻快捷按钮
                            let c_cnt = snap
                                .as_ref()
                                .map(|s| {
                                    s.components
                                        .iter()
                                        .filter(|c| {
                                            c.parent_lineage_id.as_deref() == Some(lin_id.as_str())
                                        })
                                        .count()
                                })
                                .unwrap_or(0);
                            ui.horizontal_wrapped(|ui| {
                                if c_cnt > 0
                                    && ui
                                        .small_button(format!("▸ 打开 {c_cnt} 个内部子模块"))
                                        .clicked()
                                {
                                    self.drill = DrillLevel::SubComponents(lin_id.clone());
                                    self.camera.request_fit();
                                }
                                if let Some(gid) = &comp.static_graph_id {
                                    if ui
                                        .small_button(format!("▸ 全画布打开算子图 {gid}"))
                                        .clicked()
                                    {
                                        self.drill = DrillLevel::ComputeGraph {
                                            graph_id: gid.clone(),
                                            lineage_id: lin_id.clone(),
                                        };
                                        self.camera.request_fit();
                                    }
                                }
                            });

                            let operator = match (&self.drill, &self.selected_operator) {
                                (DrillLevel::ComputeGraph { graph_id, .. }, Some(id)) => snap.as_ref()
                                    .and_then(|s| s.graphs.iter().find(|g| g.id == *graph_id && g.lineage_id == lin_id))
                                    .and_then(|g| g.nodes.iter().find(|n| n.id == *id)),
                                _ => None,
                            };
                            let code = if let Some(node) = operator {
                                ui.strong(format!("算子源码 · {}", node.op));
                                node.code_ref.as_ref()
                            } else {
                                ui.strong("组件源码");
                                comp.code_ref.as_ref()
                            };
                            if let Some(cr) = code {
                                source_code::show(ui, self.project_root.as_deref(), cr);
                            } else {
                                ui.weak("尚未登记源码位置");
                            }
                            let key = (ver.id.clone(), lin_id.clone(), operator.map(|n| n.id.clone()));
                            if self.source_draft.as_ref().is_none_or(|(prev, _)| prev != &key) {
                                self.source_draft = Some((key, source_code::Draft::from_ref(code)));
                            }
                            if let Some((_, draft)) = &mut self.source_draft {
                                ui.collapsing("派生版本并更新源码位置", |ui| -> Result<(), String> {
                                    ui.small("保留当前只读快照，在新版本中登记文件和行号。");
                                    draft.fields(ui, self.project_root.as_deref());
                                    let reference = draft.parse(self.project_root.as_deref(), code,
                                        code.map_or("local", |c| &c.repo), &ver.commit);
                                    match reference {
                                        Err(msg) => warn_box(ui, msg),
                                        Ok(candidate) => {
                                            let changed = candidate.as_ref() != code;
                                            if ui.add_enabled(changed, egui::Button::new("保存为新版本")).clicked() {
                                                let (next, snapshot) = source_version(db, &ver, &lin_id,
                                                    operator.map(|n| n.id.as_str()), candidate)?;
                                                let next_id = next.id.clone();
                                                let cmd = Command::new(db, "派生版本并更新源码位置", vec![
                                                    Change::put(db, snapshot), Change::put(db, next)]);
                                                submit(db, cmd)?;
                                                self.selected_version = Some(next_id);
                                                self.compare = CompareBase::Parent;
                                            }
                                        }
                                    }
                                    Ok(())
                                }).body_returned.transpose()?;
                            }
                            if !comp.params.is_empty() {
                                ui.add_space(4.0);
                                for (k, v) in &comp.params {
                                    ui.small(format!("参数 {k} = {}", v.value));
                                }
                            }

                            // 反向设计出处（返回方法与流程节点）
                            ui.separator();
                            ui.strong("设计出处（抽象架构反向映射）");
                            let mut origins = version_mappings(db, &ver).filter(|(_, m)| {
                                matches!(&m.target, ImplTarget::Component {lineage_id} if lineage_id == &lin_id)
                            }).peekable();
                            if origins.peek().is_none() {
                                ui.weak("当前版本的组件尚未关联设计节点。");
                            }
                            for (map, m) in origins {
                                show_design_origin(ui, map, m, &mut jump);
                            }

                            // 快照外研究备注（写入 LineageMeta，不触碰只读 StructureSnapshot）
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
                                let mut meta = db.lineages.get(&lin_id).cloned().unwrap_or(
                                    LineageMeta {
                                        id: lin_id.clone(),
                                        baseline_id: ver.baseline_id.clone().unwrap_or_default(),
                                        pos: comp.default_pos,
                                        note: String::new(),
                                        body: vec![],
                                    },
                                );
                                meta.note = self.edit_note_text.clone();
                                let cmd = Command::new(
                                    db,
                                    "保存组件研究备注（不影响快照）",
                                    vec![Change::put(db, meta)],
                                );
                                submit(db, cmd)?;
                            }

                            // 静态算子计算图概览 + Trace 切换
                            if let Some(gid) = &comp.static_graph_id {
                                if let Some(g) = snap
                                    .as_ref()
                                    .and_then(|s| s.graphs.iter().find(|g| g.id == *gid))
                                {
                                    ui.separator();
                                    ui.strong(format!("静态计算图 {}（{}）", g.id, g.commit));
                                    for node in &g.nodes {
                                        ui.horizontal_wrapped(|ui| {
                                            badge(ui, &node.id, palette.flow, palette.flow_bg);
                                            ui.label(&node.op);
                                        });
                                    }
                                    ui.strong("运行 / 样本 / 目标");
                                    let traces = graph_traces(db, &ver.id, &g.id);
                                    if let Some(tr) = select_trace(ui, &mut self.selected_trace, &traces) {
                                        ui.small(&tr.summary);
                                        for (nid, stats) in &tr.node_stats {
                                            ui.small(RichText::new(format!("{nid} · {stats}")).monospace());
                                        }
                                        if ui.small_button("回到这次运行").clicked() {
                                            jump = Some(JumpTarget::RunEval {run_id: tr.run_id.clone(), eval_id: None});
                                        }
                                    }
                                }
                            }

                            // 反查关联假设与异常
                            let rel_h: Vec<_> =
                                db.links.sources(&lin_id, Role::Concerns).cloned().collect();
                            let rel_an: Vec<_> = db
                                .anomalies
                                .values()
                                .filter(|a| a.observed_lineage_id.as_deref() == Some(lin_id.as_str())
                                    && db.runs.get(&a.run_id).is_some_and(|r| r.version_id == ver.id))
                                .map(|a| a.id.clone())
                                .collect();
                            if !rel_h.is_empty() || !rel_an.is_empty() {
                                ui.separator();
                                ui.strong("组件关联假设与异常");
                                ui.horizontal_wrapped(|ui| {
                                    for h in rel_h {
                                        if id_pill(ui, &h).clicked() {
                                            jump = Some(if db.questions.contains_key(&h) {
                                                JumpTarget::Question(h)
                                            } else {
                                                JumpTarget::Hypothesis(h)
                                            });
                                        }
                                    }
                                    for a in rel_an {
                                        if let Some(anomaly) = db.anomalies.get(&a) {
                                            let phenomenon = db
                                                .links
                                                .targets(&a, Role::Exhibits)
                                                .find(|id| db.phenomena.contains_key(*id));
                                            let label = format!("异常样本 {}", anomaly.sample_key);
                                            if id_pill(ui, &label)
                                                .on_hover_text(&anomaly.description)
                                                .clicked()
                                            {
                                                jump = Some(match phenomenon {
                                                    Some(id) => JumpTarget::Phenomenon(id.clone()),
                                                    None => JumpTarget::RunEval {
                                                        run_id: anomaly.run_id.clone(),
                                                        eval_id: None,
                                                    },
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
            }

            if let Some(bullet) = add_change_bullet {
                let mut next_ver = ver.clone();
                next_ver.changes_summary.push(bullet);
                let cmd = Command::new(db, "补充版本改动记录", vec![Change::put(db, next_ver)]);
                submit(db, cmd)?;
            }

            Ok(())
        })
        .inner?;

        Ok(jump)
    }
}

#[cfg(test)]
mod m4_structure_tests {
    use super::*;
    use crate::views::method_maps::MethodMapsState;
    use rc_core::{workspace, Store};

    fn demo() -> (tempfile::TempDir, Store, Db) {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "版本与实现").unwrap();
        let (project, db) = workspace::create_demo(&space).unwrap();
        (temp, project, db)
    }

    #[test]
    fn non_parent_version_comparison_has_an_explicit_direction() {
        let (_tmp, _, db) = demo();
        let target = &db.versions["mv_a0"];
        let base = CompareBase::Version("mv_a2".into()).resolve(&db, target).unwrap();
        let diff = version_diff(&db, &target.id, Some(&base.id)).unwrap();
        assert!(diff.removed_lineages.iter().any(|(lin, _)| lin == "lin_a_rerank"));
        assert!(CompareBase::Version("mv_b0".into()).resolve(&db, target).is_none());
        assert!(CompareBase::Parent.resolve(&db, target).is_none());
        assert_eq!(CompareBase::Parent.resolve(&db, &db.versions["mv_a2"]).unwrap().id, "mv_a0");
    }

    #[test]
    fn editing_component_or_operator_source_keeps_original_snapshot() {
        let (_, _, db) = demo();
        let parent = &db.versions["mv_a0"];
        let old = db.snapshot_of_version(&parent.id).unwrap().clone();
        let graph = old.graphs.iter().find(|g|g.id == "cg_a_ret").unwrap();
        for op in [None, Some(graph.nodes[0].id.as_str())] {
            let source = rc_core::CodeRef { file:"src/module.py".into(), line:3,
                symbol:"forward".into(), commit:parent.commit.clone(), repo:"local".into() };
            let (child, snap) = source_version(&db, parent, &graph.lineage_id, op, Some(source.clone())).unwrap();
            assert_ne!(snap.hash, old.hash);
            assert_eq!(snap.hash, snap.compute_hash());
            assert_eq!(child.parent_id.as_ref(), Some(&parent.id));
            let saved = if op.is_some() {
                &snap.graphs.iter().find(|g|g.id == graph.id).unwrap().nodes[0].code_ref
            } else {
                &snap.components.iter().find(|c|c.lineage_id == graph.lineage_id).unwrap().code_ref
            };
            assert_eq!(saved.as_ref(), Some(&source));
            assert_eq!(db.snapshot_of_version(&parent.id), Some(&old));
        }
    }

    #[test]
    fn shared_graph_keeps_sample_statistics_in_their_run_version() {
        let (_tmp, _, db) = demo();
        let graph_id = "cg_a_ret";
        let old_snapshot = db.snapshot_of_version("mv_a0").unwrap().clone();
        assert_eq!(Some(&old_snapshot), db.snapshot_of_version("mv_a1"));
        let traces = graph_traces(&db, "mv_a0", graph_id);
        assert_eq!(traces.len(), 2);
        assert!(graph_traces(&db, "mv_a1", graph_id).is_empty());
        assert_eq!(graph_traces(&db, "mv_a2", graph_id).len(), 1);
        let ctx = egui::Context::default();
        for trace in &traces {
            let mut selected = Some(trace.id.clone());
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let active = select_trace(ui, &mut selected, &traces).unwrap();
                assert_eq!(active.sample_key, trace.sample_key);
                assert_eq!(active.node_stats, trace.node_stats);
            });
            output.textures_delta.clear();
        }
        assert_eq!(db.snapshot_of_version("mv_a0"), Some(&old_snapshot));
    }

    #[test]
    fn reverse_jump_reopens_the_nested_layer_and_keeps_unmapped_steps() {
        let (_tmp, project, mut db) = demo();
        let map_id = "mm_retrieval_flow";
        let map = db.method_maps.get_mut(map_id).unwrap();
        for (i, version) in ["mv_a0", "mv_a1"].into_iter().enumerate() {
            map.mappings.push(rc_core::ImplMapping {
                id: format!("map_nested_{i}"),
                node_id: "mn_ret_enc".into(),
                version_id: version.into(),
                baseline_id: "bl_dense".into(),
                target: ImplTarget::Component { lineage_id: "lin_a_ret_enc".into() },
                note: String::new(),
            });
        }
        project.save(map).unwrap();
        let (mut reopened, _) = project.load().unwrap();
        for version in ["mv_a0", "mv_a1"] {
            let nodes = version_mappings(&reopened, &reopened.versions[version]);
            assert_eq!(nodes.filter(|(_, m)| m.node_id == "mn_ret_enc").count(), 1);
        }
        assert!(version_mappings(&reopened, &reopened.versions["mv_a0"])
            .any(|(_, m)| matches!(&m.target, ImplTarget::Script { .. })));
        let map = &reopened.method_maps[map_id];
        assert!(map.nodes.iter().any(|n| n.id == "mn_start"));
        assert!(!map.mappings.iter().any(|m| m.node_id == "mn_start"));
        let ctx = egui::Context::default();
        let mut view = MethodMapsState::default();
        let mut baseline = BaselinesState::default();
        let mut submit = |_: &mut Db, _: Command| -> Result<(),String> { panic!("navigation must not edit") };
        let space_db = Db::default();
        for (node, parent) in [("mn_start", None), ("mn_ret_enc", Some("mn_retrieve")), ("mn_start", None)] {
            view.focus(map_id, node);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                view.show(ui, &mut submit, &mut reopened, &space_db).unwrap();
            });
            output.textures_delta.clear();
            assert_eq!(view.current_parent.as_deref(), parent);
        }
        baseline.focus("bl_dense", "mv_a0", Some("lin_a_ret_enc"));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            baseline.show(ui, &mut submit, &mut reopened, &space_db).unwrap();
        });
        output.textures_delta.clear();
        assert_eq!(baseline.drill, DrillLevel::SubComponents("lin_a_ret".into()));
    }
}
