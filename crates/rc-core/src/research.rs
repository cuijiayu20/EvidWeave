//! Scope and evidence queries used by both desktop and CLI. No derived status is stored.
use crate::{Db, HypothesisKind, Id, Link, Observation, ReportedMetric, Role, RunContext};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub fn check_link(db: &Db, l: &Link) -> Result<(), String> {
    match l.role {
        Role::BasedOn
            if !db
                .hypotheses
                .get(&l.to)
                .is_some_and(|h| h.kind == HypothesisKind::Cause) =>
        {
            return Err("方案依据应选择成因假设，方案效果请用方案假设检验".into())
        }
        Role::OnSlice => {
            let s = db.slices.get(&l.to).ok_or("请先选择切片")?;
            let rev = l.target_rev.ok_or("请记录切片规则版本")?;
            if rev == 0
                || (s.version != rev && !s.previous_versions.iter().any(|old| old.version == rev))
            {
                return Err("切片版本不存在".into());
            }
        }
        Role::ObservedAt => {
            let version = db
                .observations
                .get(&l.from)
                .and_then(|o| o.version_id(db))
                .ok_or("请先关联能定位到同一版本的实测来源")?;
            if !db
                .snapshot_of_version(version)
                .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == l.to))
            {
                return Err("该实测版本中没有这个组件".into());
            }
        }
        Role::Replicates | Role::Extends => {
            let mut seen = BTreeSet::new();
            let mut todo = vec![&l.to];
            while let Some(id) = todo.pop() {
                if id == &l.from {
                    return Err("实验不能沿复现或延续关系指回自身".into());
                }
                if seen.insert(id) {
                    for r in [Role::Replicates, Role::Extends] {
                        todo.extend(db.links.targets(id, r));
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Explicit scopes take precedence. A single local evaluation supplies its versioned
/// slice without writing a second assertion. Retain extra conditions as text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Scope(pub Vec<(Id, u32)>, pub String);
impl Scope {
    pub fn of(db: &Db, id: &str, text: &str) -> Self {
        let mut ranges: BTreeSet<_> = db
            .links
            .iter()
            .filter(|l| l.from == id && l.role == Role::OnSlice)
            .filter_map(|l| Some((l.to.clone(), l.target_rev?)))
            .collect();
        // Explicit slice rules group observations. Show additional notes on each cell.
        // Unstructured records retain their original conditions as part of the key.
        if !ranges.is_empty() {
            return Self(ranges.into_iter().collect(), String::new());
        }
        if let Some(o) = db.observations.get(id) {
            for ev in o
                .evidence
                .iter()
                .filter_map(|i| db.find_eval(i).map(|(_, e)| e))
            {
                ranges.insert((ev.slice_id.clone(), ev.slice_version));
            }
        }
        Self(ranges.into_iter().collect(), text.trim().to_owned())
    }
    pub fn label(&self, db: &Db) -> String {
        let mut parts: Vec<_> = self
            .0
            .iter()
            .map(|(id, v)| {
                format!(
                    "{} · 第 {v} 版",
                    db.slices.get(id).map_or("原切片", |s| s.name.as_str())
                )
            })
            .collect();
        if !self.1.is_empty() {
            parts.push(self.1.clone())
        }
        parts.join(" / ")
    }
}

pub fn locations(db: &Db, o: &Observation) -> BTreeSet<Id> {
    let mut result = db
        .links
        .targets(&o.id, Role::ObservedAt)
        .cloned()
        .collect::<BTreeSet<_>>();
    for a in o.evidence.iter().filter_map(|i| db.anomalies.get(i)) {
        if let Some(l) = &a.observed_lineage_id {
            result.insert(l.clone());
        }
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Training,
    Inference,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataUse {
    pub stage: Stage,
    pub dataset_id: Id,
    pub version: String,
    #[serde(default)]
    pub split: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agreement {
    #[default]
    Unknown,
    Same,
    Partial,
    Different,
}
impl Agreement {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "待核对",
            Self::Same => "口径相符",
            Self::Partial => "部分相符",
            Self::Different => "不可直接比较",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaperCheck {
    pub eval_id: Id,
    pub baseline_id: Id,
    pub report: ReportedMetric,
    pub agreement: Agreement,
    #[serde(default)]
    pub note: String,
}
pub fn report_id(baseline: &str, report: &ReportedMetric) -> String {
    let data = serde_json::to_vec(&(baseline, report)).expect("serializable metric");
    format!("report_{}", blake3::hash(&data).to_hex())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conditions {
    pub datasets: Vec<DataUse>,
    /// An explicit grouping by the researcher, never inferred from the seed.
    pub repeats: String,
    /// Lists must share one sample namespace. Preserve original IDs, including leading zeros.
    pub namespace: String,
    pub train_keys: String,
    pub eval_keys: String,
    pub reports: Vec<PaperCheck>,
}
impl Conditions {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn overlap(&self) -> Option<(usize, usize, usize)> {
        if self.namespace.trim().is_empty() {
            return None;
        }
        fn keys(s: &str) -> BTreeSet<&str> {
            s.lines().map(str::trim).filter(|s| !s.is_empty()).collect()
        }
        let a = keys(&self.train_keys);
        let b = keys(&self.eval_keys);
        if a.is_empty() || b.is_empty() {
            return None;
        }
        Some((a.intersection(&b).count(), a.len(), b.len()))
    }
    pub fn check(&self, db: &Db, ctx: &RunContext) -> Result<(), String> {
        for d in &self.datasets {
            if !db.datasets.contains_key(&d.dataset_id) || d.version.trim().is_empty() {
                return Err("请指定已有数据集和使用版本".into());
            }
        }
        let mut seen = BTreeSet::new();
        for entry in &self.reports {
            let baseline = db
                .baselines
                .get(&entry.baseline_id)
                .ok_or("未找到论文报告值所属模型")?;
            if !db
                .runs
                .get(&ctx.run_id)
                .is_some_and(|r| r.evals.iter().any(|e| e.eval_id == entry.eval_id))
            {
                return Err("请选择这次运行中的评测".into());
            }
            if !baseline.reported_metrics.contains(&entry.report)
                && !db
                    .run_contexts
                    .get(&ctx.id)
                    .is_some_and(|c| c.conditions.reports.contains(entry))
            {
                return Err("原始报告值已变，请核对文献出处".into());
            }
            if !seen.insert((&entry.eval_id, report_id(&entry.baseline_id, &entry.report))) {
                return Err("同一报告值与评测已对照".into());
            }
            if entry.agreement != Agreement::Unknown && entry.note.trim().is_empty() {
                return Err("请说明口径核对依据".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RepeatSummary {
    pub group: String,
    pub count: usize,
    pub mean: f64,
    pub sample_sd: f64,
}
/// Dispersion of explicitly grouped full repeats. One comparison side, one version,
/// no repeated outputs or unrecorded seeds. Not an independence test.
pub fn repeats(db: &Db, ids: &[Id]) -> Option<RepeatSummary> {
    use crate::comparison::latest_context;
    if ids.len() < 2 {
        return None;
    }
    let (first, _) = db.find_eval(&ids[0])?;
    let initial = latest_context(db, &first.id)?;
    let group = initial.conditions.repeats.trim();
    if group.is_empty() {
        return None;
    }
    let params = |r: &crate::Run| {
        let mut val = r.params.clone();
        if let Some(a) = val.as_object_mut() {
            for k in ["seed", "seed_recorded", "record_title"] {
                a.remove(k);
            }
        }
        val
    };
    let mut seeds = BTreeSet::new();
    let mut mean = 0.;
    let mut m2 = 0.;
    for (i, id) in ids.iter().enumerate() {
        let (r, e) = db.find_eval(id)?;
        let ctx = latest_context(db, &r.id)?;
        if !r.finished
            || r.version_id != first.version_id
            || r.parent_run_id.is_some()
            || r.rerun_scope.is_some()
            || r.params.get("seed_recorded").and_then(|v| v.as_bool()) == Some(false)
            || !seeds.insert(r.seed)
            || ctx.conditions.repeats.trim() != group
            || params(r) != params(first)
            || crate::comparison::context_fields(ctx) != crate::comparison::context_fields(initial)
            || ctx.conditions.datasets != initial.conditions.datasets
            || ctx.conditions.namespace != initial.conditions.namespace
            || ctx.conditions.train_keys != initial.conditions.train_keys
            || ctx.conditions.eval_keys != initial.conditions.eval_keys
        {
            return None;
        }
        let d = e.value - mean;
        mean += d / (i + 1) as f64;
        m2 += d * (e.value - mean);
    }
    let sample_sd = (m2 / (ids.len() - 1) as f64).sqrt();
    if !sample_sd.is_finite() {
        return None;
    }
    Some(RepeatSummary {
        group: group.into(),
        count: ids.len(),
        mean,
        sample_sd,
    })
}

/// Explicit topic membership. Do not spread through shared runs or evaluation IDs.
#[derive(Default)]
pub struct Topic {
    pub experiments: BTreeSet<Id>,
    pub hypotheses: BTreeSet<Id>,
    pub observations: BTreeSet<Id>,
    pub phenomena: BTreeSet<Id>,
    pub claims: BTreeSet<Id>,
    pub predictions: BTreeSet<Id>,
}
impl Topic {
    pub fn build(db: &Db, question: Option<&str>) -> Self {
        let Some(q) = question else {
            return Self {
                experiments: db.experiments.keys().cloned().collect(),
                hypotheses: db.hypotheses.keys().cloned().collect(),
                observations: db.observations.keys().cloned().collect(),
                phenomena: db.phenomena.keys().cloned().collect(),
                claims: db.claims.keys().cloned().collect(),
                predictions: db.predictions.keys().cloned().collect(),
            };
        };
        let mut t = Self::default();
        for id in db.links.sources(q, Role::Addresses) {
            if db.experiments.contains_key(id) {
                t.experiments.insert(id.clone());
            }
            if db.hypotheses.contains_key(id) {
                t.hypotheses.insert(id.clone());
            }
        }
        for src in db.links.targets(q, Role::SourcedFrom) {
            if db.phenomena.contains_key(src) {
                t.phenomena.insert(src.clone());
            }
            if db.hypotheses.contains_key(src) {
                t.hypotheses.insert(src.clone());
            }
            if let Some(v) = db.verdicts.get(src) {
                t.hypotheses.insert(v.hypothesis_id.clone());
                t.experiments.insert(v.experiment_id.clone());
            }
        }
        for e in &t.experiments {
            t.hypotheses
                .extend(db.links.targets(e, Role::Tests).cloned());
        }
        for p in &t.phenomena {
            t.hypotheses
                .extend(db.links.sources(p, Role::Explains).cloned());
        }
        for h in t.hypotheses.clone() {
            t.hypotheses
                .extend(db.links.targets(&h, Role::CompetesWith).cloned());
        }
        for h in &t.hypotheses {
            t.phenomena.extend(db.links.targets(h, Role::Explains).filter(|p| db.phenomena.contains_key(*p)).cloned());
            t.experiments
                .extend(db.links.sources(h, Role::Tests).cloned());
        }
        for o in db.observations.values() {
            if o.experiment_ids.iter().any(|e| t.experiments.contains(e)) {
                t.observations.insert(o.id.clone());
                t.phenomena
                    .extend(o.findings.iter().map(|f| f.phenomenon_id.clone()));
            }
        }
        t.claims.extend(db.links.sources(q, Role::Answers).cloned());
        t.predictions.extend(
            db.predictions
                .values()
                .filter(|p| t.hypotheses.contains(&p.hypothesis_id))
                .map(|p| p.id.clone()),
        );
        t
    }
    pub fn gaps(&self, db: &Db) -> Vec<(Id, &'static str)> {
        use crate::derive::{
            experiment_status, hypothesis_status, ExperimentStatus, HypothesisStatus,
        };
        let mut gaps = vec![];
        for id in &self.predictions {
            let mut linked = false;
            for o in db
                .observations
                .values()
                .filter(|o| o.prediction_ids.contains(id))
            {
                linked = true;
                if !o.prediction_matches.contains_key(id) {
                    gaps.push((id.clone(), "有观察，待逐条核对"));
                    break;
                }
            }
            if !linked {
                gaps.push((id.clone(), "预测未关联观察"))
            }
        }
        for id in &self.experiments {
            match experiment_status(db, id) {
                ExperimentStatus::Planned => gaps.push((id.clone(), "已计划，暂无实测")),
                ExperimentStatus::AwaitingVerdict => gaps.push((id.clone(), "实测待判定")),
                _ => (),
            }
        }
        for id in &self.hypotheses {
            if hypothesis_status(db, id) == HypothesisStatus::Untested {
                gaps.push((id.clone(), "尚未安排检验"))
            }
        }
        for id in &self.phenomena {
            if db.links.sources(id, Role::Explains).next().is_none() {
                gaps.push((id.clone(), "现象未关联解释"))
            }
        }
        for c in self.claims.iter().filter_map(|id| db.claims.get(id)) {
            let supporting = !c.verdict_ids.is_empty()
                && c.verdict_ids.iter().all(|i| {
                    db.verdicts
                        .get(i)
                        .is_some_and(|v| v.verdict == crate::VerdictKind::Supports)
                });
            let counter = db.revisions.values().any(|r| {
                (r.current.id == c.id || r.previous.as_ref().is_some_and(|p| p.id == c.id))
                    && (r.action == crate::evolution::RevisionAction::Challenge
                        || r.current.evidence.iter().any(|(role, _)| {
                            *role == crate::evolution::EvidenceRole::Counterexample
                        }))
            }) || c
                .verdict_ids
                .iter()
                .filter_map(|id| db.verdicts.get(id))
                .flat_map(|v| v.evidence.iter())
                .filter_map(|id| db.observations.get(id))
                .any(|o| {
                    o.findings
                        .iter()
                        .any(|f| f.relation == crate::evidence::Relation::Counterexample)
                });
            if supporting && !counter {
                gaps.push((c.id.clone(), "未记录反例检验"))
            }
        }
        gaps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{derive::*, workspace, Layer, RunRole, Store};
    #[test]
    fn progress19_sources_are_scoped_and_plans_stay_separate() {
        let dir = crate::testutil::tmpdir("progress19");
        let (space, _) = Store::init_space(&dir, "示例").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let topic = Topic::build(&db, Some("q_sci_1"));
        assert!(topic.hypotheses.contains("h_cause_prompt"));
        assert!(topic.experiments.contains("exp_verify"));
        assert_eq!(
            topic
                .gaps(&db)
                .iter()
                .filter(|(_, s)| s.contains("逐条"))
                .count(),
            2
        );
        assert!(db.hypotheses.values().all(|h| h.predictions.is_empty()));
        assert!(crate::evidence::references(&db, "h_cause_boundary").contains(&"vd_h1".into()));
        let mut legacy = crate::LinkSet::default();
        let old = Link::new("h_cause_boundary", Role::Predicts, "phen_own");
        assert!(legacy.insert_checked(old.clone(), Layer::Project).is_err());
        legacy.insert(old).unwrap();
        assert_eq!(crate::LinkSet::parse_jsonl(&legacy.to_jsonl()).0.len(), 1);
        assert!(check_link(&db, &Link::new("sol_1", Role::BasedOn, "h_sol_1")).is_err());
        assert!(check_link(
            &db,
            &Link::new("obs_budget", Role::ObservedAt, "lin_a_chunk")
        )
        .is_err());
        assert!(check_link(
            &db,
            &Link::new("obs_cross_0", Role::ObservedAt, "lin_a_chunk")
        )
        .is_ok());
        db.links
            .insert(Link::new("exp_x", Role::Tests, "h_cause_prompt"))
            .unwrap();
        db.links
            .insert(Link::uses("exp_x", "run_a0", RunRole::Reference))
            .unwrap();
        assert_eq!(
            hypothesis_status(&db, "h_cause_prompt"),
            HypothesisStatus::Planned
        );
        assert_eq!(experiment_status(&db, "exp_x"), ExperimentStatus::Planned);
        let mut o = db.observations["obs_budget"].clone();
        let mut v = db.verdicts["vd_h1"].clone();
        v.evidence = vec![o.id.clone()];
        assert!(crate::validate::verdict_issues(&db, &v).is_empty());
        o.evidence.push(v.id.clone());
        db.put(v);
        assert!(o.validate(&db).is_err());
    }
    #[test]
    fn progress19_repeats_and_sample_overlap_require_real_keys() {
        let dir = crate::testutil::tmpdir("repeat19");
        let (space, _) = Store::init_space(&dir, "示例").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut r = db.runs["run_a0"].clone();
        r.id = "run_repeat".into();
        r.seed += 1;
        r.evals.truncate(1);
        r.evals[0].eval_id = "eval_repeat".into();
        r.evals[0].value = 0.55;
        db.put(r.clone());
        let ids = vec!["eval_a0_v1".into(), "eval_repeat".into()];
        assert!(repeats(&db, &ids).is_none());
        let mut c = Conditions {
            repeats: "独立重跑".into(),
            train_keys: "x\ny\nx".into(),
            eval_keys: "y\nz".into(),
            ..Default::default()
        };
        assert!(c.overlap().is_none());
        c.namespace = "样本编号".into();
        assert_eq!(c.overlap(), Some((1, 2, 2)));
        for run in ["run_a0", "run_repeat"] {
            db.put(RunContext {
                id: crate::new_id(crate::Kind::RunContext),
                run_id: run.into(),
                conditions: c.clone(),
                ..Default::default()
            });
        }
        let result = repeats(&db, &ids).unwrap();
        assert!((result.mean - 0.53).abs() < 1e-9 && (result.sample_sd - 0.02828427).abs() < 1e-7);
        r.parent_run_id = Some("run_a0".into());
        db.put(r);
        assert!(repeats(&db, &ids).is_none());
    }
}
