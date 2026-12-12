//! Read-only projection for older imports which stored script evidence as a
//! baseline solely to retain its component snapshot and source locations.
use rc_core::{Db, ModelVersion, Role};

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
            || db.links.targets(experiment, Role::Addresses).any(|question| {
                db.questions.contains_key(question)
                    && db.links.find(question, Role::Concerns, id).is_some()
            })
    })
}

pub(crate) fn is_tool(db: &Db, version_id: &str) -> bool {
    db.versions.get(version_id).is_some_and(|v| {
        script_snapshot(db, v) && db.experiments.keys().any(|id| belongs_to(db, v, id))
    })
}

pub(crate) fn is_tool_model(db: &Db, model_id: &str) -> bool {
    db.baselines.get(model_id)
        .and_then(|model| model.root_version_id.as_ref())
        .is_some_and(|id| is_tool(db, id)
            && db.versions[id].baseline_id.as_deref() == Some(model_id))
}

pub(crate) fn for_experiment<'a>(db: &'a Db, experiment_id: &str) -> Vec<&'a ModelVersion> {
    if !db.experiments.contains_key(experiment_id) {
        return vec![];
    }
    db.versions.values()
        .filter(|v| script_snapshot(db, v) && belongs_to(db, v, experiment_id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Link, Store};

    #[test]
    fn tool48_classifies_only_linked_script_evidence_without_model_participation() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path(), "工具归属").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut model = db.baselines["bl_dense"].clone();
        model.id = "bl_fixture".into();
        model.root_version_id = Some("mv_fixture".into());
        let mut snapshot = db.snapshot_of_version("mv_a0").unwrap().clone();
        snapshot.id = "snap_fixture".into();
        snapshot.baseline_id = model.id.clone();
        snapshot.components.truncate(1);
        snapshot.components[0].lineage_id = "lin_fixture".into();
        let mut version = db.versions["mv_a0"].clone();
        version.id = "mv_fixture".into();
        version.baseline_id = Some(model.id.clone());
        version.snapshot_id = Some(snapshot.id.clone());
        version.label = Some("评测脚本".into());
        db.put(model);
        db.put(snapshot);
        db.put(version);
        let mut exp = db.experiments.values().next().unwrap().clone();
        exp.id = "exp_fixture".into();
        db.put(exp);
        let question = db.questions.keys().next().unwrap().clone();
        db.links.insert(Link::new("exp_fixture", Role::Addresses, &question)).unwrap();
        db.links.insert(Link::new(&question, Role::Concerns, "lin_fixture")).unwrap();
        assert!(!is_tool(&db, "mv_fixture")); // A name alone has no meaning.
        db.versions.get_mut("mv_fixture").unwrap().params =
            serde_json::json!({"scope": "评测脚本的本地证据快照"});
        assert!(is_tool_model(&db, "bl_fixture"));
        assert_eq!(for_experiment(&db, "exp_fixture").len(), 1);
        db.links.remove(&question, Role::Concerns, "lin_fixture");
        assert!(!is_tool(&db, "mv_fixture")); // Keep unassigned data accessible.
        db.links.insert(Link::new("exp_fixture", Role::Investigates, "lin_fixture")).unwrap();
        assert!(is_tool(&db, "mv_fixture"));
        db.links.insert(Link::new("exp_fixture", Role::Plans, "mv_fixture")).unwrap();
        assert!(!is_tool_model(&db, "bl_fixture"));
        db.links.remove("exp_fixture", Role::Plans, "mv_fixture");
        db.runs.get_mut("run_a0").unwrap().version_id = "mv_fixture".into();
        assert!(for_experiment(&db, "exp_fixture").is_empty());
    }
}
