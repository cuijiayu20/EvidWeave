//! Read-only notebook projections and the single write path for quick observations.
//! No second collection or cached result is written to the project.
use crate::{
    card_library::relations,
    comparison::ComparisonAnalysis,
    derive::experiment_measurements,
    history::{Change, Command},
    new_id, now_ms, Db, EvalRecord, Id, Kind, Observation, RunRole,
};
use std::collections::BTreeSet;

pub fn experiment_name(db: &Db, id: &str) -> String {
    let Some(e) = db.experiments.get(id) else {
        return "实验记录缺失".into();
    };
    let duplicate = db
        .experiments
        .values()
        .any(|other| other.id != e.id && other.title.trim() == e.title.trim());
    display_name(e, duplicate)
}
fn display_name(e: &crate::Experiment, duplicate: bool) -> String {
    let title = e.title.trim();
    if title.is_empty() {
        return format!("未命名实验 · {}", e.seq);
    }
    if duplicate {
        format!("{} · 实验 {}", title, e.seq)
    } else {
        title.into()
    }
}

// Only scale an evaluation if its unit is explicitly known and unambiguous.
pub fn raw_unit<'a>(db: &'a Db, ev: &EvalRecord) -> Option<&'a str> {
    let units = db
        .comparisons
        .values()
        .filter(|c| c.eval_ids().any(|i| i == &ev.eval_id))
        .map(|c| c.unit.as_str())
        .collect::<BTreeSet<_>>();
    if units.len() == 1 {
        units.first().copied().filter(|s| !s.is_empty())
    } else if units.is_empty() && ev.metric.ends_with("_pct") {
        Some("percent")
    } else {
        None
    }
}

pub struct Entry {
    pub id: Id,
    pub name: String,
    pub updated: i64,
    pub measured: bool,
}

pub fn index(db: &Db, search: &str) -> Vec<Entry> {
    let mut latest = std::collections::BTreeMap::new();
    let q = search.trim().to_lowercase();
    let mut matches = BTreeSet::new();
    for note in db.observations.values() {
        let found = !q.is_empty() && note.text.to_lowercase().contains(&q);
        for exp in &note.experiment_ids {
            let last = latest.entry(exp).or_insert(0);
            *last = (*last).max(note.created_at);
            if found {
                matches.insert(exp);
            }
        }
    }
    let mut items: Vec<_> = db.experiments.values().collect();
    items.sort_by_key(|e| (e.seq, &e.id));
    let mut counts = std::collections::BTreeMap::new();
    for item in &items {
        *counts.entry(item.title.trim()).or_insert(0usize) += 1;
    }
    items
        .into_iter()
        .filter_map(|e| {
            let name = display_name(e, counts[e.title.trim()] > 1);
            if !q.is_empty()
                && !matches.contains(&e.id)
                && !name.to_lowercase().contains(&q)
                && !e.purpose.to_lowercase().contains(&q)
                && !e.result.iter().any(|b| b.text.to_lowercase().contains(&q))
                && !experiment_measurements(db, &e.id)
                    .flat_map(|r| &r.evals)
                    .any(|v| v.metric.to_lowercase().contains(&q))
            {
                return None;
            }
            Some(Entry {
                id: e.id.clone(),
                name,
                updated: e.updated_at.max(*latest.get(&e.id).unwrap_or(&0)),
                measured: experiment_measurements(db, &e.id).any(|r| !r.evals.is_empty()),
            })
        })
        .collect()
}

pub struct Contrast {
    pub id: Id,
    pub title: String,
    pub metric: String,
    pub left: Vec<Id>,
    pub right: Vec<Id>,
    pub unit: String,
    pub detail: String,
    pub analysis: ComparisonAnalysis,
}

pub struct Measurement {
    pub run: Id,
    pub version: Id,
    pub role: RunRole,
    pub record: EvalRecord,
    pub unit: String,
    pub slice: String,
}

pub struct Sheet {
    pub id: Id,
    pub title: String,
    pub purpose: String,
    pub result: Vec<String>,
    pub design: Vec<String>,
    pub contrasts: Vec<Contrast>,
    pub measurements: Vec<Measurement>,
    pub observations: Vec<Observation>,
}

pub struct VersionGroup {
    pub id: Id,
    pub title: String,
    pub role: String,
    pub rows: Vec<Measurement>,
}
pub fn by_version(db: &Db, version: &str) -> Vec<VersionGroup> {
    relations::experiments(db, version)
        .into_iter()
        .map(|id| VersionGroup {
            title: experiment_name(db, &id),
            role: relations::participation(db, version, &id).unwrap_or_default(),
            rows: measurements(db, &id, Some(version)),
            id,
        })
        .collect()
}
pub fn measurements(db: &Db, id: &str, version: Option<&str>) -> Vec<Measurement> {
    let mut measurements = Vec::new();
    let mut runs: Vec<_> = db
        .links
        .runs_of(id)
        .filter_map(|(rid, role)| Some((role, db.runs.get(rid)?)))
        .collect();
    runs.retain(|(_, r)| version.is_none_or(|v| v == r.version_id));
    runs.sort_by_key(|(role, r)| (*role != RunRole::Treatment, *role, r.started_at, &r.id));
    for (role, r) in runs {
        for v in &r.evals {
            let slice = db
                .slices
                .get(&v.slice_id)
                .filter(|s| s.version == v.slice_version)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| format!("切片第 {} 版", v.slice_version));
            measurements.push(Measurement {
                run: r.id.clone(),
                version: r.version_id.clone(),
                role,
                record: v.clone(),
                unit: raw_unit(db, v).unwrap_or_default().into(),
                slice,
            });
        }
    }
    measurements
}
pub fn sheet(db: &Db, id: &str) -> Option<Sheet> {
    let e = db.experiments.get(id)?;
    let mut observations: Vec<_> = db
        .observations
        .values()
        .filter(|o| o.experiment_ids.contains(&e.id))
        .cloned()
        .collect();
    observations.sort_by_key(|o| std::cmp::Reverse((o.created_at, o.id.clone())));
    let contrasts = relations::metrics(db, id, None)
        .into_iter()
        .map(|c| {
            let versions = |side: &[Id]| {
                side.iter()
                    .filter_map(|ev| db.find_eval(ev))
                    .map(|(r, _)| r.version_id.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            };
            Contrast {
                id: c.id.clone(),
                title: c.title.clone(),
                metric: c
                    .left
                    .first()
                    .and_then(|id| db.find_eval(id))
                    .map(|(_, ev)| ev.metric.clone())
                    .unwrap_or_default(),
                left: versions(&c.left),
                right: versions(&c.right),
                unit: c.unit.clone(),
                analysis: c.analyze(db),
                detail: [&c.controlled, &c.coverage, &c.other_changes]
                    .into_iter()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
            }
        })
        .collect();
    let measurements = measurements(db, id, None);
    let paragraphs = |blocks: &[crate::Block]| {
        blocks
            .iter()
            .filter(|b| b.kind != crate::BlockKind::Code && !b.text.trim().is_empty())
            .map(|b| b.text.trim().to_owned())
            .collect()
    };
    Some(Sheet {
        id: e.id.clone(),
        title: experiment_name(db, id),
        purpose: e.purpose.trim().into(),
        result: paragraphs(&e.result),
        design: paragraphs(&e.design),
        contrasts,
        measurements,
        observations,
    })
}

/// Resolve again when saving. A stale UI selection must not move an observation
/// onto an unrelated experiment or silently discard the selected evidence.
pub fn record(
    db: &Db,
    experiment: &str,
    evidence: Option<&str>,
    text: &str,
) -> Result<Command, String> {
    let e = db
        .experiments
        .get(experiment)
        .ok_or("实验已移除，未保存观察")?;
    let mut o = Observation {
        id: new_id(Kind::Observation),
        text: text.trim().into(),
        created_at: now_ms(),
        experiment_ids: vec![e.id.clone()],
        ..Default::default()
    };
    if let Some(id) = evidence {
        let owns = if let Some(c) = db.comparisons.get(id) {
            relations::belongs(db, c, experiment)
        } else {
            db.find_eval(id)
                .is_some_and(|(r, _)| db.links.runs_of(experiment).any(|(rid, _)| rid == &r.id))
        };
        if !owns {
            return Err("所选结果已不属于这个实验，请重新选择".into());
        }
        o.evidence.push(id.into());
    }
    o.validate(db)?;
    Ok(Command::new(db, "记录实验观察", vec![Change::put(db, o)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notebook_version_only_shows_its_measurements() {
        let dir = crate::testutil::tmpdir("version_notebook");
        let (space, _) = crate::Store::init_space(&dir, "版本预览").unwrap();
        let (_, db) = crate::workspace::create_demo(&space).unwrap();
        let groups = by_version(&db, "mv_a1");
        assert!(groups
            .iter()
            .any(|g| g.id == "exp_distinguish" && !g.rows.is_empty()));
        assert!(groups
            .iter()
            .flat_map(|g| &g.rows)
            .all(|m| m.version == "mv_a1"));
        let planned = by_version(&db, "mv_b0");
        assert!(planned
            .iter()
            .any(|g| g.id == "exp_distinguish" && g.rows.is_empty()));
    }
    #[test]
    fn notebook_observation_is_scoped_persistent_and_undoable() {
        let dir = crate::testutil::tmpdir("notebook");
        let (space, _) = crate::Store::init_space(&dir, "笔记").unwrap();
        let (store, mut db) = crate::workspace::create_demo(&space).unwrap();
        let owner = db
            .experiments
            .keys()
            .find(|eid| !sheet(&db, eid).unwrap().measurements.is_empty())
            .unwrap()
            .clone();
        let key = sheet(&db, &owner).unwrap().measurements[0]
            .record
            .eval_id
            .clone();
        let other = db
            .experiments
            .keys()
            .find(|id| {
                !sheet(&db, id)
                    .unwrap()
                    .measurements
                    .iter()
                    .any(|m| m.record.eval_id == key)
            })
            .unwrap()
            .clone();
        assert!(record(&db, &other, Some(&key), "来自别处").is_err());
        assert!(record(&db, &owner, None, "   ").is_err());
        let mut h = crate::history::History::default();
        let before = db.observations.clone();
        let cmd = record(&db, &owner, Some(&key), "  重新复核样本 #008  ").unwrap();
        h.submit(&store, &mut db, cmd).unwrap();
        let d = store.load().unwrap().0;
        assert_eq!(index(&d, "复核样本 #008")[0].id, owner);
        assert!(sheet(&d, &owner)
            .unwrap()
            .observations
            .iter()
            .any(|o| o.evidence == [key.clone()] && o.text == "重新复核样本 #008"));
        assert!(!sheet(&d, &other)
            .unwrap()
            .observations
            .iter()
            .any(|o| o.text.contains("#008")));
        h.step(false, &store, &mut db).unwrap();
        assert_eq!(store.load().unwrap().0.observations, before);
    }
}
