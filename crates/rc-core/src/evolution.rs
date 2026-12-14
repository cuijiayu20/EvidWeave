//! M4 · 结论和决策的取舍。保存当时的表述、依据及其作用，避免后续变化影响回看。
use crate::{new_id, now_ms, Comparison, Db, Id, Kind, Observation, Role, Verdict};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionAction {
    #[default]
    Claim,
    Supplement,
    Correct,
    Challenge,
    Continue,
    Pause,
    Abandon,
    Resume,
}
impl RevisionAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Claim => "提出结论",
            Self::Supplement => "补充结论",
            Self::Correct => "修正结论",
            Self::Challenge => "质疑结论",
            Self::Continue => "继续",
            Self::Pause => "搁置",
            Self::Abandon => "放弃",
            Self::Resume => "重启",
        }
    }
    pub fn is_claim(self) -> bool {
        matches!(
            self,
            Self::Claim | Self::Supplement | Self::Correct | Self::Challenge
        )
    }
}

/// 针对本条结论的证据作用，独立于判定对假设的方向。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceRole {
    #[default]
    Context,
    Support,
    Counterexample,
    Boundary,
}
impl EvidenceRole {
    pub const ALL: [Self; 4] = [
        Self::Context,
        Self::Support,
        Self::Counterexample,
        Self::Boundary,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Context => "依据",
            Self::Support => "支持",
            Self::Counterexample => "反例",
            Self::Boundary => "适用边界",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcePin {
    Verdict(Verdict),
    Observation(Observation),
    Comparison(Comparison),
}
impl SourcePin {
    pub fn id(&self) -> &str {
        match self {
            Self::Verdict(v) => &v.id,
            Self::Observation(o) => &o.id,
            Self::Comparison(c) => &c.id,
        }
    }
    pub fn evidence(&self) -> impl Iterator<Item = &Id> {
        let (a, b): (&[Id], &[Id]) = match self {
            Self::Verdict(v) => (&v.evidence, &[]),
            Self::Observation(o) => (&o.evidence, &[]),
            Self::Comparison(c) => (&c.left, &c.right),
        };
        a.iter().chain(b)
    }
    fn capture(db: &Db, id: &str) -> Result<Self, String> {
        if let Some(v) = db.verdicts.get(id) {
            return Ok(Self::Verdict(v.clone()));
        }
        if let Some(o) = db.observations.get(id) {
            return Ok(Self::Observation(o.clone()));
        }
        if let Some(c) = db.comparisons.get(id) {
            return Ok(Self::Comparison(c.clone()));
        }
        Err(format!("找不到所选的判定、观察或比较 {id}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub action: RevisionAction,
    pub title: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordPin {
    pub id: Id,
    pub created_at: i64,
    pub text: String,
    pub scope: String,
    pub subjects: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub figures: Vec<crate::Figure>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub choices: std::collections::BTreeMap<Id, Choice>,
    pub evidence: Vec<(EvidenceRole, SourcePin)>,
    pub rejected: Vec<String>,
    pub reason: String,
}
impl RecordPin {
    /// 旧项目按首次被引用时的记录保留原文和判定。
    pub fn capture(db: &Db, id: &str) -> Result<Self, String> {
        if let Some(r) = db.revisions.values().find(|r| r.current.id == id) {
            return Ok(r.current.clone());
        }
        if let Some(c) = db.claims.get(id) {
            let evidence = c
                .verdict_ids
                .iter()
                .map(|id| SourcePin::capture(db, id).map(|p| (EvidenceRole::Context, p)))
                .collect::<Result<_, _>>()?;
            Ok(Self {
                id: c.id.clone(),
                created_at: c.created_at,
                text: c.statement.clone(),
                figures: db
                    .experiments
                    .values()
                    .flat_map(|e| &e.figures)
                    .filter(|f| c.figure_ids.contains(&f.id))
                    .cloned()
                    .collect(),
                scope: c.scope.clone(),
                subjects: db.links.targets(id, Role::Answers).cloned().collect(),
                evidence,
                ..Self::default()
            })
        } else if let Some(d) = db.decisions.get(id) {
            Ok(Self {
                id: d.id.clone(),
                created_at: d.created_at,
                text: d.chose.clone(),
                reason: d.reason.clone(),
                rejected: d.rejected.clone(),
                subjects: db.links.targets(id, Role::About).cloned().collect(),
                choices: db
                    .links
                    .iter()
                    .filter(|l| l.from == id && l.role == Role::About)
                    .filter_map(|l| Some((l.to.clone(), l.choice.clone()?)))
                    .collect(),
                ..Self::default()
            })
        } else {
            Err(format!("未找到结论或决策 {id}"))
        }
    }
    pub fn references(&self, id: &str) -> bool {
        self.id==id || self.figures.iter().any(|f|f.id==id) || self.subjects.iter().any(|s|s==id) || self.evidence.iter().any(|(_,e)| e.id()==id ||
            e.evidence().any(|x|x==id) || matches!(e, SourcePin::Verdict(v) if v.experiment_id==id || v.hypothesis_id==id))
    }
    pub fn verdict_runs(&self, db: &Db) -> BTreeSet<Id> {
        self.evidence
            .iter()
            .filter_map(|(_, e)| match e {
                SourcePin::Verdict(v) => Some(&v.evidence),
                _ => None,
            })
            .flatten()
            .filter_map(|id| crate::derive::evidence_to_run(db, id))
            .map(|r| r.id.clone())
            .collect()
    }
    fn validate(&self, db: &Db, claim: bool) -> Result<(), String> {
        if self.text.trim().is_empty() {
            return Err("请写下结论或决定".into());
        }
        if (claim && !db.claims.contains_key(&self.id))
            || (!claim && !db.decisions.contains_key(&self.id))
        {
            return Err(format!("找不到同类型的历史记录 {}", self.id));
        }
        if self
            .choices
            .iter()
            .any(|(id, c)| claim || !self.subjects.contains(id) || c.action.is_claim())
        {
            return Err("决策对象或取舍不符".into());
        }
        for id in &self.subjects {
            if !db.contains(id) || (claim && !db.questions.contains_key(id)) {
                return Err(format!("关联对象不存在或类型不符 {id}"));
            }
        }
        let mut seen = BTreeSet::new();
        let mut verdicts = 0;
        for (_, e) in &self.evidence {
            if !seen.insert(e.id()) {
                return Err(format!("依据重复 {}", e.id()));
            }
            let ok = match e {
                SourcePin::Verdict(v) => {
                    verdicts += 1;
                    db.verdicts.contains_key(&v.id)
                }
                SourcePin::Observation(o) => db.observations.contains_key(&o.id),
                SourcePin::Comparison(c) => db.comparisons.contains_key(&c.id),
            };
            if !ok {
                return Err(format!("缺少历史依据 {}", e.id()));
            }
        }
        if claim && verdicts == 0 {
            return Err("结论至少需要勾选一条判定".into());
        }
        Ok(())
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revision {
    pub id: Id,
    pub title: String,
    pub created_at: i64,
    pub recorded_at: i64,
    pub action: RevisionAction,
    pub reason: String,
    pub current: RecordPin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<RecordPin>,
}
impl Revision {
    /// 调用者在一次可撤销操作中保存新结论或决策、关联与历史。
    pub fn capture(
        db: &Db,
        action: RevisionAction,
        current_id: &str,
        previous_id: Option<&str>,
        evidence: &[(Id, EvidenceRole)],
        reason: &str,
    ) -> Result<Self, String> {
        let mut current = RecordPin::capture(db, current_id)?;
        for (id, role) in evidence {
            if let Some((r, _)) = current.evidence.iter_mut().find(|(_, e)| e.id() == id) {
                *r = *role;
            } else {
                if action.is_claim() && db.verdicts.contains_key(id) {
                    return Err(format!("判定未被该结论引用 {id}"));
                }
                current.evidence.push((*role, SourcePin::capture(db, id)?));
            }
        }
        let previous = previous_id
            .map(|id| RecordPin::capture(db, id))
            .transpose()?;
        let r = Self {
            id: new_id(Kind::Revision),
            title: current.text.clone(),
            created_at: current.created_at,
            recorded_at: now_ms(),
            action,
            reason: reason.trim().to_owned(),
            current,
            previous,
        };
        r.validate(db)?;
        Ok(r)
    }
    pub fn references(&self, id: &str) -> bool {
        self.current.references(id) || self.previous.as_ref().is_some_and(|p| p.references(id))
    }
    pub fn validate(&self, db: &Db) -> Result<(), String> {
        self.current.validate(db, self.action.is_claim())?;
        // 首次保存时核对来源。后续重开只检查引用，允许当前内容与快照不同。
        if !db.revisions.contains_key(&self.id) {
            let mut linked = RecordPin::capture(db, &self.current.id)?;
            linked.evidence.clear();
            for (role, source) in &self.current.evidence {
                linked
                    .evidence
                    .push((*role, SourcePin::capture(db, source.id())?));
            }
            if linked != self.current
                || self.created_at != linked.created_at
                || self.title != linked.text
            {
                return Err("快照与当前记录或所引依据不一致".into());
            }
            if let Some(c) = db.claims.get(&linked.id) {
                let verdicts: BTreeSet<_> = linked
                    .evidence
                    .iter()
                    .filter_map(|(_, p)| {
                        if let SourcePin::Verdict(v) = p {
                            Some(&v.id)
                        } else {
                            None
                        }
                    })
                    .collect();
                if verdicts != c.verdict_ids.iter().collect() {
                    return Err("快照中判定与结论不一致".into());
                }
            }
            if let Some(p) = &self.previous {
                if RecordPin::capture(db, &p.id)? != *p {
                    return Err("原记录与历史快照不一致".into());
                }
            }
        }
        if self.action == RevisionAction::Claim && self.previous.is_some() {
            return Err("请选择补充、修正或质疑原结论".into());
        }
        if self.action != RevisionAction::Claim && self.reason.trim().is_empty() {
            return Err("请写下取舍或改变判断的理由".into());
        }
        if self.action.is_claim() && self.action != RevisionAction::Claim && self.previous.is_none()
        {
            return Err("请选择原结论".into());
        }
        if db
            .revisions
            .values()
            .any(|r| r.id != self.id && r.current.id == self.current.id)
        {
            return Err("该记录已有历史快照，请新建后续记录".into());
        }
        let mut parent = self.previous.as_ref();
        if let Some(p) = parent {
            p.validate(db, self.action.is_claim())?;
        }
        let mut seen = BTreeSet::from([self.current.id.as_str()]);
        while let Some(p) = parent {
            if !seen.insert(&p.id) {
                return Err("历史引用不能形成循环".into());
            }
            parent = db
                .revisions
                .values()
                .find(|r| r.current.id == p.id)
                .and_then(|r| r.previous.as_ref());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, workspace, Store};
    #[test]
    fn preserves_claim_and_counterexample_across_restart() {
        let dir = tmpdir("revision-roundtrip");
        let (space, _) = Store::init_space(&dir, "历史").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let original = db.claims["clm_1"].clone();
        let mut current = original.clone();
        current.id = new_id(Kind::Claim);
        current.statement = "重排改善召回，延迟另行报告。".into();
        current.scope = "限制于 DenseRAG".into();
        current.verdict_ids = vec!["vd_sol_a".into()];
        current.seq = db.next_seq(Kind::Claim);
        db.put(current.clone());
        let observation = Observation {
            id: new_id(Kind::Observation),
            text: "延迟越界".into(),
            evidence: vec!["eval_a2_lat".into()],
            ..Observation::default()
        };
        db.put(observation.clone());
        let r = Revision::capture(
            &db,
            RevisionAction::Correct,
            &current.id,
            Some(&original.id),
            &[(observation.id.clone(), EvidenceRole::Counterexample)],
            "延迟代价",
        )
        .unwrap();
        assert_eq!(r.current.verdict_runs(&db).len(), 2);
        let mut mismatched = r.clone();
        mismatched.current.evidence.pop();
        mismatched.current.text = "改写后的原文".into();
        assert!(mismatched.validate(&db).is_err());
        assert!(r.references("eval_a2_lat"));
        assert!(r.references("vd_sol_b"));
        assert!(r.references(&observation.id));
        assert!(r.references("q_sci_1"));
        let mut invalid = r.clone();
        invalid.previous = Some(invalid.current.clone());
        assert!(invalid.validate(&db).is_err());
        db.put(r.clone());
        store.save_all(&db).unwrap();
        let (mut db, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        db.claims.get_mut("clm_1").unwrap().statement = "更新后的内容".into();
        db.verdicts.get_mut("vd_sol_a").unwrap().note = "另一次判定".into();
        db.observations.get_mut(&observation.id).unwrap().text = "后续发现".into();
        let restored = &db.revisions[&r.id];
        assert_eq!(restored, &r);
        assert_eq!(restored.previous.as_ref().unwrap().text, original.statement);
        assert!(
            matches!(&restored.current.evidence[0],(_,SourcePin::Verdict(v)) if v.note!="另一次判定")
        );
        assert!(
            matches!(&restored.current.evidence[1],(EvidenceRole::Counterexample,SourcePin::Observation(o)) if o.text=="延迟越界")
        );
        assert!(restored.validate(&db).is_ok());
        assert!(Revision::capture(
            &db,
            RevisionAction::Correct,
            &current.id,
            Some("clm_1"),
            &[],
            "重复覆盖"
        )
        .is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reopening_a_direction_keeps_the_original_decision_and_new_evidence_separate() {
        let mut db = Db::default();
        let mut previous = None;
        for (action, title, reason) in [
            (RevisionAction::Pause, "搁置去雨", "收益有限"),
            (RevisionAction::Resume, "重启去雨", "重雨子集出现反例"),
        ] {
            let id = new_id(Kind::Decision);
            db.put(crate::Decision {
                review: None,
                id: id.clone(),
                chose: title.into(),
                reason: reason.into(),
                rejected: vec![],
                created_at: now_ms(),
            });
            let mut evidence = Vec::new();
            if action == RevisionAction::Resume {
                let observation = Observation {
                    id: new_id(Kind::Observation),
                    text: "重雨样本不同".into(),
                    ..Observation::default()
                };
                evidence.push((observation.id.clone(), EvidenceRole::Context));
                db.put(observation);
            }
            let r = Revision::capture(&db, action, &id, previous.as_deref(), &evidence, reason)
                .unwrap();
            if let Some(prev) = &r.previous {
                assert_eq!(prev.reason, "收益有限");
                assert!(prev.evidence.is_empty());
                assert_eq!(r.current.evidence.len(), 1);
                assert!(r.references(&prev.id));
            }
            db.put(r);
            previous = Some(id);
        }
        assert_eq!(db.revisions.len(), 2);
    }
}
