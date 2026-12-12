//! Shared labels for the project tree, experiment editor and result views.
use rc_core::{Comparison, Db, Id, Run};

pub fn owners(db: &Db, c: &Comparison) -> Vec<Id> {
    c.experiment_ids(db)
}

pub fn experiment_name(db: &Db, id: &str) -> String {
    let Some(e) = db.experiments.get(id) else {
        return "实验记录缺失".into();
    };
    let title = e.title.trim();
    if title.is_empty() {
        return format!("未命名实验 · {}", e.seq);
    }
    if db
        .experiments
        .values()
        .any(|other| other.id != e.id && other.title.trim() == title)
    {
        format!("{} · 实验 {}", title, e.seq)
    } else {
        title.into()
    }
}

pub(super) fn role_name(role: rc_core::RunRole) -> &'static str {
    match role {
        rc_core::RunRole::Control => "用作对照",
        rc_core::RunRole::Treatment => "本次测试",
        rc_core::RunRole::Reference => "仅供参考",
    }
}

pub fn version_name(db: &Db, id: &str) -> String {
    super::tree_names::version_title(db, id)
}

pub(super) fn record_title(run: &Run) -> Option<&str> {
    run.params.get("record_title")?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// An imported run title describes the measurement, not the model under test.
pub(super) fn run_label(db: &Db, run: &Run) -> String {
    let version = version_name(db, &run.version_id);
    match record_title(run) {
        Some(title) if title != version => format!("{version} · {title}"),
        _ => version,
    }
}

pub(super) fn seed_label(run: &Run) -> String {
    if run.params.get("seed_recorded").and_then(|v| v.as_bool()) == Some(false) {
        "种子未记录".into()
    } else {
        format!("种子 {}", run.seed)
    }
}

pub(super) fn run_summary(db: &Db, run: &Run) -> String {
    let name = run_label(db, run);
    if run.started_at > 0 || record_title(run).is_none() {
        format!("{name} · {}", rc_core::format_timestamp_ms(run.started_at))
    } else {
        name
    }
}

use super::JumpTarget;
use rc_core::Role;
use std::collections::{BTreeMap, BTreeSet};

/// A lineage is one component even if several versions share the same snapshot.
/// Prefer an actual version in this experiment, then its plans, then recent versions.
pub fn components(db: &Db, eid: &str) -> Vec<(Id, String, JumpTarget)> {
    let actual = db
        .links
        .runs_of(eid)
        .filter_map(|(rid, _)| db.runs.get(rid))
        .map(|r| &r.version_id)
        .collect::<BTreeSet<_>>();
    let planned = db.links.targets(eid, Role::Plans).collect::<BTreeSet<_>>();
    let mut versions = db.versions.values().collect::<Vec<_>>();
    let rank = |id: &Id| {
        if actual.contains(id) {
            0
        } else if planned.contains(id) {
            1
        } else {
            2
        }
    };
    versions.sort_by_key(|v| (rank(&v.id), std::cmp::Reverse(v.created_at), &v.id));
    let mut occurrences = BTreeMap::new();
    let mut rows = vec![];
    for v in versions {
        let Some(bid) = &v.baseline_id else { continue };
        let Some(snapshot) = db.snapshot_of_version(&v.id) else {
            continue;
        };
        let name = version_name(db, &v.id);
        for c in &snapshot.components {
            let id = &c.lineage_id;
            let count = occurrences.entry(id).or_insert(0);
            *count += 1;
            if *count > 1 {
                continue;
            }
            rows.push((
                id.clone(),
                format!("{} · {name}", c.title),
                JumpTarget::BaselineComponent {
                    baseline_id: bid.clone(),
                    version_id: v.id.clone(),
                    lineage_id: Some(id.clone()),
                },
            ));
        }
    }
    for (id, name, _) in &mut rows {
        if let Some(n) = occurrences.get(id).filter(|n| **n > 1) {
            name.push_str(&format!(" 等 {n} 个版本"));
        }
    }
    rows
}

/// The canvas itself is the experiment picker. Opening it never changes the source page.
pub(super) fn compare_button(ui:&mut egui::Ui,db:&Db,current:Option<&str>)->Option<JumpTarget>{
    if db.experiments.len()<2 {return None;}
    ui.button("比较实验").on_hover_text("在画布上选择实验，并排查看实测结果").clicked()
        .then(||JumpTarget::CompareExperiments(current.into_iter().map(str::to_owned).collect()))
}
