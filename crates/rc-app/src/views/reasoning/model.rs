//! Presentation and diagnostics for the selected entry only.
pub(crate) use rc_core::card_library::{capability, category, CardLibrary as Graph, Entry as Node};
use rc_core::{Db, Kind};

pub(super) struct Details {
    pub meta: String,
    pub warn: Vec<String>,
}

// Keep the existing scientific warnings and status checks in the selected card's properties.
pub(super) fn details(library: &Graph, db: &Db, space: &Db, id: &str) -> Details {
    use rc_core::derive::*;
    let entry = &library.nodes[id];
    let mut n = Details {
        meta: entry.meta.clone(),
        warn: vec![],
    };
    match entry.kind {
        Kind::Experiment => {
            let (_, planned) = experiment_baselines(db, id);
            if !planned.is_empty() {
                n.warn.push(format!(
                    "尚未运行的基线  {}",
                    planned
                        .iter()
                        .map(|v| crate::views::tree_names::baseline_title(db, v))
                        .collect::<Vec<_>>()
                        .join("、")
                ));
            }
            n.meta
                .push_str(&format!("  ·  {}", experiment_status(db, id).label()));
        }
        Kind::Question if db.questions[id].kind == rc_core::QuestionKind::Scientific => {
            if !scientific_question_has_support(db, id) {
                n.warn.push("尚无支持成因的判定".into());
            }
            let pending = unexcluded_competing_hypotheses(db, id);
            if !pending.is_empty() {
                n.warn
                    .push(format!("还有 {} 个竞争解释未排除", pending.len()));
            }
        }
        Kind::Hypothesis => n
            .meta
            .push_str(&format!("  ·  {}", hypothesis_status(db, id).label())),
        Kind::Observation => {
            let o = &db.observations[id];
            if o.coverage != rc_core::evidence::Coverage::Recorded {
                n.warn.push(o.coverage.label().into());
            }
        }
        Kind::Card if capability(db, id) => {
            if let Some(diag) = capability_diagnostics(db, Some(space), id) {
                for v in diag
                    .constraint_checks
                    .iter()
                    .filter(|v| v.violated && v.eval.incomparable.is_none())
                {
                    n.warn.push(format!("约束越界  {}", v.constraint_title));
                }
            }
        }
        _ => {}
    }
    n
}
