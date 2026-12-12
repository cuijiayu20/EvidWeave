//! Project-local views of a graph. Only the version parent relation is recursive.
//! The same evidence can be reached from several branches, never copied on disk.
mod version_actions;
pub(super) mod desk;
pub(crate) mod progress;
mod versions;
mod catalog;
mod record;
pub use version_actions::Edit;
use super::{
    badge, evaluation_tools, tree_names,
    comparisons::eval_text,
    experiment_scope::{experiment_name, owners, role_name},
    JumpTarget as Jump,
};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Frame, Rect, Stroke, Ui};
use rc_core::{Db, Id, Role, RunRole};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
enum View {
    #[default]
    Experiments,
    Versions,
    Components,
    Questions,
}

pub(crate) struct TreeLocation {
    progress: bool,
    filter: desk::Filter,
    recent: bool,
    view: Option<View>,
    model: Option<Id>,
    query: String,
    context: Option<Id>,
}

#[derive(Default)]
pub struct ProjectTree {
    pub(crate) progress: progress::Dashboard,
    filter: desk::Filter,
    recent: bool,
    show_purpose: bool,
    catalog: catalog::Catalog,
    reveal: Option<Id>,
    pub(crate) created_experiment:Option<Id>,
    view: Option<View>,
    model: Option<Id>,
    editor: Option<version_actions::Editor>,
    query: String,
    expanded: BTreeMap<String, bool>,
    // Search reveals matches by default, but a manual fold must still work.
    search_folds: (String, BTreeSet<String>),
    pub(crate) context: Option<Id>,
    mini_selection: Option<(View, Id, Option<Id>)>,
}

struct Branch {
    key: String,
    kind: &'static str,
    title: String,
    note: String,
    target: Option<Jump>,
    actions: Vec<(String, Jump)>,
    children: Vec<Branch>,
    result_titles: Vec<String>,
    tools: Option<version_actions::Actions>,
    experiment: Option<Id>,
    open: bool,
}

impl Branch {
    fn new(kind: &'static str, key: &str, title: impl Into<String>, target: Option<Jump>) -> Self {
        Self {
            key: format!("{kind}:{key}"),
            kind,
            title: title.into().split_whitespace().collect::<Vec<_>>().join(" "),
            target,
            note: String::new(),
            actions: vec![],
            children: vec![],
            result_titles: vec![],
            tools: None,
            experiment: None,
            open: false,
        }
    }
    fn label(&self) -> &'static str {
        if matches!(self.target, Some(Jump::ModelTree(_))) { return "模型"; }
        match self.kind {
            "基线" => "模型",
            "派生" => "版本",
            "架构图" | "流程图" | "架构＋流程" => "方法流程",
            "研究组件" => "组件",
            other => other,
        }
    }
    fn display_title(&self) -> &str {
        if self.label() == "模型" {
            if let Some(digits) = self.title.strip_prefix("模型 ").filter(|n| n.chars().all(char::is_numeric)) {
                return digits;
            }
        }
        &self.title
    }
    fn note(mut self, text: impl Into<String>) -> Self {
        self.note = text.into();
        self
    }
    fn action(&mut self, name: impl Into<String>, jump: Jump) {
        self.actions.push((name.into(), jump));
    }
    fn group(&mut self, kind: &'static str, key: &str, title: &str, children: Vec<Branch>) {
        if !children.is_empty() {
            let mut node = Self::new(kind, key, format!("{title} · {}", children.len()), None);
            node.children = children;
            self.children.push(node);
        }
    }
    fn toggles_on_click(&self) -> bool {
        !self.children.is_empty() && self.target.is_none()
    }
    fn matches_anywhere(&self, q: &str) -> bool {
        [self.title.as_str(), self.kind, &self.note].into_iter()
            .chain(self.result_titles.iter().map(String::as_str))
            .any(|s| s.to_lowercase().contains(q)) || self.children.iter().any(|c| c.matches_anywhere(q))
    }
    fn filter(&mut self, q: &str) -> bool {
        if [self.title.as_str(), self.kind, &self.note]
            .into_iter()
            .chain(self.result_titles.iter().map(String::as_str))
            .any(|t| t.to_lowercase().contains(q))
        {
            return true;
        }
        self.children.retain_mut(|b| b.filter(q));
        !self.children.is_empty()
    }
}

fn map_branch(db: &Db, map: &rc_core::MethodMap) -> Branch {
    Branch::new(
        map.kind.label(),
        &map.id,
        super::tree_names::map_title(db, map),
        Some(Jump::MethodNode {
            map_id: map.id.clone(),
            node_id: String::new(),
        }),
    )
}

fn map_for_version(map: &rc_core::MethodMap, v: &rc_core::ModelVersion) -> bool {
    map.version_id.as_ref() == Some(&v.id)
        || v.method_map_id.as_ref() == Some(&map.id)
        || map.mappings.iter().any(|m| m.version_id == v.id)
}

/// Version names open the drawing for that exact version, never a sibling's.
pub(crate) fn architecture(db: &Db, id: &str) -> Option<Jump> {
    let v = db.versions.get(id)?;
    let map = db.method_maps.values().filter(|m| map_for_version(m, v))
        .min_by_key(|m| (v.method_map_id.as_ref() != Some(&m.id),
            m.version_id.as_ref() != Some(&v.id), m.created_at, &m.id));
    if let Some(map) = map {
        return Some(Jump::VersionMap { version: id.into(), map: map.id.clone() });
    }
    if db.snapshot_of_version(id).is_some() {
        return Some(Jump::BaselineComponent {
            baseline_id: v.baseline_id.clone().unwrap_or_default(),
            version_id: id.into(), lineage_id: None,
        });
    }
    Some(Jump::VersionDetails(id.into()))
}

fn version(db: &Db, id: &str, kind: &'static str) -> Branch {
    let target = if tree_names::is_model_root(db, id) {
        db.versions[id].baseline_id.clone().map(Jump::ModelTree)
    } else {
        architecture(db, id)
    };
    let mut row = Branch::new(kind, id, tree_names::version_title(db, id), target);
    if let Some(v) = db.versions.get(id) {
        // A map may be attached in both directions and have several mapped steps.
        // Iterate maps, not mappings, so each is clickable once per version.
        row.children.extend(
            db.method_maps
                .values()
                .filter(|map| map_for_version(map, v))
                .map(|map| map_branch(db, map)),
        );
    }
    row
}

fn run(db: &Db, r: &rc_core::Run, ordinal: usize, experiment: Option<&str>) -> Branch {
    // The parent already identifies the model or version.
    let title = super::experiment_scope::record_title(r).map(str::to_owned).unwrap_or_else(|| {
        let when = if r.started_at > 0 {
            rc_core::format_timestamp_ms(r.started_at)
        } else {
            "时间未登记".into()
        };
        format!("第 {ordinal} 次 · {when}")
    });
    let mut row = Branch::new(
        "运行",
        &r.id,
        title,
        Some(Jump::RunEval {
            run_id: r.id.clone(),
            eval_id: None,
        }),
    )
    .note(format!(
        "{} 项评测{}",
        r.evals.len(),
        if r.finished { "" } else { " · 未完成" }
    ));
    let uses = db
        .links
        .sources(&r.id, Role::Uses)
        .filter(|e| db.experiments.contains_key(*e))
        .count();
    if uses > 1 {
        row.note.push_str(&format!(" · {uses} 个实验共用"));
    }
    row.action("运行条件", Jump::RunContext(r.id.clone()));
    for sample in db.anomalies.values().filter(|a| {
        a.run_id == r.id && a.issue.as_ref().is_none_or(|i|experiment.is_none_or(|e|i.experiment_id==e))
            && super::error_image_io::attachment_paths(&a.sample_ref).is_some()
    }) {
        row.children.push(Branch::new(
            "错误图像",
            &sample.id,
            format!("{} · {}", sample.sample_key, sample.description),
            Some(Jump::ErrorImage(sample.id.clone())),
        ));
    }
    for ev in &r.evals {
        let title = db
            .slices
            .get(&ev.slice_id)
            .filter(|s| s.version == ev.slice_version)
            .map(|s| s.name.as_str())
            .unwrap_or("历史切片");
        row.children.push(Branch::new(
            "评测",
            &ev.eval_id,
            format!("{} · {}", title, eval_text(ev)),
            Some(Jump::RunEval {
                run_id: r.id.clone(),
                eval_id: Some(ev.eval_id.clone()),
            }),
        ));
    }
    row
}

fn related(db: &Db, id: &str) -> Option<Branch> {
    if let Some(x) = db.questions.get(id) {
        return Some(Branch::new(
            "问题",
            id,
            &x.title,
            Some(Jump::Question(id.into())),
        ));
    }
    if let Some(x) = db.hypotheses.get(id) {
        return Some(Branch::new(
            "假设",
            id,
            &x.statement,
            Some(Jump::Hypothesis(id.into())),
        ));
    }
    if let Some(x) = db.phenomena.get(id) {
        return Some(Branch::new(
            "现象",
            id,
            &x.title,
            Some(Jump::Phenomenon(id.into())),
        ));
    }
    if let Some(x) = db.solutions.get(id) {
        return Some(Branch::new(
            "方案",
            id,
            &x.title,
            Some(Jump::Solution(id.into())),
        ));
    }
    if let Some(x) = db.claims.get(id) {
        return Some(Branch::new(
            "结论",
            id,
            &x.statement,
            Some(Jump::Claim(id.into())),
        ));
    }
    if let Some(x) = db.observations.get(id) {
        return Some(Branch::new(
            "观察",
            id,
            &x.text,
            Some(Jump::Observation(id.into())),
        ));
    }
    if let Some(x) = db.cards.get(id) {
        let target = if db
            .project
            .as_ref()
            .is_some_and(|p| p.ideal_model_id == x.model_id)
        {
            Some(Jump::CapabilityDiagnostics(id.into()))
        } else {
            None
        };
        return Some(Branch::new("能力", id, &x.title, target));
    }
    if db.versions.contains_key(id) {
        return Some(version(db, id, "相关版本"));
    }
    if let Some(x) = db.gaps.get(id) {
        return Some(Branch::new(
            "差距",
            id,
            &x.title,
            Some(Jump::Gap(id.into())),
        ));
    }
    None
}

fn exp_link(db: &Db, id: &str) -> Branch {
    let mut row = Branch::new(
        "实验",
        id,
        experiment_name(db, id),
        Some(Jump::Experiment(id.into())),
    );
    row.experiment = Some(id.into());
    row.action("比较实验",Jump::CompareExperiments(vec![id.into()]));
    row.action("实验错误", Jump::ExperimentErrors(id.into()));
    row.action("实验详情", Jump::Experiment(id.into()));
    row.action("修改关系", Jump::EditExperimentLinks(id.into()));
    row
}

/// Every version has one row in an experiment. Roles belong to runs and
/// can differ between replications of the very same version.
fn participants(db: &Db, id: &str) -> Vec<Branch> {
    let mut by_version = BTreeMap::<&str, Vec<(RunRole, &rc_core::Run)>>::new();
    for (rid, role) in db.links.runs_of(id) {
        if let Some(run) = db.runs.get(rid) {
            by_version.entry(&run.version_id).or_default().push((role, run));
        }
    }
    for id in db.links.targets(id, Role::Plans) {
        by_version.entry(id).or_default();
    }
    let mut entries = by_version.into_iter().collect::<Vec<_>>();
    entries.sort_by_key(|(id, rs)| (rs.is_empty(), rs.iter().map(|(r, _)| *r).min(), *id));
    entries.into_iter().map(|(vid, mut runs)| {
        let roles = runs.iter().map(|(role, _)| *role).collect::<BTreeSet<_>>();
        let role = if roles.is_empty() { "计划使用".to_string() } else {
            roles.iter().copied().map(role_name).collect::<Vec<_>>().join("、")
        };
        let mut v = version(db, vid, "版本");
        v.note = if runs.is_empty() { "尚未运行".into() } else {
            format!("{} 次运行 · {} 项评测", runs.len(),
                runs.iter().map(|(_, r)| r.evals.len()).sum::<usize>())
        };
        runs.sort_by_key(|(_, r)| (r.started_at, &r.id));
        for (i, (used_as, r)) in runs.into_iter().enumerate() {
            let mut entry = run(db, r, i + 1, Some(id));
            if roles.len() > 1 {
                entry.title = format!("{} · {}", role_name(used_as), entry.title);
            }
            v.children.push(entry);
        }
        if db.versions.contains_key(vid) {
            let mut tools = version_actions::Actions::new(db, vid, &v);
            tools.role = Some(role);
            v.tools = Some(tools);
        }
        v
    }).collect()
}

fn experiment(db: &Db, id: &str, result_titles: Vec<String>) -> Branch {
    let mut row = exp_link(db, id);
    row.open = false;
    row.children = participants(db, id);
    let runs = db.links.runs_of(id).filter(|(r, _)| db.runs.contains_key(*r)).count();
    let models = row.children.iter().filter(|c| c.label() == "模型").count();
    let versions = row.children.len() - models;
    let participants = match (models, versions) {
        (0, 0) => String::new(),
        (0, _) => format!("{versions} 个版本"),
        (_, 0) => format!("{models} 个模型"),
        _ => format!("{models} 个模型、{versions} 个版本"),
    };
    row.note = if participants.is_empty() { "尚未选择模型或版本".into() }
        else if runs == 0 { format!("计划使用 {participants} · 尚未运行") }
        else { format!("{participants} · {runs} 次运行") };
    // Tools supply evidence for an experiment, but never count as participants.
    for tool in evaluation_tools::for_experiment(db, id) {
        let map = db.method_maps.values().filter(|m| map_for_version(m, tool))
            .min_by_key(|m| (tool.method_map_id.as_ref() != Some(&m.id), m.created_at, &m.id));
        let structure = Jump::BaselineComponent {
            baseline_id: tool.baseline_id.clone().unwrap_or_default(),
            version_id: tool.id.clone(), lineage_id: None,
        };
        let (name, target) = match map {
            Some(m) => (super::tree_names::map_title(db, m),
                Jump::MethodNode { map_id: m.id.clone(), node_id: String::new() }),
            None => (tool.label.clone().unwrap_or_else(|| "评测脚本".into()), structure.clone()),
        };
        let mut entry = Branch::new("评测工具", map.map_or(&tool.id, |m| &m.id), name, Some(target));
        if map.is_some() {
            entry.action("查看实现与源码", structure);
        }
        row.children.push(entry);
    }
    row.result_titles = result_titles;
    let lin_ids = db
        .links
        .targets(id, Role::Investigates)
        .collect::<BTreeSet<_>>();
    if !lin_ids.is_empty() {
        for (lin, name, target) in super::experiment_scope::components(db, id) {
            if lin_ids.contains(&lin) {
                row.children
                    .push(Branch::new("研究组件", &lin, name, Some(target)));
            }
        }
    }
    let mut linked = BTreeSet::new();
    for role in [Role::Addresses, Role::Tests, Role::Retests, Role::Measures] {
        for target in db.links.targets(id, role) {
            if linked.insert(target) {
                if let Some(mut n) = related(db, target) {
                    if role == Role::Addresses {
                        for component in db.links.targets(target, Role::Concerns) {
                            // A later version may reuse the same component. Within an
                            // experiment keep the actual measured version as the target.
                            let used = db.links.runs_of(id).filter_map(|(rid, _)| db.runs.get(rid))
                                .map(|r| &r.version_id)
                                .filter(|vid| db.snapshot_of_version(vid).is_some_and(|s|
                                    s.components.iter().any(|c| &c.lineage_id == component)))
                                .collect::<BTreeSet<_>>();
                            if used.is_empty() {
                                if let Some(child) = component_link(db, component, None) {
                                    n.children.push(child.note("问题涉及，未在本实验运行"));
                                }
                            } else {
                                for vid in used {
                                    if let Some(child) = component_link(db, component, Some(vid)) {
                                        n.children.push(child.note("问题涉及"));
                                    }
                                }
                            }
                        }
                        if !n.children.is_empty() {
                            n.note = format!("涉及 {} 个组件", n.children.len());
                            n.open = false;
                        }
                    }
                    row.children.push(n);
                }
            }
        }
    }
    let obs = rc_core::evidence::experiment_observations(db, id)
        .into_iter()
        .filter_map(|o| {
            let mut entry = related(db, &o.id)?;
            let source = o.borrowed_evidence(db, id);
            if !source.is_empty() { entry.note = format!("引用了「{}」的结果", source.join("、")); }
            Some(entry)
        })
        .collect();
    row.group("观察", "observations", "实验观察", obs);
    let mut verdicts = vec![];
    for v in db.verdicts.values().filter(|v| v.experiment_id == id) {
        let label = db
            .hypotheses
            .get(&v.hypothesis_id)
            .map(|h| h.statement.as_str())
            .unwrap_or(&v.note);
        let mut vd = Branch::new(
            "判定",
            &v.id,
            format!("{} · {label}", v.verdict.label()),
            Some(Jump::Verdict(v.id.clone())),
        );
        vd.children = db
            .claims
            .values()
            .filter(|c| c.verdict_ids.contains(&v.id))
            .filter_map(|c| related(db, &c.id))
            .collect();
        verdicts.push(vd);
    }
    row.group("判断", "verdicts", "判定与结论", verdicts);
    row
}

fn experiment_tree(db: &Db) -> Vec<Branch> {
    let mut linked = BTreeMap::<Id, Vec<String>>::new();
    for cmp in db.comparisons.values() {
        let ids = owners(db, cmp);
        for id in &ids {
            linked
                .entry(id.clone())
                .or_default()
                .push(cmp.title.clone());
        }
    }
    let mut exps = db.experiments.values().collect::<Vec<_>>();
    exps.sort_by_key(|e| (e.seq, &e.id));
    let mut roots = exps
        .into_iter()
        .map(|e| experiment(db, &e.id, linked.remove(&e.id).unwrap_or_default()))
        .collect::<Vec<_>>();
    let mut unbound = Branch::new("归档", "independent", "尚未关联实验的版本和运行", None);
    // A version with no experiment is still a usable entry point. Conversely
    // an unassigned run must stay visible even if that version was used elsewhere.
    let mut known = BTreeSet::new();
    let mut standalone = BTreeMap::<&Id, Vec<&rc_core::Run>>::new();
    for e in db.experiments.keys() {
        known.extend(db.links.targets(e, Role::Plans));
    }
    for r in db.runs.values() {
        if db
            .links
            .sources(&r.id, Role::Uses)
            .any(|e| db.experiments.contains_key(e))
        {
            known.insert(&r.version_id);
        } else {
            standalone.entry(&r.version_id).or_default().push(r);
        }
    }
    for v in db.versions.values() {
        if evaluation_tools::is_tool(db, &v.id) { continue; }
        if let Some(rs) = standalone.remove(&v.id) {
            let mut entry = version(db, &v.id, "版本").note(format!("{} 次未关联运行", rs.len()));
            entry.children.extend(run_rows(db, rs));
            unbound.children.push(entry);
        } else if !known.contains(&v.id) {
            unbound
                .children
                .push(version(db, &v.id, "版本").note("尚未关联实验"));
        }
    }
    for (_, rs) in standalone {
        unbound.children.extend(run_rows(db, rs));
    }
    if !unbound.children.is_empty() {
        if unbound.children.iter().all(|child| child.kind == "版本") {
            unbound.title = "未分配到实验的版本".into();
        }
        unbound.open = roots.is_empty();
        unbound.note = format!("{} 条记录", unbound.children.len());
        roots.push(unbound);
    }
    roots
}

fn run_rows(db: &Db, mut rs: Vec<&rc_core::Run>) -> Vec<Branch> {
    rs.sort_by_key(|r| (r.started_at, &r.id));
    rs.into_iter()
        .enumerate()
        .map(|(i, r)| run(db, r, i + 1, None))
        .collect()
}

fn version_branch(db: &Db, vid: &str, visited: &mut BTreeSet<Id>, depth: usize) -> Branch {
    let mut row = version(db, vid, if depth == 0 { "版本" } else { "派生" });
    row.title = super::tree_names::version_caption(db, vid);
    if !visited.insert(vid.to_owned()) {
        return row;
    }
    // Build just the derivation graph. Map entries are read by the version
    // menu before the navigation projection removes non-version rows.
    row.tools = Some(version_actions::Actions::new(db, vid, &row));
    // Cross-baseline references cannot move a version out of its own baseline.
    // A cycle or very deep chain resumes in the same group via version_tree.
    if depth < 40 {
        let owner = &db.versions[vid].baseline_id;
        let mut children = db
            .versions
            .values()
            .filter(|v| v.parent_id.as_deref() == Some(vid) && &v.baseline_id == owner)
            .collect::<Vec<_>>();
        children.sort_by_key(|v| (v.created_at, &v.id));
        // Keep actual parent edges, including non-consecutive version numbers.
        let mut derived = Vec::new();
        for child in children {
            if !visited.contains(&child.id) {
                derived.push(version_branch(db, &child.id, visited, depth + 1));
            }
        }
        if !derived.is_empty() {
            row.open = true;
            derived.append(&mut row.children);
            row.children = derived;
        }
    }
    row
}

fn component_link(db: &Db, lin: &str, preferred: Option<&str>) -> Option<Branch> {
    let (v, c) = db
        .versions
        .values()
        .filter_map(|v| {
            db.snapshot_of_version(&v.id)?
                .components
                .iter()
                .find(|c| c.lineage_id == lin)
                .map(|c| (v, c))
        })
        .max_by_key(|(v, _)| (Some(v.id.as_str()) == preferred, v.created_at))?;
    let target = Jump::BaselineComponent {
        baseline_id: v.baseline_id.clone().unwrap_or_default(),
        version_id: v.id.clone(),
        lineage_id: Some(lin.into()),
    };
    Some(Branch::new(
        "组件",
        lin,
        format!("{} · {}", super::tree_names::component_name(&c.title), super::tree_names::version_title(db, &v.id)),
        Some(target),
    ))
}

fn version_tree(db: &Db) -> Vec<Branch> {
    let mut groups = BTreeMap::<Option<&Id>, Vec<&rc_core::ModelVersion>>::new();
    for v in db.versions.values() {
        let owner = v
            .baseline_id
            .as_ref()
            .filter(|id| db.baselines.contains_key(*id));
        groups.entry(owner).or_default().push(v);
    }
    let mut visited = BTreeSet::new();
    let mut add_versions = |row: &mut Branch, mut versions: Vec<&rc_core::ModelVersion>| {
        versions.sort_by_key(|v| {
            let root = v.baseline_id.as_ref().and_then(|bid| db.baselines.get(bid))
                .and_then(|m| m.root_version_id.as_ref());
            let has_parent = v
                .parent_id
                .as_ref()
                .and_then(|pid| db.versions.get(pid))
                .is_some_and(|parent| parent.baseline_id == v.baseline_id);
            (Some(&v.id) != root, has_parent, v.created_at, &v.id)
        });
        for v in versions {
            if !visited.contains(&v.id) {
                row.children.push(version_branch(db, &v.id, &mut visited, 0));
            }
        }
    };

    let mut rows = vec![];
    let mut baselines = db.baselines.values()
        .filter(|b| !evaluation_tools::is_tool_model(db, &b.id)).collect::<Vec<_>>();
    baselines.sort_by_key(|b| {
        let active = db.versions.values().filter(|v| v.baseline_id.as_ref() == Some(&b.id))
            .map(|v| v.created_at).max().unwrap_or(b.created_at);
        let has_versions = db.versions.values().any(|v|
            v.baseline_id.as_ref() == Some(&b.id) && v.parent_id.is_some());
        (!has_versions, std::cmp::Reverse(active), &b.id)
    });
    for b in baselines {
        let mut row = Branch::new(
            "基线",
            &b.id,
            super::tree_names::baseline_title(db, &b.id),
            super::tree_focus::destination(db, &b.id),
        );
        row.open = true;
        let versions = groups.remove(&Some(&b.id)).unwrap_or_default();
        row.note = if b.paper_only {
            "仅论文".into()
        } else if versions.is_empty() {
            "暂无版本".into()
        } else {
            format!("{} 个版本", versions.len())
        };
        add_versions(&mut row, versions);
        // A baseline-only map is not evidence that each version implements it.
        for map in db.method_maps.values().filter(|map| {
            map.baseline_id.as_ref() == Some(&b.id)
                && !db.versions.values().any(|v| map_for_version(map, v))
        }) {
            row.children.push(map_branch(db, map));
        }
        rows.push(row);
    }
    if let Some(versions) = groups.remove(&None) {
        let mut row = Branch::new("归档", "unassigned_versions", "待归入模型的版本", None);
        row.open = rows.is_empty();
        add_versions(&mut row, versions);
        rows.push(row);
    }
    rows
}

fn question_tree(db: &Db) -> Vec<Branch> {
    let item = |id: &str| {
        let mut row = related(db, id)?;
        if db.solutions.contains_key(id) {
            for map in db.method_maps.values().filter(|m| m.solution_ids.iter().any(|sid| sid == id)) {
                row.children.push(map_branch(db, map));
            }
        }
        Some(row)
    };
    let mut roots = vec![];
    let mut covered = BTreeSet::new();
    for q in db.questions.values() {
        let mut row = item(&q.id).unwrap();
        row.open = true;
        for id in db.links.sources(&q.id, Role::Addresses) {
            if db.experiments.contains_key(id) {
                let mut exp = exp_link(db, id);
                exp.children = participants(db, id);
                row.children.push(exp);
            } else if let Some(n) = item(id) {
                covered.insert(id);
                row.children.push(n);
            }
        }
        for role in [Role::SourcedFrom, Role::Targets, Role::Concerns] {
            for id in db.links.targets(&q.id, role) {
                let node = item(id).or_else(|| component_link(db, id, None));
                if let Some(n) = node {
                    covered.insert(id);
                    row.children.push(n.note(role.label()));
                }
            }
        }
        for role in [Role::Solves, Role::Answers] {
            for id in db.links.sources(&q.id, role) {
                if let Some(n) = item(id) {
                    covered.insert(id);
                    row.children.push(n);
                }
            }
        }
        if row.children.is_empty() {
            row.note = "尚未关联".into();
        }
        roots.push(row);
    }
    for id in db
        .phenomena
        .keys()
        .chain(db.hypotheses.keys())
        .chain(db.solutions.keys())
        .chain(db.claims.keys())
    {
        if covered.contains(id) {
            continue;
        }
        let Some(mut row) = item(id) else {
            continue;
        };
        for role in [
            Role::Tests,
            Role::Retests,
            Role::Explains,
            Role::ImplementedBy,
        ] {
            for eid in db.links.sources(id, role) {
                if db.experiments.contains_key(eid) {
                    let mut exp = exp_link(db, eid);
                    exp.children = participants(db, eid);
                    row.children.push(exp);
                } else if let Some(n) = item(eid) {
                    row.children.push(n);
                }
            }
        }
        roots.push(row);
    }
    roots
}

// Labels are computed before searching, so a filter cannot renumber a sibling.
fn distinguish_siblings(rows: &mut [Branch]) {
    let mut counts = BTreeMap::new();
    for row in rows.iter_mut() {
        if row.title.is_empty() || row.title.chars().all(char::is_numeric) {
            row.title = format!("待命名的{}", row.kind);
        }
        *counts.entry((row.kind, row.title.clone())).or_insert(0usize) += 1;
    }
    let mut seen = BTreeMap::new();
    for row in rows {
        let key = (row.kind, row.title.clone());
        if counts[&key] > 1 {
            let n = seen.entry(key).or_insert(0usize);
            *n += 1;
            row.title.push_str(&format!(" · {n:02}"));
        }
        if !row.children.is_empty() { distinguish_siblings(&mut row.children); }
    }
}

struct MiniState<'a> {
    switch_experiment_version: bool,
    palette: Palette,
    selected: Option<&'a str>,
    searching: bool,
    reveal: bool,
}

// Prefer the branch of the originating experiment when a run has several owners.
// The path uses identical expansion keys in both views.
fn find_path(
    nodes: &[Branch],
    parent: &str,
    current: &str,
    experiment: Option<&str>,
    path: &mut Vec<String>,
) -> bool {
    for item in nodes {
        let key = format!("{parent}/{}", item.key);
        path.push(key.clone());
        let wanted = match (item.experiment.as_deref(), experiment) {
            (Some(e), Some(expected)) if e == expected => None,
            _ => experiment,
        };
        if (wanted.is_none()
            && item.target.is_some()
            && (item.key.split_once(':').is_some_and(|(_, id)| id == current)
                || item.tools.as_ref().is_some_and(|tools| tools.version == current)))
            || find_path(&item.children, &key, current, wanted, path)
        {
            return true;
        }
        path.pop();
    }
    false
}

impl ProjectTree {
    fn branch_open(&mut self, key: &str, row: &Branch, searching: bool) -> bool {
        if self.search_folds.0 != self.query {
            self.search_folds.0.clone_from(&self.query);
            self.search_folds.1.clear();
        }
        !row.children.is_empty() && if searching {
            !self.search_folds.1.contains(key)
        } else {
            self.expanded.get(key).copied().unwrap_or(row.open)
        }
    }

    fn set_branch_open(&mut self, key: &str, open: bool, searching: bool) {
        if !searching {
            self.expanded.insert(key.to_owned(), open);
        } else if open {
            self.search_folds.1.remove(key);
        } else {
            self.search_folds.1.insert(key.to_owned());
        }
    }

    pub(crate) fn location(&self) -> TreeLocation {
        TreeLocation {
            progress:self.progress.open,
            filter: self.filter, recent: self.recent,
            view: self.view, model: self.model.clone(),
            query: self.query.clone(), context: self.context.clone(),
        }
    }
    pub(crate) fn restore(&mut self, location: TreeLocation) {
        self.progress.open = location.progress;
        self.filter = location.filter;
        self.recent = location.recent;
        self.view = location.view;
        self.model = location.model;
        self.query = location.query;
        self.context = location.context;
        self.mini_selection = None;
    }

    pub(crate) fn reveal_experiment(&mut self,id:&str){
        self.show_experiments();
        self.expanded.insert(format!("Experiments/实验:{id}"),true);
        self.reveal=Some(id.into());
    }
    pub(crate) fn show_experiments(&mut self) {
        self.progress.open = false;
        self.filter = desk::Filter::All;
        self.view = Some(View::Experiments);
        self.query.clear();
        self.model = None;
    }

    pub(crate) fn research_view(&self) -> bool {self.view==Some(View::Questions)}

    pub(crate) fn version_view(&self, db: &Db) -> bool {
        matches!(self.current_view(db), View::Versions | View::Components)
    }

    pub(crate) fn show_versions(&mut self) {
        self.progress.open = false;
        self.view = Some(View::Versions);
        self.query.clear();
        self.model = None;
    }

    pub(crate) fn show_model(&mut self, id: &str) {
        self.show_versions();
        self.context = None;
        self.mini_selection = None;
        self.model = Some(id.into());
        self.expanded.retain(|key, _| !key.starts_with("Versions/"));
    }

    fn current_view(&self, db: &Db) -> View {
        self.view.unwrap_or_else(|| {
            if !db.experiments.is_empty() {
                View::Experiments
            } else if !db.versions.is_empty() || !db.baselines.is_empty() {
                View::Versions
            } else if !db.runs.is_empty() {
                View::Experiments
            } else if !db.questions.is_empty()
                || !db.solutions.is_empty()
                || !db.phenomena.is_empty()
                || !db.hypotheses.is_empty()
            {
                View::Questions
            } else {
                View::Experiments
            }
        })
    }

    fn branches(&self, db: &Db, view: View) -> Vec<Branch> {
        let mut tree = match view {
            View::Experiments => experiment_tree(db),
            View::Versions | View::Components => version_tree(db),
            View::Questions => question_tree(db),
        };
        if view == View::Versions {
            if let Some(bid) = self.model.as_ref().filter(|id| db.baselines.contains_key(*id)) {
                tree.retain(|item| item.key == format!("基线:{bid}"));
            }
            // Both trees, including search results, have the same boundary.
            // An orphan version is still a version; no extra category node.
            fn lineage_only(row: &mut Branch) {
                row.children.retain_mut(|child| {
                    if !matches!(child.kind, "版本" | "派生") { return false; }
                    lineage_only(child);
                    true
                });
            }
            let mut visible = Vec::new();
            for mut row in tree {
                lineage_only(&mut row);
                if row.kind == "归档" { visible.extend(row.children); }
                else if row.kind == "基线" { visible.push(row); }
            }
            tree = visible;
            for row in &mut tree {
                if row.kind == "基线" && !row.children.is_empty() {
                    if let Some(target @ Jump::BaselineComponent { .. }) = row.target.clone() {
                        let bid = row.key["基线:".len()..].to_owned();
                        // The stored root owns the original drawing, runs and links.
                        // Present it on the model, never as a second version node.
                        if let Some(pos) = row.children.iter().position(|child| child.tools.as_ref()
                            .is_some_and(|a| tree_names::is_model_root(db, &a.version))) {
                            let mut root = row.children.remove(pos);
                            let count = tree_names::numbers(db, &bid).len();
                            row.note = if count == 0 { "尚无版本".into() } else { format!("{count} 个版本") };
                            row.tools = root.tools.take();
                            row.children.splice(pos..pos, root.children);
                        }
                        row.action("查看指标变化", target);
                        row.target = Some(Jump::ModelTree(bid));
                    }
                }
            }
        }
        // A question is an entry into its own experiments. Shared components
        // must not make an unrelated model version look like a participant.
        if view == View::Questions && !db.questions.is_empty() {
            tree.retain(|root| root.kind == "问题");
            for root in &mut tree {
                root.children.retain(|n| n.experiment.is_some());
                for child in &mut root.children { child.children.clear(); }
                root.children.sort_by_key(|n| n.experiment.as_ref().and_then(|e| db.experiments.get(e)).map(|e| e.seq));
                if root.children.is_empty() { root.note = "暂无关联实验".into(); }
            }
        }
        distinguish_siblings(&mut tree);
        let query = self.query.trim().to_lowercase();
        if !query.is_empty() {
            tree.retain_mut(|n| {
                if let Some(e) = n.experiment.as_ref().and_then(|id| db.experiments.get(id)) {
                    // Keep the whole experiment when one participant matches. Hiding
                    // the control would misrepresent a filtered experiment.
                    if n.matches_anywhere(&query) || std::iter::once(&e.purpose).chain(e.result.iter().chain(&e.design).map(|b|&b.text))
                        .any(|s|s.to_lowercase().contains(&query)) {return true;}
                }
                n.filter(&query)
            });
        } else {
            // Keep the full graph searchable. The two architecture buttons
            // already lead to diagrams and components in the unfiltered tree.
            fn compact(row: &mut Branch) {
                if let Some(tools) = &row.tools {
                    row.children.retain(|child| child.kind != "结构"
                        && !matches!(&child.target, Some(Jump::MethodNode { map_id, .. }) if tools.has_map(map_id)));
                }
                for child in &mut row.children { compact(child); }
            }
            if view == View::Experiments {
                // Unassigned records stay searchable and accessible from the
                // version tree. This view starts with experiments only.
                tree.retain(|row| row.experiment.is_some());
            }
            for row in &mut tree { compact(row); }
        }
        // Search can still find an experiment by its model, component or text.
        // The visible tree only contains measures, never the full evidence graph.
        if view==View::Experiments {
            // Put the measures used by this experiment's saved results first.
            let mut primary=BTreeMap::<Id,Vec<String>>::new();
            let mut saved=db.comparisons.values().collect::<Vec<_>>();
            saved.sort_by_key(|c|(c.created_at,&c.id));
            for c in saved{
                if let Some((_,ev))=c.right.first().and_then(|e|db.find_eval(e)){
                    for owner in owners(db,c) {
                        let list=primary.entry(owner).or_default();
                        if !list.contains(&ev.metric){list.push(ev.metric.clone());}
                    }
                }
            }
            for row in &mut tree {
                let Some(id)=row.experiment.as_deref() else {continue};
                row.target=Some(Jump::ExperimentResults(id.into()));
                row.children=super::cards::metric_groups(db,id,None).into_iter().map(|(metric,n)| {
                    let title=super::comparisons::metric_label(&metric);
                    Branch::new("指标",&metric,title,Some(Jump::ExperimentMetric {
                        experiment:id.into(),metric:metric.clone()
                    })).note(format!("{n} 条评测"))
                }).collect();
                if let Some(order)=primary.get(id){
                    row.children.sort_by_key(|r|order.iter().position(|k|r.key.strip_prefix("指标:")==Some(k.as_str())).unwrap_or(usize::MAX));
                }
            }
        } else if view==View::Questions {
            for root in &mut tree {
                for child in &mut root.children {
                    if let Some(e)=&child.experiment {
                        child.children.clear();
                        child.target=Some(Jump::ExperimentResults(e.clone()));
                    }
                }
            }
        }
        tree
    }

    // Runs no longer occupy a level in the experiment tree. Keep the exact
    // experiment the user came from highlighted, including for shared runs.
    fn match_experiment<'a>(&'a self,db:&'a Db,current:&'a str)->&'a str{
        let run=db.runs.get(current).or_else(||db.find_eval(current).map(|(r,_)|r));
        if let Some(run)=run{
            if let Some(e)=self.context.as_deref().filter(|e|db.links.find(e,Role::Uses,&run.id).is_some()){return e;}
            if let Some(e)=db.links.sources(&run.id,Role::Uses).find(|e|db.experiments.contains_key(*e)){return e;}
        }
        current
    }

    /// The sidebar reuses the overview's branch keys. Only scroll position and
    /// the last automatic reveal are local to the compact view.
    pub(crate) fn mini(&mut self, ui: &mut Ui, db: &Db, current: Option<&str>, stay_on_experiments: bool) -> Option<Jump> {
        let mut jump = None;
        let project = db.project.as_ref()?;
        let mut view = self.current_view(db);
        if view==View::Components {view=View::Versions;}
        theme::segmented_bar(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for (mode, title) in [
                    (View::Experiments, "实验树"),
                    (View::Versions, "版本树"),
                    (View::Questions, "研究问题"),
                ] {
                    if theme::compact_segment(ui, view == mode, title).clicked() {
                        view = mode;
                        self.view = Some(view);
                        self.query.clear();
                        self.model = None;
                        if view == View::Versions {
                            self.expanded.retain(|key, _| !key.starts_with("Versions/"));
                        }
                    }
                }
            });
        });
        ui.add_space(3.);
        ui.horizontal(|ui| {
            let clear = !self.query.is_empty();
            let reserve = if clear { 94. } else { 55. };
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("搜索当前树")
                    .desired_width((ui.available_width() - reserve).max(42.)),
            );
            self.add_menu(ui, db, &mut jump, true);
            if clear && ui.small_button("清空").clicked() {
                self.query.clear();
            }
        });
        // The full tree can isolate one model. Keep all models in reach here.
        let model = self.model.take();
        let tree = self.branches(db, view);
        self.model = model;
        let searching = !self.query.trim().is_empty();
        let root = format!("{view:?}");
        let current=current.map(|id|if view==View::Experiments {self.match_experiment(db,id)}else{id}).map(str::to_owned);
        let current=current.as_deref();
        let selection = current.map(|id| (view, id.to_owned(), self.context.clone()));
        let reveal = !searching && selection != self.mini_selection;
        self.mini_selection = if searching { None } else { selection };
        let selected = current.and_then(|id| {
            let mut path = Vec::new();
            let found = find_path(&tree, &root, id, self.context.as_deref(), &mut path)
                || find_path(&tree, &root, id, None, &mut path);
            if !found {
                return None;
            }
            let key = path.pop();
            if reveal {
                for parent in path {
                    self.expanded.insert(parent, true);
                }
            }
            key
        });
        let height = ui.available_height().max(1.);
        egui::ScrollArea::vertical()
            .id_salt(("mini_project_tree", &project.id, view, searching))
            .auto_shrink([false, false])
            .min_scrolled_height(1.)
            .max_height(height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                let p = Palette::from_ui(ui);
                let header=ui.cursor().top();
                if tree.is_empty() {
                    ui.weak(if searching {
                        "无匹配记录"
                    } else {
                        "暂无记录"
                    });
                }
                let state = MiniState {
                    switch_experiment_version: view==View::Versions && stay_on_experiments,
                    palette: p,
                    selected: selected.as_deref(),
                    searching,
                    reveal,
                };
                let mut y = header;
                for branch in &tree {
                    let rect = self.mini_row(ui, &state, branch, &root, 1, None, &mut jump);
                    if view==View::Questions{connector(ui,rect.left()-9.,y,rect,&state.palette);}
                    y = rect.center().y;
                }
            });
        jump
    }

    fn mini_row(
        &mut self,
        ui: &mut Ui,
        state: &MiniState<'_>,
        item: &Branch,
        parent: &str,
        depth: usize,
        origin: Option<&str>,
        jump: &mut Option<Jump>,
    ) -> Rect {
        let p = &state.palette;
        let key = format!("{parent}/{}", item.key);
        let exp = item.experiment.as_deref().or(origin);
        let has_children = !item.children.is_empty();
        let searching = state.searching && !parent.starts_with("Experiments");
        let mut open = self.branch_open(&key, item, searching);
        let selected = state.selected == Some(key.as_str());
        // Wrap long participant names so the version suffix stays visible.
        let width = ui.available_width();
        let main_experiment=parent=="Experiments" && item.experiment.is_some();
        let in_lineage = parent.starts_with("Versions");
        let inset = if main_experiment {0.} else if in_lineage {
            (depth.saturating_sub(1) as f32 * 12.).min(width * 0.28)
        } else {(depth as f32 * 14.).min(width * 0.28)};
        let color = if selected { p.flow } else { p.ink };
        let mut job = egui::text::LayoutJob::default();
        let compare_width = 0.;
        job.wrap.max_width = (width - inset - 22. - compare_width).max(1.);
        job.wrap.max_rows = if item.experiment.is_some() || item.tools.is_some() || item.kind == "基线" { 2 } else { 1 };
        job.wrap.break_anywhere = true;
        let hint = item.label();
        if item.target.is_some() && !main_experiment && (!in_lineage || item.label()=="模型") {
            job.append(
                &format!("{hint}  "),
                0.,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(11.),
                    color: if selected { p.flow } else { p.muted },
                    ..Default::default()
                },
            );
        }
        job.append(
            &item.display_title().replace(['\n', '\r'], " "),
            0.,
            egui::TextFormat {
                font_id: egui::FontId::proportional(13.),
                color,
                ..Default::default()
            },
        );
        let suffix = item.tools.as_ref().and_then(|a| a.role.clone());
        if let Some(suffix) = suffix {
            job.append(&format!("  {suffix}"), 0., egui::TextFormat {
                font_id: egui::FontId::proportional(11.), color: p.muted, ..Default::default()
            });
        }
        let galley = ui.painter().layout_job(job);
        let (mut rect, _) = ui.allocate_exact_size(
            vec2(width, (galley.size().y + 8.).max(30.)), egui::Sense::hover()
        );
        rect.min.x += inset;
        if selected && state.reveal {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        if ui.is_rect_visible(rect) {
            let id = ui.scope_id().with(&key);
            let mut arrow = rect;
            arrow.max.x = (rect.left() + 18.).min(rect.right());
            let mut text = rect;
            text.min.x = arrow.right();
            text.max.x = (rect.right() - compare_width).max(text.left());
            let mut toggle = false;
            if has_children {
                toggle = ui
                    .interact(arrow, id.with("toggle"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if open { "收起分支" } else { "展开分支" })
                    .clicked();
            }
            let sense = if item.target.is_some() || has_children {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let mut response = ui.interact(text, id.with("title"), sense);
            if sense.senses_click() {
                response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if selected || response.hovered() {
                ui.painter().rect_filled(
                    Rect::from_min_max(rect.min, pos2(text.right(), rect.bottom())),
                    6,
                    if selected {
                        p.flow_bg
                    } else {
                        p.line.gamma_multiply(0.38)
                    },
                );
            }
            if has_children {
                ui.painter().text(
                    arrow.center(),
                    egui::Align2::CENTER_CENTER,
                    if open { "▾" } else { "▸" },
                    egui::FontId::proportional(13.),
                    p.muted,
                );
            } else {
                ui.painter().circle_filled(
                    arrow.center(),
                    2.3,
                    if selected { p.flow } else { p.subtle },
                );
            }
            let detail = if item.note.is_empty() {
                format!("{} · {}", item.label(), item.title)
            } else {
                format!("{} · {}\n{}", item.label(), item.title, item.note)
            };
            let response = response.on_hover_text(if state.switch_experiment_version && item.tools.is_some() {
                format!("{detail}\n查看它参与的实验")
            } else if item.label() == "模型" {
                format!("{detail}\n点击查看版本树")
            } else if item.experiment.is_some() {
                format!("{detail}\n点击查看实验结果，右键管理实验")
            } else { detail });
            let mut dest = None;
            if response.clicked() {
                if item.toggles_on_click() { toggle = true; }
                else if state.switch_experiment_version && item.tools.is_some() {
                    dest = item.tools.as_ref().map(|tools| Jump::VersionExperiments(tools.version.clone()));
                } else { dest = item.target.clone(); }
            }
            if matches!(dest, Some(Jump::ModelTree(_))) {
                // A previously collapsed descendant must not hide a later version.
                let prefix = format!("{key}/");
                self.expanded.retain(|k, _| !k.starts_with(&prefix));
                open = true;
                self.set_branch_open(&key, true, state.searching);
            }
            if !item.actions.is_empty() || item.tools.is_some() {
                response.context_menu(|ui| {
                    if let Some(tools) = &item.tools { tools.menu(ui, &mut dest); }
                    for (name, target) in &item.actions {
                        if ui.button(name).clicked() {
                            dest = Some(target.clone());
                            ui.close();
                        }
                    }
                });
            }
            if let Some(target) = dest {
                self.context = exp.map(str::to_owned);
                *jump = Some(target);
            }
            if toggle {
                open = !open;
                self.set_branch_open(&key, open, searching);
            }
            let at = pos2(text.left(), text.center().y - galley.size().y / 2.);
            ui.painter()
                .with_clip_rect(text.intersect(ui.clip_rect()))
                .galley(at, galley, color);
        }
        let bottom = rect.bottom();
        if open {
            let mut y = bottom;
            let x = rect.left() + 7.;
            let limit=if main_experiment {3}else{usize::MAX};
            for child in item.children.iter().take(limit) {
                let sub = self.mini_row(ui, state, child, &key, depth + 1, exp, jump);
                if sub.left() > x + 1. {
                    let line = Stroke::new(1., p.muted.gamma_multiply(0.42));
                    ui.painter()
                        .line_segment([pos2(x, y), pos2(x, sub.center().y)], line);
                    ui.painter()
                        .line_segment([pos2(x, sub.center().y), sub.left_center()], line);
                }
                y = sub.center().y;
            }
            if main_experiment && item.children.len()>limit {
                ui.horizontal(|ui|{
                    ui.add_space(26.);
                    desk::other_metrics(ui,item,jump);
                });
            }
        }
        rect
    }

    pub(crate) fn locate_component(&mut self,version:Id,part:Option<Id>){
        self.show_components(Some(version));
        self.catalog.part=part;
        self.catalog.reveal=true;
    }
    pub(crate) fn show_components(&mut self,id:Option<Id>){
        self.progress.open=false;
        self.view=Some(View::Components);
        self.catalog.version=id;
        self.query.clear();
    }

    #[cfg(test)]
    pub fn show(&mut self, ui: &mut Ui, db: &Db) -> Option<Jump> {
        self.home(ui,db,None)
    }

    pub(crate) fn home(&mut self, ui: &mut Ui, db: &Db,root:Option<&std::path::Path>) -> Option<Jump> {
        let project = db.project.as_ref()?;
        let p = Palette::from_ui(ui);
        let mut jump = None;
        let mut view = self.current_view(db);
        theme::card_frame(&p)
            .inner_margin(egui::Margin::symmetric(16, 13))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 342.).max(140.);
                    ui.allocate_ui_with_layout(
                        vec2(w, 36.),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(theme::text(&project.name, 21.).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&project.name);
                            if ui.available_width() > 195. {
                                ui.add_space(10.);
                                badge(
                                    ui,
                                    &format!("{} 项实验", db.experiments.len()),
                                    p.flow,
                                    p.flow_bg,
                                );
                                badge(
                                    ui,
                                    &format!("{} 次运行", db.runs.len()),
                                    p.muted,
                                    p.bg,
                                );
                                badge(
                                    ui,
                                    &format!(
                                        "{} 个模型",
                                        db.baselines
                                            .keys()
                                            .filter(|id| !evaluation_tools::is_tool_model(db, id))
                                            .count()
                                    ),
                                    p.muted,
                                    p.bg,
                                );
                            }
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (label, edit) = if !self.progress.open && view == View::Versions {
                            ("＋ 新建模型", Edit::Model)
                        } else if self.progress.open {
                            ("＋ 新建实验", self.progress.new_experiment())
                        } else {
                            ("＋ 新建实验", Edit::Experiment(None))
                        };
                        if theme::primary_button_sized(ui, label, vec2(108., 33.)).clicked() {
                            jump = Some(Jump::EditTree(edit));
                        }
                        if let Some(target) = super::experiment_scope::compare_button(ui, db, None)
                        {
                            jump = Some(target);
                        }
                    });
                });
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    theme::segmented_bar(ui, |ui| {
                        if theme::segment(ui, self.progress.open, "研究进展").clicked() {
                            self.progress.open = true;
                            self.context = None;
                        }
                        for (mode, label) in [
                            (View::Experiments, "实验树"),
                            (View::Versions, "版本树"),
                            (View::Components, "组件"),
                            (View::Questions, "研究问题"),
                        ] {
                            if theme::segment(ui, !self.progress.open && view == mode, label)
                                .clicked()
                            {
                                view = mode;
                                self.progress.open = false;
                                self.view = Some(view);
                                self.query.clear();
                                self.model = None;
                                if view == View::Versions {
                                    self.expanded.retain(|key, _| !key.starts_with("Versions/"));
                                }
                            }
                        }
                    });
                    if self.progress.open {
                        return;
                    }
                    ui.add_space(4.);
                    if view == View::Versions {
                        self.model_picker(ui, db);
                    }
                    if view == View::Components {
                        self.catalog.selector(ui, db);
                    }
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text(match view {
                                View::Components => "搜索组件、作用或源码",
                                View::Experiments => "搜索实验、版本或结果",
                                View::Versions => "搜索模型或版本",
                                View::Questions => "搜索问题或实验",
                            })
                            .desired_width(184.),
                    );
                    if ui.memory(|m| m.top_modal_layer().is_none())
                        && ui
                            .input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
                    {
                        search.request_focus();
                    }
                    if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.query.clear();
                    }
                    search.on_hover_text("⌘F 搜索当前列表，Esc 清空搜索");
                    if !self.query.is_empty() && theme::chip_button(ui, "清空").clicked() {
                        self.query.clear();
                    }
                    if view == View::Experiments {
                        self.filter.picker(ui);
                        if theme::segment(ui, self.recent, "最近更新")
                            .on_hover_text("按实验记录的更新时间排序，再点一次恢复编号顺序")
                            .clicked()
                        {
                            self.recent = !self.recent;
                        }
                    }
                    if view == View::Components {
                        return;
                    }
                    self.add_menu(ui, db, &mut jump, false);
                });
            });
        ui.add_space(10.);
        if self.progress.open {return jump;}
        if view == View::Components{
            if let Some(target)=self.catalog.show(ui,db,&mut self.query,root){
                self.context=None;
                return Some(target);
            }
            return jump;
        }
        let tree = self.branches(db, view);
        let searching = !self.query.trim().is_empty();
        if view == View::Experiments {
            self.desk(ui,db,&tree,&mut jump);
            return jump;
        }
        egui::ScrollArea::vertical().id_salt(("project_tree",&project.id,view,self.model.clone(),!searching)).auto_shrink([false,false]).show(ui,|ui|{
            let root = ui.available_rect_before_wrap();
            if tree.is_empty(){
                ui.add_space(18.);
                ui.strong(if searching {"没有匹配的分支，可以清空搜索或切换视角。"}else{match view{
                    View::Components=>"暂无组件。",
                    View::Experiments=>"点「新建实验」记录要验证的问题。",
                    View::Questions=>"尚无问题或假设。可从「记录现象与异常」或「提出假设与方案」开始。",
                    View::Versions=>"点「新建模型」开始。第一次改进从 v1 开始。",
                }});
            }
            let mut y=root.top();
            for item in tree{
                let rect=self.render(ui,&item,&format!("{view:?}"),0,None,&mut jump,searching);
                connector(ui,root.left()+13.,y,rect,&p);
                y=rect.center().y;
            }
            ui.add_space(12.);
        });
        jump
    }

    fn render(
        &mut self,
        ui: &mut Ui,
        item: &Branch,
        parent: &str,
        depth: usize,
        origin: Option<&str>,
        jump: &mut Option<Jump>,
        searching: bool,
    ) -> Rect {
        let key = format!("{parent}/{}", item.key);
        let exp = item.experiment.as_deref().or(origin);
        let searching = searching && !parent.starts_with("Experiments/实验:");
        if item.tools.is_some() {
            return self.version_row(ui,item,&key,depth,exp,jump,searching);
        }
        let mut open = self.branch_open(&key, item, searching);
        let has_children = !item.children.is_empty();
        let p = Palette::from_ui(ui);
        let first = depth == 0 && origin.is_none();
        let tone = match item.kind {
            "实验" | "版本" | "派生" | "基线" | "架构图" | "流程图" | "架构＋流程" => {
                (p.flow, p.flow_bg)
            }
            "结果" | "比较" | "共享比较" => (
                if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(101, 212, 188)
                } else {
                    egui::Color32::from_rgb(6, 114, 93)
                },
                p.ok.gamma_multiply(0.11),
            ),
            "计划" | "其他" => (p.warn, p.warn_bg),
            "问题" | "假设" | "判定" | "判断" | "方案" | "结论" => (p.hyp, p.hyp_bg),
            _ => (p.muted, p.bg),
        };
        let mut toggle = false;
        let mut dest = None;
        let pad = ((depth + usize::from(origin.is_none())) * 26)
            .min((ui.available_width() * 0.43) as usize)
            .min(126) as i8;
        ui.add_space(if first { 9. } else { 2. });
        let mut rect = ui
            .push_id(&key, |ui| {
                let box_frame = if first {
                    Frame::new()
                        .stroke(Stroke::new(1., p.line))
                        .fill(p.panel)
                        .corner_radius(10)
                        .inner_margin(10)
                } else {
                    Frame::new().inner_margin(egui::Margin::symmetric(6, 4))
                };
                box_frame
                    .outer_margin(egui::Margin {
                        left: pad,
                        ..Default::default()
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if has_children {
                                if ui
                                    .add(
                                        egui::Button::new(if open { "▾" } else { "▸" })
                                            .frame(false)
                                            .min_size(vec2(16., 20.)),
                                    )
                                    .on_hover_text(if open {
                                        "收起分支"
                                    } else {
                                        "展开分支"
                                    })
                                    .clicked()
                                {
                                    toggle = true;
                                }
                            } else {
                                // Reserve the chevron column for leaf rows too.
                                ui.allocate_exact_size(vec2(16., 20.), egui::Sense::hover());
                            }
                            if matches!(item.target, Some(Jump::ModelTree(_))) {
                                if ui.add(egui::Button::new(theme::text("模型", theme::META).color(tone.0))
                                    .fill(tone.1).corner_radius(6)).on_hover_text("查看模型和版本树").clicked() {
                                    dest = item.target.clone();
                                }
                            } else {
                                badge(ui, item.label(), tone.0, tone.1);
                            }
                            let label = theme::text(
                                item.display_title(),
                                if first { theme::TITLE } else { theme::BODY },
                            )
                            .strong()
                            .color(p.ink);
                            if item.toggles_on_click() {
                                if ui.add(egui::Button::new(label).frame(false).min_size(vec2(42., 23.)))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(if open { "收起分支" } else { "展开分支" }).clicked() {
                                    toggle = true;
                                }
                            } else if let Some(target) = &item.target {
                                if ui
                                    .add(egui::Button::new(label).frame(false).min_size(vec2(42., 23.)))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(match target {
                                        Jump::VersionMap { .. } => "打开这一版的方法流程".to_owned(),
                                        Jump::VersionDetails(_) => "还没有图，查看版本记录".to_owned(),
                                        Jump::ModelTree(_) => "查看这个模型的版本树".to_owned(),
                                        Jump::ExperimentResults(_) => "查看实验结果".to_owned(),
                                        Jump::Experiment(_) => "查看实验详情".to_owned(),
                                        Jump::BaselineComponent { version_id, .. } if version_id.is_empty() => {
                                            "查看这个模型的版本线和每次改动".to_owned()
                                        }
                                        Jump::BaselineComponent { .. } => {
                                            "查看版本结构、相关版本和实验".to_owned()
                                        }
                                        Jump::Comparison(_) => {
                                            "在独立窗口中打开这组比较".to_owned()
                                        }
                                        _ => format!("查看{} · {}", item.kind, item.title),
                                    })
                                    .clicked()
                                {
                                    dest = Some(target.clone());
                                }
                            } else {
                                ui.label(label);
                            }
                            if let Some(experiment) = &item.experiment {
                                if ui.small_button("对比").on_hover_text("将实验放入比较画布").clicked() {
                                    dest=Some(Jump::CompareExperiments(vec![experiment.clone()]));
                                }
                                ui.menu_button("···",|ui|desk::more(ui,experiment,&mut dest));
                            }
                            if !item.note.is_empty() {
                                ui.label(theme::text(&item.note, theme::SMALL).color(p.muted));
                            }
                            let mut other = item.actions.iter().filter(|(_, target)| item.experiment.is_none() && !matches!(target, Jump::EditExperimentLinks(_) | Jump::Experiment(_))).peekable();
                            if other.peek().is_some() {
                                ui.menu_button("···", |ui| {
                                    for (name, target) in other {
                                        if ui.button(name).clicked() {
                                            dest = Some(target.clone());
                                            ui.close();
                                        }
                                    }
                                }).response.on_hover_text(format!("{}操作", item.kind));
                            }
                        });
                    })
                    .response
                    .rect
            })
            .inner;
        // egui includes the outer margin in Frame responses; connect the visible card.
        rect.min.x += f32::from(pad);
        if let Some(target) = dest {
            self.context = exp.map(str::to_owned);
            *jump = Some(target);
        }
        if toggle {
            open = !open;
            self.set_branch_open(&key, open, searching);
        }
        if open {
            let mut y = rect.bottom();
            for child in &item.children {
                let sub = self.render(ui, child, &key, depth + 1, exp, jump, searching);
                if sub.left() > rect.left() + 16. {
                    connector(ui, rect.left() + 14., y, sub, &p);
                }
                y = sub.center().y;
            }
        }
        rect
    }
}

fn connector(ui: &Ui, x: f32, from: f32, row: Rect, p: &Palette) {
    let y = row.center().y;
    let end = row.left() - 2.;
    if end <= x {
        return;
    }
    let stroke = Stroke::new(1.4, p.muted.gamma_multiply(0.48));
    ui.painter()
        .line_segment([pos2(x, from), pos2(x, y)], stroke);
    ui.painter()
        .line_segment([pos2(x, y), pos2(end, y)], stroke);
    ui.painter().circle_filled(pos2(x, y), 2.3, p.flow);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Link, Store};
    use super::super::experiment_scope::version_name;

    fn experiment46_click(
        ctx: &egui::Context,
        tree: &mut ProjectTree,
        db: &Db,
        mini: bool,
        label: &str,
    ) -> Option<Jump> {
        let mut frame = |events| {
            let mut jump = None;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO, vec2(if mini { 260. } else { 1250. }, 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let action = if mini { tree.mini(ui, db, None, false) } else { tree.show(ui, db) };
                    if action.is_some() { jump = action; }
                },
            );
            (output, jump)
        };
        // Allow popup placement and font sizes to settle before hit-testing.
        frame(vec![]);
        let (output, _) = frame(vec![]);
        let pos = output.shapes.iter().rev().find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else { return None };
            assert!(!t.galley.text().contains("比较明细"));
            let rect = Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
            (rect.is_positive() && (t.galley.text() == label ||
                (mini && t.galley.text().starts_with(label)))).then(|| rect.center())
        }).unwrap_or_else(|| panic!("找不到可见的「{label}」"));
        frame(vec![egui::Event::PointerMoved(pos)]);
        let click = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed,
            modifiers: egui::Modifiers::default(),
        };
        frame(vec![click(true)]);
        frame(vec![click(false)]).1
    }

    #[test]
    fn version46_overview_and_mini_reach_exact_architectures_and_edits() {
        let temp = tempfile::tempdir().unwrap();
        let (_, mut db) = Store::init_project(temp.path(), "项目树").unwrap();
        let (cmd, _, _, _) = super::super::baselines::new_model(&db, "稠密检索", false);
        let mut history = crate::history::History::default();
        history.submit(&Store::new(temp.path()), &mut db, cmd).unwrap();
        let vid = db.versions.keys().next().unwrap().clone();
        let map = db.method_maps.keys().next().unwrap().clone();
        for mini in [false, true] {
            let ctx = egui::Context::default();
            let mut tree = ProjectTree::default();
            assert_eq!(tree.current_view(&db), View::Versions);
            let mut click = |name| experiment46_click(&ctx, &mut tree, &db, mini, name);
            if mini {
                assert_eq!(click("模型  稠密检索"), Some(Jump::ModelTree(db.baselines.keys().next().unwrap().clone())));
            } else {
                let bid = db.baselines.keys().next().unwrap();
                assert_eq!(click("稠密检索"), Some(Jump::ModelTree(bid.clone())));
                assert_eq!(click("模型"), Some(Jump::ModelTree(bid.clone())));
                assert_eq!(click("···"),None);
                assert_eq!(click("方法流程"), Some(Jump::VersionMap { version: vid.clone(), map: map.clone() }));
                assert_eq!(click("···"),None);
                assert!(matches!(click("实现架构"), Some(Jump::BaselineComponent {version_id, ..}) if version_id == vid));
                assert_eq!(click("···"),None);
                assert_eq!(click("修改关系"), Some(Jump::EditTree(Edit::Relations(vid.clone()))));
                assert_eq!(click("···"),None);
                assert_eq!(click("新建改进版"), Some(Jump::EditTree(Edit::Version(vid.clone()))));
                assert_eq!(click("···"),None);
                assert_eq!(click("新建实验"), Some(Jump::EditTree(Edit::Experiment(Some(vid.clone())))));
            }
            assert_eq!(click(if mini {"＋"}else{"更多 ▾"}), None);
            assert_eq!(click("模型"), Some(Jump::EditTree(Edit::Model)));
        }
    }

    #[test]
    fn version46_create_version_and_link_existing_experiment_in_dialogs() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "手动编辑").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let ctx = egui::Context::default();
        let mut tree = ProjectTree::default();
        let mut history = crate::history::History::default();
        let mut click = |tree: &mut ProjectTree, db: &mut Db, text: &str| {
            let mut frame = |events| ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1120., 960.))),
                events, ..Default::default()
            }, |ui| tree.show_editor(ui.ctx(), db, &store, &mut history));
            frame(vec![]);
            frame(vec![]);
            let painted = frame(vec![]);
            let pos = painted.shapes.iter().find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {return None};
                let rect = Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
                (rect.is_positive() && t.galley.text().contains(text)).then(|| rect.center())
            }).unwrap_or_else(|| {
                let labels: Vec<_> = painted.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text(), t.pos, s.clip_rect)), _ => None,
                }).collect();
                panic!("未显示 {text} / {labels:?}")
            });
            frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true,false] {
                frame(vec![egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,
                    pressed,modifiers:egui::Modifiers::default()}]);
            }
        };
        let before = db.versions.keys().cloned().collect::<BTreeSet<_>>();
        tree.start_edit(Edit::Version("mv_a0".into()));
        click(&mut tree, &mut db, "创建版本");
        assert!(tree.editor.is_none());
        let vid = db.versions.keys().find(|id| !before.contains(*id)).unwrap().clone();
        let eid = db.experiments.values().min_by_key(|e| e.seq).unwrap().id.clone();
        let name = experiment_name(&db, &eid);
        tree.start_edit(Edit::Relations(vid.clone()));
        click(&mut tree, &mut db, &name);
        click(&mut tree, &mut db, "保存关系");
        assert!(tree.editor.is_none());
        let loaded = store.load().unwrap().0;
        assert_eq!(loaded.versions[&vid].parent_id.as_deref(), Some("mv_a0"));
        assert!(loaded.links.find(&eid, Role::Plans, &vid).is_some());
        assert!(!loaded.runs.values().any(|r| r.version_id == vid));
    }

    #[test]
    fn nav49_versions_stay_under_their_actual_parents_and_open_the_correct_drawing() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path(), "版本导航").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut tree = ProjectTree::default();
        for (id, label) in [("mv_a0", "v0"), ("mv_a1", "v1 · q"), ("mv_a2", "v4"), ("mv_a2_abl", "新派生版本")] {
            db.versions.get_mut(id).unwrap().label = Some(label.into());
        }
        tree.show_model("bl_dense");
        let displayed = tree.branches(&db, View::Versions);
        let model = &displayed[0];
        assert_eq!(model.children.iter().filter(|v| v.tools.is_some()).count(), 2);
        assert!(model.open && model.label() == "模型" && model.title == "DenseRAG");
        assert_eq!(model.tools.as_ref().unwrap().version, "mv_a0");
        let kids = model.children.iter().filter(|v| v.tools.is_some()).collect::<Vec<_>>();
        assert_eq!(kids.iter().map(|v| v.title.as_str()).collect::<Vec<_>>(), ["v1 · q", "v4"]);
        assert!(kids[1].open);
        assert_eq!(kids[1].children[0].title, "v5");
        assert_eq!(kids[1].children[0].target, architecture(&db, "mv_a2_abl"));
        assert_eq!(kids[0].target, architecture(&db, "mv_a1"));
        for mini in [false, true] {
            let ctx = egui::Context::default();
            let label = "v1 · q";
            assert_eq!(experiment46_click(&ctx, &mut tree, &db, mini, label), architecture(&db, "mv_a1"));
        }
    }

    #[test]
    fn experiment46_one_version_one_row_and_no_nested_groups_or_wrong_component() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "共用组件").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut e = db.experiments.values().next().unwrap().clone();
        e.id = "exp_only".into();
        db.put(e);
        let mut newer = db.versions["mv_a0"].clone();
        newer.id = "mv_untested".into();
        newer.created_at += 100_000_000;
        newer.parent_id = Some("mv_a0".into());
        db.put(newer);
        let mut r = db.runs["run_a0"].clone();
        r.id = "run_copy".into();
        db.put(r);
        let q = db.questions.keys().next().unwrap().clone();
        db.links.insert(Link::new("exp_only", Role::Addresses, &q)).unwrap();
        if db.links.find(&q, Role::Concerns, "lin_a_ret").is_none() {
            db.links.insert(Link::new(&q, Role::Concerns, "lin_a_ret")).unwrap();
        }
        for (run, role) in [("run_a0", RunRole::Control), ("run_copy", RunRole::Treatment)] {
            db.links.insert(Link::uses("exp_only", run, role)).unwrap();
        }
        let exp = experiment(&db, "exp_only", vec![]);
        assert_eq!(exp.children.iter().filter(|n| n.label()=="模型").count(), 1);
        assert_eq!(exp.children.iter().filter(|n| n.label()=="版本").count(), 0);
        assert_eq!(exp.children[0].title, "DenseRAG");
        let v = &exp.children[0];
        assert_eq!(v.target, Some(Jump::ModelTree("bl_dense".into())));
        assert_eq!(v.children.iter().filter(|n| n.kind=="运行").count(), 2);
        let question = exp.children.iter().find(|n| n.kind=="问题").unwrap();
        let component = question.children.iter().find(|n| n.key == "组件:lin_a_ret").unwrap();
        assert!(matches!(&component.target, Some(Jump::BaselineComponent {version_id, ..}) if version_id=="mv_a0"));
        let displayed = ProjectTree::default().branches(&db, View::Experiments);
        assert!(displayed.iter().all(|n| n.label()=="实验"));
        let shown = displayed.iter().find(|n| n.experiment.as_deref() == Some("exp_only")).unwrap();
        assert!(!shown.children.is_empty());
        assert!(shown.children.iter().all(|n| n.kind=="指标" && n.children.is_empty()));
        assert_eq!(shown.target,Some(Jump::ExperimentResults("exp_only".into())));
    }

    #[test]
    fn experiment50_imported_run_titles_and_large_experiment_lists() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "运行标题").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let r = db.runs.get_mut("run_a0").unwrap();
        r.started_at = 0;
        r.params = serde_json::json!({"record_title": "  雨天远距离检测  ", "seed_recorded": false});
        assert_eq!(run(&db, &db.runs["run_a0"], 1, None).title, "雨天远距离检测");
        db.runs.get_mut("run_a0").unwrap().params["record_title"] = serde_json::json!("  ");
        assert_eq!(run(&db, &db.runs["run_a0"], 1, None).title, "第 1 次 · 时间未登记");
        let mut exp = db.experiments["exp_verify"].clone();
        db.experiments.clear();
        for n in 1..=5 {
            exp.id = format!("exp_list_{n}");
            exp.seq = n;
            exp.title = format!("分组实验 {n}");
            db.put(exp.clone());
            db.links.insert(Link::uses(&exp.id, "run_a0", RunRole::Control)).unwrap();
            let rows = experiment_tree(&db);
            assert!(rows.iter().filter(|row| row.experiment.is_some()).all(|row| !row.open));
        }
        for mini in [false, true] {
            let ctx = egui::Context::default();
            let mut tree = ProjectTree { view: Some(View::Experiments), ..Default::default() };
            let title="分组实验 1";
            assert_eq!(experiment46_click(&ctx,&mut tree,&db,mini,title),Some(Jump::ExperimentResults("exp_list_1".into())));
            assert!(tree.expanded.is_empty());
            assert_eq!(experiment46_click(&ctx,&mut tree,&db,mini,"▸"),None);
            assert!(tree.expanded.values().any(|o|*o));
            assert_eq!(experiment46_click(&ctx,&mut tree,&db,mini,"▾"),None);
            assert!(tree.expanded.values().all(|o|!*o));
        }
    }

    #[test]
    fn result_titles_open_results_and_arrows_only_expand_metrics_when_filtered() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "实验展开").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut exp = db.experiments.values().next().unwrap().clone();
        exp.id = "exp_click".into();
        exp.seq = 101;
        exp.title = "验证展开".into();
        db.put(exp);
        db.links.insert(Link::uses("exp_click", "run_a0", RunRole::Control)).unwrap();
        let q = db.questions.keys().next().unwrap().clone();
        db.links.insert(Link::new("exp_click", Role::Addresses, &q)).unwrap();
        for mini in [false, true] {
            let title = if mini { "实验  验证展开" } else { "验证展开" };
            for view in [View::Experiments, View::Questions] {
                let ctx = egui::Context::default();
                let mut tree = ProjectTree {
                    view: Some(view), model: Some("bl_dense".into()),
                    context: Some("exp_verify".into()), query: "验证展开".into(),
                    ..Default::default()
                };
                let trigger=if mini && view==View::Experiments {"验证展开"}else{title};
                assert_eq!(experiment46_click(&ctx,&mut tree,&db,mini,trigger),
                    Some(Jump::ExperimentResults("exp_click".into())));
                assert!(tree.search_folds.1.is_empty());
                assert!(tree.expanded.is_empty());
                assert_eq!(tree.current_view(&db), view);
                assert_eq!(tree.model.as_deref(), Some("bl_dense"));
                assert_eq!(tree.context.as_deref(), Some("exp_click"));
                assert_eq!(tree.query,"验证展开");
                if view==View::Experiments{
                    assert_eq!(experiment46_click(&ctx,&mut tree,&db,mini,"▸"),None);
                    assert!(tree.expanded.values().any(|v|*v));
                    assert_eq!(experiment46_click(&ctx,&mut tree,&db,mini,"▾"),None);
                    assert!(tree.expanded.values().all(|v|!*v));
                }
            }
            // Searches and expanding the entire model must both stay pure.
            let mut versions = ProjectTree::default();
            versions.show_model("bl_dense");
            let rows = versions.branches(&db, View::Versions);
            fn assert_lineage(rows: &[Branch]) {
                for row in rows {
                    assert!(matches!(row.label(), "模型" | "版本"), "{}",row.title);
                    assert!(row.experiment.is_none());
                    assert_lineage(&row.children);
                }
            }
            assert_lineage(&rows);
            versions.query = "验证展开".into();
            assert!(versions.branches(&db, View::Versions).is_empty());
            versions.query = "denserag".into();
            assert_lineage(&versions.branches(&db, View::Versions));
        }
    }

    #[test]
    fn empty_experiment_opens_result_state_and_keeps_editing_available() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "实验详情").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut exp = db.experiments.values().next().unwrap().clone();
        exp.id = "exp_empty".into();
        exp.seq = 101;
        exp.title = "新实验计划".into();
        db.put(exp);
        for mini in [false, true] {
            let ctx = egui::Context::default();
            let mut tree = ProjectTree {
                view: Some(View::Experiments), query: "新实验计划".into(),
                ..Default::default()
            };
            let title="新实验计划";
            assert_eq!(experiment46_click(&ctx, &mut tree, &db, mini, title),
                Some(Jump::ExperimentResults("exp_empty".into())));
            if !mini {
                assert_eq!(experiment46_click(&ctx, &mut tree, &db, false, "···"), None);
                assert_eq!(experiment46_click(&ctx, &mut tree, &db, false, "关联版本和运行"),
                    Some(Jump::EditExperimentLinks("exp_empty".into())));
            }
        }
    }

    #[test]
    fn experiment46_compare_from_overview_and_mini_needs_no_saved_comparisons() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "单实验").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        db.comparisons.clear();
        for (mini, id) in [(false, "exp_verify"), (true, "exp_distinguish")] {
            let mut tree = ProjectTree {
                view: Some(View::Experiments),
                query: experiment_name(&db, id),
                ..Default::default()
            };
            let ctx = egui::Context::default();
            let result = experiment46_click(&ctx, &mut tree, &db, mini, &experiment_name(&db,id));
            assert_eq!(result, Some(Jump::ExperimentResults(id.into())));
            assert_eq!(tree.context.as_deref(), Some(id));
        }
    }

    #[test]
    fn overview_and_row_open_empty_and_prefilled_canvas_without_checklist() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "跨实验").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        db.comparisons.clear();
        let ctx = egui::Context::default();
        let mut tree=ProjectTree {view:Some(View::Experiments),query:experiment_name(&db,"exp_verify"),..Default::default()};
        assert_eq!(experiment46_click(&ctx,&mut tree,&db,false,"比较实验"),Some(Jump::CompareExperiments(vec![])));
        assert_eq!(experiment46_click(&ctx,&mut tree,&db,false,"对比"),Some(Jump::CompareExperiments(vec!["exp_verify".into()])));
    }


    #[test]
    fn project_tree_keeps_evidence_with_its_experiment_and_finds_version_branches() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "项目总览").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut exp = db.experiments.values().next().unwrap().clone();
        exp.id = "exp_tree".into();
        exp.seq = 101;
        exp.title = "人工对照".into();
        db.put(exp);
        for (rid, role) in [("run_a0", RunRole::Control), ("run_a1", RunRole::Treatment)] {
            db.links.insert(Link::uses("exp_tree", rid, role)).unwrap();
        }
        db.links
            .insert(Link::new("exp_tree", Role::Plans, "mv_a2"))
            .unwrap();
        db.links
            .insert(Link::new("exp_tree", Role::Investigates, "lin_a_ret"))
            .unwrap();
        db.comparisons.get_mut("cmp_budget").unwrap().experiment_id = Some("exp_tree".into());
        let tree = experiment_tree(&db);
        let exp = tree.iter().find(|n| n.title == "人工对照").unwrap();
        let group = |name: &str| exp.children.iter().find(|n| n.kind == name).unwrap();
        for (id, role) in [("mv_a0", "用作对照"), ("mv_a1", "本次测试"), ("mv_a2", "计划使用")] {
            let row = exp.children.iter().find(|c| c.key == format!("版本:{id}")).unwrap();
            assert_eq!(row.title, version_name(&db, id));
            assert_eq!(row.tools.as_ref().unwrap().role.as_deref(), Some(role));
        }
        assert_eq!(
            group("研究组件").target.as_ref().map(
                |j| matches!(j,Jump::BaselineComponent{lineage_id:Some(id),..} if id=="lin_a_ret")
            ),
            Some(true)
        );
        assert_eq!(exp.target, Some(Jump::Experiment("exp_tree".into())));
        assert!(!exp.children.iter().any(|n| n.kind == "结果"));
        let title = db.comparisons["cmp_budget"].title.to_lowercase();
        assert!(exp.result_titles.iter().any(|t| t.to_lowercase() == title));
        assert_eq!(tree.iter().filter(|e| e.result_titles.iter().any(|t| t.to_lowercase() == title)).count(), 1);
        let mut roots = version_tree(&db);
        roots.retain_mut(|b| b.filter("人工对照"));
        assert!(roots.is_empty(), "实验不属于版本树");
        let state=ProjectTree::default();
        let visible=state.branches(&db, View::Versions);
        assert!(!find_path(&visible,"versions","exp_tree",None,&mut vec![]));
        assert!(!find_path(&visible,"versions","lin_a_ret",None,&mut vec![]));
        let ctx = egui::Context::default();
        for view in [View::Experiments, View::Versions, View::Questions] {
            let mut state = ProjectTree {
                view: Some(view),
                ..Default::default()
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(618., 760.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(state.show(ui, &db).is_none());
                },
            );
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        }
    }

    #[test]
    fn navigator44_shared_run_preserves_origin_and_sidebar_width() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "小树").unwrap();
        let (_, db) = workspace::create_demo(&space).unwrap();
        let mut state = ProjectTree {
            context: Some("exp_verify".into()),
            ..Default::default()
        };
        for view in [View::Experiments, View::Versions] {
            state.view = Some(view);
            let tree = state.branches(&db, view);
            let mut path = Vec::new();
            let current = if view==View::Versions {"mv_a1"} else {"run_a0"};
            let origin = (view==View::Experiments).then_some("exp_verify");
            let displayed=if view==View::Experiments {
                let e=state.match_experiment(&db,current);
                assert_eq!(e,"exp_verify");
                assert!(!find_path(&tree,"Experiments",current,origin,&mut vec![]));
                e
            }else{current};
            assert!(find_path(&tree, &format!("{view:?}"), displayed, origin, &mut path));
            assert_eq!(path.iter().any(|k| k.ends_with("/实验:exp_verify")), view==View::Experiments);
            let ctx = egui::Context::default();
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(225., 260.))),
                    ..Default::default()
                },
                |ui| {
                    let width = ui.available_width();
                    assert!(state.mini(ui, &db, Some(current), false).is_none());
                    assert!(ui.min_rect().width() <= width + 1.);
                },
            );
            assert!(path[..path.len() - 1]
                .iter()
                .all(|k| state.expanded.get(k) == Some(&true)));
        }
    }

    #[test]
    fn navigator44_unassigned_versions_and_runs_are_reachable_without_baseline() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "孤立版本").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut v = db.versions["mv_a0"].clone();
        v.id = "mv_free".into();
        v.label = Some("未分配试验版".into());
        v.baseline_id = None;
        v.method_map_id = None;
        v.snapshot_id = None;
        db.put(v);
        let state = ProjectTree {
            query: "未分配试验版".into(),
            ..Default::default()
        };
        for view in [View::Experiments, View::Versions] {
            let roots = state.branches(&db, view);
            assert!(find_path(&roots, "root", "mv_free", None, &mut vec![]));
        }
        let mut r = db.runs["run_a0"].clone();
        r.version_id = "mv_free".into();
        r.id = "run_free".into();
        r.evals.clear();
        db.put(r);
        for view in [View::Experiments, View::Versions] {
            let roots = state.branches(&db, view);
            assert_eq!(find_path(&roots, "root", "run_free", None, &mut vec![]), view == View::Experiments);
        }
    }

    #[test]
    fn home45_maps_follow_real_owners_and_each_version_keeps_every_map_once() {
        fn child<'a>(rows: &'a [Branch], key: &str) -> &'a Branch {
            rows.iter()
                .find(|n| n.key == key)
                .unwrap_or_else(|| panic!("missing {key}"))
        }

        fn maps(row: &Branch) -> Vec<&str> {
            let mut ids = row
                .children
                .iter()
                .filter_map(|n| match &n.target {
                    Some(Jump::MethodNode { map_id, node_id }) if node_id.is_empty() => {
                        Some(map_id.as_str())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            ids.sort();
            ids
        }

        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "基线和架构").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let flow = db.method_maps.get_mut("mm_retrieval_flow").unwrap();
        let mut mapped = flow.mappings[1].clone();
        mapped.id = "map_other".into();
        mapped.version_id = "mv_b0".into();
        mapped.baseline_id = "bl_hybrid".into();
        flow.mappings.push(mapped);
        let mut extra = flow.clone();
        extra.nodes.clear();
        extra.edges.clear();
        extra.mappings.clear();
        extra.solution_ids.clear();
        extra.paper_ids.clear();
        extra.id = "mm_second".into();
        extra.title = "另一张实现图".into();
        db.put(extra.clone());
        extra.version_id = None;
        extra.id = "mm_baseline".into();
        db.put(extra.clone());
        extra.baseline_id = None;
        extra.id = "mm_legacy".into();
        db.put(extra.clone());
        extra.id = "mm_solution".into();
        extra.solution_ids = vec!["sol_1".into(), "sol_1".into()];
        db.put(extra);

        let rows = version_tree(&db);
        assert!(rows.iter().all(|r| r.kind == "基线"));
        let dense = child(&rows, "基线:bl_dense");
        assert_eq!(maps(dense), ["mm_baseline"]);
        let parent = child(&dense.children, "版本:mv_a0");
        assert_eq!(maps(parent), ["mm_retrieval_flow", "mm_second"]);
        let derived = child(&parent.children, "派生:mv_a1");
        assert_eq!(maps(derived), ["mm_retrieval_flow"]);
        let hybrid = child(&rows, "基线:bl_hybrid");
        assert_eq!(
            maps(child(&hybrid.children, "版本:mv_b0")),
            ["mm_retrieval_flow"]
        );
        assert!(!find_path(&rows, "versions", "mm_legacy", None, &mut vec![]));
        assert!(!find_path(&rows, "versions", "mm_solution", None, &mut vec![]));
        let questions = question_tree(&db);
        let question = child(&questions, "问题:q_sci_1");
        let solution = child(&question.children, "方案:sol_1");
        // A design linked to both a solution and an implementation belongs to
        // both branches. It is still the same map, once in each context.
        assert!(db.method_maps["mm_retrieval_flow"].solution_ids.iter().any(|s| s == "sol_1"));
        assert_eq!(maps(solution), ["mm_retrieval_flow", "mm_solution"]);
        assert!(!find_path(
            &questions,
            "questions",
            "mm_legacy",
            None,
            &mut vec![]
        ));

        // A bad parent pointer cannot pull a version into a different baseline.
        db.versions.get_mut("mv_b0").unwrap().parent_id = Some("mv_a0".into());
        db.versions.get_mut("mv_a1").unwrap().baseline_id = None;
        let rows = version_tree(&db);
        let dense = child(&rows, "基线:bl_dense");
        let hybrid = child(&rows, "基线:bl_hybrid");
        assert!(!find_path(&dense.children, "dense", "mv_b0", None, &mut vec![]));
        child(&hybrid.children, "版本:mv_b0");
        let archive = child(&rows, "归档:unassigned_versions");
        child(&archive.children, "版本:mv_a1");
    }
}
