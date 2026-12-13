//! A method is a whole framework. This is a read-only projection, never an
//! inferred paper citation. Only explicit paper_ids create paper membership.
use super::{
    catalog::{key, step},
    *,
};
use crate::MethodMap;
use std::collections::BTreeSet;

#[derive(Debug, Clone)]
pub struct Framework {
    pub title: String,
    pub paper: Option<Id>,
    pub model: Option<Id>,
    pub maps: Vec<Id>,
    pub main: Id,
}

fn model_id<'a>(db: &'a Db, map: &'a MethodMap) -> Option<&'a Id> {
    map.baseline_id
        .as_ref()
        .or_else(|| {
            db.versions
                .get(map.version_id.as_ref()?)?
                .baseline_id
                .as_ref()
        })
        .filter(|id| db.baselines.contains_key(*id))
}

fn primary_rank(db: &Db, m: &MethodMap) -> (bool, bool, bool) {
    let v = m.version_id.as_ref().and_then(|v| db.versions.get(v));
    let label = v.and_then(|v| v.label.as_deref()).unwrap_or_default();
    // Titles only affect the initial view within a group, never membership.
    let full = [label, m.title.as_str()].iter().any(|s| {
        ["完整模型", "完整框架", "总体框架", "主框架", "完整方法"]
            .iter()
            .any(|t| s.trim().ends_with(t))
    });
    let root = model_id(db, m)
        .and_then(|b| db.baselines[b].root_version_id.as_ref())
        .is_some_and(|v| Some(v) == m.version_id.as_ref());
    (m.nodes.is_empty(), !full, !root)
}

pub fn frameworks(db: &Db, space: &Db) -> BTreeMap<Id, Framework> {
    let mut out = BTreeMap::<Id, Framework>::new();
    for m in db.method_maps.values() {
        let mut add = |scope: &str, id: &Id, title: String| {
            out.entry(key(&["framework", scope, id]))
                .or_insert_with(|| Framework {
                    title,
                    paper: (scope == "paper").then(|| id.clone()),
                    model: (scope == "model").then(|| id.clone()),
                    maps: vec![],
                    main: m.id.clone(),
                })
                .maps
                .push(m.id.clone());
        };
        let papers = m
            .paper_ids
            .iter()
            .map(|id| id.strip_prefix("space/").unwrap_or(id).to_owned())
            .filter(|id| !id.trim().is_empty())
            .collect::<BTreeSet<_>>();
        if !papers.is_empty() {
            for id in papers {
                let title = space
                    .papers
                    .get(&id)
                    .or_else(|| db.papers.get(&id))
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| m.title.clone());
                add("paper", &id, title);
            }
        } else if let Some(b) = model_id(db, m) {
            add("model", b, db.baselines[b].name.clone());
        } else if let Some(id) = m
            .solution_ids
            .first()
            .filter(|id| db.solutions.contains_key(*id))
        {
            add("solution", id, db.solutions[id].title.clone());
        } else {
            add("map", &m.id, m.title.clone());
        }
    }
    for group in out.values_mut() {
        group.maps.sort_by_key(|id| {
            let m = &db.method_maps[id];
            (
                m.version_id
                    .as_ref()
                    .and_then(|v| db.versions.get(v))
                    .map_or(m.created_at, |v| v.created_at),
                m.created_at,
            )
        });
        group.main = group
            .maps
            .iter()
            .min_by_key(|id| primary_rank(db, &db.method_maps[*id]))
            .unwrap()
            .clone();
        if group.model.is_some() {
            let m = &db.method_maps[&group.main];
            if let Some(label) = m
                .version_id
                .as_ref()
                .and_then(|id| db.versions.get(id))
                .and_then(|v| v.label.as_deref())
            {
                let name = label.rsplit("·").next().unwrap_or(label).trim();
                if let Some(name) = name
                    .strip_suffix("完整模型")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    group.title = name.to_string();
                }
            }
        }
    }
    out
}

impl CardLibrary {
    /// Use the shelf for browsing. Preserve all graph nodes for explicit links,
    /// older boards, source lookups and navigation inside a framework.
    pub fn library_ids(&self) -> Vec<&Id> {
        self.ordered()
            .into_iter()
            .filter(|id| {
                !self.issue_cards.contains_key(*id)
                    && (self.nodes[*id].kind != Kind::MethodMap || self.frameworks.contains_key(*id))
            })
            .collect()
    }
    pub(super) fn index_frameworks(&mut self, db: &Db, space: &Db) {
        let groups = frameworks(db, space);
        for (id, f) in &groups {
            let main = &db.method_maps[&f.main];
            let top = main.nodes.iter().filter(|n| n.parent_id.is_none()).count();
            let body = if top == 0 {
                "尚未绘制框架图".into()
            } else {
                format!("{}  ·  {top} 个顶层模块", main.title)
            };
            let scope = if f.paper.is_some() {
                "按论文"
            } else if f.model.is_some() {
                "按模型"
            } else {
                "独立框架"
            };
            let meta = format!("{scope}  ·  {} 张流程图", f.maps.len());
            self.nodes.insert(
                id.clone(),
                Entry {
                    kind: Kind::MethodMap,
                    label: "方法框架",
                    title: f.title.clone(),
                    body,
                    meta,
                    order: 0,
                },
            );
            if let Some(model) = &f.model {
                self.connect(model, id, "模型框架");
            }
            let mut terms = BTreeSet::new();
            for mid in &f.maps {
                self.connect(id, mid, "框架流程");
                let m = &db.method_maps[mid];
                terms.insert(m.title.clone());
                if let Some(v) = &m.version_id {
                    terms.insert(version_name(db, v));
                }
                if let Some(b) = model_id(db, m) {
                    terms.insert(db.baselines[b].name.clone());
                }
                for n in &m.nodes {
                    terms.insert(n.title.clone());
                    if !n.summary.is_empty() {
                        terms.insert(n.summary.clone());
                    }
                    if let Some(extra) = self.aliases.get(&step(mid, &n.id)) {
                        terms.extend(extra.iter().cloned());
                    }
                }
            }
            self.aliases.insert(id.clone(), terms);
        }
        self.frameworks = groups;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, workspace, Store};

    fn demo() -> (Db, Db) {
        let path = tmpdir("framework-shelf");
        let (space, _) = Store::init_space(&path, "框架").unwrap();
        let (_, db) = workspace::create_demo(&space).unwrap();
        let outer = space.load().unwrap().0;
        std::fs::remove_dir_all(path).unwrap();
        (db, outer)
    }

    #[test]
    fn each_paper_has_one_framework_even_with_shared_diagrams_and_duplicate_titles() {
        let (mut db, mut space) = demo();
        let mut paper = space.papers["paper_rag2024"].clone();
        paper.id = "paper_second".into();
        space.papers.insert(paper.id.clone(), paper.clone());
        let mut map = db.method_maps["mm_retrieval_flow"].clone();
        db.method_maps.clear();
        map.paper_ids = vec![
            "paper_rag2024".into(),
            "space/paper_rag2024".into(),
            paper.id.clone(),
        ];
        db.method_maps.insert(map.id.clone(), map.clone());
        map.id = "mm_second".into();
        map.paper_ids = vec!["space/paper_rag2024".into()];
        db.method_maps.insert(map.id.clone(), map);
        let g = CardLibrary::build_in(&db, &space);
        let shelf = g
            .library_ids()
            .into_iter()
            .filter(|id| g.nodes[*id].kind == Kind::MethodMap)
            .collect::<Vec<_>>();
        assert_eq!(shelf.len(), 2);
        for id in shelf {
            let f = &g.frameworks[id];
            assert_eq!(f.title, paper.title);
            let first = f.paper.as_deref() == Some("paper_rag2024");
            assert_eq!(f.maps.len(), if first { 2 } else { 1 });
            assert_eq!(g.neighbours[id].contains("mm_second"), first);
            assert!(g.neighbours["mm_retrieval_flow"].contains(id));
        }
    }

    #[test]
    fn model_fallback_preserves_every_version_step_and_implementation() {
        let (mut db, space) = demo();
        let mut base = db.method_maps["mm_retrieval_flow"].clone();
        db.method_maps.clear();
        base.paper_ids.clear();
        base.baseline_id = db.versions["mv_a0"].baseline_id.clone();
        base.version_id = Some("mv_a0".into());
        db.method_maps.insert(base.id.clone(), base.clone());
        let mut second = base.clone();
        second.id = "mm_variant".into();
        second.title = "分支 · 完整模型".into();
        second.version_id = Some("mv_a2".into());
        second.baseline_id = None;
        db.method_maps.insert(second.id.clone(), second.clone());
        let g = CardLibrary::build_in(&db, &space);
        assert_eq!(g.frameworks.len(), 1);
        let (id, f) = g.frameworks.iter().next().unwrap();
        assert!(f.paper.is_none());
        assert_eq!(f.main, second.id);
        assert_eq!(f.maps.len(), 2);
        assert_eq!(
            g.library_ids()
                .iter()
                .filter(|id| g.nodes[**id].kind == Kind::MethodMap)
                .count(),
            1
        );
        for m in [base, second] {
            assert_eq!(db.method_maps[&m.id], m);
            for node in &m.nodes {
                let sid = step(&m.id, &node.id);
                assert!(g.aliases[id].contains(&node.title));
                assert!(g.neighbours[&sid].contains(&m.id));
                assert!(
                    matches!(&g.locations[&sid],Location::Step{map,node:n} if map==&m.id && n==&node.id)
                );
                assert!(!g.neighbours[id].contains(&sid));
            }
            for mapping in &m.mappings {
                if let crate::ImplTarget::Component { lineage_id } = &mapping.target {
                    assert!(
                        g.versions[&(step(&m.id, &mapping.node_id), lineage_id.clone())]
                            .contains(&mapping.version_id)
                    );
                }
            }
        }
    }
}
