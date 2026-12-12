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

pub(super) use rc_core::card_library::relations::role_name;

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

/// Picker choices. Existing links are queried separately by the project tree.
pub fn components(db: &Db, eid: &str) -> Vec<(Id, String, JumpTarget)> {
    rc_core::card_library::tree::component_choices(db, eid)
        .into_iter()
        .filter_map(|c| {
            let v = c.owners.first()?;
            let mut name = format!("{} · {}", c.title, version_name(db, &v.id));
            if c.owners.len() > 1 {
                name.push_str(&format!(" 等 {} 个版本", c.owners.len()));
            }
            Some((
                c.lineage.clone(),
                name,
                JumpTarget::BaselineComponent {
                    baseline_id: v.baseline_id.clone()?,
                    version_id: v.id.clone(),
                    lineage_id: Some(c.lineage.clone()),
                },
            ))
        })
        .collect()
}

/// The canvas itself is the experiment picker. Opening it never changes the source page.
pub(super) fn compare_button(ui:&mut egui::Ui,db:&Db,current:Option<&str>)->Option<JumpTarget>{
    if db.experiments.len()<2 {return None;}
    ui.button("比较实验").on_hover_text("在画布上选择实验，并排查看实测结果").clicked()
        .then(||JumpTarget::CompareExperiments(current.into_iter().map(str::to_owned).collect()))
}
