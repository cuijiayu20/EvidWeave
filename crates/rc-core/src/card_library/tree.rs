//! Typed tree rows shared by clients. Only explicit uses and plans identify
//! participants. A shared component cannot create a version membership.
use super::relations::{runs, versions};
use crate::{BaselineComponent, Db, Id, ModelVersion, Role, Run, RunRole};
use std::collections::{BTreeMap, BTreeSet};

pub struct Participant<'a> {
    pub version: &'a str,
    pub runs: Vec<(RunRole, &'a Run)>,
    pub roles: BTreeSet<RunRole>,
}

pub fn participants<'a>(db: &'a Db, id: &'a str) -> Vec<Participant<'a>> {
    let mut by_version = BTreeMap::<&str, Vec<(RunRole, &Run)>>::new();
    for (rid, role) in db.links.runs_of(id) {
        if let Some(run) = db.runs.get(rid) {
            by_version
                .entry(&run.version_id)
                .or_default()
                .push((role, run));
        }
    }
    for id in db.links.targets(id, Role::Plans) {
        by_version.entry(id).or_default();
    }
    let mut entries = by_version.into_iter().collect::<Vec<_>>();
    entries.sort_by_key(|(id, rs)| (rs.is_empty(), rs.iter().map(|(r, _)| *r).min(), *id));
    entries
        .into_iter()
        .map(|(version, mut runs)| {
            runs.sort_by_key(|(_, r)| (r.started_at, &r.id));
            Participant {
                version,
                roles: runs.iter().map(|(role, _)| *role).collect(),
                runs,
            }
        })
        .collect()
}

/// An explicit component may have no participating version. In that case
/// return a standalone card, never use the newest unrelated version as its owner.
pub struct ComponentRow<'a> {
    pub lineage: &'a Id,
    pub title: &'a str,
    pub owners: Vec<&'a ModelVersion>,
}

pub fn components<'a>(db: &'a Db, id: &'a str) -> Vec<ComponentRow<'a>> {
    let measured = runs(db, id, None)
        .into_iter()
        .map(|r| &r.version_id)
        .collect::<BTreeSet<_>>();
    let mut candidates = versions(db, id)
        .into_iter()
        .filter_map(|v| db.versions.get(v))
        .collect::<Vec<_>>();
    candidates.sort_by_key(|v| {
        (
            !measured.contains(&v.id),
            std::cmp::Reverse(v.created_at),
            &v.id,
        )
    });
    db.links
        .targets(id, Role::Investigates)
        .filter_map(|lin| {
            let mut owners = vec![];
            let mut title = None;
            for v in &candidates {
                if let Some(c) = db
                    .snapshot_of_version(&v.id)
                    .and_then(|s| s.components.iter().find(|c| &c.lineage_id == lin))
                {
                    owners.push(*v);
                    title.get_or_insert(c.title.as_str());
                }
            }
            let title =
                title.or_else(|| component(db, lin, None).map(|(_, c)| c.title.as_str()))?;
            Some(ComponentRow {
                lineage: lin,
                title,
                owners,
            })
        })
        .collect()
}

pub fn component<'a>(
    db: &'a Db,
    lin: &str,
    preferred: Option<&str>,
) -> Option<(&'a ModelVersion, &'a BaselineComponent)> {
    db.versions
        .values()
        .filter(|v| preferred.is_none_or(|p| v.id == p))
        .filter_map(|v| {
            db.snapshot_of_version(&v.id)?
                .components
                .iter()
                .find(|c| c.lineage_id == lin)
                .map(|c| (v, c))
        })
        .max_by_key(|(v, _)| v.created_at)
}

pub struct ExperimentTarget<'a> {
    pub id: &'a Id,
    pub components: Vec<(&'a Id, BTreeSet<&'a Id>)>,
}

pub fn targets<'a>(db: &'a Db, id: &'a str) -> Vec<ExperimentTarget<'a>> {
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    let measured = runs(db, id, None);
    for role in [Role::Addresses, Role::Tests, Role::Retests, Role::Measures] {
        for target in db.links.targets(id, role) {
            if !seen.insert(target) {
                continue;
            }
            let mut components = vec![];
            if role == Role::Addresses {
                for lin in db.links.targets(target, Role::Concerns) {
                    let owners = measured
                        .iter()
                        .map(|r| &r.version_id)
                        .filter(|vid| {
                            db.snapshot_of_version(vid)
                                .is_some_and(|s| s.components.iter().any(|c| &c.lineage_id == lin))
                        })
                        .collect();
                    components.push((lin, owners));
                }
            }
            result.push(ExperimentTarget {
                id: target,
                components,
            });
        }
    }
    result
}

pub fn question_links<'a>(db: &'a Db, id: &'a str) -> Vec<(&'a Id, Option<Role>)> {
    let mut out = vec![];
    out.extend(db.links.sources(id, Role::Addresses).map(|i| (i, None)));
    for r in [Role::SourcedFrom, Role::Targets, Role::Concerns] {
        out.extend(db.links.targets(id, r).map(|i| (i, Some(r))));
    }
    for r in [Role::Solves, Role::Answers] {
        out.extend(db.links.sources(id, r).map(|i| (i, None)));
    }
    out
}

/// Editing offers all lineages, including unused ones. This is a catalogue
/// of possible choices, never a list of an experiment's existing links.
pub fn component_choices<'a>(db: &'a Db, e: &'a str) -> Vec<ComponentRow<'a>> {
    let measured = runs(db, e, None)
        .into_iter()
        .map(|r| &r.version_id)
        .collect::<BTreeSet<_>>();
    let involved = versions(db, e);
    let mut choices = db
        .versions
        .values()
        .filter(|v| v.baseline_id.is_some())
        .collect::<Vec<_>>();
    choices.sort_by_key(|v| {
        (
            !measured.contains(&v.id),
            !involved.contains(&v.id),
            std::cmp::Reverse(v.created_at),
            &v.id,
        )
    });
    let mut rows: Vec<ComponentRow<'a>> = Vec::new();
    let mut index = BTreeMap::new();
    for v in choices {
        let Some(snapshot) = db.snapshot_of_version(&v.id) else {
            continue;
        };
        for c in &snapshot.components {
            let i = *index.entry(&c.lineage_id).or_insert_with(|| {
                rows.push(ComponentRow {
                    lineage: &c.lineage_id,
                    title: &c.title,
                    owners: vec![],
                });
                rows.len() - 1
            });
            rows[i].owners.push(v);
        }
    }
    rows
}

/// Count experiments, not runs, so repeats cannot bias the default
/// component catalogue toward a frequently reused comparison baseline.
pub fn version_usage(db: &Db) -> BTreeMap<&str, (usize, usize)> {
    let mut counts = BTreeMap::<&str, (usize, usize)>::new();
    for e in db.experiments.keys() {
        for p in participants(db, e)
            .into_iter()
            .filter(|p| !p.runs.is_empty())
        {
            let row = counts.entry(p.version).or_default();
            row.0 += usize::from(p.roles.contains(&RunRole::Treatment));
            row.1 += 1;
        }
    }
    counts
}
