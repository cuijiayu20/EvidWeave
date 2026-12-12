//! Navigation keeps IDs, never a filtered copy of the writable project.
//! A related record is a destination, not a second starting point for traversal.
mod records;
use super::experiment_scope::{experiment_name, version_name};
use super::JumpTarget as Jump;
use crate::navigation::Page;
use egui::Ui;
pub(crate) use rc_core::card_library::relations::{neighbours, Focus, Relations};
#[cfg(test)]
use rc_core::Role;
use rc_core::{Db, Id};
pub(crate) use records::RelationsUi;

pub(crate) fn local(page: Page) -> bool {
    matches!(
        page,
        Page::VersionDetails
            | Page::Baselines
            | Page::MethodMaps
            | Page::Experiments
            | Page::RunsCompare
    )
}

pub(crate) trait FocusUi: Sized {
    fn from_jump(db: &Db, jump: &Jump, origin: Option<&str>) -> Option<Self>;
    fn label(&self, db: &Db) -> (&'static str, String);
}
impl FocusUi for Focus {
    fn from_jump(db: &Db, jump: &Jump, origin: Option<&str>) -> Option<Self> {
        match jump {
            Jump::VersionExperiment { version: id, .. }
            | Jump::VersionExperiments(id)
            | Jump::VersionDetails(id) => Some(Self::Version {
                id: id.clone(),
                lineage: None,
            }),
            Jump::BaselineComponent {
                baseline_id,
                version_id,
                ..
            } if version_id.is_empty() => Some(Self::Baseline(baseline_id.clone())),
            Jump::BaselineComponent {
                version_id,
                lineage_id,
                ..
            } => Some(Self::Version {
                id: version_id.clone(),
                lineage: lineage_id.clone(),
            }),
            Jump::MethodNode { map_id, node_id } => Some(Self::Map {
                id: map_id.clone(),
                node: node_id.clone(),
            }),
            Jump::Experiment(id)
            | Jump::ExperimentResults(id)
            | Jump::EditExperimentLinks(id)
            | Jump::NewComparison(Some(id)) => Some(Self::Experiment(id.clone())),
            Jump::Verdict(id)
            | Jump::Claim(id)
            | Jump::Question(id)
            | Jump::Hypothesis(id)
            | Jump::Prediction(id)
            | Jump::Solution(id)
            | Jump::Phenomenon(id)
            | Jump::Observation(id)
            | Jump::Gap(id)
            | Jump::CapabilityDiagnostics(id)
            | Jump::DomainCard(id) => Some(Self::Research(id.clone())),
            Jump::ErrorImage(id) => {
                let sample = db.anomalies.get(id)?;
                if let Some(i) = &sample.issue {
                    Some(Self::Experiment(i.experiment_id.clone()))
                } else {
                    Self::from_jump(db, &Jump::RunContext(sample.run_id.clone()), origin)
                }
            }
            Jump::RunContext(id) | Jump::RunEval { run_id: id, .. } => Some(Self::Run {
                id: id.clone(),
                eval: match jump {
                    Jump::RunEval { eval_id, .. } => eval_id.clone(),
                    _ => None,
                },
                experiment: origin
                    .filter(|e| rc_core::card_library::relations::uses_run(db, e, id))
                    .map(str::to_owned),
            }),
            _ => None,
        }
    }
    fn label(&self, db: &Db) -> (&'static str, String) {
        match self {
            Self::Version {
                id,
                lineage: Some(lin),
            } => ("组件", component_title(db, id, lin).unwrap_or_default()),
            Self::Version { id, .. } => (
                if super::evaluation_tools::is_tool(db, id) {
                    "评测工具"
                } else if super::tree_names::is_model_root(db, id) {
                    "模型"
                } else {
                    "版本"
                },
                super::tree_names::version_title(db, id),
            ),
            Self::Research(id) => research_item(db, id)
                .map(|(kind, label, _)| (kind, label))
                .unwrap_or(("研究记录", String::new())),
            Self::Map { id, node } if !node.is_empty() => (
                "流程节点",
                db.method_maps
                    .get(id)
                    .and_then(|m| m.nodes.iter().find(|n| &n.id == node))
                    .map(|n| n.title.clone())
                    .unwrap_or_default(),
            ),
            Self::Experiment(id) => ("实验", experiment_name(db, id)),
            Self::Map { id, .. } => (
                "方法流程",
                db.method_maps
                    .get(id)
                    .map(|m| super::tree_names::map_title(db, m))
                    .unwrap_or_default(),
            ),
            Self::Baseline(id) => ("模型", super::tree_names::baseline_title(db, id)),
            Self::Run { id, eval, .. } => {
                let label = db
                    .runs
                    .get(id)
                    .map(|r| {
                        let detail = if let Some(ev) =
                            r.evals.iter().find(|e| Some(&e.eval_id) == eval.as_ref())
                        {
                            super::comparisons::eval_text(ev)
                        } else if super::experiment_scope::record_title(r).is_some() {
                            return super::experiment_scope::run_summary(db, r);
                        } else if r.started_at > 0 {
                            rc_core::format_timestamp_ms(r.started_at)
                        } else {
                            "未登记时间".into()
                        };
                        format!("{} · {detail}", super::experiment_scope::run_label(db, r))
                    })
                    .unwrap_or_default();
                (if eval.is_some() { "评测" } else { "运行" }, label)
            }
        }
    }
}

fn component_title(db: &Db, vid: &str, lineage: &str) -> Option<String> {
    let c = db
        .snapshot_of_version(vid)?
        .components
        .iter()
        .find(|c| c.lineage_id == lineage)?;
    Some(format!(
        "{} · {}",
        super::tree_names::component_name(&c.title),
        super::tree_names::version_title(db, vid)
    ))
}

pub(crate) enum Go {
    Jump(Jump),
    Page(Page),
    Clear,
}

fn research_item(db: &Db, id: &Id) -> Option<(&'static str, String, Jump)> {
    if let Some(v) = db.verdicts.get(id) {
        let text = db
            .hypotheses
            .get(&v.hypothesis_id)
            .map(|h| h.statement.as_str())
            .unwrap_or(v.note.as_str());
        return Some((
            "判定",
            format!("{} · {}", v.verdict.label(), text),
            Jump::Verdict(id.clone()),
        ));
    }
    if let Some(c) = db.claims.get(id) {
        return Some(("结论", c.statement.clone(), Jump::Claim(id.clone())));
    }
    if let Some(o) = db.observations.get(id) {
        return Some(("观察", o.text.clone(), Jump::Observation(id.clone())));
    }
    if let Some(p) = db.predictions.get(id) {
        return Some(("预测", p.expected.clone(), Jump::Prediction(id.clone())));
    }
    if let Some(g) = db.gaps.get(id) {
        return Some(("差距", g.title.clone(), Jump::Gap(id.clone())));
    }
    if let Some(q) = db.questions.get(id) {
        return Some(("问题", q.title.clone(), Jump::Question(id.clone())));
    }
    if let Some(h) = db.hypotheses.get(id) {
        return Some(("假设", h.statement.clone(), Jump::Hypothesis(id.clone())));
    }
    if let Some(p) = db.phenomena.get(id) {
        return Some(("现象", p.title.clone(), Jump::Phenomenon(id.clone())));
    }
    if let Some(s) = db.solutions.get(id) {
        return Some(("方案", s.title.clone(), Jump::Solution(id.clone())));
    }
    if let Some(c) = db.cards.get(id) {
        if db
            .project
            .as_ref()
            .is_some_and(|p| p.domain_model_id == c.model_id)
        {
            return Some(("领域卡", c.title.clone(), Jump::DomainCard(id.clone())));
        }
        return Some((
            "能力",
            c.title.clone(),
            Jump::CapabilityDiagnostics(id.clone()),
        ));
    }
    None
}

pub(crate) fn destination(db: &Db, id: &str) -> Option<Jump> {
    if db
        .anomalies
        .get(id)
        .is_some_and(|a| super::error_image_io::attachment_paths(&a.sample_ref).is_some())
    {
        return Some(Jump::ErrorImage(id.into()));
    }
    if let Some(issue) = db.anomalies.get(id).and_then(|a| a.issue.as_ref()) {
        return Some(Jump::ExperimentErrors(issue.experiment_id.clone()));
    }
    if db.versions.contains_key(id) {
        return Some(Jump::VersionDetails(id.into()));
    }
    if db.baselines.contains_key(id) {
        return Some(Jump::BaselineComponent {
            baseline_id: id.into(),
            version_id: Id::new(),
            lineage_id: None,
        });
    }
    if rc_core::Kind::of_id(id) == Some(rc_core::Kind::Lineage) {
        let mut owners = db.versions.values().filter(|v| {
            db.snapshot_of_version(&v.id)
                .is_some_and(|s| s.components.iter().any(|c| c.lineage_id == id))
        });
        let v = owners.next()?;
        if owners.next().is_some() {
            return None;
        }
        return Some(Jump::BaselineComponent {
            baseline_id: v.baseline_id.clone().unwrap_or_default(),
            version_id: v.id.clone(),
            lineage_id: Some(id.into()),
        });
    }
    if db.experiments.contains_key(id) {
        return Some(Jump::ExperimentResults(id.into()));
    }
    if db.runs.contains_key(id) {
        return Some(Jump::RunEval {
            run_id: id.into(),
            eval_id: None,
        });
    }
    if let Some((r, _)) = db.find_eval(id) {
        return Some(Jump::RunEval {
            run_id: r.id.clone(),
            eval_id: Some(id.into()),
        });
    }
    if db.method_maps.contains_key(id) {
        return Some(Jump::MethodNode {
            map_id: id.into(),
            node_id: String::new(),
        });
    }
    if db.comparisons.contains_key(id) {
        return Some(Jump::Comparison(id.into()));
    }
    if let Some((_, _, jump)) = research_item(db, &id.to_owned()) {
        return Some(jump);
    }
    if let Some(map) = db
        .method_maps
        .values()
        .find(|m| m.nodes.iter().any(|n| n.id == id))
    {
        return Some(Jump::MethodNode {
            map_id: map.id.clone(),
            node_id: id.into(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Link, Store};

    fn demo() -> Db {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "关联视图").unwrap();
        workspace::create_demo(&space).unwrap().1
    }
    fn version(id: &str) -> Focus {
        Focus::Version {
            id: id.into(),
            lineage: None,
        }
    }

    #[test]
    fn tree_focus_related_versions_do_not_import_their_other_experiments() {
        let mut db = demo();
        // Two experiments share the parent. The selected child ran in only one.
        let r = Relations::for_focus(&db, &version("mv_a1"));
        assert!(r.versions["mv_a0"].contains(&"父版本"));
        assert_eq!(r.versions["mv_a0"], ["父版本"]);
        assert!(!r.versions.contains_key("mv_a2"));
        assert!(!r.experiments.contains_key("exp_verify"));
        assert!(r.experiments.contains_key("exp_distinguish"));
        assert_eq!(r.comparisons, ["cmp_budget"]);
        assert_eq!(
            r.research.contains_key("h_cause_budget"),
            db.links
                .find("h_cause_budget", Role::Concerns, "mv_a1")
                .is_some()
        );
        db.links
            .insert(Link::new("exp_verify", Role::Plans, "mv_a1"))
            .unwrap();
        let r = Relations::for_focus(&db, &version("mv_a1"));
        assert_eq!(r.experiments["exp_verify"], ["仅计划"]);
        assert_eq!(r.comparisons, ["cmp_budget"]);
        assert!(!r.versions.contains_key("mv_b1"));
        // A component-to-component relation is not a version-to-version relation.
        let a = &db.snapshot_of_version("mv_a1").unwrap().components[0].lineage_id;
        let b = &db.snapshot_of_version("mv_b1").unwrap().components[0].lineage_id;
        db.links
            .insert(Link::new(b.clone(), Role::RelatedComponent, a.clone()))
            .unwrap();
        let r = Relations::for_focus(&db, &version("mv_a1"));
        assert!(!r.versions.contains_key("mv_b1"));
        assert_eq!(r.comparisons, ["cmp_budget"]);
    }
    #[test]
    fn tree_focus_only_experiment_members_and_shared_pages_stay_open() {
        let db = demo();
        let e = Focus::Experiment("exp_distinguish".into());
        let r = Relations::for_focus(&db, &e);
        assert!(r.versions["mv_a0"].contains(&"用作对照"));
        assert!(r.versions["mv_a1"].contains(&"本次测试"));
        assert_eq!(r.versions["mv_b0"], ["仅计划"]);
        assert_eq!(r.runs.len(), 2);
        assert_eq!(r.comparisons, ["cmp_budget"]);
        assert!(!r.versions.contains_key("mv_a2"));
        for page in [
            Page::Compare,
            Page::Domain,
            Page::Ideal,
            Page::Metro,
            Page::SpaceDomain,
            Page::Research,
            Page::Claims,
            Page::Statistics,
            Page::Phenomena,
        ] {
            assert!(!local(page));
        }
        let j = destination(&db, "run_a0").unwrap();
        let run = Focus::from_jump(&db, &j, e.experiment()).unwrap();
        let r = Relations::for_focus(&db, &run);
        assert_eq!(r.experiments.len(), 1);
        assert!(r.experiments.contains_key("exp_distinguish"));
        let gone = Relations::for_focus(&db, &version("mv_removed"));
        assert!(
            gone.experiments.is_empty() && gone.versions.is_empty() && gone.comparisons.is_empty()
        );
    }

    #[test]
    fn navigator44_verdict_and_claim_keep_only_their_cited_evidence() {
        let db = demo();
        let verdict = Focus::from_jump(&db, &Jump::Verdict("vd_sol_a".into()), None).unwrap();
        let r = Relations::for_focus(&db, &verdict);
        assert_eq!(r.experiment_ids(), ["exp_verify"]);
        assert_eq!(r.run_ids(), ["run_a2", "run_a2_abl"]);
        assert!(r.research.contains_key("clm_1"));
        assert!(!r.research.contains_key("vd_sol_b"));
        assert!(!r.evaluations.contains("eval_b1_lat"));
        assert_eq!(
            r.evaluation_ids().unwrap(),
            ["eval_a2_abl_v1", "eval_a2_lat", "eval_a2_v1"]
        );
        assert!(matches!(
            destination(&db, "vd_sol_a"),
            Some(Jump::Verdict(_))
        ));
        let eval = destination(&db, "eval_a2_lat").unwrap();
        let eval = Focus::from_jump(&db, &eval, None).unwrap();
        assert_eq!(
            Relations::for_focus(&db, &eval).evaluation_ids().unwrap(),
            ["eval_a2_lat"]
        );
        assert!(Relations::for_focus(&db, &version("mv_a2"))
            .evaluation_ids()
            .is_none());
        let claim = Relations::for_focus(&db, &Focus::Research("clm_1".into()));
        assert_eq!(claim.run_ids(), ["run_a2", "run_a2_abl", "run_b1"]);
        for id in ["q_sci_1", "gap_boundaries", "card_i1"] {
            let r = Relations::for_focus(&db, &Focus::Research(id.into()));
            let graph = rc_core::card_library::CardLibrary::build(&db);
            let direct = graph
                .neighbours
                .get(id)
                .into_iter()
                .flatten()
                .filter(|i| db.experiments.contains_key(*i))
                .cloned()
                .collect::<Vec<_>>();
            assert_eq!(r.experiment_ids(), direct);
            assert!(r.evaluation_ids().is_none());
        }
        let h = Relations::for_focus(&db, &Focus::Research("h_cause_budget".into()));
        assert!(h.research.contains_key("vd_h2"));
        assert!(!h.research.contains_key("vd_h1"));
        let first = Relations::for_focus(&db, &Focus::Research("vd_h1".into()));
        assert!(first.research.contains_key("h_cause_boundary"));
        assert!(!first.research.contains_key("h_cause_budget"));
    }
    #[test]
    fn navigator44_method_node_selects_all_and_only_its_mapped_versions() {
        let mut db = demo();
        let node = Focus::Map {
            id: "mm_retrieval_flow".into(),
            node: "mn_retrieve".into(),
        };
        assert_eq!(node.id(), "mn_retrieve");
        let r = Relations::for_focus(&db, &node);
        assert_eq!(r.version_ids(), ["mv_a0"]);
        assert!(r
            .experiment_ids()
            .iter()
            .all(|e| db.links.find(e, Role::Investigates, "lin_a_ret").is_some()));
        assert!(r.run_ids().is_empty());
        let map = db.method_maps.get_mut("mm_retrieval_flow").unwrap();
        let mut other = map.mappings[0].clone();
        other.id = "map_other".into();
        other.version_id = "mv_a1".into();
        map.mappings.push(other);
        let r = Relations::for_focus(&db, &node);
        assert_eq!(r.version_ids(), ["mv_a0", "mv_a1"]);
        assert!(r.run_ids().is_empty());
        let scoped = Relations::flow(
            &db,
            &"mm_retrieval_flow".into(),
            Some(&"mn_retrieve".into()),
            Some("mv_a1"),
        );
        assert_eq!(scoped.version_ids(), ["mv_a1"]);
        assert!(scoped.components.keys().all(|(v, _)| v == "mv_a1"));
        assert_eq!(r.version(&node), None);
    }
    #[test]
    fn navigator44_manual_component_links_are_bidirectional_and_local() {
        let mut db = demo();
        let part = Focus::Version {
            id: "mv_a0".into(),
            lineage: Some("lin_a_ret".into()),
        };
        let r = Relations::for_focus(&db, &part);
        assert!(!r.experiments.contains_key("exp_verify"));
        assert!(r
            .experiment_ids()
            .iter()
            .all(|e| db.links.find(e, Role::Investigates, "lin_a_ret").is_some()));
        assert!(r.run_ids().is_empty());
        assert_eq!(r.map_ids(), ["mm_retrieval_flow"]);
        db.links
            .insert(Link::new("exp_verify", Role::Investigates, "lin_a_ret"))
            .unwrap();
        let r = Relations::for_focus(&db, &part);
        assert!(r.experiments.contains_key("exp_verify"));
        assert!(r.run_ids().is_empty());
        let back = Relations::for_focus(&db, &Focus::Experiment("exp_verify".into()));
        assert!(back
            .components
            .contains_key(&("mv_a0".into(), "lin_a_ret".into())));
        assert!(!back.versions.contains_key("mv_a1"));
    }
}
