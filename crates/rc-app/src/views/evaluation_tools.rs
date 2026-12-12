pub(crate) use rc_core::card_library::tools::{for_experiment, is_tool, is_tool_model};

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Link, Role, Store};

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
        db.links
            .insert(Link::new("exp_fixture", Role::Addresses, &question))
            .unwrap();
        db.links
            .insert(Link::new(&question, Role::Concerns, "lin_fixture"))
            .unwrap();
        assert!(!is_tool(&db, "mv_fixture")); // A name alone has no meaning.
        db.versions.get_mut("mv_fixture").unwrap().params =
            serde_json::json!({"scope": "评测脚本的本地证据快照"});
        assert!(is_tool_model(&db, "bl_fixture"));
        assert_eq!(for_experiment(&db, "exp_fixture").len(), 1);
        db.links.remove(&question, Role::Concerns, "lin_fixture");
        assert!(!is_tool(&db, "mv_fixture")); // Keep unassigned data accessible.
        db.links
            .insert(Link::new("exp_fixture", Role::Investigates, "lin_fixture"))
            .unwrap();
        assert!(is_tool(&db, "mv_fixture"));
        db.links
            .insert(Link::new("exp_fixture", Role::Plans, "mv_fixture"))
            .unwrap();
        assert!(!is_tool_model(&db, "bl_fixture"));
        db.links.remove("exp_fixture", Role::Plans, "mv_fixture");
        db.runs.get_mut("run_a0").unwrap().version_id = "mv_fixture".into();
        assert!(for_experiment(&db, "exp_fixture").is_empty());
    }
}
