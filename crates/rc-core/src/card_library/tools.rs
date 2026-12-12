//! Read-only projection for older imports which stored script evidence as a
//! baseline solely to retain its component snapshot and source locations.
use crate::{Db, ModelVersion, Role};

fn script_snapshot(db: &Db, v: &ModelVersion) -> bool {
    // Only a declared script snapshot is eligible. Names and code paths are
    // user-editable and real models often reference evaluation scripts too.
    if v.params.get("scope").and_then(|s| s.as_str()) != Some("评测脚本的本地证据快照")
        || v.parent_id.is_some()
    {
        return false;
    }
    let Some(model) = v.baseline_id.as_ref().and_then(|id| db.baselines.get(id)) else {
        return false;
    };
    model.root_version_id.as_ref() == Some(&v.id)
        && !db.versions.values().any(|other| {
            (other.id != v.id && other.baseline_id == v.baseline_id)
                || other.parent_id.as_ref() == Some(&v.id)
        })
        && !db.runs.values().any(|run| run.version_id == v.id)
        && db.links.sources(&v.id, Role::Plans).next().is_none()
}

fn belongs_to(db: &Db, v: &ModelVersion, experiment: &str) -> bool {
    let Some(snapshot) = db.snapshot_of_version(&v.id) else {
        return false;
    };
    snapshot.components.iter().any(|component| {
        let id = &component.lineage_id;
        db.links.find(experiment, Role::Investigates, id).is_some()
            || db
                .links
                .targets(experiment, Role::Addresses)
                .any(|question| {
                    db.questions.contains_key(question)
                        && db.links.find(question, Role::Concerns, id).is_some()
                })
    })
}

pub fn is_tool(db: &Db, version_id: &str) -> bool {
    db.versions.get(version_id).is_some_and(|v| {
        script_snapshot(db, v) && db.experiments.keys().any(|id| belongs_to(db, v, id))
    })
}

pub fn is_tool_model(db: &Db, model_id: &str) -> bool {
    db.baselines
        .get(model_id)
        .and_then(|model| model.root_version_id.as_ref())
        .is_some_and(|id| {
            is_tool(db, id) && db.versions[id].baseline_id.as_deref() == Some(model_id)
        })
}

pub fn for_experiment<'a>(db: &'a Db, experiment_id: &str) -> Vec<&'a ModelVersion> {
    if !db.experiments.contains_key(experiment_id) {
        return vec![];
    }
    db.versions
        .values()
        .filter(|v| script_snapshot(db, v) && belongs_to(db, v, experiment_id))
        .collect()
}
