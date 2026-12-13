//! Project-specific projections of evidence, methods, implementations and history.
//! One component card per lineage. Historical snapshots supply version-specific data,
//! never additional identities. Names are neither keys nor evidence of equivalence.
use super::*;
use crate::{CodeRef, ImplTarget, RunRole};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub enum Location {
    Step { map: Id, node: Id },
    Component { versions: Vec<Id> },
    Eval { run: Id },
}

pub(super) fn key(parts: &[&str]) -> Id {
    // Length prefixes also distinguish keys containing punctuation in legacy imports.
    let mut out = String::from("@");
    for part in parts {
        out.push_str(&format!("{}#{part}", part.len()));
    }
    out
}
pub(super) fn step(map: &str, node: &str) -> Id {
    key(&["step", map, node])
}
pub fn version_name(db: &Db, id: &str) -> String {
    let Some(v) = db.versions.get(id) else {
        return "未命名版本".into();
    };
    v.label
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            v.baseline_id
                .as_ref()
                .and_then(|b| db.baselines.get(b))
                .map(|b| b.name.as_str())
        })
        .unwrap_or("未命名版本")
        .to_owned()
}
fn run_name(db: &Db, r: &crate::Run) -> String {
    r.params
        .get("record_title")
        .and_then(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let version = version_name(db, &r.version_id);
            if r.params.get("seed_recorded").and_then(|v| v.as_bool()) == Some(false) {
                format!("{version} · 种子未记录")
            } else {
                format!("{version} · 种子 {}", r.seed)
            }
        })
}

impl CardLibrary {
    pub(crate) fn add(
        &mut self,
        id: &Id,
        kind: Kind,
        label: &'static str,
        title: &str,
        body: &str,
        meta: &str,
    ) {
        self.nodes.entry(id.clone()).or_insert_with(|| Entry {
            kind,
            label,
            title: if title.trim().is_empty() {
                label.into()
            } else {
                title.into()
            },
            body: body.into(),
            meta: meta.into(),
            order: 0,
        });
    }
    pub(super) fn in_version(&mut self, a: &Id, b: &Id, label: &str, version: &Id) {
        self.connect(a, b, label);
        if self.edges.contains_key(&(a.clone(), b.clone())) {
            self.versions
                .entry((a.clone(), b.clone()))
                .or_default()
                .insert(version.clone());
        }
    }
    fn code(&mut self, from: &Id, c: &CodeRef, version: Option<&Id>) {
        if c.file.is_empty() {
            return;
        }
        let id = if c.symbol.is_empty() {
            key(&["line", &c.repo, &c.commit, &c.file, &c.line.to_string()])
        } else {
            key(&["code", &c.repo, &c.commit, &c.file, &c.symbol])
        };
        let title = if c.symbol.is_empty() {
            &c.file
        } else {
            &c.symbol
        };
        self.add(
            &id,
            Kind::ComputeGraph,
            "源码实现",
            title,
            &format!("{} · 第 {} 行", c.file, c.line),
            &c.repo,
        );
        if let Some(v) = version {
            self.in_version(from, &id, "源码定位", v);
        } else {
            self.connect(from, &id, "源码定位");
        }
    }

    pub(super) fn shared_papers(&mut self, db: &Db, space: &Db) {
        let Some(project) = &db.project else { return };
        for p in space.papers.values() {
            self.add(&p.id, Kind::Paper, "论文", &p.title, &p.idea, &p.authors);
        }
        let prefix = format!("{}/", project.id);
        let local = |id: &str| {
            id.strip_prefix(&prefix)
                .or_else(|| id.strip_prefix("space/"))
                .unwrap_or(id)
                .to_owned()
        };
        for l in space.links.iter().filter(|l| {
            space.papers.contains_key(&local(&l.from)) || space.papers.contains_key(&local(&l.to))
        }) {
            let a = local(&l.from);
            let b = local(&l.to);
            if (space.papers.contains_key(&a) || l.from.starts_with(&prefix))
                && (space.papers.contains_key(&b) || l.to.starts_with(&prefix))
            {
                self.connect(&a, &b, l.role.label());
            }
        }
    }
    pub(super) fn catalog(&mut self, db: &Db) {
        for m in db.materials.values() {
            self.add(
                &m.id,
                Kind::Material,
                "来源材料",
                m.path.rsplit('/').next().unwrap_or("材料"),
                &m.path,
                "",
            );
        }
        for p in db.papers.values() {
            self.add(&p.id, Kind::Paper, "论文", &p.title, &p.idea, &p.authors);
        }
        for p in db.phenomena.values() {
            if let Some(source) = &p.source_ref {
                self.connect(&source.material_id, &p.id, "原始出处");
            }
            if let Some(quote) = &p.source_quote {
                if !quote.is_empty() {
                    let id = key(&["excerpt", &p.id]);
                    self.add(&id, Kind::Material, "原文摘录", quote, "", "");
                    self.connect(&id, &p.id, "发现来源");
                }
            }
        }
        for c in db.criteria.values() {
            self.add(
                &c.id,
                Kind::Criterion,
                "判据",
                &c.title,
                &c.math_layer,
                &c.applicable_conditions,
            );
        }
        for b in db.baselines.values() {
            self.add(&b.id, Kind::Baseline, "模型", &b.name, &b.summary, "");
            for report in &b.reported_metrics {
                let key = crate::research::report_id(&b.id, report);
                self.add(
                    &key,
                    Kind::Material,
                    "论文报告值",
                    &format!("{} · {}  {}", b.name, report.metric, report.value.value),
                    &report.slice_label,
                    "",
                );
                self.connect(&b.id, &key, "论文报告值");
            }
        }
        for v in db.versions.values() {
            self.add(
                &v.id,
                Kind::Version,
                "模型版本",
                &version_name(db, &v.id),
                &v.note,
                &v.changes_summary.join(" · "),
            );
            if let Some(model) = &v.baseline_id {
                self.connect(model, &v.id, "模型版本");
            }
        }
        for v in db.versions.values() {
            if let Some(parent) = &v.parent_id {
                self.connect(parent, &v.id, "派生版本");
            }
            for borrowed in &v.borrows_from {
                self.connect(&borrowed.version_id, &v.id, "借用来源");
            }
            for change in &v.planned_changes {
                if let Some(source) = &change.source {
                    self.connect(&source.material_id, &v.id, "改动来源");
                }
            }
        }
        self.methods(db);
        self.results(db);
        self.history(db);
    }

    fn methods(&mut self, db: &Db) {
        for graph in db.graphs.values() {
            let owner=self.nodes.get(&graph.card_id).map(|c|c.title.clone()).unwrap_or_else(||"历史结构".into());
            self.add(&graph.id,Kind::ComputeGraph,"计算图",&owner,"","历史记录");
            self.connect(&graph.card_id,&graph.id,"计算图");
            self.computations.insert(graph.id.clone(),crate::studio::flow::Flow::snapshot(&graph.nodes,&graph.edges));
        }
        let mut versions = db.versions.values().collect::<Vec<_>>();
        versions.sort_by_key(|v| v.created_at);
        for v in versions {
            let Some(snapshot) = db.snapshot_of_version(&v.id) else {
                continue;
            };
            for c in &snapshot.components {
                let id = &c.lineage_id;
                let label = if c.parent_lineage_id.is_some() {
                    "子模块"
                } else {
                    "实际组件"
                };
                let note = db
                    .lineages
                    .get(id)
                    .map(|l| l.note.as_str())
                    .unwrap_or_default();
                self.add(
                    id,
                    Kind::Lineage,
                    label,
                    &c.title,
                    note,
                    c.component_type.as_deref().unwrap_or_default(),
                );
                let owner =
                    self.locations
                        .entry(id.clone())
                        .or_insert_with(|| Location::Component {
                            versions: Vec::new(),
                        });
                if let Location::Component { versions } = owner {
                    if versions.last() != Some(&v.id) {
                        versions.push(v.id.clone());
                    }
                }
                if self.nodes[id].title != c.title {
                    self.aliases
                        .entry(id.clone())
                        .or_default()
                        .insert(c.title.clone());
                }
                self.connect(&v.id, id, "结构快照");
                if let Some(code) = &c.code_ref {
                    self.code(id, code, Some(&v.id));
                }
            }
            for c in &snapshot.components {
                if let Some(parent) = &c.parent_lineage_id {
                    self.in_version(parent, &c.lineage_id, "子模块", &v.id);
                }
            }
            for e in &snapshot.edges {
                self.in_version(&e.from_lin, &e.to_lin, "组件信息流", &v.id);
            }
            for graph in &snapshot.graphs {
                let flow=crate::studio::flow::Flow::snapshot(&graph.nodes,&graph.edges);
                let mut id = key(&["graph", &graph.lineage_id, &graph.id]);
                // Keep existing ids for unchanged graphs. Separate reused keys when topology changed.
                if self.computations.get(&id).is_some_and(|prior|prior!=&flow){
                    id=key(&["graph",&graph.lineage_id,&graph.id,&snapshot.id]);
                }
                let part_id = graph.lineage_id.clone();
                let name = self
                    .nodes
                    .get(&part_id)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| "计算图".into());
                self.add(&id, Kind::ComputeGraph, "计算图", &name, "", "");
                self.computations.insert(id.clone(),flow);
                self.in_version(&part_id, &id, "计算图", &v.id);
                self.in_version(&v.id,&id,"版本计算图",&v.id);
                let op = |n: &str| key(&["op", &graph.lineage_id, &graph.id, n]);
                for n in &graph.nodes {
                    let node = op(&n.id);
                    self.add(&node, Kind::ComputeGraph, "算子", &n.op, &name, "");
                    self.in_version(&id, &node, "算子", &v.id);
                    if let Some(code) = &n.code_ref {
                        self.code(&node, code, Some(&v.id));
                    }
                }
                for (a, b) in &graph.edges {
                    self.in_version(&op(a), &op(b), "计算依赖", &v.id);
                }
                for trace in db.traces.values().filter(|t| {
                    t.graph_id == graph.id
                        && db.runs.get(&t.run_id).is_some_and(|r| r.version_id == v.id)
                }) {
                    self.add(
                        &trace.id,
                        Kind::Trace,
                        "运行轨迹",
                        &trace.target,
                        &trace.summary,
                        &trace.sample_key,
                    );
                    self.connect(&id, &trace.id, "运行轨迹");
                    for n in trace.node_stats.keys() {
                        self.connect(&op(n), &trace.id, "实测轨迹");
                    }
                }
            }
        }
        for v in db.versions.values() {
            for b in &v.borrows_from {
                for lin in &b.lineage_ids {
                    self.in_version(lin, &v.id, "借用组件", &b.version_id);
                }
            }
        }
        for map in db.method_maps.values() {
            self.add(&map.id, Kind::MethodMap, "方法流程", &map.title, "", "");
            if let Some(v) = &map.version_id {
                self.connect(&map.id, v, "对应版本");
            }
            if let Some(b) = &map.baseline_id {
                self.connect(&map.id, b, "对应模型");
            }
            for paper in &map.paper_ids {
                self.connect(
                    &paper.trim_start_matches("space/").to_owned(),
                    &map.id,
                    "论文方法",
                );
            }
            for solution in &map.solution_ids {
                self.connect(solution, &map.id, "方案流程");
            }
            let node = |n: &str| step(&map.id, n);
            for n in &map.nodes {
                let id = node(&n.id);
                self.add(
                    &id,
                    Kind::MethodMap,
                    n.kind.label(),
                    &n.title,
                    &n.summary,
                    &map.title,
                );
                self.locations.insert(
                    id.clone(),
                    Location::Step {
                        map: map.id.clone(),
                        node: n.id.clone(),
                    },
                );
                self.connect(&map.id, &id, "流程节点");
                if let Some(c) = &n.code_ref {
                    self.code(&id, c, map.version_id.as_ref());
                }
                if let Some(source) = &n.source_ref {
                    self.connect(&source.material_id, &id, "设计来源");
                }
            }
            for n in &map.nodes {
                if let Some(parent) = &n.parent_id {
                    self.connect(&node(parent), &node(&n.id), "子流程");
                }
            }
            for e in &map.edges {
                let label = if e.is_loop {
                    "循环"
                } else if e.condition.is_some() {
                    "条件分支"
                } else {
                    "信息流"
                };
                self.connect(&node(&e.from), &node(&e.to), label);
                if let Some(caption)=e.label.as_deref().filter(|s|!s.trim().is_empty()) {
                    self.connect(&node(&e.from), &node(&e.to), caption);
                }
            }
            for mapping in &map.mappings {
                let id = node(&mapping.node_id);
                self.connect(&id, &mapping.version_id, "映射版本");
                match &mapping.target {
                    ImplTarget::Component { lineage_id } => {
                        self.in_version(&id, lineage_id, "实际组件", &mapping.version_id)
                    }
                    ImplTarget::Code { code_ref } => {
                        self.code(&id, code_ref, Some(&mapping.version_id))
                    }
                    target => {
                        let (label, name, note) = match target {
                            ImplTarget::Script { path, detail } => ("脚本", path, detail),
                            ImplTarget::Service { endpoint, detail } => ("服务", endpoint, detail),
                            _ => unreachable!(),
                        };
                        let endpoint = key(&[label, name]);
                        self.add(&endpoint, Kind::ComputeGraph, label, name, note, "");
                        self.in_version(&id, &endpoint, "外部实现", &mapping.version_id);
                    }
                }
            }
        }
        for v in db.versions.values() {
            if let Some(mid) = &v.method_map_id {
                self.connect(mid, &v.id, "对应版本");
            }
        }
    }

    fn results(&mut self, db: &Db) {
        for d in db.datasets.values() {
            self.add(&d.id, Kind::Dataset, "数据集", &d.name, &d.version, "");
        }
        for s in db.slices.values() {
            self.add(
                &s.id,
                Kind::Slice,
                "数据切片",
                &s.name,
                &s.description,
                &s.rule,
            );
            self.connect(&s.dataset_id, &s.id, "数据切片");
        }
        let mut duplicates = BTreeSet::new();
        let mut eval_runs = BTreeMap::new();
        for r in db.runs.values() {
            self.add(
                &r.id,
                Kind::Run,
                "运行",
                &run_name(db, r),
                &version_name(db, &r.version_id),
                if r.finished { "已完成" } else { "未完成" },
            );
            self.connect(&r.version_id, &r.id, "模型运行");
            for ev in &r.evals {
                if eval_runs.insert(&ev.eval_id, &r.id).is_some() {
                    duplicates.insert(&ev.eval_id);
                }
            }
        }
        for r in db.runs.values() {
            if let Some(parent) = &r.parent_run_id {
                self.connect(parent, &r.id, "原始运行");
            }
            for ev in &r.evals {
                if duplicates.contains(&ev.eval_id) {
                    continue;
                }
                let scope = db
                    .slices
                    .get(&ev.slice_id)
                    .map(|s| s.name.as_str())
                    .unwrap_or("评测");
                let body = format!("{} · {} · {}", run_name(db, r), scope, ev.protocol);
                let meta = format!(
                    "数据版本 {} · 切片版本 {} · {} 个样本 · 评测脚本 {}",
                    ev.dataset_version, ev.slice_version, ev.sample_count, ev.eval_script_version
                );
                self.add(
                    &ev.eval_id,
                    Kind::Run,
                    "评测结果",
                    &format!("{}   {}", ev.metric, ev.value),
                    &body,
                    &meta,
                );
                self.locations
                    .insert(ev.eval_id.clone(), Location::Eval { run: r.id.clone() });
                for (id, label) in [
                    (&r.id, "运行结果"),
                    (&ev.dataset_id, "评测数据"),
                    (&ev.slice_id, "评测切片"),
                ] {
                    self.connect(id, &ev.eval_id, label);
                }
            }
        }
        for c in db.run_contexts.values() {
            let Some(r) = db.runs.get(&c.run_id) else {
                continue;
            };
            let fields = crate::comparison::context_fields(c)
                .into_iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(k, v)| format!("{k}  {v}"))
                .collect::<Vec<_>>()
                .join("\n");
            self.add(
                &c.id,
                Kind::RunContext,
                "运行条件",
                &run_name(db, r),
                &fields,
                "",
            );
            self.connect(&c.run_id, &c.id, "运行条件");
            let current = crate::comparison::latest_context(db, &c.run_id) == Some(c);
            for d in &c.conditions.datasets {
                let role = match d.stage {
                    crate::research::Stage::Training => "训练数据",
                    crate::research::Stage::Inference => "推理数据",
                };
                let label = format!("{} · {} {}", role, d.version, d.split);
                self.connect(&d.dataset_id, &c.id, &label);
                if current {
                    self.connect(&d.dataset_id, &c.run_id, &label);
                }
            }
            for item in &c.conditions.reports {
                let key = crate::research::report_id(&item.baseline_id, &item.report);
                self.add(
                    &key,
                    Kind::Material,
                    "论文报告值",
                    &format!("{}  {}", item.report.metric, item.report.value.value),
                    &item.report.slice_label,
                    "",
                );
                self.connect(&key, &c.id, item.agreement.label());
                if current {
                    self.connect(&key, &item.eval_id, item.agreement.label());
                }
            }
        }
        for t in db.traces.values() {
            self.connect(&t.run_id, &t.id, "动态轨迹");
        }
        for a in db.anomalies.values() {
            self.add(
                &a.id,
                Kind::Anomaly,
                a.issue.as_ref().map_or("异常样本", |i| i.kind.label()),
                &a.description,
                &a.issue
                    .as_ref()
                    .map_or_else(|| a.conditions.clone(), |i| i.detail()),
                &a.sample_key,
            );
            if let Some(version) = a.issue_version(db).filter(|_| a.issue.is_some()) {
                self.connect(version, &a.id, "错误来源");
            }
            self.connect(
                &a.run_id,
                &a.id,
                if a.is_sample() {
                    "异常样本"
                } else {
                    "错误明细"
                },
            );
            if let Some(slice) = &a.slice_id {
                self.connect(slice, &a.id, "样本范围");
            }
            if let (Some(vid), Some(lin)) = (a.issue_version(db), a.observed_lineage_id.as_ref()) {
                self.in_version(lin, &a.id, "观察位置", vid);
            }
        }
        for pat in db.patterns.values() {
            self.add(
                &pat.id,
                Kind::ErrorPattern,
                "错误模式",
                &pat.name,
                &pat.description,
                "",
            );
        }
        for e in db.experiments.values() {
            for (rid, role) in db.links.runs_of(&e.id) {
                if let Some(run) = db.runs.get(rid) {
                    let label = match role {
                        RunRole::Control => "对照运行",
                        RunRole::Treatment => "实验运行",
                        RunRole::Reference => "参考运行",
                    };
                    self.connect(&run.version_id, &e.id, label);
                }
            }
            for fig in &e.figures {
                self.add(&fig.id, Kind::Material, "实验图表", &fig.title, "", "");
                self.connect(&e.id, &fig.id, "实验图表");
            }
        }
        for c in db.comparisons.values() {
            self.add(
                &c.id,
                Kind::Comparison,
                "结果比较",
                &c.title,
                &c.controlled,
                &c.other_changes,
            );
            for id in &c.left {
                self.connect(id, &c.id, "参照评测");
            }
            for id in &c.right {
                self.connect(id, &c.id, "比较评测");
            }
            for exp in c.experiment_ids(db) {
                self.connect(&exp, &c.id, "实验比较");
            }
        }
        for v in db.verdicts.values() {
            for id in &v.evidence {
                self.connect(id, &v.id, "判定依据");
            }
        }
        for o in db.observations.values() {
            for f in &o.findings {
                for e in &o.experiment_ids {
                    self.connect(e, &f.phenomenon_id, f.relation.label());
                }
                // Joint observations do not identify a single model version.
                if let Some(v) = o.version_id(db) {
                    self.connect(&v.to_owned(), &f.phenomenon_id, f.relation.label());
                    for lin in crate::research::locations(db, o) {
                        self.in_version(&lin, &f.phenomenon_id, "观察到的位置", &v.to_owned());
                    }
                }
            }
        }
        for c in db
            .cards
            .values()
            .filter(|c| c.criterion_target.is_some() && capability(db, &c.id))
        {
            if let Some(d) = crate::derive::capability_diagnostics(db, None, &c.id) {
                for m in d.gap_matches {
                    self.connect(
                        &c.id,
                        &m.eval_id,
                        if m.incomparable.is_some() {
                            "口径待核对"
                        } else {
                            "实测表现"
                        },
                    );
                }
                for check in d.constraint_checks {
                    self.connect(&check.constraint_id, &check.eval.eval_id, "约束实测");
                }
            }
        }
    }

    fn history(&mut self, db: &Db) {
        for d in db.decisions.values() {
            self.add(
                &d.id,
                Kind::Decision,
                "研究决策",
                &d.chose,
                &d.reason,
                &d.rejected.join(" · "),
            );
        }
        for r in db.revisions.values() {
            let text = match &r.previous {
                Some(old) => format!("此前  {}\n此次  {}\n{}", old.text, r.current.text, r.reason),
                None => format!("{}\n{}", r.current.text, r.reason),
            };
            self.add(
                &r.id,
                Kind::Revision,
                r.action.label(),
                &r.title,
                &text,
                &crate::format_timestamp_ms(r.created_at),
            );
        }
        for r in db.revisions.values() {
            for (record, old) in
                std::iter::once((&r.current, false)).chain(r.previous.iter().map(|p| (p, true)))
            {
                self.connect(&record.id, &r.id, if old { "历史判断" } else { "当前判断" });
                for subject in &record.subjects {
                    self.connect(subject, &r.id, if old { "原对象" } else { "涉及对象" });
                }
                for (role, pin) in &record.evidence {
                    let label = format!("{}{}", if old { "此前" } else { "此次" }, role.label());
                    self.connect(&pin.id().to_owned(), &r.id, &label);
                    for source in pin.evidence() {
                        self.connect(source, &r.id, &label);
                    }
                }
            }
        }
    }
}

impl CardLibrary {
    pub(super) fn index_issues(&mut self, db: &Db) {
        let mut groups: std::collections::BTreeMap<_, Vec<_>> = Default::default();
        for a in db.anomalies.values() {
            for eid in a.owners(db) {
                self.connect(eid, &a.id, "失败样例");
                groups.entry(eid).or_default().push(a);
            }
        }
        let Some(st) = db.project.as_ref().map(|p|&p.studio) else {return};
        // Resolve previously placed or annotated legacy groups only.
        for (eid, rows) in groups {
            let e = &db.experiments[eid];
            let id = key(&["issues", eid]);
            if !st.references(&id) {continue;}
            self.nodes.insert(
                id.clone(),
                Entry {
                    kind: Kind::Anomaly,
                    label: "实验错误",
                    title: e.title.clone(),
                    body: crate::issues::summary(&rows),
                    meta: format!("{} 条错误", rows.len()),
                    order: e.seq,
                },
            );
            self.issue_cards.insert(id.clone(), eid.clone());
            self.connect(eid, &id, "实验错误");
            for a in rows {

                self.aliases
                    .entry(id.clone())
                    .or_default()
                    .insert(a.headline());
                self.connect(&id, &a.id, "错误明细");
            }
        }
    }
}
