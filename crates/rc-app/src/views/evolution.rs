//! M4 · 保留旧结论、反例与决策依据，按当时的内容回看。
use super::{badge, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{Frame, RichText, ScrollArea, Stroke, TextEdit, Ui};
use rc_core::evolution::{EvidenceRole, RecordPin, RevisionAction as Action, SourcePin};
use rc_core::{
    format_timestamp_ms as time, new_id, now_ms, Claim, Db, Decision, Id, Kind, Link, Revision,
    Role,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct EvolutionState {
    pub(super) filter: Id,
    pub(super) selected: Id,
    draft: Option<Draft>,
    notice: String,
    scroll_top: bool,
}
#[derive(Default)]
struct Draft {
    action: Action,
    previous: Option<Id>,
    text: String,
    scope: String,
    reason: String,
    rejected: String,
    evidence: Vec<(Id, EvidenceRole)>,
    subjects: BTreeSet<Id>,
    figures: BTreeSet<Id>,
    choices: BTreeMap<Id, (Action, String)>,
    search: String,
}
impl Draft {
    fn from_record(db: &Db, id: &str) -> Self {
        let mut draft = Self::default();
        if let Ok(p) = RecordPin::capture(db, id) {
            draft.previous = Some(p.id);
            draft.action = if db.claims.contains_key(id) {
                Action::Correct
            } else {
                Action::Resume
            };
            draft.subjects = p.subjects.into_iter().collect();
            if draft.action.is_claim() {
                draft.scope = p.scope;
            }
        }
        draft
    }

    fn command(&self, db: &Db) -> Result<(Id, Command), String> {
        let claim = self.action.is_claim();
        let mut next = db.clone();
        let mut changes = Vec::new();
        let id = new_id(if claim { Kind::Claim } else { Kind::Decision });
        let created_at = now_ms();
        if claim {
            let c = Claim {
                figure_ids: self.figures.iter().cloned().collect(),
                id: id.clone(),
                seq: db.next_seq(Kind::Claim),
                statement: self.text.trim().to_owned(),
                scope: self.scope.trim().to_owned(),
                created_at,
                verdict_ids: self
                    .evidence
                    .iter()
                    .filter(|(ev, _)| db.verdicts.contains_key(ev))
                    .map(|(ev, _)| ev.clone())
                    .collect(),
            };
            rc_core::evidence::check_figures(db, &c)?;
            changes.push(Change::put(db, c.clone()));
            next.put(c);
        } else {
            let d = Decision {
                review: None,
                id: id.clone(),
                chose: self.text.trim().to_owned(),
                reason: self.reason.trim().to_owned(),
                rejected: self
                    .rejected
                    .split(['；', ';', '\n'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
                created_at,
            };
            changes.push(Change::put(db, d.clone()));
            next.put(d);
        }
        if !self.subjects.is_empty() {
            let role = if claim { Role::Answers } else { Role::About };
            for subject in &self.subjects {
                let mut link = Link::new(&id, role, subject);
                if !claim {
                    let (action, reason) = self
                        .choices
                        .get(subject)
                        .cloned()
                        .unwrap_or((self.action, String::new()));
                    link.choice = Some(rc_core::evolution::Choice {
                        action,
                        title: name(db, subject),
                        reason,
                    });
                }
                next.links
                    .insert_checked(link, db.layer())
                    .map_err(|err| err.to_string())?;
            }
            changes.push(Change::Links {
                before: db.links.clone(),
                after: next.links.clone(),
            });
        }
        let revision = Revision::capture(
            &next,
            self.action,
            &id,
            self.previous.as_deref(),
            &self.evidence,
            &self.reason,
        )?;
        changes.push(Change::put(db, revision));
        Ok((id, Command::new(db, self.action.label(), changes)))
    }

    fn source(&mut self, ui: &mut Ui, id: &str, text: String) {
        let i = self.evidence.iter().position(|(k, _)| k == id);
        if i.is_none() && !text.contains(self.search.trim()) && !id.contains(self.search.trim()) {
            return;
        }
        ui.push_id(id, |ui| {
            let mut active = i.is_some();
            if ui.checkbox(&mut active, text).changed() {
                if let Some(i) = i {
                    self.evidence.remove(i);
                } else {
                    self.evidence.push((id.to_owned(), EvidenceRole::Context));
                }
            }
            if let Some((_, role)) = self.evidence.iter_mut().find(|(k, _)| k == id) {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("这条记录的作用");
                    for r in EvidenceRole::ALL {
                        ui.selectable_value(role, r, r.label());
                    }
                });
            }
        });
    }
    fn form(&mut self, ui: &mut Ui, db: &Db) {
        let claim = self.action.is_claim();
        if let Some(id) = self.previous.as_ref() {
            ui.weak(format!("原记录 · {}", name(db, id)));
        }
        ui.horizontal_wrapped(|ui| {
            let choices: &[Action] = if claim {
                if self.previous.is_some() {
                    &[Action::Supplement, Action::Correct, Action::Challenge]
                } else {
                    &[Action::Claim]
                }
            } else {
                &[
                    Action::Continue,
                    Action::Pause,
                    Action::Abandon,
                    Action::Resume,
                ]
            };
            for a in choices {
                ui.selectable_value(&mut self.action, *a, a.label());
            }
        });
        let hint = if claim {
            "在什么条件下，观察到了什么？"
        } else {
            "这次决定采取什么做法？"
        };
        ui.add(
            TextEdit::multiline(&mut self.text)
                .desired_rows(2)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        if claim {
            ui.add(
                TextEdit::singleline(&mut self.scope)
                    .hint_text("适用范围、未测条件与限制")
                    .desired_width(f32::INFINITY),
            );
        } else {
            ui.add(
                TextEdit::singleline(&mut self.rejected)
                    .hint_text("舍弃的备选做法（可选，用分号分隔）")
                    .desired_width(f32::INFINITY),
            );
        }
        ui.add(
            TextEdit::multiline(&mut self.reason)
                .desired_rows(2)
                .hint_text(if self.action == Action::Claim {
                    "判断理由（可选）"
                } else {
                    "为什么作出这次取舍或改变判断？"
                })
                .desired_width(f32::INFINITY),
        );
        if claim && db.experiments.values().any(|e| !e.figures.is_empty()) {
            ui.collapsing("引用实验附图", |ui| {
                for e in db.experiments.values() {
                    for fig in &e.figures {
                        let mut checked = self.figures.contains(&fig.id);
                        if ui
                            .checkbox(&mut checked, format!("{} · {}", e.title, fig.title))
                            .changed()
                        {
                            if checked {
                                self.figures.insert(fig.id.clone());
                            } else {
                                self.figures.remove(&fig.id);
                            }
                        }
                    }
                }
            });
        }
        let subjects = if claim {
            "回答的问题"
        } else {
            "涉及的记录"
        };
        ui.collapsing(
            format!("{subjects} · 已选 {} 项", self.subjects.len()),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("subjects")
                    .max_height(155.0)
                    .show(ui, |ui| {
                        let mut subject = |id: &Id| {
                            let mut checked = self.subjects.contains(id);
                            if ui.checkbox(&mut checked, name(db, id)).changed() {
                                if checked {
                                    self.subjects.insert(id.clone());
                                } else {
                                    self.subjects.remove(id);
                                    self.choices.remove(id);
                                }
                            }
                            if checked && !claim {
                                let (action, reason) = self
                                    .choices
                                    .entry(id.clone())
                                    .or_insert((self.action, String::new()));
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt(("subject-action", id))
                                        .selected_text(action.label())
                                        .show_ui(ui, |ui| {
                                            for a in [
                                                Action::Continue,
                                                Action::Pause,
                                                Action::Abandon,
                                                Action::Resume,
                                            ] {
                                                ui.selectable_value(action, a, a.label());
                                            }
                                        });
                                    ui.add(
                                        TextEdit::singleline(reason)
                                            .hint_text("单独说明取舍（可选）")
                                            .desired_width(ui.available_width()),
                                    );
                                });
                            }
                        };
                        db.questions.keys().for_each(&mut subject);
                        if !claim {
                            db.solutions
                                .keys()
                                .chain(db.hypotheses.keys())
                                .chain(db.experiments.keys())
                                .chain(db.phenomena.keys())
                                .chain(db.versions.keys())
                                .chain(db.claims.keys())
                                .for_each(&mut subject);
                        }
                    });
            },
        );
        ui.separator();
        ui.strong(format!("当时的依据 · 已选 {} 项", self.evidence.len()));
        ui.small(if claim {
            "结论至少选一条判定。可同时引用反例、观察和比较。"
        } else {
            "只选择当时已掌握的依据，保留取舍和证据之间的区别。"
        });
        ui.add(
            TextEdit::singleline(&mut self.search)
                .hint_text("筛选判定、观察或比较")
                .desired_width(f32::INFINITY),
        );
        ScrollArea::vertical()
            .id_salt("basis")
            .max_height(200.0)
            .show(ui, |ui| {
                if db.verdicts.is_empty() && claim {
                    ui.weak("还没有判定。可先到「实验与判定」记录依据。");
                }
                for v in db.verdicts.values() {
                    let title = format!(
                        "判定 · {} · {} · {} · {} {}",
                        name(db, &v.experiment_id),
                        name(db, &v.hypothesis_id),
                        v.verdict.label(),
                        v.conditions,
                        v.note
                    );
                    self.source(ui, &v.id, title);
                }
                for o in db.observations.values() {
                    self.source(ui, &o.id, format!("观察 · {} {}", o.text, o.conditions));
                }
                for c in db.comparisons.values() {
                    self.source(ui, &c.id, format!("比较 · {}", c.title));
                }
            });
    }
}

fn name(db: &Db, id: &str) -> String {
    if let Some(c) = db.claims.get(id) {
        return format!("结论 {} · {}", c.seq, c.statement);
    }
    if let Some(d) = db.decisions.get(id) {
        return format!("决策 · {}", d.chose);
    }
    if let Some(h) = db.hypotheses.get(id) {
        return format!("假设 {} · {}", h.seq, h.statement);
    }
    if let Some(q) = db.questions.get(id) {
        return format!("问题 {} · {}", q.seq, q.title);
    }
    if let Some(s) = db.solutions.get(id) {
        return format!("方案 {} · {}", s.seq, s.title);
    }
    if let Some(e) = db.experiments.get(id) {
        return format!("实验 {} · {}", e.seq, e.title);
    }
    if let Some(p) = db.phenomena.get(id) {
        return format!("现象 · {}", p.title);
    }
    if let Some(o) = db.observations.get(id) {
        return format!("观察 · {}", o.text);
    }
    if let Some(c) = db.comparisons.get(id) {
        return format!("比较 · {}", c.title);
    }
    if let Some(v) = db.verdicts.get(id) {
        return format!("判定 · {} {}", v.verdict.label(), v.note);
    }
    if db.versions.contains_key(id) {
        return super::tree_names::version_title(db, id);
    }
    id.to_owned()
}

fn link(ui: &mut Ui, db: &Db, id: &str, label: &str, jump: &mut Option<JumpTarget>) {
    let target = match Kind::of_id(id) {
        Some(Kind::Question) => JumpTarget::Question(id.to_owned()),
        Some(Kind::Hypothesis) => JumpTarget::Hypothesis(id.to_owned()),
        Some(Kind::Solution) => JumpTarget::Solution(id.to_owned()),
        Some(Kind::Phenomenon) => JumpTarget::Phenomenon(id.to_owned()),
        Some(Kind::Experiment) => JumpTarget::Experiment(id.to_owned()),
        Some(Kind::Claim) => JumpTarget::Claim(id.to_owned()),
        Some(Kind::Verdict) => JumpTarget::Verdict(id.to_owned()),
        Some(Kind::Observation) => JumpTarget::Observation(id.to_owned()),
        Some(Kind::Comparison) => JumpTarget::Comparison(id.to_owned()),
        Some(Kind::Decision) => JumpTarget::Revision(id.to_owned()),
        Some(Kind::Version)
            if db
                .versions
                .get(id)
                .and_then(|v| v.baseline_id.as_ref())
                .is_some() =>
        {
            JumpTarget::BaselineComponent {
                baseline_id: db.versions[id].baseline_id.clone().unwrap_or_default(),
                version_id: id.to_owned(),
                lineage_id: None,
            }
        }
        _ => {
            ui.label(label);
            return;
        }
    };
    if ui.link(label).clicked() {
        *jump = Some(target);
    }
}

fn evidence(ui: &mut Ui, db: &Db, p: &RecordPin, jump: &mut Option<JumpTarget>) {
    for (role, pin) in &p.evidence {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let colors = Palette::from_ui(ui);
            let (fg, bg) = if *role == EvidenceRole::Counterexample {
                (colors.warn, colors.warn_bg)
            } else {
                (colors.flow, colors.flow_bg)
            };
            badge(ui, role.label(), fg, bg);
            match pin {
                SourcePin::Verdict(v) => {
                    link(
                        ui,
                        db,
                        &v.id,
                        &format!("判定 · {}", v.verdict.label()),
                        jump,
                    );
                    for id in [&v.experiment_id, &v.hypothesis_id] {
                        link(ui, db, id, &name(db, id), jump);
                    }
                }
                SourcePin::Observation(o) => link(ui, db, &o.id, "查看观察", jump),
                SourcePin::Comparison(c) => {
                    link(ui, db, &c.id, &format!("比较 · {}", c.title), jump)
                }
            }
        });
        match pin {
            SourcePin::Verdict(v) => {
                if !v.conditions.is_empty() {
                    ui.small(format!("条件 · {}", v.conditions));
                } else {
                    ui.weak("判定未记录适用条件");
                }
                if !v.note.is_empty() {
                    ui.label(&v.note);
                }
                for d in &v.domain_pins {
                    ui.small(format!("{} · 当时版本 {} · {}", d.title, d.rev, d.excerpt));
                }
            }
            SourcePin::Observation(o) => {
                ui.label(&o.text);
                if !o.conditions.is_empty() {
                    ui.small(&o.conditions);
                }
                if !o.source.is_empty() {
                    ui.small(&o.source);
                }
            }
            SourcePin::Comparison(c) => {
                if !c.controlled.is_empty() {
                    ui.small(format!("控制项 · {}", c.controlled));
                }
                if !c.other_changes.is_empty() {
                    ui.small(format!("同时变化 · {}", c.other_changes));
                }
            }
        }
        for e in pin.evidence() {
            let pair = db.find_eval(e);
            if let Some(run) = pair.map(|(r, _)| r).or_else(|| db.runs.get(e)) {
                ui.horizontal_wrapped(|ui| {
                    let label = if let Some((_, eval)) = pair {
                        format!(
                            "{} {} · 数据 {} {} · 切片 {} 第 {} 版 · {} 个样本",
                            eval.metric,
                            eval.value,
                            eval.dataset_id,
                            eval.dataset_version,
                            eval.slice_id,
                            eval.slice_version,
                            eval.sample_count
                        )
                    } else {
                        format!("运行 {e}")
                    };
                    if ui.link(label).clicked() {
                        *jump = Some(JumpTarget::RunEval {
                            run_id: run.id.clone(),
                            eval_id: pair.map(|_| e.clone()),
                        });
                    }
                    link(ui, db, &run.version_id, &name(db, &run.version_id), jump);
                    if let Some(version) = db.versions.get(&run.version_id) {
                        ui.small(format!(
                            "代码 {} · 结构 {}",
                            version.commit,
                            version.snapshot_id.as_deref().unwrap_or("未记录")
                        ));
                    }
                });
            } else if let SourcePin::Verdict(v) = pin {
                if let Some(fig) = db
                    .experiments
                    .get(&v.experiment_id)
                    .and_then(|exp| exp.figures.iter().find(|f| f.id == *e))
                {
                    ui.small(format!("图表 · {} · {}", fig.title, fig.path));
                } else {
                    link(ui, db, e, &name(db, e), jump);
                }
            } else {
                link(ui, db, e, &name(db, e), jump);
            }
        }
    }
}

fn snapshot(ui: &mut Ui, db: &Db, p: &RecordPin, jump: &mut Option<JumpTarget>) {
    ui.weak(time(p.created_at));
    ui.strong(&p.text);
    if !p.scope.is_empty() {
        ui.label(format!("适用范围 · {}", p.scope));
    }
    if !p.reason.is_empty() {
        ui.label(format!("理由 · {}", p.reason));
    }
    for f in &p.figures {
        if let Some(e) = db
            .experiments
            .values()
            .find(|e| e.figures.iter().any(|fig| fig.id == f.id))
        {
            if ui.link(format!("原实验附图 · {}", f.title)).clicked() {
                *jump = Some(JumpTarget::Experiment(e.id.clone()));
            }
        } else {
            ui.small(&f.title);
        }
    }
    if !p.rejected.is_empty() {
        ui.label(format!("舍弃 · {}", p.rejected.join("、")));
    }
    ui.horizontal_wrapped(|ui| {
        if db.claims.contains_key(&p.id) {
            link(ui, db, &p.id, "打开原结论", jump);
        }
        for id in &p.subjects {
            if let Some(c) = p.choices.get(id) {
                link(
                    ui,
                    db,
                    id,
                    &format!("{} · {}", c.action.label(), c.title),
                    jump,
                );
                if !c.reason.is_empty() {
                    ui.weak(&c.reason);
                }
            } else {
                link(ui, db, id, &name(db, id), jump);
            }
        }
    });
    if !p.evidence.is_empty() {
        let runs = p.verdict_runs(db);
        ui.small(format!(
            "引用 {} 项依据 · 判定涉及 {} 次运行（已去重）",
            p.evidence.len(),
            runs.len()
        ));
        if db.claims.contains_key(&p.id) {
            let baselines: BTreeSet<_> = runs
                .iter()
                .filter_map(|id| db.runs.get(id).map(|r| r.version_id.as_str()))
                .filter_map(|vid| rc_core::derive::baseline_of_version(db, vid))
                .map(|b| b.id.as_str())
                .collect();
            if baselines.is_empty() {
                ui.weak("这些判定未定位到具体基线。");
            } else {
                let names = db
                    .baselines
                    .values()
                    .filter(|b| baselines.contains(b.id.as_str()))
                    .map(|b| b.name.as_str())
                    .collect::<Vec<_>>();
                ui.small(format!("判定引用的运行来自 {}", names.join("、")));
                let uncovered = db
                    .baselines
                    .values()
                    .filter(|b| !baselines.contains(b.id.as_str()))
                    .map(|b| b.name.as_str())
                    .collect::<Vec<_>>();
                if !uncovered.is_empty() {
                    ui.weak(format!("所引判定未覆盖的基线 · {}", uncovered.join("、")));
                }
            }
        }
        evidence(ui, db, p, jump);
    }
}

impl EvolutionState {
    pub fn focus(&mut self, id: &str) {
        self.scroll_top = true;
        self.filter = id.to_owned();
        self.selected = id.to_owned();
    }
    pub fn new_claim(&mut self) {
        self.scroll_top = true;
        if self.draft.is_none() {
            self.draft = Some(Draft::default());
        }
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);
        let mut save = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text("结论与决策沿革", theme::TITLE).strong());
            if self.draft.is_none() {
                if ui.button("＋ 提出结论").clicked() {
                    self.new_claim();
                }
                if ui.button("＋ 记录决策").clicked() {
                    self.scroll_top = true;
                    self.draft = Some(Draft {
                        action: Action::Continue,
                        ..Draft::default()
                    });
                }
            }
            if !self.filter.is_empty() && ui.button("全部记录").clicked() {
                self.filter.clear();
                self.selected.clear();
            }
        });
        if !self.filter.is_empty() {
            ui.small(format!(
                "相关记录 · {}",
                db.revisions
                    .get(&self.filter)
                    .map(|r| r.title.clone())
                    .unwrap_or_else(|| name(db, &self.filter))
            ));
        }
        let mut history = ScrollArea::vertical()
            .id_salt("evolution_history")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.scroll_top) {
            history = history.vertical_scroll_offset(0.0);
        }
        history.show(ui,|ui|{
            if let Some(draft)=&mut self.draft {
                let mut cancel=false;
                Frame::new().fill(palette.panel).inner_margin(12).corner_radius(theme::CARD_RADIUS).stroke(Stroke::new(1.0,palette.line)).show(ui,|ui|{
                    draft.form(ui,db);
                    if !self.notice.is_empty(){warn_box(ui,&self.notice);}
                    ui.horizontal(|ui|{
                        save=ui.button("保存记录与依据").clicked();
                        cancel=ui.button("取消").clicked();
                    });
                });
                if cancel{self.notice.clear();self.draft=None;}
                ui.add_space(10.0);
            }
            let mut records:Vec<_>=db.claims.values().map(|c|(c.created_at,&c.id)).chain(db.decisions.values().map(|d|(d.created_at,&d.id))).collect();
            records.sort_by(|a,b|b.cmp(a));
            if records.is_empty(){
                ui.weak("这里可以回看原结论、后来出现的证据，以及何时搁置或重启了一个方向。");
                return;
            }
            let mut matches=0;
            let revisions:BTreeMap<_,_>=db.revisions.values().map(|r|(&r.current.id,r)).collect();
            let predecessor=db.revisions.get(&self.filter).or_else(||revisions.get(&self.filter).copied())
                .and_then(|r|r.previous.as_ref()).map(|p|&p.id);
            for (_,id) in records {
                let r=revisions.get(id).copied();
                let legacy;
                let pin=if let Some(r)=r {&r.current}else{
                    legacy=match RecordPin::capture(db,id){Ok(p)=>p,Err(e)=>{warn_box(ui,&e);continue;}};
                    &legacy
                };
                let prev=r.and_then(|v|v.previous.as_ref());
                let selected=self.selected==*id||r.is_some_and(|v|v.id==self.selected);
                if !self.filter.is_empty() && !selected && !pin.references(&self.filter) && !prev.is_some_and(|p|p.references(&self.filter)) && predecessor!=Some(id) && !r.is_some_and(|v|v.id==self.filter){continue;}
                let show=selected || (matches==0 && !db.claims.contains_key(&self.selected) && !db.decisions.contains_key(&self.selected) && !db.revisions.contains_key(&self.selected));
                matches+=1;
                ui.push_id(id,|ui|{
                    Frame::new().fill(palette.panel).inner_margin(10).corner_radius(theme::CARD_RADIUS)
                        .stroke(Stroke::new(1.0,if show {palette.flow}else{palette.line})).show(ui,|ui|{
                        ui.set_min_width((ui.available_width()-4.0).max(80.0));
                        let is_claim=db.claims.contains_key(id);
                        ui.horizontal_wrapped(|ui|{
                            let action=db.decisions.get(id).and_then(|d|d.review.as_ref()).map(|review|review.stance.label()).or_else(||r.map(|v|v.action.label())).unwrap_or(if is_claim {"结论"}else{"决策"});
                            badge(ui,action,palette.flow,palette.flow_bg);
                            ui.small(time(pin.created_at));
                            if ui.selectable_label(show,RichText::new(&pin.text).strong()).clicked(){self.selected=id.clone();}
                            if !show && ui.small_button("展开").clicked(){self.selected=id.clone();}
                        });
                        if !show {return;}
                        ui.horizontal_wrapped(|ui|{
                            if self.draft.is_none() && ui.small_button(if is_claim {"据此补充、修正或质疑"}else{"记录后续取舍"}).clicked(){
                                self.draft=Some(Draft::from_record(db,id));
                                self.notice.clear();
                                self.scroll_top=true;
                                ui.ctx().request_repaint();
                            }
                            if let Some(p)=prev {
                                if ui.small_button("回看上一条").clicked(){self.focus(&p.id);}
                            }
                            for later in db.revisions.values().filter(|v|v.previous.as_ref().is_some_and(|p|p.id==*id)){
                                if ui.small_button(format!("后续 · {} · {}",later.action.label(),time(later.created_at))).clicked(){self.focus(&later.current.id);}
                            }
                        });
                        if let Some(r)=r {
                            if is_claim && !r.reason.is_empty(){ui.label(format!("理由 · {}",r.reason));}
                            if r.recorded_at.abs_diff(r.created_at)>60_000 {ui.weak(format!("录入时间 · {}",time(r.recorded_at)));}
                        }
                        ui.separator();
                        if let Some(p)=prev {
                            let added=pin.evidence.iter().filter(|(_,ev)|!p.evidence.iter().any(|(_,prior)|prior.id()==ev.id())).count();
                            let unchanged=pin.evidence.len()-added;
                            ui.small(format!("本次新增 {added} 项依据，沿用 {unchanged} 项。原记录仍可独立打开。"));
                            ui.columns(2,|cols|{
                                cols[0].strong("原记录");
                                snapshot(&mut cols[0],db,p,&mut jump);
                                cols[1].strong("本次记录");
                                snapshot(&mut cols[1],db,pin,&mut jump);
                            });
                        }else{snapshot(ui,db,pin,&mut jump);}
                    });
                });
                ui.add_space(7.0);
            }
            if matches==0{ui.weak("没有相关历史。可返回全部记录，或在保存结论时勾选需要引用的依据。");}
        });
        if save {
            if let Some(draft) = &self.draft {
                match draft.command(db) {
                    Ok((id, command)) => {
                        submit(db, command)?;
                        self.draft = None;
                        self.filter.clear();
                        self.notice.clear();
                        self.selected = id;
                        self.scroll_top = true;
                    }
                    Err(e) => self.notice = e,
                }
            }
        }
        Ok(jump)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use rc_core::{testutil::tmpdir, workspace, Store};

    #[test]
    fn explicit_evidence_saved_with_links_and_undone_as_one_edit() {
        let dir = tmpdir("evolution-ui");
        let (space, _) = Store::init_space(&dir, "结论").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let mut draft = Draft::from_record(&db, "clm_1");
        draft.text = "边界内有效，延迟是限制因素".into();
        draft.reason = "检查延迟条件".into();
        assert!(draft.command(&db).is_err());
        draft
            .evidence
            .push(("vd_h2".into(), EvidenceRole::Boundary));
        let (id, cmd) = draft.command(&db).unwrap();
        let mut history = History::default();
        history.submit(&store, &mut db, cmd).unwrap();
        let disk = store.load().unwrap().0;
        assert_eq!(disk.claims[&id].verdict_ids, ["vd_h2"]);
        assert!(disk.links.find(&id, Role::Answers, "q_sci_1").is_some());
        assert!(disk
            .revisions
            .values()
            .any(|r| r.references(&id) && r.references("clm_1")));
        history.step(false, &store, &mut db).unwrap();
        assert!(!db.claims.contains_key(&id));
        assert!(db.revisions.values().all(|r| !r.references(&id)));
        history.step(true, &store, &mut db).unwrap();
        assert!(db.claims.contains_key(&id));
        let ctx = egui::Context::default();
        let mut page = EvolutionState::default();
        page.focus(&id);
        for dark in [true, false] {
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 800.),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                page.show(ui, &mut |_, _| panic!("只读浏览"), &mut db)
                    .unwrap();
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            page.new_claim();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
