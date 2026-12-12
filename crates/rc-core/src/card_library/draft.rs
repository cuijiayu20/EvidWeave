//! Commands for creating or connecting research cards, independent of the client.
use crate::history::{Change, Command};
use crate::{
    new_id, now_ms, Db, Hypothesis, HypothesisKind, HypothesisOrigin, Id, Kind, Layer, Link,
    NoveltyKind, Observation, Phenomenon, PhenomenonLevel, Prediction, Question, QuestionKind,
    Role, Solution,
};

use super::{candidate, CardLibrary as Graph, Pair, Relation};

fn connect(db: &Db, from: &str, to: &str, role: Role) -> Result<Change, String> {
    let mut after = db.links.clone();
    if !after
        .insert_checked(Link::new(from, role, to), Layer::Project)
        .map_err(|e| e.to_string())?
    {
        return Err("这两张卡片已经关联。".into());
    }
    Ok(Change::Links {
        before: db.links.clone(),
        after,
    })
}

#[derive(Default)]
pub struct CardDraft {
    pub source: Id,
    pub target: Id,
    pub create: Option<Kind>,
    pub title: String,
    pub note: String,
    pub attached: bool,
    pub retrospective: bool,
}

impl CardDraft {
    pub fn link(id: &str) -> Self {
        Self {
            source: id.into(),
            ..Default::default()
        }
    }

    pub fn new(kind: Kind, source: &str, graph: &Graph) -> Self {
        let attached = graph
            .nodes
            .get(source)
            .is_some_and(|s| kind == Kind::Prediction || Pair::between(s.kind, kind).is_some());
        Self {
            source: source.into(),
            create: Some(kind),
            attached,
            ..Default::default()
        }
    }

    pub fn command(&self, db: &Db, graph: &Graph) -> Result<(Id, Command), String> {
        let a = &self.source;
        let Some(k) = self.create else {
            let b = &self.target;
            let pair = candidate(db, graph, a, b).ok_or("请重新选择要连接的卡片。")?;
            let (from, to) = pair.ends(a, b);
            let change = match pair.relation {
                Relation::Link(role) => connect(db, from, to, role)?,
                Relation::Observation => {
                    let mut o = db.observations[from].clone();
                    o.experiment_ids.push(to.into());
                    o.validate(db)?;
                    Change::put(db, o)
                }
            };
            return Ok((a.clone(), Command::new(db, "连接研究卡片", vec![change])));
        };
        let title = self.title.trim().to_owned();
        if title.is_empty() {
            return Err("请先填写卡片内容。".into());
        }
        let id = new_id(k);
        let seq = db.next_seq(k);
        let created_at = now_ms();
        let mut links = None;
        let mut experiments = vec![];
        if self.attached && k != Kind::Prediction {
            let source = graph.nodes.get(a).ok_or("原卡片已不存在。")?;
            let pair = Pair::for_new(db, a, source.kind, k).ok_or("不能建立这种关系。")?;
            let (from, to) = pair.ends(a, &id);
            match pair.relation {
                Relation::Link(role) => links = Some(connect(db, from, to, role)?),
                Relation::Observation => experiments.push(to.to_owned()),
            }
        }
        let note = self.note.trim().to_owned();
        let put = match k {
            Kind::Question => Change::put(
                db,
                Question {
                    id: id.clone(),
                    seq,
                    kind: QuestionKind::Exploratory,
                    parent_id: None,
                    title,
                    body: vec![],
                    closed: false,
                    created_at,
                },
            ),
            Kind::Hypothesis => Change::put(
                db,
                Hypothesis {
                    id: id.clone(),
                    seq,
                    kind: if self.attached && db.solutions.contains_key(a) {
                        HypothesisKind::Solution
                    } else {
                        HypothesisKind::Cause
                    },
                    origin: HypothesisOrigin::Own,
                    statement: title,
                    predictions: vec![],
                    created_at,
                },
            ),
            Kind::Phenomenon => Change::put(
                db,
                Phenomenon {
                    id: id.clone(),
                    title: title.clone(),
                    statement: title,
                    level: PhenomenonLevel::Own,
                    novelty: NoveltyKind::Unknown,
                    novelty_basis: String::new(),
                    conditions: note,
                    boundary: String::new(),
                    source_quote: None,
                    source_block_id: None,
                    source_ref: None,
                    created_at,
                },
            ),
            Kind::Solution => Change::put(
                db,
                Solution {
                    id: id.clone(),
                    seq,
                    title,
                    intent: String::new(),
                    mechanism: note,
                    expected_effect: String::new(),
                    created_at,
                },
            ),
            Kind::Observation => {
                let row = Observation {
                    id: id.clone(),
                    text: title,
                    source: note,
                    experiment_ids: experiments,
                    created_at,
                    ..Default::default()
                };
                row.validate(db)?;
                Change::put(db, row)
            }
            Kind::Prediction => {
                let row = Prediction {
                    id: id.clone(),
                    hypothesis_id: a.clone(),
                    expected: title,
                    conditions: note,
                    retrospective: self.retrospective,
                    created_at,
                    ..Default::default()
                };
                row.validate(db)?;
                Change::put(db, row)
            }
            _ => return Err("请从对应的记录页建立这类卡片。".into()),
        };
        let mut changes = vec![put];
        changes.extend(links);
        Ok((id, Command::new(db, "新建研究卡片", changes)))
    }
}
