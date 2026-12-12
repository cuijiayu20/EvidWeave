//! 推导规则（设计.md V5.2 §4.4）：状态与版本差异一律现算，不落盘。
//!
//! 这里的函数只读 `Db`（及可选的空间 `Db`），不改任何东西；界面每帧调用也足够快。

use crate::links::{ImplRole, Role};
use crate::model::*;
use crate::store::Db;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

// ---------- 假设 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HypothesisStatus {
    Untested,
    Planned,
    Testing,
    Judged(VerdictKind),
    /// 支持和削弱都出现过，带上最新一条。
    Contested(VerdictKind),
}

impl HypothesisStatus {
    pub fn label(self) -> &'static str {
        match self {
            HypothesisStatus::Untested => "未检验",
            HypothesisStatus::Planned => "已计划",
            HypothesisStatus::Testing => "检验中",
            HypothesisStatus::Judged(k) => k.label(),
            HypothesisStatus::Contested(_) => "有争议",
        }
    }
}

/// 按 (created_at, id) 排好序的判定。
fn verdicts_where<'a>(db: &'a Db, pred: impl Fn(&Verdict) -> bool) -> Vec<&'a Verdict> {
    let mut v: Vec<&Verdict> = db.verdicts.values().filter(|v| pred(v)).collect();
    v.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
    v
}

pub fn hypothesis_status(db: &Db, hypothesis_id: &str) -> HypothesisStatus {
    let vs = verdicts_where(db, |v| v.hypothesis_id == hypothesis_id);
    if let Some(last) = vs.last() {
        let sup = vs.iter().any(|v| v.verdict == VerdictKind::Supports);
        let weak = vs.iter().any(|v| v.verdict == VerdictKind::Weakens);
        return if sup && weak {
            HypothesisStatus::Contested(last.verdict)
        } else {
            HypothesisStatus::Judged(last.verdict)
        };
    }
    let mut planned = false;
    for exp in db.links.sources(hypothesis_id, Role::Tests) {
        planned = true;
        if experiment_measurements(db, exp).next().is_some() {
            return HypothesisStatus::Testing;
        }
    }
    if planned {
        HypothesisStatus::Planned
    } else {
        HypothesisStatus::Untested
    }
}

/// Reference-only material is still visible but is not a measurement of this experiment.
pub fn experiment_measurements<'a>(db: &'a Db, exp: &'a str) -> impl Iterator<Item = &'a Run> {
    db.links
        .runs_of(exp)
        .filter(|(_, role)| *role != crate::RunRole::Reference)
        .filter_map(|(id, _)| db.runs.get(id))
}

// ---------- 实验 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExperimentStatus {
    Designing,
    Planned,
    Recorded,
    Running,
    AwaitingVerdict,
    Measured,
    Judged,
}

impl ExperimentStatus {
    pub fn label(self) -> &'static str {
        match self {
            ExperimentStatus::Planned => "已计划",
            ExperimentStatus::Recorded => "已有记录",
            ExperimentStatus::Designing => "设计中",
            ExperimentStatus::Running => "运行中",
            ExperimentStatus::AwaitingVerdict => "待判定",
            ExperimentStatus::Measured => "已有测量",
            ExperimentStatus::Judged => "已判定",
        }
    }
}

pub fn experiment_status(db: &Db, experiment_id: &str) -> ExperimentStatus {
    let mut tests = db.links.targets(experiment_id, Role::Tests).peekable();
    let has_tests = tests.peek().is_some();
    let runs: Vec<_> = experiment_measurements(db, experiment_id).collect();
    if runs.iter().any(|r| !r.finished) {
        return ExperimentStatus::Running;
    }
    if has_tests && tests.all(|h| db.verdicts.values()
        .any(|v| v.experiment_id == experiment_id && v.hypothesis_id == *h))
    {
        return ExperimentStatus::Judged;
    }
    if runs.is_empty() {
        if db.experiments.get(experiment_id).is_some_and(|e| {
            e.result.iter().any(|b| !b.text.trim().is_empty()) || !e.figures.is_empty()
        }) || !crate::evidence::experiment_observations(db, experiment_id).is_empty()
        {
            ExperimentStatus::Recorded
        } else if has_tests
            || [
                Role::Plans,
                Role::Retests,
                Role::Replicates,
                Role::Extends,
                Role::TriggeredBy,
            ]
            .iter()
            .any(|r| db.links.targets(experiment_id, *r).next().is_some())
        {
            ExperimentStatus::Planned
        } else {
            ExperimentStatus::Designing
        }
    } else if !has_tests {
        ExperimentStatus::Measured
    } else {
        ExperimentStatus::AwaitingVerdict
    }
}

/// 解析一条证据 ID（支持 `eval_...` 和 `run_...`）归属的 Run。
pub fn evidence_to_run<'a>(db: &'a Db, evidence_id: &str) -> Option<&'a Run> {
    if let Some(r) = db.runs.get(evidence_id) {
        return Some(r);
    }
    db.find_eval(evidence_id).map(|(r, _)| r)
}

/// Traverse explicit measurements only. A shared experiment or an entire hypothesis
/// is never a proxy for evidence. A comparison contributes the union of both sides.
pub fn verdict_runs<'a>(db: &'a Db, verdict: &Verdict) -> Vec<&'a Run> {
    let mut runs = BTreeMap::new();
    let mut add = |run: &'a Run| {
        if db
            .links
            .find(&verdict.experiment_id, Role::Uses, &run.id)
            .is_none_or(|l| l.run_role != Some(crate::RunRole::Reference))
        {
            runs.insert(&run.id, run);
        }
    };
    for id in &verdict.evidence {
        if let Some(r) = evidence_to_run(db, id) {
            add(r);
        }
        if let Some(o) = db.observations.get(id) {
            for r in o.direct_runs(db) {
                add(r);
            }
            for cmp in o.evidence.iter().filter_map(|id| db.comparisons.get(id)) {
                for (r, _) in cmp.eval_ids().filter_map(|id| db.find_eval(id)) {
                    add(r);
                }
            }
        }
    }
    runs.into_values().collect()
}

/// 结论直接引用的 Run（支持 `run_...` 与 `eval_...` 反查 Run，同一 Run 只计一次）。
pub fn claim_evidence_runs<'a>(db: &'a Db, claim: &Claim) -> Vec<&'a Run> {
    let mut runs = BTreeMap::new();
    for verdict in claim
        .verdict_ids
        .iter()
        .filter_map(|id| db.verdicts.get(id))
    {
        for run in verdict_runs(db, verdict) {
            runs.insert(&run.id, run);
        }
    }
    runs.into_values().collect()
}

// ---------- 差距观察 ----------

/// 仅列出来源指向这条差距观察的现有问题，保留各问题自身的状态。
pub fn gap_questions<'a>(db: &'a Db, gap: &Gap) -> Vec<&'a Question> {
    db.links
        .sources(&gap.id, Role::SourcedFrom)
        .filter_map(|id| db.questions.get(id))
        .collect()
}

// ---------- 理想卡片 ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdealStatus {
    New,
    Same {
        domain_card: Id,
    },
    Differs {
        domain_card: Id,
        fields: Vec<String>,
    },
}

impl IdealStatus {
    pub fn label(&self) -> &'static str {
        match self {
            IdealStatus::New => "新增",
            IdealStatus::Same { .. } => "相同",
            IdealStatus::Differs { .. } => "差异",
        }
    }
}

static NULL: Value = Value::Null;

/// 值不同的字段名。缺失字段按 null 算。
pub fn field_diff(a: &Card, b: &Card) -> Vec<String> {
    let keys: BTreeSet<&String> = a.fields.keys().chain(b.fields.keys()).collect();
    let val = |c: &Card, k: &str| -> Value { c.fields.get(k).map_or(&NULL, |s| &s.value).clone() };
    keys.into_iter()
        .filter(|k| val(a, k) != val(b, k))
        .cloned()
        .collect()
}

/// 和领域模型里同 component_type 的卡片比对，取差异最少的那张。
pub fn ideal_status(db: &Db, card: &Card) -> IdealStatus {
    let Some(ct) = card.component_type.as_deref() else {
        return IdealStatus::New;
    };
    let Some(domain) = db.model_of_kind(ModelKind::Domain) else {
        return IdealStatus::New;
    };
    let best = db
        .cards
        .values()
        .filter(|c| c.model_id == domain.id && c.component_type.as_deref() == Some(ct))
        .map(|c| (field_diff(c, card), c))
        .min_by(|a, b| a.0.len().cmp(&b.0.len()).then(a.1.id.cmp(&b.1.id)));
    match best {
        None => IdealStatus::New,
        Some((d, c)) if d.is_empty() => IdealStatus::Same {
            domain_card: c.id.clone(),
        },
        Some((d, c)) => IdealStatus::Differs {
            domain_card: c.id.clone(),
            fields: d,
        },
    }
}

// ---------- 卡片角标 ----------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardBadges {
    /// `concerns` 它的假设数。
    pub hypotheses: usize,
    /// `modifies`（领域卡）或 `realizes`（理想卡）它的版本/方案数。
    pub versions: usize,
    /// 这些版本的 Run 上的异常数。
    pub anomalies: usize,
}

pub fn card_badges(db: &Db, card_id: &str) -> CardBadges {
    let hypotheses = db.links.sources(card_id, Role::Concerns).count();
    let versions: BTreeSet<&Id> = db
        .links
        .sources(card_id, Role::Modifies)
        .chain(db.links.sources(card_id, Role::Realizes))
        .collect();
    let anomalies = db
        .anomalies
        .values()
        .filter(|a| {
            db.runs
                .get(&a.run_id)
                .is_some_and(|r| versions.contains(&r.version_id))
        })
        .count();
    CardBadges {
        hypotheses,
        versions: versions.len(),
        anomalies,
    }
}

// ---------- 现象 / 错误模式趋势 ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrendPoint {
    pub version_id: Id,
    pub count: usize,
    pub fixed: usize,
    pub fresh: usize,
}

/// 按版本创建时间排列，只算有已完成 Run 的版本（没跑过的版本不能说「已修复」）。
pub fn pattern_trend(db: &Db, pattern_id: &str) -> Vec<TrendPoint> {
    let mut by_version: BTreeMap<&Id, (usize, BTreeSet<&str>)> = BTreeMap::new();
    for a_id in db.links.sources(pattern_id, Role::Exhibits) {
        let Some(a) = db.anomalies.get(a_id) else {
            continue;
        };
        let Some(r) = db.runs.get(&a.run_id) else {
            continue;
        };
        if !a.is_sample() { continue; }
        let slot = by_version.entry(&r.version_id).or_default();
        slot.0 += 1;
        slot.1.insert(&a.sample_key);
    }
    let mut versions: Vec<&ModelVersion> = db
        .versions
        .values()
        .filter(|v| db.runs.values().any(|r| r.version_id == v.id && r.finished))
        .collect();
    versions.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));

    let mut out = Vec::with_capacity(versions.len());
    let mut prev: Option<BTreeSet<&str>> = None;
    for v in versions {
        let (count, keys) = by_version.remove(&v.id).unwrap_or_default();
        let fixed = prev.as_ref().map_or(0, |p| p.difference(&keys).count());
        let fresh = prev
            .as_ref()
            .map_or(keys.len(), |p| keys.difference(p).count());
        out.push(TrendPoint {
            version_id: v.id.clone(),
            count,
            fixed,
            fresh,
        });
        prev = Some(keys);
    }
    out
}

// ---------- M2a：版本差异自动推导（取代手存 modifies）----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentDiff {
    pub lineage_id: Id,
    pub title: String,
    pub title_changed: bool,
    pub code_changed: bool,
    pub ports_changed: bool,
    pub param_keys_changed: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VersionDiff {
    pub base_version_id: Option<Id>,
    pub target_version_id: Id,
    pub reused_snapshot: bool,
    pub added_lineages: Vec<Id>,
    /// `(lineage_id, old_snapshot_id)`：已移除的组件仍可从旧快照回查。
    pub removed_lineages: Vec<(Id, Id)>,
    pub modified_components: Vec<ComponentDiff>,
    pub edges_added: usize,
    pub edges_removed: usize,
    pub param_diffs: Vec<(String, Value, Value)>,
    pub plan_conflicts: Vec<String>,
}

/// 推导版本相对父版本（或指定对照版本）的净改动，不手存 `modifies`。
pub fn version_diff(db: &Db, target_id: &str, base_override: Option<&str>) -> Option<VersionDiff> {
    let target = db.versions.get(target_id)?;
    let base_id = base_override.or(target.parent_id.as_deref());
    let base = base_id.and_then(|id| db.versions.get(id));

    let mut diff = VersionDiff {
        base_version_id: base.map(|v| v.id.clone()),
        target_version_id: target.id.clone(),
        reused_snapshot: base
            .is_some_and(|b| b.snapshot_id.is_some() && b.snapshot_id == target.snapshot_id),
        ..Default::default()
    };

    // 参数差异（展平顶层 JSON object 键）
    let mut keys = BTreeSet::new();
    if let Some(obj) = base.and_then(|b| b.params.as_object()) {
        keys.extend(obj.keys().cloned());
    }
    if let Some(obj) = target.params.as_object() {
        keys.extend(obj.keys().cloned());
    }
    for k in keys {
        let old = base
            .and_then(|b| b.params.as_object())
            .and_then(|o| o.get(&k))
            .cloned()
            .unwrap_or(Value::Null);
        let new = target
            .params
            .as_object()
            .and_then(|o| o.get(&k))
            .cloned()
            .unwrap_or(Value::Null);
        if old != new {
            diff.param_diffs.push((k, old, new));
        }
    }

    let base_snap = base
        .and_then(|b| b.snapshot_id.as_deref())
        .and_then(|id| db.snapshots.get(id));
    let target_snap = target
        .snapshot_id
        .as_deref()
        .and_then(|id| db.snapshots.get(id));

    if let Some(ts) = target_snap {
        if let Some(bs) = base_snap {
            if bs.id != ts.id {
                let bmap: BTreeMap<&str, &BaselineComponent> = bs
                    .components
                    .iter()
                    .map(|c| (c.lineage_id.as_str(), c))
                    .collect();
                let tmap: BTreeMap<&str, &BaselineComponent> = ts
                    .components
                    .iter()
                    .map(|c| (c.lineage_id.as_str(), c))
                    .collect();
                for (lin, tc) in &tmap {
                    match bmap.get(lin) {
                        None => diff.added_lineages.push((*lin).to_string()),
                        Some(bc) => {
                            let title_changed = bc.title != tc.title;
                            let code_changed = bc.code_ref != tc.code_ref;
                            let ports_changed = bc.ports != tc.ports;
                            let pkeys: BTreeSet<&String> =
                                bc.params.keys().chain(tc.params.keys()).collect();
                            let param_keys_changed: Vec<String> = pkeys
                                .into_iter()
                                .filter(|k| {
                                    bc.params.get(*k).map(|s| &s.value)
                                        != tc.params.get(*k).map(|s| &s.value)
                                })
                                .cloned()
                                .collect();
                            if title_changed
                                || code_changed
                                || ports_changed
                                || !param_keys_changed.is_empty()
                            {
                                diff.modified_components.push(ComponentDiff {
                                    lineage_id: (*lin).to_string(),
                                    title: tc.title.clone(),
                                    title_changed,
                                    code_changed,
                                    ports_changed,
                                    param_keys_changed,
                                });
                            }
                        }
                    }
                }
                for lin in bmap.keys() {
                    if !tmap.contains_key(lin) {
                        diff.removed_lineages
                            .push(((*lin).to_string(), bs.id.clone()));
                    }
                }
                let bedges: BTreeSet<(&str, &str, &str, &str)> = bs
                    .edges
                    .iter()
                    .map(|e| {
                        (
                            e.from_lin.as_str(),
                            e.from_port.as_str(),
                            e.to_lin.as_str(),
                            e.to_port.as_str(),
                        )
                    })
                    .collect();
                let tedges: BTreeSet<(&str, &str, &str, &str)> = ts
                    .edges
                    .iter()
                    .map(|e| {
                        (
                            e.from_lin.as_str(),
                            e.from_port.as_str(),
                            e.to_lin.as_str(),
                            e.to_port.as_str(),
                        )
                    })
                    .collect();
                diff.edges_added = tedges.difference(&bedges).count();
                diff.edges_removed = bedges.difference(&tedges).count();
            }
        } else {
            diff.added_lineages = ts.components.iter().map(|c| c.lineage_id.clone()).collect();
        }
    }

    // 核对「计划改动」与实际差异是否冲突（D8）
    let actual_lins: BTreeSet<&str> = diff
        .added_lineages
        .iter()
        .map(String::as_str)
        .chain(diff.removed_lineages.iter().map(|(l, _)| l.as_str()))
        .chain(
            diff.modified_components
                .iter()
                .map(|m| m.lineage_id.as_str()),
        )
        .collect();
    for plan in &target.planned_changes {
        if let Some(lin) = &plan.target_lin {
            if !actual_lins.contains(lin.as_str()) {
                diff.plan_conflicts.push(format!(
                    "计划改动组件 {lin}（{}），但实际快照对比未见该组件变化",
                    plan.description
                ));
            }
        }
    }

    Some(diff)
}

// ---------- M2b：按基线推导假设验证覆盖 & 方案验证 ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaselineCoverageStatus {
    Unverified,
    Planned,
    Running,
    Judged(VerdictKind),
    Contested,
}

impl BaselineCoverageStatus {
    pub fn label(&self, baseline_name: &str) -> String {
        match self {
            Self::Unverified => format!("在 {baseline_name} 上尚未验证"),
            Self::Planned => format!("已在 {baseline_name} 计划实验（未运行）"),
            Self::Running => format!("在 {baseline_name} 有运行（待判定）"),
            Self::Judged(k) => format!("在 {baseline_name}：{}", k.label()),
            Self::Contested => format!("在 {baseline_name}：有争议"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaselineCoverage {
    pub baseline_id: Id,
    pub baseline_name: String,
    pub status: BaselineCoverageStatus,
    pub verdict_ids: Vec<Id>,
    pub run_ids: Vec<Id>,
}

pub fn baseline_of_version<'a>(db: &'a Db, version_id: &str) -> Option<&'a Baseline> {
    let v = db.versions.get(version_id)?;
    let bid = v.baseline_id.as_deref()?;
    db.baselines.get(bid)
}

/// 严格按判定实际引用的 `eval_id`/Run 归属基线推导假设在各基线上的覆盖情况。
pub fn hypothesis_baseline_coverage(db: &Db, hypothesis_id: &str) -> Vec<BaselineCoverage> {
    let mut baselines: Vec<&Baseline> = db.baselines.values().collect();
    baselines.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let testing_exps: BTreeSet<&Id> = db.links.sources(hypothesis_id, Role::Tests).collect();

    baselines
        .into_iter()
        .map(|bl| {
            let mut verdict_ids = Vec::new();
            let mut run_ids = BTreeSet::new();
            let mut planned = false;
            for exp_id in &testing_exps {
                for vid in db.links.targets(exp_id, Role::Plans) {
                    if db.versions.get(vid).and_then(|v| v.baseline_id.as_deref())
                        == Some(bl.id.as_str())
                    {
                        planned = true;
                    }
                }
                for (rid, role) in db.links.runs_of(exp_id) {
                    if role == crate::RunRole::Reference { continue; }
                    if let Some(r) = db.runs.get(rid) {
                        if db
                            .versions
                            .get(&r.version_id)
                            .and_then(|v| v.baseline_id.as_deref())
                            == Some(bl.id.as_str())
                        {
                            run_ids.insert(r.id.clone());
                        }
                    }
                }
            }

            let mut sup = false;
            let mut weak = false;
            let mut last_kind = None;
            for v in verdicts_where(db, |v| v.hypothesis_id == hypothesis_id) {
                let covers_bl = v.evidence.iter().any(|ev| {
                    evidence_to_run(db, ev).is_some_and(|r| {
                        db.versions
                            .get(&r.version_id)
                            .and_then(|mv| mv.baseline_id.as_deref())
                            == Some(bl.id.as_str())
                    })
                });
                if covers_bl {
                    verdict_ids.push(v.id.clone());
                    if v.verdict == VerdictKind::Supports {
                        sup = true;
                    }
                    if v.verdict == VerdictKind::Weakens {
                        weak = true;
                    }
                    last_kind = Some(v.verdict);
                }
            }

            let status = if let Some(last) = last_kind {
                if sup && weak {
                    BaselineCoverageStatus::Contested
                } else {
                    BaselineCoverageStatus::Judged(last)
                }
            } else if !run_ids.is_empty() {
                BaselineCoverageStatus::Running
            } else if planned {
                BaselineCoverageStatus::Planned
            } else {
                BaselineCoverageStatus::Unverified
            };

            BaselineCoverage {
                baseline_id: bl.id.clone(),
                baseline_name: bl.name.clone(),
                status,
                verdict_ids,
                run_ids: run_ids.into_iter().collect(),
            }
        })
        .collect()
}

/// 实验按实际 `uses` Run 汇总参与基线，并与 `plans` 对照识别「计划但未运行」的基线。
pub fn experiment_baselines(db: &Db, experiment_id: &str) -> (Vec<Id>, Vec<Id>) {
    let mut actual = BTreeSet::new();
    for (rid, _) in db.links.runs_of(experiment_id) {
        if let Some(bid) = db
            .runs
            .get(rid)
            .and_then(|r| db.versions.get(&r.version_id))
            .and_then(|v| v.baseline_id.as_ref())
        {
            actual.insert(bid.clone());
        }
    }
    let mut planned_only = BTreeSet::new();
    for vid in db.links.targets(experiment_id, Role::Plans) {
        if let Some(bid) = db.versions.get(vid).and_then(|v| v.baseline_id.as_ref()) {
            if !actual.contains(bid) {
                planned_only.insert(bid.clone());
            }
        }
    }
    (
        actual.into_iter().collect(),
        planned_only.into_iter().collect(),
    )
}

#[derive(Debug, Clone)]
pub struct SolutionImplSummary {
    pub version_id: Id,
    pub baseline_id: Option<Id>,
    pub baseline_name: String,
    pub role: ImplRole,
    pub ablated_lineages: Vec<Id>,
    pub run_ids: Vec<Id>,
}

/// 区分完整实现（`Full`）与消融变体（`Ablation`），防止消融结果污染完整方案指标。
pub fn solution_implementations(db: &Db, solution_id: &str) -> Vec<SolutionImplSummary> {
    db.links
        .implementations_of(solution_id)
        .filter_map(|(vid, role, ablated)| {
            let v = db.versions.get(vid)?;
            let baseline_name = v
                .baseline_id
                .as_deref()
                .and_then(|bid| db.baselines.get(bid))
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "未归属基线".into());
            let run_ids = db
                .runs
                .values()
                .filter(|r| r.version_id == v.id)
                .map(|r| r.id.clone())
                .collect();
            Some(SolutionImplSummary {
                version_id: v.id.clone(),
                baseline_id: v.baseline_id.clone(),
                baseline_name,
                role,
                ablated_lineages: ablated.to_vec(),
                run_ids,
            })
        })
        .collect()
}

/// A single version may play different roles for different solutions.
pub fn version_solution_roles(db: &Db, version_id: &str) -> String {
    let roles: Vec<_> = db
        .links
        .iter()
        .filter(|l| l.from == version_id && l.role == Role::ImplementedBy)
        .map(|l| {
            format!(
                "{}（{}）",
                if l.impl_role == Some(ImplRole::Ablation) {
                    "消融"
                } else {
                    "完整实现"
                },
                l.to
            )
        })
        .collect();
    if roles.is_empty() {
        "基线/未标记".into()
    } else {
        roles.join("、")
    }
}

/// 判断一个版本是否仅为某方案的消融变体（不作为完整方案达成指标计入）。
pub fn is_ablation_version(db: &Db, version_id: &str) -> bool {
    let mut has_ablation = false;
    for l in db.links.iter() {
        if l.role == Role::ImplementedBy && l.from == version_id {
            match l.impl_role.unwrap_or(ImplRole::Full) {
                ImplRole::Full => return false,
                ImplRole::Ablation => has_ablation = true,
            }
        }
    }
    has_ablation
}

// ---------- M2c：科学问题竞争成因未排除提示（V5.2 S6）----------

/// 返回同现象下仍处于「未检验 / 检验中 / 暂时无法区分」的竞争成因假设。
pub fn unexcluded_competing_hypotheses<'a>(db: &'a Db, question_id: &str) -> Vec<&'a Hypothesis> {
    let mut cited_hyps: BTreeSet<&str> = BTreeSet::new();
    for src in db.links.targets(question_id, Role::SourcedFrom) {
        if db.hypotheses.contains_key(src) {
            cited_hyps.insert(src.as_str());
        } else if let Some(v) = db.verdicts.get(src) {
            cited_hyps.insert(v.hypothesis_id.as_str());
        }
    }
    let mut phenomena: BTreeSet<&str> = BTreeSet::new();
    for hid in &cited_hyps {
        for p in db.links.targets(hid, Role::Explains) {
            if db.phenomena.contains_key(p) {
                phenomena.insert(p.as_str());
            }
        }
    }
    let mut out = BTreeMap::new();
    for pid in phenomena {
        for sib_id in db.links.sources(pid, Role::Explains) {
            if cited_hyps.contains(sib_id.as_str()) || !cited_hyps.iter().any(|cited|
                db.links.find(cited, Role::Explains, pid).is_some() &&
                db.links.find(cited, Role::CompetesWith, sib_id).is_some()) {
                continue;
            }
            let Some(h) = db.hypotheses.get(sib_id) else {
                continue;
            };
            if h.kind != HypothesisKind::Cause {
                continue;
            }
            match hypothesis_status(db, &h.id) {
                HypothesisStatus::Untested
                | HypothesisStatus::Planned
                | HypothesisStatus::Testing
                | HypothesisStatus::Judged(VerdictKind::Indistinct) => {
                    out.insert(h.id.clone(), h);
                }
                _ => {}
            }
        }
    }
    out.into_values().collect()
}

/// 科学问题是否具备至少一条 `Supports` 判定基础。
pub fn scientific_question_has_support(db: &Db, question_id: &str) -> bool {
    for src in db.links.targets(question_id, Role::SourcedFrom) {
        if let Some(v) = db.verdicts.get(src) {
            if v.verdict == VerdictKind::Supports {
                return true;
            }
        }
        if db.hypotheses.contains_key(src)
            && db
                .verdicts
                .values()
                .any(|v| v.hypothesis_id == *src && v.verdict == VerdictKind::Supports)
        {
            return true;
        }
    }
    false
}

// ---------- M2c：现实约束核查、能力五项诊断看板、覆盖矩阵、七站地铁图 ----------

#[derive(Debug, Clone)]
pub struct EvalMatch {
    pub baseline_name: String,
    pub version_id: Id,
    pub run_id: Id,
    pub eval_id: Id,
    pub slice_id: Id,
    pub slice_version: u32,
    pub metric: String,
    pub value: f64,
    pub target: f64,
    pub delta: Option<f64>,
    pub incomparable: Option<String>,
    pub satisfied: bool,
    pub slice_version_mismatch: bool,
}

#[derive(Debug, Clone)]
pub struct ConstraintCheck {
    pub constraint_id: Id,
    pub constraint_title: String,
    pub criterion: MetricCriterion,
    pub eval: EvalMatch,
    pub violated: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CapabilityDiagnostics {
    pub capability_id: Id,
    pub capability_title: String,
    pub criterion: Option<MetricCriterion>,
    /// ① 测差距（同切片实测 vs 达成标准，仅完整实现/基线，排除消融变体）
    pub gap_matches: Vec<EvalMatch>,
    /// 关联的 `under` 现实约束核查（含退化越界标记）
    pub constraint_checks: Vec<ConstraintCheck>,
    /// ② 切分定位（按切片分组的 Run 实测）
    pub slice_evals: Vec<(String, String, f64, Id, Id)>,
    /// ③ 找失效边界（关联的现象与边界条件）
    pub phenomenon_ids: Vec<Id>,
    /// ④ 追踪失效过程（关联的异常观测位置与 Trace）
    pub anomaly_ids: Vec<Id>,
    pub trace_ids: Vec<Id>,
    /// ⑤ 检查违反假设（异常 suspects + 成因 challenges + 相关解释有支持判定）
    pub suspected_assumptions: Vec<(String, String, bool)>,
    /// Card, verdict, and explicit scope. A supporting verdict alone never implies failure.
    pub assumption_failures: BTreeSet<(Id, Id, String)>,
}

fn measured_runs<'a>(db: &'a Db, card_id: &str) -> BTreeSet<&'a str> {
    db.links
        .iter()
        .filter(|l| l.role == Role::Measures && l.to == card_id)
        .flat_map(|l| db.links.runs_of(&l.from).filter(|(_,role)| *role != crate::RunRole::Reference).map(|(rid, _)| rid.as_str()))
        .collect()
}

fn contributes_full(db: &Db, version: &str, capability: &str) -> bool {
    let mut linked = false;
    for l in db
        .links
        .iter()
        .filter(|l| l.role == Role::ImplementedBy && l.from == version)
    {
        linked = true;
        if l.impl_role.unwrap_or(ImplRole::Full) == ImplRole::Full
            && db.links.find(&l.to, Role::Realizes, capability).is_some()
        {
            return true;
        }
    }
    !linked // An unmodified comparator can still be measured directly.
}

fn same_evaluation(a: &EvalRecord, b: &EvalRecord) -> bool {
    a.dataset_id == b.dataset_id
        && a.dataset_version == b.dataset_version
        && a.slice_id == b.slice_id
        && a.slice_version == b.slice_version
        && a.metric == b.metric
        && a.protocol == b.protocol
        && a.sample_count == b.sample_count
        && a.eval_script_version == b.eval_script_version
}

/// Return a reference only when the matching control measures a single value on this baseline.
fn control_value(db: &Db, run: &Run, ev: &EvalRecord) -> Option<f64> {
    let version = db.versions.get(&run.version_id)?;
    let baseline_id = version.baseline_id.as_ref()?;
    let baseline = db.baselines.get(baseline_id)?;
    let mut controls = db
        .runs
        .values()
        .filter(|r| r.finished && r.rerun_scope == run.rerun_scope)
        .filter(|r| {
            db.versions.get(&r.version_id).is_some_and(|v| {
                v.baseline_id.as_ref() == Some(baseline_id)
                    && baseline
                        .root_version_id
                        .as_ref()
                        .map_or(v.parent_id.is_none(), |root| root == &v.id)
            })
        })
        .flat_map(|r| {
            r.evals
                .iter()
                .filter(|ref_ev| same_evaluation(ev, ref_ev))
                .map(|e| (r.seed, e.value))
        })
        .collect::<Vec<_>>();
    if controls.iter().any(|(seed, _)| *seed == run.seed) {
        controls.retain(|(seed, _)| *seed == run.seed);
    }
    let value = controls.first()?.1;
    controls.iter().all(|(_, v)| *v == value).then_some(value)
}

/// 检查理想能力卡的五项诊断证据与关联现实约束是否退化越界。
pub fn capability_diagnostics(
    db: &Db,
    space_db: Option<&Db>,
    capability_id: &str,
) -> Option<CapabilityDiagnostics> {
    let cap = db.cards.get(capability_id)?;
    let mut diag = CapabilityDiagnostics {
        capability_id: cap.id.clone(),
        capability_title: cap.title.clone(),
        criterion: cap.criterion_target.clone(),
        ..Default::default()
    };

    let measure_ids = measured_runs(db, capability_id);
    let eval_for_criterion = |crit: &MetricCriterion, runs: &BTreeSet<&str>, constraint: bool| {
        let mut matches = Vec::new();
        let slice = db.slices.get(&crit.slice_id);
        let records: Vec<_> = db
            .runs
            .values()
            .filter(|r| {
                r.finished
                    && runs.contains(r.id.as_str())
                    && contributes_full(db, &r.version_id, capability_id)
            })
            .flat_map(|r| {
                r.evals
                    .iter()
                    .filter(move |ev| ev.slice_id == crit.slice_id && ev.metric == crit.metric)
                    .map(move |e| (r, e))
            })
            .collect();
        let aligned = |ev: &EvalRecord| {
            ev.slice_version == crit.slice_version
                && slice.is_some_and(|s| {
                    ev.dataset_id == s.dataset_id
                        && !s.dataset_version.is_empty()
                        && ev.dataset_version == s.dataset_version
                })
        };
        let protocols: BTreeSet<_> = records
            .iter()
            .filter(|(r, e)| aligned(e) && r.rerun_scope.is_none())
            .map(|(_, e)| (&e.protocol, e.sample_count, &e.eval_script_version))
            .collect();
        for (run, ev) in records {
            let reason = if !aligned(ev) {
                Some("数据集或切片版本不一致")
            } else if ev.protocol.is_empty()
                || ev.eval_script_version.is_empty()
                || ev.sample_count == 0
            {
                Some("评测口径或样本覆盖未记录")
            } else if run.rerun_scope.is_some() {
                Some("须核对补跑样本覆盖")
            } else if !constraint && protocols.len() != 1 {
                Some("同一指标存在不同协议、样本数或脚本版本")
            } else {
                None
            };
            let control = if crit.direction == ThresholdDir::MaxDrop {
                control_value(db, run, ev)
            } else {
                None
            };
            let reason = reason.or_else(|| {
                (crit.direction == ThresholdDir::MaxDrop && control.is_none())
                    .then_some("本基线缺少唯一可比对照")
            });
            let delta = reason
                .is_none()
                .then(|| control.map_or(ev.value - crit.target, |base| base - ev.value));
            // Absolute bounds apply to each observation. MaxDrop uses only
            // the same baseline and exact evaluation scope via control_value.
            // Label distinct scopes so a passing P50 cannot hide a failing P95.
            let scope = (constraint && protocols.len() > 1).then(|| {
                format!(
                    "{} · {} 个样本 · {}",
                    ev.protocol, ev.sample_count, ev.eval_script_version
                )
            });
            let matched = EvalMatch {
                baseline_name: baseline_of_version(db, &run.version_id)
                    .map_or_else(|| run.version_id.clone(), |b| b.name.clone()),
                version_id: run.version_id.clone(),
                run_id: run.id.clone(),
                eval_id: ev.eval_id.clone(),
                slice_id: ev.slice_id.clone(),
                slice_version: ev.slice_version,
                metric: ev.metric.clone(),
                value: ev.value,
                target: crit.target,
                delta,
                satisfied: reason.is_none()
                    && crit.direction.satisfied(ev.value, crit.target, control),
                slice_version_mismatch: ev.slice_version != crit.slice_version,
                incomparable: reason.map(str::to_owned),
            };
            matches.push((matched, scope));
        }
        matches.sort_by(|(a, _), (b, _)| {
            a.baseline_name
                .cmp(&b.baseline_name)
                .then(a.eval_id.cmp(&b.eval_id))
        });
        matches
    };
    if let Some(crit) = &cap.criterion_target {
        diag.gap_matches = eval_for_criterion(crit, &measure_ids, false)
            .into_iter()
            .map(|(m, _)| m)
            .collect();
    }
    for cid in db.links.targets(&cap.id, Role::Under) {
        let Some(constraint) = db
            .cards
            .get(cid)
            .filter(|c| c.role == Some(CardRole::Constraint))
        else {
            continue;
        };
        let Some(crit) = &constraint.criterion_target else {
            continue;
        };
        let runs = measured_runs(db, cid);
        for (m, scope) in eval_for_criterion(crit, &runs, true) {
            let constraint_title = match scope {
                Some(scope) => format!("{}（{}，分口径核对）", constraint.title, scope),
                None => constraint.title.clone(),
            };
            diag.constraint_checks.push(ConstraintCheck {
                constraint_id: cid.clone(),
                constraint_title,
                criterion: crit.clone(),
                violated: m.incomparable.is_none() && !m.satisfied,
                eval: m,
            });
        }
    }
    let mut slice_rows = Vec::new();
    for run in db
        .runs
        .values()
        .filter(|r| measure_ids.contains(r.id.as_str()))
    {
        let bname = baseline_of_version(db, &run.version_id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| run.version_id.clone());
        for ev in &run.evals {
            let sl_name = db
                .slices
                .get(&ev.slice_id)
                .map(|s| format!("{} (v{})", s.name, ev.slice_version))
                .unwrap_or_else(|| format!("{} (v{})", ev.slice_id, ev.slice_version));
            slice_rows.push((
                sl_name,
                format!("{bname} / {}", ev.metric),
                ev.value,
                run.id.clone(),
                ev.eval_id.clone(),
            ));
        }
    }
    diag.slice_evals = slice_rows;

    // ③ 找失效边界：affects → capability_id 的现象
    let mut phens: Vec<Id> = db
        .links
        .sources(&cap.id, Role::Affects)
        .filter(|id| db.phenomena.contains_key(*id))
        .cloned()
        .collect();
    phens.sort();
    diag.phenomenon_ids = phens.clone();

    // ④ 追踪失效过程：异常观测位置与 Trace
    let mut an_ids = BTreeSet::new();
    let mut tr_ids = BTreeSet::new();
    for pid in &phens {
        for aid in db.links.sources(pid, Role::Exhibits) {
            if let Some(a) = db.anomalies.get(aid) {
                an_ids.insert(a.id.clone());
                for tr in db.traces.values() {
                    if a.is_sample() && tr.run_id == a.run_id && tr.sample_key == a.sample_key {
                        tr_ids.insert(tr.id.clone());
                    }
                }
            }
        }
    }
    diag.anomaly_ids = an_ids.iter().cloned().collect();
    diag.trace_ids = tr_ids.into_iter().collect();

    // ⑤ 检查违反假设（结合项目 links + 空间 links + Verdict 内嵌 domain_pins）
    let mut assumptions: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let resolve_domain_title = |card_id: &str| -> String {
        let bare = card_id.rsplit('/').next().unwrap_or(card_id);
        db.cards
            .get(bare)
            .or_else(|| space_db.and_then(|s| s.cards.get(bare)))
            .map(|c| c.title.clone())
            .unwrap_or_else(|| bare.to_string())
    };
    let project_prefix = db.project.as_ref().map(|p| format!("{}/", p.id));

    for aid in &an_ids {
        for target in db.links.targets(aid, Role::Suspects) {
            assumptions
                .entry(target.clone())
                .or_insert_with(|| (resolve_domain_title(target), false));
        }
        if let (Some(sdb), Some(pref)) = (space_db, &project_prefix) {
            let qid = format!("{pref}{aid}");
            for target in sdb.links.targets(&qid, Role::Suspects) {
                assumptions
                    .entry(target.clone())
                    .or_insert_with(|| (resolve_domain_title(target), false));
            }
        }
    }
    for pid in &phens {
        for hid in db.links.sources(pid, Role::Explains) {
            let supported = db
                .verdicts
                .values()
                .any(|v| v.hypothesis_id == *hid && v.verdict == VerdictKind::Supports);
            for target in db.links.targets(hid, Role::Challenges) {
                let entry = assumptions
                    .entry(target.clone())
                    .or_insert_with(|| (resolve_domain_title(target), false));
                entry.1 |= supported;
            }
            if let (Some(sdb), Some(pref)) = (space_db, &project_prefix) {
                let qid = format!("{pref}{hid}");
                for target in sdb.links.targets(&qid, Role::Challenges) {
                    let entry = assumptions
                        .entry(target.clone())
                        .or_insert_with(|| (resolve_domain_title(target), false));
                    entry.1 |= supported;
                }
            }
            for v in db.verdicts.values().filter(|v| v.hypothesis_id == *hid) {
                for pin in &v.domain_pins {
                    let entry = assumptions
                        .entry(pin.card_id.clone())
                        .or_insert_with(|| (format!("{} (r{})", pin.title, pin.rev), false));
                    entry.1 |= v.verdict == VerdictKind::Supports;
                    if let Some(scope) = pin.failure_conditions.as_ref().filter(|s| !s.trim().is_empty()) {
                        diag.assumption_failures.insert((pin.card_id.clone(), v.id.clone(), scope.clone()));
                    }
                }
            }
        }
    }
    diag.suspected_assumptions = assumptions
        .into_iter()
        .map(|(id, (title, proven))| (id, title, proven))
        .collect();

    Some(diag)
}

#[derive(Debug, Clone)]
pub struct CoverageCell {
    pub capability_id: Id,
    pub route_id: Id,
    pub claimed: bool,
    pub measured_summary: Vec<String>,
    pub constraint_warnings: Vec<String>,
    pub gap_ids: Vec<Id>,
}

#[derive(Debug, Clone, Default)]
pub struct CoverageMatrix {
    pub capabilities: Vec<(Id, String)>,
    pub routes: Vec<(Id, String)>,
    pub cells: BTreeMap<(Id, Id), CoverageCell>,
}

/// 能力 × 技术路线覆盖矩阵（§3.2 对照页）。
pub fn capability_route_matrix(db: &Db, space_db: Option<&Db>) -> CoverageMatrix {
    let mut matrix = CoverageMatrix::default();
    let im = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
    let dm = db.model_of_kind(ModelKind::Domain).map(|m| m.id.as_str());

    let mut caps: Vec<&Card> = db
        .cards
        .values()
        .filter(|c| {
            c.parent_id.is_some()
                && Some(c.model_id.as_str()) == im
                && matches!(c.role, Some(CardRole::Capability) | None)
        })
        .collect();
    caps.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));
    matrix.capabilities = caps
        .iter()
        .map(|c| (c.id.clone(), c.title.clone()))
        .collect();

    let mut route_map: BTreeMap<Id, String> = BTreeMap::new();
    if let Some(sdb) = space_db {
        for c in sdb.cards.values() {
            if c.parent_id.is_some()
                && matches!(c.role, Some(CardRole::Route | CardRole::Mechanism))
            {
                route_map.insert(c.id.clone(), format!("{}（空间）", c.title));
            }
        }
    }
    for c in db.cards.values() {
        if c.parent_id.is_some()
            && Some(c.model_id.as_str()) == dm
            && matches!(c.role, Some(CardRole::Route | CardRole::Mechanism) | None)
        {
            route_map
                .entry(c.id.clone())
                .or_insert_with(|| c.title.clone());
        }
    }
    matrix.routes = route_map.into_iter().collect();

    let project_prefix = db.project.as_ref().map(|p| format!("{}/", p.id));

    for (cap_id, _) in &matrix.capabilities {
        let diag = capability_diagnostics(db, space_db, cap_id);
        for (route_id, _) in &matrix.routes {
            let mut claimed = db.links.find(route_id, Role::Claims, cap_id).is_some();
            if let (Some(sdb), Some(pref)) = (space_db, &project_prefix) {
                let qcap = format!("{pref}{cap_id}");
                if sdb.links.find(route_id, Role::Claims, &qcap).is_some() {
                    claimed = true;
                }
            }
            let mut implemented: BTreeSet<&str> = db
                .links
                .sources(route_id, Role::Implements)
                .map(String::as_str)
                .collect();
            if let (Some(sdb), Some(pref)) = (space_db, &project_prefix) {
                implemented.extend(
                    sdb.links
                        .sources(route_id, Role::Implements)
                        .filter_map(|id| id.strip_prefix(pref)),
                );
            }
            let implements_route = |m: &EvalMatch| {
                db.versions.get(&m.version_id).is_some_and(|v| {
                    v.baseline_id
                        .as_deref()
                        .is_some_and(|b| implemented.contains(b))
                        || db.snapshot_of_version(&v.id).is_some_and(|s| {
                            s.components
                                .iter()
                                .any(|c| implemented.contains(c.lineage_id.as_str()))
                        })
                })
            };
            let mut measured_summary = Vec::new();
            let mut constraint_warnings = Vec::new();
            if let Some(d) = &diag {
                for m in d.gap_matches.iter().filter(|m| implements_route(m)) {
                    let scope = m.incomparable.as_deref().unwrap_or("同口径");
                    measured_summary.push(format!(
                        "{}: {}（目标 {}；{}；{}）",
                        m.baseline_name, m.value, m.target, scope, m.eval_id
                    ));
                }
                for c in d
                    .constraint_checks
                    .iter()
                    .filter(|c| c.violated && implements_route(&c.eval))
                {
                    constraint_warnings.push(format!(
                        "约束越界 {}（{}：{}；{}）",
                        c.constraint_title, c.eval.baseline_name, c.eval.value, c.eval.eval_id
                    ));
                }
            }

            let gap_ids: Vec<Id> = db
                .gaps
                .values()
                .filter(|g| {
                    g.ideal_cards.contains(cap_id)
                        && (g.domain_cards.contains(route_id)
                            || g.domain_pins.iter().any(|p| p.card_id == *route_id))
                })
                .map(|g| g.id.clone())
                .collect();

            matrix.cells.insert(
                (cap_id.clone(), route_id.clone()),
                CoverageCell {
                    capability_id: cap_id.clone(),
                    route_id: route_id.clone(),
                    claimed,
                    measured_summary,
                    constraint_warnings,
                    gap_ids,
                },
            );
        }
    }

    matrix
}

#[derive(Debug, Clone)]
pub struct MetroStation {
    pub entity_id: Id,
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub judged: bool,
    pub warnings: Vec<String>,
}

/// 七站研究线索图（§3.3）：能力差距 → 现象 → 成因 → 科学问题 → 方案 → 验证 → 结论。
#[derive(Debug, Clone, Default)]
pub struct MetroBoard {
    pub capabilities_gaps: Vec<MetroStation>,
    pub phenomena: Vec<MetroStation>,
    pub causes: Vec<MetroStation>,
    pub scientific_questions: Vec<MetroStation>,
    pub solutions: Vec<MetroStation>,
    pub verifications: Vec<MetroStation>,
    pub claims: Vec<MetroStation>,
}

pub fn metro_board(db: &Db, space_db: Option<&Db>) -> MetroBoard {
    let mut board = MetroBoard::default();

    // 1. 能力差距
    let im = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
    for c in db.cards.values().filter(|c| {
        c.parent_id.is_some()
            && Some(c.model_id.as_str()) == im
            && matches!(c.role, Some(CardRole::Capability) | None)
    }) {
        let mut warnings = Vec::new();
        let mut detail = String::new();
        let mut has_measured = false;
        if let Some(diag) = capability_diagnostics(db, space_db, &c.id) {
            if let Some(m) = diag.gap_matches.first() {
                has_measured = true;
                detail = format!("{}: {:.1} / 目标 {:.1}", m.baseline_name, m.value, m.target);
            }
            for cc in diag.constraint_checks.iter().filter(|x| x.violated) {
                warnings.push(format!("约束越界：{}", cc.constraint_title));
            }
        }
        board.capabilities_gaps.push(MetroStation {
            entity_id: c.id.clone(),
            kind: Kind::Card,
            title: c.title.clone(),
            detail,
            judged: has_measured,
            warnings,
        });
    }

    // 2. 现象
    for p in db.phenomena.values() {
        let refined: Vec<&Id> = db.links.targets(&p.id, Role::RefinesPhenomenon).collect();
        let detail = if refined.is_empty() {
            format!("{} · {}", p.level.label(), p.novelty.label())
        } else {
            format!("{} · 细化自 {}", p.level.label(), refined[0])
        };
        board.phenomena.push(MetroStation {
            entity_id: p.id.clone(),
            kind: Kind::Phenomenon,
            title: p.title.clone(),
            detail,
            judged: db.links.sources(&p.id, Role::Exhibits).next().is_some()
                || p.source_ref.is_some(),
            warnings: vec![],
        });
    }

    // 3. 成因
    for h in db
        .hypotheses
        .values()
        .filter(|h| h.kind == HypothesisKind::Cause)
    {
        let st = hypothesis_status(db, &h.id);
        board.causes.push(MetroStation {
            entity_id: h.id.clone(),
            kind: Kind::Hypothesis,
            title: format!("H{} {}", h.seq, h.statement),
            detail: format!("{} · {}", h.origin.label(), st.label()),
            judged: matches!(
                st,
                HypothesisStatus::Judged(_) | HypothesisStatus::Contested(_)
            ),
            warnings: vec![],
        });
    }

    // 4. 科学问题
    for q in db.questions.values() {
        let mut warnings = Vec::new();
        if q.kind == QuestionKind::Scientific {
            if !scientific_question_has_support(db, &q.id) {
                warnings.push("证据基础不足（尚无 Supports 成因判定）".into());
            }
            let unexcl = unexcluded_competing_hypotheses(db, &q.id);
            if !unexcl.is_empty() {
                let names = unexcl
                    .iter()
                    .map(|h| format!("H{}", h.seq))
                    .collect::<Vec<_>>()
                    .join("、");
                warnings.push(format!("同现象下仍有未排除竞争解释：{names}"));
            }
        }
        board.scientific_questions.push(MetroStation {
            entity_id: q.id.clone(),
            kind: Kind::Question,
            title: format!("Q{} {}", q.seq, q.title),
            detail: q.kind.label().to_string(),
            judged: scientific_question_has_support(db, &q.id),
            warnings,
        });
    }

    // 5. 方案
    for s in db.solutions.values() {
        let impls = solution_implementations(db, &s.id);
        let full_cnt = impls.iter().filter(|i| i.role == ImplRole::Full).count();
        let abl_cnt = impls
            .iter()
            .filter(|i| i.role == ImplRole::Ablation)
            .count();
        board.solutions.push(MetroStation {
            entity_id: s.id.clone(),
            kind: Kind::Solution,
            title: format!("S{} {}", s.seq, s.title),
            detail: format!("完整实现 {full_cnt} · 消融变体 {abl_cnt}"),
            judged: full_cnt > 0,
            warnings: vec![],
        });
    }

    // 6. 验证（实验）
    for e in db.experiments.values() {
        let st = experiment_status(db, &e.id);
        let (actual_bls, planned_bls) = experiment_baselines(db, &e.id);
        let mut warnings = Vec::new();
        if !planned_bls.is_empty() {
            warnings.push(format!("计划但未运行基线：{}", planned_bls.join("、")));
        }
        board.verifications.push(MetroStation {
            entity_id: e.id.clone(),
            kind: Kind::Experiment,
            title: format!("E{} {}", e.seq, e.title),
            detail: format!(
                "{} · {} · 实测基线 {}",
                e.purpose_kind.label(),
                st.label(),
                actual_bls.len()
            ),
            judged: st == ExperimentStatus::Judged,
            warnings,
        });
    }

    // 7. 结论
    for c in db.claims.values() {
        let runs = claim_evidence_runs(db, c);
        board.claims.push(MetroStation {
            entity_id: c.id.clone(),
            kind: Kind::Claim,
            title: format!("C{} {}", c.seq, c.statement),
            detail: if c.scope.is_empty() {
                format!("{} 条判定 · {} 个去重 Run", c.verdict_ids.len(), runs.len())
            } else {
                format!("{}｜{} 个 Run", c.scope, runs.len())
            },
            judged: !c.verdict_ids.is_empty(),
            warnings: vec![],
        });
    }

    board
}

/// 今日页注意力汇总（§3.1）。
#[derive(Debug, Clone, Default)]
pub struct TodaySummary {
    pub conflict_cards: Vec<(Id, String)>,
    pub untested_hypotheses: Vec<(Id, String, i64)>,
    pub awaiting_verdict_exps: Vec<(Id, String)>,
    pub unspecified_loops: Vec<(Id, String)>,
    pub constraint_violations: Vec<(Id, String)>,
}

pub fn today_summary(db: &Db, space_db: Option<&Db>) -> TodaySummary {
    let mut s = TodaySummary::default();
    for c in db.cards.values() {
        if c.fields.values().any(|f| f.status == FieldStatus::Conflict) {
            s.conflict_cards.push((c.id.clone(), c.title.clone()));
        }
    }
    for h in db.hypotheses.values() {
        if hypothesis_status(db, &h.id) == HypothesisStatus::Untested {
            s.untested_hypotheses.push((
                h.id.clone(),
                format!("H{} {}", h.seq, h.statement),
                h.created_at,
            ));
        }
    }
    s.untested_hypotheses.sort_by_key(|x| x.2);
    for e in db.experiments.values() {
        if experiment_status(db, &e.id) == ExperimentStatus::AwaitingVerdict {
            s.awaiting_verdict_exps
                .push((e.id.clone(), format!("E{} {}", e.seq, e.title)));
        }
    }
    for mm in db.method_maps.values() {
        for (edge, _) in mm.unspecified_loop_exits() {
            s.unspecified_loops.push((
                mm.id.clone(),
                format!("{}：回路 {} 退出条件未说明", mm.title, edge.id),
            ));
        }
    }
    for c in db
        .cards
        .values()
        .filter(|c| c.role == Some(CardRole::Capability))
    {
        if let Some(d) = capability_diagnostics(db, space_db, &c.id) {
            for cc in d.constraint_checks.into_iter().filter(|x| x.violated) {
                s.constraint_violations.push((
                    c.id.clone(),
                    format!(
                        "{}：{} 越界 ({:.2})",
                        c.title, cc.constraint_title, cc.eval.value
                    ),
                ));
            }
        }
    }
    s
}

/// 单个模型版本关联的完整研究脉络（抽象架构、方案、Run、实验、假设、判定与结论）。
#[derive(Debug, Clone, Default)]
pub struct VersionResearchChain {
    pub method_map_ids: Vec<Id>,
    pub solutions: Vec<(Id, String, ImplRole)>,
    pub run_ids: Vec<Id>,
    /// `(experiment_id, experiment_title, role_summary)`
    pub experiments: Vec<(Id, String, String)>,
    /// `(hypothesis_id, seq, statement, status_label)`
    pub hypotheses: Vec<(Id, u32, String, &'static str)>,
    /// `(verdict_id, kind, note)`
    pub verdicts: Vec<(Id, VerdictKind, String)>,
    /// `(claim_id, seq, statement)`
    pub claims: Vec<(Id, u32, String)>,
}

pub fn version_research_chain(db: &Db, version_id: &str) -> VersionResearchChain {
    let mut chain = VersionResearchChain::default();
    let Some(ver) = db.versions.get(version_id) else {
        return chain;
    };

    // 1. 关联的独立抽象架构/流程图（版本显式绑定 + MethodMap 指向该版本/基线 + 映射指向该版本）
    let mut mm_set: BTreeSet<Id> = BTreeSet::new();
    if let Some(mid) = &ver.method_map_id {
        if db.method_maps.contains_key(mid) {
            mm_set.insert(mid.clone());
        }
    }
    for mm in db.method_maps.values() {
        if mm.version_id.as_deref() == Some(version_id)
            || (mm.version_id.is_none() && ver.baseline_id.is_some() && mm.baseline_id == ver.baseline_id)
            || mm.mappings.iter().any(|m| m.version_id == version_id)
        {
            mm_set.insert(mm.id.clone());
        }
    }
    chain.method_map_ids = mm_set.into_iter().collect();

    // 2. 该版本实现的方案（ImplementedBy）
    for l in db.links.iter() {
        if l.role == Role::ImplementedBy && l.from == version_id {
            if let Some(sol) = db.solutions.get(&l.to) {
                chain.solutions.push((
                    sol.id.clone(),
                    format!("S{} {}", sol.seq, sol.title),
                    l.impl_role.unwrap_or(ImplRole::Full),
                ));
            }
        }
    }

    // 3. 该版本下的 Run
    let mut run_set: BTreeSet<Id> = BTreeSet::new();
    for r in db.runs.values() {
        if r.version_id == version_id {
            run_set.insert(r.id.clone());
        }
    }
    chain.run_ids = run_set.iter().cloned().collect();

    // 4. 关联实验（通过 Run 的 Uses + 版本本身的 Plans）
    let mut exp_map: BTreeMap<Id, (String, Vec<String>)> = BTreeMap::new();
    for l in db.links.iter() {
        if l.role == Role::Uses && run_set.contains(&l.to) {
            if let Some(exp) = db.experiments.get(&l.from) {
                let role_lbl = match l.run_role {
                    Some(crate::RunRole::Control) => "对照",
                    Some(crate::RunRole::Treatment) => "实验组",
                    Some(crate::RunRole::Reference) => "仅供参考",
                    None => "实测",
                };
                let entry = exp_map
                    .entry(exp.id.clone())
                    .or_insert_with(|| (format!("E{} {}", exp.seq, exp.title), vec![]));
                if !entry.1.iter().any(|s| s == role_lbl) {
                    entry.1.push(role_lbl.into());
                }
            }
        } else if l.role == Role::Plans && l.to == version_id {
            if let Some(exp) = db.experiments.get(&l.from) {
                let entry = exp_map
                    .entry(exp.id.clone())
                    .or_insert_with(|| (format!("E{} {}", exp.seq, exp.title), vec![]));
                if !entry.1.iter().any(|s| s == "计划纳入") {
                    entry.1.push("计划纳入".into());
                }
            }
        }
    }

    let mut hyp_ids: BTreeSet<Id> = BTreeSet::new();
    // 直接 concerns 该版本或该版本组件的假设
    for hid in db.links.sources(version_id, Role::Concerns) {
        if db.hypotheses.contains_key(hid) {
            hyp_ids.insert(hid.clone());
        }
    }
    for (eid, (etitle, roles)) in &exp_map {
        chain.experiments.push((eid.clone(), etitle.clone(), roles.join("/")));
        for hid in db.links.targets(eid, Role::Tests) {
            if db.hypotheses.contains_key(hid) {
                hyp_ids.insert(hid.clone());
            }
        }
    }

    for hid in &hyp_ids {
        if let Some(h) = db.hypotheses.get(hid) {
            let local = verdicts_where(db, |v| {
                v.hypothesis_id == *hid
                    && verdict_runs(db, v)
                        .iter()
                        .any(|r| r.version_id == version_id)
            });
            let st = if let Some(last) = local.last() {
                if local.iter().any(|v|v.verdict==VerdictKind::Supports) &&
                    local.iter().any(|v|v.verdict==VerdictKind::Weakens) {
                    HypothesisStatus::Contested(last.verdict)
                } else { HypothesisStatus::Judged(last.verdict) }
            } else if exp_map.keys().any(|eid|db.links.find(eid,Role::Tests,hid).is_some() &&
                db.links.runs_of(eid).any(|(rid,role)|role!=crate::RunRole::Reference && run_set.contains(rid))) {
                HypothesisStatus::Testing
            } else if exp_map.keys().any(|eid| {
                db.links.find(eid, Role::Tests, hid).is_some()
                    && db.links.find(eid, Role::Plans, version_id).is_some()
            }) {
                HypothesisStatus::Planned
            } else { HypothesisStatus::Untested };
            chain
                .hypotheses
                .push((h.id.clone(), h.seq, h.statement.clone(), st.label()));
        }
    }
    chain.hypotheses.sort_by_key(|x| x.1);

    // 5. 关联判定（只列出实际引用了该版本 Run / eval_id 的判定）
    let mut vd_ids: BTreeSet<Id> = BTreeSet::new();
    for v in db.verdicts.values() {
        let touches_run = verdict_runs(db, v)
            .iter()
            .any(|r| r.version_id == version_id);
        if touches_run {
            vd_ids.insert(v.id.clone());
            chain.verdicts.push((v.id.clone(), v.verdict, v.note.clone()));
        }
    }

    // 6. 关联结论（引用了上述判定）
    for c in db.claims.values() {
        if c.verdict_ids.iter().any(|vid| vd_ids.contains(vid)) {
            chain.claims.push((c.id.clone(), c.seq, c.statement.clone()));
        }
    }
    chain.claims.sort_by_key(|x| x.1);

    chain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{Link, RunRole};

    fn ver(db: &mut Db, id: &str, t: i64, dirty: bool) {
        db.put(ModelVersion {
            id: id.into(),
            parent_id: None,
            label: None,
            commit: "c0ffee".into(),
            params: Value::Null,
            diff_hash: None,
            dirty,
            fingerprint: "fp".into(),
            note: String::new(),
            created_at: t,
            baseline_id: None,
            snapshot_id: None,
            method_map_id: None,
            changes_summary: vec![],
            borrows_from: vec![],
            planned_changes: vec![],
        });
    }

    fn run(
        db: &mut Db,
        id: &str,
        version: &str,
        seed: i64,
        provenance: Provenance,
        finished: bool,
    ) {
        db.put(Run {
            id: id.into(),
            version_id: version.into(),
            seed,
            params: Value::Null,
            metrics: BTreeMap::new(),
            curves_ref: None,
            artifacts: vec![],
            provenance,
            finished,
            started_at: 0,
            evals: vec![],
            parent_run_id: None,
            rerun_scope: None,
        });
    }

    fn verdict(
        db: &mut Db,
        id: &str,
        exp: &str,
        h: &str,
        kind: VerdictKind,
        evidence: &[&str],
        t: i64,
    ) {
        db.put(Verdict {
            id: id.into(),
            experiment_id: exp.into(),
            hypothesis_id: h.into(),
            verdict: kind,
            evidence: evidence.iter().map(|s| s.to_string()).collect(),
            conditions: String::new(),
            note: String::new(),
            author: Author::Human,
            domain_pins: vec![],
            created_at: t,
        });
    }

    fn claim(db: &mut Db, id: &str, verdicts: &[&str]) {
        db.put(Claim {
            figure_ids: vec![],
            id: id.into(),
            seq: 1,
            statement: "s".into(),
            scope: String::new(),
            verdict_ids: verdicts.iter().map(|s| s.to_string()).collect(),
            created_at: 0,
        });
    }

    fn card(db: &mut Db, id: &str, model: &str, ct: Option<&str>, fields: &[(&str, i64)]) {
        db.put(Card {
            id: id.into(),
            model_id: model.into(),
            parent_id: None,
            title: id.into(),
            component_type: ct.map(Into::into),
            ports: vec![],
            fields: fields
                .iter()
                .map(|(k, v)| (k.to_string(), Sourced::confirmed(*v)))
                .collect(),
            body: vec![],
            compute_graph_id: None,
            pos: Pos::default(),
            role: None,
            rev: 1,
            origin: None,
            supplement: false,
            criterion_target: None,
            slice_id: None,
        });
    }

    fn link(db: &mut Db, from: &str, role: Role, to: &str) {
        db.links.insert(Link::new(from, role, to)).unwrap();
    }

    #[test]
    fn hypothesis_and_experiment_lifecycle() {
        let mut db = Db::default();
        assert_eq!(hypothesis_status(&db, "h_1"), HypothesisStatus::Untested);
        link(&mut db, "exp_1", Role::Tests, "h_1");
        assert_eq!(hypothesis_status(&db, "h_1"), HypothesisStatus::Planned);
        assert_eq!(experiment_status(&db, "exp_1"), ExperimentStatus::Planned);

        ver(&mut db, "mv_a", 1, false);
        run(&mut db, "run_1", "mv_a", 1, Provenance::Rc, false);
        db.links
            .insert(Link::uses("exp_1", "run_1", RunRole::Treatment))
            .unwrap();
        assert_eq!(hypothesis_status(&db, "h_1"), HypothesisStatus::Testing);
        assert_eq!(experiment_status(&db, "exp_1"), ExperimentStatus::Running);
        db.runs.get_mut("run_1").unwrap().finished = true;
        assert_eq!(
            experiment_status(&db, "exp_1"),
            ExperimentStatus::AwaitingVerdict
        );

        verdict(
            &mut db,
            "vd_1",
            "exp_1",
            "h_1",
            VerdictKind::Supports,
            &["run_1"],
            10,
        );
        assert_eq!(experiment_status(&db, "exp_1"), ExperimentStatus::Judged);
        assert_eq!(
            hypothesis_status(&db, "h_1"),
            HypothesisStatus::Judged(VerdictKind::Supports)
        );
        verdict(
            &mut db,
            "vd_2",
            "exp_1",
            "h_1",
            VerdictKind::Weakens,
            &["run_1"],
            20,
        );
        assert_eq!(
            hypothesis_status(&db, "h_1"),
            HypothesisStatus::Contested(VerdictKind::Weakens)
        );
    }

    #[test]
    fn claim_lists_each_cited_run_once_with_its_original_source() {
        let mut db = Db::default();
        ver(&mut db, "mv_a", 1, false);
        ver(&mut db, "mv_b", 2, true);
        run(&mut db, "run_a", "mv_a", 42, Provenance::Rc, true);
        run(&mut db, "run_b", "mv_b", 42, Provenance::Codex, true);
        run(&mut db, "run_other", "mv_b", 43, Provenance::Rc, true);
        verdict(
            &mut db,
            "vd_1",
            "exp_1",
            "h_1",
            VerdictKind::Supports,
            &["run_a", "figure.png"],
            10,
        );
        verdict(
            &mut db,
            "vd_2",
            "exp_1",
            "h_1",
            VerdictKind::Weakens,
            &["run_b", "run_a"],
            20,
        );
        claim(&mut db, "clm_1", &["vd_1", "vd_2"]);

        let runs = claim_evidence_runs(&db, &db.claims["clm_1"]);
        assert_eq!(runs, [&db.runs["run_a"], &db.runs["run_b"]]);
    }

    #[test]
    fn gap_lists_questions_independently_of_support_and_realizes_links() {
        let mut db = Db::default();
        let gap = Gap {
            id: "gap_1".into(),
            block_id: "b_1".into(),
            title: "g".into(),
            domain_cards: vec![],
            ideal_cards: vec!["card_i".into()],
            domain_pins: vec![],
        };
        ver(&mut db, "mv_a", 1, false);
        for (i, id) in ["run_1", "run_2", "run_3"].iter().enumerate() {
            run(&mut db, id, "mv_a", i as i64, Provenance::Rc, true);
        }
        verdict(
            &mut db,
            "vd_1",
            "exp_1",
            "h_1",
            VerdictKind::Supports,
            &["run_1", "run_2", "run_3"],
            10,
        );
        claim(&mut db, "clm_1", &["vd_1"]);
        link(&mut db, "mv_a", Role::Realizes, "card_i");
        link(&mut db, "q_missing", Role::SourcedFrom, "gap_1");
        assert!(gap_questions(&db, &gap).is_empty());

        db.put(Question {
            id: "q_1".into(),
            seq: 1,
            parent_id: None,
            kind: QuestionKind::Exploratory,
            title: "失效边界在哪里".into(),
            body: vec![],
            closed: true,
            created_at: 1,
        });
        link(&mut db, "q_1", Role::SourcedFrom, "gap_1");
        assert_eq!(gap_questions(&db, &gap), [&db.questions["q_1"]]);
    }

    #[test]
    fn ideal_card_comparison() {
        let mut db = Db::default();
        db.put(Model {
            id: "model_d".into(),
            kind: ModelKind::Domain,
            root_card_id: "card_rd".into(),
        });
        db.put(Model {
            id: "model_i".into(),
            kind: ModelKind::Ideal,
            root_card_id: "card_ri".into(),
        });
        card(&mut db, "card_d", "model_d", Some("attn"), &[("heads", 8)]);
        card(&mut db, "card_i", "model_i", Some("attn"), &[("heads", 8)]);
        assert_eq!(
            ideal_status(&db, &db.cards["card_i"]),
            IdealStatus::Same {
                domain_card: "card_d".into()
            }
        );
        card(
            &mut db,
            "card_i",
            "model_i",
            Some("attn"),
            &[("heads", 16), ("rope", 1)],
        );
        assert_eq!(
            ideal_status(&db, &db.cards["card_i"]),
            IdealStatus::Differs {
                domain_card: "card_d".into(),
                fields: vec!["heads".into(), "rope".into()]
            }
        );
        card(&mut db, "card_i", "model_i", Some("moe"), &[]);
        assert_eq!(ideal_status(&db, &db.cards["card_i"]), IdealStatus::New);
        card(&mut db, "card_i", "model_i", None, &[]);
        assert_eq!(ideal_status(&db, &db.cards["card_i"]), IdealStatus::New);
    }

    #[test]
    fn badges_and_trend() {
        let mut db = Db::default();
        ver(&mut db, "mv_a", 1, false);
        ver(&mut db, "mv_b", 2, false);
        ver(&mut db, "mv_c", 3, false);
        run(&mut db, "run_1", "mv_a", 1, Provenance::Rc, true);
        run(&mut db, "run_2", "mv_b", 1, Provenance::Rc, true);
        link(&mut db, "h_1", Role::Concerns, "card_d");
        link(&mut db, "mv_a", Role::Modifies, "card_d");
        for (id, r, key) in [
            ("an_1", "run_1", "ds/1"),
            ("an_2", "run_1", "ds/2"),
            ("an_3", "run_2", "ds/2"),
        ] {
            db.put(Anomaly {
                issue: None,
                id: id.into(),
                run_id: r.into(),
                sample_key: key.into(),
                sample_ref: String::new(),
                description: String::new(),
                provenance: Provenance::Rc,
                observed_lineage_id: None,
                observed_graph_node: None,
                slice_id: None,
                conditions: String::new(),
            });
            link(&mut db, id, Role::Exhibits, "ep_1");
        }
        assert_eq!(
            card_badges(&db, "card_d"),
            CardBadges {
                hypotheses: 1,
                versions: 1,
                anomalies: 2
            }
        );
        let t = pattern_trend(&db, "ep_1");
        assert_eq!(
            t,
            vec![
                TrendPoint {
                    version_id: "mv_a".into(),
                    count: 2,
                    fixed: 0,
                    fresh: 2
                },
                TrendPoint {
                    version_id: "mv_b".into(),
                    count: 1,
                    fixed: 1,
                    fresh: 0
                },
            ]
        );
    }

    #[test]
    fn multi_baseline_coverage_and_unexcluded_competitor_and_version_diff() {
        let mut db = Db::default();
        db.put(Baseline {
            id: "bl_a".into(),
            name: "基线 A".into(),
            summary: String::new(),
            paper_only: false,
            reported_metrics: vec![],
            root_version_id: Some("mv_a0".into()),
            created_at: 1,
        });
        db.put(Baseline {
            id: "bl_b".into(),
            name: "基线 B".into(),
            summary: String::new(),
            paper_only: false,
            reported_metrics: vec![],
            root_version_id: Some("mv_b0".into()),
            created_at: 2,
        });
        let snap0 = StructureSnapshot {
            id: "snap_0".into(),
            baseline_id: "bl_a".into(),
            hash: "h0".into(),
            components: vec![BaselineComponent {
                lineage_id: "lin_chunk".into(),
                parent_lineage_id: None,
                title: "固定分块".into(),
                component_type: Some("切分".into()),
                ports: vec![],
                params: BTreeMap::from([("size".into(), Sourced::confirmed(512))]),
                code_ref: None,
                static_graph_id: None,
                default_pos: Pos::default(),
            }],
            edges: vec![],
            graphs: vec![],
            created_at: 1,
        };
        let snap1 = StructureSnapshot {
            id: "snap_1".into(),
            baseline_id: "bl_a".into(),
            hash: "h1".into(),
            components: vec![
                BaselineComponent {
                    lineage_id: "lin_chunk".into(),
                    parent_lineage_id: None,
                    title: "语义分段".into(),
                    component_type: Some("切分".into()),
                    ports: vec![],
                    params: BTreeMap::from([("size".into(), Sourced::confirmed(512))]),
                    code_ref: None,
                    static_graph_id: None,
                    default_pos: Pos::default(),
                },
                BaselineComponent {
                    lineage_id: "lin_rerank".into(),
                    parent_lineage_id: None,
                    title: "重排器".into(),
                    component_type: Some("检索".into()),
                    ports: vec![],
                    params: BTreeMap::new(),
                    code_ref: None,
                    static_graph_id: None,
                    default_pos: Pos::default(),
                },
            ],
            edges: vec![],
            graphs: vec![],
            created_at: 2,
        };
        db.put(snap0);
        db.put(snap1);
        ver(&mut db, "mv_a0", 1, false);
        db.versions.get_mut("mv_a0").unwrap().baseline_id = Some("bl_a".into());
        db.versions.get_mut("mv_a0").unwrap().snapshot_id = Some("snap_0".into());
        db.versions.get_mut("mv_a0").unwrap().params = serde_json::json!({"top_k": 5});
        ver(&mut db, "mv_a1", 2, false);
        db.versions.get_mut("mv_a1").unwrap().parent_id = Some("mv_a0".into());
        db.versions.get_mut("mv_a1").unwrap().baseline_id = Some("bl_a".into());
        db.versions.get_mut("mv_a1").unwrap().snapshot_id = Some("snap_1".into());
        db.versions.get_mut("mv_a1").unwrap().params = serde_json::json!({"top_k": 10});

        let vd = version_diff(&db, "mv_a1", None).unwrap();
        assert_eq!(vd.added_lineages, vec!["lin_rerank"]);
        assert_eq!(vd.modified_components.len(), 1);
        assert_eq!(vd.param_diffs.len(), 1);

        // 仅在 A 上验证假设 H1，B 必须显示未验证；同现象下竞争假设 H2 未排除时给出提示。
        db.put(Phenomenon {
            id: "phen_1".into(),
            title: "跨界漏检".into(),
            statement: "跨段证据丢失".into(),
            level: PhenomenonLevel::Own,
            novelty: NoveltyKind::Unknown,
            novelty_basis: String::new(),
            conditions: String::new(),
            boundary: String::new(),
            source_quote: None,
            source_block_id: None,
            source_ref: None,
            created_at: 1,
        });
        db.put(Hypothesis {
            id: "h_1".into(),
            seq: 1,
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Own,
            statement: "切分破坏语义边界".into(),
            predictions: vec![],
            created_at: 1,
        });
        db.put(Hypothesis {
            id: "h_2".into(),
            seq: 2,
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Own,
            statement: "召回预算不足".into(),
            predictions: vec![],
            created_at: 2,
        });
        link(&mut db, "h_1", Role::Explains, "phen_1");
        link(&mut db, "h_2", Role::Explains, "phen_1");
        run(&mut db, "run_a1", "mv_a1", 1, Provenance::Rc, true);
        db.runs.get_mut("run_a1").unwrap().evals.push(EvalRecord {
            eval_id: "eval_a1".into(),
            dataset_id: "ds_1".into(),
            dataset_version: "1.0".into(),
            slice_id: "sl_1".into(),
            slice_version: 1,
            metric: "recall@5".into(),
            protocol: "exact".into(),
            value: 0.72,
            sample_count: 100,
            eval_script_version: "v1".into(),
            created_at: 1,
        });
        db.links
            .insert(Link::uses("exp_1", "run_a1", RunRole::Treatment))
            .unwrap();
        link(&mut db, "exp_1", Role::Tests, "h_1");
        verdict(
            &mut db,
            "vd_1",
            "exp_1",
            "h_1",
            VerdictKind::Supports,
            &["eval_a1"],
            10,
        );

        let cov = hypothesis_baseline_coverage(&db, "h_1");
        assert_eq!(cov.len(), 2);
        assert_eq!(
            cov[0].status,
            BaselineCoverageStatus::Judged(VerdictKind::Supports)
        );
        assert_eq!(cov[1].status, BaselineCoverageStatus::Unverified);

        db.put(Question {
            id: "q_sci".into(),
            seq: 1,
            parent_id: None,
            kind: QuestionKind::Scientific,
            title: "如何保留跨段依赖".into(),
            body: vec![],
            closed: false,
            created_at: 1,
        });
        link(&mut db, "q_sci", Role::SourcedFrom, "vd_1");
        assert!(unexcluded_competing_hypotheses(&db, "q_sci").is_empty());
        link(&mut db, "h_2", Role::CompetesWith, "h_1");
        let unexcl = unexcluded_competing_hypotheses(&db, "q_sci");
        assert_eq!(unexcl.len(), 1);
        assert_eq!(unexcl[0].id, "h_2");
    }

    #[test]
    fn version_research_chain_and_timestamp_formatting_work_on_demo() {
        let root = std::env::temp_dir().join(crate::new_id(crate::Kind::Space));
        let (space, _) = crate::Store::init_space(&root, "链条测试空间").unwrap();
        let (_, proj_db) = crate::workspace::create_demo(&space).unwrap();

        let chain_a2 = version_research_chain(&proj_db, "mv_a2");
        assert!(!chain_a2.method_map_ids.is_empty(), "mv_a2 应关联独立抽象架构");
        assert!(!chain_a2.solutions.is_empty(), "mv_a2 应关联方案实现");
        assert!(!chain_a2.experiments.is_empty(), "mv_a2 应关联对应实验");
        assert!(!chain_a2.hypotheses.is_empty(), "mv_a2 应可追溯到所检验的假设");
        assert!(!chain_a2.verdicts.is_empty(), "mv_a2 应可追溯到人工判定");

        // 2026-12-11 08:00 UTC+8 = 2026-12-11 00:00 UTC = 1796947200000 ms
        let formatted = crate::format_timestamp_ms(1_796_947_200_000);
        assert_eq!(formatted, "2026-12-11 08:00");

        std::fs::remove_dir_all(root).unwrap();
    }
}
