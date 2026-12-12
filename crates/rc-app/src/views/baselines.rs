//! M2a / 架构与研究链升级 · 基线实现结构：
//! - 独立基线、版本树（含时间与改动记录）、只读结构快照、lin_ 历史索引、默认展示与父版本差异
//! - 每个版本绑定版本架构图（MethodMap），支持一键打开或为当前版本新建
//! - 无限平移/缩放画布 + 可折叠左右栏 + 三层下钻（顶层组件 → 子模块 → 静态算子计算图与 Trace 回放）
//! - 版本研究链直达条：当前版本关联的方案、实验（支持一键基于此版本新建实验并关联假设）、假设、判定与结论

use super::graph_canvas::{paint_interactive_card, paint_node_text, GraphCamera};
use super::source_code;
#[cfg(test)]
use super::tree_names::next_version;
use super::tree_names::{baseline_title, component_name, is_model_root, map_title, version_label_for_save, version_short, version_title};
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
use std::collections::{BTreeMap, BTreeSet};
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

fn entry_name(db: &Db, id: &str) -> String {
    if is_model_root(db, id) {
        if let Some(model) = rc_core::derive::baseline_of_version(db, id) {
            return baseline_title(db, &model.id);
        }
    }
    version_short(db, id)
}

// The root snapshot holds the model itself, so only its descendants have numbers.
pub(super) fn version_line<'a>(db: &'a Db, model: &str) -> Vec<(usize, &'a ModelVersion)> {
    let mut versions: Vec<_> = db.versions.values()
        .filter(|v| v.baseline_id.as_deref() == Some(model)).collect();
    let ordinals = super::tree_names::numbers(db, model);
    versions.sort_by_key(|v| ordinals.get(v.id.as_str()).copied());
    let mut children = BTreeMap::<&str, Vec<&ModelVersion>>::new();
    let mut roots = Vec::new();
    for &v in &versions {
        if let Some(parent) = v.parent_id.as_ref().and_then(|id| db.versions.get(id))
            .filter(|p| p.baseline_id == v.baseline_id && !is_model_root(db, &v.id)) {
            children.entry(&parent.id).or_default().push(v);
        } else {
            roots.push(v);
        }
    }
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for root in roots.into_iter().chain(versions) {
        if seen.contains(root.id.as_str()) { continue; }
        let mut pending = vec![(0, root)];
        while let Some((depth, version)) = pending.pop() {
            if !seen.insert(version.id.as_str()) { continue; }
            rows.push((depth, version));
            if let Some(branch) = children.get(version.id.as_str()) {
                pending.extend(branch.iter().rev().map(|&v| (depth + 1, v)));
            }
        }
    }
    rows
}

// 同一个算子图可在多个版本复用。只有当前版本的运行才能为它提供动态统计。
fn graph_traces<'a>(db: &'a Db, version: &str, graph: &str) -> Vec<&'a Trace> {
    db.traces
        .values()
        .filter(|tr| {
            tr.graph_id == graph
                && db
                    .runs
                    .get(&tr.run_id)
                    .is_some_and(|r| r.version_id == version)
        })
        .collect()
}

fn select_trace<'a>(
    ui: &mut Ui,
    selected: &mut Option<Id>,
    traces: &[&'a Trace],
) -> Option<&'a Trace> {
    let Some(first) = traces.first() else {
        ui.weak("还没有运行轨迹，仅展示静态计算图。");
        return None;
    };
    let current = traces
        .iter()
        .find(|t| selected.as_ref() == Some(&t.id))
        .unwrap_or(first);
    let label = |tr: &Trace| {
        let index = traces.iter().position(|t| t.id == tr.id).unwrap_or_default() + 1;
        format!("记录 {index} · 样本 {} · {}", tr.sample_key, tr.target)
    };
    egui::ComboBox::from_id_salt("graph_trace")
        .selected_text(label(current))
        .width(ui.available_width().min(410.0))
        .show_ui(ui, |ui| {
            for tr in traces {
                if ui
                    .selectable_label(tr.id == current.id, label(tr))
                    .clicked()
                {
                    *selected = Some(tr.id.clone());
                }
            }
        })
        .response
        .on_hover_text("选择运行、样本与目标，切换时保留同一静态结构。");
    traces
        .iter()
        .find(|t| selected.as_ref() == Some(&t.id))
        .copied()
        .or(Some(*first))
}

fn version_mappings<'a>(
    db: &'a Db,
    version: &'a ModelVersion,
) -> impl Iterator<Item = (&'a MethodMap, &'a rc_core::ImplMapping)> {
    db.method_maps.values().flat_map(move |map| {
        map.mappings
            .iter()
            .filter(move |m| {
                m.version_id == version.id && version.baseline_id.as_ref() == Some(&m.baseline_id)
            })
            .map(move |m| (map, m))
    })
}

fn show_design_origin(
    ui: &mut Ui,
    db: &Db,
    map: &MethodMap,
    mapping: &rc_core::ImplMapping,
    jump: &mut Option<JumpTarget>,
) {
    let Some(node) = map.nodes.iter().find(|node| node.id == mapping.node_id) else {
        ui.weak("方法流程中的原节点已移除");
        return;
    };
    if ui
        .small_button(format!("← {} / {}", map_title(db, map), component_name(&node.title)))
        .on_hover_text("返回方法流程中的对应节点")
        .clicked()
    {
        *jump = Some(JumpTarget::MethodNode {
            map_id: map.id.clone(),
            node_id: node.id.clone(),
        });
    }
}

fn show_version_changes(
    ui: &mut Ui,
    db: &Db,
    base: &ModelVersion,
    target: &ModelVersion,
    diff: &rc_core::derive::VersionDiff,
    jump: &mut Option<JumpTarget>,
) {
    let name = |v: &ModelVersion| entry_name(db, &v.id);
    ui.small(format!("参照 {}  →  当前 {}", name(base), name(target)));
    ui.collapsing("查看代码版本和参数变化", |ui| {
    ui.small(format!("代码提交 {}  →  {}", base.commit, target.commit));
    if base.diff_hash != target.diff_hash || base.dirty || target.dirty {
        let working_tree = |v: &ModelVersion| {
            v.diff_hash.clone().unwrap_or_else(|| {
                if v.dirty {
                    "未记录差异".into()
                } else {
                    "无未提交改动".into()
                }
            })
        };
        ui.small(format!(
            "工作区差异 {}  →  {}",
            working_tree(base),
            working_tree(target)
        ));
    }
    for (key, old, new) in &diff.param_diffs {
        ui.small(format!("参数 {key} · {old} → {new}"));
    }
    });
    let (Some(old), Some(new)) = (
        db.snapshot_of_version(&base.id),
        db.snapshot_of_version(&target.id),
    ) else {
        ui.weak("缺少结构快照，只能查看代码提交与参数差异。");
        return;
    };
    ui.small(format!(
        "组件连接增加 {} 条、移除 {} 条",
        diff.edges_added, diff.edges_removed
    ));
    for (snapshot, version, lineage, change) in diff
        .removed_lineages
        .iter()
        .map(|(id, _)| (old, base, id, "移除"))
        .chain(
            diff.added_lineages
                .iter()
                .map(|id| (new, target, id, "新增")),
        )
    {
        let title = snapshot
            .components
            .iter()
            .find(|c| c.lineage_id == *lineage)
            .map(|c| component_name(&c.title))
            .unwrap_or_else(|| "已移除的组件".to_owned());
        if ui
            .small_button(format!("{change} · {title}"))
            .on_hover_text("在所属快照中查看组件")
            .clicked()
        {
            *jump = Some(JumpTarget::BaselineComponent {
                baseline_id: snapshot.baseline_id.clone(),
                version_id: version.id.clone(),
                lineage_id: Some(lineage.clone()),
            });
        }
    }
    for c in &diff.modified_components {
        let mut changes = Vec::new();
        if c.title_changed {
            changes.push("名称".to_owned());
        }
        if c.code_changed {
            changes.push("代码位置".to_owned());
        }
        if c.ports_changed {
            changes.push("端口".to_owned());
        }
        changes.extend(c.param_keys_changed.iter().map(|k| format!("参数 {k}")));
        ui.small(format!("{} · {}", component_name(&c.title), changes.join("、")));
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
        options.push((
            &p.id,
            format!("现象 · {}", p.title),
            JumpTarget::Phenomenon(p.id.clone()),
        ));
    }
    for h in db.hypotheses.values() {
        options.push((
            &h.id,
            format!("假设 · {}", h.statement),
            JumpTarget::Hypothesis(h.id.clone()),
        ));
    }
    for s in db.solutions.values() {
        options.push((
            &s.id,
            format!("方案 · {}", s.title),
            JumpTarget::Solution(s.id.clone()),
        ));
    }
    ui.horizontal_wrapped(|ui| {
        ui.strong("为什么改动");
        ui.menu_button("＋ 关联依据", |ui| {
            ui.set_max_width(320.0);
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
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
        })
        .response
        .on_hover_text("只记录改动动机，不会把方案标记为已经实现。");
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
                ui.weak("原记录不可用");
            }
        });
    }
    if let Some(id) = toggle {
        let mut after = db.links.clone();
        if after.remove(&version.id, Role::MotivatedBy, &id).is_none() {
            after
                .insert_checked(
                    Link::new(&version.id, Role::MotivatedBy, id),
                    Layer::Project,
                )
                .map_err(|e| e.to_string())?;
        }
        let change = Change::Links {
            before: db.links.clone(),
            after,
        };
        submit(db, Command::new(db, "更新改动动机", vec![change]))?;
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
    // The tree target stays fixed while users drill down within this canvas.
    tree_target: Option<(Id, Option<Id>)>,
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
    improving: bool,
    new_ver_label: String,
    new_ver_tuning: bool,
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
    pub(crate) selected_operator: Option<Id>,
    source_draft: Option<((Id, Id, Option<Id>), source_code::Draft)>,
    new_comp_code: source_code::Draft,
    drag_lin: Option<(Id, Pos)>,
    connecting: bool,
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
            tree_target: None,
            show_left: true,
            show_right: false,
            project_root: None,
            status_hint: None,
            camera: GraphCamera::default(),
            last_view_key: (None, DrillLevel::Root),
            new_bl_name: String::new(),
            new_bl_paper_only: false,
            improving: false,
            new_ver_label: String::new(),
            new_ver_tuning: false,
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
            connecting: false,
        }
    }
}

pub(super) fn meaningful_name(text: &str) -> bool {
    let name = text.split_whitespace().collect::<String>();
    name.chars().any(char::is_alphabetic)
        && !matches!(name.trim_end_matches(char::is_numeric).trim_end(),
            "模型" | "基线" | "版本" | "新模型" | "新建模型" | "新基线" | "新建基线"
            | "未命名" | "未命名模型" | "未命名版本" | "未命名基线" | "新版本"
            | "新派生版本" | "派生版本" | "改进版" | "新改进版")
}

pub(super) fn new_model(db: &Db, name: &str, paper_only: bool) -> (Command, Id, Id, Id) {
    let now = now_ms();
    let bl_id = new_id(Kind::Baseline);
    let lin_id = new_id(Kind::Lineage);
    let mm_id = new_id(Kind::MethodMap);
    let mv_id = new_id(Kind::Version);
    let name = name.trim().to_owned();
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
        title: format!("{name} 方法流程"),
        kind: MethodMapKind::Hybrid,
        baseline_id: Some(bl_id.clone()),
        version_id: Some(mv_id.clone()),
        paper_ids: vec![],
        solution_ids: vec![],
        nodes: vec![MethodNode {
            id: format!("mn_{}", now % 100000),
            parent_id: None,
            title: format!("{name} 核心模块"),
            kind: MethodNodeKind::Module,
            summary: String::new(),
            origin: ProvenanceOrigin::Unspecified,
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
        label: Some(name.clone()),
        commit: "init".into(),
        params: serde_json::json!({}),
        diff_hash: None,
        dirty: false,
        fingerprint: fingerprint("init", None, &serde_json::json!({})),
        note: String::new(),
        created_at: now,
        baseline_id: Some(bl_id.clone()),
        snapshot_id: Some(snap.id.clone()),
        method_map_id: Some(mm_id),
        changes_summary: vec!["创建模型的方法流程和实现架构".into()],
        borrows_from: vec![],
        planned_changes: vec![],
    };
    let bl = Baseline {
        id: bl_id.clone(),
        name,
        summary: String::new(),
        paper_only,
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
        "新建模型、方法流程和实现架构",
        vec![
            Change::put(db, bl),
            Change::put(db, snap),
            Change::put(db, lm),
            Change::put(db, mm),
            Change::put(db, mv),
        ],
    );
    (cmd, bl_id, mv_id, lin_id)
}

fn rename_command(
    db: &Db,
    model: &Baseline,
    version: &ModelVersion,
    name: &str,
    label: &str,
) -> Result<Option<Command>, &'static str> {
    let name = name.trim();
    let label = label.trim();
    let mut changes = Vec::new();
    if name != model.name.trim() {
        if !meaningful_name(name) {
            return Err("请用方法或用途为模型命名。");
        }
        if db.baselines.values().any(|b| b.id != model.id
            && (b.name.trim() == name || baseline_title(db, &b.id) == name)) {
            return Err("项目中已有同名模型。");
        }
        let mut next = model.clone();
        next.name = name.to_owned();
        changes.push(Change::put(db, next));
    }
    let original = entry_name(db, &version.id);
    if !is_model_root(db, &version.id) && label != original {
        if !meaningful_name(label) {
            return Err("请用实际改动为版本命名，例如「增加多尺度投影」。");
        }
        if db.versions.values().any(|v| v.id != version.id && v.baseline_id == version.baseline_id
            && entry_name(db, &v.id) == label) {
            return Err("这个模型已有同名版本。");
        }
        let mut next = version.clone();
        next.label = Some(version_label_for_save(db, &model.id, Some(&version.id), label)?);
        changes.push(Change::put(db, next));
    }
    if changes.is_empty() { return Ok(None); }

    // Keep an automatically generated initial label independent of the former model name.
    if name != model.name.trim() {
        if let Some(root) = model.root_version_id.as_ref().and_then(|id| db.versions.get(id)) {
            if root.baseline_id == version.baseline_id
                && (root.label.as_deref() == Some(model.name.as_str())
                    || root.label.as_deref() == Some(format!("{} v0", model.name).as_str())) {
                let mut initial = root.clone();
                initial.label = Some(name.to_owned());
                changes.push(Change::put(db, initial));
            }
        }
    }
    let action = if is_model_root(db, &version.id) { "修改模型名称" } else { "修改模型与版本名称" };
    Ok(Some(Command::new(db, action, changes)))
}

fn source_version(
    db: &Db,
    parent: &ModelVersion,
    lineage: &str,
    operator: Option<&str>,
    reference: Option<rc_core::CodeRef>,
) -> Result<(ModelVersion, StructureSnapshot), String> {
    let mut snap = db
        .snapshot_of_version(&parent.id)
        .ok_or("找不到结构快照")?
        .clone();
    let component = snap
        .components
        .iter_mut()
        .find(|c| c.lineage_id == lineage)
        .ok_or("找不到组件")?;
    let name = if let Some(id) = operator {
        let node = snap
            .graphs
            .iter_mut()
            .find(|g| g.lineage_id == lineage && Some(&g.id) == component.static_graph_id.as_ref())
            .and_then(|g| g.nodes.iter_mut().find(|n| n.id == id))
            .ok_or("找不到算子")?;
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
        id: new_id(Kind::Version),
        parent_id: Some(parent.id.clone()),
        label: Some(format!("{} · 更新源码位置", super::tree_names::next_change(db, &snap.baseline_id, &parent.id, true))),
        changes_summary: vec![note.clone()],
        note,
        created_at: snap.created_at,
        snapshot_id: Some(snap.id.clone()),
        planned_changes: vec![],
        borrows_from: vec![],
        ..parent.clone()
    };
    Ok((version, snap))
}

// Neither kind of annotation changes the frozen data-flow graph.
fn component_link(
    db: &mut Db,
    submit: &mut Submit,
    link: Link,
    remove: bool,
) -> Result<(), String> {
    let mut after = db.links.clone();
    if remove {
        if after.remove(&link.from, link.role, &link.to).is_none() {
            return Ok(());
        }
    } else {
        if link.from == link.to {
            return Err("请选择两个不同的组件".into());
        }
        if !after
            .insert_checked(link, Layer::Project)
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
    }
    let change = Change::Links {
        before: db.links.clone(),
        after,
    };
    let command = Command::new(
        db,
        if remove {
            "解除组件关联"
        } else {
            "添加组件关联"
        },
        vec![change],
    );
    submit(db, command)
}

fn related_details(
    ui: &mut Ui,
    db: &mut Db,
    submit: &mut Submit,
    ver: &ModelVersion,
    comp: &BaselineComponent,
    jump: &mut Option<JumpTarget>,
) -> Result<(), String> {
    let lin = &comp.lineage_id;
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        ui.strong("手动关联");
        ui.menu_button("＋ 关联实验", |ui| {
            ui.set_max_width(320.);
            if db.experiments.is_empty() {
                ui.weak("请先创建实验");
            }
            egui::ScrollArea::vertical()
                .max_height(310.)
                .show(ui, |ui| {
                    for e in db.experiments.values() {
                        let linked = db.links.find(&e.id, Role::Investigates, lin).is_some();
                        if ui
                            .add_enabled(
                                !linked,
                                egui::Button::new(super::experiment_scope::experiment_name(
                                    db, &e.id,
                                )),
                            )
                            .clicked()
                        {
                            action = Some((Link::new(&e.id, Role::Investigates, lin), false));
                            ui.close();
                        }
                    }
                });
        });
    });
    ui.weak("虚线表示手动关联，跟随同源组件跨版本保留。关联实验不代表已实测。");
    for other in db.links.targets(lin, Role::RelatedComponent) {
        let current = db
            .snapshot_of_version(&ver.id)
            .and_then(|s| s.components.iter().find(|c| &c.lineage_id == other));
        let found = current.map(|c| (ver, c)).or_else(|| {
            db.versions
                .values()
                .filter_map(|v| {
                    db.snapshot_of_version(&v.id)?
                        .components
                        .iter()
                        .find(|c| &c.lineage_id == other)
                        .map(|c| (v, c))
                })
                .max_by_key(|(v, _)| v.created_at)
        });
        ui.horizontal_wrapped(|ui| {
            if let Some((v, c)) = found {
                let name = if current.is_some() {
                    component_name(&c.title)
                } else {
                    format!(
                        "{} · {}",
                        component_name(&c.title),
                        version_title(db, &v.id)
                    )
                };
                if ui.link(format!("↔ {name}")).clicked() {
                    if let Some(b) = &v.baseline_id {
                        *jump = Some(JumpTarget::BaselineComponent {
                            baseline_id: b.clone(),
                            version_id: v.id.clone(),
                            lineage_id: Some(other.clone()),
                        });
                    }
                }
            } else {
                ui.weak("组件记录缺失");
            }
            if ui.small_button("解除关联").clicked() {
                action = Some((Link::new(lin, Role::RelatedComponent, other), true));
            }
        });
    }
    for id in db.links.sources(lin, Role::Investigates) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .link(format!(
                    "实验 · {}",
                    super::experiment_scope::experiment_name(db, id)
                ))
                .clicked()
            {
                *jump = Some(JumpTarget::ExperimentResults(id.clone()));
            }
            if ui.small_button("解除关联").clicked() {
                action = Some((Link::new(id, Role::Investigates, lin), true));
            }
        });
    }
    if let Some((link, remove)) = action {
        component_link(db, submit, link, remove)?;
    }
    Ok(())
}

impl BaselinesState {
    pub fn set_project_root(&mut self, root: PathBuf) {
        self.project_root = Some(root);
    }

    pub(crate) fn restrict_to(&mut self, version: Option<&str>, lineage: Option<&str>) {
        let previous = self.tree_target.as_ref().map(|(v, l)| (v.as_str(), l.as_deref()));
        if previous == version.map(|v| (v, lineage)) {
            return;
        }
        self.tree_target = version.map(|v| (v.to_owned(), lineage.map(str::to_owned)));
        if let Some(id) = version {
            let baseline = self.selected_baseline.clone().unwrap_or_default();
            self.focus(&baseline, id, lineage);
        } else {
            self.camera.request_fit();
        }
    }

    pub fn focus(&mut self, baseline_id: &str, version_id: &str, lineage_id: Option<&str>) {
        self.connecting = false;
        self.pending_component_focus = lineage_id.is_some();
        self.improving = false;
        self.new_comp_parent_lin = None;
        self.selected_baseline = Some(baseline_id.to_owned());
        self.selected_version = Some(version_id.to_owned());
        self.selected_lineage = lineage_id.map(str::to_owned);
        self.drill = DrillLevel::Root;
        self.edit_note_lin = None;
        self.status_hint = None;
        self.show_right = lineage_id.is_some();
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

        let restricted = self.tree_target.is_some();
        if let Some((id, lineage)) = &self.tree_target {
            if id.is_empty() {
                if let Some(b) = self.selected_baseline.as_ref().and_then(|b| db.baselines.get(b)) {
                    ui.strong(baseline_title(db, &b.id));
                    ui.label(&b.summary);
                    for metric in &b.reported_metrics {
                        ui.label(format!("{} · {} · {}", metric.metric, metric.slice_label, metric.value.value));
                    }
                    ui.weak("这个模型还没有版本。");
                } else {
                    ui.weak("找不到这个模型。");
                }
                return Ok(None);
            }
            let Some(version) = db.versions.get(id) else {
                ui.weak("找不到此版本，请返回项目总览重新选择。");
                return Ok(None);
            };
            if let Some(lin) = lineage {
                if !db.snapshot_of_version(id).is_some_and(|s| s.components.iter().any(|c| c.lineage_id == *lin)) {
                    ui.weak("当前实现架构中没有指定的组件。");
                    return Ok(None);
                }
            }
            self.selected_baseline = version.baseline_id.clone();
            self.selected_version = Some(id.clone());
        } else if self
            .selected_baseline
            .as_ref()
            .is_none_or(|id| !db.baselines.contains_key(id) || super::evaluation_tools::is_tool_model(db, id))
        {
            self.selected_baseline = db.baselines.keys()
                .find(|id| !super::evaluation_tools::is_tool_model(db, id)).cloned();
            self.selected_version = None;
            self.drill = DrillLevel::Root;
            self.camera.request_fit();
        }

        let is_tool = self.selected_baseline.as_deref()
            .is_some_and(|id| super::evaluation_tools::is_tool_model(db, id));
        if is_tool { self.improving = false; self.show_new_exp = false; }
        self.camera.update_inspector(ui, &mut self.show_right);
        let narrow = ui.available_width() < 925.0;
        if self.show_right && narrow && !restricted {
            self.show_left = false;
        }

        // 顶部栏：侧栏开关 + 新建基线
        if !restricted {
        theme::toolbar_card(&palette).show(ui, |ui| -> Result<(), String> {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| -> Result<(), String> {
                if ui
                    .button(if self.show_left {
                        "◂ 收起版本栏"
                    } else {
                        "▸ 模型与版本"
                    })
                    .on_hover_text("显示或收起左侧模型与版本")
                    .clicked()
                {
                    self.show_left = !self.show_left;
                    if self.show_left && narrow {
                        self.show_right = false;
                    }
                    self.camera.request_fit();
                }
                if ui
                    .button(if self.show_right {
                        "收起属性 ▸"
                    } else {
                        "◂ 组件属性"
                    })
                    .on_hover_text("折叠/展开右侧组件详情、源码与研究链面板")
                    .clicked()
                {
                    self.show_right = !self.show_right;
                    self.camera.request_fit();
                }
                if ui
                    .button(if !self.show_left && !self.show_right {
                        "退出专注画布"
                    } else {
                        "专注大画布"
                    })
                    .on_hover_text("收起两侧边栏，全宽查看实现架构和计算图")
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
                ui.label(theme::text("模块与连接", theme::TITLE).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| -> Result<(), String> {
                    ui.menu_button("＋ 新建模型", |ui| -> Result<(), String> {
                        ui.set_max_width(300.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_bl_name)
                                .hint_text("模型名称，例如 DenseRAG")
                                .desired_width(165.0),
                        );
                        ui.checkbox(&mut self.new_bl_paper_only, "仅论文");
                        let name = self.new_bl_name.trim();
                        let valid = meaningful_name(name)
                            && !db.baselines.values().any(|b| b.name.trim() == name);
                        if !name.is_empty() && !valid {
                            ui.weak("请填写有区分度的模型名称。");
                        }
                        if ui.add_enabled(valid, egui::Button::new("创建")).clicked() {
                            let (cmd, bl_id, mv_id, lin_id) = new_model(db, name, self.new_bl_paper_only);
                            submit(db, cmd)?;
                            self.selected_baseline = Some(bl_id);
                            self.selected_version = Some(mv_id);
                            self.selected_lineage = Some(lin_id);
                            self.drill = DrillLevel::Root;
                            self.new_bl_name.clear();
                            self.camera.request_fit();
                            ui.close();
                        }
                        Ok(())
                    })
                    .inner
                    .transpose()?;
                    Ok(())
                }).inner?;
                Ok(())
            })
            .inner
        })
        .inner?;
        ui.add_space(8.0);
        }

        // 动态三栏宽度
        if self.show_right && narrow && !restricted {
            self.show_left = false;
        }
        let show_left = if restricted { self.improving } else { self.show_left };
        let (left_w, center_w, right_w) =
            super::graph_canvas::column_widths(ui, show_left, self.show_right);

        // 确保 selected_version 与当前选中基线同步（即使左栏被折叠）
        if !restricted {
            if let Some(bl_id) = self.selected_baseline.clone() {
                let mut versions: Vec<&ModelVersion> = db
                    .versions
                    .values()
                    .filter(|v| v.baseline_id.as_deref() == Some(bl_id.as_str()))
                    .collect();
                versions.sort_by_key(|v| (!is_model_root(db, &v.id), v.created_at));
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
        }

        ui.horizontal_top(|ui| -> Result<(), String> {
            // 左栏：模型选择、版本关系与改进版表单（独立卡片容器）
            if show_left {
                ui.vertical(|ui| -> Result<(), String> {
                    ui.set_width(left_w);
                    theme::sub_card_frame(&palette)
                        .inner_margin(10)
                        .show(ui, |ui| -> Result<(), String> {
                        ui.set_width((left_w - 22.0).max(80.0));
                        egui::ScrollArea::vertical()
                            .id_salt("bl_left_tree")
                            .show(ui, |ui| -> Result<(), String> {
                            if !restricted {
                                ui.strong("模型");
                                let current = self.selected_baseline.as_deref()
                                    .map(|id| baseline_title(db, id)).unwrap_or_else(|| "尚无模型".into());
                                egui::ComboBox::from_id_salt("bl_model")
                                    .width(ui.available_width()).truncate().selected_text(&current)
                                    .show_ui(ui, |ui| {
                                        for bl in db.baselines.values().filter(|bl| !super::evaluation_tools::is_tool_model(db, &bl.id)) {
                                            let selected = self.selected_baseline.as_ref() == Some(&bl.id);
                                            let mut label = baseline_title(db, &bl.id);
                                            if bl.paper_only { label.push_str(" · 仅论文"); }
                                            if ui.selectable_label(selected, label).clicked() && !selected {
                                                self.selected_baseline = Some(bl.id.clone());
                                                self.selected_version = bl.root_version_id.clone().filter(|id|
                                                    db.versions.get(id).is_some_and(|v| v.baseline_id.as_ref() == Some(&bl.id)))
                                                    .or_else(|| version_line(db, &bl.id).first().map(|(_, v)| v.id.clone()));
                                                self.new_comp_parent_lin = None;
                                                self.selected_lineage = None;
                                                self.drill = DrillLevel::Root;
                                                self.edit_note_lin = None;
                                                self.status_hint = None;
                                                self.compare = CompareBase::Parent;
                                                self.improving = false;
                                                self.camera.request_fit();
                                            }
                                        }
                                    }).response.on_hover_text(current);
                            }
                            let Some(bl_id) = self.selected_baseline.clone() else { return Ok(()) };
                            let Some(bl) = db.baselines.get(&bl_id) else { return Ok(()) };
                            if !restricted {
                                if bl.paper_only { ui.small("仅有论文记录"); }
                                if !bl.summary.is_empty() {
                                    ui.collapsing("模型说明", |ui| { ui.label(&bl.summary); });
                                }
                                if let Some(project) = db.project.as_ref() {
                                    let qbl = format!("{}/{bl_id}", project.id);
                                    for pid in space_db.links.targets(&qbl, Role::FromPaper) {
                                        let name = space_db.papers.get(pid)
                                            .map(|p| p.title.as_str()).unwrap_or("未找到原文");
                                        if ui.small_button(format!("文献 · {name}")).clicked() {
                                            jump = Some(JumpTarget::Paper(pid.clone()));
                                        }
                                    }
                                }
                                ui.separator();
                                ui.strong("版本树");
                                for (depth, v) in version_line(db, &bl_id) {
                                    let selected = self.selected_version.as_ref() == Some(&v.id);
                                    let label = entry_name(db, &v.id);
                                    let mut hint = format!("{label}\n{}", format_timestamp_ms(v.created_at));
                                    if let Some(parent) = v.parent_id.as_ref().and_then(|id| db.versions.get(id)) {
                                        hint.push_str(&format!("\n基于 {}", entry_name(db, &parent.id)));
                                    }
                                    if let Some(note) = v.changes_summary.first() {
                                        hint.push_str(&format!("\n{note}"));
                                    }
                                    ui.horizontal(|ui| {
                                        if depth > 0 {
                                            ui.add_space(((depth - 1) as f32 * 12.0).min(60.0));
                                            ui.weak("·");
                                        }
                                        if ui.add(egui::Button::selectable(selected, label).truncate())
                                            .on_hover_text(hint).clicked() && !selected {
                                            self.selected_version = Some(v.id.clone());
                                            self.selected_lineage = None;
                                            self.new_comp_parent_lin = None;
                                            self.drill = DrillLevel::Root;
                                            self.edit_note_lin = None;
                                            self.status_hint = None;
                                            self.improving = false;
                                            self.camera.request_fit();
                                        }
                                    });
                                }
                            }

                            // 派生新版本（记录改动说明与参数/组件变动）
                            if let Some(cur_vid) = self.selected_version.clone() {
                                if let Some(cur_v) = db.versions.get(&cur_vid).cloned() {
                                    ui.separator();
                                    if !restricted {
                                        let clicked = if self.improving {
                                            ui.button("收起改进版表单").clicked()
                                        } else {
                                            theme::primary_button(ui, "＋ 创建改进版").clicked()
                                        };
                                        if clicked {
                                            self.improving = !self.improving;
                                        }
                                    }
                                    if self.improving {
                                        ui.small(format!("基于「{}」改进", entry_name(db, &cur_v.id)));
                                        super::tree_names::change_picker(ui, db, &bl_id, &cur_v.id, &mut self.new_ver_tuning);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_ver_label)
                                                .hint_text("改了什么，例如解冻最后两层"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_ver_note)
                                                .hint_text("改动原因及预期效果"),
                                        );
                                        ui.collapsing("调整参数（可选）", |ui| {
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.new_ver_param_key,
                                                )
                                                .hint_text("参数名")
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
                                        });
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.new_comp_title)
                                                .hint_text("新增组件名称（可选）"),
                                        );
                                        if let Some(parent_lin) = self.new_comp_parent_lin.clone() {
                                            ui.horizontal(|ui| {
                                                let parent = db.snapshot_of_version(&cur_v.id)
                                                    .and_then(|s| s.components.iter().find(|c| c.lineage_id == parent_lin))
                                                    .map(|c| component_name(&c.title)).unwrap_or_else(|| "未找到组件".into());
                                                ui.small(format!("添加到「{parent}」"));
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
                                        let input = self.new_ver_label.trim();
                                        let label = if input.is_empty() || meaningful_name(input) {
                                            super::tree_names::change_label(db, &bl_id, &cur_v.id, self.new_ver_tuning, input)
                                        } else {
                                            Err("版本号自动生成，也可以写明这次改了什么。")
                                        };
                                        if let Err(message) = &label { ui.weak(*message); }
                                        let save = label.as_ref().map_or_else(
                                            |_| "保存改进版".to_owned(), |name| format!("保存为 {name}"),
                                        );
                                        if ui.add_enabled(label.is_ok() && new_code.is_ok(), egui::Button::new(save)).clicked() {
                                            let label = label.map_err(str::to_owned)?;
                                            let now = now_ms();
                                            let mut params = cur_v.params.clone();
                                            let mut summary_items = Vec::new();
                                            if !input.is_empty() { summary_items.push(input.to_owned()); }
                                            if !self.new_ver_note.trim().is_empty() {
                                                summary_items
                                                    .push(self.new_ver_note.trim().to_owned());
                                            }
                                            if !self.new_ver_param_key.trim().is_empty() {
                                                if params.is_null() { params = serde_json::json!({}); }
                                                if !params.is_object() { return Err("请先核对原版的参数格式。".into()); }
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
                                                "在原有基础上改进".into()
                                            };
                                            let next_v = ModelVersion {
                                                id: new_id(Kind::Version),
                                                parent_id: Some(cur_v.id.clone()),
                                                label: Some(label),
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
                                            if restricted {
                                                jump = Some(JumpTarget::BaselineComponent {
                                                    baseline_id: bl_id.clone(),
                                                    version_id: vid.clone(),
                                                    lineage_id: None,
                                                });
                                            }
                                            self.selected_version = Some(vid);
                                            self.drill = DrillLevel::Root;
                                            self.selected_lineage = None;
                                            self.compare = CompareBase::Parent;
                                            self.new_ver_label.clear();
                                            self.new_ver_tuning = false;
                                            self.new_ver_note.clear();
                                            self.new_ver_param_key.clear();
                                            self.new_ver_param_val.clear();
                                            self.new_comp_title.clear();
                                            self.new_comp_code = source_code::Draft::default();
                                            self.new_comp_parent_lin = None;
                                            self.improving = false;
                                            self.camera.request_fit();
                                        }
                                    }
                                }
                            }
                            Ok(())
                        })
                        .inner
                    })
                    .inner
                })
                .inner?;
                ui.add_space(6.0);
            }

            let Some(ver_id) = self.selected_version.clone() else {
                ui.weak("请选择模型或版本。");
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
            if !restricted && matches!(self.compare, CompareBase::Version(_)) && self.compare.resolve(db, &ver).is_none() {
                self.compare = CompareBase::Parent;
            }
            let base = if restricted { None } else { self.compare.resolve(db, &ver) };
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
            let model_root = is_model_root(db, &ver.id);

            let view_key = (Some(ver.id.clone()), self.drill.clone());
            if self.last_view_key != view_key {
                self.selected_operator = None;
                self.connecting=false;
                self.last_view_key = view_key;
                self.camera.request_fit();
            }

            // 中栏：版本元信息 + 版本架构 + 研究链条 + 改动记录与差异 + 无限可下钻画布
            let mut rename = None;
            let mut moved_lin: Option<(Id, Pos)> = None;
            let mut connect_pair=None;
            let mut create_method_map_for_ver = false;
            let mut add_change_bullet: Option<String> = None;
            let mut create_exp_req: Option<(String, Option<Id>)> = None;

            ui.vertical(|ui| {
                ui.set_width(center_w);

                // 第 1 行：版本名 + 创建时间 + 代码版本 + 版本架构入口
                ui.horizontal_wrapped(|ui| {
                    if is_tool {
                        if let Some(model) = &ver.baseline_id {
                            ui.strong(baseline_title(db, model));
                        }
                        if ui.small_button(if self.show_right { "收起属性" } else { "查看源码" }).clicked() {
                            self.show_right = !self.show_right;
                            self.camera.request_fit();
                        }
                    } else {
                    if !restricted {
                        ui.strong(if show_left {entry_name(db,&ver.id)}else{version_title(db,&ver.id)});
                    }
                    if restricted && self.selected_baseline.as_ref().is_some_and(|id| db.baselines.contains_key(id))
                        && ui.button(if self.improving { "收起改进版表单" } else { "＋ 创建改进版" }).clicked() {
                        self.improving=!self.improving;
                        if self.improving && narrow {self.show_right=false;}
                        self.camera.request_fit();
                    }
                    ui.menu_button(if model_root { "模型属性" } else { "版本属性" }, |ui| {
                        ui.set_max_width(380.0);
                        egui::ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                            if let Some(model) = rc_core::derive::baseline_of_version(db, &ver.id) {
                                ui.collapsing("修改名称", |ui| {
                                    let key = ui.scope_id().with((&ver.id, &model.name, &ver.label));
                                    let mut draft = ui.ctx().data_mut(|d| d.get_temp::<(String, String)>(key))
                                        .unwrap_or_else(|| (model.name.clone(), entry_name(db, &ver.id)));
                                    ui.label("模型名称");
                                    ui.text_edit_singleline(&mut draft.0);
                                    if !model_root {
                                        ui.label("版本名称（编号自动生成）");
                                        ui.text_edit_singleline(&mut draft.1);
                                    }
                                    let pending = rename_command(db, model, &ver, &draft.0, &draft.1);
                                    if let Err(reason) = &pending { ui.weak(*reason); }
                                    let mut clear = false;
                                    ui.horizontal(|ui| {
                                        let cmd = pending.ok().flatten();
                                        if ui.add_enabled(cmd.is_some(), egui::Button::new("保存名称")).clicked() {
                                            rename = cmd;
                                            clear = true;
                                            ui.close();
                                        }
                                        if ui.button("取消").clicked() {
                                            clear = true;
                                            ui.close();
                                        }
                                    });
                                    ui.ctx().data_mut(|d| {
                                        if clear { d.remove::<(String, String)>(key); }
                                        else { d.insert_temp(key, draft); }
                                    });
                                });
                                ui.separator();
                            }
                            ui.strong("改动记录");
                            for item in &ver.changes_summary { ui.label(item); }
                            if !ver.note.is_empty() { ui.label(&ver.note); }
                            if ver.changes_summary.is_empty() && ver.note.is_empty() {
                                ui.weak("尚未填写改动说明");
                            }
                            ui.separator();
                            ui.small(format!("创建时间 · {}", format_timestamp_ms(ver.created_at)));
                            ui.collapsing("查看代码版本和结构快照", |ui| {
                            if let Some(label) = ver.label.as_deref().filter(|label| *label != entry_name(db, &ver.id)) {
                                ui.small(format!("原始名称 · {label}"));
                            }
                            ui.small(format!("代码版本 · {}", ver.commit));
                            ui.small(format!("记录指纹 · {}", ver.fingerprint));
                            if let Some(snapshot) = &snap {
                                ui.small(format!("结构快照 · {}", snapshot.hash));
                            }
                            });
                            if let Some(params) = ver.params.as_object() {
                                if !params.is_empty() {
                                    ui.collapsing("查看参数", |ui| {
                                        for (key, value) in params {
                                            ui.small(format!("{key} · {value}"));
                                        }
                                    });
                                }
                            } else if !ver.params.is_null() {
                                ui.collapsing("查看参数", |ui| { ui.small(ver.params.to_string()); });
                            }
                        });
                    });
                    if !restricted {
                        let label = match (&self.compare, base) {
                            (CompareBase::Off, _) => "关闭版本对比".to_owned(),
                            (_, Some(v)) => format!("参照 · {}", entry_name(db, &v.id)),
                            _ => "选择对照".to_owned(),
                        };
                        egui::ComboBox::from_id_salt("baseline_compare_version")
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.compare, CompareBase::Off, "关闭对比");
                                if !model_root {
                                    ui.selectable_value(&mut self.compare, CompareBase::Parent, "默认与改动前对比");
                                }
                                let mut versions: Vec<_> = db.versions.values()
                                    .filter(|v| v.id != ver.id && v.baseline_id == ver.baseline_id)
                                    .collect();
                                versions.sort_by_key(|v| (!is_model_root(db, &v.id), v.created_at));
                                for v in versions {
                                    ui.selectable_value(&mut self.compare, CompareBase::Version(v.id.clone()),
                                        entry_name(db, &v.id));
                                }
                            });
                    }
                    if let (Some(base), Some(diff)) = (base, &diff) {
                        ui.menu_button("差异明细", |ui| {
                            ui.set_max_width(400.0);
                            egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                                show_version_changes(ui, db, base, &ver, diff, &mut jump);
                            });
                        });
                    }
                    if restricted {
                        if ui.small_button(if self.show_right { "收起属性" } else { "组件属性" }).clicked() {
                            self.show_right = !self.show_right;
                            self.camera.request_fit();
                        }
                    } else if ui.small_button("详情与出处").clicked() {
                        self.show_right = true;
                    }
                    }

                // 第 2 行：版本架构 + 版本研究链（方案 / 实验 / 假设 / 判定 / 结论）
                let related = |ui:&mut Ui| {
                        // 方法流程入口
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("方法流程")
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
                                        .map(|m| {
                                            let name = map_title(db, m);
                                            let prefix = format!("{} · ", version_title(db, &ver.id));
                                            name.strip_prefix(&prefix).unwrap_or(&name).to_owned()
                                        })
                                        .unwrap_or_else(|| "方法流程缺失".to_owned());
                                    if ui
                                        .small_button(format!("打开 {title} →"))
                                        .on_hover_text("查看对应的方法流程")
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::VersionMap {
                                            version: ver.id.clone(), map: mid.clone(),
                                        });
                                    }
                                }
                            }
                            if !is_tool && ui
                                .small_button("＋ 新建方法流程")
                                .on_hover_text("根据当前组件生成并关联方法流程")
                                .clicked()
                            {
                                create_method_map_for_ver = true;
                            }
                        });

                        // 研究链：对应实验 · 检验假设 · 方案 · 判定/结论
                        ui.collapsing(format!("实验 {} · 假设 {} · 方案 {}", chain.experiments.len(), chain.hypotheses.len(), chain.solutions.len()), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if !chain.solutions.is_empty() {
                                for (sid, title, role) in &chain.solutions {
                                    let tag = match role {
                                        rc_core::ImplRole::Full => "完整",
                                        rc_core::ImplRole::Ablation => "消融",
                                    };
                                    if ui
                                        .small_button(format!("{tag}方案 · {title}"))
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
                                        .small_button(format!("实验 · {title}（{role}）"))
                                        .on_hover_text("查看实验结果")
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::ExperimentResults(eid.clone()));
                                    }
                                }
                            }
                            if !is_tool && ui
                                .small_button(if model_root { "＋ 基于此模型新建实验" } else { "＋ 基于此版本新建实验" })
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
                                for (hid, _, stmt, status) in &chain.hypotheses {
                                    if ui
                                        .add(egui::Button::new(format!("{status} · {stmt}")).small().truncate())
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
                                        .map(|h| h.statement.clone())
                                        .unwrap_or_else(|| "判定".into());
                                    if ui
                                        .add(egui::Button::new(format!("{} · {htag}", kind.label())).small().truncate())
                                        .on_hover_text(note)
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Verdict(vid.clone()));
                                    }
                                }
                            }
                            if !chain.claims.is_empty() {
                                for (cid, _, stmt) in &chain.claims {
                                    if ui
                                        .add(egui::Button::new(format!("结论 · {stmt}")).small().truncate())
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
                                    .map(|h| h.statement.clone())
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
                                                h.statement.clone(),
                                            );
                                        }
                                    });
                                if ui.button("创建并关联").clicked() {
                                    let title = if self.new_exp_title.trim().is_empty() {
                                        format!(
                                            "{} 验证实验",
                                            version_title(db, &ver.id)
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

                        });
                        if let Some(d) = &diff {
                            for conflict in &d.plan_conflicts {
                                warn_box(ui, conflict);
                            }
                        }
                    };
                if restricted {
                    ui.menu_button("方法与实验 ▾",|ui|{
                        ui.set_max_width(470.);
                        egui::ScrollArea::vertical().max_height(360.).show(ui,related);
                    });
                }else{
                    theme::sub_card_frame(&palette)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, related);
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
                        .selectable_label(at_root, "顶层组件")
                        .clicked()
                    {
                        next_drill = Some(DrillLevel::Root);
                    }
                    if let Some(snapshot) = &snap {
                        let (target, graph) = match &self.drill {
                            DrillLevel::Root => (None,false),
                            DrillLevel::SubComponents(id) => (Some(id),false),
                            DrillLevel::ComputeGraph { lineage_id, .. } => (Some(lineage_id),true),
                        };
                        let mut path = Vec::new();
                        let mut cursor = target;
                        while let Some(id) = cursor {
                            let Some(comp) = snapshot.components.iter().find(|c| &c.lineage_id == id) else { break; };
                            if path.contains(&comp) { break; }
                            path.push(comp);
                            cursor = comp.parent_lineage_id.as_ref();
                        }
                        for comp in path.iter().rev() {
                            ui.label(RichText::new("›").color(palette.muted));
                            let current = target == Some(&comp.lineage_id);
                            let mut title = component_name(&comp.title);
                            if current && graph { title.push_str(" · 计算图"); }
                            if ui.selectable_label(current,title).clicked() && !current {
                                next_drill = Some(DrillLevel::SubComponents(comp.lineage_id.clone()));
                            }
                        }
                        if !at_root && ui.small_button("↑ 返回上层").clicked() {
                            next_drill = Some(path.get(1).map(|c| DrillLevel::SubComponents(c.lineage_id.clone())).unwrap_or_default());
                        }
                    }
                    ui.separator();
                    if !matches!(&self.drill,DrillLevel::ComputeGraph{..}) {
                        let parent=if let DrillLevel::SubComponents(id)=&self.drill {Some(id)}else{None};
                        let on_layer=||snap.iter().flat_map(|s|s.components.iter()).filter(|c|c.parent_lineage_id.as_ref()==parent);
                        let start=on_layer().find(|c|Some(&c.lineage_id)==self.selected_lineage.as_ref());
                        if self.connecting {
                            if ui.button("取消连接").clicked() || ui.input(|i|i.key_pressed(egui::Key::Escape)){self.connecting=false;}
                            ui.colored_label(palette.hyp,start.map(|c|format!("从「{}」连接 · 点击另一组件",component_name(&c.title))).unwrap_or_else(||"点击起点组件".into()));
                        }else{
                            if ui.add_enabled(on_layer().count()>1,egui::Button::new("连接组件")).on_disabled_hover_text("本层需要两个组件").on_hover_text("点击两个同层组件建立双向关联。虚线跟随同源组件跨版本保留，不改动结构快照。").clicked(){
                                if start.is_none(){self.selected_lineage=None;}
                                self.connecting=true;
                                self.status_hint=None;
                                self.camera.request_fit();
                            }
                            ui.small("单击看属性，双击进入子模块");
                        }
                    }
                });
                if let Some(nd) = next_drill {
                    self.connecting=false;
                    self.drill = nd;
                    self.show_right=false;
                    self.selected_lineage=None;
                    self.selected_operator=None;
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
                                if let Some(lin_id) = self.selected_lineage.clone().filter(|_| !is_tool && ver.baseline_id.as_ref().is_some_and(|id| db.baselines.contains_key(id))) {
                                    if ui
                                        .small_button("创建改进版并添加子模块")
                                        .clicked()
                                    {
                                        self.show_left = true;
                                        self.show_right = false;
                                        self.improving = true;
                                        self.new_comp_parent_lin = Some(lin_id);
                                        self.status_hint = Some(
                                            "已选中父组件。在左侧填写版本名和子模块名即可保存。".into(),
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
                let canvas_h = (ui.available_height() - 8.0).max(150.0);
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
                            vec2(center_w, (canvas_h - 28.0).max(150.0)),
                            Sense::click_and_drag(),
                        );
                        let mut op_positions: Vec<(Pos, egui::Vec2)> = Vec::new();
                        if let Some(g) = graph {
                            for (i, _) in g.nodes.iter().enumerate() {
                                op_positions.push((Pos::new(50. + i as f32 * 260., 90.), OP_SIZE));
                            }
                        }
                        if self.camera.needs_fit(rect) {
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
                                    self.selected_operator.as_deref()==Some(node.id.as_str()),
                                    hit.hovered(),
                                    false,
                                    &palette,
                                );
                                let traced=active_trace.is_some_and(|t|t.node_stats.contains_key(&node.id));
                                let (hint,color)=if traced {("有运行记录",palette.ok)} else {("静态算子",palette.muted)};
                                let title = component_name(&node.op);
                                paint_node_text(&painter,draw_r,self.camera.zoom,&title,hint,palette.ink,color);
                                hit.clone().on_hover_text(format!("{}\n单击查看算子详情",title));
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
                                "当前快照中找不到这张计算图",
                                FontId::proportional(theme::BODY),
                                palette.muted,
                            );
                        }
                        if bg_resp.clicked() {
                            self.selected_lineage = None;
                            self.selected_operator = None;
                            self.show_right = false;
                            self.camera.request_fit();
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
                        if self.camera.needs_fit(rect) {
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
                                                theme::CAPTION * self.camera.zoom,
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

                        // Offset the two ends from data-flow ports so a manual link can
                        // also be seen between components that already have a solid edge.
                        let dash=Stroke::new(2.0*self.camera.zoom.clamp(0.75,1.5),palette.hyp);
                        for edge in db.links.iter().filter(|l|l.role==Role::RelatedComponent) {
                            let (Some(a),Some(b))=(rects.get(&edge.from),rects.get(&edge.to)) else {continue;};
                            let delta=b.center()-a.center();
                            let (p,q)=if delta.x.abs()>delta.y.abs()*1.6{
                                let offset=vec2(0.,a.height()*0.24);
                                if delta.x>=0.{(a.right_center()+offset,b.left_center()+offset)}else{(a.left_center()+offset,b.right_center()+offset)}
                            }else if delta.y>=0.{(a.center_bottom(),b.center_top())}else{(a.center_top(),b.center_bottom())};
                            if p.distance(q)>0.5{
                                painter.extend(egui::Shape::dashed_line(&[p,q],dash,7.,4.));
                                for end in [p,q]{painter.circle_filled(end,3.2,palette.hyp);}
                            }
                        }
                        if self.connecting {
                            if let (Some(start),Some(mouse))=(self.selected_lineage.as_ref().and_then(|id|rects.get(id)),ui.input(|i|i.pointer.hover_pos()).filter(|p|rect.contains(*p))){
                                if start.center().distance(mouse)>0.5{ painter.extend(egui::Shape::dashed_line(&[start.center(),mouse],dash,6.,4.)); }
                            }
                        }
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

                            let (hint,color)=if c_cnt>0 {
                                (format!("进入 {c_cnt} 个子模块  ›"),palette.flow)
                            } else if comp.static_graph_id.is_some() {
                                ("双击进入计算图".to_owned(), palette.hyp)
                            } else if is_added {("新增组件".to_owned(),palette.ok)}
                            else if is_mod {("已调整".to_owned(),palette.warn)}
                            else if comp.code_ref.is_some() {("已关联源码".to_owned(),palette.muted)}
                            else {("单击查看详情".to_owned(),palette.muted)};
                            let title = component_name(&comp.title);
                            paint_node_text(&painter,draw_r,self.camera.zoom,&title,&hint,palette.ink,color);
                            if self.connecting {
                                hit.clone().on_hover_text(if sel{"已选起点，点击另一组件"}else if self.selected_lineage.is_some(){"点击建立手动关联"}else{"选为起点"});
                            }else{
                                hit.clone().on_hover_ui(|ui|{
                                    ui.set_max_width(340.);
                                    ui.strong(&title);
                                    if let Some(note)=comp.params.get("本版说明").filter(|p|p.status==rc_core::FieldStatus::Confirmed)
                                        .and_then(|p|p.value.as_str()) {ui.label(note);}
                                    if c_cnt>0{ui.weak("点击名称看详情，点击下方进入子模块");}
                                    else if comp.static_graph_id.is_some(){ui.weak("双击进入计算图");}
                                });
                            }

                            if self.connecting && (hit.clicked() || hit.double_clicked()) {
                                if let Some(source)=self.selected_lineage.as_ref().filter(|id|rects.contains_key(*id)){
                                    if source!=&comp.lineage_id {
                                        connect_pair=Some((source.clone(),comp.lineage_id.clone()));
                                        self.connecting=false;
                                        self.show_right=true;
                                    }
                                }else{
                                    self.selected_lineage=Some(comp.lineage_id.clone());
                                    self.edit_note_lin=None;
                                }
                            }else if hit.double_clicked() || (c_cnt>0 && super::graph_canvas::footer_clicked(&hit,r)) {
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
                                    self.status_hint = Some(if restricted {
                                        format!("「{title}」没有子模块，可在详情中查看关联。")
                                    } else {
                                        format!("「{title}」没有子模块。可以创建改进版并添加子模块。")
                                    });
                                }
                            } else if hit.clicked() {
                                self.selected_lineage = Some(comp.lineage_id.clone());
                                self.edit_note_lin = None;
                                self.camera.inspect(ui,c_cnt>0 || comp.static_graph_id.is_some(),&mut self.show_right);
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
                    self.show_right=false;
                    self.selected_lineage=None;
                    self.selected_operator=None;
                            self.camera.request_fit();
                        }

                        if bg_resp.clicked() {
                            self.selected_lineage = None;
                            self.selected_operator = None;
                            self.show_right = false;
                            self.camera.request_fit();
                        }
                        self.camera.handle_interaction(ui, rect, &bg_resp);
                        self.camera
                            .show_controls(ui, rect, &layout_nodes, &palette);
                    }
                }
            });

            if let Some(command) = rename {
                submit(db, command)?;
                self.status_hint = Some("名称已更新，历史记录和实验关联保持不变。".into());
                return Ok(());
            }
            if let Some((from,to))=connect_pair {
                component_link(db,submit,Link::new(from,Role::RelatedComponent,to),false)?;
            }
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

            // 处理：为当前基线版本新建版本架构图（MethodMap）
            if create_method_map_for_ver {
                let now = now_ms();
                let mm_id = new_id(Kind::MethodMap);
                let vlabel = version_title(db, &ver.id);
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
                let base = format!("{vlabel} · 方法流程");
                let mut title = base.clone();
                let mut n = 1;
                while db.method_maps.values().any(|map| map.title.trim() == title) {
                    n += 1;
                    title = format!("{base} · {n:02}");
                }
                let mm = MethodMap {
                    id: mm_id.clone(),
                    title,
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
                let mut changes = vec![Change::put(db, mm)];
                if ver.method_map_id.as_ref().is_none_or(|mid| {
                    !db.method_maps.contains_key(mid)
                }) {
                    let mut next_ver = ver.clone();
                    next_ver.method_map_id = Some(mm_id.clone());
                    changes.push(Change::put(db, next_ver));
                }
                let cmd = Command::new(db, "新建方法流程", changes);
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
                    purpose: if model_root {
                        format!("评测模型「{}」", version_title(db, &ver.id))
                    } else {
                        format!("检验「{}」的改动效果", version_title(db, &ver.id))
                    },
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
                    if model_root { "基于当前模型创建实验" } else { "基于当前版本创建实验" },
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

            // 右栏：组件详情、本地源码预览、算子图、版本改动记录维护与反向出处（独立卡片容器）
            if self.show_right && right_w>0.0 {
                ui.add_space(6.0);
                ui.vertical(|ui| -> Result<(), String> {
                    ui.set_width(right_w);
                    theme::sub_card_frame(&palette)
                        .inner_margin(10)
                        .show(ui, |ui| -> Result<(), String> {
                        ui.set_width((right_w - 22.0).max(100.0));
                    ui.horizontal(|ui| {
                        ui.strong("属性");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                            if ui.small_button("收起").clicked() { self.show_right = false; }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt(("bl_right_inspector", &ver.id, &self.selected_lineage, &self.selected_operator))
                        .show(ui, |ui| -> Result<(), String> {
                            ui.collapsing("改动动机与出处", |ui| -> Result<(),String> {
                            edit_motivations(ui, db, &ver, submit, &mut jump)?;
                            for source in &ver.borrows_from {
                                let label = db.versions.get(&source.version_id)
                                    .map(|v| version_title(db, &v.id)).unwrap_or_else(|| "原记录已移除".into());
                                ui.small(format!("借鉴 · {label} · {}", source.note));
                                for lin in &source.lineage_ids {
                                    let name = db.snapshot_of_version(&source.version_id)
                                        .and_then(|s| s.components.iter().find(|c| c.lineage_id == *lin))
                                        .map(|c| component_name(&c.title)).unwrap_or_else(|| "已移除的组件".to_owned());
                                    if ui.small_button(format!("查看借用组件 · {name}")).clicked() {
                                        jump = Some(JumpTarget::BaselineComponent {
                                            baseline_id: source.baseline_id.clone(),
                                            version_id: source.version_id.clone(),
                                            lineage_id: Some(lin.clone()),
                                        });
                                    }
                                }
                            }
                            Ok(())
                            }).body_returned.transpose()?;
                            ui.collapsing("查看关联脚本与源码", |ui| {
                            for (map, mapping) in version_mappings(db, &ver)
                                .filter(|(_, m)| !matches!(m.target, ImplTarget::Component { .. }))
                            {
                                ui.separator();
                                source_code::mapping(ui, self.project_root.as_deref(), db, mapping);
                                show_design_origin(ui, db, map, mapping, &mut jump);
                            }
                            });
                            // 区域 1：版本改动记录追加（随时补记“改了什么”）
                            ui.collapsing("记录本次改动", |ui| {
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
                                    "点击组件可查看设计出处、计算图与研究备注。",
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
                                ui.weak("当前快照里没有此组件。");
                                return Ok(());
                            };

                            ui.label(theme::text(component_name(&comp.title),17.).strong());
                            if let Some(note)=comp.params.get("本版说明").filter(|p|p.status==rc_core::FieldStatus::Confirmed)
                                .and_then(|p|p.value.as_str()) {ui.label(note);}
                            if let Some(meta) = db.lineages.get(&lin_id) {
                                if !meta.note.is_empty() { ui.collapsing("跨版本组件备注",|ui|{ui.label(&meta.note);}); }
                            }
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
                                        .small_button("▸ 打开计算图")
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

                            ui.separator();
                            related_details(ui,db,submit,&ver,&comp,&mut jump)?;
                            ui.separator();
                            let operator = match (&self.drill, &self.selected_operator) {
                                (DrillLevel::ComputeGraph { graph_id, .. }, Some(id)) => snap.as_ref()
                                    .and_then(|s| s.graphs.iter().find(|g| g.id == *graph_id && g.lineage_id == lin_id))
                                    .and_then(|g| g.nodes.iter().find(|n| n.id == *id)),
                                _ => None,
                            };
                            if let Some(node) = operator { ui.strong(format!("算子 · {}", component_name(&node.op))); }
                            ui.collapsing("对应源码与预览",|ui| -> Result<(), String> {
                            let code = if let Some(node) = operator {
                                ui.strong(format!("算子源码 · {}", node.op));
                                node.code_ref.as_ref()
                            } else {
                                ui.strong(format!("组件源码 · {}", comp.title));
                                comp.code_ref.as_ref()
                            };
                            if let Some(cr) = code {
                                source_code::show(ui, self.project_root.as_deref(), cr);
                            } else {
                                ui.weak("尚未登记源码位置");
                            }
                            if is_tool { return Ok(()); }
                            let key = (ver.id.clone(), lin_id.clone(), operator.map(|n| n.id.clone()));
                            if self.source_draft.as_ref().is_none_or(|(prev, _)| prev != &key) {
                                self.source_draft = Some((key, source_code::Draft::from_ref(code)));
                            }
                            if let Some((_, draft)) = &mut self.source_draft {
                                ui.collapsing("创建改进版并更新源码位置", |ui| -> Result<(), String> {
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
                                                let cmd = Command::new(db, "创建改进版并更新源码位置", vec![
                                                    Change::put(db, snapshot), Change::put(db, next)]);
                                                submit(db, cmd)?;
                                                if restricted {
                                                    jump = Some(JumpTarget::BaselineComponent {
                                                        baseline_id: ver.baseline_id.clone().unwrap_or_default(),
                                                        version_id: next_id,
                                                        lineage_id: Some(lin_id.clone()),
                                                    });
                                                } else {
                                                    self.selected_version = Some(next_id);
                                                    self.compare = CompareBase::Parent;
                                                }
                                            }
                                        }
                                    }
                                    Ok(())
                                }).body_returned.transpose()?;
                            }
                            Ok(())
                            }).body_returned.transpose()?;
                            if !comp.params.is_empty() {
                                ui.collapsing(format!("组件参数 · {} 项",comp.params.len()),|ui| {
                                ui.add_space(4.0);
                                for (k, v) in &comp.params {
                                    ui.small(format!("{k} · {}", v.value));
                                }
                                });
                            }

                            // 反向设计出处（返回方法与流程节点）
                            ui.separator();
                            ui.collapsing("对应的方法流程", |ui| {
                            let mut origins = version_mappings(db, &ver).filter(|(_, m)| {
                                matches!(&m.target, ImplTarget::Component {lineage_id} if lineage_id == &lin_id)
                            }).peekable();
                            if origins.peek().is_none() {
                                ui.weak("该组件尚未关联方法流程中的节点。");
                            }
                            for (map, m) in origins {
                                show_design_origin(ui, db, map, m, &mut jump);
                            }

                            });
                            // 快照外研究备注（写入 LineageMeta，不触碰只读 StructureSnapshot）
                            ui.separator();
                            ui.collapsing("编辑研究备注", |ui| -> Result<(), String> {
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

                            Ok(())
                            }).body_returned.transpose()?;

                            // 静态算子计算图概览 + Trace 切换
                            if let Some(gid) = &comp.static_graph_id {
                                if let Some(g) = snap
                                    .as_ref()
                                    .and_then(|s| s.graphs.iter().find(|g| g.id == *gid))
                                {
                                    ui.separator();
                                    ui.collapsing("算子与运行记录", |ui| {
                                    ui.strong("计算图中的算子");
                                    for node in &g.nodes {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(component_name(&node.op));
                                        });
                                    }
                                    ui.strong("运行 / 样本 / 目标");
                                    let traces = graph_traces(db, &ver.id, &g.id);
                                    if let Some(tr) = select_trace(ui, &mut self.selected_trace, &traces) {
                                        ui.small(&tr.summary);
                                        ui.collapsing("查看原始运行数据", |ui| {
                                            ui.small(format!("计算图 {} · 代码版本 {} · 运行 {}", g.id, g.commit, tr.run_id));
                                            for (nid, stats) in &tr.node_stats {
                                                ui.small(RichText::new(format!("{nid} · {stats}")).monospace());
                                            }
                                        });
                                        if ui.small_button("回到这次运行").clicked() {
                                            jump = Some(JumpTarget::RunEval {run_id: tr.run_id.clone(), eval_id: None});
                                        }
                                    }
                                    });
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
                                        let label = if let Some(q) = db.questions.get(&h) {
                                            format!("问题 · {}", q.title)
                                        } else if let Some(hypothesis) = db.hypotheses.get(&h) {
                                            format!("假设 · {}", hypothesis.statement)
                                        } else {
                                            continue;
                                        };
                                        if ui.small_button(label).clicked() {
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
                    .inner
                })
                .inner?;
            }

            if let Some(bullet) = add_change_bullet {
                let mut next_ver = ver.clone();
                next_ver.changes_summary.push(bullet);
                let cmd = Command::new(db, "补充改动记录", vec![Change::put(db, next_ver)]);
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
    fn version49_automatic_ordinals_start_at_first_improvement() {
        let (_tmp, _, mut db) = demo();
        let model = "bl_dense";
        assert_eq!(entry_name(&db, "mv_a0"), "DenseRAG");
        assert!(!super::super::tree_names::numbers(&db, model).contains_key("mv_a0"));
        for id in ["mv_a1", "mv_a2", "mv_a2_abl"] {
            db.versions.get_mut(id).unwrap().label = Some("新派生版本".into());
        }
        let before = db.versions.clone();
        assert_eq!(version_short(&db, "mv_a1"), "v1");
        assert_eq!(version_short(&db, "mv_a2"), "v2");
        assert_eq!(version_short(&db, "mv_a2_abl"), "v3");
        assert_eq!(version_label_for_save(&db, model, None, "").unwrap(), "v4");
        assert_eq!(version_label_for_save(&db, model, None, "重排").unwrap(), "v4 · 重排");
        assert!(version_label_for_save(&db, model, None, "V02 重排").is_err());
        assert_eq!(before, db.versions);
        db.versions.get_mut("mv_a2_abl").unwrap().label = Some("v4".into());
        assert_eq!(version_short(&db, "mv_a2_abl"), "v4");
        assert_eq!(next_version(&db, model), "v5");
        assert_eq!(next_version(&db, "bl_hybrid"), "v2");
        assert!(version_label_for_save(&db, model, Some("mv_a1"), "v4 · 另一个分支").is_err());
        assert_eq!(version_label_for_save(&db, model, Some("mv_a2_abl"), "改名").unwrap(), "v4 · 改名");
        let (v, _) = source_version(&db, &db.versions["mv_a0"], "lin_a_ret", None, None).unwrap();
        assert_eq!(v.label.as_deref(), Some("v5 · 更新源码位置"));
    }

    #[test]
    fn version49_legacy_numbers_keep_gaps_without_changing_records() {
        let (_tmp, _, mut db) = demo();
        db.versions.get_mut("mv_b0").unwrap().label = Some("v1".into());
        db.versions.get_mut("mv_b1").unwrap().label = Some("v4".into());
        db.versions.get_mut("mv_a1").unwrap().label = Some("v1 · q".into());
        let before = db.versions.clone();
        assert_eq!(entry_name(&db, "mv_b0"), "HybridBM25");
        assert_eq!(version_short(&db, "mv_a1"), "v1 · q");
        assert_eq!(version_short(&db, "mv_b1"), "v4");
        assert_eq!(version_label_for_save(&db, "bl_dense", Some("mv_a1"), "修改").unwrap(), "v1 · 修改");
        assert_eq!(next_version(&db, "bl_hybrid"), "v5");
        assert_eq!(db.versions, before);
    }

    #[test]
    fn version49_new_model_rename_and_first_improvement() {
        let (_tmp, store, mut db) = demo();
        let (create, bid, root, lineage) = new_model(&db, "双塔检索", false);
        let mut history = crate::history::History::default();
        history.submit(&store, &mut db, create).unwrap();
        assert_eq!(entry_name(&db, &root), "双塔检索");
        assert_eq!(db.versions[&root].label.as_deref(), Some("双塔检索"));
        let graph = db.versions[&root].method_map_id.as_ref().unwrap();
        assert_eq!(db.method_maps[graph].title, "双塔检索 方法流程");
        let cmd = rename_command(&db, &db.baselines[&bid], &db.versions[&root], "双塔匹配", "").unwrap().unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        assert_eq!(entry_name(&db, &root), "双塔匹配");
        assert_eq!(next_version(&db, &bid), "v1");
        let (v, _) = source_version(&db, &db.versions[&root], &lineage, None, None).unwrap();
        assert_eq!(v.label.as_deref(), Some("v1 · 更新源码位置"));
    }

    #[test]
    fn home45_rename_model_and_version_in_one_step_preserves_measurements() {
        let (_tmp, store, mut db) = demo();
        let before = db.clone();
        let model = &db.baselines["bl_dense"];
        let version = &db.versions["mv_a2"];
        for bad in ["", "123", "新模型", "未命名版本", "派生版本 01"] {
            assert!(rename_command(&db, model, version, bad, "增加召回").is_err());
            assert!(rename_command(&db, model, version, "双塔检索", bad).is_err());
        }
        let duplicate = version_short(&db, "mv_a1");
        assert!(rename_command(&db, model, version, "双塔检索", &duplicate).is_err());
        let cmd = rename_command(&db, model, version, "双塔检索", "增加召回").unwrap().unwrap();
        let mut history = crate::history::History::default();
        history.submit(&store, &mut db, cmd).unwrap();
        let saved = store.load().unwrap().0;
        assert_eq!(saved.baselines["bl_dense"].name, "双塔检索");
        assert_eq!(saved.versions["mv_a2"].label.as_deref(), Some("v2 · 增加召回"));
        assert_eq!(saved.snapshots, before.snapshots);
        assert_eq!(saved.runs, before.runs);
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.baselines, before.baselines);
        assert_eq!(db.versions, before.versions);
    }

    #[test]
    fn home45_model_line_follows_parentage_and_keeps_each_version_once() {
        let (_tmp, _store, mut db) = demo();
        let line = version_line(&db, "bl_dense");
        assert!(line.iter().all(|(_, v)| v.baseline_id.as_deref() == Some("bl_dense")));
        let parent = line.iter().position(|(_, v)| v.id == "mv_a2").unwrap();
        let child = line.iter().position(|(_, v)| v.id == "mv_a2_abl").unwrap();
        assert!(parent < child);
        assert_eq!(line[child].0, line[parent].0 + 1);
        let count = line.len();
        db.versions.get_mut("mv_a0").unwrap().parent_id = Some("mv_a2_abl".into());
        let cycle = version_line(&db, "bl_dense");
        assert_eq!(cycle.iter().map(|(_, v)| &v.id).collect::<BTreeSet<_>>().len(), count);
        assert_eq!(cycle.len(), count);
    }

    #[test]
    fn project_tree_component_links_undo_and_leave_snapshots_unchanged() {
        let (_tmp, store, mut db) = demo();
        let snapshots = db.snapshots.clone();
        let mut history = crate::history::History::default();
        let (a, b) = ("lin_a_chunk", "lin_a_ret");
        {
            let mut submit = |d: &mut Db, c: Command| history.submit(&store, d, c);
            component_link(
                &mut db,
                &mut submit,
                Link::new(a, Role::RelatedComponent, b),
                false,
            )
            .unwrap();
            component_link(
                &mut db,
                &mut submit,
                Link::new(b, Role::RelatedComponent, a),
                false,
            )
            .unwrap();
            component_link(
                &mut db,
                &mut submit,
                Link::new("exp_distinguish", Role::Investigates, b),
                false,
            )
            .unwrap();
            let loaded = store.load().unwrap().0;
            assert!(loaded.links.find(b, Role::RelatedComponent, a).is_some());
            assert!(loaded
                .links
                .sources(b, Role::Investigates)
                .any(|id| id == "exp_distinguish"));
            component_link(
                &mut db,
                &mut submit,
                Link::new(b, Role::RelatedComponent, a),
                true,
            )
            .unwrap();
            assert!(db.links.find(a, Role::RelatedComponent, b).is_none());
        }
        history.step(false, &store, &mut db).unwrap();
        assert!(db.links.find(a, Role::RelatedComponent, b).is_some());
        history.step(false, &store, &mut db).unwrap();
        history.step(false, &store, &mut db).unwrap();
        assert!(db.links.find(a, Role::RelatedComponent, b).is_none());
        assert_eq!(snapshots, store.load().unwrap().0.snapshots);
    }

    #[test]
    fn tree_focus_limits_both_canvases_without_resetting_drill_or_falling_back() {
        let (_tmp, _, mut db) = demo();
        let ctx = egui::Context::default();
        let mut base = BaselinesState::default();
        let mut maps = MethodMapsState::default();
        let mut submit = |_: &mut Db, _: Command| -> Result<(), String> {
            panic!("reading a tree branch must not edit records")
        };
        let mut render = |b: Option<&mut BaselinesState>, m: &mut MethodMapsState| {
            let mut b = b;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1440., 900.))),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                if let Some(view) = b.as_deref_mut() {
                    view.show(ui, &mut submit, &mut db, &Db::default()).unwrap();
                } else {
                    m.show(ui, &mut submit, &mut db, &Db::default()).unwrap();
                }
            });
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect::<Vec<_>>().join(" ")
        };

        base.restrict_to(Some("mv_a1"), None);
        let text = render(Some(&mut base), &mut maps);
        assert_eq!(base.selected_version.as_deref(), Some("mv_a1"));
        assert!(text.contains("版本属性"));
        assert!(!text.contains("版本树") && !text.contains("差异明细"));
        assert!(text.contains("创建改进版"));
        base.drill = DrillLevel::SubComponents("lin_a_ret".into());
        base.restrict_to(Some("mv_a1"), None);
        assert_eq!(base.drill, DrillLevel::SubComponents("lin_a_ret".into()));
        base.restrict_to(Some("mv_missing"), None);
        assert!(render(Some(&mut base), &mut maps).contains("找不到此版本"));
        base.restrict_to(None, None);
        assert!(render(Some(&mut base), &mut maps).contains("版本树"));

        maps.restrict_to(Some("mm_retrieval_flow"), Some("mn_ret_enc"));
        let text = render(None, &mut maps);
        assert_eq!(maps.current_parent.as_deref(), Some("mn_retrieve"));
        assert!(!text.contains("方法流程列表"));
        maps.current_parent = None;
        maps.restrict_to(Some("mm_retrieval_flow"), Some("mn_ret_enc"));
        assert!(maps.current_parent.is_none());
        maps.restrict_to(Some("mm_missing"), None);
        assert!(render(None, &mut maps).contains("找不到此方法流程"));
        maps.restrict_to(None, None);
        assert!(render(None, &mut maps).contains("方法流程列表"));
    }

    #[test]
    fn double_click_opens_children_without_exposing_code_or_shifting_cards() {
        use egui::{Event, PointerButton, RawInput};
        let (_tmp, _, mut db) = demo();
        for method in [true, false] {
            let mut methods = MethodMapsState::default();
            let mut baselines = BaselinesState::default();
            methods.focus("mm_retrieval_flow", "");
            baselines.focus("bl_dense", "mv_a0", None);
            let title = if method {
                db.method_maps["mm_retrieval_flow"]
                    .nodes
                    .iter()
                    .find(|n| n.id == "mn_retrieve")
                    .unwrap()
                    .title
                    .clone()
            } else {
                db.snapshot_of_version("mv_a0")
                    .unwrap()
                    .components
                    .iter()
                    .find(|c| c.lineage_id == "lin_a_ret")
                    .unwrap()
                    .title
                    .clone()
            };
            let ctx = egui::Context::default();
            let mut submit = |_: &mut Db, _: Command| -> Result<(), String> {
                panic!("navigation must not edit")
            };
            let mut frame = |events| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(880., 700.))),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    if method {
                        methods
                            .show(ui, &mut submit, &mut db, &Db::default())
                            .unwrap();
                    } else {
                        baselines
                            .show(ui, &mut submit, &mut db, &Db::default())
                            .unwrap();
                    }
                });
                output.textures_delta.clear();
                let mut target = None;
                for shape in output.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        let label = t.galley.text();
                        assert!(!label.contains(".py") && !label.contains("保存节点属性"));
                        if label == title {
                            target = Some(t.pos + t.galley.size() * 0.5);
                        }
                    }
                }
                target
            };
            let pos = frame(vec![]).expect("top-level module");
            frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false, true, false] {
                frame(vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
            frame(vec![]);
            if method {
                assert_eq!(methods.current_parent.as_deref(), Some("mn_retrieve"));
            } else {
                assert_eq!(
                    baselines.drill,
                    DrillLevel::SubComponents("lin_a_ret".into())
                );
            }
            assert!(!methods.show_right && !baselines.show_right);
        }
    }

    #[test]
    fn non_parent_version_comparison_has_an_explicit_direction() {
        let (_tmp, _, db) = demo();
        let target = &db.versions["mv_a0"];
        let base = CompareBase::Version("mv_a2".into())
            .resolve(&db, target)
            .unwrap();
        let diff = version_diff(&db, &target.id, Some(&base.id)).unwrap();
        assert!(diff
            .removed_lineages
            .iter()
            .any(|(lin, _)| lin == "lin_a_rerank"));
        assert!(CompareBase::Version("mv_b0".into())
            .resolve(&db, target)
            .is_none());
        assert!(CompareBase::Parent.resolve(&db, target).is_none());
        assert_eq!(
            CompareBase::Parent
                .resolve(&db, &db.versions["mv_a2"])
                .unwrap()
                .id,
            "mv_a0"
        );
    }

    #[test]
    fn editing_component_or_operator_source_keeps_original_snapshot() {
        let (_, _, db) = demo();
        let parent = &db.versions["mv_a0"];
        let old = db.snapshot_of_version(&parent.id).unwrap().clone();
        let graph = old.graphs.iter().find(|g| g.id == "cg_a_ret").unwrap();
        for op in [None, Some(graph.nodes[0].id.as_str())] {
            let source = rc_core::CodeRef {
                file: "src/module.py".into(),
                line: 3,
                symbol: "forward".into(),
                commit: parent.commit.clone(),
                repo: "local".into(),
            };
            let (child, snap) =
                source_version(&db, parent, &graph.lineage_id, op, Some(source.clone())).unwrap();
            assert_ne!(snap.hash, old.hash);
            assert_eq!(snap.hash, snap.compute_hash());
            assert_eq!(child.parent_id.as_ref(), Some(&parent.id));
            let saved = if op.is_some() {
                &snap.graphs.iter().find(|g| g.id == graph.id).unwrap().nodes[0].code_ref
            } else {
                &snap
                    .components
                    .iter()
                    .find(|c| c.lineage_id == graph.lineage_id)
                    .unwrap()
                    .code_ref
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
                target: ImplTarget::Component {
                    lineage_id: "lin_a_ret_enc".into(),
                },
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
        let mut submit =
            |_: &mut Db, _: Command| -> Result<(), String> { panic!("navigation must not edit") };
        let space_db = Db::default();
        for (node, parent) in [
            ("mn_start", None),
            ("mn_ret_enc", Some("mn_retrieve")),
            ("mn_start", None),
        ] {
            view.focus(map_id, node);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                view.show(ui, &mut submit, &mut reopened, &space_db)
                    .unwrap();
            });
            output.textures_delta.clear();
            assert_eq!(view.current_parent.as_deref(), parent);
        }
        baseline.focus("bl_dense", "mv_a0", Some("lin_a_ret_enc"));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            baseline
                .show(ui, &mut submit, &mut reopened, &space_db)
                .unwrap();
        });
        output.textures_delta.clear();
        assert_eq!(
            baseline.drill,
            DrillLevel::SubComponents("lin_a_ret".into())
        );
    }
}
