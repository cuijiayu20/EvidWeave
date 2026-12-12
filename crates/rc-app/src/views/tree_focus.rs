//! Navigation keeps IDs, never a filtered copy of the writable project.
//! A related record is a destination, not a second starting point for traversal.
mod records;
use super::experiment_scope::{experiment_name, version_name};
use super::JumpTarget as Jump;
use crate::navigation::Page;
use egui::Ui;
use rc_core::{Db, Id, Role};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Focus {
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

pub(crate) fn local(page: Page) -> bool {
    matches!(
        page,
        Page::VersionDetails | Page::Baselines | Page::MethodMaps | Page::Experiments | Page::RunsCompare
    )
}

impl Focus {
    pub(crate) fn id(&self) -> &str {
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

    pub fn from_jump(db: &Db, jump: &Jump, origin: Option<&str>) -> Option<Self> {
        match jump {
            Jump::VersionDetails(id) => Some(Self::Version { id: id.clone(), lineage: None }),
            Jump::BaselineComponent {
                baseline_id,
                version_id,
                ..
            } if version_id.is_empty() => Some(Self::Baseline(baseline_id.clone())),
            Jump::BaselineComponent {
                version_id,
                lineage_id,
                ..
            } => Some(Self::Version {
                id: version_id.clone(),
                lineage: lineage_id.clone(),
            }),
            Jump::MethodNode { map_id, node_id } => Some(Self::Map {
                id: map_id.clone(),
                node: node_id.clone(),
            }),
            Jump::Experiment(id)
            | Jump::ExperimentResults(id)
            | Jump::EditExperimentLinks(id)
            | Jump::NewComparison(Some(id)) => Some(Self::Experiment(id.clone())),
            Jump::Verdict(id)
            | Jump::Claim(id)
            | Jump::Question(id)
            | Jump::Hypothesis(id)
            | Jump::Prediction(id)
            | Jump::Solution(id)
            | Jump::Phenomenon(id)
            | Jump::Observation(id)
            | Jump::Gap(id)
            | Jump::CapabilityDiagnostics(id)
            | Jump::DomainCard(id) => Some(Self::Research(id.clone())),
            Jump::ErrorImage(id) => {
                let sample = db.anomalies.get(id)?;
                if let Some(i) = &sample.issue {
                    Some(Self::Experiment(i.experiment_id.clone()))
                } else {
                    Self::from_jump(db, &Jump::RunContext(sample.run_id.clone()), origin)
                }
            }
            Jump::RunContext(id) | Jump::RunEval { run_id: id, .. } => Some(Self::Run {
                id: id.clone(),
                eval: match jump {
                    Jump::RunEval { eval_id, .. } => eval_id.clone(),
                    _ => None,
                },
                experiment: origin
                    .filter(|e| db.links.find(e, Role::Uses, id).is_some())
                    .map(str::to_owned),
            }),
            _ => None,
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
    pub fn label(&self, db: &Db) -> (&'static str, String) {
        match self {
            Self::Version {
                id,
                lineage: Some(lin),
            } => ("组件", component_title(db, id, lin).unwrap_or_default()),
            Self::Version { id, .. } => (
                if super::evaluation_tools::is_tool(db, id) { "评测工具" }
                else if super::tree_names::is_model_root(db, id) { "模型" } else { "版本" },
                super::tree_names::version_title(db, id),
            ),
            Self::Research(id) => research_item(db, id)
                .map(|(kind, label, _)| (kind, label))
                .unwrap_or(("研究记录", String::new())),
            Self::Map { id, node } if !node.is_empty() => (
                "流程节点",
                db.method_maps
                    .get(id)
                    .and_then(|m| m.nodes.iter().find(|n| &n.id == node))
                    .map(|n| n.title.clone())
                    .unwrap_or_default(),
            ),
            Self::Experiment(id) => ("实验", experiment_name(db, id)),
            Self::Map { id, .. } => (
                "方法流程",
                db.method_maps
                    .get(id)
                    .map(|m| super::tree_names::map_title(db, m))
                    .unwrap_or_default(),
            ),
            Self::Baseline(id) => (
                "模型",
                super::tree_names::baseline_title(db, id),
            ),
            Self::Run { id, eval, .. } => {
                let label = db
                    .runs
                    .get(id)
                    .map(|r| {
                        let detail = if let Some(ev) =
                            r.evals.iter().find(|e| Some(&e.eval_id) == eval.as_ref())
                        {
                            super::comparisons::eval_text(ev)
                        } else if super::experiment_scope::record_title(r).is_some() {
                            return super::experiment_scope::run_summary(db, r);
                        } else if r.started_at > 0 {
                            rc_core::format_timestamp_ms(r.started_at)
                        } else {
                            "未登记时间".into()
                        };
                        format!("{} · {detail}", super::experiment_scope::run_label(db, r))
                    })
                    .unwrap_or_default();
                (if eval.is_some() { "评测" } else { "运行" }, label)
            }
        }
    }
}

// Distinguish evidence from links such as a plan, a borrowed module or
// a shared question. None of those links can confer ownership of results.
type Links = BTreeMap<Id, Vec<&'static str>>;
fn add(list: &mut Links, id: &str, reason: &'static str) {
    let labels = list.entry(id.into()).or_default();
    if !labels.contains(&reason) {
        labels.push(reason);
    }
}
use super::experiment_scope::role_name as role;
#[derive(Default)]
pub(crate) struct Relations {
    primary_version: Option<Id>,
    versions: Links,
    components: BTreeMap<(Id, Id), &'static str>,
    nodes: BTreeSet<(Id, Id)>,
    evaluations: BTreeSet<Id>,
    whole_runs: BTreeSet<Id>,
    limit_evaluations: bool,
    experiments: Links,
    maps: BTreeSet<Id>,
    research: Links,
    comparisons: Vec<Id>,
    runs: BTreeSet<Id>,
}

fn component_title(db: &Db, vid: &str, lineage: &str) -> Option<String> {
    let c = db
        .snapshot_of_version(vid)?
        .components
        .iter()
        .find(|c| c.lineage_id == lineage)?;
    Some(format!("{} · {}", super::tree_names::component_name(&c.title), super::tree_names::version_title(db, vid)))
}

impl Relations {
    /// Only expand implementations selected by the anchor itself, never peers
    /// of those implementations. A plan gives a destination, not a measurement.
    fn version_uses(&mut self, db: &Db) {
        for r in db
            .runs
            .values()
            .filter(|r| self.versions.contains_key(&r.version_id))
        {
            self.runs.insert(r.id.clone());
        }
        for exp in db.experiments.values() {
            for (rid, side) in db.links.runs_of(&exp.id) {
                if self.runs.contains(rid) {
                    add(&mut self.experiments, &exp.id, role(side));
                }
            }
            if !self.experiments.contains_key(&exp.id)
                && db
                    .links
                    .targets(&exp.id, Role::Plans)
                    .any(|v| self.versions.contains_key(v))
            {
                add(&mut self.experiments, &exp.id, "仅计划");
            }
        }
    }

    fn from_component(&mut self, db: &Db, vid: &Id, lin: &Id) {
        for eid in db.links.sources(lin, Role::Investigates) {
            add(&mut self.experiments, eid, "直接研究组件");
        }
        for source in db.links.sources(lin, Role::Concerns) {
            add(&mut self.research, source, "涉及组件");
            let (edge, why) = if db.questions.contains_key(source) {
                (Role::Addresses, "通过研究问题")
            } else {
                (Role::Tests, "通过假设")
            };
            for eid in db
                .links
                .sources(source, edge)
                .filter(|e| db.experiments.contains_key(*e))
            {
                add(&mut self.experiments, eid, why);
            }
        }
        for other in db.links.targets(lin, Role::RelatedComponent) {
            for version in db.versions.keys() {
                if db
                    .snapshot_of_version(version)
                    .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == *other))
                {
                    self.components
                        .insert((version.clone(), other.clone()), "手动关联");
                    add(&mut self.versions, version, "关联组件所在版本");
                }
            }
        }
        for map in db.method_maps.values() {
            for m in &map.mappings {
                if m.version_id == *vid
                    && matches!(&m.target,rc_core::ImplTarget::Component{lineage_id} if lineage_id==lin)
                {
                    self.maps.insert(map.id.clone());
                    self.nodes.insert((map.id.clone(), m.node_id.clone()));
                }
            }
        }
        for a in db
            .anomalies
            .values()
            .filter(|a| a.observed_lineage_id.as_ref() == Some(lin))
        {
            if db.runs.get(&a.run_id).is_some_and(|r| r.version_id == *vid) {
                self.runs.insert(a.run_id.clone());
                for eid in db.links.sources(&a.run_id, Role::Uses) {
                    add(&mut self.experiments, eid, "观测位置");
                }
                for ph in db.links.targets(&a.id, Role::Exhibits) {
                    add(&mut self.research, ph, "观测到的现象");
                }
            }
        }
        for e in self.experiments.keys() {
            for (rid, _) in db.links.runs_of(e) {
                if db.runs.get(rid).is_some_and(|r| r.version_id == *vid) {
                    self.runs.insert(rid.clone());
                }
            }
        }
    }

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
            } else if let Some(a) = db.anomalies.get(id).filter(|a|a.issue.is_some()) {
                if let Some(v) = a.issue_version(db) { add(&mut self.versions,v,"错误来源"); }
                if !a.run_id.is_empty() { self.runs.insert(a.run_id.clone()); }
                if infer_owners {
                    for e in a.owners(db) { add(&mut self.experiments, e, "错误归属"); }
                }
            } else if let Some(r) = rc_core::derive::evidence_to_run(db, id)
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

    fn verdict(&mut self, db: &Db, id: &str) {
        let Some(v) = db.verdicts.get(id) else { return };
        add(&mut self.research, id, "关联判定");
        add(&mut self.research, &v.hypothesis_id, "判定对象");
        add(&mut self.experiments, &v.experiment_id, "判定所属实验");
        self.evidence(db, &v.evidence, false);
    }

    fn observation(&mut self, db: &Db, o: &rc_core::Observation) {
        add(&mut self.research, &o.id, "观察记录");
        for eid in &o.experiment_ids {
            add(&mut self.experiments, eid, "观察来源");
        }
        for f in &o.findings {
            add(&mut self.research, &f.phenomenon_id, f.relation.label());
        }
        for p in &o.prediction_ids {
            add(&mut self.research, p, "对应预测");
        }
        self.evidence(db, &o.evidence, o.experiment_ids.is_empty());
        for ev in &o.evidence {
            if db.verdicts.contains_key(ev) {
                self.verdict(db, ev);
            }
        }
    }

    fn from_research(&mut self, db: &Db, id: &Id) {
        if research_item(db, id).is_none() {
            return;
        }
        // Evidence nodes are precise. A claim citing a verdict does not gain
        // all other measurements from the verdict's experiment.
        let mut full_experiments = BTreeSet::<Id>::new();
        let mut implementations = BTreeSet::<Id>::new();
        let mut examine = BTreeSet::from([id.clone()]);
        let mut exact = false;
        if db.verdicts.contains_key(id) {
            self.verdict(db, id);
            exact = true;
        }
        if let Some(c) = db.claims.get(id) {
            for vd in &c.verdict_ids {
                self.verdict(db, vd);
            }
            exact = true;
        }
        if let Some(o) = db.observations.get(id) {
            self.observation(db, o);
            exact = true;
        }
        if let Some(pred) = db.predictions.get(id) {
            add(&mut self.research, &pred.hypothesis_id, "所属假设");
            exact = true;
        }
        if let Some(gap) = db.gaps.get(id) {
            for card in &gap.ideal_cards {
                examine.insert(card.clone());
                add(&mut self.research, card, "目标能力");
            }
            for q in db.links.sources(id, Role::SourcedFrom) {
                examine.insert(q.clone());
            }
        }
        if db.cards.contains_key(id) {
            for gap in db
                .gaps
                .values()
                .filter(|g| g.ideal_cards.contains(id) || g.domain_cards.contains(id))
            {
                add(&mut self.research, &gap.id, "相关差距");
            }
        }
        if db.questions.contains_key(id) {
            for edge in [Role::Addresses, Role::Solves] {
                for peer in db
                    .links
                    .sources(id, edge)
                    .filter(|p| db.hypotheses.contains_key(*p) || db.solutions.contains_key(*p))
                {
                    examine.insert(peer.clone());
                }
            }
            for src in db.links.targets(id, Role::SourcedFrom) {
                if db.verdicts.contains_key(src) {
                    self.verdict(db, src);
                }
                if db.hypotheses.contains_key(src) {
                    examine.insert(src.clone());
                }
            }
        }
        if db.solutions.contains_key(id) {
            for h in db
                .links
                .sources(id, Role::Concerns)
                .filter(|p| db.hypotheses.contains_key(*p))
            {
                examine.insert(h.clone());
            }
        }
        for o in db.observations.values() {
            if o.findings.iter().any(|f| &f.phenomenon_id == id) || o.prediction_ids.contains(id) {
                self.observation(db, o);
            }
        }
        for anomaly in db.links.sources(id, Role::Exhibits) {
            self.evidence(db, std::slice::from_ref(anomaly), true);
        }
        for pred in db.predictions.values().filter(|p| p.hypothesis_id == *id) {
            add(&mut self.research, &pred.id, "预期表现");
            for obs in db
                .observations
                .values()
                .filter(|o| o.prediction_ids.contains(&pred.id))
            {
                self.observation(db, obs);
            }
        }
        for l in db.links.iter() {
            let other = if &l.from == id {
                Some(&l.to)
            } else if &l.to == id {
                Some(&l.from)
            } else {
                None
            };
            if let Some(peer) = other {
                if research_item(db, peer).is_some() {
                    add(&mut self.research, peer, l.role.label());
                }
            }
            if exact {
                continue;
            }
            if examine.contains(&l.to) {
                if db.experiments.contains_key(&l.from) {
                    full_experiments.insert(l.from.clone());
                    add(&mut self.experiments, &l.from, l.role.label());
                }
                if db.versions.contains_key(&l.from)
                    && matches!(
                        l.role,
                        Role::ImplementedBy | Role::MotivatedBy | Role::Realizes
                    )
                {
                    implementations.insert(l.from.clone());
                    add(&mut self.versions, &l.from, l.role.label());
                }
            }
            if l.role == Role::Concerns && examine.contains(&l.from) {
                if db.versions.contains_key(&l.to) {
                    add(&mut self.versions, &l.to, "直接涉及");
                }
                for vid in db.versions.keys().filter(|v| {
                    db.snapshot_of_version(v)
                        .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == l.to))
                }) {
                    self.components
                        .insert((vid.clone(), l.to.clone()), "涉及组件");
                    add(&mut self.versions, vid, "涉及组件");
                }
            }
        }
        for map in db
            .method_maps
            .values()
            .filter(|m| m.solution_ids.iter().any(|s| examine.contains(s)))
        {
            self.maps.insert(map.id.clone());
            for vid in map_versions(db, map) {
                add(&mut self.versions, vid, "方法流程映射");
            }
        }
        for eid in &full_experiments {
            for (rid, side) in db.links.runs_of(eid) {
                if let Some(r) = db.runs.get(rid) {
                    self.runs.insert(rid.clone());
                    add(&mut self.versions, &r.version_id, role(side));
                }
            }
            for vid in db.links.targets(eid, Role::Plans) {
                if !self.versions.contains_key(vid) {
                    add(&mut self.versions, vid, "仅计划");
                }
            }
        }
        for r in db
            .runs
            .values()
            .filter(|r| implementations.contains(&r.version_id))
        {
            self.runs.insert(r.id.clone());
            for eid in db.links.sources(&r.id, Role::Uses) {
                add(&mut self.experiments, eid, "实现版本参试");
            }
        }
        for v in &implementations {
            for e in db.links.sources(v, Role::Plans) {
                if !self.experiments.contains_key(e) {
                    add(&mut self.experiments, e, "仅计划");
                }
            }
        }
        for c in db.comparisons.values() {
            let cited = c.eval_ids().all(|e| self.evaluations.contains(e))
                && c.experiment_ids(db)
                    .iter()
                    .any(|e| self.experiments.contains_key(e));
            if cited
                || c.experiment_ids(db)
                    .iter()
                    .any(|e| full_experiments.contains(e))
                || c.eval_ids().any(|e| {
                    db.find_eval(e)
                        .is_some_and(|(r, _)| implementations.contains(&r.version_id))
                })
            {
                self.comparisons.push(c.id.clone());
            }
        }
    }
}

impl Relations {
    // Build destinations only after selecting the anchor's own results. Never use
    // a destination (e.g. a co-participant) to pull in its other experiments.
    fn details(&mut self, db: &Db, focus: &Focus) {
        self.comparisons.sort();
        self.comparisons.dedup();
        let exact_eval = matches!(focus, Focus::Run { eval: Some(_), .. });
        let exact_source = matches!(focus,Focus::Research(id) if db.verdicts.contains_key(id)||db.claims.contains_key(id)||db.observations.contains_key(id)||db.predictions.contains_key(id));
        // Explicit evaluation references are narrower than the run they came
        // from. A record can cite whole runs alongside individual evaluations.
        self.limit_evaluations = exact_eval || (exact_source && !self.evaluations.is_empty());
        let whole = if self.limit_evaluations {
            &self.whole_runs
        } else {
            &self.runs
        };
        for rid in whole {
            if let Some(run) = db.runs.get(rid) {
                self.evaluations
                    .extend(run.evals.iter().map(|ev| ev.eval_id.clone()));
            }
        }
        let cites = |refs: &[Id]| {
            refs.iter().any(|id| {
                self.evaluations.contains(id)
                    || self.comparisons.binary_search(id).is_ok()
                    || (!exact_eval && self.runs.contains(id))
            })
        };
        let whole = matches!(focus, Focus::Experiment(_));
        for v in db.verdicts.values() {
            if exact_source || !self.experiments.contains_key(&v.experiment_id) {
                continue;
            }
            if matches!(focus,Focus::Research(id) if db.hypotheses.contains_key(id) && *id!=v.hypothesis_id)
            {
                continue;
            }
            if matches!(
                focus,
                Focus::Version {
                    lineage: Some(_),
                    ..
                }
            ) && !self.research.contains_key(&v.hypothesis_id)
            {
                continue;
            }
            if whole || cites(&v.evidence) || focus.id() == v.hypothesis_id {
                add(&mut self.research, &v.id, "相关判定");
                add(&mut self.research, &v.hypothesis_id, "判定对象");
            }
        }
        for c in db.claims.values() {
            if c.verdict_ids
                .iter()
                .any(|id| self.research.contains_key(id))
            {
                add(&mut self.research, &c.id, "引用判定");
            }
        }
        for o in db.observations.values() {
            let scoped = o
                .experiment_ids
                .iter()
                .any(|id| self.experiments.contains_key(id));
            if o.evidence.iter().any(|id| id == focus.id())
                || (whole && scoped)
                || (!exact_source && (o.experiment_ids.is_empty() || scoped) && cites(&o.evidence))
            {
                add(&mut self.research, &o.id, "相关观察");
                for f in &o.findings {
                    add(&mut self.research, &f.phenomenon_id, f.relation.label());
                }
            }
        }
        // A lineage may appear in many snapshots. Prefer those actually in the
        // experiment. Before a run exists, preserve all explicit study targets.
        let mut lineages = BTreeMap::new();
        if matches!(
            focus,
            Focus::Experiment(_) | Focus::Run { .. } | Focus::Research(_)
        ) {
            for eid in self.experiments.keys() {
                for lin in db.links.targets(eid, Role::Investigates) {
                    lineages.insert(lin, true);
                }
            }
            for q in self.research.keys() {
                for lin in db.links.targets(q, Role::Concerns) {
                    if rc_core::Kind::of_id(lin) == Some(rc_core::Kind::Lineage) {
                        lineages.entry(lin).or_insert(false);
                    }
                }
            }
            for (lin, manual) in lineages {
                let why = if manual {
                    "实验直接关联"
                } else {
                    "问题或假设涉及"
                };
                let matching: Vec<_> = db
                    .versions
                    .keys()
                    .filter(|vid| {
                        db.snapshot_of_version(vid)
                            .is_some_and(|s| s.components.iter().any(|c| &c.lineage_id == lin))
                    })
                    .collect();
                let scoped = matching.iter().any(|v| self.versions.contains_key(*v));
                for vid in matching {
                    if !scoped || self.versions.contains_key(vid) {
                        self.components.insert((vid.clone(), lin.clone()), why);
                        if !scoped && whole && manual {
                            add(&mut self.versions, vid, "关联组件所在版本");
                        }
                    }
                }
            }
        }
        for map in db.method_maps.values() {
            for m in &map.mappings {
                let direct = matches!(&m.target,rc_core::ImplTarget::Component{lineage_id} if self.components.contains_key(&(m.version_id.clone(),lineage_id.clone())));
                let include = match focus {
                    Focus::Version { id, lineage: None } => &m.version_id == id,
                    Focus::Version {
                        lineage: Some(_), ..
                    } => false,
                    Focus::Map { id, node } => *id == map.id && node.is_empty(),
                    _ => direct || self.versions.contains_key(&m.version_id),
                };
                if include {
                    self.maps.insert(map.id.clone());
                    self.nodes.insert((map.id.clone(), m.node_id.clone()));
                }
            }
        }
        self.research.remove(focus.id());
    }
}

fn map_versions<'a>(db: &'a Db, map: &'a rc_core::MethodMap) -> impl Iterator<Item = &'a Id> {
    db.versions
        .values()
        .filter(move |v| {
            v.method_map_id.as_ref() == Some(&map.id)
                || map.version_id.as_ref() == Some(&v.id)
                || map.mappings.iter().any(|m| m.version_id == v.id)
                || (map.version_id.is_none()
                    && map.baseline_id.is_some()
                    && map.baseline_id == v.baseline_id
                    && map.mappings.is_empty())
        })
        .map(|v| &v.id)
}
impl Relations {
    pub fn for_focus(db: &Db, focus: &Focus) -> Self {
        let mut out = Self::default();
        match focus {
            Focus::Research(id) => out.from_research(db, id),
            Focus::Version {
                id,
                lineage: Some(lin),
            } => {
                if component_title(db, id, lin).is_none() {
                    return out;
                }
                out.from_component(db, id, lin);
            }
            Focus::Version { id, lineage: None } => {
                let Some(v) = db.versions.get(id) else {
                    return out;
                };
                if let Some(parent) = &v.parent_id {
                    add(&mut out.versions, parent, "父版本");
                }
                for other in db.versions.values() {
                    if other.parent_id.as_ref() == Some(id) {
                        add(&mut out.versions, &other.id, "直接派生");
                    }
                    if other.borrows_from.iter().any(|b| b.version_id == *id) {
                        add(&mut out.versions, &other.id, "借用了本版组件");
                    }
                }
                for b in &v.borrows_from {
                    add(&mut out.versions, &b.version_id, "借用来源");
                }
                for r in db.runs.values().filter(|r| r.version_id == *id) {
                    out.runs.insert(r.id.clone());
                }
                for exp in db.experiments.values() {
                    let mut participated = false;
                    for (rid, r) in db.links.runs_of(&exp.id) {
                        if out.runs.contains(rid) {
                            participated = true;
                            add(&mut out.experiments, &exp.id, role(r));
                        }
                    }
                    if participated {
                        // Co-participants are visible; their other experiments stay outside.
                        for (rid, _) in db.links.runs_of(&exp.id) {
                            if let Some(r) = db.runs.get(rid) {
                                add(&mut out.versions, &r.version_id, "同一实验");
                            }
                        }
                    } else if db.links.find(&exp.id, Role::Plans, id).is_some() {
                        add(&mut out.experiments, &exp.id, "仅计划");
                    }
                }
                for map in db.method_maps.values() {
                    if map_versions(db, map).any(|v| v == id) {
                        out.maps.insert(map.id.clone());
                    }
                }
                let components: BTreeSet<_> = db
                    .snapshot_of_version(id)
                    .into_iter()
                    .flat_map(|s| &s.components)
                    .map(|c| &c.lineage_id)
                    .collect();
                let mut linked_components = BTreeSet::new();
                for link in db.links.iter() {
                    let touches = |end: &Id| end == id || components.contains(end);
                    match link.role {
                        Role::Concerns if touches(&link.to) => add(
                            &mut out.research,
                            &link.from,
                            if link.to == *id {
                                "涉及版本"
                            } else {
                                "涉及组件"
                            },
                        ),
                        Role::MotivatedBy | Role::ImplementedBy | Role::Realizes
                            if link.from == *id =>
                        {
                            add(&mut out.research, &link.to, link.role.label())
                        }
                        Role::BorrowsFrom if link.from == *id => {
                            if db.versions.contains_key(&link.to) {
                                add(&mut out.versions, &link.to, "借用来源");
                            } else {
                                linked_components.insert(&link.to);
                            }
                        }
                        Role::BorrowsFrom if touches(&link.to) => {
                            add(&mut out.versions, &link.from, "借用了本版组件")
                        }
                        Role::RelatedComponent if touches(&link.from) => {
                            linked_components.insert(&link.to);
                        }
                        Role::RelatedComponent if touches(&link.to) => {
                            linked_components.insert(&link.from);
                        }
                        Role::Investigates
                            if touches(&link.to) && !out.experiments.contains_key(&link.from) =>
                        {
                            add(&mut out.experiments, &link.from, "仅关联组件")
                        }
                        _ => {}
                    }
                }
                if !linked_components.is_empty() {
                    for other in db.versions.values() {
                        if db.snapshot_of_version(&other.id).is_some_and(|s| {
                            s.components
                                .iter()
                                .any(|c| linked_components.contains(&c.lineage_id))
                        }) {
                            add(&mut out.versions, &other.id, "组件关联");
                        }
                    }
                }
            }
            Focus::Experiment(id) => {
                if !db.experiments.contains_key(id) {
                    return out;
                }
                add(&mut out.experiments, id, "本实验");
                for (rid, r) in db.links.runs_of(id) {
                    if let Some(run) = db.runs.get(rid) {
                        out.runs.insert(rid.clone());
                        add(&mut out.versions, &run.version_id, role(r));
                    }
                }
                for vid in db.links.targets(id, Role::Plans) {
                    if !out.versions.contains_key(vid) {
                        add(&mut out.versions, vid, "仅计划");
                    }
                }
            }
            Focus::Run {
                id,
                experiment,
                eval,
            } => {
                let Some(run) = db.runs.get(id) else {
                    return out;
                };
                if experiment
                    .as_ref()
                    .is_some_and(|e| db.links.find(e, Role::Uses, id).is_none())
                    || eval
                        .as_ref()
                        .is_some_and(|e| !run.evals.iter().any(|v| &v.eval_id == e))
                {
                    return out;
                }
                if let Some(ev) = eval {
                    out.evaluations.insert(ev.clone());
                }
                out.runs.insert(id.clone());
                add(&mut out.versions, &run.version_id, "运行版本");
                for eid in db
                    .links
                    .sources(id, Role::Uses)
                    .filter(|e| experiment.as_ref().is_none_or(|exp| exp == *e))
                {
                    add(&mut out.experiments, eid, "使用此运行");
                }
            }
            Focus::Map { id, node } => {
                let Some(map) = db.method_maps.get(id) else {
                    return out;
                };
                if !node.is_empty() && !map.nodes.iter().any(|n| n.id == *node) {
                    return out;
                }
                out.maps.insert(id.clone());
                if node.is_empty() {
                    for vid in map_versions(db, map) {
                        add(&mut out.versions, vid, "对应实现");
                    }
                    for sid in &map.solution_ids {
                        add(&mut out.research, sid, "方法方案");
                    }
                }
                for m in map
                    .mappings
                    .iter()
                    .filter(|m| node.is_empty() || m.node_id == *node)
                {
                    add(&mut out.versions, &m.version_id, "步骤映射");
                    if let rc_core::ImplTarget::Component { lineage_id } = &m.target {
                        out.components
                            .insert((m.version_id.clone(), lineage_id.clone()), "步骤实现");
                        for eid in db.links.sources(lineage_id, Role::Investigates) {
                            add(&mut out.experiments, eid, "实验直接关联此步骤的组件");
                        }
                    }
                }
                out.version_uses(db);
            }
            Focus::Baseline(id) => {
                if !db.baselines.contains_key(id) {
                    return out;
                }
                for v in db
                    .versions
                    .values()
                    .filter(|v| v.baseline_id.as_ref() == Some(id))
                {
                    add(&mut out.versions, &v.id, "模型版本");
                }
                out.maps.extend(
                    db.method_maps
                        .values()
                        .filter(|m| m.baseline_id.as_ref() == Some(id))
                        .map(|m| m.id.clone()),
                );
                out.version_uses(db);
            }
        }
        // An evaluation must actually be used, even for an experiment which
        // includes several unrelated pairs of versions.
        for c in db.comparisons.values() {
            let include = match focus {
                Focus::Version {
                    lineage: Some(_), ..
                } => {
                    c.eval_ids().any(|e| {
                        db.find_eval(e)
                            .is_some_and(|(r, _)| out.runs.contains(&r.id))
                    }) && c
                        .experiment_ids(db)
                        .iter()
                        .any(|e| out.experiments.contains_key(e))
                }
                Focus::Version { .. } | Focus::Map { .. } | Focus::Baseline(_) => {
                    c.eval_ids().any(|e| {
                        db.find_eval(e)
                            .is_some_and(|(r, _)| out.runs.contains(&r.id))
                    })
                }
                Focus::Experiment(id) => c.experiment_ids(db).contains(id),
                Focus::Run {
                    id,
                    eval,
                    experiment,
                } => {
                    c.eval_ids().any(|e| {
                        eval.as_ref().is_none_or(|x| x == e)
                            && db.find_eval(e).is_some_and(|(r, _)| &r.id == id)
                    }) && experiment
                        .as_ref()
                        .is_none_or(|x| c.experiment_ids(db).contains(x))
                }
                _ => false,
            };
            if !include {
                continue;
            }
            out.comparisons.push(c.id.clone());
            if matches!(focus, Focus::Version { lineage: None, .. }) {
                for e in c.eval_ids() {
                    if let Some((run, _)) = db.find_eval(e) {
                        add(&mut out.versions, &run.version_id, "直接比较");
                    }
                }
            }
        }
        if let Some(id) = focus.version() {
            if db.versions.contains_key(id) {
                out.primary_version = Some(id.into());
            }
            out.versions.remove(id);
        }
        out.versions.retain(|id, _| db.versions.contains_key(id));
        out.experiments
            .retain(|id, _| db.experiments.contains_key(id));
        if matches!(
            focus,
            Focus::Experiment(_) | Focus::Run { .. } | Focus::Baseline(_) | Focus::Research(_)
        ) {
            for map in db.method_maps.values() {
                if map_versions(db, map).any(|v| out.versions.contains_key(v)) {
                    out.maps.insert(map.id.clone());
                }
            }
        }
        // A shared experiment may test several rival hypotheses. Opening a
        // particular verdict must not suggest it applies to all the others.
        let narrow = matches!(focus,Focus::Research(id) if db.hypotheses.contains_key(id)
            || db.verdicts.contains_key(id) || db.claims.contains_key(id)
            || db.observations.contains_key(id) || db.predictions.contains_key(id))
            || matches!(
                focus,
                Focus::Version {
                    lineage: Some(_),
                    ..
                }
            );
        for eid in out.experiments.keys() {
            for r in [Role::Addresses, Role::Tests, Role::Retests, Role::Measures] {
                if narrow && r == Role::Tests {
                    continue;
                }
                for item in db.links.targets(eid, r) {
                    add(&mut out.research, item, r.label());
                }
            }
        }
        out.details(db, focus);
        out
    }
    pub(crate) fn version_ids(&self) -> Vec<Id> {
        self.primary_version
            .iter()
            .chain(self.versions.keys())
            .cloned()
            .collect()
    }
    pub(crate) fn experiment_ids(&self) -> Vec<Id> {
        self.experiments.keys().cloned().collect()
    }
    pub(crate) fn map_ids(&self) -> Vec<Id> {
        self.maps.iter().cloned().collect()
    }
    pub(crate) fn run_ids(&self) -> Vec<Id> {
        self.runs.iter().cloned().collect()
    }
    pub(crate) fn evaluation_ids(&self) -> Option<Vec<Id>> {
        self.limit_evaluations
            .then(|| self.evaluations.iter().cloned().collect())
    }
    pub(crate) fn comparison_ids(&self) -> Vec<Id> {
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

pub(crate) enum Go {
    Jump(Jump),
    Page(Page),
    Clear,
}

fn research_item(db: &Db, id: &Id) -> Option<(&'static str, String, Jump)> {
    if let Some(v) = db.verdicts.get(id) {
        let text = db
            .hypotheses
            .get(&v.hypothesis_id)
            .map(|h| h.statement.as_str())
            .unwrap_or(v.note.as_str());
        return Some((
            "判定",
            format!("{} · {}", v.verdict.label(), text),
            Jump::Verdict(id.clone()),
        ));
    }
    if let Some(c) = db.claims.get(id) {
        return Some(("结论", c.statement.clone(), Jump::Claim(id.clone())));
    }
    if let Some(o) = db.observations.get(id) {
        return Some(("观察", o.text.clone(), Jump::Observation(id.clone())));
    }
    if let Some(p) = db.predictions.get(id) {
        return Some(("预测", p.expected.clone(), Jump::Prediction(id.clone())));
    }
    if let Some(g) = db.gaps.get(id) {
        return Some(("差距", g.title.clone(), Jump::Gap(id.clone())));
    }
    if let Some(q) = db.questions.get(id) {
        return Some(("问题", q.title.clone(), Jump::Question(id.clone())));
    }
    if let Some(h) = db.hypotheses.get(id) {
        return Some(("假设", h.statement.clone(), Jump::Hypothesis(id.clone())));
    }
    if let Some(p) = db.phenomena.get(id) {
        return Some(("现象", p.title.clone(), Jump::Phenomenon(id.clone())));
    }
    if let Some(s) = db.solutions.get(id) {
        return Some(("方案", s.title.clone(), Jump::Solution(id.clone())));
    }
    if let Some(c) = db.cards.get(id) {
        if db
            .project
            .as_ref()
            .is_some_and(|p| p.domain_model_id == c.model_id)
        {
            return Some(("领域卡", c.title.clone(), Jump::DomainCard(id.clone())));
        }
        return Some((
            "能力",
            c.title.clone(),
            Jump::CapabilityDiagnostics(id.clone()),
        ));
    }
    None
}

pub(crate) fn destination(db: &Db, id: &str) -> Option<Jump> {
    if db.anomalies.get(id).is_some_and(|a| super::error_image_io::attachment_paths(&a.sample_ref).is_some()) {
        return Some(Jump::ErrorImage(id.into()));
    }
    if let Some(issue) = db.anomalies.get(id).and_then(|a| a.issue.as_ref()) {
        return Some(Jump::ExperimentErrors(issue.experiment_id.clone()));
    }
    if db.versions.contains_key(id) {
        return Some(Jump::VersionDetails(id.into()));
    }
    if db.baselines.contains_key(id) {
        return Some(Jump::BaselineComponent {
            baseline_id: id.into(),
            version_id: Id::new(),
            lineage_id: None,
        });
    }
    if rc_core::Kind::of_id(id) == Some(rc_core::Kind::Lineage) {
        let mut owners = db.versions.values().filter(|v| {
            db.snapshot_of_version(&v.id)
                .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == id))
        });
        let v = owners.next()?;
        if owners.next().is_some() {
            return None;
        }
        return Some(Jump::BaselineComponent {
            baseline_id: v.baseline_id.clone().unwrap_or_default(),
            version_id: v.id.clone(),
            lineage_id: Some(id.into()),
        });
    }
    if db.experiments.contains_key(id) {
        return Some(Jump::ExperimentResults(id.into()));
    }
    if db.runs.contains_key(id) {
        return Some(Jump::RunEval {
            run_id: id.into(),
            eval_id: None,
        });
    }
    if let Some((r, _)) = db.find_eval(id) {
        return Some(Jump::RunEval {
            run_id: r.id.clone(),
            eval_id: Some(id.into()),
        });
    }
    if db.method_maps.contains_key(id) {
        return Some(Jump::MethodNode {
            map_id: id.into(),
            node_id: String::new(),
        });
    }
    if db.comparisons.contains_key(id) {
        return Some(Jump::Comparison(id.into()));
    }
    if let Some((_, _, jump)) = research_item(db, &id.to_owned()) {
        return Some(jump);
    }
    if let Some(map) = db
        .method_maps
        .values()
        .find(|m| m.nodes.iter().any(|n| n.id == id))
    {
        return Some(Jump::MethodNode {
            map_id: map.id.clone(),
            node_id: id.into(),
        });
    }
    None
}

impl Relations {
    pub fn show(&self, ui: &mut Ui, db: &Db, focus: &Focus, page: Page) -> Option<Go> {
        let (kind, name) = focus.label(db);
        self.menu(ui,db,focus,page,&format!("{kind} · {name}"),true)
    }

    pub(crate) fn scoped(&self, ui: &mut Ui, db: &Db, title: &str) -> Option<Jump> {
        let neutral = Focus::Research(String::new());
        match self.menu(ui,db,&neutral,Page::Metro,title,false) {
            Some(Go::Jump(j)) => Some(j),
            _ => None,
        }
    }

    fn menu(&self, ui: &mut Ui, db: &Db, focus: &Focus, page: Page, title: &str, global: bool) -> Option<Go> {
        let mut go = None;
        ui.set_width(244.);
        ui.spacing_mut().item_spacing.y = 3.;
        ui.spacing_mut().button_padding = egui::vec2(8., 5.);
        ui.add(egui::Label::new(egui::RichText::new(title).small().weak())
            .truncate()).on_hover_text(title);
        ui.separator();
        let results = !self.runs.is_empty() || !self.comparisons.is_empty()
            || matches!(focus, Focus::Version { .. } | Focus::Experiment(_) | Focus::Run { .. });
        if global && page != Page::RunsCompare && results && ui.button("查看实验结果").clicked() {
            go = Some(Go::Page(Page::RunsCompare));
        }
        if !self.experiments.is_empty() && !matches!(focus,Focus::Experiment(_)) {
            ui.menu_button(format!("关联实验 · {}",self.experiments.len()), |ui| {
                ui.set_max_width(416.);
                let mut experiments=self.experiments.iter().collect::<Vec<_>>();
                let indirect=|id:&str|focus.version().is_some_and(|v|super::cards::participation(db,v,id).is_none());
                experiments.sort_by_key(|(id,_)|(indirect(id),db.experiments.get(*id).map(|e|e.seq)));
                egui::ScrollArea::vertical().max_height(306.).show(ui, |ui| {
                    let mut secondary=false;
                    for (id, why) in experiments {
                        if !secondary && indirect(id) {
                            ui.separator();
                            ui.weak("间接关联 · 本版未参与");
                            secondary=true;
                        }
                        if ui.button(experiment_name(db,id)).on_hover_text(why.join("、")).clicked() {
                            go=Some(Go::Jump(Jump::ExperimentResults(id.clone())));
                            ui.close();
                        }
                    }
                });
            });
        }
        if !self.versions.is_empty() {
            ui.menu_button(format!("模型与版本 · {}",self.versions.len()), |ui| {
                ui.set_max_width(416.);
                egui::ScrollArea::vertical().max_height(306.).show(ui, |ui| {
                    for (id, why) in &self.versions {
                        if let Some(target)=destination(db,id) {
                            if ui.button(version_name(db,id)).on_hover_text(why.join("、")).clicked() {
                                go=Some(Go::Jump(target));ui.close();
                            }
                        }
                    }
                });
            });
        }
        if page != Page::Baselines && focus.version().is_some() && ui.button("实现架构").clicked() {
            go=Some(Go::Page(Page::Baselines));
        }
                    if !self.maps.is_empty() && !matches!(focus, Focus::Map { .. }) {
                        ui.menu_button(format!("方法流程 · {}", self.maps.len()), |ui| {
                            for id in &self.maps {
                                if let Some(map) = db.method_maps.get(id) {
                                    if ui.button(super::tree_names::map_title(db, map)).clicked() {
                                        go = Some(Go::Jump(Jump::MethodNode {
                                            map_id: id.clone(),
                                            node_id: String::new(),
                                        }));
                                        ui.close();
                                    }
                                }
                            }
                        });
                    }
                    if !self.components.is_empty() || !self.nodes.is_empty() {
                        ui.menu_button(
                            format!("组件与步骤 · {}", self.components.len() + self.nodes.len()),
                            |ui| {
                                ui.set_max_width(460.);
                                egui::ScrollArea::vertical()
                                    .max_height(320.)
                                    .show(ui, |ui| {
                                        for ((vid, lin), why) in &self.components {
                                            let Some(label) = component_title(db, vid, lin) else {
                                                continue;
                                            };
                                            if ui.button(format!("{why} · {label}")).clicked() {
                                                go = Some(Go::Jump(Jump::BaselineComponent {
                                                    baseline_id: db
                                                        .versions
                                                        .get(vid)
                                                        .and_then(|v| v.baseline_id.clone())
                                                        .unwrap_or_default(),
                                                    version_id: vid.clone(),
                                                    lineage_id: Some(lin.clone()),
                                                }));
                                                ui.close();
                                            }
                                        }
                                        for (mid, nid) in &self.nodes {
                                            let Some(map) = db.method_maps.get(mid) else {
                                                continue;
                                            };
                                            let Some(node) =
                                                map.nodes.iter().find(|n| &n.id == nid)
                                            else {
                                                continue;
                                            };
                                            if ui
                                                .button(format!("{} · {}", super::tree_names::map_title(db, map), node.title))
                                                .clicked()
                                            {
                                                go = Some(Go::Jump(Jump::MethodNode {
                                                    map_id: mid.clone(),
                                                    node_id: nid.clone(),
                                                }));
                                                ui.close();
                                            }
                                        }
                                    });
                            },
                        );
                    }
                    if !self.runs.is_empty() || !self.comparisons.is_empty() {
                        ui.menu_button("原始证据", |ui| {
                            ui.set_max_width(460.);
                            egui::ScrollArea::vertical()
                                .max_height(320.)
                                .show(ui, |ui| {
                                    for cid in &self.comparisons {
                                        let Some(c) = db.comparisons.get(cid) else {
                                            continue;
                                        };
                                        if ui.button(format!("比较 · {}", c.title)).clicked() {
                                            go = Some(Go::Jump(Jump::CompareWindows(vec![
                                                cid.clone()
                                            ])));
                                            ui.close();
                                        }
                                    }
                                    for rid in &self.runs {
                                        let Some(run) = db.runs.get(rid) else {
                                            continue;
                                        };
                                        if ui
                                            .button(format!("运行 · {}", super::experiment_scope::run_summary(db, run)))
                                            .on_hover_text(rid)
                                            .clicked()
                                        {
                                            go = Some(Go::Jump(Jump::RunEval {
                                                run_id: rid.clone(),
                                                eval_id: None,
                                            }));
                                            ui.close();
                                        }
                                        for ev in run
                                            .evals
                                            .iter()
                                            .filter(|ev| self.evaluations.contains(&ev.eval_id))
                                        {
                                            if ui
                                                .button(format!(
                                                    "    评测 · {}",
                                                    super::comparisons::eval_text(ev)
                                                ))
                                                .clicked()
                                            {
                                                go = Some(Go::Jump(Jump::RunEval {
                                                    run_id: rid.clone(),
                                                    eval_id: Some(ev.eval_id.clone()),
                                                }));
                                                ui.close();
                                            }
                                        }
                                    }
                                });
                        });
                    }
                    let items = self
                        .research
                        .iter()
                        .filter_map(|(id, why)| {
                            research_item(db, id).map(|(kind,title,jump)| {
                                let jump = if !global && db.cards.contains_key(id) {
                                    Jump::DomainCard(id.clone())
                                } else { jump };
                                (why.join(" · "), (kind,title,jump))
                            })
                        })
                        .collect::<Vec<_>>();
                    if !items.is_empty() {
                        ui.menu_button(format!("研究线索 · {}", items.len()), |ui| {
                            ui.set_max_width(460.);
                            egui::ScrollArea::vertical()
                                .max_height(320.)
                                .show(ui, |ui| {
                                    for (why, (kind, title, jump)) in items {
                                        if ui
                                            .button(format!("{kind} · {title}"))
                                            .on_hover_text(why)
                                            .clicked()
                                        {
                                            go = Some(Go::Jump(jump));
                                            ui.close();
                                        }
                                    }
                                });
                        });
                    }
        if !global {
            if self.experiments.is_empty() && self.versions.is_empty() && self.maps.is_empty()
                && self.components.is_empty() && self.nodes.is_empty() && self.runs.is_empty()
                && self.comparisons.is_empty() && self.research.is_empty() {
                ui.weak("暂无关联记录");
            }
            return go;
        }
        ui.separator();
        if ui.button("跨实验统计").clicked() { go=Some(Go::Page(Page::Statistics)); }
        if ui.button("取消筛选").on_hover_text("恢复本页全部项目记录").clicked() {
            go=Some(Go::Clear);
        }
        go
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Link, Store};

    fn demo() -> Db {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "关联视图").unwrap();
        workspace::create_demo(&space).unwrap().1
    }
    fn version(id: &str) -> Focus {
        Focus::Version {
            id: id.into(),
            lineage: None,
        }
    }

    #[test]
    fn tree_focus_related_versions_do_not_import_their_other_experiments() {
        let mut db = demo();
        // Two experiments share the parent. The selected child ran in only one.
        let r = Relations::for_focus(&db, &version("mv_a1"));
        assert!(r.versions["mv_a0"].contains(&"父版本"));
        assert!(r.versions["mv_a0"].contains(&"同一实验"));
        assert!(!r.versions.contains_key("mv_a2"));
        assert!(!r.experiments.contains_key("exp_verify"));
        assert!(r.experiments.contains_key("exp_distinguish"));
        assert_eq!(r.comparisons, ["cmp_budget"]);
        assert!(r.research.contains_key("h_cause_budget"));
        db.links
            .insert(Link::new("exp_verify", Role::Plans, "mv_a1"))
            .unwrap();
        let r = Relations::for_focus(&db, &version("mv_a1"));
        assert_eq!(r.experiments["exp_verify"], ["仅计划"]);
        assert_eq!(r.comparisons, ["cmp_budget"]);
        assert!(!r.versions.contains_key("mv_b1"));
        // Adding an explicit component relation may reveal a version, never its other results.
        let a = &db.snapshot_of_version("mv_a1").unwrap().components[0].lineage_id;
        let b = &db.snapshot_of_version("mv_b1").unwrap().components[0].lineage_id;
        db.links
            .insert(Link::new(b.clone(), Role::RelatedComponent, a.clone()))
            .unwrap();
        let r = Relations::for_focus(&db, &version("mv_a1"));
        assert!(r.versions["mv_b1"].contains(&"组件关联"));
        assert_eq!(r.comparisons, ["cmp_budget"]);
    }
    #[test]
    fn tree_focus_only_experiment_members_and_shared_pages_stay_open() {
        let db = demo();
        let e = Focus::Experiment("exp_distinguish".into());
        let r = Relations::for_focus(&db, &e);
        assert!(r.versions["mv_a0"].contains(&"用作对照"));
        assert!(r.versions["mv_a1"].contains(&"本次测试"));
        assert_eq!(r.versions["mv_b0"], ["仅计划"]);
        assert_eq!(r.runs.len(), 2);
        assert_eq!(r.comparisons, ["cmp_budget"]);
        assert!(!r.versions.contains_key("mv_a2"));
        for page in [
            Page::Compare,
            Page::Domain,
            Page::Ideal,
            Page::Metro,
            Page::SpaceDomain,
            Page::Research,
            Page::Claims,
            Page::Statistics,
            Page::Phenomena,
        ] {
            assert!(!local(page));
        }
        let j = destination(&db, "run_a0").unwrap();
        let run = Focus::from_jump(&db, &j, e.experiment()).unwrap();
        let r = Relations::for_focus(&db, &run);
        assert_eq!(r.experiments.len(), 1);
        assert!(r.experiments.contains_key("exp_distinguish"));
        let gone = Relations::for_focus(&db, &version("mv_removed"));
        assert!(
            gone.experiments.is_empty() && gone.versions.is_empty() && gone.comparisons.is_empty()
        );
    }

    #[test]
    fn navigator44_verdict_and_claim_keep_only_their_cited_evidence() {
        let db = demo();
        let verdict = Focus::from_jump(&db, &Jump::Verdict("vd_sol_a".into()), None).unwrap();
        let r = Relations::for_focus(&db, &verdict);
        assert_eq!(r.experiment_ids(), ["exp_verify"]);
        assert_eq!(r.run_ids(), ["run_a2", "run_a2_abl"]);
        assert!(r.research.contains_key("clm_1"));
        assert!(!r.research.contains_key("vd_sol_b"));
        assert!(!r.evaluations.contains("eval_b1_lat"));
        assert_eq!(
            r.evaluation_ids().unwrap(),
            ["eval_a2_abl_v1", "eval_a2_lat", "eval_a2_v1"]
        );
        assert!(matches!(
            destination(&db, "vd_sol_a"),
            Some(Jump::Verdict(_))
        ));
        let eval = destination(&db, "eval_a2_lat").unwrap();
        let eval = Focus::from_jump(&db, &eval, None).unwrap();
        assert_eq!(
            Relations::for_focus(&db, &eval).evaluation_ids().unwrap(),
            ["eval_a2_lat"]
        );
        assert!(Relations::for_focus(&db, &version("mv_a2"))
            .evaluation_ids()
            .is_none());
        let claim = Relations::for_focus(&db, &Focus::Research("clm_1".into()));
        assert_eq!(claim.run_ids(), ["run_a2", "run_a2_abl", "run_b1"]);
        for id in ["q_sci_1", "gap_boundaries", "card_i1"] {
            let r = Relations::for_focus(&db, &Focus::Research(id.into()));
            assert_eq!(r.experiment_ids(), ["exp_distinguish", "exp_verify"]);
            assert!(r.evaluation_ids().is_none());
        }
        let h = Relations::for_focus(&db, &Focus::Research("h_cause_budget".into()));
        assert!(h.research.contains_key("vd_h2"));
        assert!(!h.research.contains_key("vd_h1"));
        let first = Relations::for_focus(&db, &Focus::Research("vd_h1".into()));
        assert!(first.research.contains_key("h_cause_boundary"));
        assert!(!first.research.contains_key("h_cause_budget"));
    }
    #[test]
    fn navigator44_method_node_selects_all_and_only_its_mapped_versions() {
        let mut db = demo();
        let node = Focus::Map {
            id: "mm_retrieval_flow".into(),
            node: "mn_retrieve".into(),
        };
        assert_eq!(node.id(), "mn_retrieve");
        let r = Relations::for_focus(&db, &node);
        assert_eq!(r.version_ids(), ["mv_a0"]);
        assert_eq!(r.experiment_ids(), ["exp_distinguish", "exp_verify"]);
        let map = db.method_maps.get_mut("mm_retrieval_flow").unwrap();
        let mut other = map.mappings[0].clone();
        other.id = "map_other".into();
        other.version_id = "mv_a1".into();
        map.mappings.push(other);
        let r = Relations::for_focus(&db, &node);
        assert_eq!(r.version_ids(), ["mv_a0", "mv_a1"]);
        assert_eq!(r.run_ids(), ["run_a0", "run_a1"]);
        assert_eq!(r.version(&node), None);
    }
    #[test]
    fn navigator44_manual_component_links_are_bidirectional_and_local() {
        let mut db = demo();
        let part = Focus::Version {
            id: "mv_a0".into(),
            lineage: Some("lin_a_ret".into()),
        };
        let r = Relations::for_focus(&db, &part);
        assert_eq!(r.experiment_ids(), ["exp_distinguish"]);
        assert_eq!(r.run_ids(), ["run_a0"]);
        assert_eq!(r.map_ids(), ["mm_retrieval_flow"]);
        db.links
            .insert(Link::new("exp_verify", Role::Investigates, "lin_a_ret"))
            .unwrap();
        let r = Relations::for_focus(&db, &part);
        assert_eq!(r.experiment_ids(), ["exp_distinguish", "exp_verify"]);
        assert_eq!(r.run_ids(), ["run_a0"]);
        let back = Relations::for_focus(&db, &Focus::Experiment("exp_verify".into()));
        assert!(back
            .components
            .contains_key(&("mv_a0".into(), "lin_a_ret".into())));
        assert!(!back.versions.contains_key("mv_a1"));
    }
}
