//! Read-only reports rebuilt from the selected evidence. The editable document is separate.
use super::*;
use crate::comparison::{context_fields, latest_context};
use crate::notebook::{experiment_name, raw_unit};
use crate::{Comparison, EvalRecord, Run};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportLine {
    Heading(String),
    Text(String),
    Result(String),
    /// Comparison identity, caption, reference, measured value and signed change.
    Metrics(Vec<(Id, String, String, String, String)>),
    Table(Vec<Vec<String>>),
    Delta(String, String),
    Warning(String),
    Framework(Id, String),
    Record(Id, String),
    Image(String),
    Method(Id, Id, String),
    Details(String, Vec<ReportLine>),
}
use ReportLine::*;

fn number(v: f64, unit: &str) -> String {
    if matches!(unit, "percent" | "fraction") {
        return display(v, unit);
    }
    format!("{} {}", display(v, unit), unit).trim_end().into()
}
fn run_name(r: &Run) -> String {
    r.params
        .get("record_title")
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("随机种子 {}", r.seed))
}
fn measurement(db: &Db, e: &EvalRecord, unit: &str) -> String {
    let slice = db
        .slices
        .get(&e.slice_id)
        .filter(|s| s.version == e.slice_version)
        .map_or("未定位切片", |s| s.name.as_str());
    let samples = if e.sample_count > 0 {
        format!(" · {} 个样本", e.sample_count)
    } else {
        String::new()
    };
    format!(
        "{} · {}　{}{}",
        slice,
        e.metric,
        number(e.value, unit),
        samples
    )
}
fn conditions(db: &Db, e: &EvalRecord) -> String {
    let ds = db
        .datasets
        .get(&e.dataset_id)
        .map(|d| d.name.as_str())
        .unwrap_or("");
    [ds, &e.dataset_version, &e.protocol, &e.eval_script_version]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .fold(Vec::new(), |mut parts, s| {
            if !parts.contains(&s) {
                parts.push(s);
            }
            parts
        })
        .join(" · ")
}

// A run summary is not a second evaluation. Preserve conflicts and extra keys.
fn summary_metrics(db:&Db, run:&Run) -> BTreeMap<String,String> {
    let mut result=BTreeMap::new();
    for (k,v) in &run.metrics {
        let evals=run.evals.iter().filter(|e|&e.metric==k).collect::<Vec<_>>();
        if !evals.is_empty() && evals.iter().all(|e| e.value==*v) { continue; }
        let unit=evals.first().and_then(|e|raw_unit(db,e))
            .filter(|u|evals.iter().all(|e|raw_unit(db,e)==Some(*u)));
        result.insert(k.clone(),unit.map_or_else(||v.to_string(),|u|number(*v,u)));
    }
    result
}

// Group only identical contexts, never overwrite a repeated measurement.
fn measured_tables(db: &Db, runs: &[&Run]) -> Vec<ReportLine> {
    let mut lines = Vec::new();
    let mut columns = Vec::<String>::new();
    let mut rows = Vec::<(String, BTreeMap<String, String>)>::new();
    let mut configs = Vec::new();
    for r in runs {
        let version = crate::card_library::version_name(db, &r.version_id);
        let name = run_name(r);
        let label = if let Some((num, desc)) = version.split_once(" · ") {
            if name.starts_with(desc) {
                format!("{num} · {name}")
            } else {
                format!("{version} · {name}")
            }
        } else if name.starts_with(&version) {
            name
        } else {
            format!("{version} · {name}")
        };
        let mut positions = BTreeMap::new();
        for e in &r.evals {
            let metric = &e.metric;
            if !columns.contains(metric) {
                columns.push(metric.clone());
            }
            let key = (
                &e.dataset_id,
                &e.dataset_version,
                &e.slice_id,
                e.slice_version,
                &e.protocol,
                &e.eval_script_version,
                e.sample_count,
            );
            let at = positions
                .get(&key)
                .copied()
                .filter(|i: &usize| !rows[*i].1.contains_key(metric))
                .unwrap_or_else(|| {
                    let slice = db
                        .slices
                        .get(&e.slice_id)
                        .filter(|s| s.version == e.slice_version)
                        .map_or("未定位切片", |s| s.name.as_str());
                    let samples = if e.sample_count > 0 {
                        format!(" · n={}", e.sample_count)
                    } else {
                        String::new()
                    };
                    let protocol = conditions(db, e);
                    let mut title = format!("{label}\n{slice}{samples}");
                    if !protocol.is_empty() {
                        let pos =
                            configs
                                .iter()
                                .position(|v| v == &protocol)
                                .unwrap_or_else(|| {
                                    configs.push(protocol);
                                    configs.len() - 1
                                });
                        title.push_str(&format!(" · 条件 {}", pos + 1));
                    }
                    let index = rows.len();
                    positions.insert(key, index);
                    rows.push((title, BTreeMap::new()));
                    index
                });
            let value = match raw_unit(db, e) {
                Some(unit) => number(e.value, unit),
                None => e.value.to_string(),
            };
            rows[at].1.insert(metric.clone(), value);
        }
        let vals=summary_metrics(db,r);
        if !vals.is_empty() {
            for k in vals.keys() {
                if !columns.contains(k) {columns.push(k.clone());}
            }
            rows.push((format!("{label} · 运行摘要"),vals));
        }
    }
    if rows.is_empty() {
        return lines;
    }
    lines.push(Heading("分项实测结果".into()));
    for chunk in columns.chunks(5) {
        let mut head = vec!["版本、轮次与切片".to_string()];
        head.extend_from_slice(chunk);
        let mut table = vec![head];
        for (label, values) in &rows {
            if !chunk.iter().any(|k| values.contains_key(k)) {
                continue;
            }
            let mut row = vec![label.clone()];
            row.extend(
                chunk
                    .iter()
                    .map(|k| values.get(k).cloned().unwrap_or_else(|| "—".into())),
            );
            table.push(row);
        }
        lines.push(Table(table));
    }
    for (i, config) in configs.iter().enumerate() {
        lines.push(Text(format!("条件 {}　{config}", i + 1)));
    }
    lines
}
impl Library {
    fn model_line(&self, v: &str, role: &str) -> ReportLine {
        match self.find(v) {
            Some(card) => Framework(v.to_owned(), format!("{role} · {}", card.title)),
            None => Warning(format!("{role}的版本记录缺失")),
        }
    }
    fn measurement_group(
        &self,
        db: &Db,
        r: &Run,
        role: &str,
        only: Option<&EvalRecord>,
    ) -> Vec<ReportLine> {
        let mut lines = vec![self.model_line(&r.version_id, role), Text(run_name(r))];
        let mut protocol = String::new();
        let evals = only.map(std::slice::from_ref).unwrap_or(&r.evals);
        for ev in evals {
            let next = conditions(db, ev);
            if !next.is_empty() && protocol != next {
                lines.push(Text(next.clone()));
                protocol = next;
            }
            lines.push(Result(measurement(db, ev, raw_unit(db, ev).unwrap_or(""))));
        }
        if only.is_none() {
            for (k, v) in summary_metrics(db,r) {
                lines.push(Result(format!("运行摘要 · {k}　{v}")));
            }
            if evals.is_empty() && r.metrics.is_empty() {
                lines.push(Text("尚未记录实测值。".into()));
            }
        }
        if let Some(context) = latest_context(db, &r.id) {
            let rows = context_fields(context)
                .into_iter()
                .filter(|(_, s)| !s.is_empty())
                .map(|(k, v)| Text(format!("{k}　{v}")))
                .collect::<Vec<_>>();
            if !rows.is_empty() {
                lines.push(Details("运行条件".into(), rows));
            }
        }
        lines
    }
    fn contrast_report(&self, db: &Db, c: &Comparison, lines: &mut Vec<ReportLine>) {
        let a = c.analyze(db);
        let runs = c
            .eval_ids()
            .filter_map(|k| db.find_eval(k).map(|(r, _)| r))
            .collect::<Vec<_>>();
        let versions = runs.iter().map(|r| &r.version_id).collect::<BTreeSet<_>>();
        let model_ids = versions
            .iter()
            .filter_map(|v| crate::derive::baseline_of_version(db, v).map(|m| &m.id))
            .collect::<BTreeSet<_>>();
        if runs.len() == c.left.len() + c.right.len() && !runs.is_empty() {
            let caption = if versions.len() == 1 {
                if runs.iter().all(|r| r.id == runs[0].id) {
                    "两侧结果来自同一版本的同一次运行。"
                } else {
                    "两侧使用同一模型版本，比较的是不同运行的结果。"
                }
            } else if model_ids.len() > 1 {
                "这组结果来自不同模型。"
            } else if versions
                .iter()
                .all(|v| crate::derive::baseline_of_version(db, v).is_some())
            {
                "这组结果比较同一模型的不同版本。"
            } else {
                "部分版本还没有登记所属模型。"
            };
            lines.push(Text(caption.into()));
        }
        if let (Some(l), Some(r), Some(delta)) = (a.left_mean, a.right_mean, a.delta) {
            let metric = c
                .left
                .first()
                .and_then(|v| db.find_eval(v))
                .map_or("指标", |(_, e)| e.metric.as_str());
            let sign = if delta > 0. { "+" } else { "" };
            lines.push(Result(format!(
                "{metric}　{} → {}　{sign}{}",
                number(l, &c.unit),
                number(r, &c.unit),
                number(delta, &a.delta_unit)
            )));
        } else {
            lines.push(Warning("暂不可比，以下分别列出两侧记录。".into()));
        }
        for issue in a.issues {
            lines.push(Warning(issue));
        }
        for (role, keys, mean) in [
            ("参照", &c.left, a.left_mean),
            ("实测", &c.right, a.right_mean),
        ] {
            if keys.len() > 1 {
                if let Some(value) = mean {
                    lines.push(Text(format!(
                        "{role}侧共 {} 条评测，等权均值为 {}。",
                        keys.len(),
                        number(value, &c.unit)
                    )));
                }
            }
            for key in keys {
                if let Some((r, ev)) = db.find_eval(key) {
                    lines.push(self.model_line(&r.version_id, role));
                    lines.push(Text(run_name(r)));
                    lines.push(Result(measurement(db, ev, &c.unit)));
                    let source = conditions(db, ev);
                    if !source.is_empty() {
                        lines.push(Text(source));
                    }
                } else {
                    lines.push(Warning(format!("{role}评测缺失或无法唯一定位。")));
                }
            }
        }
        for (key, value) in [
            ("控制条件", &c.controlled),
            ("样本覆盖", &c.coverage),
            ("其他改动", &c.other_changes),
        ] {
            if !value.trim().is_empty() {
                lines.push(Text(format!("{key}　{value}")));
            }
        }
        if !a.changes.is_empty() {
            lines.push(Text(format!("记录中的差异包括{}。", a.changes.join("、"))));
        }
    }

    fn sample_report(&self, db: &Db, a: &crate::Anomaly, lines: &mut Vec<ReportLine>) {
        lines.push(Heading(format!("{}样例", a.issue_kind().label())));
        if !a.sample_key.is_empty() {
            let label = if a.issue_kind() == crate::issues::IssueKind::Image {
                "图像编号"
            } else {
                "样本编号"
            };
            lines.push(Result(format!("{label} · {}", a.sample_key)));
        }
        if !a.sample_ref.is_empty()
            || !db
                .project
                .as_ref()
                .is_some_and(|p| p.studio.documents.contains_key(&a.id))
        {
            lines.push(Text(a.description.clone()));
        }
        if a.sample_ref.starts_with("artifacts/error-images/") {
            lines.push(Image(a.sample_ref.clone()));
        } else if !a.sample_ref.is_empty() {
            lines.push(Text(format!("原始资料 · {}", a.sample_ref)));
        }
        if let Some(issue) = &a.issue {
            for (label, value) in [
                ("步骤", &issue.step),
                ("实际", &issue.actual),
                ("单位", &issue.unit),
                ("预期", &issue.expected),
                ("备注", &issue.note),
            ] {
                if !value.trim().is_empty() && !(label=="实际" && db.project.as_ref().and_then(|p|p.studio.documents.get(&a.id))
                    .is_some_and(|d|d.blocks.iter().any(|b|matches!(b,Content::Paragraph(s)|Content::Heading(s) if s.trim()==value)))) {
                    lines.push(Text(format!("{label} · {value}")));
                }
            }
        }
        if !a.conditions.is_empty() {
            lines.push(Text(format!("条件 · {}", a.conditions)));
        }
        for eid in a.owners(db) {
            lines.push(Record(
                eid.clone(),
                format!("所属实验 · {}", experiment_name(db, eid)),
            ));
        }
        if let Some(v) = a.issue_version(db) {
            lines.push(self.model_line(v, "模型版本"));
        }
        if let Some(r) = db.runs.get(&a.run_id) {
            lines.push(Record(r.id.clone(), run_name(r)));
        }
    }

    fn experiment_findings(&self, db: &Db, e: &crate::Experiment, lines: &mut Vec<ReportLine>) {
        let mut findings = BTreeMap::new();
        for obs in db
            .observations
            .values()
            .filter(|o| o.experiment_ids.contains(&e.id))
        {
            for f in &obs.findings {
                if let Some(p) = db.phenomena.get(&f.phenomenon_id) {
                    findings.insert((&p.id, f.relation.label()), p.title.as_str());
                }
            }
        }
        for (card, relation) in self.related(&e.id) {
            if matches!(relation, "归纳来源" | "来源实验") {
                if let Some(p) = db.phenomena.get(&card.id) {
                    findings.insert((&p.id, "归纳现象"), p.title.as_str());
                }
            }
        }
        let mut outcome = Vec::new();
        for ((key, role), title) in findings {
            outcome.push(Record(key.clone(), format!("{role} · {title}")));
        }
        for v in db.verdicts.values().filter(|v| v.experiment_id == e.id) {
            let statement = db
                .hypotheses
                .get(&v.hypothesis_id)
                .map_or("假设", |h| h.statement.as_str());
            outcome.push(Record(
                v.id.clone(),
                format!("{} · {statement}", v.verdict.label()),
            ));
            if !v.note.is_empty() {
                outcome.push(Text(v.note.clone()));
            }
        }
        for claim in db.claims.values().filter(|c| {
            c.verdict_ids
                .iter()
                .any(|v| db.verdicts.get(v).is_some_and(|v| v.experiment_id == e.id))
                || c.figure_ids
                    .iter()
                    .any(|key| e.figures.iter().any(|f| &f.id == key))
        }) {
            outcome.push(Record(
                claim.id.clone(),
                format!("结论 · {}", claim.statement),
            ));
            if !claim.scope.is_empty() {
                outcome.push(Text(claim.scope.clone()));
            }
        }
        for key in db.links.sources(&e.id, crate::Role::About) {
            if let Some(d) = db.decisions.get(key) {
                outcome.push(Record(key.clone(), format!("研究决策 · {}", d.chose)));
                if !d.reason.trim().is_empty() {
                    outcome.push(Text(d.reason.clone()));
                }
            }
        }
        if !outcome.is_empty() {
            lines.push(Heading("结论与后续步骤".into()));
            lines.extend(outcome);
        }
    }

    pub fn result_article(&self, db: &Db, id: &str, version: Option<&str>) -> Vec<ReportLine> {
        let mut lines = Vec::new();
        if let Some(origin) = self.origins.get(id) {
            for eid in &origin.experiments {
                lines.push(Record(
                    eid.clone(),
                    format!("来源实验 · {}", experiment_name(db, eid)),
                ));
            }
            if origin.experiments.is_empty() {
                lines.push(Text("来源实验 · 未记录".into()));
            }
            let mut models = origin.versions.iter().collect::<Vec<_>>();
            models.sort_by_key(|(key, roles)| {
                (
                    !roles.contains("参照"),
                    db.versions.get(*key).map(|v| v.created_at),
                    *key,
                )
            });
            for (key, roles) in models {
                lines.push(
                    self.model_line(key, &roles.iter().copied().collect::<Vec<_>>().join(" / ")),
                );
            }
            if origin.versions.is_empty() {
                lines.push(Text("模型与版本 · 未定位到具体评测".into()));
            }
            if db.phenomena.contains_key(id) || db.hypotheses.contains_key(id) {
                let doc = db.project.as_ref().and_then(|p| p.studio.documents.get(id));
                let mut conditions = origin.conditions.clone();
                if let Some(d) = doc {
                    for (k, v) in &d.properties {
                        if k == "适用条件" && !v.trim().is_empty() {
                            conditions.insert(v.clone());
                        }
                    }
                }
                if conditions.is_empty() {
                    lines.push(Text("适用条件 · 未记录".into()));
                } else {
                    for condition in conditions {
                        lines.push(Text(format!("适用条件 · {condition}")));
                    }
                }
                if origin.evidence.is_empty() {
                    lines.push(Text("归纳证据 · 未记录".into()));
                }
            }
        }
        if let Some(st) = db.project.as_ref().map(|p| &p.studio).filter(|s| {
            s.functions.contains_key(id) && matches!(s.tool(id), Tool::Compare | Tool::Trend)
        }) {
            let inputs = &st.functions[id];
            let scopes = st.comparison_versions.get(id);
            if !inputs.is_empty() {
                lines.push(Heading("参与比较的记录".into()));
            }
            for (index, key) in inputs.iter().enumerate() {
                let scope = scopes.and_then(|m| m.get(key)).map(String::as_str);
                let role = if index == 0 {
                    "参照".to_owned()
                } else {
                    format!("对照项 {}", index)
                };
                let title = self.find(key).map_or("来源记录缺失", |c| c.title.as_str());
                lines.push(Text(format!("{role} · {title}")));
                if db.experiments.contains_key(key) {
                    let runs = relations::runs(db, key, scope);
                    for run in &runs {
                        lines.push(self.model_line(&run.version_id, &run_name(run)));
                    }
                    if runs.is_empty() {
                        lines.push(Text("暂无对应的运行记录。".into()));
                    }
                } else if let Some(c) = db.comparisons.get(key) {
                    self.contrast_report(db, c, &mut lines);
                } else if let Some((r, ev)) = db.find_eval(key) {
                    lines.extend(self.measurement_group(db, r, "评测版本", Some(ev)));
                } else {
                    for v in self.source_versions(db, key, scope) {
                        lines.push(self.model_line(&v, "输入模型"));
                    }
                }
            }
        } else if let Some(c) = db.comparisons.get(id) {
            for exp in c.experiment_ids(db) {
                lines.push(Text(format!("所属实验 · {}", experiment_name(db, &exp))));
            }
            self.contrast_report(db, c, &mut lines);
        } else if let Some(e) = db.experiments.get(id) {
            let all_versions = relations::versions(db, id);
            if version.is_some_and(|v| !all_versions.iter().any(|key| key.as_str() == v)) {
                return vec![Warning("该实验没有关联到所选版本。".into())];
            }
            let runs = relations::runs(db, id, version);
            let comparisons = relations::metrics(db, id, version);
            let all_versions_count = all_versions.len();
            let overview = version.is_none() || all_versions_count == 1;
            // Lead with the actual comparison endpoints. A control for the whole
            // experiment need not be the reference of a particular ablation.
            let mut participants = Vec::new();
            let mut sides: BTreeMap<Id, BTreeSet<&str>> = BTreeMap::new();
            let mut order = Vec::new();
            for c in &comparisons {
                for (label, keys) in [("参照", &c.left), ("实测", &c.right)] {
                    for key in keys {
                        if let Some((run, _)) = db.find_eval(key) {
                            if !sides.contains_key(&run.version_id) {
                                order.push(run.version_id.clone());
                            }
                            sides
                                .entry(run.version_id.clone())
                                .or_default()
                                .insert(label);
                        }
                    }
                }
            }
            for key in &order {
                let role = if sides[key].len() > 1 {
                    "参照与实测"
                } else if sides[key].contains("参照") {
                    "参照"
                } else {
                    "实测"
                };
                participants.push(self.model_line(key, role));
            }
            let mut summary = e
                .result
                .iter()
                .map(|b| b.text.trim())
                .filter(|s| !s.is_empty());
            if !e.purpose.trim().is_empty() {
                lines.push(Heading("实验目标".into()));
                lines.push(Text(e.purpose.clone()));
            }
            if overview {
                if let Some(text) = summary.next() {
                    lines.push(Heading("摘要".into()));
                    lines.push(Result(text.to_owned()));
                }
                let mut hypotheses = BTreeMap::new();
                for key in db.links.targets(id, crate::Role::Tests) {
                    if let Some(h) = db.hypotheses.get(key) {
                        hypotheses.insert(key, format!("检验 · {}", h.statement));
                    }
                }
                for key in db.hypotheses.keys() {
                    if db.project.as_ref().is_some_and(|p| {
                        p.studio.sources.contains_key(key)
                            && p.studio.source_experiments(db, key).contains(id)
                    }) {
                        hypotheses.entry(key).or_insert_with(|| {
                            format!("据此提出 · {}", db.hypotheses[key].statement)
                        });
                    }
                }
                if !hypotheses.is_empty() {
                    lines.push(Heading("相关假设".into()));
                    for (key, name) in hypotheses {
                        lines.push(Record(key.clone(), name));
                    }
                }
            } else {
                lines.push(Text(
                    "仅展示本版实测与相应参照。整项实验的判断请查看完整报告。".into(),
                ));
            }
            let mut setup = Vec::new();
            for b in &e.design {
                if !b.text.trim().is_empty() {
                    setup.push(Text(b.text.clone()));
                }
            }
            for key in all_versions {
                if version.is_some_and(|s| s != key.as_str()) {
                    continue;
                }
                let roles = db
                    .links
                    .runs_of(id)
                    .filter_map(|(k, role)| {
                        runs.iter()
                            .any(|r| r.id == *k && r.version_id == *key)
                            .then_some(relations::role_name(role))
                    })
                    .collect::<BTreeSet<_>>();
                let label = if roles.is_empty() {
                    "计划版本".into()
                } else {
                    roles.into_iter().collect::<Vec<_>>().join(" / ")
                };
                if !sides.contains_key(key) {
                    if runs.is_empty() && all_versions_count == 1 {
                        if let Some(parent) =
                            db.versions.get(key).and_then(|v| v.parent_id.as_ref())
                        {
                            participants.push(self.model_line(parent, "父版本 · 结构来源"));
                        }
                    }
                    participants.push(self.model_line(key, &label));
                }
                let trace = self.code_trace(db, key);
                let known = trace
                    .into_iter()
                    .filter(|(k, v)| TRACE_FIELDS.contains(k) && v != "未记录")
                    .map(|(k, v)| vec![k.into(), v])
                    .collect::<Vec<Vec<String>>>();
                if !known.is_empty() {
                    let mut data = vec![vec![
                        crate::card_library::version_name(db, key),
                        "模型与代码".into(),
                    ]];
                    data.extend(known);
                    setup.push(Table(data));
                }
            }
            if !setup.is_empty() {
                lines.push(Heading("实验设置".into()));
                lines.extend(setup);
            }
            if overview {
                lines.extend(summary.map(|s| Text(s.to_owned())));
            }
            let mut table = Vec::new();
            let mut warnings = Vec::new();
            for c in comparisons {
                let a = c.analyze(db);
                let metric = c
                    .left
                    .first()
                    .and_then(|key| db.find_eval(key))
                    .map_or("指标", |(_, ev)| ev.metric.as_str());
                let title = if c.title.contains(metric) {
                    c.title.clone()
                } else {
                    format!("{} · {metric}", c.title)
                };
                let mut title = title;
                if sides.len() > 2 || sides.values().any(|r| r.len() > 1) {
                    let names = |keys: &[Id]| {
                        let mut names = Vec::new();
                        for (r, _) in keys.iter().filter_map(|k| db.find_eval(k)) {
                            let name = if sides.len() == 1 {
                                run_name(r)
                            } else {
                                crate::card_library::version_name(db, &r.version_id)
                            };
                            if !names.contains(&name) {
                                names.push(name);
                            }
                        }
                        names.join("、")
                    };
                    title = format!("{} → {}\n{title}", names(&c.left), names(&c.right));
                }
                if let (Some(l), Some(r), Some(delta)) = (a.left_mean, a.right_mean, a.delta) {
                    let sign = if delta > 0. { "+" } else { "" };
                    table.push((
                        c.id.clone(),
                        title,
                        number(l, &c.unit),
                        number(r, &c.unit),
                        format!("{sign}{}", number(delta, &a.delta_unit)),
                    ));
                } else {
                    lines.push(Record(
                        c.id.clone(),
                        format!("{title} · 暂不可比，查看两侧条件"),
                    ));
                }
                for issue in a.issues {
                    warnings.push(Warning(format!("{} · {issue}", c.title)));
                }
            }
            let mut narrative = std::mem::take(&mut lines);
            if participants.is_empty() {
                lines.push(Text("尚未登记参与模型与版本".into()));
            } else {
                lines.extend(participants);
            }
            if !table.is_empty() {
                lines.push(Heading("核心指标速览".into()));
                lines.push(Metrics(table));
            }
            let measured = measured_tables(db, &runs);
            if !measured.is_empty() {
                lines.extend(measured);
            } else {
                let manual = db
                    .project
                    .as_ref()
                    .and_then(|p| p.studio.documents.get(id))
                    .and_then(|doc| {
                        doc.blocks.windows(2).find_map(|pair| match pair {
                            [Content::Heading(title), Content::Table(rows)]
                                if matches!(
                                    title.trim(),
                                    "架构核对" | "修复前后" | "结果表" | "实验结果"
                                ) =>
                            {
                                Some((title, rows))
                            }
                            _ => None,
                        })
                    });
                if let Some((title, rows)) = manual.filter(|_| overview) {
                    lines.push(Heading(title.clone()));
                    lines.push(Table(rows.clone()));
                }
                lines.push(Text(
                    if runs.is_empty() {
                        "未登记实测运行，暂无精度对照。"
                    } else {
                        "尚无可核对的指标。"
                    }
                    .into(),
                ));
            }
            if !warnings.is_empty() {
                lines.push(Heading("比较条件与限制".into()));
                lines.extend(warnings);
            }
            lines.append(&mut narrative);
            for r in runs {
                let mut detail = Vec::new();
                if let Some(context) = latest_context(db, &r.id) {
                    detail.extend(
                        context_fields(context)
                            .into_iter()
                            .filter(|(_, s)| !s.is_empty())
                            .map(|(k, v)| Text(format!("{k}　{v}"))),
                    );
                }
                if let Some(params) = r.params.as_object() {
                    for (key, value) in params {
                        if !matches!(key.as_str(), "record_title" | "seed_recorded")
                            && !value.is_null()
                        {
                            detail.push(Text(format!("{key}　{value}")));
                        }
                    }
                    if params.get("seed_recorded").and_then(|p| p.as_bool()) == Some(true) {
                        detail.push(Text(format!("随机种子　{}", r.seed)));
                    }
                }
                if !detail.is_empty() {
                    lines.push(Heading(format!(
                        "{} · {}",
                        crate::card_library::version_name(db, &r.version_id),
                        run_name(r)
                    )));
                    lines.extend(detail);
                }
            }
            let samples = relations::issues(db, id, version);
            if !samples.is_empty() {
                lines.push(Heading(format!("误差分析 · {} 条失败样例", samples.len())));
                for a in samples {
                    self.sample_report(db, a, &mut lines);
                    if let Some(doc) = db
                        .project
                        .as_ref()
                        .and_then(|p| p.studio.documents.get(&a.id))
                    {
                        for b in &doc.blocks {
                            match b {
                                Content::Heading(h) => lines.push(Heading(h.clone())),
                                Content::Paragraph(s) | Content::Formula(s) => {
                                    lines.push(Text(s.clone()))
                                }
                                Content::Table(t) => lines.push(Table(t.clone())),
                                Content::Picture(p) => lines.push(Image(p.clone())),
                                Content::Mention(k) => {
                                    if let Some(c) = self.find(k) {
                                        lines.push(Text(c.title.clone()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if overview {
                let mut obs = db
                    .observations
                    .values()
                    .filter(|o| o.experiment_ids.contains(&e.id))
                    .collect::<Vec<_>>();
                obs.sort_by_key(|o| (o.created_at, &o.id));
                if !obs.is_empty() {
                    lines.push(Heading("观察与限制".into()));
                }
                for o in obs {
                    if e.result.iter().any(|b| b.text.trim() == o.text.trim()) {
                        lines.push(Record(o.id.clone(), format!("原始观察 · {}", o.source)));
                    } else {
                        lines.push(Record(o.id.clone(), o.text.clone()));
                    }
                    if !o.conditions.is_empty()
                        && !e
                            .design
                            .iter()
                            .any(|b| b.text.trim() == o.conditions.trim())
                    {
                        lines.push(Text(o.conditions.clone()));
                    }
                }
                for fig in &e.figures {
                    lines.push(Text(fig.title.clone()));
                    if fig.path.starts_with("artifacts/") {
                        lines.push(Image(fig.path.clone()));
                    }
                }
                self.experiment_findings(db, e, &mut lines);
            }
        } else if let Some((r, ev)) = db
            .runs
            .get(id)
            .map(|r| (r, None))
            .or_else(|| db.find_eval(id).map(|(r, e)| (r, Some(e))))
        {
            for exp in db
                .experiments
                .keys()
                .filter(|key| relations::uses_run(db, key, &r.id))
            {
                lines.push(Text(format!("所属实验 · {}", experiment_name(db, exp))));
            }
            lines.extend(self.measurement_group(db, r, "评测模型", ev));
            for c in db.comparisons.values().filter(|c| {
                c.eval_ids().any(|key| {
                    ev.map_or_else(
                        || r.evals.iter().any(|e| &e.eval_id == key),
                        |e| &e.eval_id == key,
                    )
                })
            }) {
                lines.push(Heading(c.title.clone()));
                self.contrast_report(db, c, &mut lines);
            }
        }
        if let Some(st) = db
            .project
            .as_ref()
            .map(|p| &p.studio)
            .filter(|st| st.is_sample_set(id))
        {
            let samples = st.samples(db, id);
            lines.push(Heading(format!("失败样例 · {}", samples.len())));
            for eid in st.source_experiments(db, id) {
                lines.push(Record(
                    eid.clone(),
                    format!("来源实验 · {}", experiment_name(db, &eid)),
                ));
            }
            for src in &st.functions[id] {
                if !db.anomalies.contains_key(src) && !db.experiments.contains_key(src) {
                    if let Some(c) = self.find(src) {
                        lines.push(Record(src.clone(), format!("来源 · {}", c.title)));
                    }
                }
            }
            lines.push(Text(crate::issues::summary(&samples)));
            for a in samples {
                lines.push(Record(
                    a.id.clone(),
                    format!("{} · {}", a.issue_kind().label(), a.headline()),
                ));
            }
        } else if let Some(a) = db.anomalies.get(id) {
            self.sample_report(db, a, &mut lines);
        } else if let Some(eid) = self.graph.issue_cards.get(id) {
            let samples = relations::issues(db, eid, version);
            lines.push(Record(eid.clone(), experiment_name(db, eid)));
            lines.push(Heading(format!("失败样例 · {}", samples.len())));
            lines.push(Text(crate::issues::summary(&samples)));
            for sample in samples {
                lines.push(Record(sample.id.clone(), sample.headline()));
            }
        } else if let Some(p) = db.phenomena.get(id) {
            if p.statement != p.title {
                lines.push(Text(p.statement.clone()));
            }
            for (label, value) in [("适用边界", &p.boundary), ("判断依据", &p.novelty_basis)]
            {
                if !value.is_empty() {
                    lines.push(Text(format!("{label} · {value}")));
                }
            }
            for o in db.observations.values() {
                for f in o.findings.iter().filter(|f| f.phenomenon_id == id) {
                    lines.push(Record(
                        o.id.clone(),
                        format!("{} · {}", f.relation.label(), o.text),
                    ));
                }
            }
        } else if let Some(h) = db.hypotheses.get(id) {
            lines.push(Text(format!("{} · {}", h.kind.label(), h.origin.label())));
            for prediction in &h.predictions {
                lines.push(Text(format!("预测 · {prediction}")));
            }
            for p in db.predictions.values().filter(|p| p.hypothesis_id == id) {
                lines.push(Record(p.id.clone(), format!("预测 · {}", p.expected)));
            }
            let mut verdicts = db
                .verdicts
                .values()
                .filter(|v| v.hypothesis_id == id)
                .collect::<Vec<_>>();
            verdicts.sort_by_key(|v| v.created_at);
            if verdicts.is_empty() {
                lines.push(Text("尚无实验判定".into()));
            }
            for v in verdicts {
                lines.push(Record(
                    v.id.clone(),
                    format!(
                        "{} · {}",
                        v.verdict.label(),
                        experiment_name(db, &v.experiment_id)
                    ),
                ));
                if !v.note.is_empty() {
                    lines.push(Text(v.note.clone()));
                }
            }
        }
        if lines.is_empty() {
            if let Some(card) = self.find(id) {
                lines.push(Heading(format!("{}报告", card.label)));
                if !card.meta.is_empty() {
                    lines.push(Text(card.meta.clone()));
                }
                if let Some(n) = self.graph.nodes.get(id) {
                    if !n.body.is_empty() && n.body != card.title && n.body != card.meta {
                        lines.push(Text(n.body.clone()));
                    }
                }
            }
        }
        if let Some(v) = db.versions.get(id).filter(|v| v.parent_id.is_some()) {
            let parent = v.parent_id.as_ref().unwrap();
            let mut intro = vec![self.model_line(parent, "相比父版本")];
            for note in &v.changes_summary {
                if !note.trim().is_empty() {
                    intro.push(Text(note.clone()));
                }
            }
            let mut gaps = Vec::new();
            let mut details = Vec::new();
            lines.retain(|line| !matches!(line,Text(s) if v.changes_summary.contains(s)));
            for (kind, detail) in version_changes(db, id) {
                if kind == "缺记录" {
                    gaps.push(Text(detail));
                } else if matches!(kind.as_str(), "说明" | "接口") {
                    details.push(Delta(kind, detail));
                } else {
                    intro.push(Delta(kind, detail));
                }
            }
            if !details.is_empty() {
                intro.push(Details(
                    format!("组件说明与接口变化 · {}", details.len()),
                    details,
                ));
            }
            if !gaps.is_empty() {
                intro.push(Details(
                    format!("{} 项参数只在一侧记录，无法判断是否改变", gaps.len()),
                    gaps,
                ));
            }
            intro.append(&mut lines);
            lines = intro;
        }
        let trace = self.code_trace(db, id);
        if db.experiments.contains_key(id) {
            let mut data = vec![vec!["实验代码溯源".into(), "记录".into()]];
            for (k, v) in trace {
                if v != "未记录" {
                    data.push(vec![k.into(), v]);
                }
            }
            if data.len() > 1 {
                lines.push(Table(data));
            }
            return lines;
        }
        if !trace.is_empty() {
            let title = "版本代码溯源";
            lines.push(Details(
                title.into(),
                trace
                    .into_iter()
                    .map(|(k, v)| Text(format!("{k}　{v}")))
                    .collect(),
            ));
        }
        if db.versions.contains_key(id) {
            for m in db
                .method_maps
                .values()
                .filter(|m| relations::mapped(db, m, id))
            {
                lines.push(Method(
                    id.into(),
                    m.id.clone(),
                    format!("方法流程 · {}", m.title),
                ));
            }
        }
        if let Some(sources) = db.project.as_ref().and_then(|p| p.studio.sources.get(id)) {
            lines.push(Heading("归纳来源".into()));
            for k in sources {
                if let Some(c) = self.find(k) {
                    lines.push(Record(k.clone(), format!("{} · {}", c.label, c.title)));
                } else {
                    lines.push(Warning("一张来源卡片已缺失".into()));
                }
            }
        } else if !db.experiments.contains_key(id)
            && !self.graph.issue_cards.contains_key(id)
            && !db
                .project
                .as_ref()
                .is_some_and(|p| p.studio.is_sample_set(id))
        {
            let children = self.tree.children(id);
            let entries: Vec<_> = children
                .iter()
                .filter_map(|k| self.find(k))
                .map(|c| Record(c.id.clone(), format!("{} · {}", c.label, c.title)))
                .collect();
            if !entries.is_empty() {
                lines.push(Details(format!("组成卡片 · {}", entries.len()), entries));
            }
        }
        let mut groups = Vec::new();
        for (label, items) in self.relation_properties(db, id, version) {
            let mut rows = Vec::new();
            for (key, title, roles) in items {
                let text = format!("{} · {title}", roles.join("、"));
                rows.push(if db.versions.contains_key(&key) {
                    Framework(key, text)
                } else {
                    Record(key, text)
                });
            }
            groups.push(Details(format!("{label} · {}", rows.len()), rows));
        }
        if !groups.is_empty() {
            lines.push(Details("关联属性".into(), groups));
        }
        lines
    }
}
