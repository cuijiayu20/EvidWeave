//! Canvas-specific lists use the same underlying objects, independent of navigation.
use super::*;
impl Library {
    /// A presentation filter only. It never adds edges or changes the saved board.
    pub fn palette(&self, scene: Scene, parent: Option<&str>) -> (&'static str, Vec<&Face>) {
        let owner = parent.and_then(|k| self.graph.nodes.get(k)).map(|n| n.kind);
        let native = parent.map(|p| self.tree.children(p)).unwrap_or_default();
        let (label, types): (&str, &[Kind]) = match owner {
            Some(Kind::Version | Kind::Lineage | Kind::ComputeGraph) => {
                ("组件", &[Kind::Lineage, Kind::ComputeGraph])
            }
            Some(Kind::Baseline) => ("版本", &[Kind::Version]),
            Some(Kind::Experiment) => (
                "实验材料",
                &[
                    Kind::Comparison,
                    Kind::Observation,
                    Kind::Run,
                    Kind::Verdict,
                    Kind::Anomaly,
                ],
            ),
            Some(Kind::Question | Kind::Hypothesis | Kind::Solution | Kind::Phenomenon) => (
                "研究线索",
                &[
                    Kind::Question,
                    Kind::Hypothesis,
                    Kind::Solution,
                    Kind::Phenomenon,
                    Kind::Experiment,
                    Kind::Observation,
                    Kind::Prediction,
                ],
            ),
            Some(Kind::Dataset) => ("数据切片", &[Kind::Slice]),
            Some(Kind::MethodMap) => ("流程节点", &[Kind::MethodMap, Kind::Lineage]),
            _ if parent.is_none() && scene == Scene::Lab => ("实验", &[Kind::Experiment]),
            _ => ("全部卡片", &[]),
        };
        let mut list = self
            .cards
            .iter()
            .filter(|c| {
                !c.function
                    && !parent.is_some_and(|p| self.tree.would_cycle(p, &c.id))
                    && (types.is_empty()
                        || native.contains(&c.id)
                        || self
                            .graph
                            .nodes
                            .get(&c.id)
                            .is_some_and(|n| types.contains(&n.kind)))
            })
            .collect::<Vec<_>>();
        if let Some(id) = parent {
            let connected = self
                .related(id)
                .into_iter()
                .map(|(c, _)| c.id.as_str())
                .collect::<BTreeSet<_>>();
            list.sort_by_key(|c| {
                if native.contains(&c.id) {
                    0
                } else if connected.contains(c.id.as_str()) {
                    1
                } else {
                    2
                }
            });
        }
        (label, list)
    }
}
impl Studio {
    /// Place a tool beside its selected sources, without relocating them.
    pub fn beside(&self, board: &BTreeMap<Id, Point>, ids: &[Id]) -> Point {
        let points = ids.iter().filter_map(|k| board.get(k));
        let x = points
            .clone()
            .map(|p| p.x + 364.)
            .reduce(f32::max)
            .unwrap_or(406.);
        let top = points.clone().map(|p| p.y).reduce(f32::min).unwrap_or(26.);
        let bottom = points.map(|p| p.y).reduce(f32::max).unwrap_or(top);
        let y = (top + bottom) * 0.5;
        for i in 0..=board.len() * 3 + 1 {
            let offset = if i % 2 == 0 {
                (i / 2) as f32
            } else {
                -(((i + 1) / 2) as f32)
            };
            let at = Point {
                x,
                y: y + offset * 238.,
            };
            if board.iter().all(|(key, p)| {
                let (w, h) = if self.functions.contains_key(key) {
                    (366., 232.)
                } else {
                    (315., 190.)
                };
                at.x >= p.x + w || p.x >= at.x + 366. || at.y >= p.y + h || p.y >= at.y + 232.
            }) {
                return at;
            }
        }
        layers::next_point(board, self, 0)
    }
}

impl Library {
    /// Resolve native properties on demand. No duplicate editable copies.
    pub fn attributes(&self, db: &Db, id: &str) -> Vec<(&'static str, String)> {
        use crate::card_library::{version_name, Location};
        let mut props = vec![];
        if let Some(v) = db.versions.get(id) {
            if let Some(parent) = &v.parent_id {
                props.push(("上个版本", version_name(db, parent)));
            }
            let change = v.changes_summary.join(" · ");
            if !change.is_empty() {
                props.push(("改动", change));
            }
            if let Some(s) = db.snapshot_of_version(id) {
                props.push(("组件", s.components.len().to_string()));
            }
        }
        match self.graph.locations.get(id) {
            Some(Location::Step { map, node }) => {
                let Some(m) = db.method_maps.get(map) else {
                    return props;
                };
                let Some(n) = m.nodes.iter().find(|n| &n.id == node) else {
                    return props;
                };
                props.push(("所属流程", m.title.clone()));
                props.push(("类型", n.kind.label().to_owned()));
                if let Some(parent) = n
                    .parent_id
                    .as_ref()
                    .and_then(|k| m.nodes.iter().find(|x| &x.id == k))
                {
                    props.push(("上层模块", parent.title.clone()));
                }
                for (label, input) in [("输入", true), ("输出", false)] {
                    let names = m
                        .edges
                        .iter()
                        .filter_map(|e| {
                            let (to, from) = if input {
                                (&e.to, &e.from)
                            } else {
                                (&e.from, &e.to)
                            };
                            if to != node {
                                return None;
                            }
                            m.nodes
                                .iter()
                                .find(|x| &x.id == from)
                                .map(|x| x.title.as_str())
                        })
                        .collect::<Vec<_>>();
                    if !names.is_empty() {
                        props.push((label, names.join("、")));
                    }
                }
            }
            Some(Location::Component { versions }) => {
                let names = versions
                    .iter()
                    .map(|k| version_name(db, k))
                    .collect::<Vec<_>>();
                props.push(("所在版本", names.join("、")));
            }
            _ => {}
        }
        props
    }
}
