//! 跨实验展示仅汇总有可比性证据的原始评测，不平均各次比较的差值。
use crate::views::comparisons::metric_label;
use rc_core::{Comparison, Db, EvalRecord, Id, Run};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Group {
    pub(super) key: String,
    pub(super) label: String,
    pub(super) detail: String,
    pub(super) metric: String,
    pub(super) slice: String,
    pub(super) dataset: String,
    pub(super) sample_label: String,
    pub(super) unit: String,
    pub(super) direction: String,
    pub(super) rows: Vec<Row>,
    pub(super) comparison_ids: Vec<Id>,
    pub(super) experiment_ids: Vec<Id>,
}

pub(super) struct Row {
    pub(super) version_id: Id,
    pub(super) mean: f64,
    pub(super) run_count: usize,
    pub(super) rank: Option<usize>,
    pub(super) tied: bool,
    pub(super) eval_ids: Vec<Id>,
    pub(super) comparison_ids: Vec<Id>,
    pub(super) experiment_ids: Vec<Id>,
}

// Group by stable recorded data, never by the editable display names of cards.
#[derive(Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
struct Scope<'a> {
    metric: &'a str,
    dataset_id: &'a str,
    dataset_version: &'a str,
    slice_id: &'a str,
    slice_version: u32,
    protocol: &'a str,
    script: &'a str,
    unit: &'a str,
    direction: &'a str,
    coverage: &'a str,
    sample_count: u32,
    paired: Option<bool>,
}

#[derive(Default)]
struct Measurements<'a> {
    // Several comparisons can cite a single evaluation. Several evaluations can
    // in turn come from a single run. Neither increases independent run count.
    runs: BTreeMap<&'a Id, BTreeMap<&'a Id, f64>>,
    comparisons: BTreeSet<&'a Id>,
    experiments: BTreeSet<Id>,
}

type Versions<'a> = BTreeMap<&'a Id, Measurements<'a>>;

pub(super) fn analyze(db: &Db) -> (Vec<Group>, Vec<(Id, String)>) {
    analyze_for(db, None)
}

pub(super) fn analyze_for(
    db: &Db,
    filter: Option<&BTreeSet<Id>>,
) -> (Vec<Group>, Vec<(Id, String)>) {
    let mut scopes = BTreeMap::<Scope<'_>, Versions<'_>>::new();
    let mut excluded = Vec::new();
    for cmp in db.comparisons.values() {
        if let Some(ids) = filter {
            if !cmp.experiment_ids(db).iter().any(|id| ids.contains(id)) {
                continue;
            }
        }
        let (scope, points) = match records(db, cmp) {
            Ok(results) => results,
            Err(reason) => {
                excluded.push((cmp.id.clone(), reason));
                continue;
            }
        };
        let owners = cmp.experiment_ids(db);
        let versions = scopes.entry(scope).or_default();
        for (run, ev) in points {
            let data = versions.entry(&run.version_id).or_default();
            data.runs
                .entry(&run.id)
                .or_default()
                .insert(&ev.eval_id, ev.value);
            data.comparisons.insert(&cmp.id);
            data.experiments.extend(owners.iter().cloned());
        }
    }
    let mut groups: Vec<_> = scopes
        .into_iter()
        .map(|(scope, versions)| group(db, scope, versions))
        .collect();
    // Different protocols must remain separately selectable even when their
    // natural captions match. Full provenance is available under 统计口径.
    let mut labels = BTreeMap::<String, Vec<usize>>::new();
    for (idx, g) in groups.iter().enumerate() {
        labels.entry(g.label.clone()).or_default().push(idx);
    }
    for indexes in labels.values().filter(|ids| ids.len() > 1) {
        for (i, &idx) in indexes.iter().enumerate() {
            groups[idx].label.push_str(&format!(" · 口径 {}", i + 1));
        }
    }
    (groups, excluded)
}

fn records<'a>(
    db: &'a Db,
    cmp: &'a Comparison,
) -> Result<(Scope<'a>, Vec<(&'a Run, &'a EvalRecord)>), String> {
    cmp.validate(db)?;
    let analysis = cmp.analyze(db);
    if !analysis.issues.is_empty() {
        return Err(analysis.issues.join("、"));
    }
    if analysis.delta.is_none() {
        return Err("评测结果无法比较".into());
    }
    // Validate the whole comparison before publishing either side to the group.
    let mut points = Vec::new();
    for id in cmp.eval_ids() {
        let (run, ev) = db
            .find_eval(id)
            .ok_or_else(|| format!("无法定位评测 {id}"))?;
        if !db.versions.contains_key(&run.version_id) {
            return Err(format!("评测 {id} 缺少对应的模型版本"));
        }
        if !run.finished {
            return Err(format!("评测 {id} 所属运行尚未结束"));
        }
        points.push((run, ev));
    }
    // A within-version intervention still has its own comparison. Pooling both
    // sides as repetitions of that version would erase the intervention.
    let (first_run, first) = *points.first().ok_or("未找到可用评测")?;
    if points.iter().all(|(r, _)| r.version_id == first_run.version_id)
        && points.iter().any(|(r, _)| r.params.get("推理模式") != first_run.params.get("推理模式"))
    {
        return Err("同一版本的不同推理模式只在实验内对比，不合并计入版本排名。".into());
    }
    if !db.datasets.contains_key(&first.dataset_id) {
        return Err("评测引用的数据集不存在".into());
    }
    let slice = db
        .slices
        .get(&first.slice_id)
        .ok_or("评测引用的切片不存在")?;
    if slice.dataset_id != first.dataset_id {
        return Err("切片所属数据集与评测记录不一致".into());
    }
    // analyze() has already checked every evaluation for a common scope,
    // including complete sample overlap whenever overlap_count was supplied.
    let scope = Scope {
        metric: &first.metric,
        dataset_id: &first.dataset_id,
        dataset_version: &first.dataset_version,
        slice_id: &first.slice_id,
        slice_version: first.slice_version,
        protocol: &first.protocol,
        script: &first.eval_script_version,
        unit: &cmp.unit,
        direction: &cmp.direction,
        coverage: cmp.coverage.trim(),
        sample_count: first.sample_count,
        paired: cmp.paired,
    };
    Ok((scope, points))
}

fn mean(values: impl ExactSizeIterator<Item = f64>) -> f64 {
    let n = values.len() as f64;
    values.map(|value| value / n).sum()
}

// Equivalent means can differ by a few floating-point steps after averaging.
// Do not use screen rounding as an equivalence or significance threshold.
fn same_mean(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 8.0 * f64::EPSILON * a.abs().max(b.abs())
}

fn group(db: &Db, scope: Scope<'_>, versions: Versions<'_>) -> Group {
    let mut rows = versions
        .into_iter()
        .map(|(version_id, data)| {
            let run_means = data
                .runs
                .values()
                .map(|evals| mean(evals.values().copied()));
            Row {
                version_id: version_id.clone(),
                mean: mean(run_means),
                run_count: data.runs.len(),
                rank: None,
                tied: false,
                eval_ids: data
                    .runs
                    .values()
                    .flat_map(|evals| evals.keys().copied().cloned())
                    .collect(),
                comparison_ids: data.comparisons.into_iter().cloned().collect(),
                experiment_ids: data.experiments.into_iter().collect(),
            }
        })
        .collect::<Vec<_>>();
    let comparison_ids = rows
        .iter()
        .flat_map(|r| &r.comparison_ids)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let experiment_ids = rows
        .iter()
        .flat_map(|r| &r.experiment_ids)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if rows.len() > 1 && matches!(scope.direction, "lower" | "higher") {
        rows.sort_by(|a, b| {
            let order = a.mean.total_cmp(&b.mean);
            if scope.direction == "lower" {
                order
            } else {
                order.reverse()
            }
        });
        let mut start = 0;
        while start < rows.len() {
            let mut end = start + 1;
            while end < rows.len() && same_mean(rows[start].mean, rows[end].mean) {
                end += 1;
            }
            for row in &mut rows[start..end] {
                row.rank = Some(start + 1);
                row.tied = end - start > 1;
            }
            start = end;
        }
    }
    let data = &db.datasets[scope.dataset_id];
    let slice = &db.slices[scope.slice_id];
    let dataset = data.name.clone();
    let slice = if slice.version == scope.slice_version {
        slice.name.clone()
    } else {
        format!("{}（历史版 {}）", slice.name, scope.slice_version)
    };
    let unit = match scope.unit {
        "percent" => "百分数",
        "fraction" => "小数比例",
        "" => "原始值",
        other => other,
    };
    let direction = match scope.direction {
        "higher" => "越高越好",
        "lower" => "越低越好",
        _ => "方向未指定",
    };
    let pairing = match scope.paired {
        Some(true) => "配对",
        Some(false) => "非配对",
        None => "配对情况未记录",
    };
    Group {
        key: serde_json::to_string(&scope).expect("scope contains only strings and scalars"),
        label: format!("{} · {slice} · {dataset}", metric_label(scope.metric)),
        detail: format!("数据版本 {} · 切片版本 {} · {} 个样本 · {} · {pairing} · {unit} · {direction} · 计分口径 {} · 脚本 {}",
            scope.dataset_version, scope.slice_version, scope.sample_count, scope.coverage, scope.protocol, scope.script),
        metric: scope.metric.into(),
        slice,
        dataset,
        sample_label: format!("{} · {} 个样本", data.name, scope.sample_count),
        unit: scope.unit.into(),
        direction: scope.direction.into(),
        rows,
        comparison_ids,
        experiment_ids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Db {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(temp.path(), "跨实验分析").unwrap();
        rc_core::workspace::create_demo(&space).unwrap().1
    }

    #[test]
    fn experiment50_within_version_switch_is_not_a_replication() {
        let mut db = project();
        let mut run = db.runs["run_a1"].clone();
        run.id = "run_off".into();
        run.params = serde_json::json!({"推理模式":"关闭"});
        run.evals[0].eval_id = "eval_off".into();
        run.evals[0].value = 0.1;
        db.put(run);
        let mut cmp = db.comparisons["cmp_budget"].clone();
        cmp.experiment_id = None;
        cmp.left = vec!["eval_off".into()];
        cmp.id = "cmp_inference".into();
        assert!(cmp.analyze(&db).delta.is_some());
        db.put(cmp);
        let (groups, excluded) = analyze(&db);
        assert!(excluded.iter().any(|(id,why)| id == "cmp_inference" && why.contains("推理模式")));
        let row = groups[0].rows.iter().find(|r| r.version_id == "mv_a1").unwrap();
        assert!((row.mean - 0.54).abs() < 1e-12);
    }

    #[test]
    fn home45_dataset_versions_stay_in_details_only() {
        let mut db = project();
        for run in db.runs.values_mut() {
            for ev in &mut run.evals {
                ev.dataset_version = "77e00cbc9dba".into();
            }
        }
        let (groups, _) = analyze(&db);
        assert!(!groups.is_empty());
        for group in groups {
            assert!(!group.label.contains("77e00cbc9dba"));
            assert!(group.detail.contains("77e00cbc9dba"));
        }
    }

    #[test]
    fn tree_focus_ranking_counts_each_run_once_across_experiments_and_evaluations() {
        let mut db = project();
        db.links
            .insert(rc_core::Link::uses(
                "exp_verify",
                "run_a1",
                rc_core::RunRole::Treatment,
            ))
            .unwrap();
        let mut cmp = db.comparisons["cmp_budget"].clone();
        cmp.id = "cmp_repeat".into();
        cmp.experiment_id = Some("exp_verify".into());
        db.put(cmp.clone());
        cmp.experiment_id = None;

        // One run has two distinct evaluations of the same scope (0.54, 0.42).
        // The other run has just one (0.12). Each run receives half the weight.
        let mut run = db.runs["run_a1"].clone();
        let mut ev = run.evals[0].clone();
        ev.eval_id = "eval_second".into();
        ev.value = 0.42;
        db.runs.get_mut("run_a1").unwrap().evals.push(ev);
        cmp.id = "cmp_second".into();
        cmp.right = vec!["eval_second".into()];
        db.put(cmp.clone());

        run.id = "run_repeat".into();
        run.evals[0].eval_id = "eval_repeat".into();
        run.evals[0].value = 0.12;
        db.put(run);
        cmp.id = "cmp_new_run".into();
        cmp.right = vec!["eval_repeat".into()];
        db.put(cmp);

        let (groups, excluded) = analyze(&db);
        assert!(excluded.is_empty());
        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group.comparison_ids.len(), 6);
        let row = group.rows.iter().find(|r| r.version_id == "mv_a1").unwrap();
        assert_eq!(row.run_count, 2);
        assert_eq!(row.eval_ids.len(), 3);
        assert_eq!(row.experiment_ids, ["exp_distinguish", "exp_verify"]);
        assert!((row.mean - 0.30).abs() < 1e-12);
        assert_eq!(row.rank, Some(4));
    }

    #[test]
    fn tree_focus_ranking_separates_scope_ties_and_excludes_incomplete_pairs() {
        assert!(same_mean(mean([0.1, 0.2].into_iter()), 0.15));
        assert!(!same_mean(0.1500001, 0.15));
        let mut db = project();
        db.runs.get_mut("run_a1").unwrap().evals[0].value = 0.51;
        db.comparisons.get_mut("cmp_budget").unwrap().direction = "lower".into();
        let mut cmp = db.comparisons["cmp_budget"].clone();
        cmp.id = "cmp_unknown".into();
        cmp.direction.clear();
        db.put(cmp.clone());
        cmp.id = "cmp_another_sample".into();
        cmp.coverage = "另一组 200 个样本".into();
        db.put(cmp.clone());
        cmp.id = "cmp_missing".into();
        cmp.right = vec!["eval_missing".into()];
        db.put(cmp);
        db.comparisons.get_mut("cmp_rerank").unwrap().overlap_count = Some(1);

        let (groups, excluded) = analyze(&db);
        assert_eq!(groups.len(), 4);
        assert_eq!(excluded.len(), 2);
        assert!(excluded.iter().all(|(_, reason)| !reason.is_empty()));
        let low = groups.iter().find(|g| g.direction == "lower").unwrap();
        assert!(low.rows.iter().all(|row| row.rank == Some(1) && row.tied));
        assert!(groups
            .iter()
            .filter(|g| g.direction.is_empty())
            .flat_map(|g| &g.rows)
            .all(|row| row.rank.is_none()));
        assert!(groups
            .iter()
            .flat_map(|g| &g.rows)
            .all(|row| row.version_id != "mv_a2_abl"));
    }
}
