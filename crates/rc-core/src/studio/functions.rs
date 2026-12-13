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
            Self::Issues => "错误汇总",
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
        let mut out: BTreeMap<Id, BTreeSet<String>> = BTreeMap::new();
        let mut add = |key: &Id, why: &str| {
            if (scope.len() > 1 || !scope.contains(key)) && self.find(key).is_some() {
                out.entry(key.clone()).or_default().insert(why.into());
            }
        };
        let anchors = scope.iter().collect::<BTreeSet<_>>();
        for ((a, b), why) in &self.links {
            if anchors.contains(a) {
                add(b, why);
            }
            if anchors.contains(b) {
                add(a, why);
            }
        }
        for id in scope {
            for parent in self.tree.parents(id) {
                add(parent, "所属卡片");
            }
            for child in self.tree.children(id) {
                add(child, "子卡片");
            }
            if db.experiments.contains_key(id) {
                for v in relations::versions(db, id) {
                    add(v, "参与版本");
                }
            }
            if db.versions.contains_key(id) {
                for exp in db
                    .experiments
                    .keys()
                    .filter(|e| relations::versions(db, e).contains(id))
                {
                    add(
                        exp,
                        if relations::runs(db, exp, Some(id)).is_empty() {
                            "计划实验"
                        } else {
                            "关联实验"
                        },
                    );
                }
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
    let kind = st.tool(id);
    let inputs = st.functions.get(id).map(Vec::as_slice).unwrap_or_default();
    if inputs.is_empty() {
        return Table {
            note: kind.hint().into(),
            ..Default::default()
        };
    }
    if kind == Tool::Compare || kind == Tool::Trend {
        let mut t = comparison(db, g, st, inputs);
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
                if !db.experiments.contains_key(key) {
                    stats.push("非实验卡".into());
                    details.push(String::new());
                    continue;
                }
                total += 1;
                if kind == Tool::Progress {
                    let evals: usize = crate::derive::experiment_measurements(db, key)
                        .map(|r| r.evals.len())
                        .sum();
                    measured += usize::from(evals > 0);
                    stats.push(crate::derive::experiment_status(db, key).label().into());
                    details.push(format!("{evals} 条评测"));
                } else {
                    let rows = db
                        .anomalies
                        .values()
                        .filter(|a| a.owners(db).contains(&key))
                        .collect::<Vec<_>>();
                    for a in &rows {
                        all.insert(&a.id);
                    }
                    stats.push(format!("{} 条", rows.len()));
                    details.push(
                        rows.iter()
                            .map(|a| {
                                format!(
                                    "{} · {}",
                                    a.issue.as_ref().map_or("图像", |i| i.kind.label()),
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
                    "{measured} / {total} 项实验有实测 · {} 项待测",
                    total - measured
                )
            } else {
                format!("{} 项实验 · {} 条去重错误", total, all.len())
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
