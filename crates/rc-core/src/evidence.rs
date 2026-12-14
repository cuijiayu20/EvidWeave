//! M4: recorded observations and predictions have independent, stable identities.
//! A comparison can explain an observation without attributing it to both versions.
use crate::{Db, Id, Kind, Role, Run};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    #[default]
    Discovery,
    Unexpected,
    Support,
    Counterexample,
    Boundary,
    Retest,
}
impl Relation {
    pub const ALL: [Self; 6] = [
        Self::Discovery,
        Self::Unexpected,
        Self::Support,
        Self::Counterexample,
        Self::Boundary,
        Self::Retest,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Discovery => "最初发现",
            Self::Unexpected => "意外发现",
            Self::Support => "后续支持",
            Self::Counterexample => "反例",
            Self::Boundary => "适用边界",
            Self::Retest => "主动复测",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub phenomenon_id: Id,
    pub relation: Relation,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    #[default]
    Recorded,
    Partial,
    Incompatible,
    NotObserved,
}
impl Coverage {
    pub const ALL: [Self; 4] = [
        Self::Recorded,
        Self::Partial,
        Self::Incompatible,
        Self::NotObserved,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Recorded => "已有观察",
            Self::Partial => "覆盖不足",
            Self::Incompatible => "口径不同",
            Self::NotObserved => "已测未见",
        }
    }
}
/// A match describes this observation only. It never settles a hypothesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredictionMatch {
    Consistent,
    Contrary,
    Inconclusive,
}
impl PredictionMatch {
    pub const ALL: [Self; 3] = [Self::Consistent, Self::Contrary, Self::Inconclusive];
    pub fn label(self) -> &'static str {
        match self {
            Self::Consistent => "符合预测",
            Self::Contrary => "与预测相反",
            Self::Inconclusive => "暂时无法判断",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Observation {
    pub id: Id,
    pub text: String,
    pub conditions: String,
    /// Original page, figure, curve location or excerpt. No local run required.
    pub source: String,
    pub created_at: i64,
    pub observed_at: Option<i64>,
    pub findings: Vec<Finding>,
    pub evidence: Vec<Id>,
    pub prediction_ids: Vec<Id>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub prediction_matches: std::collections::BTreeMap<Id, PredictionMatch>,
    pub experiment_ids: Vec<Id>,
    pub coverage: Coverage,
    pub count: Option<u64>,
    pub total: Option<u64>,
    pub unit: String,
    pub judgment: String,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prediction {
    /// Optional prospective assignment. A shared hypothesis alone never assigns an experiment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experiment_id: Option<Id>,
    pub id: Id,
    pub hypothesis_id: Id,
    pub conditions: String,
    pub target: String,
    pub expected: String,
    pub created_at: i64,
    pub proposed_at: Option<i64>,
    pub retrospective: bool,
}
/// Multiple contexts may describe a run at different times. Retain previous records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunContext {
    #[serde(default, skip_serializing_if = "crate::research::Conditions::is_empty")]
    pub conditions: crate::research::Conditions,
    pub id: Id,
    pub run_id: Id,
    pub training: String,
    pub inference: String,
    pub preprocessing: String,
    pub weights: String,
    pub environment: String,
    pub created_at: i64,
}
impl RunContext {
    pub fn validate(&self, db: &Db) -> Result<(), String> {
        if !db.runs.contains_key(&self.run_id) {
            return Err("请选择运行".into());
        }
        self.conditions.check(db,self)?;
        if self.conditions.is_empty() && [
            &self.training,
            &self.inference,
            &self.preprocessing,
            &self.weights,
            &self.environment,
        ]
        .iter()
        .all(|s| s.trim().is_empty())
        {
            return Err("请填写本次补充的运行条件".into());
        }
        Ok(())
    }
}
impl Prediction {
    pub fn validate(&self, db: &Db) -> Result<(), String> {
        if !db.hypotheses.contains_key(&self.hypothesis_id) {
            return Err("预测缺少对应假设".into());
        }
        if let Some(e) = &self.experiment_id {
            if !db.experiments.contains_key(e) || db.links.find(e, Role::Tests, &self.hypothesis_id).is_none() {
                return Err("预测需要关联检验该假设的实验".into());
            }
        }
        if self.expected.trim().is_empty() {
            return Err("请填写预期出现的结果".into());
        }
        Ok(())
    }
}
impl Observation {
    pub fn validate(&self, db: &Db) -> Result<(), String> {
        if db
            .links
            .targets(&self.id, Role::ObservedAt)
            .next()
            .is_some()
            && self.version_id(db) != db.observations.get(&self.id).and_then(|o| o.version_id(db))
        {
            return Err("这条观察已经定位到具体组件，跨版本结果请另记为联合观察".into());
        }
        if self.text.trim().is_empty() {
            return Err("请写下观察到的内容".into());
        }
        match (self.count, self.total) {
            (None, None) if self.coverage == Coverage::NotObserved => {
                return Err("请选择实际复测的样本，填写发生数为零、受测总数和统计单位。".into());
            }
            (None, None) => {}
            (Some(n), Some(d)) if n <= d && !self.unit.trim().is_empty() => {
                if self.coverage == Coverage::NotObserved && (n != 0 || d == 0) {
                    return Err("已测未见需要实际受测样本且发生数为零".into());
                }
            }
            _ => return Err("发生数和总数需一起填写，发生数不能超过总数，且要注明统计单位".into()),
        }
        let mut seen = BTreeSet::new();
        for f in &self.findings {
            if !db.phenomena.contains_key(&f.phenomenon_id) || !seen.insert(&f.phenomenon_id) {
                return Err(format!("现象不存在或重复 {}", f.phenomenon_id));
            }
        }
        for e in &self.evidence {
            if db.verdicts.contains_key(e) && circular(db, e, &self.id) {
                return Err("这条判定已引用当前观察，不能循环作为依据".into());
            }
            if !(db.comparisons.contains_key(e)
                || db.anomalies.contains_key(e)
                || db.runs.contains_key(e)
                || db.find_eval(e).is_some()
                || db.materials.contains_key(e)
                || db.verdicts.contains_key(e)
                || db
                    .experiments
                    .values()
                    .any(|x| x.figures.iter().any(|f| &f.id == e)))
            {
                return Err(format!("找不到唯一的观察证据 {e}"));
            }
        }
        if self.prediction_matches.keys().any(|p| !self.prediction_ids.contains(p)) {
            return Err("请先关联要对照的预测，再记录是否相符。".into());
        }
        for h in &self.prediction_ids {
            if !db.predictions.contains_key(h) {
                return Err(format!("预测不存在 {h}"));
            }
        }
        for e in &self.experiment_ids {
            if !db.experiments.contains_key(e) {
                return Err(format!("实验不存在 {e}"));
            }
        }
        Ok(())
    }
    pub fn references(&self, id: &str) -> bool {
        self.findings.iter().any(|f| f.phenomenon_id == id)
            || self
                .evidence
                .iter()
                .chain(&self.prediction_ids)
                .chain(&self.experiment_ids)
                .any(|e| e == id)
    }
    /// A cross-experiment citation is allowed but is not a measurement of this experiment.
    pub fn borrowed_evidence(&self, db: &Db, experiment: &str) -> Vec<String> {
        let mut names = BTreeSet::new();
        let mut collect = |run: &Run| {
            if db.links.find(experiment, Role::Uses, &run.id).is_none() {
                let mut owners = db.links.sources(&run.id, Role::Uses)
                    .filter_map(|id| db.experiments.get(id)).peekable();
                if owners.peek().is_none() {
                    names.insert("未归入实验的运行".to_owned());
                }
                for e in owners { names.insert(e.title.clone()); }
            }
        };
        for r in self.direct_runs(db) { collect(r); }
        for cmp in self.evidence.iter().filter_map(|e| db.comparisons.get(e)) {
            for (r,_) in cmp.eval_ids().filter_map(|id| db.find_eval(id)) { collect(r); }
        }
        names.into_iter().collect()
    }
    pub fn direct_runs<'a>(&self, db: &'a Db) -> Vec<&'a Run> {
        let mut seen = BTreeSet::new();
        self.evidence
            .iter()
            .filter_map(|e| {
                crate::derive::evidence_to_run(db, e)
                    .or_else(|| db.anomalies.get(e).and_then(|a| db.runs.get(&a.run_id)))
            })
            .filter(|r| seen.insert(&r.id))
            .collect()
    }
    /// A per-version cell must have a unique direct version. Comparison-only
    /// observations and joint observations belong in the sources list instead.
    pub fn version_id<'a>(&self, db: &'a Db) -> Option<&'a str> {
        let mut versions = self.evidence.iter().filter_map(|e| {
            crate::derive::evidence_to_run(db, e)
                .map(|r| &r.version_id)
                .or_else(|| db.anomalies.get(e).and_then(|a| a.issue_version(db)))
        });
        let v = versions.next()?;
        if !versions.all(|id| id == v) {
            return None;
        }
        for cmp in self.evidence.iter().filter_map(|id| db.comparisons.get(id)) {
            if cmp
                .eval_ids()
                .any(|id| db.find_eval(id).is_none_or(|(r, _)| &r.version_id != v))
            {
                return None;
            }
        }
        Some(v.as_str())
    }
    pub fn summary(&self) -> String {
        let label = self.coverage.label();
        match (self.count, self.total) {
            (_, Some(0)) => "无适用样本".into(),
            (None, _) | (_, None) if self.coverage == Coverage::NotObserved => "受测数量待补充".into(),
            (Some(n), Some(d)) if self.coverage == Coverage::Recorded && n > 0 => {
                format!("{n}/{d} {} · {:.1}%", self.unit, 100. * n as f64 / d as f64)
            }
            (Some(0), Some(d)) if self.coverage == Coverage::Recorded => {
                format!("0/{d} {} · 已测未见", self.unit)
            }
            (Some(n), Some(d)) => format!("{n}/{d} {} · {label}", self.unit),
            _ => label.into(),
        }
    }
}
/// Read project and shared challenges from their owning layer. Keep a pin
/// when the project is later opened without its space.
pub fn challenged_cards(
    db: &Db,
    space: Option<&Db>,
    hypothesis: &str,
) -> Vec<crate::DomainCardPin> {
    let mut cards = std::collections::BTreeMap::new();
    for id in db.links.targets(hypothesis, Role::Challenges) {
        let bare = id.rsplit('/').next().unwrap_or(id);
        if let Some(card) = db.cards.get(bare).or_else(|| space?.cards.get(bare)) {
            cards.insert(card.id.clone(), card.to_pin());
        }
    }
    if let (Some(shared), Some(project)) = (space, db.project.as_ref()) {
        let qid = format!("{}/{}", project.id, hypothesis);
        for target in shared.links.targets(&qid, Role::Challenges) {
            let bare = target.rsplit('/').next().unwrap_or(target);
            if let Some(card) = shared.cards.get(bare) {
                cards.insert(card.id.clone(), card.to_pin());
            }
        }
    }
    cards.into_values().collect()
}

/// Stable back references for the UI and rc-cli get/delete, including a Run's
/// child evaluations. Reusing outputs across experiments does not create runs.
pub fn references(db: &Db, id: &str) -> Vec<Id> {
    let mut ids = vec![id];
    if let Some(r) = db.runs.get(id) {
        ids.extend(r.evals.iter().map(|e| e.eval_id.as_str()))
    }
    if let Some(e) = db.experiments.get(id) {
        ids.extend(e.figures.iter().map(|f| f.id.as_str()));
    }
    let mut out = BTreeSet::new();
    for k in ids {
        out.extend(
            db.comparisons
                .values()
                .filter(|c| c.experiment_id.as_deref() == Some(k) || c.eval_ids().any(|i| i == k))
                .map(|c| c.id.clone()),
        );
        out.extend(
            db.observations
                .values()
                .filter(|o| o.references(k))
                .map(|o| o.id.clone()),
        );
        out.extend(
            db.revisions
                .values()
                .filter(|r| r.references(k))
                .map(|r| r.id.clone()),
        );
        out.extend(
            db.predictions
                .values()
                .filter(|p| p.hypothesis_id == k)
                .map(|p| p.id.clone()),
        );
        out.extend(
            db.run_contexts
                .values()
                .filter(|p| {
                    p.run_id == k
                        || p.conditions.datasets.iter().any(|d| d.dataset_id == k)
                        || p.conditions
                            .reports
                            .iter()
                            .any(|r| r.eval_id == k || r.baseline_id == k)
                })
                .map(|p| p.id.clone()),
        );
        out.extend(
            db.verdicts
                .values()
                .filter(|v| {
                    v.experiment_id == k
                        || v.hypothesis_id == k
                        || v.evidence.iter().any(|e| e == k)
                })
                .map(|p| p.id.clone()),
        );
        out.extend(
            db.claims
                .values()
                .filter(|v| v.verdict_ids.iter().chain(&v.figure_ids).any(|e| e == k))
                .map(|p| p.id.clone()),
        );
    }
    // Inbound references only: do not block deletion merely because a record has parents.
    // A run owns its evaluations, and an experiment owns the IDs of its figures.
    for r in db.runs.values() {
        if r.version_id == id
            || r.parent_run_id.as_deref() == Some(id)
            || r.evals
                .iter()
                .any(|e| e.slice_id == id || e.dataset_id == id)
        {
            out.insert(r.id.clone());
        }
    }
    out.extend(
        db.questions
            .values()
            .filter(|q| q.parent_id.as_deref() == Some(id))
            .map(|q| q.id.clone()),
    );
    out.extend(
        db.slices
            .values()
            .filter(|s| s.dataset_id == id)
            .map(|s| s.id.clone()),
    );
    out.extend(
        db.versions
            .values()
            .filter(|v| {
                v.parent_id.as_deref() == Some(id)
                    || v.baseline_id.as_deref() == Some(id)
                    || v.snapshot_id.as_deref() == Some(id)
                    || v.borrows_from.iter().any(|b| {
                        b.version_id == id
                            || b.baseline_id == id
                            || b.lineage_ids.iter().any(|i| i == id)
                    })
            })
            .map(|v| v.id.clone()),
    );
    out.extend(
        db.anomalies
            .values()
            .filter(|a| {
                a.run_id == id
                    || a.issue
                        .as_ref()
                        .is_some_and(|i| i.experiment_id == id || i.version_id == id)
                    || a.observed_lineage_id.as_deref() == Some(id)
                    || a.slice_id.as_deref() == Some(id)
            })
            .map(|a| a.id.clone()),
    );
    out.remove(id);
    out.into_iter().collect()
}

/// An experiment may share runs with other experiments, but discoveries retain their original context.
pub fn experiment_observations<'a>(db: &'a Db, experiment_id: &str) -> Vec<&'a Observation> {
    db.observations
        .values()
        .filter(|o| o.experiment_ids.iter().any(|e| e == experiment_id))
        .collect()
}
pub fn planned_retests<'a>(db: &'a Db, phenomenon_id: &'a str) -> impl Iterator<Item = &'a Id> {
    db.links.sources(phenomenon_id, Role::Retests)
}
/// Only evidence edges are followed. Topic links, shared experiments and hypotheses
/// cannot by themselves create a circular argument.
pub fn circular(db: &Db, start: &str, destination: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut pending = vec![start];
    while let Some(id) = pending.pop() {
        if id == destination {
            return true;
        }
        if !seen.insert(id) {
            continue;
        }
        if let Some(ev) = db
            .verdicts
            .get(id)
            .map(|v| &v.evidence)
            .or_else(|| db.observations.get(id).map(|o| &o.evidence))
        {
            pending.extend(ev.iter().map(String::as_str));
        }
    }
    false
}

/// Expanding a comparison is a convenience at entry time. Validation still requires
/// both sides, including on import. Observations remain separately attributable.
pub fn include_evidence(db: &Db, selected: &mut Vec<Id>, id: &str) {
    if !selected.iter().any(|e| e == id) {
        selected.push(id.into());
    }
    if let Some(c) = db.comparisons.get(id) {
        for e in c.eval_ids() {
            if !selected.contains(e) {
                selected.push(e.clone())
            }
        }
    }
}

pub fn check_figures(db: &Db, c: &crate::Claim) -> Result<(), String> {
    for id in &c.figure_ids {
        if db
            .experiments
            .values()
            .flat_map(|e| &e.figures)
            .filter(|f| f.id == *id)
            .count()
            != 1
        {
            return Err("结论引用的图表不存在或来源不唯一".into());
        }
    }
    Ok(())
}

pub fn check_legacy_predictions(db: &Db, h: &crate::Hypothesis) -> Result<(), String> {
    if db
        .hypotheses
        .get(&h.id)
        .map_or(&[][..], |old| old.predictions.as_slice())
        != h.predictions.as_slice()
    {
        return Err("原有预测文字保留只读，新预测请单独保存为 prediction 卡片".into());
    }
    Ok(())
}

pub fn check_id(id: &str, kind: Kind) -> Result<(), String> {
    if Kind::of_id(id) != Some(kind)
        || id.contains(['/', '\\'])
        || !id.starts_with(&format!("{}_", kind.prefix()))
    {
        return Err(format!("记录 ID 与类型不匹配 {id}"));
    }
    Ok(())
}

/// The demonstration uses the original run data; numbers are derived by the
/// comparison view. Never retrofit these records to an existing workspace.
pub(crate) fn seed_demo(db: &mut Db, t: i64) {
    use crate::{Comparison, Link};
    let scope = "LongMultiHopQA 1.0 · 跨段 200 题";
    for (i, hid) in ["h_cause_boundary", "h_cause_budget"]
        .into_iter()
        .enumerate()
    {
        let h = &db.hypotheses[hid];
        let p = Prediction {
            id: format!("pred_budget_{i}"),
            hypothesis_id: h.id.clone(),
            target: "召回率 recall@5".into(),
            conditions: "只将检索预算从 5 增至 10".into(),
            expected: h.predictions[0].clone(),
            created_at: h.created_at,
            proposed_at: Some(h.created_at),
            ..Default::default()
        };
        db.put(p);
    }
    // New spaces expose a single writable form. Older spaces are never rewritten.
    for (hyp, key) in [
        ("h_cause_boundary", "boundary"),
        ("h_cause_budget", "budget"),
        ("h_cause_prompt", "prompt"),
        ("h_sol_1", "solution"),
    ] {
        let h = db.hypotheses.get_mut(hyp).unwrap();
        let proposed = h.created_at;
        let old = std::mem::take(&mut h.predictions);
        for (i, expected) in old.into_iter().enumerate() {
            if db
                .predictions
                .values()
                .any(|p| p.hypothesis_id == hyp && p.expected == expected)
            {
                continue;
            }
            db.put(Prediction {
                id: format!("pred_{key}_{i}"),
                hypothesis_id: hyp.into(),
                expected,
                created_at: proposed,
                proposed_at: Some(proposed),
                ..Default::default()
            });
        }
    }
    for (i, (key, title, a, b)) in [
        (
            "budget",
            "只增加检索预算，跨段召回有何变化？",
            "eval_a0_v1",
            "eval_a1_v1",
        ),
        (
            "full",
            "完整方案相比原版改善多少？",
            "eval_a0_v1",
            "eval_a2_v1",
        ),
        (
            "rerank",
            "相同分段下，保留重排的影响",
            "eval_a2_abl_v1",
            "eval_a2_v1",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        db.put(Comparison {
            id: format!("cmp_{key}"),
            title: title.into(),
            left: vec![a.into()],
            right: vec![b.into()],
            unit: "fraction".into(),
            coverage: scope.into(),
            controlled: "相同评测规则和样本集合".into(),
            paired: Some(true),
            direction: "higher".into(),
            created_at: t + 12 + i as i64 * 10,
            ..Default::default()
        });
    }
    db.put(Observation {
        id: "obs_budget".into(),
        text: "预算翻倍后，跨段召回率只增加了 3 个百分点。".into(),
        source: "实验 1 · 跨段切片的配对结果".into(),
        conditions: scope.into(),
        created_at: t + 12,
        findings: vec![Finding {
            phenomenon_id: "phen_own".into(),
            relation: Relation::Boundary,
        }],
        experiment_ids: vec!["exp_distinguish".into()],
        evidence: vec!["cmp_budget".into()],
        prediction_ids: vec!["pred_budget_0".into(), "pred_budget_1".into()],
        judgment: "这个结果与只需增加检索预算的预测不符。".into(),
        ..Default::default()
    });
    db.verdicts
        .get_mut("vd_h1")
        .unwrap()
        .evidence
        .push("cmp_budget".into());
    db.links
        .insert(Link::new("exp_verify", Role::Retests, "phen_own"))
        .unwrap();
    db.links
        .insert(Link::new("exp_verify", Role::Addresses, "q_sci_1"))
        .unwrap();
    db.links
        .insert(Link::new("mv_a2", Role::MotivatedBy, "sol_1"))
        .unwrap();
    for (i, (ev, n)) in [
        ("eval_a0_v1", 98),
        ("eval_a1_v1", 92),
        ("eval_a2_v1", 24),
        ("eval_a2_abl_v1", 58),
    ]
    .into_iter()
    .enumerate()
    {
        let eid = if i < 2 {
            "exp_distinguish"
        } else {
            "exp_verify"
        };
        let e = db.find_eval(ev).expect("demo evaluation").1;
        db.put(Observation {
            id: format!("obs_cross_{i}"),
            text: format!("跨段样本中有 {n} 题未找齐所需证据。"),
            conditions: scope.into(),
            created_at: e.created_at,
            findings: vec![Finding {
                phenomenon_id: "phen_own".into(),
                relation: if i == 0 {
                    Relation::Discovery
                } else {
                    Relation::Retest
                },
            }],
            experiment_ids: vec![eid.into()],
            evidence: vec![ev.into()],
            count: Some(n),
            total: Some(200),
            unit: "题".into(),
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{derive, validate, workspace, Link, RunRole, Store, VerdictKind};
    #[test]
    fn standalone_observation_can_gain_evidence_without_losing_provenance() {
        let dir = crate::testutil::tmpdir("obs-no-run");
        let (store, mut db) = Store::init_project(&dir, "从论文进入").unwrap();
        let mut o = Observation {
            id: "obs_page".into(),
            text: "论文称近距离有提升".into(),
            source: "论文 A · 第 6 页表 2".into(),
            created_at: 12,
            ..Default::default()
        };
        o.validate(&db).unwrap();
        store.save(&o).unwrap();
        let (loaded, issues) = store.load().unwrap();
        assert!(issues.is_empty() && loaded.runs.is_empty() && loaded.observations[&o.id] == o);
        assert!(validate::validate(&loaded).is_empty());
        o.evidence.push("eval_missing".into());
        assert!(o.validate(&db).is_err());
        db.put(o);
        assert!(validate::validate(&db)
            .iter()
            .any(|i| i.message.contains("eval_missing")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn retest45_missing_counts_and_borrowed_results_remain_distinguishable() {
        let dir = crate::testutil::tmpdir("observed_coverage");
        let (space, _) = Store::init_space(&dir, "复测").unwrap();
        let (_, db) = workspace::create_demo(&space).unwrap();
        let mut o = db.observations["obs_cross_0"].clone();
        o.coverage = Coverage::NotObserved;
        o.count = None;
        o.total = None;
        assert!(o.validate(&db).is_err());
        assert!(o.summary().contains("待补充"));
        o.count = Some(0);
        o.total = Some(20);
        o.unit = "个样本".into();
        o.evidence = vec!["eval_a1_v1".into()];
        assert!(o.validate(&db).is_ok());
        assert!(o.borrowed_evidence(&db,"exp_distinguish").is_empty());
        assert_eq!(o.borrowed_evidence(&db,"exp_verify"), [db.experiments["exp_distinguish"].title.clone()]);
    }
    #[test]
    fn matrix_distinguishes_coverage_and_does_not_attribute_joint_results_to_one_version() {
        let dir = crate::testutil::tmpdir("obs-version");
        let (space, _) = Store::init_space(&dir, "独立实验").unwrap();
        let (store, db) = workspace::create_demo(&space).unwrap();
        let reloaded = store.load().unwrap().0;
        assert_eq!(db.observations, reloaded.observations);
        let mut o = reloaded.observations["obs_cross_0"].clone();
        assert_eq!(o.version_id(&db), Some("mv_a0"));
        o.count = Some(0);
        o.total = Some(20);
        assert!(o.summary().contains("已测未见"));
        o.coverage = Coverage::Partial;
        assert!(o.summary().contains("覆盖不足"));
        o.coverage = Coverage::Incompatible;
        assert!(o.summary().contains("口径不同"));
        o.total = Some(0);
        assert_eq!(o.summary(), "无适用样本");
        o.count = Some(1);
        assert!(o.validate(&db).is_err());
        let mut joint = o.clone();
        joint.evidence.push("cmp_budget".into());
        assert_eq!(joint.version_id(&db), None);
        o.evidence.push("eval_a1_v1".into());
        assert_eq!(o.version_id(&db), None);
        assert_eq!(db.observations["obs_budget"].version_id(&db), None);
        assert_eq!(db.observations["obs_budget"].prediction_ids.len(), 2);
        assert!(references(&db, "run_a0").contains(&"cmp_budget".to_string()));
        assert!(references(&db, "pred_budget_0").contains(&"obs_budget".to_string()));
        assert!(experiment_observations(&db, "exp_verify")
            .iter()
            .all(|o| o.findings[0].relation == Relation::Retest));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn explicit_failure_scope_and_comparison_survive_reopen_and_export() {
        let dir = crate::testutil::tmpdir("failure-conditions");
        let (space, _) = Store::init_space(&dir, "判定").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let diag = derive::capability_diagnostics(&db, None, "card_i1").unwrap();
        assert!(!diag.suspected_assumptions.is_empty());
        assert!(diag.assumption_failures.is_empty());
        let scope = "仅跨段切片中固定窗口截断的样本";
        let v = db.verdicts.get_mut("vd_h1").unwrap();
        v.domain_pins[0].failure_conditions = Some(scope.into());
        store.save(v).unwrap();
        // An unrelated verdict must not leak into another claim's appendix.
        assert!(!crate::export::export_evidence_appendix_md(&db, None).contains(scope));
        let claim = db.claims.get_mut("clm_1").unwrap();
        claim.verdict_ids = vec!["vd_h1".into()];
        store.save(claim).unwrap();
        let (db, _) = store.load().unwrap();
        let diag = derive::capability_diagnostics(&db, None, "card_i1").unwrap();
        assert!(diag
            .assumption_failures
            .iter()
            .any(|(_, id, s)| id == "vd_h1" && s == scope));
        let md = crate::export::export_evidence_appendix_md(&db, None);
        assert!(md.contains(scope));
        assert!(md.contains("比较 cmp_budget"));
        assert!(!md.contains("无法定位证据"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shared_experiment_never_leaks_a_verdict_or_claim_to_another_version() {
        let dir = crate::testutil::tmpdir("no-leak");
        let (space, _) = Store::init_space(&dir, "判定归属").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        db.verdicts.retain(|id, _| id == "vd_h1");
        db.claims.get_mut("clm_1").unwrap().verdict_ids = vec!["vd_h1".into()];
        let planned = derive::version_research_chain(&db, "mv_b0");
        assert!(!planned.experiments.is_empty());
        assert!(planned.verdicts.is_empty() && planned.claims.is_empty());
        assert!(planned
            .hypotheses
            .iter()
            .any(|h| h.0 == "h_cause_boundary" && h.3 == "已计划"));
        assert!(planned
            .hypotheses
            .iter()
            .all(|h| matches!(h.3, "已计划" | "未检验")));
        let actual = derive::version_research_chain(&db, "mv_a1");
        assert_eq!(actual.claims.len(), 1);
        assert!(actual
            .hypotheses
            .iter()
            .any(|h| h.0 == "h_cause_boundary" && h.3 == VerdictKind::Supports.label()));
        assert!(actual
            .hypotheses
            .iter()
            .any(|h| h.0 == "h_cause_budget" && h.3 == "检验中"));
        assert_eq!(
            derive::experiment_status(&db, "exp_distinguish"),
            derive::ExperimentStatus::AwaitingVerdict
        );
        db.links
            .insert(Link::uses("exp_distinguish", "run_b1", RunRole::Reference))
            .unwrap();
        let reference = derive::version_research_chain(&db, "mv_b1");
        assert!(reference.verdicts.is_empty() && reference.claims.is_empty());
        db.links
            .remove("exp_distinguish", Role::Tests, "h_cause_budget");
        db.links
            .remove("exp_distinguish", Role::Tests, "h_cause_boundary");
        db.verdicts.clear();
        assert_eq!(
            derive::experiment_status(&db, "exp_distinguish"),
            derive::ExperimentStatus::Measured
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
