//! Projection of the project. Relations are never inferred from names, order or shared runs.
//! The project's stable entity IDs are the only card identifiers. No parallel sequence,
//! duplicates, or persisted relation cache. Rebuild from the same snapshot after edits or undo.
use crate::{Block, CardRole, Db, Id, Kind, ModelKind, Role};
use std::collections::BTreeMap;

mod catalog;
#[cfg(test)]
mod checks;
mod frameworks;
pub mod relations;
pub mod edit;
pub mod draft;
pub mod tools;
pub mod tree;
pub use catalog::{version_name, Location};
pub fn operator_card_id(lineage:&str,graph:&str,node:&str)->Id {catalog::key(&["op",lineage,graph,node])}
pub fn step_card_id(map:&str,node:&str)->Id {catalog::step(map,node)}
pub use frameworks::{frameworks, Framework};

pub const TYPES: &[Kind] = &[
    Kind::Experiment,
    Kind::Question,
    Kind::Hypothesis,
    Kind::Solution,
    Kind::Phenomenon,
    Kind::Observation,
    Kind::Prediction,
    Kind::Verdict,
    Kind::Claim,
    Kind::Gap,
    Kind::Card,
    Kind::MethodMap,
    Kind::Baseline,
    Kind::Version,
    Kind::Lineage,
    Kind::ComputeGraph,
    Kind::Run,
    Kind::Comparison,
    Kind::RunContext,
    Kind::Dataset,
    Kind::Slice,
    Kind::Trace,
    Kind::Anomaly,
    Kind::ErrorPattern,
    Kind::Material,
    Kind::Paper,
    Kind::Criterion,
    Kind::Decision,
    Kind::Revision,
];

#[derive(Clone)]
pub struct Entry {
    pub kind: Kind,
    pub label: &'static str,
    pub title: String,
    pub body: String,
    pub meta: String,
    order: u32,
}

#[derive(Default)]
pub struct CardLibrary {
    pub computations: BTreeMap<Id, crate::studio::flow::Flow>,
    pub issue_cards: BTreeMap<Id, Id>,

    pub frameworks: BTreeMap<Id, Framework>,
    pub locations: BTreeMap<Id, Location>,
    /// Keep the scope of an implementation edge even when its endpoints are reused.
    pub versions: BTreeMap<(Id, Id), std::collections::BTreeSet<Id>>,
    pub aliases: BTreeMap<Id, std::collections::BTreeSet<String>>,
    pub nodes: BTreeMap<Id, Entry>,
    pub neighbours: BTreeMap<Id, std::collections::BTreeSet<Id>>,
    pub edges: BTreeMap<(Id, Id), Vec<String>>,
}

fn plain(blocks: &[Block]) -> String {
    blocks
        .iter()
        .map(|b| b.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
}

pub fn category(kind: Kind) -> &'static str {
    match kind {
        Kind::Question => "研究问题",
        Kind::Hypothesis => "假设",
        Kind::Prediction => "预测",
        Kind::Phenomenon => "现象",
        Kind::Experiment => "实验",
        Kind::Observation => "观察",
        Kind::Verdict => "判定",
        Kind::Claim => "结论",
        Kind::Solution => "方案",
        Kind::Gap => "差距",
        Kind::Card => "领域与能力",
        Kind::MethodMap => "方法",
        Kind::Baseline => "模型",
        Kind::Version => "模型版本",
        Kind::Lineage => "实现架构",
        Kind::ComputeGraph => "计算与源码",
        Kind::Run => "运行与评测",
        Kind::Comparison => "结果比较",
        Kind::RunContext => "运行条件",
        Kind::Dataset => "数据集",
        Kind::Slice => "数据切片",
        Kind::Trace => "运行轨迹",
        Kind::Anomaly => "实验错误",
        Kind::ErrorPattern => "错误模式",
        Kind::Material => "来源材料",
        Kind::Paper => "论文",
        Kind::Criterion => "判据",
        Kind::Decision => "研究决策",
        Kind::Revision => "历史修订",
        _ => "记录",
    }
}

pub fn capability(db: &Db, id: &str) -> bool {
    db.cards.get(id).is_some_and(|c| {
        c.parent_id.is_some()
            && matches!(c.role, None | Some(CardRole::Capability))
            && db
                .models
                .get(&c.model_id)
                .is_some_and(|m| m.kind == ModelKind::Ideal)
    })
}

pub fn is_research(k: Kind) -> bool {
    matches!(
        k,
        Kind::Experiment
            | Kind::Question
            | Kind::Hypothesis
            | Kind::Phenomenon
            | Kind::Solution
            | Kind::Verdict
            | Kind::Prediction
            | Kind::Observation
            | Kind::Claim
            | Kind::Gap
            | Kind::Card
    )
}

impl CardLibrary {
    /// Exactly one hop from the selected anchors. A shared evaluation or component
    /// must not pull the rest of another experiment into this selection.
    pub fn related(
        &self,
        anchors: &std::collections::BTreeSet<Id>,
    ) -> std::collections::BTreeSet<Id> {
        relations::neighbours(self,anchors,None)
    }

    pub fn build(db: &Db) -> Self {
        Self::build_in(db, db)
    }

    pub fn build_in(db: &Db, space: &Db) -> Self {
        let mut g = Self::default();
        let mut add =
            |id: &Id, kind, order, label: &'static str, title: &str, body: String, meta: String| {
                g.nodes.insert(
                    id.clone(),
                    Entry {
                        kind,
                        order,
                        label,
                        title: title.to_owned(),
                        body: if title == body { String::new() } else { body },
                        meta,
                    },
                );
            };
        for e in db.experiments.values() {
            let runs = crate::derive::experiment_measurements(db, &e.id).count();
            let detail = plain(&e.result);
            // Search the study design without crowding the result on the card.
            let aliases = g.aliases.entry(e.id.clone()).or_default();
            for text in std::iter::once(&e.purpose).chain(e.design.iter().map(|b| &b.text)) {
                if !text.is_empty() {
                    aliases.insert(text.clone());
                }
            }
            let status = if runs == 0 {
                crate::derive::experiment_status(db, &e.id)
                    .label()
                    .to_owned()
            } else {
                format!("{runs} 次运行")
            };
            add(
                &e.id,
                Kind::Experiment,
                e.seq,
                "实验",
                &e.title,
                if detail.is_empty() {
                    e.purpose.clone()
                } else {
                    detail
                },
                format!("{}  ·  {status}", e.purpose_kind.label()),
            );
        }
        for q in db.questions.values() {
            add(
                &q.id,
                Kind::Question,
                q.seq,
                q.kind.label(),
                &q.title,
                plain(&q.body),
                if q.closed { "已关闭" } else { "开放中" }.into(),
            );
        }
        for o in db.observations.values() {
            add(
                &o.id,
                Kind::Observation,
                0,
                "观察",
                &o.text,
                o.conditions.clone(),
                o.source.clone(),
            );
        }
        for p in db.phenomena.values() {
            add(
                &p.id,
                Kind::Phenomenon,
                0,
                "现象",
                &p.title,
                p.statement.clone(),
                p.conditions.clone(),
            );
        }
        for p in db.predictions.values() {
            add(
                &p.id,
                Kind::Prediction,
                0,
                "预测",
                &p.expected,
                p.conditions.clone(),
                if p.retrospective {
                    "事后补记".into()
                } else {
                    p.target.clone()
                },
            );
        }
        for h in db.hypotheses.values() {
            add(
                &h.id,
                Kind::Hypothesis,
                h.seq,
                h.kind.label(),
                &h.statement,
                h.predictions.join("  ·  "),
                h.origin.label().into(),
            );
        }
        for s in db.solutions.values() {
            add(
                &s.id,
                Kind::Solution,
                s.seq,
                "方案",
                &s.title,
                s.mechanism.clone(),
                s.intent.clone(),
            );
        }
        for v in db.verdicts.values() {
            let h = db
                .hypotheses
                .get(&v.hypothesis_id)
                .map_or("原假设", |h| h.statement.as_str());
            add(
                &v.id,
                Kind::Verdict,
                0,
                "判定",
                &format!("{} · {h}", v.verdict.label()),
                v.note.clone(),
                v.conditions.clone(),
            );
        }
        for c in db.claims.values() {
            add(
                &c.id,
                Kind::Claim,
                c.seq,
                "结论",
                &c.statement,
                c.scope.clone(),
                format!("引用 {} 条判定", c.verdict_ids.len()),
            );
        }
        for c in db.cards.values().filter(|c| c.parent_id.is_some()) {
            let label = c.role.map(|r| r.label()).unwrap_or_else(|| {
                if capability(db, &c.id) {
                    "理想能力"
                } else {
                    "领域知识"
                }
            });
            let criterion = c
                .criterion_target
                .as_ref()
                .map(|t| format!("目标  {} {} {}", t.metric, t.direction.symbol(), t.target))
                .unwrap_or_default();
            add(
                &c.id,
                Kind::Card,
                0,
                label,
                &c.title,
                plain(&c.body),
                criterion,
            );
        }
        for gap in db.gaps.values() {
            let text = db
                .gap_doc
                .body
                .iter()
                .find(|b| b.id == gap.block_id)
                .map(|b| b.text.clone())
                .unwrap_or_default();
            add(
                &gap.id,
                Kind::Gap,
                0,
                "能力差距",
                &gap.title,
                text,
                String::new(),
            );
        }

        g.catalog(db);
        g.shared_papers(db, space);
        g.index_frameworks(db, space);
        g.index_issues(db);
        if let Some(project) = &db.project {
            for (target, sources) in &project.studio.sources {
                for source in sources {
                    g.connect(source, target, "归纳来源");
                }
            }
        }
        // Arrange the reasoning path left to right. Labels describe the actual saved relation.
        for l in db.links.iter() {
            let (a, b) = (&l.from, &l.to);
            match l.role {
                Role::ImplementedBy => {
                    g.connect(b, a, l.impl_role.unwrap_or(crate::ImplRole::Full).label())
                }
                Role::Uses => g.connect(
                    a,
                    b,
                    match l.run_role.unwrap_or(crate::RunRole::Reference) {
                        crate::RunRole::Control => "对照运行",
                        crate::RunRole::Treatment => "实验运行",
                        crate::RunRole::Reference => "参考运行",
                    },
                ),
                Role::Addresses => g.connect(b, a, "回应问题"),
                Role::SourcedFrom => g.connect(b, a, "问题来源"),
                Role::Tests => g.connect(b, a, "检验假设"),
                Role::Answers => g.connect(b, a, "回答问题"),
                Role::Solves => g.connect(b, a, "针对问题"),
                Role::Explains => g.connect(b, a, "尝试解释"),
                Role::RefinesPhenomenon => g.connect(b, a, "细化现象"),
                Role::BasedOn | Role::TriggeredBy | Role::Replicates | Role::Extends => {
                    g.connect(b, a, l.role.label())
                }
                Role::About if l.choice.is_some() => {
                    g.connect(a, b, l.choice.as_ref().unwrap().action.label())
                }
                Role::ObservedAt => {
                    if let Some(version) = db.observations.get(a).and_then(|o| o.version_id(db)) {
                        g.in_version(a, b, l.role.label(), &version.to_owned());
                    }
                }
                Role::OnSlice => g.connect(
                    a,
                    b,
                    &format!("适用切片 · 第 {} 版", l.target_rev.unwrap_or(1)),
                ),
                Role::Retests => g.connect(b, a, "计划复测"),
                Role::Predicts => {
                    g.connect(a, b, l.prediction_state.map_or("预测现象", |s| s.label()))
                }
                Role::Targets
                | Role::Measures
                | Role::Affects
                | Role::Realizes
                | Role::Under
                | Role::Concerns => g.connect(b, a, l.role.label()),
                _ => g.connect(a, b, l.role.label()),
            }
        }
        for q in db.questions.values() {
            if let Some(id) = &q.parent_id {
                g.connect(id, &q.id, "子问题");
            }
        }
        for gap in db.gaps.values() {
            for c in &gap.domain_cards {
                g.connect(c, &gap.id, "现状");
            }
            for c in &gap.ideal_cards {
                g.connect(&gap.id, c, "目标");
            }
        }
        for c in db.cards.values() {
            if let Some(parent) = &c.parent_id {
                g.connect(parent, &c.id, "子卡片");
            }
        }
        for e in db.edges.values() {
            g.connect(
                &e.from.card,
                &e.to.card,
                e.label
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("连线"),
            );
        }
        for o in db.observations.values() {
            for e in &o.experiment_ids {
                let label = if o.evidence.is_empty() {
                    "记录于实验".to_owned()
                } else {
                    format!("{} 条证据", o.evidence.len())
                };
                g.connect(e, &o.id, &label);
            }
            for f in &o.findings {
                g.connect(&o.id, &f.phenomenon_id, f.relation.label());
            }
            for p in &o.prediction_ids {
                g.connect(
                    p,
                    &o.id,
                    o.prediction_matches
                        .get(p)
                        .map_or("对照预测", |r| r.label()),
                );
            }
            for v in &o.evidence {
                g.connect(v, &o.id, "引用证据");
            }
        }
        for p in db.predictions.values() {
            g.connect(&p.hypothesis_id, &p.id, "提出预测");
        }
        for v in db.verdicts.values() {
            g.connect(&v.experiment_id, &v.id, "实验判定");
            g.connect(&v.hypothesis_id, &v.id, v.verdict.label());
        }
        for c in db.claims.values() {
            for f in &c.figure_ids {
                g.connect(f, &c.id, "结论附图");
            }
            for v in &c.verdict_ids {
                g.connect(v, &c.id, "引用判定");
            }
        }
        g
    }

    fn connect(&mut self, a: &Id, b: &Id, label: &str) {
        if a == b || !self.nodes.contains_key(a) || !self.nodes.contains_key(b) {
            return;
        }
        self.neighbours
            .entry(a.clone())
            .or_default()
            .insert(b.clone());
        self.neighbours
            .entry(b.clone())
            .or_default()
            .insert(a.clone());
        let labels = self.edges.entry((a.clone(), b.clone())).or_default();
        if !labels.iter().any(|s| s == label) {
            labels.push(label.into());
        }
    }

    pub fn ordered(&self) -> Vec<&Id> {
        let mut ids: Vec<_> = self.nodes.keys().collect();
        ids.sort_by_cached_key(|id| {
            let n = &self.nodes[*id];
            (TYPES.iter().position(|&k| k == n.kind), n.order)
        });
        ids
    }

    pub fn sides(&self, center: &str) -> [Vec<(Id, String)>; 2] {
        let mut sides = [vec![], vec![]];
        if center.is_empty() {
            return sides;
        }
        let mut seen: BTreeMap<Id, (usize, Vec<String>)> = BTreeMap::new();
        for ((a, b), labels) in &self.edges {
            let (id, side) = if a == center {
                (b, 1)
            } else if b == center {
                (a, 0)
            } else {
                continue;
            };
            seen.entry(id.clone())
                .or_insert_with(|| (side, vec![]))
                .1
                .extend(labels.iter().cloned());
        }
        for id in self.ordered() {
            if let Some((side, labels)) = seen.remove(id) {
                sides[side].push((id.clone(), labels.join(" · ")));
            }
        }
        sides
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Link(Role),
    Observation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub relation: Relation,
    reverse: bool,
}

impl Pair {
    pub fn for_new(db: &Db, id: &str, source: Kind, target: Kind) -> Option<Self> {
        if target == Kind::Solution
            && db
                .hypotheses
                .get(id)
                .is_some_and(|h| h.kind == crate::HypothesisKind::Cause)
        {
            return Some(Self {
                relation: Relation::Link(Role::BasedOn),
                reverse: true,
            });
        }
        Self::between(source, target)
    }

    // The first endpoint is the source card selected by the user. Store in schema order.
    pub fn between(source: Kind, target: Kind) -> Option<Self> {
        use Kind::*;
        for (a, b, reverse) in [(source, target, false), (target, source, true)] {
            let relation = match (a, b) {
                (Experiment, Question) | (Hypothesis, Question) => Relation::Link(Role::Addresses),
                (Question, Gap | Phenomenon | Verdict) => Relation::Link(Role::SourcedFrom),
                (Hypothesis, Phenomenon) => Relation::Link(Role::Explains),
                (Prediction, Phenomenon) => Relation::Link(Role::Anticipates),
                (Experiment, Decision) => Relation::Link(Role::TriggeredBy),
                (Solution, Question) => Relation::Link(Role::Solves),
                (Experiment, Hypothesis) => Relation::Link(Role::Tests),
                (Experiment, Phenomenon) => Relation::Link(Role::Retests),
                (Observation, Experiment) => Relation::Observation,
                (Claim, Question) => Relation::Link(Role::Answers),
                (Question, Card) => Relation::Link(Role::Concerns),
                (Hypothesis, Card | Solution) => Relation::Link(Role::Concerns),
                (Experiment, Card) => Relation::Link(Role::Measures),
                _ => continue,
            };
            return Some(Self { relation, reverse });
        }
        None
    }

    pub fn ends<'a>(&self, from: &'a str, to: &'a str) -> (&'a str, &'a str) {
        if self.reverse {
            (to, from)
        } else {
            (from, to)
        }
    }

    fn label(&self) -> &'static str {
        match self.relation {
            Relation::Link(Role::BasedOn) => "依据",
            Relation::Link(Role::Solves) => "针对",
            Relation::Link(Role::SourcedFrom) => "来自",
            Relation::Link(Role::Explains) => "尝试解释",
            Relation::Link(role) => role.label(),
            Relation::Observation => "记录于",
        }
    }

    pub fn caption(&self, a: &str, b: &str) -> String {
        let (first, second) = self.ends(a, b);
        format!("{first}{}{}", self.label(), second)
    }
}

pub fn can_link(kind: Kind) -> bool {
    TYPES
        .iter()
        .any(|&other| Pair::between(kind, other).is_some())
}

pub fn candidate(db: &Db, g: &CardLibrary, a: &str, b: &str) -> Option<Pair> {
    let mut pair = Pair::between(g.nodes.get(a)?.kind, g.nodes.get(b)?.kind)?;
    let (h, s) = pair.ends(a, b);
    if db.solutions.contains_key(s)
        && db
            .hypotheses
            .get(h)
            .is_some_and(|h| h.kind == crate::HypothesisKind::Cause)
    {
        pair = Pair {
            relation: Relation::Link(Role::BasedOn),
            reverse: !pair.reverse,
        };
    }
    let (from, to) = pair.ends(a, b);
    match pair.relation {
        Relation::Link(role) => {
            if role == Role::Measures && !capability(db, to) {
                return None;
            }
            if db.links.find(from, role, to).is_some() {
                return None;
            }
        }
        Relation::Observation => {
            if db
                .observations
                .get(from)?
                .experiment_ids
                .iter()
                .any(|e| e == to)
            {
                return None;
            }
        }
    }
    Some(pair)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, workspace, Store};
    #[test]
    fn unique_entries_and_symmetric_lookup_survive_title_edits() {
        let dir = tmpdir("library");
        let (space, _) = Store::init_space(&dir, "卡片库").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let g = CardLibrary::build(&db);
        assert_eq!(
            g.nodes.values().filter(|n| is_research(n.kind)).count(),
            db.experiments.len()
                + db.questions.len()
                + db.hypotheses.len()
                + db.phenomena.len()
                + db.solutions.len()
                + db.verdicts.len()
                + db.predictions.len()
                + db.observations.len()
                + db.claims.len()
                + db.gaps.len()
                + db.cards.values().filter(|c| c.parent_id.is_some()).count()
        );
        for (a, b) in g.edges.keys() {
            assert_ne!(a, b);
            assert!(g.neighbours[a].contains(b) && g.neighbours[b].contains(a));
        }
        let title = db.experiments["exp_verify"].title.clone();
        db.experiments.get_mut("exp_distinguish").unwrap().title = title;
        let after = CardLibrary::build(&db);
        assert_eq!(after.nodes.len(), g.nodes.len());
        assert_eq!(after.edges, g.edges);
        assert_eq!(
            after.nodes["exp_distinguish"].title,
            after.nodes["exp_verify"].title
        );
        db.experiments.remove("exp_verify");
        let after = CardLibrary::build(&db);
        assert!(!after.nodes.contains_key("exp_verify"));
        assert!(after.neighbours.values().all(|s| !s.contains("exp_verify")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod coverage {
    use super::*;
    use crate::{
        evolution::{EvidenceRole, RevisionAction},
        testutil::tmpdir,
        workspace, Revision, Store,
    };
    use std::collections::BTreeSet;

    fn demo() -> Db {
        let dir = tmpdir("card-relations");
        let (space, _) = Store::init_space(&dir, "卡片追溯").unwrap();
        let db = workspace::create_demo(&space).unwrap().1;
        std::fs::remove_dir_all(dir).unwrap();
        db
    }

    fn joined(g: &CardLibrary, a: &str, b: &str) {
        for (x, y) in [(a, b), (b, a)] {
            assert!(
                g.related(&BTreeSet::from([x.to_owned()])).contains(y),
                "missing {x} to {y}"
            );
        }
    }

    #[test]
    fn references_are_bidirectional_without_spreading_across_shared_runs() {
        let db = demo();
        let g = CardLibrary::build(&db);
        for (a, b) in [
            ("mv_a0", "exp_distinguish"),
            ("mv_a0", "exp_verify"),
            ("exp_distinguish", "mv_b0"),
            ("exp_verify", "q_sci_1"),
            ("exp_distinguish", "h_cause_budget"),
            ("exp_distinguish", "h_cause_boundary"),
            ("h_cause_budget", "vd_h2"),
            ("h_cause_boundary", "vd_h1"),
            ("phen_own", "obs_cross_0"),
            ("obs_cross_0", "eval_a0_v1"),
            ("exp_distinguish", "phen_own"),
            ("exp_verify", "phen_own"),
            ("phen_own", "mv_a0"),
            ("run_a0", "mv_a0"),
            ("run_a0", "eval_a0_v1"),
            ("eval_a0_v1", "ds_longqa"),
            ("clm_1", "vd_sol_a"),
            ("clm_1", "vd_sol_b"),
            ("vd_sol_b", "eval_b1_v1"),
            ("mv_a2", "sol_1"),
            ("mv_a2_abl", "sol_1"),
            ("phen_own", "h_cause_prompt"),
            ("phen_own", "h_cause_budget"),
            ("pred_budget_0", "obs_budget"),
            ("pred_budget_1", "obs_budget"),
            ("q_sci_1", "sol_1"),
            ("sol_1", "mv_b1"),
            ("exp_verify", "card_i1"),
            ("dec_1", "exp_verify"),
            ("dec_1", "sol_1"),
        ] {
            joined(&g, a, b);
        }
        for p in db.predictions.values() {
            joined(&g, &p.id, &p.hypothesis_id);
        }
        for c in db.comparisons.values() {
            for eval in c.eval_ids() {
                joined(&g, &c.id, eval);
            }
            assert!(c
                .left
                .iter()
                .all(|id| g.edges[&(id.clone(), c.id.clone())].contains(&"参照评测".to_owned())));
            assert!(c
                .right
                .iter()
                .all(|id| g.edges[&(id.clone(), c.id.clone())].contains(&"比较评测".to_owned())));
        }
        assert!(g.neighbours["card_i1"]
            .iter()
            .any(|id| db.find_eval(id).is_some()));
        assert!(!g.neighbours["exp_distinguish"].contains("exp_verify"));
        assert!(!g.neighbours["obs_budget"]
            .iter()
            .any(|id| db.versions.contains_key(id)));
        assert!(g.edges[&("exp_distinguish".into(), "mv_b0".into())]
            .contains(&Role::Plans.label().to_owned()));
        assert!(g.edges[&("h_cause_budget".into(), "vd_h2".into())]
            .contains(&db.verdicts["vd_h2"].verdict.label().to_owned()));
    }

    #[test]
    fn reuse_keeps_one_component_and_exact_mapping_versions() {
        let mut db = demo();
        let mut copied = db.versions["mv_a0"].clone();
        copied.id = "mv_renamed".into();
        let mut snapshot = db.snapshot_of_version("mv_a0").unwrap().clone();
        snapshot.id = "snap_renamed".into();
        snapshot
            .components
            .iter_mut()
            .find(|c| c.lineage_id == "lin_a_ret")
            .unwrap()
            .title = "更名检索".into();
        copied.snapshot_id = Some(snapshot.id.clone());
        db.snapshots.insert(snapshot.id.clone(), snapshot);
        db.versions.insert(copied.id.clone(), copied);
        let lib = CardLibrary::build(&db);
        let independent: BTreeSet<_> = db
            .versions
            .keys()
            .filter_map(|v| db.snapshot_of_version(v))
            .flat_map(|s| s.components.iter().map(|c| c.lineage_id.as_str()))
            .collect();
        assert_eq!(
            lib.nodes
                .values()
                .filter(|n| n.kind == Kind::Lineage)
                .count(),
            independent.len()
        );
        joined(&lib, "lin_a_ret", "mv_a0");
        joined(&lib, "lin_a_ret", "mv_renamed");
        let (step, _) = lib
            .locations
            .iter()
            .find(|(_, v)| matches!(v,Location::Step{node,..} if node=="mn_retrieve"))
            .unwrap();
        joined(&lib, step, "lin_a_ret");
        let context = &lib.versions[&(step.clone(), "lin_a_ret".to_owned())];
        assert!(context.contains("mv_a0") && !context.contains("mv_renamed"));
        assert!(lib.aliases.contains_key("lin_a_ret"));
    }

    #[test]
    fn counterevidence_and_frozen_judgments_are_reachable_after_edits() {
        let mut db = demo();
        let mut claim = db.claims["clm_1"].clone();
        claim.id = "clm_2".into();
        claim.created_at += 100;
        claim.seq += 1;
        claim.statement = "收窄适用范围".into();
        db.claims.insert(claim.id.clone(), claim);
        let r = Revision::capture(
            &db,
            RevisionAction::Correct,
            "clm_2",
            Some("clm_1"),
            &[("obs_cross_0".into(), EvidenceRole::Counterexample)],
            "补充边界条件",
        )
        .unwrap();
        let id = r.id.clone();
        let prior = r.previous.as_ref().unwrap().text.clone();
        db.revisions.insert(id.clone(), r);
        db.claims.get_mut("clm_1").unwrap().statement = "后续修改".into();
        let g = CardLibrary::build(&db);
        joined(&g, &id, "clm_1");
        joined(&g, &id, "clm_2");
        joined(&g, &id, "obs_cross_0");
        assert!(g.nodes[&id].body.contains(&prior));
        assert!(g.edges[&("obs_cross_0".into(), id)]
            .iter()
            .any(|s| s.contains("反例")));
    }
}
