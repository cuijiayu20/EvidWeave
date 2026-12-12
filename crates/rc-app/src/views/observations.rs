//! Sources, follow-up measurements and predictions. No assumed order of entry.
use super::{warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use egui::{ComboBox, ScrollArea, TextEdit, Ui};
use rc_core::evidence::{Coverage, Finding, PredictionMatch, Relation};
use rc_core::{
    format_timestamp_ms as stamp, new_id, now_ms, Db, Id, Kind, Link, Observation, Prediction, Role,
};
use std::collections::BTreeSet;

type Outcome = Result<Option<JumpTarget>, String>;

#[derive(Default)]
pub struct EvidenceState {
    pub filter: Id,
    pub hyp: Id,
    pub(super) selected: Id,
    editing: Option<Draft>,
    focused_prediction: Id,
    open_forecast: bool,
    reveal_editor: bool,
    forecast: Prediction,
    notice: String,
    pub(super) matrix_filter: Id,
}

#[derive(Default)]
struct Draft {
    row: Observation,
    count: String,
    total: String,
}
impl Draft {
    fn from_record(o: &Observation) -> Self {
        Self {
            row: o.clone(),
            count: o.count.map(|n| n.to_string()).unwrap_or_default(),
            total: o.total.map(|n| n.to_string()).unwrap_or_default(),
        }
    }
    fn finish(&self, db: &Db) -> Result<Observation, String> {
        let mut o = self.row.clone();
        let parse = |s: &str| {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                s.trim()
                    .parse::<u64>()
                    .map(Some)
                    .map_err(|_| "请填写非负整数".to_owned())
            }
        };
        o.count = parse(&self.count)?;
        o.total = parse(&self.total)?;
        if o.id.is_empty() {
            o.id = new_id(Kind::Observation);
            o.created_at = now_ms();
        }
        o.validate(db)?;
        Ok(o)
    }
}

fn field(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY));
    });
}
fn multi(ui: &mut Ui, label: &str, selected: &mut Vec<Id>, items: Vec<(Id, String)>) {
    if items.is_empty() {
        return;
    }
    ui.push_id(label, |ui| {
        ComboBox::from_id_salt("add")
            .width(ui.available_width().min(420.))
            .selected_text(format!("{label} · 已选 {}", selected.len()))
            .show_ui(ui, |ui| {
                for (id, text) in &items {
                    let mut on = selected.contains(id);
                    if ui.checkbox(&mut on, text).changed() {
                        if on {
                            selected.push(id.clone())
                        } else {
                            selected.retain(|s| s != id)
                        }
                    }
                }
            });
        for (id, text) in &items {
            if selected.contains(id) {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("移除").clicked() {
                        selected.retain(|s| s != id)
                    }
                    ui.small(text);
                });
            }
        }
    });
}
use super::version_label;

fn evidence_choices(db: &Db) -> Vec<(Id, String)> {
    let mut items = vec![];
    for c in db.comparisons.values() {
        items.push((c.id.clone(), format!("比较 · {}", c.title)))
    }
    for e in db.experiments.values() {
        for f in &e.figures {
            items.push((
                f.id.clone(),
                format!("图表 · {} · {} · {}", e.title, f.title, f.path),
            ));
        }
    }
    for m in db.materials.values() {
        items.push((m.id.clone(), format!("材料 · {}", m.path)));
    }
    for a in db.anomalies.values() {
        items.push((
            a.id.clone(),
            format!("{} · {}", a.issue_kind().label(), a.headline()),
        ))
    }
    for r in db.runs.values() {
        let name = version_label(db, &r.version_id);
        items.push((r.id.clone(), format!("运行 · {name} · {}", r.id)));
        for ev in &r.evals {
            let sl = db
                .slices
                .get(&ev.slice_id)
                .map(|s| s.name.as_str())
                .unwrap_or(&ev.slice_id);
            items.push((
                ev.eval_id.clone(),
                format!(
                    "评测 · {name} · {sl} 第{}版 · {} {} · {}",
                    ev.slice_version, ev.metric, ev.value, ev.eval_id
                ),
            ));
        }
    }
    for v in db.verdicts.values() {
        items.push((
            v.id.clone(),
            format!("判定 · {} · {}", v.verdict.label(), v.note),
        ))
    }
    items
}

fn draft(ui: &mut Ui, db: &Db, d: &mut Draft) {
    let o = &mut d.row;
    if !o.id.is_empty() {
        ui.strong(&o.text);
        ui.weak("保留原始陈述和统计值，可补充来源与关联。重新测量时请另记一条观察。");
    } else {
        ui.add(
            TextEdit::multiline(&mut o.text)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .hint_text("具体看到了什么？可以先只写一句话"),
        );
        field(ui, "观察条件", &mut o.conditions);
    }
    field(ui, "出处或原文", &mut o.source);
    ui.weak("可填论文名、页码、表格行列、曲线位置或原文摘录。");
    ui.horizontal_wrapped(|ui| {
        ui.label("关联的现象");
        ComboBox::from_id_salt("add_phen")
            .selected_text("添加现象")
            .show_ui(ui, |ui| {
                for p in db.phenomena.values() {
                    if !o.findings.iter().any(|f| f.phenomenon_id == p.id)
                        && ui.button(&p.title).clicked()
                    {
                        o.findings.push(Finding {
                            phenomenon_id: p.id.clone(),
                            relation: Relation::Discovery,
                        });
                        ui.close();
                    }
                }
            });
    });
    o.findings.retain_mut(|f| {
        let mut keep = true;
        ui.push_id(&f.phenomenon_id, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("移除").clicked() {
                    keep = false
                }
                ui.label(
                    db.phenomena
                        .get(&f.phenomenon_id)
                        .map(|p| &p.title)
                        .unwrap_or(&f.phenomenon_id),
                );
                ComboBox::from_id_salt("nature")
                    .selected_text(f.relation.label())
                    .show_ui(ui, |ui| {
                        for r in Relation::ALL {
                            ui.selectable_value(&mut f.relation, r, r.label());
                        }
                    });
            })
        });
        keep
    });
    multi(
        ui,
        "实验",
        &mut o.experiment_ids,
        db.experiments
            .values()
            .map(|e| (e.id.clone(), e.title.clone()))
            .collect(),
    );
    multi(
        ui,
        "证据 · 比较、样本、评测或运行",
        &mut o.evidence,
        evidence_choices(db),
    );
    if !db.predictions.is_empty() {
        ComboBox::from_id_salt("match_predictions")
            .width(ui.available_width().min(420.))
            .selected_text("选择要对照的预测")
            .show_ui(ui, |ui| {
                for p in db.predictions.values() {
                    let mut selected = o.prediction_ids.contains(&p.id);
                    let saved = db.observations.get(&o.id)
                        .is_some_and(|old| old.prediction_matches.contains_key(&p.id));
                    if ui.add_enabled(!saved, egui::Checkbox::new(&mut selected, &p.expected)).changed() {
                        if selected {
                            o.prediction_ids.push(p.id.clone());
                        } else {
                            o.prediction_ids.retain(|id| id != &p.id);
                            o.prediction_matches.remove(&p.id);
                        }
                    }
                }
            });
        for id in &o.prediction_ids {
            let Some(pred) = db.predictions.get(id) else { continue };
            ui.push_id(id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(&pred.expected);
                    if let Some(saved) = db.observations.get(&o.id).and_then(|old| old.prediction_matches.get(id)) {
                        ui.weak(saved.label());
                        return;
                    }
                    let mut choice = o.prediction_matches.get(id).copied();
                    ComboBox::from_id_salt("agreement")
                        .selected_text(choice.map_or("尚未判断", PredictionMatch::label))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, None, "尚未判断");
                            for item in PredictionMatch::ALL {
                                ui.selectable_value(&mut choice, Some(item), item.label());
                            }
                        });
                    if let Some(value) = choice {
                        o.prediction_matches.insert(id.clone(), value);
                    } else {
                        o.prediction_matches.remove(id);
                    }
                });
            });
        }
    }
    if o.id.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label("覆盖情况");
            for item in Coverage::ALL {
                ui.selectable_value(&mut o.coverage, item, item.label());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("发生数");
            ui.add(TextEdit::singleline(&mut d.count).desired_width(65.));
            ui.label("总数");
            ui.add(TextEdit::singleline(&mut d.total).desired_width(65.));
            ui.label("统计单位");
            ui.add(
                TextEdit::singleline(&mut o.unit)
                    .hint_text("例如目标")
                    .desired_width(105.),
            );
        });
        field(ui, "研究者判断", &mut o.judgment);
    }
}
impl EvidenceState {
    pub(crate) fn clear_matrix_filter(&mut self) {
        self.matrix_filter.clear();
    }
    pub fn focus(&mut self, id: &str) {
        self.selected = id.into();
        self.filter.clear();
        self.reveal_editor = true;
    }
    pub fn focus_prediction(&mut self, id: &str) {
        self.focused_prediction = id.into();
    }
    pub fn observations(&mut self, ui: &mut Ui, submit: &mut Submit, db: &mut Db) -> Outcome {
        let mut jump = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.editing.is_none(), egui::Button::new("＋ 记录观察"))
                .clicked()
            {
                let mut d = Draft::default();
                if db.phenomena.contains_key(&self.filter) {
                    d.row.findings.push(Finding {
                        phenomenon_id: self.filter.clone(),
                        relation: Relation::Discovery,
                    });
                }
                self.editing = Some(d);
                self.reveal_editor = true;
                self.notice.clear();
            }
            ComboBox::from_id_salt("filter_phen")
                .selected_text(
                    db.phenomena
                        .get(&self.filter)
                        .map(|p| p.title.as_str())
                        .unwrap_or("全部现象与独立观察"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filter, String::new(), "全部现象与独立观察");
                    for p in db.phenomena.values() {
                        ui.selectable_value(&mut self.filter, p.id.clone(), &p.title);
                    }
                });
        });
        ScrollArea::vertical()
            .id_salt("observation_notes")
            .show(ui, |ui| -> Result<(), String> {
                if std::mem::take(&mut self.reveal_editor) {
                    ui.scroll_to_cursor(Some(egui::Align::TOP));
                }
                if let Some(d) = self.editing.as_mut() {
                    let mut save = false;
                    let mut cancel = false;
                    ui.group(|ui| {
                        ui.set_width((ui.available_width() - 8.).max(120.));
                        draft(ui, db, d);
                        if !self.notice.is_empty() {
                            warn_box(ui, &self.notice);
                        }
                        ui.horizontal(|ui| {
                            save = ui.button("保存观察").clicked();
                            cancel = ui.button("取消").clicked();
                        });
                    });
                    if save {
                        match d.finish(db) {
                            Ok(o) => {
                                let id = o.id.clone();
                                submit(db, Command::new(db, "记录观察", vec![Change::put(db, o)]))?;
                                self.focus(&id);
                                self.editing = None;
                                self.notice.clear();
                            }
                            Err(msg) => self.notice = msg,
                        }
                    } else if cancel {
                        self.editing = None;
                        self.notice.clear();
                    }
                }
                let choices = evidence_choices(db);
                let mut rows: Vec<_> = db
                    .observations
                    .values()
                    .filter(|o| self.filter.is_empty() || o.references(&self.filter))
                    .collect();
                rows.sort_by_key(|o| (o.id != self.selected, std::cmp::Reverse(o.created_at)));
                if rows.is_empty() {
                    ui.weak("可先摘录一条论文观察，之后再关联现象、预测、样本或评测。");
                }
                for o in rows {
                    ui.push_id(&o.id, |ui| {
                        ui.group(|ui| {
                            ui.set_width((ui.available_width() - 8.).max(120.));
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(&o.text);
                                ui.weak(o.summary());
                                if self.editing.is_none() && ui.small_button("补充关联").clicked()
                                {
                                    self.editing = Some(Draft::from_record(o));
                                    self.reveal_editor = true;
                                }
                                if ui.link("追溯相关决策").clicked() {
                                    jump = Some(JumpTarget::Revision(o.id.clone()));
                                }
                            });
                            ui.small(format!(
                                "记录于 {}  {}  {}",
                                stamp(o.created_at),
                                o.conditions,
                                o.source
                            ));
                            if !o.judgment.is_empty() {
                                ui.label(format!("判断 · {}", o.judgment));
                            }
                            ui.horizontal_wrapped(|ui| {
                                for f in &o.findings {
                                    if let Some(p) = db.phenomena.get(&f.phenomenon_id) {
                                        if ui
                                            .link(format!("{} · {}", f.relation.label(), p.title))
                                            .clicked()
                                        {
                                            jump = Some(JumpTarget::Phenomenon(p.id.clone()));
                                        }
                                    }
                                }
                                for id in &o.experiment_ids {
                                    if let Some(e) = db.experiments.get(id) {
                                        let source = o.borrowed_evidence(db, id);
                                        if !source.is_empty() {
                                            ui.weak(format!("「{}」引用了「{}」的结果。", e.title, source.join("、")));
                                        }
                                        if ui.link(&e.title).clicked() {
                                            jump = Some(JumpTarget::Experiment(id.clone()));
                                        }
                                    }
                                }
                                for id in &o.prediction_ids {
                                    if let Some(p) = db.predictions.get(id) {
                                        let relation = o.prediction_matches.get(id).map_or("对照预测", |m| m.label());
                                        if ui.link(format!("{relation} · {}", p.expected)).clicked() {
                                            jump = Some(JumpTarget::Prediction(id.clone()));
                                        }
                                    }
                                }
                            });
                            for ev in &o.evidence {
                                let label = choices
                                    .iter()
                                    .find(|(id, _)| id == ev)
                                    .map(|x| &x.1)
                                    .unwrap_or(ev);
                                let target = if db.comparisons.contains_key(ev) {
                                    Some(JumpTarget::Comparison(ev.clone()))
                                } else if let Some(e) = db
                                    .experiments
                                    .values()
                                    .find(|e| e.figures.iter().any(|f| &f.id == ev))
                                {
                                    Some(JumpTarget::Experiment(e.id.clone()))
                                } else if db.verdicts.contains_key(ev) {
                                    Some(JumpTarget::Verdict(ev.clone()))
                                } else if let Some(a) = db.anomalies.get(ev) {
                                    super::tree_focus::destination(db, &a.id)
                                        .or_else(|| db.runs.get(&a.run_id).map(|r| JumpTarget::RunContext(r.id.clone())))
                                } else {
                                    rc_core::derive::evidence_to_run(db, ev).map(|r| {
                                        JumpTarget::RunEval {
                                            run_id: r.id.clone(),
                                            eval_id: db.find_eval(ev).map(|_| ev.clone()),
                                        }
                                    })
                                };
                                if let Some(t) = target {
                                    if ui.link(label).clicked() {
                                        jump = Some(t)
                                    }
                                } else {
                                    ui.label(label);
                                }
                            }
                        })
                    });
                }
                Ok(())
            })
            .inner?;
        Ok(jump)
    }
    pub fn matrix(&mut self, ui: &mut Ui, db: &Db) -> Outcome {
        let mut jump = None;
        ui.label("按现象、条件与版本复查。点击单元格查看当次证据，空白记录不计为零。");
        ComboBox::from_id_salt("matrix_scope")
            .selected_text(
                db.phenomena
                    .get(&self.matrix_filter)
                    .map(|p| p.title.as_str())
                    .unwrap_or("全部现象"),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.matrix_filter, String::new(), "全部现象");
                for p in db.phenomena.values() {
                    ui.selectable_value(&mut self.matrix_filter, p.id.clone(), &p.title);
                }
            });
        let available = ui.available_width();
        let first = (available * 0.25).clamp(145., 200.);
        let mut versions: Vec<_> = db.versions.values()
            .filter(|v| !super::evaluation_tools::is_tool(db, &v.id)).collect();
        let cell =
            ((available - first - 24.) / versions.len().max(1) as f32 - 12.).clamp(116., 175.);
        if first + (cell + 12.) * versions.len() as f32 > available {
            ui.weak("横向滚动可查看其余版本");
        }
        ScrollArea::both().id_salt("retest_matrix").show(ui, |ui| {
            versions.sort_by_key(|v| (&v.baseline_id, v.created_at));
            egui::Grid::new("phen_version")
                .striped(true)
                .spacing([12., 10.])
                .show(ui, |ui| {
                    ui.strong("现象与观察条件");
                    for v in &versions {
                        ui.vertical(|ui| {
                            ui.set_width(cell);
                            if ui.link(version_label(db, &v.id)).clicked() {
                                if let Some(b) = &v.baseline_id {
                                    jump = Some(JumpTarget::BaselineComponent {
                                        baseline_id: b.clone(),
                                        version_id: v.id.clone(),
                                        lineage_id: None,
                                    });
                                }
                            }
                        });
                    }
                    ui.end_row();
                    for p in db
                        .phenomena
                        .values()
                        .filter(|p| self.matrix_filter.is_empty() || p.id == self.matrix_filter)
                    {
                        let records: Vec<_> = db
                            .observations
                            .values()
                            .filter(|o| o.references(&p.id))
                            .collect();
                        let mut conditions: BTreeSet<_> = records
                            .iter()
                            .filter(|o| o.version_id(db).is_some())
                            .map(|o| rc_core::research::Scope::of(db, &o.id, &o.conditions))
                            .collect();
                        if conditions.is_empty() {
                            conditions.insert(rc_core::research::Scope::of(
                                db,
                                &p.id,
                                &p.conditions,
                            ));
                        }
                        for scope in conditions {
                            let condition = scope.label(db);
                            ui.vertical(|ui| {
                                ui.set_width(first);
                                if ui.link(&p.title).clicked() {
                                    jump = Some(JumpTarget::Phenomenon(p.id.clone()));
                                }
                                if !condition.is_empty() {
                                    ui.small(condition);
                                }
                            });
                            for v in &versions {
                                ui.vertical(|ui| {
                                    ui.set_width(cell);
                                    let mut found = false;
                                    for o in &records {
                                        if rc_core::research::Scope::of(db, &o.id, &o.conditions)
                                            == scope
                                            && o.version_id(db) == Some(&v.id)
                                        {
                                            found = true;
                                            if ui
                                                .link(o.summary())
                                                .on_hover_text(format!(
                                                    "{} · {}\n{}\n{}",
                                                    stamp(o.created_at),
                                                    o.text,
                                                    o.conditions,
                                                    o.judgment
                                                ))
                                                .clicked()
                                            {
                                                jump = Some(JumpTarget::Observation(o.id.clone()));
                                            }
                                        }
                                    }
                                    if !found {
                                        let planned = rc_core::evidence::planned_retests(db, &p.id)
                                            .any(|e| {
                                                db.links.find(e, Role::Plans, &v.id).is_some()
                                            });
                                        ui.weak(if planned {
                                            "已计划 · 未复测"
                                        } else {
                                            "未复测"
                                        });
                                    }
                                });
                            }
                            ui.end_row();
                        }
                    }
                });
            ui.separator();
            ui.strong("仅凭来源无法归入单一版本的观察");
            for o in db.observations.values().filter(|o| {
                (self.matrix_filter.is_empty() || o.references(&self.matrix_filter))
                    && o.version_id(db).is_none()
            }) {
                if ui.link(&o.text).clicked() {
                    jump = Some(JumpTarget::Observation(o.id.clone()));
                }
            }
        });
        Ok(jump)
    }

    pub fn predictions(&mut self, ui: &mut Ui, submit: &mut Submit, db: &mut Db) -> Outcome {
        if let Some(pred) = db.predictions.get(&self.focused_prediction) {
            self.hyp = pred.hypothesis_id.clone();
        }
        self.focused_prediction.clear();
        let mut jump = None;
        ScrollArea::vertical()
            .id_salt("predictions")
            .show(ui, |ui| -> Result<(), String> {
                let Some(first) = db.hypotheses.values().next() else {
                    ui.label("先从现象记录一个解释，再在这里写下它预期会发生什么。");
                    return Ok(());
                };
                if !db.hypotheses.contains_key(&self.hyp) {
                    self.hyp = first.id.clone();
                }
                let h = &db.hypotheses[&self.hyp];
                ComboBox::from_id_salt("which_hypothesis")
                    .width(ui.available_width().min(560.))
                    .truncate()
                    .selected_text(format!("假设 {} · {}", h.seq, h.statement))
                    .show_ui(ui, |ui| {
                        for h in db.hypotheses.values() {
                            ui.selectable_value(
                                &mut self.hyp,
                                h.id.clone(),
                                format!("假设 {} · {}", h.seq, h.statement),
                            );
                        }
                    });
                let h = &db.hypotheses[&self.hyp];
                ui.horizontal_wrapped(|ui| {
                    for p in db
                        .links
                        .targets(&self.hyp, Role::Explains)
                        .filter_map(|id| db.phenomena.get(id))
                    {
                        if ui.link(&p.title).clicked() {
                            jump = Some(JumpTarget::Phenomenon(p.id.clone()));
                        }
                    }
                    for a in db
                        .links
                        .targets(&self.hyp, Role::Explains)
                        .filter_map(|id| db.anomalies.get(id))
                    {
                        if ui
                            .link(format!("解释{} · {}", a.issue_kind().label(), a.headline()))
                            .on_hover_text(&a.description)
                            .clicked()
                        {
                            jump = super::tree_focus::destination(db, &a.id)
                                .or_else(|| db.runs.get(&a.run_id).map(|r| JumpTarget::RunContext(r.id.clone())));
                        }
                    }
                    for id in db.links.targets(&self.hyp, Role::Concerns) {
                        if let Some((snap, c)) = db.resolve_lineage(id) {
                            if let Some((b, v)) = db.versions.values().find_map(|v| {
                                let b = v.baseline_id.as_ref()?;
                                (db.snapshot_of_version(&v.id)?.id == snap.id).then_some((b, v))
                            }) {
                                if ui.link(format!("怀疑涉及 · {}", c.title)).clicked() {
                                    jump = Some(JumpTarget::BaselineComponent {
                                        baseline_id: b.clone(),
                                        version_id: v.id.clone(),
                                        lineage_id: Some(id.clone()),
                                    });
                                }
                            }
                        }
                    }
                });
                let mut toggle = None;
                ui.collapsing("关联现象、异常样本和可疑组件", |ui| {
                    ui.weak("标记怀疑涉及的组件，实测异常位置仍保留在样本上。");
                    let mut select = |role: Role, id: &str, label: String| {
                        let mut on = db.links.find(&h.id, role, id).is_some();
                        if ui
                            .push_id((role.label(), id), |ui| ui.checkbox(&mut on, label))
                            .inner
                            .changed()
                        {
                            toggle = Some((id.to_owned(), role, on));
                        }
                    };
                    for p in db.phenomena.values() {
                        select(Role::Explains, &p.id, format!("解释现象 · {}", p.title));
                    }
                    for a in db.anomalies.values() {
                        select(
                            Role::Explains,
                            &a.id,
                            format!("解释{} · {}", a.issue_kind().label(), a.headline()),
                        );
                    }
                    let mut seen = BTreeSet::new();
                    let mut snaps: Vec<_> = db.snapshots.values().collect();
                    snaps.sort_by_key(|s| std::cmp::Reverse(s.created_at));
                    for s in snaps {
                        let baseline = db
                            .baselines
                            .get(&s.baseline_id)
                            .map(|b| &b.name)
                            .unwrap_or(&s.baseline_id);
                        for c in &s.components {
                            if seen.insert(&c.lineage_id) {
                                select(
                                    Role::Concerns,
                                    &c.lineage_id,
                                    format!("怀疑涉及 · {} · {}", baseline, c.title),
                                );
                            }
                        }
                    }
                });
                let related: Vec<_> = db
                    .hypotheses
                    .values()
                    .filter(|other| {
                        other.id != h.id
                            && (db
                                .links
                                .targets(&h.id, Role::Explains)
                                .any(|p| db.links.find(&other.id, Role::Explains, p).is_some())
                                || [Role::CompetesWith, Role::CoexistsWith]
                                    .iter()
                                    .any(|role| db.links.find(&h.id, *role, &other.id).is_some()))
                    })
                    .map(|h| h.id.clone())
                    .collect();
                for id in &related {
                    let other = &db.hypotheses[id];
                    ui.push_id(id, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("假设 {} · {}", other.seq, other.statement));
                            for role in [Role::CompetesWith, Role::CoexistsWith] {
                                let mut on = db.links.find(&h.id, role, id).is_some();
                                if ui.checkbox(&mut on, role.label()).changed() {
                                    toggle = Some((id.clone(), role, on));
                                }
                            }
                        })
                    });
                }
                if let Some((id, role, on)) = toggle {
                    let mut links = db.links.clone();
                    if on {
                        links
                            .insert_checked(Link::new(&self.hyp, role, id), rc_core::Layer::Project)
                            .map_err(|e| e.to_string())?;
                    } else {
                        links.remove(&self.hyp, role, &id);
                    }
                    submit(
                        db,
                        Command::new(
                            db,
                            "修改假设的关联",
                            vec![Change::Links {
                                before: db.links.clone(),
                                after: links,
                            }],
                        ),
                    )?;
                }
                let open = std::mem::take(&mut self.open_forecast);
                if open {
                    ui.scroll_to_cursor(Some(egui::Align::TOP));
                }
                egui::CollapsingHeader::new("＋ 记录可检验的预测")
                    .open(open.then_some(true))
                    .show(ui, |ui| -> Result<(), String> {
                        if self.forecast.conditions.is_empty()
                            && self.forecast.expected.is_empty()
                            && self.forecast.target.is_empty()
                        {
                            self.forecast.hypothesis_id = self.hyp.clone();
                        }
                        if self.forecast.hypothesis_id != self.hyp {
                            ui.weak("尚有另一条假设的预测草稿。可切回原假设继续填写。");
                            if ui.button("放弃旧草稿").clicked() {
                                self.forecast = Prediction::default();
                            }
                            return Ok(());
                        }
                        field(ui, "适用条件", &mut self.forecast.conditions);
                        field(ui, "观察对象", &mut self.forecast.target);
                        field(ui, "预期方向或判据", &mut self.forecast.expected);
                        ui.checkbox(&mut self.forecast.retrospective, "已看到结果，事后补写");
                        if ui
                            .add_enabled(
                                !self.forecast.expected.trim().is_empty(),
                                egui::Button::new("保存预测"),
                            )
                            .clicked()
                        {
                            let p = Prediction {
                                id: new_id(Kind::Prediction),
                                created_at: now_ms(),
                                ..self.forecast.clone()
                            };
                            p.validate(db)?;
                            submit(db, Command::new(db, "记录预测", vec![Change::put(db, p)]))?;
                            self.forecast = Prediction::default();
                        }
                        Ok(())
                    })
                    .body_returned
                    .transpose()?;
                ui.separator();
                ui.strong("预测与实际观察");
                ui.weak(
                    "能否区分解释取决于预测的差异。可到「观察与出处」勾选这条观察对应的多条预测。",
                );
                let width = ((ui.available_width() - 50.) / 3.).max(100.);
                egui::Grid::new(("forecast_grid", width.round() as i32))
                    .num_columns(3)
                    .striped(true)
                    .spacing([12., 10.])
                    .show(ui, |ui| {
                        for title in ["假设与条件", "预测", "实际观察与反例"] {
                            ui.strong(title);
                        }
                        ui.end_row();
                        let selected = self.hyp.clone();
                        for id in std::iter::once(&selected).chain(related.iter()) {
                            let h = &db.hypotheses[id];
                            let forecasts: Vec<_> = db
                                .predictions
                                .values()
                                .filter(|p| &p.hypothesis_id == id)
                                .collect();
                            if forecasts.is_empty() && h.predictions.is_empty() {
                                ui.vertical(|ui| {
                                    ui.set_width(width);
                                    ui.label(format!("假设 {} · {}", h.seq, h.statement));
                                });
                                ui.weak("尚未记录预测");
                                ui.weak("—");
                                ui.end_row();
                            }
                            for p in forecasts.iter().copied() {
                                ui.vertical(|ui| {
                                    ui.set_width(width);
                                    if ui
                                        .link(format!("假设 {} · {}", h.seq, h.statement))
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::Hypothesis(id.clone()));
                                    }
                                    ui.small(&p.conditions);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(width);
                                    if !p.target.is_empty() {
                                        ui.small(&p.target);
                                    }
                                    ui.label(&p.expected);
                                    if let Some(t) = p.proposed_at {
                                        ui.weak(format!("提出于 {}", stamp(t)));
                                    }
                                    let how = if p.retrospective { "事后补写于" } else { "录入于" };
                                    ui.weak(format!("{how} {}", stamp(p.created_at)));
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(width);
                                    let mut found = false;
                                    for o in db
                                        .observations
                                        .values()
                                        .filter(|o| o.prediction_ids.contains(&p.id))
                                    {
                                        found = true;
                                        if ui.link(&o.text).clicked() {
                                            jump = Some(JumpTarget::Observation(o.id.clone()));
                                        }
                                        for c in
                                            o.evidence.iter().filter_map(|e| db.comparisons.get(e))
                                        {
                                            if ui.link(format!("比较 · {}", c.title)).clicked() {
                                                jump = Some(JumpTarget::Comparison(c.id.clone()));
                                            }
                                        }
                                        if !o.conditions.is_empty() { ui.small(&o.conditions); }
                                        if let Some(m) = o.prediction_matches.get(&p.id) {
                                            ui.strong(m.label());
                                        } else {
                                            ui.weak("尚未单独判断这条预测");
                                        }
                                        if !o.judgment.is_empty() {
                                            ui.small(format!("对整条观察的说明 · {}", o.judgment));
                                        }
                                    }
                                    if !found {
                                        ui.weak("尚未关联观察");
                                    }
                                });
                                ui.end_row();
                            }
                            for old in h
                                .predictions
                                .iter()
                                .filter(|s| !forecasts.iter().any(|p| p.expected == **s))
                            {
                                ui.label(format!("假设 {} · 原有预测", h.seq));
                                ui.vertical(|ui| {
                                    ui.set_width(width);
                                    ui.label(old);
                                });
                                if ui
                                    .add_enabled(
                                        self.forecast.expected.is_empty()
                                            && self.forecast.conditions.is_empty()
                                            && self.forecast.target.is_empty(),
                                        egui::Button::new("引用原文补充条件").small(),
                                    )
                                    .on_disabled_hover_text("请先保存或清空当前预测草稿")
                                    .clicked()
                                {
                                    self.open_forecast = true;
                                    self.hyp.clone_from(id);
                                    self.forecast = Prediction {
                                        hypothesis_id: id.clone(),
                                        expected: old.clone(),
                                        retrospective: true,
                                        ..Default::default()
                                    };
                                }
                                ui.end_row();
                            }
                        }
                    });
                Ok(())
            })
            .inner?;
        Ok(jump)
    }
}

pub(super) fn motivations(ui: &mut Ui, db: &Db, id: &str, jump: &mut Option<JumpTarget>) {
    for v in db
        .links
        .sources(id, Role::MotivatedBy)
        .filter_map(|v| db.versions.get(v))
    {
        if let Some(b) = &v.baseline_id {
            if ui
                .link(format!("因此改动 · {}", version_label(db, &v.id)))
                .clicked()
            {
                *jump = Some(JumpTarget::BaselineComponent {
                    baseline_id: b.clone(),
                    version_id: v.id.clone(),
                    lineage_id: None,
                });
            }
        }
    }
}

pub(super) fn experiment(
    ui: &mut Ui,
    db: &Db,
    eid: &str,
    jump: &mut Option<JumpTarget>,
) {
    egui::CollapsingHeader::new("查看观察出处与运行条件")
        .id_salt(("experiment_sources", eid))
        .show(ui, |ui| {
            for o in rc_core::evidence::experiment_observations(db, eid) {
                let kinds = o
                    .findings
                    .iter()
                    .map(|r| r.relation.label())
                    .collect::<Vec<_>>()
                    .join("、");
                let source = o.borrowed_evidence(db, eid);
                if !source.is_empty() {
                    ui.weak(format!("引用了「{}」的结果。", source.join("、")));
                }
                if ui.link(format!("{kinds} · {}", o.text)).clicked() {
                    *jump = Some(JumpTarget::Observation(o.id.clone()));
                }
            }
            for (rid, _) in db.links.runs_of(eid) {
                let Some(run) = db.runs.get(rid) else { continue };
                let label = super::experiment_scope::run_label(db, run);
                if ui.link(format!("运行条件 · {label} · {}", super::experiment_scope::seed_label(run))).on_hover_text(rid).clicked() {
                    *jump = Some(JumpTarget::RunContext(rid.clone()));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use egui::{Context, Pos2, RawInput, Rect, Theme};
    use rc_core::{workspace, Store};

    #[test]
    fn evidence45_one_observation_may_agree_with_only_one_prediction() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "检验").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let previous = db.observations["obs_budget"].clone();
        assert!(previous.prediction_matches.is_empty());
        let mut d = Draft::from_record(&previous);
        d.row.prediction_matches.insert("pred_budget_0".into(), PredictionMatch::Contrary);
        d.row.prediction_matches.insert("pred_budget_1".into(), PredictionMatch::Consistent);
        let updated = d.finish(&db).unwrap();
        d.row.prediction_ids.pop();
        assert!(d.finish(&db).is_err());
        let mut history = History::default();
        let cmd = Command::new(&db, "对照预测", vec![Change::put(&db, updated.clone())]);
        history.submit(&store, &mut db, cmd).unwrap();
        assert_eq!(store.load().unwrap().0.observations["obs_budget"], updated);
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.observations["obs_budget"], previous);
    }

    #[test]
    fn observation_source_survives_followup_undo_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let mut history = History::default();
        let mut d = Draft::default();
        d.row.source = "论文 A 第 9 页".into();
        d.row.text = "跨段检索有遗漏".into();
        let first = d.finish(&db).unwrap();
        let id = first.id.clone();
        let cmd = Command::new(&db, "记录论文观察", vec![Change::put(&db, first.clone())]);
        history.submit(&store, &mut db, cmd).unwrap();
        let mut followup = Draft::from_record(&first);
        followup.row.evidence.push("cmp_budget".into());
        followup.row.findings.push(Finding {
            phenomenon_id: "phen_own".into(),
            relation: Relation::Discovery,
        });
        let updated = followup.finish(&db).unwrap();
        let cmd = Command::new(&db, "补充关联", vec![Change::put(&db, updated.clone())]);
        history.submit(&store, &mut db, cmd).unwrap();
        for redo in [false, true] {
            history.step(redo, &store, &mut db).unwrap();
            let loaded = store.load().unwrap().0;
            let o = &loaded.observations[&id];
            assert_eq!(o, if redo { &updated } else { &first });
            assert_eq!(o.created_at, first.created_at);
            assert_eq!(o.source, first.source);
            assert_eq!(
                rc_core::evidence::references(&loaded, "cmp_budget").contains(&id),
                redo
            );
        }
    }

    #[test]
    fn observation_matrix_and_predictions_can_be_browsed_without_writes() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        assert_eq!(version_label(&db, "mv_a0"), "DenseRAG");
        let mut state = EvidenceState::default();
        state.focus("obs_budget");
        state.focus_prediction("pred_budget_1");
        let ctx = Context::default();
        for (theme, width) in [(Theme::Light, 1030.), (Theme::Dark, 440.)] {
            ctx.set_theme(theme);
            for tab in 0..3 {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 610.))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let mut no_writes = |_: &mut Db, _: Command| -> Result<(), String> {
                        panic!("浏览时不应写入")
                    };
                    match tab {
                        0 => state.observations(ui, &mut no_writes, &mut db),
                        1 => state.matrix(ui, &db),
                        _ => state.predictions(ui, &mut no_writes, &mut db),
                    }
                    .unwrap();
                    assert!(
                        ui.min_rect().width() <= width + 1.,
                        "tab={tab} width={width} actual={}",
                        ui.min_rect().width()
                    );
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty());
            }
        }
        assert_eq!(state.hyp, "h_cause_budget");
    }
}
