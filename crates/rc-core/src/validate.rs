//! 引用检查（设计.md V5.2 §6 第 4 步），`rc-cli validate` 和界面的问题面板共用。
//!
//! 只报告，不修。JSON 坏、文件名不对这类结构问题在 `Store::load` 里已经报过了，
//! 这里只看实体之间的引用是否成立。限定 ID（`proj_x/q_y`）不在本层，不检查存在性。

use crate::links::Layer;
use crate::model::*;
use crate::store::{Db, Issue};
use std::collections::{BTreeMap, BTreeSet};

pub fn validate(db: &Db) -> Vec<Issue> {
    let mut c = Checker { db, out: vec![] };
    c.project();
    c.models();
    c.cards();
    c.edges();
    c.graphs();
    c.method_maps();
    c.baselines();
    c.snapshots();
    c.lineages();
    c.gaps();
    c.versions();
    c.runs();
    c.traces();
    c.slices();
    c.verdicts();
    c.claims();
    c.questions();
    c.anomalies();
    c.links();
    for record in db.comparisons.values() {
        if let Err(msg) = record.validate(db) { c.out.push(Issue::error(&record.id, msg)); }
    }
    for record in db.observations.values() {
        if let Err(msg) = record.validate(db) { c.out.push(Issue::error(&record.id, msg)); }
    }
    for record in db.predictions.values() {
        if let Err(msg) = record.validate(db) { c.out.push(Issue::error(&record.id, msg)); }
    }
    for record in db.revisions.values() {
        if let Err(msg) = record.validate(db) { c.out.push(Issue::error(&record.id, msg)); }
    }
    for record in db.run_contexts.values() {
        if let Err(msg) = record.validate(db) { c.out.push(Issue::error(&record.id, msg)); }
    }
    c.out
}

/// Check a candidate human verdict before saving it.
pub fn verdict_issues(db: &Db, verdict: &Verdict) -> Vec<Issue> {
    let mut checker = Checker { db, out: vec![] };
    checker.verdict(verdict);
    checker.out
}

struct Checker<'a> {
    db: &'a Db,
    out: Vec<Issue>,
}

/// 沿 parent 链走，回到走过的节点就是有环。
fn has_cycle<'a>(start: &'a str, parent: impl Fn(&str) -> Option<&'a str>) -> bool {
    let mut seen = BTreeSet::new();
    let mut cur = Some(start);
    while let Some(id) = cur {
        if !seen.insert(id) {
            return true;
        }
        cur = parent(id);
    }
    false
}

impl Checker<'_> {
    fn err(&mut self, at: &str, msg: impl Into<String>) {
        self.out.push(Issue::error(at, msg));
    }

    fn warn(&mut self, at: &str, msg: impl Into<String>) {
        self.out.push(Issue::warn(at, msg));
    }

    /// `field` 必须指向本层一个存在的 `kind` 实体。
    fn need(&mut self, at: &str, field: &str, id: &str, kind: Kind) -> bool {
        if Kind::of_id(id) != Some(kind) {
            self.err(at, format!("{field} 应指向{}，实际是 {id}", kind.label()));
            false
        } else if !self.db.contains(id) {
            self.err(at, format!("{field} 指向不存在的 {id}"));
            false
        } else {
            true
        }
    }

    fn project(&mut self) {
        let db = self.db;
        let Some(p) = &db.project else { return };
        for (field, id, kind) in [
            ("domain_model_id", &p.domain_model_id, ModelKind::Domain),
            ("ideal_model_id", &p.ideal_model_id, ModelKind::Ideal),
        ] {
            if self.need(&p.id, field, id, Kind::Model) && db.models[id].kind != kind {
                self.err(&p.id, format!("{field} 指向的模型类型不对"));
            }
        }
    }

    fn models(&mut self) {
        let db = self.db;
        for m in db.models.values() {
            if !self.need(&m.id, "root_card_id", &m.root_card_id, Kind::Card) {
                continue;
            }
            let root = &db.cards[&m.root_card_id];
            if root.model_id != m.id {
                self.err(&m.id, format!("根卡 {} 属于别的模型", root.id));
            }
            if root.parent_id.is_some() {
                self.err(&m.id, format!("根卡 {} 不应有父卡", root.id));
            }
        }
    }

    fn sourced(&mut self, at: &str, field: &str, s: &Sourced) {
        if let Some(r) = &s.source {
            // 空间共享材料在项目独立打开时可能不在本层 `db.materials` 中；只对本层已存材料核对 hash。
            if let Some(m) = self.db.materials.get(&r.material_id) {
                if m.snapshot_hash != r.snapshot_hash {
                    self.warn(
                        at,
                        format!("字段 {field} 引用的材料 {} 快照已变化，出处可能过期", m.id),
                    );
                }
            } else if !is_space_qualified(&r.material_id) {
                self.err(
                    at,
                    format!("字段 {field} 的出处指向不存在的材料 {}", r.material_id),
                );
            }
        }
        for c in &s.candidates {
            self.sourced(at, field, c);
        }
    }

    fn cards(&mut self) {
        let db = self.db;
        let roots: BTreeSet<&str> = db
            .models
            .values()
            .map(|m| m.root_card_id.as_str())
            .collect();
        for c in db.cards.values() {
            self.need(&c.id, "model_id", &c.model_id, Kind::Model);
            match &c.parent_id {
                None if !roots.contains(c.id.as_str()) => {
                    self.warn(&c.id, "没有父卡，也不是任何模型的根卡")
                }
                None => {}
                Some(p) => {
                    if self.need(&c.id, "parent_id", p, Kind::Card)
                        && db.cards[p].model_id != c.model_id
                    {
                        self.err(&c.id, format!("父卡 {p} 在另一个模型里"));
                    }
                }
            }
            if has_cycle(&c.id, |id| {
                db.cards.get(id).and_then(|c| c.parent_id.as_deref())
            }) {
                self.err(&c.id, "父卡链成环");
            }
            if let Some(g) = &c.compute_graph_id {
                self.need(&c.id, "compute_graph_id", g, Kind::ComputeGraph);
            }
            if let Some(sl) = &c.slice_id {
                self.need(&c.id, "slice_id", sl, Kind::Slice);
            }
            if let Some(crit) = &c.criterion_target {
                self.need(
                    &c.id,
                    "criterion_target.slice_id",
                    &crit.slice_id,
                    Kind::Slice,
                );
            }
            for (k, s) in &c.fields {
                self.sourced(&c.id, k, s);
            }
            let mut ports = BTreeSet::new();
            for p in &c.ports {
                if !ports.insert(&p.id) {
                    self.err(&c.id, format!("端口 id {} 重复", p.id));
                }
            }
        }
    }

    fn edges(&mut self) {
        let db = self.db;
        for e in db.edges.values() {
            self.need(&e.id, "model_id", &e.model_id, Kind::Model);
            for (side, pr, dir) in [("from", &e.from, PortDir::Out), ("to", &e.to, PortDir::In)] {
                let Some(c) = db.cards.get(&pr.card) else {
                    self.err(&e.id, format!("{side} 指向不存在的卡片 {}", pr.card));
                    continue;
                };
                if c.model_id != e.model_id {
                    self.err(&e.id, format!("{side} 的卡片 {} 不在这个模型里", c.id));
                }
                match c.ports.iter().find(|p| p.id == pr.port) {
                    None => self.err(
                        &e.id,
                        format!("{side} 指向卡片 {} 上不存在的端口 {}", c.id, pr.port),
                    ),
                    Some(p) if e.style == EdgeStyle::Dataflow && p.dir != dir => {
                        self.warn(&e.id, format!("{side} 端口 {} 方向不寻常", p.name))
                    }
                    _ => {}
                }
            }
        }
    }

    /// 旧卡片计算图只用于读取 M1 数据，新图随结构快照保存（设计.md §5）。
    fn graphs(&mut self) {
        let db = self.db;
        for g in db.graphs.values() {
            self.warn(
                &g.id,
                "需认领：旧卡片计算图尚未对应到基线版本的组件和 commit，请核对后随新结构快照提交",
            );
            if self.need(&g.id, "card_id", &g.card_id, Kind::Card)
                && db.cards[&g.card_id].compute_graph_id.as_deref() != Some(g.id.as_str())
            {
                self.warn(&g.id, format!("卡片 {} 没有指回这张计算图", g.card_id));
            }
            let mut nodes = BTreeSet::new();
            for n in &g.nodes {
                if !nodes.insert(n.id.as_str()) {
                    self.err(&g.id, format!("节点 id {} 重复", n.id));
                }
            }
            for (a, b) in &g.edges {
                for n in [a, b] {
                    if !nodes.contains(n.as_str()) {
                        self.err(&g.id, format!("连线指向不存在的节点 {n}"));
                    }
                }
            }
        }
    }

    fn method_maps(&mut self) {
        let db = self.db;
        for mm in db.method_maps.values() {
            let mut node_ids = BTreeSet::new();
            for n in &mm.nodes {
                if !node_ids.insert(n.id.as_str()) {
                    self.err(&mm.id, format!("方法节点 id {} 重复", n.id));
                }
            }
            for e in &mm.edges {
                if !node_ids.contains(e.from.as_str()) || !node_ids.contains(e.to.as_str()) {
                    self.err(&mm.id, format!("方法连线 {} 指向不存在的节点", e.id));
                }
            }
            for m in &mm.mappings {
                if !node_ids.contains(m.node_id.as_str()) {
                    self.err(
                        &mm.id,
                        format!("实现映射 {} 指向不存在的节点 {}", m.id, m.node_id),
                    );
                }
                self.need(
                    &mm.id,
                    "mapping.baseline_id",
                    &m.baseline_id,
                    Kind::Baseline,
                );
                self.need(&mm.id, "mapping.version_id", &m.version_id, Kind::Version);
                if let Some(version) = db.versions.get(&m.version_id) {
                    if version.baseline_id.as_ref() != Some(&m.baseline_id) {
                        self.err(&mm.id, format!("映射 {} 基线与版本不一致", m.id));
                    }
                    if let ImplTarget::Component { lineage_id } = &m.target {
                        if !db.snapshot_of_version(&m.version_id).is_some_and(|s| {
                            s.components.iter().any(|c| &c.lineage_id == lineage_id)
                        }) {
                            self.err(
                                &mm.id,
                                format!("映射 {} 在指定版本的快照中找不到 {}", m.id, lineage_id),
                            );
                        }
                    }
                }
            }
        }
    }

    fn baselines(&mut self) {
        let db = self.db;
        for b in db.baselines.values() {
            if let Some(rv) = &b.root_version_id {
                self.need(&b.id, "root_version_id", rv, Kind::Version);
            }
            for rm in &b.reported_metrics {
                self.sourced(&b.id, &rm.metric, &rm.value);
            }
        }
    }

    fn snapshots(&mut self) {
        let db = self.db;
        for s in db.snapshots.values() {
            self.need(&s.id, "baseline_id", &s.baseline_id, Kind::Baseline);
            if s.hash != s.compute_hash() {
                self.err(&s.id, "只读结构快照内容与摘要不一致");
            }
            let mut lins = BTreeSet::new();
            for c in &s.components {
                if Kind::of_id(&c.lineage_id) != Some(Kind::Lineage) {
                    self.err(
                        &s.id,
                        format!("组件 lineage_id 应以 lin_ 开头：{}", c.lineage_id),
                    );
                }
                if !lins.insert(c.lineage_id.as_str()) {
                    self.err(&s.id, format!("快照内 lineage_id 重复：{}", c.lineage_id));
                }
            }
            let mut graph_ids = BTreeSet::new();
            for graph in &s.graphs {
                if !graph_ids.insert(&graph.id) || !lins.contains(graph.lineage_id.as_str()) {
                    self.err(&s.id, format!("静态图 {} 重复或所属组件缺失", graph.id));
                }
                let nodes: BTreeSet<_> = graph.nodes.iter().map(|node| &node.id).collect();
                if nodes.len() != graph.nodes.len()
                    || graph
                        .edges
                        .iter()
                        .any(|(a, b)| !nodes.contains(a) || !nodes.contains(b))
                {
                    self.err(
                        &s.id,
                        format!("静态图 {} 的节点重复或连线端点缺失", graph.id),
                    );
                }
            }
            for component in &s.components {
                if let Some(gid) = &component.static_graph_id {
                    if !s
                        .graphs
                        .iter()
                        .any(|g| &g.id == gid && g.lineage_id == component.lineage_id)
                    {
                        self.err(
                            &s.id,
                            format!(
                                "组件 {} 引用的图 {} 不属于该组件",
                                component.lineage_id, gid
                            ),
                        );
                    }
                }
            }
            for e in &s.edges {
                if !lins.contains(e.from_lin.as_str()) || !lins.contains(e.to_lin.as_str()) {
                    self.err(&s.id, format!("快照连线 {} 指向不存在的组件", e.id));
                }
            }
        }
    }

    fn lineages(&mut self) {
        let db = self.db;
        for l in db.lineages.values() {
            self.need(&l.id, "baseline_id", &l.baseline_id, Kind::Baseline);
        }
    }

    fn gaps(&mut self) {
        let db = self.db;
        let dm = db.model_of_kind(ModelKind::Domain).map(|m| m.id.as_str());
        let im = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
        for g in db.gaps.values() {
            if !db.gap_doc.body.iter().any(|b| b.id == g.block_id) {
                self.err(&g.id, format!("差距观察正文里没有块 {}", g.block_id));
            }
            for c in &g.domain_cards {
                // 允许对空间领域卡做软引用（脱离空间时由 domain_pins 提供摘录，不报错误）。
                if is_space_qualified(c) {
                    continue;
                }
                if let Some(card) = db.cards.get(c) {
                    if Some(card.model_id.as_str()) != dm {
                        self.err(&g.id, format!("domain_cards 里的 {c} 不在对应的模型里"));
                    }
                } else if Kind::of_id(c) != Some(Kind::Card)
                    || !g.domain_pins.iter().any(|p| p.card_id == *c)
                {
                    self.need(&g.id, "domain_cards", c, Kind::Card);
                }
            }
            for c in &g.ideal_cards {
                if self.need(&g.id, "ideal_cards", c, Kind::Card)
                    && db.cards.get(c).map(|card| card.model_id.as_str()) != im
                {
                    self.err(&g.id, format!("ideal_cards 里的 {c} 不在对应的模型里"));
                }
            }
        }
    }

    fn versions(&mut self) {
        let db = self.db;
        for v in db.versions.values() {
            if let Some(p) = &v.parent_id {
                self.need(&v.id, "parent_id", p, Kind::Version);
            }
            if let Some(b) = &v.baseline_id {
                self.need(&v.id, "baseline_id", b, Kind::Baseline);
            }
            if let Some(s) = &v.snapshot_id {
                self.need(&v.id, "snapshot_id", s, Kind::Snapshot);
                if let (Some(snap), Some(bid)) = (db.snapshots.get(s), v.baseline_id.as_ref()) {
                    if &snap.baseline_id != bid {
                        self.err(&v.id, "版本与快照所属基线不一致");
                    }
                }
            }
            if has_cycle(&v.id, |id| {
                db.versions.get(id).and_then(|v| v.parent_id.as_deref())
            }) {
                self.err(&v.id, "版本链成环");
            }
            if !v.reproducible() {
                self.warn(&v.id, "未提交改动的快照缺失或为空，无法确认运行代码");
            }
        }
    }

    fn runs(&mut self) {
        let db = self.db;
        let mut owners = BTreeMap::new();
        for r in db.runs.values() {
            self.need(&r.id, "version_id", &r.version_id, Kind::Version);
            if let (Some(code), Some(v)) = (&r.recorded_code, db.versions.get(&r.version_id)) {
                if let Some(message) = code.warning(v) { self.warn(&r.id, message); }
            }
            if let Some(parent) = &r.parent_run_id {
                self.need(&r.id, "parent_run_id", parent, Kind::Run);
            }
            for ev in &r.evals {
                if ev.eval_id.trim().is_empty()
                    || db.contains(&ev.eval_id)
                    || db
                        .experiments
                        .values()
                        .any(|e| e.figures.iter().any(|f| f.id == ev.eval_id))
                {
                    self.err(
                        &r.id,
                        format!("eval_id 为空或与其他证据类型冲突：{}", ev.eval_id),
                    );
                }
                if let Some(other) = owners.insert(&ev.eval_id, &r.id) {
                    self.err(
                        &r.id,
                        format!("重复的 eval_id：{}（{} / {}）", ev.eval_id, other, r.id),
                    );
                }
                self.need(&r.id, "eval.dataset_id", &ev.dataset_id, Kind::Dataset);
                self.need(&r.id, "eval.slice_id", &ev.slice_id, Kind::Slice);
            }
        }
    }

    fn traces(&mut self) {
        let db = self.db;
        let mut keys = BTreeSet::new();
        for tr in db.traces.values() {
            if !keys.insert((&tr.run_id, &tr.sample_key, &tr.target, &tr.graph_id)) {
                self.err(&tr.id, "同一 Run、样本、目标和静态图已有 Trace");
            }
            if tr.sample_key.trim().is_empty() || tr.target.trim().is_empty() {
                self.err(&tr.id, "Trace 缺少样本或目标");
            }
            if !self.need(&tr.id, "run_id", &tr.run_id, Kind::Run) {
                continue;
            }
            let graph = db
                .snapshot_of_version(&db.runs[&tr.run_id].version_id)
                .and_then(|s| s.graphs.iter().find(|g| g.id == tr.graph_id));
            match graph {
                None => self.err(&tr.id, format!("所属 Run 的版本快照不含图 {}", tr.graph_id)),
                Some(g) => {
                    for node in tr.node_stats.keys() {
                        if !g.nodes.iter().any(|n| &n.id == node) {
                            self.err(&tr.id, format!("Trace 引用图中不存在的节点 {node}"));
                        }
                    }
                }
            }
        }
    }

    fn slices(&mut self) {
        let db = self.db;
        for s in db.slices.values() {
            self.need(&s.id, "dataset_id", &s.dataset_id, Kind::Dataset);
        }
    }

    fn verdicts(&mut self) {
        for verdict in self.db.verdicts.values() {
            self.verdict(verdict);
        }
    }

    fn verdict(&mut self, v: &Verdict) {
        let db = self.db;
        for pin in &v.domain_pins {
            if pin.failure_conditions.as_ref().is_some_and(|s| s.trim().is_empty()) {
                self.err(&v.id, "请写明所判定的基本假设失效条件，或取消标记");
            }
        }
        if v.author != Author::Human {
            self.err(&v.id, "判定只能由人写");
        }
        let exp_ok = self.need(&v.id, "experiment_id", &v.experiment_id, Kind::Experiment);
        self.need(&v.id, "hypothesis_id", &v.hypothesis_id, Kind::Hypothesis);
        if exp_ok
            && !db
                .links
                .targets(&v.experiment_id, crate::Role::Tests)
                .any(|h| *h == v.hypothesis_id)
        {
            self.err(
                &v.id,
                format!(
                    "实验 {} 没有 tests 假设 {}",
                    v.experiment_id, v.hypothesis_id
                ),
            );
        }
        if v.evidence.is_empty() {
            self.err(&v.id, "至少要有一条证据");
        }
        let used: BTreeSet<&str> = db
            .links
            .runs_of(&v.experiment_id)
            .map(|(id, _)| id.as_str())
            .collect();
        let figures: BTreeSet<&str> = db
            .experiments
            .get(&v.experiment_id)
            .map(|e| e.figures.iter().map(|f| f.id.as_str()).collect())
            .unwrap_or_default();
        for e in &v.evidence {
            if db.runs.contains_key(e) {
                if !used.contains(e.as_str()) {
                    self.err(&v.id, format!("证据 {e} 不是这个实验 uses 的 Run"));
                }
            } else if let Some((run, _)) = db.find_eval(e) {
                if !used.contains(run.id.as_str()) {
                    self.err(
                        &v.id,
                        format!("评测证据 {e} 所属 Run {} 不是这个实验 uses 的 Run", run.id),
                    );
                }
            } else if let Some(cmp)=db.comparisons.get(e) {
                if cmp.experiment_id.as_ref().is_some_and(|id| id != &v.experiment_id) {
                    self.err(&v.id, format!("比较 {e} 属于其他实验，请选择当前实验的比较"));
                }
                if !cmp.eval_ids().all(|id| v.evidence.contains(id)) {
                    self.err(&v.id, format!("判定引用比较 {e} 时需同时引用其两侧的原始评测"));
                }
            } else if let Some(o) = db.observations.get(e) {
                if !o.experiment_ids.contains(&v.experiment_id) {
                    self.err(&v.id, "观察未关联本实验，请先核对来源");
                }
                if crate::evidence::circular(db, e, &v.id) {
                    self.err(&v.id, "观察和判定不能循环引用");
                }
                if !o.borrowed_evidence(db, &v.experiment_id).is_empty() {
                    self.err(&v.id, "观察借用了其他实验的测量，请核对实验范围后再引用");
                }
            } else if !figures.contains(e.as_str()) {
                self.err(
                    &v.id,
                    format!("证据 {e} 未对应本实验的运行、评测、比较、观察或图表"),
                );
            }
        }
    }

    fn claims(&mut self) {
        let db = self.db;
        for c in db.claims.values() {
            if let Err(msg) = crate::evidence::check_figures(db, c) {
                self.err(&c.id, msg);
            }
            if c.verdict_ids.is_empty() {
                self.err(&c.id, "结论至少要引用一条判定");
            }
            for v in &c.verdict_ids {
                self.need(&c.id, "verdict_ids", v, Kind::Verdict);
            }
        }
    }

    fn questions(&mut self) {
        let db = self.db;
        for q in db.questions.values() {
            if let Some(p) = &q.parent_id {
                self.need(&q.id, "parent_id", p, Kind::Question);
            }
            if has_cycle(&q.id, |id| {
                db.questions.get(id).and_then(|q| q.parent_id.as_deref())
            }) {
                self.err(&q.id, "父问题链成环");
            }
        }
    }

    fn anomalies(&mut self) {
        let db = self.db;
        for a in db.anomalies.values() {
            if let Some(issue) = &a.issue {
                self.need(&a.id, "experiment_id", &issue.experiment_id, Kind::Experiment);
                if !issue.version_id.is_empty() {
                    self.need(&a.id, "version_id", &issue.version_id, Kind::Version);
                    if db.runs.get(&a.run_id).is_some_and(|r| r.version_id != issue.version_id) {
                        self.err(&a.id, "错误记录与来源版本不符");
                    }
                }
                if let Err(msg) = issue.check() {
                    self.err(&a.id, msg);
                }
            }
            if a.issue.is_none() || !a.run_id.is_empty() {
                self.need(&a.id, "run_id", &a.run_id, Kind::Run);
            }
            if a.is_sample() && a.sample_key.trim().is_empty() {
                self.err(&a.id, "sample_key 为空，跨版本无法认出同一个样本");
            }
            if let Some(lin) = &a.observed_lineage_id {
                self.need(&a.id, "observed_lineage_id", lin, Kind::Lineage);
            }
        }
    }

    fn links(&mut self) {
        let db = self.db;
        let layer: Layer = db.layer();
        for l in db.links.iter() {
            let at = format!("{} -{}-> {}", l.from, l.role.label(), l.to);
            if let Err(e) = l.check_shape(layer) {
                self.err(&at, e.to_string());
                continue;
            }
            if let Err(e) = crate::research::check_link(db, l) {
                self.err(&at, e);
            }
            for end in [&l.from, &l.to] {
                if !is_qualified(end) && !db.contains(end) {
                    self.err(&at, format!("端点 {end} 不存在"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{Link, Role};
    use crate::store::{Level, Store};
    use crate::testutil::tmpdir;
    use serde_json::Value;

    #[test]
    fn fresh_project_is_clean() {
        let (_, db) = Store::init_project(tmpdir("val-clean"), "p").unwrap();
        assert_eq!(validate(&db), vec![]);
    }

    #[test]
    fn broken_references_are_reported() {
        let (_, mut db) = Store::init_project(tmpdir("val-bad"), "p").unwrap();
        let root = db
            .model_of_kind(ModelKind::Domain)
            .unwrap()
            .root_card_id
            .clone();
        let mut orphan = db.cards[&root].clone();
        orphan.id = "card_orphan".into();
        orphan.parent_id = Some("card_nope".into());
        db.put(orphan);
        db.put(Verdict {
            id: "vd_1".into(),
            experiment_id: "exp_nope".into(),
            hypothesis_id: "h_nope".into(),
            verdict: VerdictKind::Supports,
            evidence: vec![],
            conditions: String::new(),
            note: String::new(),
            author: Author::Codex,
            domain_pins: vec![],
            created_at: 0,
        });
        db.put(Claim {
            figure_ids: vec![],
            id: "clm_1".into(),
            seq: 1,
            statement: "s".into(),
            scope: String::new(),
            verdict_ids: vec!["vd_gone".into()],
            created_at: 0,
        });
        db.put(ModelVersion {
            id: "mv_1".into(),
            parent_id: None,
            label: None,
            commit: "c".into(),
            params: Value::Null,
            diff_hash: None,
            dirty: true,
            fingerprint: "f".into(),
            note: String::new(),
            created_at: 0,
            baseline_id: None,
            snapshot_id: None,
            method_map_id: None,
            changes_summary: vec![],
            borrows_from: vec![],
            planned_changes: vec![],
        });
        db.links
            .insert(Link::new("h_ghost", Role::Concerns, root.clone()))
            .unwrap();

        let issues = validate(&db);
        let at = |id: &str, level: Level| {
            issues
                .iter()
                .filter(|i| i.at.starts_with(id) && i.level == level)
                .count()
        };
        assert_eq!(at("card_orphan", Level::Error), 1, "{issues:#?}");
        assert_eq!(at("vd_1", Level::Error), 4, "{issues:#?}");
        assert_eq!(at("clm_1", Level::Error), 1, "{issues:#?}");
        assert_eq!(at("mv_1", Level::Warn), 1, "{issues:#?}");
        assert_eq!(at("h_ghost", Level::Error), 1, "{issues:#?}");
    }

    #[test]
    fn cycles_are_caught() {
        let mut db = Db::default();
        for (id, parent) in [("q_1", "q_2"), ("q_2", "q_1")] {
            db.put(Question {
                id: id.into(),
                seq: 1,
                parent_id: Some(parent.into()),
                kind: QuestionKind::Exploratory,
                title: id.into(),
                body: vec![],
                closed: false,
                created_at: 0,
            });
        }
        let issues = validate(&db);
        assert_eq!(
            issues.iter().filter(|i| i.message.contains("成环")).count(),
            2,
            "{issues:#?}"
        );
    }
}
