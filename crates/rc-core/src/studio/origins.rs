//! Derive source attributes from evidence, never from neighbourhood proximity.
use super::*;

#[derive(Default)]
pub(super) struct Origin {
    pub experiments: BTreeSet<Id>,
    pub versions: BTreeMap<Id, BTreeSet<&'static str>>,
    pub evidence: BTreeSet<Id>,
    pub conditions: BTreeSet<String>,
}

pub(super) fn index(
    db: &Db,
    st: &Studio,
    links: &mut BTreeMap<(Id, Id), String>,
) -> BTreeMap<Id, Origin> {
    let mut index = BTreeMap::new();
    let mut findings = BTreeMap::<&Id, Vec<&Id>>::new();
    for o in db.observations.values() {
        for f in &o.findings {
            findings.entry(&f.phenomenon_id).or_default().push(&o.id);
        }
    }
    let keys = st
        .sources
        .keys()
        .chain(db.phenomena.keys())
        .chain(db.hypotheses.keys())
        .chain(db.observations.keys())
        .chain(db.verdicts.keys())
        .chain(db.claims.keys())
        .collect::<BTreeSet<_>>();
    for id in keys {
        let mut row = Origin::default();
        let mut pending = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(k) = pending.pop() {
            if !seen.insert(k) {
                continue;
            }
            if let Some(list) = st.sources.get(k) {
                pending.extend(list);
                if k == id {
                    row.evidence.extend(list.iter().cloned());
                }
            }
            if let Some(p) = db.phenomena.get(k) {
                row.conditions.insert(p.conditions.clone());
                if let Some(obs) = findings.get(k) {
                    for &key in obs {
                        pending.push(key);
                        row.evidence.insert(key.clone());
                    }
                }
            }
            if let Some(claim) = db.claims.get(k) {
                pending.extend(&claim.verdict_ids);
                row.evidence
                    .extend(claim.verdict_ids.iter().chain(&claim.figure_ids).cloned());
            }
            if let Some(o) = db.observations.get(k) {
                row.experiments.extend(o.experiment_ids.iter().cloned());
                row.conditions.insert(o.conditions.clone());
                pending.extend(&o.evidence);
                if k == id {
                    row.evidence.extend(o.evidence.iter().cloned());
                }
            }
            if let Some(v) = db.verdicts.get(k) {
                row.experiments.insert(v.experiment_id.clone());
                pending.extend(&v.evidence);
                row.conditions.insert(v.conditions.clone());
                if k == id {
                    row.evidence.extend(v.evidence.iter().cloned());
                }
            }
            if let Some(c) = db.comparisons.get(k) {
                row.experiments.extend(c.experiment_ids(db));
                row.conditions.insert(c.controlled.clone());
            }
            if let Some(a) = db.anomalies.get(k) {
                row.experiments.extend(a.owners(db).into_iter().cloned());
                if let Some(v) = a.issue_version(db) {
                    row.versions.entry(v.clone()).or_default().insert("样例");
                }
            }
            // Only expand an entire experiment if it was explicitly selected.
            if db.experiments.contains_key(k) {
                row.experiments.insert(k.clone());
                for (r, role) in db.links.runs_of(k) {
                    if let Some(run) = db.runs.get(r) {
                        row.versions
                            .entry(run.version_id.clone())
                            .or_default()
                            .insert(relations::role_name(role));
                    }
                }
            }
            if db.versions.contains_key(k) {
                row.versions.entry(k.clone()).or_default().insert("来源");
            }
            for (ver, role) in relations::result_versions(db, k) {
                row.versions.entry(ver.clone()).or_default().insert(role);
            }
        }
        row.experiments.extend(st.source_experiments(db, id));
        row.conditions.retain(|s| !s.trim().is_empty());
        for eid in &row.experiments {
            links
                .entry((eid.clone(), id.clone()))
                .or_insert_with(|| "来源实验".into());
        }
        for ver in row.versions.keys() {
            links
                .entry((ver.clone(), id.clone()))
                .or_insert_with(|| "证据版本".into());
            if let Some(model) = crate::derive::baseline_of_version(db, ver) {
                links
                    .entry((model.id.clone(), id.clone()))
                    .or_insert_with(|| "证据模型".into());
            }
        }
        index.insert(id.clone(), row);
    }
    index
}

impl Library {
    pub fn relation_properties(
        &self,
        db: &Db,
        id: &str,
        version: Option<&str>,
    ) -> BTreeMap<String, Vec<(Id, String, Vec<String>)>> {
        let mut groups = BTreeMap::<String, Vec<_>>::new();
        for (key, roles) in self.linked_in(db, &[id.to_owned()], version) {
            if let Some(face) = self.find(&key) {
                groups.entry(face.label.clone()).or_default().push((
                    key,
                    face.title.clone(),
                    roles.into_iter().collect(),
                ));
            }
        }
        groups
    }
}
