use super::{edit::link_command, relations::*, CardLibrary};
use crate::{
    history::{Change, Command, History},
    testutil::tmpdir,
    workspace, Kind, Layer, Link, LinkError, LinkSet, Role, RunRole, Store,
};
use std::collections::BTreeSet;

// Use canonical IDs for each layer. This matrix checks endpoint types, not
// semantic constraints such as a slice revision or an observation's provenance.
#[test]
fn relation_matrix_and_round_trip() {
    let mut seen = BTreeSet::new();
    let (mut total, mut legal, mut writable) = (0, 0, 0);
    for layer in [Layer::Project, Layer::Space] {
        for role in Role::ALL {
            let endpoint = |kind: Kind, side: &str| {
                let id = format!("{}_{}", kind.prefix(), side);
                if layer == Layer::Project
                    || matches!(kind, Kind::Inbox | Kind::Paper)
                    || (role == Role::Refines && side == "a")
                {
                    id
                } else {
                    format!("proj_{side}/{id}")
                }
            };
            for from in Kind::ALL {
                for to in Kind::ALL {
                    total += 1;
                    let a = endpoint(from, "a");
                    let b = endpoint(to, "b");
                    let mut l = Link::new(&a, role, &b);
                    if role == Role::Uses {
                        l.run_role = Some(RunRole::Treatment);
                    }
                    let allowed = role.allowed_in(layer)
                        && role.from_kinds().contains(&from)
                        && role.to_kinds().contains(&to)
                        && (layer == Layer::Space
                            || !(from == Kind::Paper || matches!(to, Kind::Paper | Kind::Inbox)));
                    assert_eq!(l.check_shape(layer).is_ok(), allowed, "{layer:?} {l:?}");
                    let mut links = LinkSet::new();
                    if !allowed {
                        assert!(links.insert_checked(l, layer).is_err() && links.is_empty());
                        continue;
                    }
                    seen.insert(role);
                    legal += 1;
                    if role == Role::Predicts {
                        assert!(matches!(
                            links.insert_checked(l.clone(), layer),
                            Err(LinkError::LegacyPrediction)
                        ));
                        links.insert(l.clone()).unwrap(); // Simulate an older file.
                    } else {
                        assert!(links.insert_checked(l.clone(), layer).unwrap());
                        assert!(!links.insert_checked(l.clone(), layer).unwrap());
                        writable += 1;
                    }
                    let (mut restored, errors) = LinkSet::parse_jsonl(&links.to_jsonl());
                    assert!(errors.is_empty());
                    assert_eq!(links, restored);
                    assert_eq!(restored.targets(&a, role).next(), Some(&b));
                    assert_eq!(restored.sources(&b, role).next(), Some(&a));
                    assert_eq!(
                        restored.targets(&b, role).next().is_some(),
                        role.symmetric()
                    );
                    assert_eq!(restored.remove(&a, role, &b), Some(l));
                    assert!(restored.is_empty());
                }
            }
        }
    }
    assert_eq!(seen.len(), Role::ALL.len());
    eprintln!(
        "{total} type/layer cases, {legal} readable, {writable} writable shapes, {} rejected",
        total - legal
    );
}

#[test]
fn version_experiment_comparison_and_reverse_references() {
    let dir = tmpdir("card-library-scope");
    let (space, shared) = Store::init_space(&dir, "关系").unwrap();
    let (_, mut db) = workspace::create_demo(&space).unwrap();
    let g = CardLibrary::build_in(&db, &shared);
    for (a, b) in g.edges.keys() {
        assert!(
            g.neighbours[a].contains(b) && g.neighbours[b].contains(a),
            "{a} {b}"
        );
    }
    let e = "exp_distinguish";
    let v = "mv_a1";
    let focus = Focus::Version {
        id: v.into(),
        lineage: None,
    };
    let menu = Relations::for_menu(&db, &shared, &focus);
    assert_eq!(menu.experiment_ids(), [e]);
    assert_eq!(experiments(&db, v), [e]);
    assert_eq!(usage(&db, "mv_b0", e), Some(Usage::Planned));
    assert!(runs(&db, e, Some("mv_b0")).is_empty());
    assert!(membership(&db, v, "exp_verify").is_none());
    let cmp = ["cmp_budget".to_owned()];
    let all = Relations::result_menu(&db, &cmp, Some(e), None);
    assert!(all.runs.contains("run_a0") && all.runs.contains("run_a1"));
    let scoped = Relations::result_menu(&db, &cmp, Some(e), Some(v));
    assert_eq!(scoped.run_ids(), ["run_a1"]);
    assert!(scoped.evaluations.contains("eval_a1_v1"));
    assert!(!scoped.evaluations.contains("eval_a0_v1"));
    let stale = Relations::result_menu(&db, &["eval_a0_v1".into()], Some(e), Some(v));
    assert!(stale.experiments.is_empty() && stale.runs.is_empty() && stale.research.is_empty());
    let b = db.runs["run_b1"].version_id.clone();
    db.links
        .insert_checked(Link::uses(e, "run_b1", RunRole::Reference), Layer::Project)
        .unwrap();
    assert_eq!(usage(&db, &b, e), Some(Usage::Reference));
    assert_eq!(experiments(&db, &b).iter().filter(|id| *id == e).count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_and_invalid_edits_do_not_change_disk_or_undo() {
    let dir = tmpdir("card-library-edit");
    let (space, _) = Store::init_space(&dir, "关联写入").unwrap();
    let (store, mut db) = workspace::create_demo(&space).unwrap();
    let before = db.links.clone();
    let mut history = History::default();
    let plan = Link::new("exp_verify", Role::Plans, "mv_a1");
    let accepted = link_command(&db, plan.clone(), true).unwrap().unwrap();
    let stale = link_command(&db, plan.clone(), true).unwrap().unwrap();
    history.submit(&store, &mut db, accepted).unwrap();
    let saved = db.links.clone();
    assert_ne!(before, saved);
    assert!(history.submit(&store, &mut db, stale).is_err());
    // Bypass the editor to check that the persistence boundary also rejects bad input.
    for bad in [
        Link::new("exp_verify", Role::Plans, "mv_missing"),
        Link::new("exp_verify", Role::Plans, "run_a1"),
    ] {
        let mut after = saved.clone();
        after.insert(bad).unwrap();
        let cmd = Command::new(
            &db,
            "无效关联",
            vec![Change::Links {
                before: saved.clone(),
                after,
            }],
        );
        assert!(history.submit(&store, &mut db, cmd).is_err());
    }
    assert_eq!(db.links, saved);
    assert_eq!(store.load().unwrap().0.links.to_jsonl(), saved.to_jsonl());
    history.step(false, &store, &mut db).unwrap();
    assert_eq!(db.links, before);
    history.step(true, &store, &mut db).unwrap();
    let remove = link_command(&db, plan, false).unwrap().unwrap();
    history.submit(&store, &mut db, remove).unwrap();
    assert_eq!(store.load().unwrap().0.links.to_jsonl(), before.to_jsonl());
    std::fs::remove_dir_all(dir).unwrap();
}
