//! Read models use declared links only. A judgment never retires an explanation.
use crate::{
    evolution::{EvidenceRole, RevisionAction},
    history::{Change, Command},
    *,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug)]
pub struct Coverage {
    pub missing: Vec<Id>,
    pub assessed: bool,
    pub planned_baselines: usize,
    pub covered_baselines: usize,
    pub needs_control: bool,
    pub has_control: bool,
    pub needs_ablation: bool,
    pub ablation_pair: bool,
}
impl Coverage {
    pub fn control_gap(&self) -> bool {
        (self.needs_control && !self.has_control) || (self.needs_ablation && !self.ablation_pair)
    }
    pub fn complete(&self) -> bool {
        self.assessed && self.missing.is_empty()
    }
    pub fn of(db: &Db, id: &str) -> Self {
        let mut out = Self::default();
        let Some(e) = db.experiments.get(id) else {
            return out;
        };
        let mut control = BTreeSet::new();
        let mut treatment = BTreeSet::new();
        let mut versions = BTreeSet::new();
        for (rid, role) in db.links.runs_of(id) {
            if role == RunRole::Reference {
                continue;
            }
            let Some(r) = db.runs.get(rid) else { continue };
            if !r.finished || r.evals.is_empty() {
                continue;
            }
            versions.insert(&r.version_id);
            if role == RunRole::Control {
                control.insert(rid);
            } else {
                treatment.insert(rid);
            }
        }
        out.assessed = !versions.is_empty();
        let baseline = |v: &Id| db.versions.get(v)?.baseline_id.clone();
        let mut planned = BTreeSet::new();
        let mut covered = BTreeSet::new();
        for v in db.links.targets(id, Role::Plans) {
            if !versions.contains(v) {
                out.missing.push(v.clone());
            }
            if let Some(b) = baseline(v) {
                if versions.contains(v) {
                    covered.insert(b.clone());
                }
                planned.insert(b);
            }
        }
        out.planned_baselines = planned.len();
        out.covered_baselines = covered.len();
        out.needs_control = matches!(
            e.purpose_kind,
            ExperimentPurpose::Ablation | ExperimentPurpose::Distinguish
        ) || (e.kind == ExperimentKind::Comparison
            && e.purpose_kind == ExperimentPurpose::Compare);
        out.needs_ablation = e.purpose_kind == ExperimentPurpose::Ablation;
        for v in versions
            .iter()
            .copied()
            .chain(db.links.targets(id, Role::Plans))
        {
            for role in db.links.iter().filter(|l| {
                l.from == *v
                    && l.role == Role::ImplementedBy
                    && l.impl_role == Some(ImplRole::Ablation)
            }) {
                out.needs_ablation = true;
                out.needs_control = true;
                if versions.contains(v)
                    && baseline(v).is_some()
                    && db
                        .links
                        .implementations_of(&role.to)
                        .any(|(full, kind, _)| {
                            kind == ImplRole::Full
                                && v != full
                                && versions.contains(full)
                                && baseline(full) == baseline(v)
                        })
                {
                    out.ablation_pair = true;
                }
            }
        }
        out.has_control = control.iter().any(|a| treatment.iter().any(|b| a != b));
        out
    }
}
#[derive(Default, Debug, Serialize)]
pub struct Progress {
    pub complete: usize,
    pub planned: usize,
    pub covered: usize,
    pub controls: usize,
    pub paired: usize,
    pub tested: usize,
    pub judged: usize,
    pub missing: BTreeMap<Id, Vec<Id>>,
}
impl Progress {
    pub fn of(db: &Db) -> Self {
        let mut p = Self::default();
        for id in db.experiments.keys() {
            let x = Coverage::of(db, id);
            p.planned += x.planned_baselines;
            p.covered += x.covered_baselines;
            if x.needs_control {
                p.controls += 1;
                p.paired += usize::from(!x.control_gap());
            }
            if x.complete() {
                p.complete += 1;
            } else {
                p.missing.insert(id.clone(), x.missing);
            }
        }
        for h in db.hypotheses.keys() {
            let tests = db.links.sources(h, Role::Tests).collect::<Vec<_>>();
            if tests.is_empty() {
                continue;
            }
            p.tested += 1;
            if tests.iter().all(|e| {
                db.verdicts
                    .values()
                    .any(|v| &v.experiment_id == *e && &v.hypothesis_id == h)
            }) {
                p.judged += 1;
            }
        }
        p
    }
}

#[derive(Debug, Copy, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stance {
    #[default]
    Explore,
    Pause,
    ExcludeHere,
    Adopt,
}
impl Stance {
    pub const ALL: [Self; 4] = [Self::Explore, Self::Pause, Self::ExcludeHere, Self::Adopt];
    pub fn label(self) -> &'static str {
        match self {
            Self::Explore => "继续探索",
            Self::Pause => "暂时搁置",
            Self::ExcludeHere => "限定条件下排除",
            Self::Adopt => "采纳为当前解释",
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Review {
    pub stance: Stance,
    pub scope: String,
}

pub fn record_review(
    db: &Db,
    q: &str,
    h: &str,
    review: &Review,
    reason: &str,
    verdict: Option<&str>,
    version: Option<&str>,
) -> Result<Command, String> {
    if !db.questions.contains_key(q)
        || !crate::research::Topic::build(db, Some(q))
            .hypotheses
            .contains(h)
    {
        return Err("请选择当前问题关联的假设".into());
    }
    let hyp = db.hypotheses.get(h).ok_or("假设已移除")?;
    if reason.trim().is_empty() {
        return Err("请记录作出决定的理由".into());
    }
    if matches!(review.stance, Stance::ExcludeHere | Stance::Adopt)
        && review.scope.trim().is_empty()
    {
        return Err("请明确适用条件，例如基线、天气和数据切片".into());
    }
    let mut targets = vec![q, h];
    let mut evidence = vec![];
    if let Some(id) = verdict {
        let v = db
            .verdicts
            .get(id)
            .filter(|v| v.hypothesis_id == h)
            .ok_or("判定与假设不匹配")?;
        evidence.push((id.to_owned(), EvidenceRole::Context));
        targets.push(&v.experiment_id);
    }
    if let Some(v) = version {
        if !db.versions.contains_key(v) {
            return Err("找不到指定版本".into());
        }
        targets.push(v);
    }
    let id = new_id(Kind::Decision);
    let chose = format!(
        "{} · H{} {}{}",
        review.stance.label(),
        hyp.seq,
        hyp.statement,
        if review.scope.trim().is_empty() {
            String::new()
        } else {
            format!("（{}）", review.scope.trim())
        }
    );
    let decision = Decision {
        id: id.clone(),
        review: Some(review.clone()),
        chose,
        reason: reason.trim().into(),
        rejected: Vec::new(),
        created_at: now_ms(),
    };
    let mut next = db.clone();
    next.put(decision.clone());
    for key in targets {
        next.links
            .insert_checked(Link::new(&id, Role::About, key), db.layer())
            .map_err(|e| e.to_string())?;
    }
    let action = if review.stance == Stance::Pause {
        RevisionAction::Pause
    } else {
        RevisionAction::Continue
    };
    let rev = Revision::capture(&next, action, &id, None, &evidence, reason)?;
    Ok(Command::new(
        db,
        "记录研究决策",
        vec![
            Change::put(db, decision),
            Change::Links {
                before: db.links.clone(),
                after: next.links,
            },
            Change::put(db, rev),
        ],
    ))
}

pub fn prediction_command(
    db: &Db,
    e: &str,
    h: &str,
    condition: &str,
    target: &str,
    expected: &str,
) -> Result<Command, String> {
    let at = now_ms();
    let exp = db.experiments.get(e).ok_or("请选择实验")?;
    let after = crate::derive::experiment_measurements(db, e)
        .any(|r| r.finished || !r.evals.is_empty())
        || exp.result.iter().any(|b| !b.text.trim().is_empty())
        || !exp.figures.is_empty()
        || db
            .observations
            .values()
            .any(|o| o.experiment_ids.iter().any(|id| id == e))
        || db.verdicts.values().any(|v| v.experiment_id == e);
    let pred = Prediction {
        id: new_id(Kind::Prediction),
        experiment_id: Some(e.into()),
        hypothesis_id: h.into(),
        expected: expected.trim().into(),
        conditions: condition.trim().into(),
        target: target.trim().into(),
        created_at: at,
        proposed_at: Some(at),
        retrospective: after,
    };
    pred.validate(db)?;
    Ok(Command::new(
        db,
        "记录实验预测",
        vec![Change::put(db, pred)],
    ))
}
/// Legacy predictions can be located through an explicit paired observation only.
pub fn applies(db: &Db, p: &Prediction, e: &str) -> bool {
    if let Some(id) = &p.experiment_id {
        return id == e;
    }
    db.observations.values().any(|o| {
        o.experiment_ids.len() == 1 && o.experiment_ids[0] == e && o.prediction_ids.contains(&p.id)
    })
}
pub fn decisions_for<'a>(db: &'a Db, items: &BTreeSet<Id>) -> Vec<&'a Decision> {
    let mut out = db
        .decisions
        .values()
        .filter(|d| {
            db.links
                .targets(&d.id, Role::About)
                .any(|i| items.contains(i))
        })
        .collect::<Vec<_>>();
    out.sort_by_key(|d| std::cmp::Reverse((d.created_at, &d.id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;

    fn fixture() -> (Store, Db) {
        let dir = testutil::tmpdir("question-workbench");
        let (space, _) = Store::init_space(&dir, "试验台").unwrap();
        workspace::create_demo(&space).unwrap()
    }
    #[test]
    fn planned_version_must_have_its_own_finished_measurement() {
        let (_, mut db) = fixture();
        let p = Progress::of(&db);
        assert_eq!(p.complete, 1);
        assert_eq!(p.missing["exp_distinguish"], ["mv_b0"]);
        assert_eq!((p.covered, p.planned), (0, 1));
        let mut r = db.runs["run_a1"].clone();
        r.version_id = "mv_b0".into();
        r.finished = false;
        db.put(r.clone());
        assert!(!Coverage::of(&db, "exp_distinguish").complete());
        r.finished = true;
        db.put(r);
        assert_eq!(Progress::of(&db).complete, 2);
    }
    #[test]
    fn scoped_decisions_and_forecasts_survive_reopen_and_undo() {
        let (store, mut db) = fixture();
        let mut history = History::default();
        let q = "q_sci_1";
        let h = "h_cause_budget";
        let e = "exp_distinguish";
        assert!(derive::unexcluded_competing_hypotheses(&db, q)
            .iter()
            .any(|x| x.id == h));
        let review = Review {
            stance: Stance::ExcludeHere,
            scope: "".into(),
        };
        assert!(record_review(&db, q, h, &review, "reason", None, None).is_err());
        let review = Review {
            scope: "DenseRAG v1".into(),
            ..review
        };
        let cmd =
            record_review(&db, q, h, &review, "低于预测", Some("vd_h2"), Some("mv_a1")).unwrap();
        let original = db.decisions.len();
        history.submit(&store, &mut db, cmd).unwrap();
        let disk = store.load().unwrap().0;
        assert_eq!(disk.decisions.len(), original + 1);
        assert_eq!(
            decisions_for(&disk, &["mv_a1".to_owned()].into_iter().collect())[0]
                .review
                .as_ref(),
            Some(&review)
        );
        assert_eq!(disk.verdicts["vd_h2"].verdict, VerdictKind::Weakens);
        assert!(derive::unexcluded_competing_hypotheses(&disk, q)
            .iter()
            .any(|x| x.id == h));
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.decisions.len(), original);
        assert!(prediction_command(&db, e, "h_sol_1", "", "", "错误归属").is_err());
        let cmd = prediction_command(&db, e, h, "雨天", "召回率", "下降").unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        let disk = store.load().unwrap().0;
        let p = disk
            .predictions
            .values()
            .find(|p| p.expected == "下降")
            .unwrap();
        assert!(p.retrospective && applies(&disk, p, e) && !applies(&disk, p, "exp_verify"));
    }
}
