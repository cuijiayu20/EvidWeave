use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    #[default]
    Compare,
    Trend,
    Evidence,
    Progress,
    Issues,
    Fields,
}
impl Tool {
    pub const ALL: [Self; 6] = [
        Self::Compare,
        Self::Trend,
        Self::Evidence,
        Self::Progress,
        Self::Issues,
        Self::Fields,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Compare => "结果比较",
            Self::Trend => "指标走势",
            Self::Evidence => "证据追踪",
            Self::Progress => "实验进度",
            Self::Issues => "失败样例汇总",
            Self::Fields => "属性表",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Compare => "并排核对结果与差值",
            Self::Trend => "连接同口径实验或比较记录",
            Self::Evidence => "核对判断和观察的直接依据",
            Self::Progress => "统计实测覆盖与待跑实验",
            Self::Issues => "按实验归集图像、文本、数字和损失",
            Self::Fields => "按属性名对齐自定义卡片",
        }
    }
}
impl Studio {
    pub fn tool(&self, id: &str) -> Tool {
        self.kinds.get(id).copied().unwrap_or_default()
    }
}
impl Library {
    /// Direct references plus typed ownership. Do not walk through neighbours.
    pub fn linked(&self, db: &Db, scope: &[Id]) -> BTreeMap<Id, BTreeSet<String>> {
        let active = match scope {
            [id] => self.scope_version(db, id, None),
            _ => None,
        };
        self.linked_in(db, scope, active.as_deref())
    }
    /// Resolve version context from the selected object, never by following an arbitrary neighbour.
    pub fn scope_version(&self, db: &Db, id: &str, active: Option<&str>) -> Option<Id> {
        use crate::card_library::Location;
        if db.versions.contains_key(id) {
            return Some(id.into());
        }
        let mut candidates = BTreeSet::new();
        let method = match self.graph.locations.get(id) {
            Some(Location::Step { map, node }) => db.method_maps.get(map).map(|m| (m, Some(node))),
            Some(Location::Component { versions }) => {
                candidates.extend(versions.iter().cloned());
                None
            }
            _ => db.method_maps.get(id).map(|m| (m, None)),
        };
        if let Some((m, node)) = method {
            candidates.extend(
                m.mappings
                    .iter()
                    .filter(|x| node.is_none_or(|n| n == &x.node_id))
                    .map(|x| x.version_id.clone()),
            );
            if candidates.is_empty() {
                if let Some(v) = &m.version_id {
                    candidates.insert(v.clone());
                } else {
                    candidates.extend(
                        db.versions
                            .values()
                            .filter(|v| v.method_map_id.as_ref() == Some(&m.id))
                            .map(|v| v.id.clone()),
                    );
                }
            }
        }
        if self.graph.computations.contains_key(id) {
            candidates.extend(
                self.graph
                    .versions
                    .iter()
                    .filter(|((a, b), _)| a == id || b == id)
                    .flat_map(|(_, vs)| vs.iter().cloned()),
            );
        }
        candidates.retain(|v| db.versions.contains_key(v));
        if let Some(v) = active {
            return candidates.contains(v).then(|| v.to_owned());
        }
        if candidates.len() == 1 {
            candidates.into_iter().next()
        } else {
            None
        }
    }
    /// Source versions for navigation. Using these as graph anchors would pull
    /// unrelated sibling experiments into a measurement's menu.
    pub fn source_versions(&self, db: &Db, id: &str, active: Option<&str>) -> BTreeSet<Id> {
        let mut out = BTreeSet::new();
        let mut collect = |key: &str, filter: Option<&str>| {
            if db.experiments.contains_key(key) {
                out.extend(
                    relations::versions(db, key)
                        .into_iter()
                        .filter(|v| filter.is_none_or(|w| w == v.as_str()))
                        .cloned(),
                );
            } else if db.comparisons.contains_key(key)
                || db.runs.contains_key(key)
                || matches!(
                    self.graph.locations.get(key),
                    Some(crate::card_library::Location::Eval { .. })
                )
            {
                out.extend(
                    relations::result_versions(db, key)
                        .into_keys()
                        .filter(|v| filter.is_none_or(|w| w == v.as_str()))
                        .cloned(),
                );
            } else if let Some(v) = self.scope_version(db, key, filter) {
                out.insert(v);
            }
        };
        if let Some(st) = db
            .project
            .as_ref()
            .map(|p| &p.studio)
            .filter(|s| s.functions.contains_key(id))
        {
            let scoped = st.comparison_versions.get(id);
            for input in &st.functions[id] {
                collect(
                    input,
                    scoped
                        .and_then(|v| v.get(input))
                        .map(String::as_str)
                        .or(active),
                );
            }
        } else {
            collect(id, active);
        }
        out
    }

    /// Preserve the originating result when opening a model. An unscoped model
    /// can open its declared root, never the first matching derivative.
    pub fn framework_version(&self, db: &Db, id: &str, active: Option<&str>) -> Option<Id> {
        if db.versions.contains_key(id) {
            return Some(id.to_owned());
        }
        let b = db.baselines.get(id)?;
        let valid = |key: &str| {
            db.versions
                .get(key)
                .is_some_and(|v| v.baseline_id.as_deref() == Some(id))
        };
        if let Some(key) = active.filter(|k| valid(k)) {
            return Some(key.to_owned());
        }
        if let Some(key) = b.root_version_id.as_ref().filter(|k| valid(k)) {
            return Some(key.clone());
        }
        let mut roots = db
            .versions
            .values()
            .filter(|v| v.parent_id.is_none() && valid(&v.id));
        let root = roots.next()?;
        roots.next().is_none().then(|| root.id.clone())
    }

    pub fn linked_in(
        &self,
        db: &Db,
        scope: &[Id],
        active: Option<&str>,
    ) -> BTreeMap<Id, BTreeSet<String>> {
        let mut out: BTreeMap<Id, BTreeSet<String>> = BTreeMap::new();
        let mut add = |key: &Id, why: &str| {
            if let Some(v) = active {
                if db.anomalies.get(key).is_some_and(|a|a.issue_version(db).is_none_or(|vid|vid!=v)) {return;}
                if db.versions.contains_key(key) && key != v {
                    return;
                }
                if db.experiments.contains_key(key) && relations::membership(db, v, key).is_none() {
                    return;
                }
            }
            if (scope.len() > 1 || !scope.contains(key)) && self.find(key).is_some() {
                out.entry(key.clone()).or_default().insert(why.into());
            }
        };
        let anchors = scope.iter().collect::<BTreeSet<_>>();
        for ((a, b), why) in &self.links {
            if let Some(v) = active {
                if self
                    .graph
                    .versions
                    .get(&(a.clone(), b.clone()))
                    .is_some_and(|vs| !vs.is_empty() && !vs.contains(v))
                {
                    continue;
                }
                if [a, b]
                    .iter()
                    .any(|k| db.versions.contains_key(*k) && k.as_str() != v)
                {
                    continue;
                }
            }
            if anchors.contains(a) {
                add(b, why);
            }
            if anchors.contains(b) {
                add(a, why);
            }
        }
        let mut versions = BTreeSet::new();
        for id in scope {
            for parent in self.tree.parents(id) {
                add(parent, "所属卡片");
            }
            for child in self.tree.children(id) {
                add(child, "子卡片");
            }
            if let Some(v) = db.anomalies.get(id).and_then(|a|a.issue_version(db)) {
                add(v,"实测版本");
                if let Some(model) = crate::derive::baseline_of_version(db,v) {add(&model.id,"实测模型");}
            }
            if self.find(id).is_some_and(|c| c.function) {
                for v in self.source_versions(db, id, active) {
                    add(&v, "输入版本");
                    if let Some(model) = crate::derive::baseline_of_version(db, &v) {
                        add(&model.id, "输入模型");
                    }
                }
            }
            for (version, side) in relations::result_versions(db, id) {
                if active.is_some_and(|v| v != version.as_str()) {
                    continue;
                }
                add(version, &format!("{side}版本"));
                if let Some(model) = crate::derive::baseline_of_version(db, version) {
                    add(&model.id, &format!("{side}模型"));
                }
            }
            if let Some((run, _)) = db.find_eval(id) {
                for eid in db
                    .experiments
                    .keys()
                    .filter(|e| relations::uses_run(db, e, &run.id))
                {
                    add(eid, "所属实验");
                }
            }
            if db.experiments.contains_key(id) {
                for v in relations::versions(db, id) {
                    add(v, "参与版本");
                    if active.is_none_or(|a| a == v.as_str()) {
                        if let Some(model) = crate::derive::baseline_of_version(db, v) {
                            add(&model.id, "参与模型");
                        }
                    }
                }
            }
            if let Some(v) = self.scope_version(db, id, active) {
                if let Some(model) = crate::derive::baseline_of_version(db, &v) {
                    add(&model.id, "所属模型");
                }
                versions.insert(v);
            }
        }
        for version in versions {
            for eid in relations::experiments(db, &version) {
                let status = match relations::usage(db, &version, &eid) {
                    Some(relations::Usage::Measured) => "本版实测",
                    Some(relations::Usage::Pending) => "等待评测",
                    Some(relations::Usage::Reference) => "仅供参考",
                    _ => "计划实验",
                };
                add(&eid, status);
            }
        }
        out
    }
}
fn sources(db: &Db, id: &Id) -> Vec<Id> {
    if let Some(v) = db.verdicts.get(id) {
        v.evidence.clone()
    } else if let Some(c) = db.claims.get(id) {
        c.verdict_ids.iter().chain(&c.figure_ids).cloned().collect()
    } else if let Some(o) = db.observations.get(id) {
        o.evidence.clone()
    } else if let Some(c) = db.comparisons.get(id) {
        c.eval_ids().cloned().collect()
    } else if db.experiments.contains_key(id) {
        relations::runs(db, id, None)
            .iter()
            .filter(|r| !r.evals.is_empty())
            .map(|r| r.id.clone())
            .collect()
    } else if let Some(r) = db.runs.get(id) {
        r.evals.iter().map(|e| e.eval_id.clone()).collect()
    } else if let Some((run, _)) = db.find_eval(id) {
        vec![run.id.clone()]
    } else {
        vec![]
    }
}
pub fn report(db: &Db, g: &Library, st: &Studio, id: &str) -> Table {
    if st.external_instances.contains_key(id) {
        return external::preview_table(db, st, id);
    }
    let kind = st.tool(id);
    let inputs = st.functions.get(id).map(Vec::as_slice).unwrap_or_default();
    if inputs.is_empty() {
        return Table {
            note: kind.hint().into(),
            ..Default::default()
        };
    }
    if kind == Tool::Compare || kind == Tool::Trend {
        let mut t = compare_scoped(db, g, st, inputs, st.comparison_versions.get(id));
        if kind == Tool::Trend {
            t.rows.truncate(t.aligned);
            t.note = if t.series.is_empty() {
                "需至少两组同口径、共用参照的实验或比较记录".into()
            } else {
                format!("按连线顺序 · {}", t.rows[0].0)
            };
        }
        return t;
    }
    let names = inputs
        .iter()
        .map(|id| {
            g.find(id)
                .map_or_else(|| "来源已移除".into(), |c| c.title.clone())
        })
        .collect();
    let mut t = Table {
        names,
        ..Default::default()
    };
    match kind {
        Tool::Fields => {
            let keys = inputs
                .iter()
                .filter_map(|id| st.documents.get(id))
                .flat_map(|d| d.properties.iter().map(|p| &p.0))
                .collect::<BTreeSet<_>>();
            for k in keys {
                t.rows.push((
                    k.clone(),
                    inputs
                        .iter()
                        .map(|id| {
                            st.documents
                                .get(id)
                                .and_then(|d| d.properties.iter().find(|(name, _)| name == k))
                                .map(|p| p.1.clone())
                                .unwrap_or_default()
                        })
                        .collect(),
                ));
            }
            t.note = if t.rows.is_empty() {
                "在输入卡的记录页添加自定义属性".into()
            } else {
                format!("{} 项属性 · 空白表示未记录", t.rows.len())
            };
        }
        Tool::Evidence => {
            let mut all = BTreeSet::new();
            let mut missing = 0;
            let mut values = Vec::new();
            for key in inputs {
                let ids = sources(db, key);
                if ids.is_empty() {
                    missing += 1;
                }
                all.extend(ids.iter().cloned());
                values.push(
                    ids.iter()
                        .map(|id| g.find(id).map_or("来源未定位", |c| c.title.as_str()))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            t.note = format!("{} 条直接依据 · {} 张未定位", all.len(), missing);
            t.rows.push(("已有依据".into(), values));
        }
        Tool::Progress | Tool::Issues => {
            let mut measured = 0;
            let mut total = 0;
            let mut stats = vec![];
            let mut details = vec![];
            let mut all = BTreeSet::new();
            for key in inputs {
                if kind==Tool::Progress && !db.experiments.contains_key(key) {
                    stats.push("非实验卡".into());
                    details.push(String::new());
                    continue;
                }
                total += 1;
                if kind == Tool::Progress {
                    let evals: usize = crate::derive::experiment_measurements(db, key)
                        .map(|r| r.evals.len())
                        .sum();
                    let coverage = crate::workbench::Coverage::of(db,key);
                    measured += usize::from(coverage.complete());
                    stats.push(crate::derive::experiment_status(db, key).label().into());
                    details.push(format!("{evals} 条评测 · {} 个计划版本待测",coverage.missing.len()));
                } else {
                    let rows = st.samples(db,key);
                    for a in &rows {
                        all.insert(&a.id);
                    }
                    stats.push(format!("{} 条", rows.len()));
                    details.push(
                        rows.iter()
                            .map(|a| {
                                format!(
                                    "{} · {}",
                                    a.issue_kind().label(),
                                    a.headline()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
            }
            t.note = if total == 0 {
                "请连接实验卡".into()
            } else if kind == Tool::Progress {
                format!(
                    "{measured} / {total} 项实验实测齐全 · {} 项待补测",
                    total - measured
                )
            } else {
                format!("{} 张来源卡 · {} 条去重样例", total, all.len())
            };
            t.rows.push((
                if kind == Tool::Progress {
                    "进度"
                } else {
                    "错误数"
                }
                .into(),
                stats,
            ));
            t.rows.push((
                if kind == Tool::Progress {
                    "评测"
                } else {
                    "明细"
                }
                .into(),
                details,
            ));
        }
        _ => {}
    }
    t
}
