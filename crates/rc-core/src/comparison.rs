//! Group comparisons keep the exact evaluation references. Values and run counts
//! are derived on demand, never copied from the last evaluation of a version.
use crate::{Db, EvalRecord, Id, Role, Run, RunContext};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Comparison {
    pub id: Id,
    /// Explicit experiment scope. Older and project-wide comparisons omit this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experiment_id: Option<Id>,
    /// What is being compared and why.
    pub title: String,
    /// Reference and treatment are local to this comparison, not Run attributes.
    pub left: Vec<Id>,
    pub right: Vec<Id>,
    pub controlled: String,
    pub other_changes: String,
    /// Researcher's confirmation of the common sample set. Equal counts alone
    /// do not establish that the samples are the same.
    pub coverage: String,
    pub overlap_count: Option<u32>,
    pub paired: Option<bool>,
    /// "fraction" for rates in [0,1], "percent" for [0,100], otherwise native units.
    pub unit: String,
    /// "higher", "lower", or blank if not specified.
    pub direction: String,
    pub created_at: i64,
}

#[derive(Debug, Default, Serialize)]
pub struct ComparisonAnalysis {
    pub run_ids: Vec<Id>,
    pub repeats: [Option<crate::research::RepeatSummary>; 2],
    pub issues: Vec<String>,
    pub changes: Vec<String>,
    /// Equal-weight mean of the evaluations on each side, in their original units.
    pub left_mean: Option<f64>,
    pub right_mean: Option<f64>,
    /// Treatment minus reference, in delta_unit (percentage points for rates).
    pub delta: Option<f64>,
    pub delta_unit: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct ComparisonCounts {
    pub comparisons: usize,
    pub evaluations: usize,
    pub runs: usize,
}

impl ComparisonCounts {
    pub fn for_db(db: &Db) -> Self {
        // Index only referenced evaluations in one pass. Counting must remain
        // cheap for the saved comparison list rendered on every frame.
        let mut refs: BTreeMap<&Id, Option<&Id>> = db
            .comparisons
            .values()
            .flat_map(Comparison::eval_ids)
            .map(|id| (id, None))
            .collect();
        let mut ambiguous = BTreeSet::new();
        for run in db.runs.values() {
            for ev in &run.evals {
                if let Some(slot) = refs.get_mut(&ev.eval_id) {
                    if slot.replace(&run.id).is_some() {
                        ambiguous.insert(&ev.eval_id);
                    }
                }
            }
        }
        refs.retain(|id, value| value.is_some() && !ambiguous.contains(id));
        let runs: BTreeSet<_> = refs.values().flatten().collect();
        Self {
            comparisons: db.comparisons.len(),
            evaluations: refs.len(),
            runs: runs.len(),
        }
    }
}

impl Comparison {
    pub fn eval_ids(&self) -> impl Iterator<Item = &Id> {
        self.left.iter().chain(&self.right)
    }

    /// An experiment must use *all* the evaluated runs. A plan or a common
    /// version alone does not make an experiment an owner of these results.
    pub fn experiment_ids(&self, db: &Db) -> Vec<Id> {
        if self.left.is_empty() || self.right.is_empty() {
            return Vec::new();
        }
        let mut owners: BTreeSet<&Id> = BTreeSet::new();
        for (index, id) in self.eval_ids().enumerate() {
            let Some((run, _)) = db.find_eval(id) else {
                return Vec::new();
            };
            if index == 0 {
                owners.extend(db.links.sources(&run.id, Role::Uses).filter(|exp| {
                    db.experiments.contains_key(*exp)
                        && self.experiment_id.as_ref().is_none_or(|id| id == *exp)
                }));
            } else {
                owners.retain(|exp| db.links.find(exp, Role::Uses, &run.id).is_some());
            }
            if owners.is_empty() {
                break;
            }
        }
        owners.into_iter().cloned().collect()
    }

    fn check_experiment(&self, db: &Db) -> Result<(), String> {
        if let Some(id) = &self.experiment_id {
            if !db.experiments.contains_key(id) {
                return Err("比较所属的实验不存在".into());
            }
            if self.experiment_ids(db).is_empty() {
                return Err("所属实验须实际关联两组评测的全部运行".into());
            }
        }
        Ok(())
    }

    /// Incomparable groups can still be recorded. Invalid references and corrupt
    /// selection metadata, on the other hand, must not be saved.
    pub fn validate(&self, db: &Db) -> Result<(), String> {
        if db.comparisons.get(&self.id).is_some_and(|old| old != self) {
            return Err("请复制为新比较，保留原来的参照与证据".into());
        }
        if self.title.trim().is_empty() {
            return Err("请填写这次比较想回答的问题".into());
        }
        if self.left.is_empty() || self.right.is_empty() {
            return Err("参照和比较对象各需至少一条评测".into());
        }
        if !matches!(self.direction.as_str(), "" | "higher" | "lower") {
            return Err("改善方向应为 higher、lower 或留空".into());
        }
        let mut seen = BTreeSet::new();
        for id in self.eval_ids() {
            if !seen.insert(id) {
                return Err(format!("评测 {id} 已被选过，请勿重复计入"));
            }
            let (_, ev) = db
                .find_eval(id)
                .ok_or_else(|| format!("无法唯一定位评测 {id}"))?;
            if !ev.value.is_finite() {
                return Err(format!("评测 {id} 数值无效"));
            }
            if self
                .overlap_count
                .is_some_and(|n| ev.sample_count > 0 && n > ev.sample_count)
            {
                return Err(format!("交集数量超过了 {id} 的样本数"));
            }
        }
        self.check_experiment(db)
    }

    pub fn analyze(&self, db: &Db) -> ComparisonAnalysis {
        let mut result = ComparisonAnalysis {
            delta_unit: match self.unit.as_str() {
                "fraction" | "percent" => "个百分点".to_owned(),
                _ => self.unit.clone(),
            },
            ..Default::default()
        };
        let mut issues = BTreeSet::new();
        let mut changes = BTreeSet::new();
        let mut runs = BTreeSet::new();
        let mut unique_evals = BTreeSet::new();
        let mut reference = None;
        let mut means = [None, None];

        if let Err(message) = self.check_experiment(db) {
            issues.insert(message);
        }
        if self.coverage.trim().is_empty() {
            issues.insert("尚未确认样本范围，样本数量相同也可能对应不同样本".to_owned());
        }
        if !self.other_changes.trim().is_empty() {
            changes.insert(self.other_changes.clone());
        }
        for (side, ids) in [&self.left, &self.right].into_iter().enumerate() {
            let mut side_runs = BTreeSet::new();
            let mut values = Vec::new();
            if ids.is_empty() {
                issues.insert("参照和比较对象各需至少一条评测".to_owned());
            }
            for id in ids {
                if !unique_evals.insert(id) {
                    issues.insert(format!("同一评测被重复选择 · {id}"));
                    continue;
                }
                let Some((run, ev)) = db.find_eval(id) else {
                    issues.insert(format!("无法唯一定位评测 {id}"));
                    continue;
                };
                if !side_runs.insert(&run.id) {
                    issues.insert(format!(
                        "同一侧重复引用运行 {}，每次运行请选择一条评测",
                        run.id
                    ));
                }
                if !runs.insert(run.id.clone()) {
                    changes.insert(format!("多条评测共用运行 {}，不能作为独立重复", run.id));
                }
                if !ev.value.is_finite()
                    || (self.unit == "fraction" && !(0.0..=1.0).contains(&ev.value))
                    || (self.unit == "percent" && !(0.0..=100.0).contains(&ev.value))
                {
                    issues.insert(format!("数值与所选单位不符 · {id}"));
                }
                let (base_run, base_ev) = *reference.get_or_insert((run, ev));
                check_scope(base_ev, ev, &mut issues);
                if self
                    .overlap_count
                    .is_some_and(|n| n != ev.sample_count || n == 0)
                {
                    issues
                        .insert("样本仅部分重叠或没有交集，需另选相同交集上重算的评测".to_owned());
                }
                if run.id != base_run.id {
                    changed_factors(db, base_run, run, &mut changes);
                }
                values.push(ev.value);
            }
            if !values.is_empty() && values.len() == ids.len() {
                let mean: f64 = values.iter().map(|v| v / values.len() as f64).sum();
                if mean.is_finite() {
                    means[side] = Some(mean);
                }
            }
        }
        result.run_ids = runs.into_iter().collect();
        result.changes = changes.into_iter().collect();
        if issues.is_empty() {
            if let [Some(left), Some(right)] = means {
                let difference = (right - left) * if self.unit == "fraction" { 100.0 } else { 1.0 };
                if difference.is_finite() {
                    result.repeats = [
                        crate::research::repeats(db, &self.left),
                        crate::research::repeats(db, &self.right),
                    ];
                    result.left_mean = Some(left);
                    result.right_mean = Some(right);
                    result.delta = Some(difference);
                } else {
                    issues.insert("差值超出可显示范围".to_owned());
                }
            } else {
                issues.insert("汇总值超出可显示范围".to_owned());
            }
        }
        result.issues = issues.into_iter().collect();
        result
    }
}

fn check_scope(base: &EvalRecord, ev: &EvalRecord, issues: &mut BTreeSet<String>) {
    for (name, a, b) in [
        ("数据集", &base.dataset_id, &ev.dataset_id),
        ("数据版本", &base.dataset_version, &ev.dataset_version),
        ("切片", &base.slice_id, &ev.slice_id),
        ("指标", &base.metric, &ev.metric),
        ("计分口径", &base.protocol, &ev.protocol),
        (
            "评测脚本版本",
            &base.eval_script_version,
            &ev.eval_script_version,
        ),
    ] {
        if a.trim().is_empty() || b.trim().is_empty() {
            issues.insert(format!("{name}未记录"));
        } else if a != b {
            issues.insert(format!("{name}不一致（{a} / {b}）"));
        }
    }
    if ev.slice_version == 0 {
        issues.insert("切片版本未记录".to_owned());
    } else if base.slice_version != ev.slice_version {
        issues.insert(format!(
            "切片版本不一致（{} / {}）",
            base.slice_version, ev.slice_version
        ));
    }
    if ev.sample_count == 0 {
        issues.insert("样本数未知或没有适用样本".to_owned());
    } else if base.sample_count != ev.sample_count {
        issues.insert("样本覆盖数量不一致".to_owned());
    }
}

pub fn latest_context<'a>(db: &'a Db, run_id: &str) -> Option<&'a RunContext> {
    db.run_contexts
        .values()
        .filter(|c| c.run_id == run_id)
        .max_by_key(|c| (c.created_at, &c.id))
}

pub fn context_fields(context: &RunContext) -> [(&'static str, &str); 5] {
    [
        ("训练数据", context.training.trim()),
        ("推理数据", context.inference.trim()),
        ("预处理", context.preprocessing.trim()),
        ("权重", context.weights.trim()),
        ("运行环境", context.environment.trim()),
    ]
}

fn changed_factors(db: &Db, a: &Run, b: &Run, changed: &mut BTreeSet<String>) {
    match (latest_context(db, &a.id), latest_context(db, &b.id)) {
        (Some(left), Some(right)) => {
            if left.conditions.datasets != right.conditions.datasets {
                changed.insert("训练或推理所用数据、版本或划分不同".into());
            }
            for ((label, x), (_, y)) in context_fields(left).into_iter().zip(context_fields(right))
            {
                if x != y {
                    changed.insert(if x.is_empty() || y.is_empty() {
                        format!("{label} · 一侧未记录")
                    } else {
                        format!("{label} · {x} / {y}")
                    });
                }
            }
        }
        (None, Some(_)) | (Some(_), None) => {
            changed.insert("部分运行缺少条件记录".into());
        }
        (None, None) => {}
    }
    let known = |r: &Run| r.params.get("seed_recorded").and_then(|v| v.as_bool()) != Some(false);
    if known(a) != known(b) {
        changed.insert("随机种子 · 一侧未记录".into());
    } else if known(a) && a.seed != b.seed {
        changed.insert("随机种子".into());
    }
    if a.artifacts != b.artifacts {
        changed.insert("权重或运行产物".into());
    }
    if a.rerun_scope != b.rerun_scope {
        changed.insert("重跑范围".into());
    }
    fn params(
        a: &serde_json::Value,
        b: &serde_json::Value,
        label: &str,
        changed: &mut BTreeSet<String>,
    ) {
        if let (Some(a), Some(b)) = (a.as_object(), b.as_object()) {
            for key in a.keys().chain(b.keys()) {
                if label == "运行参数" && matches!(key.as_str(), "record_title" | "seed_recorded") {
                    continue;
                }
                if a.get(key) != b.get(key) {
                    changed.insert(format!("{label} · {key}"));
                }
            }
        } else if a != b {
            changed.insert(label.to_owned());
        }
    }
    params(&a.params, &b.params, "运行参数", changed);
    if let (Some(a), Some(b)) = (
        db.versions.get(&a.version_id),
        db.versions.get(&b.version_id),
    ) {
        if a.baseline_id != b.baseline_id {
            changed.insert("基线".into());
        }
        if a.commit != b.commit || a.diff_hash != b.diff_hash {
            changed.insert("代码版本或未提交改动".into());
        }
        if a.snapshot_id != b.snapshot_id {
            changed.insert("结构快照".into());
        }
        params(&a.params, &b.params, "版本参数", changed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, Store};

    fn rain_runs() -> Db {
        let mut db = Db::default();
        for (i, value) in [0.60, 0.68, 0.62, 0.69].into_iter().enumerate() {
            let run: Run = serde_json::from_value(serde_json::json!({
                "id": format!("run_{i}"),
                "version_id": format!("mv_{i}"),
                "started_at": 1,
                "seed": 42,
                "params": {"anchor": i%2, "derain": i/2},
                "evals": [{
                    "eval_id": format!("eval_{i}"), "dataset_id": "ds_rain",
                    "dataset_version":"v2", "slice_id":"sl_far",
                    "slice_version":1, "metric":"recall", "protocol":"IoU=0.5",
                    "eval_script_version":"v1", "sample_count":1000, "value":value
                }]
            }))
            .unwrap();
            db.put(run);
        }
        db
    }

    fn pair(left: usize, right: usize) -> Comparison {
        Comparison {
            id: format!("cmp_{left}_{right}"),
            title: format!("V{right} 相对 V{left}"),
            left: vec![format!("eval_{left}")],
            right: vec![format!("eval_{right}")],
            coverage: "同一批 1000 个远处小目标".to_owned(),
            paired: Some(true),
            unit: "fraction".to_owned(),
            direction: "higher".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn experiment50_import_labels_do_not_describe_changed_training_parameters() {
        let mut db = rain_runs();
        let r = db.runs.get_mut("run_0").unwrap();
        r.params = serde_json::json!({"record_title":"测试", "seed_recorded":false});
        r.seed = 0;
        let result = pair(0,1).analyze(&db);
        assert!(result.changes.iter().any(|s| s == "随机种子 · 一侧未记录"));
        assert!(!result.changes.iter().any(|s| s.contains("record_title") || s.contains("seed_recorded")));
        db.runs.get_mut("run_0").unwrap().params["seed_recorded"] = serde_json::json!(true);
        assert!(pair(0,1).analyze(&db).changes.iter().any(|s| s == "随机种子"));
    }

    #[test]
    fn project_tree_resolves_shared_runs_and_preserves_explicit_experiment() {
        use crate::{Experiment, Link, RunRole};

        let mut db = rain_runs();
        for (seq, exp) in ["exp_b", "exp_a", "exp_partial"].iter().copied().enumerate() {
            let experiment: Experiment = serde_json::from_value(serde_json::json!({
                "id":exp, "seq":seq+1, "kind":"comparison", "title":exp, "updated_at":1
            })).unwrap();
            db.put(experiment);
            db.links.insert(Link::uses(exp, "run_0", RunRole::Control)).unwrap();
            if exp != "exp_partial" {
                db.links.insert(Link::uses(exp, "run_1", RunRole::Treatment)).unwrap();
            }
        }
        let legacy = serde_json::to_value(pair(0, 1)).unwrap();
        assert!(legacy.get("experiment_id").is_none());
        let mut c: Comparison = serde_json::from_value(legacy).unwrap();
        assert_eq!(c.experiment_ids(&db), ["exp_a", "exp_b"]);
        c.right.push("eval_2".into());
        assert!(c.experiment_ids(&db).is_empty());
        c.right = vec!["eval_missing".into()];
        assert!(c.experiment_ids(&db).is_empty());
        c.right.clear();
        assert!(c.experiment_ids(&db).is_empty());
        c.right.push("eval_1".into());
        for invalid in ["exp_missing", "exp_partial"] {
            c.experiment_id = Some(invalid.into());
            assert!(c.experiment_ids(&db).is_empty());
            assert!(c.validate(&db).is_err());
            assert!(c.analyze(&db).delta.is_none());
        }
        c.experiment_id = Some("exp_a".into());
        c.validate(&db).unwrap();
        assert_eq!(c.experiment_ids(&db), ["exp_a"]);
        db.put(c.clone());
        assert_eq!(crate::evidence::references(&db, "exp_a"), [c.id.as_str()]);
        assert!(crate::evidence::references(&db, "exp_b").is_empty());
        db.links.remove("exp_a", Role::Uses, "run_1");
        assert!(c.experiment_ids(&db).is_empty(), "不能自动改归其他实验");
        assert!(c.validate(&db).is_err());
    }

    #[test]
    fn four_contrasts_reuse_four_runs_and_keep_the_original_eval() {
        let dir = tmpdir("rain-contrasts");
        let (store, _) = Store::init_project(&dir, "雨天推演").unwrap();
        let mut db = rain_runs();
        for (l, r, pp) in [(0, 1, 8.), (0, 2, 2.), (2, 3, 7.), (1, 3, 1.)] {
            let c = pair(l, r);
            c.validate(&db).unwrap();
            let a = c.analyze(&db);
            assert!((a.delta.unwrap() - pp).abs() < 1e-9);
            assert_eq!(a.delta_unit, "个百分点");
            assert!(!a.changes.is_empty());
            db.put(c);
        }
        // Add a later evaluation from the same predictions.
        let run = db.runs.get_mut("run_0").unwrap();
        let mut ev = run.evals[0].clone();
        ev.eval_id = "eval_new".into();
        ev.slice_version = 2;
        ev.value = 0.95;
        run.evals.push(ev);
        store.save_all(&db).unwrap();
        let (reloaded, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(
            ComparisonCounts::for_db(&reloaded),
            ComparisonCounts {
                comparisons: 4,
                evaluations: 4,
                runs: 4
            }
        );
        let original = &reloaded.comparisons["cmp_0_1"];
        assert!((original.analyze(&reloaded).delta.unwrap() - 8.).abs() < 1e-9);
        let mixed = Comparison {
            left: vec!["eval_new".into()],
            ..original.clone()
        };
        assert!(mixed.validate(&reloaded).is_err(), "旧比较不能被改写");
        let analysis = mixed.analyze(&reloaded);
        assert!(analysis.delta.is_none());
        assert!(analysis.issues.iter().any(|s| s.contains("切片版本不一致")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn same_counts_are_insufficient_and_partial_coverage_never_scales_the_mean() {
        let mut db = rain_runs();
        let mut c = pair(0, 1);
        c.coverage.clear();
        assert!(c.analyze(&db).delta.is_none());
        c.coverage = "范围已知".into();
        c.overlap_count = Some(750);
        assert!(c.analyze(&db).delta.is_none());
        c.overlap_count = Some(1200);
        assert!(c.validate(&db).is_err());
        c.overlap_count = None;
        let ev = &mut db.runs.get_mut("run_1").unwrap().evals[0];
        ev.dataset_version = "v3".into();
        ev.protocol.clear();
        ev.eval_script_version = "v2".into();
        ev.sample_count = 800;
        let result = c.analyze(&db);
        assert!(result.delta.is_none());
        for field in ["数据版本", "计分口径", "脚本版本", "样本覆盖"] {
            assert!(result.issues.iter().any(|s| s.contains(field)), "{field}");
        }
    }

    #[test]
    fn context_differences_use_the_latest_record_without_claiming_a_cause() {
        let mut db = rain_runs();
        for (i, run_id, weight) in [(1, "run_0", "old"), (2, "run_0", "w1"), (3, "run_1", "w2")] {
            db.put(RunContext {
                id: format!("ctx_{i}"),
                run_id: run_id.into(),
                weights: weight.into(),
                created_at: i,
                ..Default::default()
            });
        }
        let analysis = pair(0, 1).analyze(&db);
        assert!(analysis.delta.is_some());
        assert!(analysis.changes.iter().any(|s| s.contains("w1 / w2")));
        assert!(!analysis.changes.iter().any(|s| s.contains("old")));
    }

    #[test]
    fn group_comparison_rejects_duplicate_weight_and_ambiguous_evidence() {
        let mut db = rain_runs();
        let mut c = pair(0, 1);
        c.left.push("eval_2".into());
        c.right.push("eval_3".into());
        assert!((c.analyze(&db).delta.unwrap() - 7.5).abs() < 1e-9);
        c.right.push("eval_1".into());
        assert!(c.validate(&db).is_err());
        assert!(c.analyze(&db).delta.is_none());
        c.right.pop();
        let run = db.runs.get_mut("run_0").unwrap();
        let mut second = run.evals[0].clone();
        second.eval_id = "eval_again".into();
        run.evals.push(second);
        c.left.push("eval_again".into());
        let a = c.analyze(&db);
        assert!(a.delta.is_none());
        assert_eq!(a.run_ids.len(), 4);
        c.left.pop();
        db.runs.get_mut("run_0").unwrap().evals[1].eval_id = "eval_2".into();
        assert!(c.validate(&db).is_err());
        assert!(c.analyze(&db).delta.is_none());
    }
}
