//! Read-only projections from the saved card library. Queries use entity IDs,
//! never labels, sequence numbers or matching names. A result belongs to a
//! version through its run and to an experiment through the explicit use of
//! that run. A plan, a reference and a measurement remain distinct.
//!
//! The caller supplies the selected cards, or the visible canvas when no card
//! is selected. Only those anchors contribute neighbours. Returned IDs are
//! destinations, not additional anchors. No second persistent index is needed.
use super::{CardLibrary as Graph, Location};
use crate::{Comparison, Db, Id, Kind, Role, Run};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Focus {
    Version {
        id: Id,
        lineage: Option<Id>,
    },
    Experiment(Id),
    Run {
        id: Id,
        eval: Option<Id>,
        experiment: Option<Id>,
    },
    Map {
        id: Id,
        node: Id,
    },
    Baseline(Id),
    Research(Id),
}

impl Focus {
    pub fn id(&self) -> &str {
        match self {
            Self::Version { id, lineage } => lineage.as_deref().unwrap_or(id),
            Self::Run { id, eval, .. } => eval.as_deref().unwrap_or(id),
            Self::Map { node, .. } if !node.is_empty() => node,
            Self::Map { id, .. }
            | Self::Experiment(id)
            | Self::Baseline(id)
            | Self::Research(id) => id,
        }
    }

    pub fn experiment(&self) -> Option<&str> {
        match self {
            Self::Experiment(id) => Some(id),
            Self::Run { experiment, .. } => experiment.as_deref(),
            _ => None,
        }
    }
    pub fn version(&self) -> Option<&str> {
        if let Self::Version { id, .. } = self {
            Some(id)
        } else {
            None
        }
    }
}

pub fn role_name(role: crate::RunRole) -> &'static str {
    match role {
        crate::RunRole::Control => "用作对照",
        crate::RunRole::Treatment => "本次测试",
        crate::RunRole::Reference => "仅供参考",
    }
}

/// A missing record, a plan without a run and an actual use are different facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Usage {
    Measured,
    Pending,
    Reference,
    Planned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub roles: BTreeSet<crate::RunRole>,
    pub usage: Usage,
}

pub fn membership(db: &Db, v: &str, e: &str) -> Option<Membership> {
    if !db.versions.contains_key(v) || !db.experiments.contains_key(e) {
        return None;
    }
    let mut roles = BTreeSet::new();
    let mut usage = Usage::Planned;
    for (rid, side) in db.links.runs_of(e) {
        let Some(run) = db.runs.get(rid).filter(|r| r.version_id == v) else {
            continue;
        };
        roles.insert(side);
        usage = usage.min(if side == crate::RunRole::Reference {
            Usage::Reference
        } else if run.evals.is_empty() {
            Usage::Pending
        } else {
            Usage::Measured
        });
    }
    if roles.is_empty() && db.links.find(e, Role::Plans, v).is_none() {
        return None;
    }
    Some(Membership { roles, usage })
}

pub fn participation(db: &Db, v: &str, e: &str) -> Option<String> {
    let m = membership(db, v, e)?;
    if m.roles.is_empty() {
        return Some("仅计划".into());
    }
    Some(
        m.roles
            .into_iter()
            .map(role_name)
            .collect::<Vec<_>>()
            .join("、"),
    )
}

pub fn experiments(db: &Db, v: &str) -> Vec<Id> {
    let mut items = db
        .experiments
        .values()
        .filter_map(|e| membership(db, v, &e.id).map(|m| (m.usage, e.seq, &e.id)))
        .collect::<Vec<_>>();
    items.sort();
    items.into_iter().map(|(_, _, id)| id.clone()).collect()
}

pub fn usage(db: &Db, v: &str, e: &str) -> Option<Usage> {
    membership(db, v, e).map(|m| m.usage)
}

pub fn component_experiments<'a>(
    db: &'a Db,
    vid: &str,
    lineage: &str,
) -> Vec<&'a crate::Experiment> {
    if !has_component(db, vid, lineage) {
        return Vec::new();
    }
    experiments(db, vid)
        .iter()
        .filter(|id| db.links.find(id, Role::Investigates, lineage).is_some())
        .filter_map(|id| db.experiments.get(id))
        .collect()
}

pub fn issues<'a>(db: &'a Db, eid: &str, version: Option<&str>) -> Vec<&'a crate::Anomaly> {
    crate::issues::for_experiment(db, eid)
        .into_iter()
        .filter(|a| version.is_none_or(|v| a.issue_version(db).is_some_and(|id| id == v)))
        .collect()
}

pub fn versions<'a>(db: &'a Db, eid: &'a str) -> BTreeSet<&'a Id> {
    db.links
        .targets(eid, Role::Plans)
        .chain(
            db.links
                .runs_of(eid)
                .filter_map(|(r, _)| db.runs.get(r).map(|r| &r.version_id)),
        )
        .filter(|v| db.versions.contains_key(*v))
        .collect()
}

pub fn uses_run(db: &Db, e: &str, run: &str) -> bool {
    db.experiments.contains_key(e)
        && db.runs.contains_key(run)
        && db.links.find(e, Role::Uses, run).is_some()
}

/// Read from actual run membership. A shared run has multiple legitimate sources.
pub fn result_source(db:&Db,id:&str)->String {
    let names = |keys:&[Id]| {
        let mut titles = BTreeSet::new();
        for key in keys {
            let run=db.runs.get(key).or_else(||db.find_eval(key).map(|(r,_)|r));
            let Some(run)=run else {titles.insert("未关联实验".to_string());continue;};
            let mut found=false;
            for e in db.links.sources(&run.id,Role::Uses).filter(|e|db.experiments.contains_key(*e)) {
                found=true;
                let name=crate::notebook::experiment_name(db,e);
                let suffix=match db.links.runs_of(e).find(|(id,_)|*id==&run.id).map(|(_,role)|role) {
                    Some(crate::RunRole::Control)=>"（用作对照）",
                    Some(crate::RunRole::Reference)=>"（仅供参考）",
                    _=>"（实测）"
                };
                titles.insert(format!("{name}{suffix}"));
            }
            if !found { titles.insert("未关联实验".to_string()); }
        }
        if titles.is_empty() {"未关联实验".to_string()}else{titles.into_iter().collect::<Vec<_>>().join("、")}
    };
    if let Some(c)=db.comparisons.get(id) {
        let shared=c.experiment_ids(db);
        if !shared.is_empty(){
            return format!("来源实验 · {}",shared.iter().map(|e|crate::notebook::experiment_name(db,e)).collect::<Vec<_>>().join("、"));
        }
        let left=names(&c.left);
        let right=names(&c.right);
        if left!=right {return format!("参照实验 · {left}    实测实验 · {right}");}
        return format!("来源实验 · {left}");
    }
    format!("来源实验 · {}",names(&[id.into()]))
}

/// Versions actually used by the selected record. Never traverse its experiment's other runs.
/// Keep both roles when two measurements use the same version.
pub fn result_versions<'a>(db: &'a Db, id: &str) -> BTreeMap<&'a Id, &'static str> {
    let mut versions = BTreeMap::new();
    if let Some(c) = db.comparisons.get(id) {
        for (side, ids) in [("参照", &c.left), ("实测", &c.right)] {
            for key in ids {
                if let Some((run, _)) = db.find_eval(key) {
                    versions.entry(&run.version_id)
                        .and_modify(|old| if *old != side { *old = "双方" })
                        .or_insert(side);
                }
            }
        }
    } else if let Some(run) = db.runs.get(id).or_else(|| db.find_eval(id).map(|(r, _)| r)) {
        versions.insert(&run.version_id, "评测");
    }
    versions
}

pub fn owns_eval(db: &Db, version: &str, experiment: &str, eval: &str) -> bool {
    db.find_eval(eval)
        .is_some_and(|(r, _)| r.version_id == version && uses_run(db, experiment, &r.id))
}

pub fn runs<'a>(db: &'a Db, eid: &str, version: Option<&str>) -> Vec<&'a Run> {
    let mut rows = db
        .links
        .runs_of(eid)
        .filter_map(|(id, _)| db.runs.get(id))
        .filter(|r| version.is_none_or(|v| v == r.version_id))
        .collect::<Vec<_>>();
    rows.sort_by_key(|r| (r.started_at, &r.id));
    rows
}

/// The comparison picker prefers the experiment's measured treatment.
pub fn comparison_runs<'a>(db: &'a Db, eid: &str, version: Option<&str>) -> Vec<&'a Run> {
    let mut items = db
        .links
        .runs_of(eid)
        .filter_map(|(id, role)| {
            let r = db
                .runs
                .get(id)
                .filter(|r| version.is_none_or(|v| r.version_id == v))?;
            Some((role != crate::RunRole::Treatment, r))
        })
        .collect::<Vec<_>>();
    items.sort_by_key(|(other, r)| (*other, r.started_at, &r.id));
    items.into_iter().map(|(_, r)| r).collect()
}

pub fn belongs(db: &Db, c: &Comparison, e: &str) -> bool {
    c.experiment_ids(db).iter().any(|id| id == e)
}

pub fn metrics<'a>(db: &'a Db, e: &str, version: Option<&str>) -> Vec<&'a Comparison> {
    let mut rows = db
        .comparisons
        .values()
        .filter(|c| {
            belongs(db, c, e)
                && version.is_none_or(|v| c.eval_ids().any(|id| owns_eval(db, v, e, id)))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|c| (c.created_at, &c.id));
    rows
}

// Distinguish evidence from links such as a plan, a borrowed module or
// a shared question. None of those links can confer ownership of results.
pub type Links = BTreeMap<Id, Vec<&'static str>>;
fn add(list: &mut Links, id: &str, reason: &'static str) {
    let labels = list.entry(id.into()).or_default();
    if !labels.contains(&reason) {
        labels.push(reason);
    }
}
use self::role_name as role;

pub struct RelatedCard {
    pub kind: Kind,
    pub label: &'static str,
    pub title: String,
    pub issue_experiment: Option<Id>,
}

#[derive(Default)]
pub struct Relations {
    pub primary_version: Option<Id>,
    pub other: BTreeMap<Id, RelatedCard>,
    pub versions: Links,
    pub components: BTreeMap<(Id, Id), &'static str>,
    pub nodes: BTreeSet<(Id, Id)>,
    pub evaluations: BTreeSet<Id>,
    pub whole_runs: BTreeSet<Id>,
    pub limit_evaluations: bool,
    pub experiments: Links,
    pub maps: BTreeSet<Id>,
    pub research: Links,
    pub comparisons: Vec<Id>,
    pub runs: BTreeSet<Id>,
}

fn research_card(db: &Db, id: &str) -> bool {
    db.verdicts.contains_key(id)
        || db.claims.contains_key(id)
        || db.observations.contains_key(id)
        || db.predictions.contains_key(id)
        || db.gaps.contains_key(id)
        || db.questions.contains_key(id)
        || db.hypotheses.contains_key(id)
        || db.phenomena.contains_key(id)
        || db.solutions.contains_key(id)
        || db.cards.contains_key(id)
}

fn has_component(db: &Db, version: &str, lin: &str) -> bool {
    db.snapshot_of_version(version)
        .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == lin))
}

/// The progress report also tracks hypotheses scheduled in a shared
/// experiment. On a version card, display only its own targets and evidence.
pub fn version_chain(db: &Db, version: &str) -> crate::derive::VersionResearchChain {
    let mut chain = crate::derive::version_research_chain(db, version);
    chain.method_map_ids.retain(|mid| {
        db.method_maps
            .get(mid)
            .is_some_and(|map| mapped(db, map, version))
    });
    // Testing another hypothesis in the same experiment is not evidence
    // about this version. Require a direct target or a cited result.
    chain.hypotheses.retain(|(h, ..)| {
        db.links.find(h, Role::Concerns, version).is_some()
            || chain
                .verdicts
                .iter()
                .any(|(id, ..)| db.verdicts.get(id).is_some_and(|v| v.hypothesis_id == *h))
    });
    chain
}

pub fn mapped(db: &Db, m: &crate::MethodMap, v: &str) -> bool {
    m.version_id.as_deref() == Some(v)
        || m.mappings.iter().any(|x| x.version_id == v)
        || db.versions.get(v).and_then(|x| x.method_map_id.as_ref()) == Some(&m.id)
}

impl Relations {
    // Navigation and the record menu share the same ownership rules. Never
    // turn a destination (e.g. a shared component) into another query.
    fn evidence(&mut self, db: &Db, ids: &[Id], infer_owners: bool) {
        for id in ids {
            if let Some(c) = db.comparisons.get(id) {
                self.comparisons.push(c.id.clone());
                if infer_owners {
                    for eid in c.experiment_ids(db) {
                        add(&mut self.experiments, &eid, "比较归属");
                    }
                }
                for ev in c.eval_ids() {
                    if let Some((r, _)) = db.find_eval(ev) {
                        self.evaluations.insert(ev.clone());
                        self.runs.insert(r.id.clone());
                        add(&mut self.versions, &r.version_id, "比较证据");
                    }
                }
            } else if let Some(a) = db.anomalies.get(id).filter(|a| a.issue.is_some()) {
                if let Some(v) = a.issue_version(db) {
                    add(&mut self.versions, v, "错误来源");
                }
                if !a.run_id.is_empty() {
                    self.runs.insert(a.run_id.clone());
                }
                if infer_owners {
                    for e in a.owners(db) {
                        add(&mut self.experiments, e, "错误归属");
                    }
                }
            } else if let Some(r) = crate::derive::evidence_to_run(db, id)
                .or_else(|| db.anomalies.get(id).and_then(|a| db.runs.get(&a.run_id)))
            {
                if db.find_eval(id).is_some() {
                    self.evaluations.insert(id.clone());
                } else {
                    self.whole_runs.insert(r.id.clone());
                }
                self.runs.insert(r.id.clone());
                add(&mut self.versions, &r.version_id, "证据版本");
                if infer_owners {
                    for eid in db.links.sources(&r.id, Role::Uses) {
                        add(&mut self.experiments, eid, "引用同一运行");
                    }
                }
            } else {
                for e in db
                    .experiments
                    .values()
                    .filter(|e| e.figures.iter().any(|fig| fig.id == *id))
                {
                    add(&mut self.experiments, &e.id, "图表归属");
                }
            }
        }
    }

    fn include_run(&mut self, db: &Db, rid: &Id) {
        let Some(r) = db.runs.get(rid) else { return };
        self.runs.insert(rid.clone());
        self.whole_runs.insert(rid.clone());
        self.evaluations
            .extend(r.evals.iter().map(|ev| ev.eval_id.clone()));
    }

    fn include_version(&mut self, db: &Db, id: &Id) {
        if !db.versions.contains_key(id) {
            return;
        }
        self.primary_version = Some(id.clone());
        for e in db.experiments.keys() {
            self.participant(db, id, e);
        }
        for run in db.runs.values().filter(|r| r.version_id == *id) {
            self.include_run(db, &run.id);
        }
        for m in db.method_maps.values().filter(|m| mapped(db, m, id)) {
            self.maps.insert(m.id.clone());
        }
    }

    fn participant(&mut self, db: &Db, id: &str, eid: &Id) {
        let Some(usage) = membership(db, id, eid) else {
            return;
        };
        if usage.roles.is_empty() {
            add(&mut self.experiments, eid, "仅计划");
        }
        for side in usage.roles {
            add(&mut self.experiments, eid, role(side));
        }
    }

    fn include_experiment(&mut self, db: &Db, id: &Id) {
        if !db.experiments.contains_key(id) {
            return;
        }
        add(&mut self.experiments, id, "本实验");
        for (rid, side) in db.links.runs_of(id) {
            if let Some(r) = db.runs.get(rid) {
                self.include_run(db, rid);
                add(&mut self.versions, &r.version_id, role(side));
            }
        }
        for vid in db.links.targets(id, Role::Plans) {
            if !self.versions.contains_key(vid) && db.versions.contains_key(vid) {
                add(&mut self.versions, vid, "仅计划");
            }
        }
        self.comparisons.extend(
            db.comparisons
                .values()
                .filter(|c| c.experiment_ids(db).contains(id))
                .map(|c| c.id.clone()),
        );
    }

    fn citations(&mut self, db: &Db, origin: Option<&str>) {
        let cited = |ids: &[Id]| {
            ids.iter().any(|i| {
                self.whole_runs.contains(i)
                    || self.evaluations.contains(i)
                    || self.comparisons.contains(i)
            })
        };
        for o in db.observations.values() {
            if cited(&o.evidence)
                && origin.is_none_or(|e| {
                    o.experiment_ids.is_empty() || o.experiment_ids.iter().any(|id| id == e)
                })
            {
                add(&mut self.research, &o.id, "引用此结果");
            }
        }
        for vd in db.verdicts.values() {
            if cited(&vd.evidence) && origin.is_none_or(|e| vd.experiment_id == e) {
                add(&mut self.research, &vd.id, "引用此结果");
            }
        }
    }

    fn comparisons_for_evals(&mut self, db: &Db, origin: Option<&str>) {
        self.comparisons.extend(
            db.comparisons
                .values()
                .filter(|c| {
                    c.eval_ids().any(|i| self.evaluations.contains(i))
                        && origin.is_none_or(|e| c.experiment_ids(db).iter().any(|id| id == e))
                })
                .map(|c| c.id.clone()),
        );
    }

    pub fn for_focus(db: &Db, focus: &Focus) -> Self {
        let mut out = Self::default();
        match focus {
            Focus::Version {
                id,
                lineage: Some(lin),
            } => return Self::component(db, id, lin),
            Focus::Version { id, lineage: None } => {
                let Some(v) = db.versions.get(id) else {
                    return out;
                };
                out.include_version(db, id);
                if let Some(parent) = &v.parent_id {
                    add(&mut out.versions, parent, "父版本");
                }
                for child in db
                    .versions
                    .values()
                    .filter(|c| c.parent_id.as_ref() == Some(id))
                {
                    add(&mut out.versions, &child.id, "直接派生");
                }
                for b in &v.borrows_from {
                    add(&mut out.versions, &b.version_id, "借用来源");
                }
                for other in db
                    .versions
                    .values()
                    .filter(|o| o.borrows_from.iter().any(|b| b.version_id == *id))
                {
                    add(&mut out.versions, &other.id, "借用本版");
                }
                for l in db.links.iter() {
                    let peer = if &l.from == id {
                        &l.to
                    } else if &l.to == id {
                        &l.from
                    } else {
                        continue;
                    };
                    if research_card(db, peer) {
                        add(&mut out.research, peer, l.role.label());
                    }
                }
                out.comparisons_for_evals(db, None);
                out.citations(db, None);
            }
            Focus::Experiment(id) => {
                out.include_experiment(db, id);
                for lin in db.links.targets(id, Role::Investigates) {
                    for vid in out.versions.keys().filter(|v| has_component(db, v, lin)) {
                        out.components
                            .insert((vid.clone(), lin.clone()), "本实验研究");
                    }
                }
            }
            Focus::Run {
                id,
                eval,
                experiment,
            } => {
                let Some(r) = db.runs.get(id) else { return out };
                if experiment
                    .as_ref()
                    .is_some_and(|e| db.links.find(e, Role::Uses, id).is_none())
                    || eval
                        .as_ref()
                        .is_some_and(|ev| !r.evals.iter().any(|a| a.eval_id == *ev))
                {
                    return out;
                }
                return Self::results(
                    db,
                    &[eval.as_ref().unwrap_or(id).clone()],
                    experiment.as_deref(),
                );
            }
            Focus::Map { id, node } => {
                let Some(m) = db.method_maps.get(id) else {
                    return out;
                };
                if !node.is_empty() {
                    return Self::step(db, id, node);
                }
                out.maps.insert(id.clone());
                for vid in db.versions.keys().filter(|v| mapped(db, m, v)) {
                    add(&mut out.versions, vid, "对应实现");
                }
                for sid in &m.solution_ids {
                    add(&mut out.research, sid, "方法方案");
                }
            }
            Focus::Baseline(id) => {
                for v in db
                    .versions
                    .values()
                    .filter(|v| v.baseline_id.as_ref() == Some(id))
                {
                    add(&mut out.versions, &v.id, "所属版本");
                }
                out.maps.extend(
                    db.method_maps
                        .values()
                        .filter(|m| m.baseline_id.as_ref() == Some(id))
                        .map(|m| m.id.clone()),
                );
            }
            Focus::Research(id) => {
                let graph = crate::card_library::CardLibrary::build(db);
                return Self::research_cards(db, &graph, std::slice::from_ref(id));
            }
        }
        if matches!(focus, Focus::Experiment(_)) {
            for m in db
                .method_maps
                .values()
                .filter(|m| out.versions.keys().any(|v| mapped(db, m, v)))
            {
                out.maps.insert(m.id.clone());
            }
        }
        out.versions.retain(|v, _| db.versions.contains_key(v));
        out.complete(db);
        out
    }
    pub fn version_ids(&self) -> Vec<Id> {
        self.primary_version
            .iter()
            .chain(
                self.versions
                    .keys()
                    .filter(|v| Some(*v) != self.primary_version.as_ref()),
            )
            .cloned()
            .collect()
    }
    pub fn experiment_ids(&self) -> Vec<Id> {
        self.experiments.keys().cloned().collect()
    }
    pub fn map_ids(&self) -> Vec<Id> {
        self.maps.iter().cloned().collect()
    }
    pub fn run_ids(&self) -> Vec<Id> {
        self.runs.iter().cloned().collect()
    }
    pub fn evaluation_ids(&self) -> Option<Vec<Id>> {
        self.limit_evaluations
            .then(|| self.evaluations.iter().cloned().collect())
    }
    pub fn comparison_ids(&self) -> Vec<Id> {
        self.comparisons.clone()
    }
    pub fn version<'a>(&'a self, focus: &'a Focus) -> Option<&'a str> {
        focus.version().or_else(|| {
            (self.versions.len() == 1)
                .then(|| self.versions.keys().next())
                .flatten()
                .map(String::as_str)
        })
    }
    pub fn experiment<'a>(&'a self, focus: &'a Focus) -> Option<&'a str> {
        focus
            .experiment()
            .filter(|id| self.experiments.contains_key(*id))
            .or_else(|| {
                (self.experiments.len() == 1)
                    .then(|| self.experiments.keys().next())
                    .flatten()
                    .map(String::as_str)
            })
    }
    pub fn bound_map<'a>(&'a self, db: &'a Db, focus: &Focus) -> Option<&'a str> {
        focus
            .version()
            .and_then(|id| db.versions.get(id))?
            .method_map_id
            .as_deref()
            .filter(|id| self.maps.contains(*id))
    }
    pub fn preferred_map<'a>(&'a self, db: &'a Db, focus: &Focus) -> Option<&'a str> {
        self.bound_map(db, focus).or_else(|| {
            (self.maps.len() == 1)
                .then(|| self.maps.first())
                .flatten()
                .map(String::as_str)
        })
    }
}

pub fn neighbours(graph: &Graph, anchors: &BTreeSet<Id>, version: Option<&str>) -> BTreeSet<Id> {
    let mut out = BTreeSet::new();
    for a in anchors {
        for b in graph.neighbours.get(a).into_iter().flatten() {
            let allowed = |from: &Id, to: &Id| {
                let pair = (from.clone(), to.clone());
                graph.edges.contains_key(&pair)
                    && version
                        .is_none_or(|v| graph.versions.get(&pair).is_none_or(|vs| vs.contains(v)))
            };
            if anchors.len() == 1 && anchors.contains(b) {
                continue;
            }
            if allowed(a, b) || allowed(b, a) {
                out.insert(b.clone());
            }
        }
    }
    out
}

impl Relations {
    fn complete(&mut self, db: &Db) {
        for run in self.whole_runs.iter().filter_map(|id| db.runs.get(id)) {
            self.evaluations
                .extend(run.evals.iter().map(|e| e.eval_id.clone()));
        }
        self.comparisons.sort();
        self.comparisons.dedup();
        self.research.retain(|id, _| research_card(db, id));
        self.limit_evaluations = self.runs.iter().any(|r| !self.whole_runs.contains(r));
    }

    fn other(&mut self, graph: &Graph, id: &Id) {
        let Some(n) = graph.nodes.get(id) else { return };
        self.other.insert(
            id.clone(),
            RelatedCard {
                kind: n.kind,
                label: n.label,
                title: n.title.clone(),
                issue_experiment: graph.issue_cards.get(id).cloned(),
            },
        );
    }

    fn direct(
        &mut self,
        db: &Db,
        graph: &Graph,
        anchors: &[Id],
        version: Option<&str>,
        origin: Option<&str>,
    ) {
        let anchors = anchors.iter().cloned().collect::<BTreeSet<_>>();
        for id in neighbours(graph, &anchors, version) {
            if db.experiments.contains_key(&id) {
                if origin.is_some_and(|e| e != id) {
                    continue;
                }
                if let Some(v) = version {
                    self.participant(db, v, &id);
                } else {
                    add(&mut self.experiments, &id, "直接关联");
                }
            } else if db.versions.contains_key(&id) {
                if version.is_some_and(|v| v != id) {
                    continue;
                }
                add(&mut self.versions, &id, "直接关联");
            } else if db.method_maps.contains_key(&id) {
                if version.is_none_or(|v| mapped(db, &db.method_maps[&id], v)) {
                    self.maps.insert(id);
                }
            } else if let Some(Location::Step { map, node }) = graph.locations.get(&id) {
                if version.is_none_or(|v| {
                    db.method_maps.get(map).is_some_and(|m| {
                        m.mappings
                            .iter()
                            .any(|s| s.node_id == *node && s.version_id == v)
                            || (mapped(db, m, v) && !m.mappings.iter().any(|s| s.node_id == *node))
                    })
                }) {
                    self.nodes.insert((map.clone(), node.clone()));
                }
            } else if let Some(Location::Component { versions }) = graph.locations.get(&id) {
                if let Some(v) = version {
                    if has_component(db, v, &id) {
                        self.components.entry((v.into(), id)).or_insert("对应组件");
                    }
                } else {
                    let owners = versions
                        .iter()
                        .filter(|v| self.versions.contains_key(*v))
                        .collect::<Vec<_>>();
                    if let [v] = owners.as_slice() {
                        self.components
                            .entry(((*v).clone(), id))
                            .or_insert("直接关联");
                    } else {
                        self.other(graph, &id);
                    }
                }
            } else if db.runs.contains_key(&id)
                || db.find_eval(&id).is_some()
                || db.comparisons.contains_key(&id)
            {
                // Run / eval / comparison ownership is resolved by the source
                // below. An eval-to-run edge must not import sibling evals.
                if db.runs.contains_key(&id)
                    && !self.runs.contains(&id)
                    && !anchors.iter().any(|a| db.runs.contains_key(a))
                    && version.is_none_or(|v| db.runs[&id].version_id == v)
                    && origin.is_none_or(|e| db.links.find(e, Role::Uses, &id).is_some())
                {
                    self.include_run(db, &id);
                }
                // Only stored dataset/slice assignments and explicit report
                // checks own these individual results. Capability matches are
                // diagnostics, not citations. They remain in the gap view.
                if let Some((run, ev)) = db.find_eval(&id) {
                    let source = anchors.contains(&ev.dataset_id)
                        || anchors.contains(&ev.slice_id)
                        || anchors.iter().any(|a| {
                            graph.nodes.get(a).is_some_and(|n| n.kind == Kind::Material)
                                && graph.neighbours.get(a).is_some_and(|ns| ns.contains(&id))
                        });
                    if source
                        && version.is_none_or(|v| v == run.version_id)
                        && origin.is_none_or(|e| uses_run(db, e, &run.id))
                    {
                        self.evaluations.insert(id.clone());
                        self.runs.insert(run.id.clone());
                    }
                }
                if db.comparisons.contains_key(&id)
                    && !self.comparisons.contains(&id)
                    && version.is_none()
                    && origin.is_none()
                {
                    self.comparisons.push(id);
                }
            } else if research_card(db, &id) {
                if let Some(e) = origin {
                    if db.verdicts.get(&id).is_some_and(|v| v.experiment_id != e)
                        || db.observations.get(&id).is_some_and(|o| {
                            !o.experiment_ids.is_empty() && !o.experiment_ids.iter().any(|x| x == e)
                        })
                    {
                        continue;
                    }
                }
                add(&mut self.research, &id, "直接关联");
            } else if let Some(eid) = graph.issue_cards.get(&id) {
                if origin.is_some_and(|e| e != eid) {
                    continue;
                }
                if version.is_some() && issues(db, eid, version).is_empty() {
                    continue;
                }
                self.other(graph, &id);
            } else if let Some(a) = db.anomalies.get(&id) {
                if origin.is_some_and(|e| !a.owners(db).iter().any(|o| *o == e)) {
                    continue;
                }
                if version.is_some_and(|v| a.issue_version(db).is_none_or(|av| av != v)) {
                    continue;
                }
                self.other(graph, &id);
            } else {
                self.other(graph, &id);
            }
        }
        for anchor in &anchors {
            self.experiments.remove(anchor);
            self.versions.remove(anchor);
            self.research.remove(anchor);
            self.maps.remove(anchor);
        }
        self.complete(db);
    }

    pub fn for_menu(db: &Db, space: &Db, focus: &Focus) -> Self {
        let mut out = Self::for_focus(db, focus);
        if matches!(
            focus,
            Focus::Research(_)
                | Focus::Version {
                    lineage: Some(_),
                    ..
                }
        ) {
            return out;
        }
        if let Focus::Run {
            id,
            eval,
            experiment,
        } = focus
        {
            if !out.runs.contains(id) {
                return out;
            }
            let version = db.runs.get(id).map(|r| r.version_id.as_str());
            return Self::result_menu(
                db,
                &[eval.as_ref().unwrap_or(id).clone()],
                experiment.as_deref(),
                version,
            );
        }
        let graph = Graph::build_in(db, space);
        out.direct(
            db,
            &graph,
            &[focus.id().to_owned()],
            focus.version(),
            focus.experiment(),
        );
        out
    }

    pub fn research_cards(db: &Db, graph: &Graph, anchors: &[Id]) -> Self {
        let mut out = Self::default();
        for id in anchors {
            if db.versions.contains_key(id) {
                let single = anchors.len() == 1;
                if single {
                    out.include_version(db, id);
                }
            }
            if db.experiments.contains_key(id) {
                out.include_experiment(db, id);
            }
            if let Some(o) = db.observations.get(id) {
                out.evidence(db, &o.evidence, false);
            }
            if let Some(v) = db.verdicts.get(id) {
                out.evidence(db, &v.evidence, false);
            }
            if let Some(claim) = db.claims.get(id) {
                for verdict in claim.verdict_ids.iter().filter_map(|i| db.verdicts.get(i)) {
                    out.evidence(db, &verdict.evidence, false);
                }
            }
        }
        let version = out.primary_version.clone();
        out.direct(db, graph, anchors, version.as_deref(), None);
        out
    }

    pub fn results(db: &Db, evidence: &[Id], origin: Option<&str>) -> Self {
        Self::scoped_results(db, evidence, origin, None)
    }
    fn scoped_results(
        db: &Db,
        evidence: &[Id],
        origin: Option<&str>,
        version: Option<&str>,
    ) -> Self {
        let mut out = Self::default();
        if let Some(e) = origin {
            add(&mut out.experiments, e, "所属实验");
        }
        out.evidence(db, evidence, origin.is_none());
        // A comparison may contain other versions. Its own viewer retains
        // both sides, while a scoped menu only exposes matching evidence.
        if let Some(v) = version {
            out.runs.retain(|id| {
                db.runs.get(id).is_some_and(|r| {
                    r.version_id == v && origin.is_none_or(|e| uses_run(db, e, id))
                })
            });
            out.whole_runs.retain(|id| out.runs.contains(id));
            out.evaluations.retain(|id| {
                db.find_eval(id)
                    .is_some_and(|(r, _)| out.runs.contains(&r.id))
            });
            out.versions.retain(|id, _| id == v);
        }
        out.complete(db);
        out.citations(db, origin);
        // An evaluation can occur in several comparisons. A comparison card,
        // in contrast, does not inherit other comparisons sharing one side.
        if evidence
            .iter()
            .any(|i| db.runs.contains_key(i) || db.find_eval(i).is_some())
        {
            let mut selected = Self::default();
            selected.evidence(
                db,
                &evidence
                    .iter()
                    .filter(|id| !db.comparisons.contains_key(*id))
                    .cloned()
                    .collect::<Vec<_>>(),
                false,
            );
            selected.complete(db);
            selected.comparisons_for_evals(db, origin);
            out.comparisons.extend(selected.comparisons);
        }
        out.comparisons.retain(|id| !evidence.contains(id));
        out.complete(db);
        out
    }

    pub fn result_menu(
        db: &Db,
        evidence: &[Id],
        origin: Option<&str>,
        version: Option<&str>,
    ) -> Self {
        // A stale selection from a previous canvas cannot expand the new scope.
        let ids = evidence
            .iter()
            .filter(|id| {
                if let Some(c) = db.comparisons.get(*id) {
                    return origin.is_none_or(|e| belongs(db, c, e))
                        && version.is_none_or(|v| {
                            c.eval_ids().any(|ev| {
                                db.find_eval(ev).is_some_and(|(r, _)| {
                                    r.version_id == v
                                        && origin.is_none_or(|e| uses_run(db, e, &r.id))
                                })
                            })
                        });
                }
                let run = db
                    .runs
                    .get(*id)
                    .or_else(|| db.find_eval(id).map(|(r, _)| r));
                run.is_some_and(|r| {
                    version.is_none_or(|v| r.version_id == v)
                        && origin.is_none_or(|e| uses_run(db, e, &r.id))
                })
            })
            .cloned()
            .collect::<Vec<_>>();
        let evidence = &ids[..];
        if version
            .zip(origin)
            .is_some_and(|(v, e)| membership(db, v, e).is_none())
        {
            return Self::default();
        }
        if evidence.is_empty() {
            return Self::default();
        }
        let mut out = Self::scoped_results(db, evidence, origin, version);
        out.primary_version = version.map(str::to_owned);
        out.direct(db, &Graph::build(db), evidence, version, origin);
        out
    }

    pub fn component(db: &Db, vid: &Id, lin: &Id) -> Self {
        let mut out = Self::default();
        if !has_component(db, vid, lin) {
            return out;
        }
        out.primary_version = Some(vid.clone());
        out.direct(
            db,
            &Graph::build(db),
            std::slice::from_ref(lin),
            Some(vid),
            None,
        );
        add(&mut out.versions, vid, "所在版本");
        out.maps.extend(out.nodes.iter().map(|(m, _)| m.clone()));
        for a in db
            .anomalies
            .values()
            .filter(|a| a.observed_lineage_id.as_ref() == Some(lin))
        {
            if db.runs.get(&a.run_id).is_some_and(|r| r.version_id == *vid) {
                out.runs.insert(a.run_id.clone());
                for e in a.owners(db) {
                    out.participant(db, vid, e);
                }
            }
        }
        out.complete(db);
        out
    }

    pub fn operator(db: &Db, vid: &Id, lin: &Id, graph: &Id, node: &Id) -> Self {
        let mut out = Self::default();
        out.primary_version = Some(vid.clone());
        out.components
            .insert((vid.clone(), lin.clone()), "所属组件");
        let on_version = |r: &str| db.runs.get(r).is_some_and(|run| run.version_id == *vid);
        for trace in db.traces.values() {
            if trace.graph_id == *graph
                && trace.node_stats.contains_key(node)
                && on_version(&trace.run_id)
            {
                out.runs.insert(trace.run_id.clone());
            }
        }
        for a in db.anomalies.values() {
            if a.observed_graph_node.as_ref() == Some(node)
                && a.observed_lineage_id.as_ref() == Some(lin)
                && on_version(&a.run_id)
            {
                out.runs.insert(a.run_id.clone());
            }
        }
        out
    }

    pub fn step(db: &Db, mid: &Id, nid: &Id) -> Self {
        Self::flow(db, mid, Some(nid), None)
    }

    pub fn flow(db: &Db, mid: &Id, node: Option<&Id>, version: Option<&str>) -> Self {
        let mut out = Self::default();
        let Some(m) = db.method_maps.get(mid) else {
            return out;
        };
        let graph = Graph::build(db);
        let vid = version
            .or_else(|| node.is_none().then_some(m.version_id.as_deref()).flatten())
            .filter(|v| mapped(db, m, v));
        if version.is_some() && vid.is_none() {
            return out;
        }
        out.primary_version = vid.map(str::to_owned);
        let mut anchors = Vec::new();
        if let Some(nid) = node {
            let Some((step, _)) = graph
                .locations
                .iter()
                .find(|(_, loc)| matches!(loc,Location::Step{map,node} if map==mid&&node==nid))
            else {
                return out;
            };
            anchors.push(step.clone());
        } else {
            anchors.push(mid.clone());
            if let Some(v) = out.primary_version.clone() {
                out.include_version(db, &v);
                anchors.push(v);
            }
        }
        out.direct(db, &graph, &anchors, vid, None);
        for x in m.mappings.iter().filter(|x| {
            node.is_none_or(|n| *n == x.node_id) && vid.is_none_or(|v| x.version_id == v)
        }) {
            add(&mut out.versions, &x.version_id, "对应实现");
            if let crate::ImplTarget::Component { lineage_id } = &x.target {
                out.components
                    .insert((x.version_id.clone(), lineage_id.clone()), "步骤实现");
            }
        }
        if let Some(v) = vid {
            if node.is_none() {
                out.comparisons_for_evals(db, None);
                out.citations(db, None);
            } else {
                for (v, lin) in out.components.clone().into_keys() {
                    for eid in db.links.sources(&lin, Role::Investigates) {
                        out.participant(db, &v, eid);
                    }
                }
            }
            out.versions.retain(|k, _| k == v);
            if node.is_none() {
                out.versions.remove(v);
            }
        }
        out.complete(db);
        out
    }
}
