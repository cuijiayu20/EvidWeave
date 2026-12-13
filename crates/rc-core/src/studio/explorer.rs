//! Canvas-specific lists use the same underlying objects, independent of navigation.
use super::*;
impl Library {
    /// Categories are projections of the full library, independent of board placement.
    pub fn categories(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::new();
        for face in &self.cards {
            *counts.entry(face.label.as_str()).or_insert(0) += 1;
        }
        counts
    }

    /// Model identity, not its display name, defines a folder. Order revisions numerically.
    pub fn version_groups<'a>(db: &Db, cards: &[&'a Face]) -> Vec<(Option<Id>, Vec<&'a Face>)> {
        let mut groups: BTreeMap<Option<Id>, Vec<&Face>> = BTreeMap::new();
        for &card in cards {
            if let Some(v) = db.versions.get(&card.id) {
                let model = v
                    .baseline_id
                    .clone()
                    .filter(|k| db.baselines.contains_key(k));
                groups.entry(model).or_default().push(card);
            }
        }
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by_key(|(model, _)| {
            (
                model.is_none(),
                model.as_ref().map(|m| db.baselines[m].name.clone()),
            )
        });
        for (model, cards) in &mut groups {
            let numbers = model
                .as_deref()
                .map(|id| crate::version_numbers::numbers(db, id))
                .unwrap_or_default();
            cards.sort_by_key(|c| {
                (
                    !crate::version_numbers::is_model_root(db, &c.id),
                    numbers.get(c.id.as_str()).copied(),
                    db.versions[&c.id].created_at,
                )
            });
        }
        groups
    }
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
                    Kind::Phenomenon,
                    Kind::Claim,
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
            _ if parent.is_none() && scene == Scene::Reasoning => (
                "研究线索",
                &[
                    Kind::Question,
                    Kind::Hypothesis,
                    Kind::Solution,
                    Kind::Phenomenon,
                    Kind::Experiment,
                    Kind::Observation,
                    Kind::Prediction,
                    Kind::Verdict,
                    Kind::Claim,
                    Kind::Decision,
                ],
            ),
            _ if parent.is_none() && scene == Scene::Lab => (
                "实验与发现",
                &[
                    Kind::Experiment,
                    Kind::Anomaly,
                    Kind::Phenomenon,
                    Kind::Hypothesis,
                    Kind::Observation,
                    Kind::Claim,
                    Kind::Comparison,
                ],
            ),
            _ => ("全部卡片", &[]),
        };
        let mut list = self
            .cards
            .iter()
            .filter(|c| {
                !parent.is_some_and(|p| self.tree.would_cycle(p, &c.id))
                    && (types.is_empty()
                        || (scene == Scene::Lab
                            && (c.function || c.label.starts_with("自定 · ") || c.label == "组合"))
                        || native.contains(&c.id)
                        || (parent.is_none()
                            && scene == Scene::Reasoning
                            && self
                                .graph
                                .nodes
                                .get(&c.id)
                                .is_none_or(|n| crate::card_library::is_research(n.kind)))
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
    /// Keep separately recorded revisions distinct from a later annotation.
    pub fn code_trace(&self, db: &Db, id: &str) -> Vec<(&'static str, String)> {
        if !db.versions.contains_key(id) && !db.experiments.contains_key(id) {
            return Vec::new();
        }
        let doc = db.project.as_ref().and_then(|p| p.studio.documents.get(id));
        let version = db.versions.get(id);
        let mut rows = Vec::new();
        for field in TRACE_FIELDS {
            let annotation = doc
                .and_then(|d| d.properties.iter().find(|(k, _)| k == field))
                .map(|(_, value)| value.trim())
                .unwrap_or_default();
            let recorded = match (field, version) {
                ("Git 提交号", Some(v)) => v.commit.trim().to_owned(),
                ("改动说明", Some(v)) => v.changes_summary.join("；"),
                _ => String::new(),
            };
            let value = match (recorded.is_empty(), annotation.is_empty()) {
                (true, true) => "未记录".to_string(),
                (false, true) => recorded,
                (false, false) if annotation != recorded => {
                    format!("原始记录 {recorded} · 补充 {annotation}")
                }
                _ => annotation.to_string(),
            };
            rows.push((field, value));
        }
        if let Some(v) = version {
            if v.dirty {
                rows.push(("工作区", "含未提交改动，提交号不能完整复现".into()));
            }
            if let Some(diff) = v.diff_hash.as_ref().filter(|s| !s.is_empty()) {
                rows.push(("差异哈希", diff.clone()));
            }
            if !v.fingerprint.is_empty() {
                rows.push(("版本指纹", v.fingerprint.clone()));
            }
            if let Some(snapshot) = db.snapshot_of_version(id) {
                let refs = snapshot
                    .components
                    .iter()
                    .filter_map(|c| c.code_ref.as_ref())
                    .map(|r| {
                        format!(
                            "{} @ {} · {}:{} {}",
                            r.repo, r.commit, r.file, r.line, r.symbol
                        )
                    })
                    .collect::<BTreeSet<_>>();
                rows.extend(refs.into_iter().map(|r| ("组件源码", r)));
            }
        }
        rows
    }

    /// Resolve native properties on demand. No duplicate editable copies.
    pub fn attributes(&self, db: &Db, id: &str) -> Vec<(&'static str, String)> {
        use crate::card_library::{version_name, Location};
        let mut props = vec![];
        for (version, side) in relations::result_versions(db, id) {
            let (model_label, version_label) = match side {
                "参照" => ("参照模型", "参照版本"),
                "实测" => ("实测模型", "实测版本"),
                _ => ("模型", "模型版本"),
            };
            let model = crate::derive::baseline_of_version(db, version)
                .map_or("未关联模型", |m| m.name.as_str());
            props.push((model_label, model.to_owned()));
            props.push((version_label, version_name(db, version)));
        }
        if self.find(id).is_some_and(|c| c.function) {
            for ver in self.source_versions(db, id, None) {
                let name = crate::derive::baseline_of_version(db, &ver)
                    .map_or("未关联模型", |m| m.name.as_str());
                props.push(("输入版本", format!("{} · {}", name, version_name(db, &ver))));
            }
        }
        if let Some(v) = db.versions.get(id) {
            if let Some(model) = crate::derive::baseline_of_version(db, id) {
                props.push(("模型", model.name.clone()));
            }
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
            Some(Location::Eval { run }) => {
                if let Some((_, ev)) = db.find_eval(id).filter(|(r, _)| &r.id == run) {
                    props.push(("评测指标", ev.metric.clone()));
                    props.push((
                        "实测值",
                        super::display(
                            ev.value,
                            crate::notebook::raw_unit(db, ev).unwrap_or_default(),
                        ),
                    ));
                    if let Some(slice) = db
                        .slices
                        .get(&ev.slice_id)
                        .filter(|s| s.version == ev.slice_version)
                    {
                        props.push(("数据切片", slice.name.clone()));
                    }
                    if ev.sample_count != 0 {
                        props.push(("样本数", ev.sample_count.to_string()));
                    }
                    props.push(("评测条件", ev.protocol.clone()));
                    props.push(("评测脚本", ev.eval_script_version.clone()));
                }
            }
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
        if let Some(e) = db.experiments.get(id) {
            props.push(("目标", e.purpose.clone()));
            props.push((
                "设计",
                e.design
                    .iter()
                    .map(|b| b.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            ));
            props.push((
                "结果摘要",
                e.result.first().map(|b| b.text.clone()).unwrap_or_default(),
            ));
        }
        if let Some(q) = db.questions.get(id) {
            props.push(("状态", if q.closed { "已关闭" } else { "开放" }.into()));
        }
        if let Some(h) = db.hypotheses.get(id) {
            props.extend([
                ("假设内容", h.statement.clone()),
                ("假设类型", h.kind.label().into()),
                ("提出方式", h.origin.label().into()),
            ]);
        }
        if let Some(p) = db.phenomena.get(id) {
            props.extend([
                ("现象描述", p.statement.clone()),
                ("适用边界", p.boundary.clone()),
                ("判断依据", p.novelty_basis.clone()),
            ]);
        }
        if let Some(origin) = self.origins.get(id) {
            props.push((
                "适用条件",
                origin
                    .conditions
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" · "),
            ));
        }
        if let Some(s) = db.solutions.get(id) {
            props.extend([
                ("目标", s.intent.clone()),
                ("机制", s.mechanism.clone()),
                ("预期效果", s.expected_effect.clone()),
            ]);
        }
        if let Some(p) = db.predictions.get(id) {
            props.extend([
                ("预测对象", p.target.clone()),
                ("预期表现", p.expected.clone()),
                ("适用条件", p.conditions.clone()),
            ]);
        }
        if let Some(o) = db.observations.get(id) {
            props.extend([("观察内容", o.text.clone()), ("出处", o.source.clone())]);
        }
        if let Some(c) = db.claims.get(id) {
            props.extend([("结论", c.statement.clone()), ("适用范围", c.scope.clone())]);
        }
        if let Some(c) = db.comparisons.get(id) {
            props.extend([
                ("控制条件", c.controlled.clone()),
                ("样本覆盖", c.coverage.clone()),
                ("其他改动", c.other_changes.clone()),
                ("单位", c.unit.clone()),
            ]);
        }
        if let Some(d) = db.decisions.get(id) {
            props.extend([("决策", d.chose.clone()), ("当时依据", d.reason.clone())]);
        }
        if let Some(a) = db.anomalies.get(id) {
            props.extend([
                ("样例编号", a.sample_key.clone()),
                ("异常描述", a.description.clone()),
                ("适用条件", a.conditions.clone()),
            ]);
        }
        for (name, value) in &mut props {
            if value.trim().is_empty() {
                *value = db
                    .project
                    .as_ref()
                    .and_then(|p| p.studio.documents.get(id))
                    .and_then(|d| {
                        d.properties
                            .iter()
                            .find(|(k, v)| k == *name && !v.trim().is_empty())
                    })
                    .map_or_else(|| "未记录".into(), |(_, v)| v.clone());
            }
        }
        props
    }
}

/// Membership is deduplicated by experiment. The same placement may appear on many boards.
pub fn experiment_view(
    db: &Db,
    model: Option<&str>,
    version: Option<&str>,
    query: &str,
) -> Vec<(Id, Vec<Id>)> {
    crate::notebook::index(db, query)
        .into_iter()
        .filter_map(|e| {
            let mut versions = crate::card_library::relations::versions(db, &e.id)
                .into_iter()
                .filter(|v| {
                    version.is_none_or(|id| id == v.as_str())
                        && model.is_none_or(|id| {
                            db.versions.get(*v).and_then(|v| v.baseline_id.as_deref()) == Some(id)
                        })
                })
                .cloned()
                .collect::<Vec<_>>();
            versions.sort_by_key(|v| db.versions.get(v).map(|v| v.created_at));
            if (model.is_some() || version.is_some()) && versions.is_empty() {
                return None;
            }
            Some((e.id, versions))
        })
        .collect()
}
