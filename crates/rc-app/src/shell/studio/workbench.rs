//! Project-local workbench. Navigation is transient, all writes use History.
use super::*;
use rc_core::{
    card_library::version_name,
    derive,
    history::{Change, Command},
    new_id, now_ms,
    research::Topic,
    workbench::{self as wb, Coverage, Review, Stance},
    Kind, Link, Role,
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(in crate::shell) struct State {
    pub(in crate::shell) selected: Id,
    pub(in crate::shell) tab: usize,
    trace: Id,
    operator: Id,
    compare: Id,
    motion: bool,
    reverse: bool,

    condition: String,
    filter_hyp: Id,
    hyp: Id,
    verdict: Id,
    version: Id,
    review: Review,
    reason: String,
    draft: Option<Form>,
    title: String,
    expected: String,
    target: String,
    when: String,
    error: String,
    picked: BTreeSet<Id>,
    attach: Id,
}
#[derive(Clone, PartialEq)]
enum Form {
    Question(bool),
    Hypothesis,
    Prediction(Id, Id),
    Attach,
    Test(Id),
}
fn rec(ui: &mut Ui, go: &mut Option<Go>, id: &str, label: &str) {
    let p = Palette::from_ui(ui);
    if ui
        .add(
            egui::Label::new(text(label, 14.).color(p.flow))
                .wrap()
                .sense(Sense::click()),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *go = Some(Go::Open(id.to_owned()));
    }
}
fn heading(ui: &mut Ui, label: &str, n: usize) {
    let p = Palette::from_ui(ui);
    ui.horizontal(|ui| {
        ui.label(text(label, 16.).strong());
        ui.label(text(n.to_string(), 13.).color(p.muted));
    });
    ui.add_space(5.);
}
fn short(v: &str) -> String {
    if v.chars().count() > 28 {
        format!("{}…", v.chars().take(27).collect::<String>())
    } else {
        v.to_owned()
    }
}
fn opt(ui: &mut Ui, salt: &str, id: &mut Id, items: Vec<(Id, String)>, empty: &str) {
    let current = items
        .iter()
        .find(|(i, _)| i == id)
        .map(|(_, s)| short(s))
        .unwrap_or_else(|| empty.into());
    egui::ComboBox::from_id_salt(salt)
        .selected_text(current)
        .width(ui.available_width().clamp(130., 380.))
        .show_ui(ui, |ui| {
            ui.set_max_width(480.);
            ui.selectable_value(id, String::new(), empty);
            for (k, s) in items {
                ui.selectable_value(id, k, s);
            }
        });
}
impl State {
    pub(in crate::shell) fn select(&mut self, id: &str) {
        *self = Self {
            selected: id.into(),
            ..Self::default()
        };
    }
    fn form(&mut self, form: Form) {
        self.draft = Some(form);
        self.title.clear();
        self.expected.clear();
        self.target.clear();
        self.when.clear();
        self.attach.clear();
        self.error.clear();
    }
    pub(super) fn saved(&mut self, focus: Option<Id>) {
        if let Some(id) = focus {
            self.select(&id);
            return;
        }
        if self.tab == 3 && self.draft.is_none() {
            self.review = Review::default();
            self.reason.clear();
            self.version.clear();
            self.verdict.clear();
        }
        self.draft = None;
        self.error.clear();
    }
    fn submit(&mut self, go: &mut Option<Go>, r: Result<Command>, focus: Option<Id>) {
        match r {
            Ok(cmd) => *go = Some(Go::CommitStudy(Box::new(cmd), focus)),
            Err(err) => self.error = err,
        }
    }
    fn save_form(&mut self, db: &Db, form: &Form, go: &mut Option<Go>) {
        let q = self.selected.clone();
        let t = self.title.trim().to_owned();
        let mut focus = None;
        let mut changes = vec![];
        let mut links = db.links.clone();
        let relation = match form {
            Form::Question(child) => {
                if t.is_empty() {
                    self.error = "请填写研究问题".into();
                    return;
                }
                let id = new_id(Kind::Question);
                changes.push(Change::put(
                    db,
                    rc_core::Question {
                        id: id.clone(),
                        seq: db.next_seq(Kind::Question),
                        parent_id: child.then_some(q.clone()),
                        kind: Default::default(),
                        title: t,
                        body: vec![],
                        closed: false,
                        created_at: now_ms(),
                    },
                ));
                focus = Some(id);
                None
            }
            Form::Hypothesis => {
                if t.is_empty() {
                    self.error = "请写下可检验的解释".into();
                    return;
                }
                let id = new_id(Kind::Hypothesis);
                changes.push(Change::put(
                    db,
                    rc_core::Hypothesis {
                        id: id.clone(),
                        seq: db.next_seq(Kind::Hypothesis),
                        kind: Default::default(),
                        origin: Default::default(),
                        statement: t,
                        predictions: vec![],
                        created_at: now_ms(),
                    },
                ));
                Some(Link::new(&id, Role::Addresses, &q))
            }
            Form::Attach => {
                if self.attach.is_empty() {
                    self.error = "请先选择记录".into();
                    return;
                }
                if db.phenomena.contains_key(&self.attach) {
                    Some(Link::new(&q, Role::SourcedFrom, &self.attach))
                } else {
                    Some(Link::new(&self.attach, Role::Addresses, &q))
                }
            }
            Form::Test(e) => {
                if !db.hypotheses.contains_key(&self.attach) {
                    self.error = "请先选择假设".into();
                    return;
                }
                Some(Link::new(e, Role::Tests, &self.attach))
            }
            Form::Prediction(e, h) => {
                self.submit(
                    go,
                    wb::prediction_command(db, e, h, &self.when, &self.target, &self.expected),
                    None,
                );
                return;
            }
        };
        if let Some(l) = relation {
            if let Err(err) = links.insert_checked(l, db.layer()) {
                self.error = err.to_string();
                return;
            }
            changes.push(Change::Links {
                before: db.links.clone(),
                after: links,
            });
        }
        self.submit(go, Ok(Command::new(db, "整理研究问题", changes)), focus);
    }
    fn editor(&mut self, ui: &mut Ui, db: &Db, go: &mut Option<Go>) {
        let Some(form) = self.draft.clone() else {
            return;
        };
        let title = match &form {
            Form::Question(false) => "新建研究问题",
            Form::Question(true) => "提炼子问题",
            Form::Hypothesis => "添加成因假设",
            Form::Prediction(..) => "记录预测",
            Form::Attach => "关联现有记录",
            Form::Test(_) => "补充检验假设",
        };
        let mut open = true;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .default_width(440.)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                ui.set_width(420.);
                match &form {
                    Form::Prediction(e, h) => {
                        if let (Some(exp), Some(hyp)) =
                            (db.experiments.get(e), db.hypotheses.get(h))
                        {
                            ui.strong(&exp.title);
                            ui.label(format!("H{}  {}", hyp.seq, hyp.statement));
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.when)
                                .desired_width(f32::INFINITY)
                                .hint_text("条件，如雨强、距离和版本"),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.target)
                                .desired_width(f32::INFINITY)
                                .hint_text("指标或观察对象"),
                        );
                        ui.add(
                            egui::TextEdit::multiline(&mut self.expected)
                                .desired_width(f32::INFINITY)
                                .hint_text("如果假设成立，应观察到什么变化？"),
                        );
                        ui.weak("已有实测、观察或结果时，新预测会标记为事后补记。");
                    }
                    Form::Attach | Form::Test(_) => {
                        let q = &self.selected;
                        let mut choices = vec![];
                        if matches!(form, Form::Attach) {
                            for p in db
                                .phenomena
                                .values()
                                .filter(|p| db.links.find(q, Role::SourcedFrom, &p.id).is_none())
                            {
                                choices.push((p.id.clone(), format!("现象 · {}", p.title)));
                            }
                            for e in db
                                .experiments
                                .values()
                                .filter(|e| db.links.find(&e.id, Role::Addresses, q).is_none())
                            {
                                choices.push((e.id.clone(), format!("实验 · {}", e.title)));
                            }
                        }
                        for h in db.hypotheses.values() {
                            let linked = if let Form::Test(e) = &form {
                                db.links.find(e, Role::Tests, &h.id)
                            } else {
                                db.links.find(&h.id, Role::Addresses, q)
                            };
                            if linked.is_none() {
                                choices
                                    .push((h.id.clone(), format!("H{} · {}", h.seq, h.statement)));
                            }
                        }
                        opt(ui, "attach", &mut self.attach, choices, "选择项目内记录");
                    }
                    _ => {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.title)
                                .desired_width(f32::INFINITY)
                                .desired_rows(3)
                                .hint_text(title),
                        );
                    }
                }
                if !self.error.is_empty() {
                    ui.colored_label(Palette::from_ui(ui).warn, &self.error);
                }
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "保存").clicked() {
                        self.save_form(db, &form, go);
                    }
                    if ui.button("取消").clicked() {
                        self.draft = None;
                    }
                });
            });
        if !open {
            self.draft = None;
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        source_root: &std::path::Path,
        go: &mut Option<Go>,
    ) {
        let p = Palette::from_ui(ui);
        let mut qs = db.questions.values().collect::<Vec<_>>();
        qs.sort_by_key(|q| (q.closed, q.seq));
        if !db.questions.contains_key(&self.selected) {
            if let Some(q) = qs.first() {
                self.selected = q.id.clone();
            }
        }
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            ui.heading("问题工作台");
            if !qs.is_empty() {
                egui::ComboBox::from_id_salt("study-picker")
                    .width(232.)
                    .selected_text(
                        db.questions
                            .get(&self.selected)
                            .map(|q| format!("Q{}  {}", q.seq, short(&q.title)))
                            .unwrap_or_default(),
                    )
                    .show_ui(ui, |ui| {
                        ui.set_max_width(540.);
                        for q in &qs {
                            if ui
                                .selectable_label(
                                    q.id == self.selected,
                                    format!("Q{}  {}", q.seq, q.title),
                                )
                                .clicked()
                            {
                                next = Some(q.id.clone());
                            }
                        }
                    });
            }
            let question=ui.add(egui::Button::new(text("＋ 新问题",14.).color(p.flow)).frame(false));
            onboarding::mark(ui,onboarding::Spot::Question,question.rect);
            if question.clicked() {
                self.form(Form::Question(false));
            }
            if link(ui, "问题树") {
                *go = Some(Go::Tree(View::Questions));
            }
        });
        if let Some(id) = next {
            self.select(&id);
        }
        ui.add_space(10.);
        if let Some(q) = db.questions.get(&self.selected) {
            let topic = Topic::build(db, Some(&q.id));
            panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(text(format!("Q{}   {}", q.seq, q.kind.label()), 13.).color(p.hyp));
                    if let Some(parent) = q.parent_id.as_ref().and_then(|x| db.questions.get(x)) {
                        if link(ui, &format!("↑  {}", short(&parent.title))) {
                            self.select(&parent.id);
                            return;
                        }
                    }
                    if link(ui, "查看原卡") {
                        *go = Some(Go::Open(q.id.clone()));
                    }
                });
                ui.label(text(&q.title, 20.).strong());
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    for (i, n) in [
                        "研究概览",
                        "预测矩阵",
                        "条件与证据",
                        "决策历史",
                        "实测计算图",
                    ]
                    .iter()
                    .enumerate()
                    {
                        let tab=ui.selectable_value(&mut self.tab, i, *n);
                        if i==1 {onboarding::mark(ui,onboarding::Spot::Prediction,tab.rect);}
                    }
                });
            });
            ui.add_space(10.);
            if q.id == self.selected {
                egui::ScrollArea::vertical()
                    .id_salt(("study", &q.id, self.tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.;
                        match self.tab {
                            1 => self.matrix(ui, db, &topic, go),
                            2 => self.conditions(ui, db, &topic, go),
                            3 => self.decisions(ui, db, &topic, go),
                            4 => self.traces(ui, db, &topic, source_root, go),
                            _ => self.overview(ui, db, &topic, go),
                        }
                    });
            }
        } else {
            panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.heading("从一个值得追踪的问题开始");
                ui.label(
                    "写下观察到的现象或还没想清楚的机制，之后可以关联已有实验、比较多种解释。",
                );
                if theme::primary_button(ui, "新建研究问题").clicked() {
                    self.form(Form::Question(false));
                }
            });
        }
        if self.tab != 3 && self.draft.is_none() && !self.error.is_empty() {
            ui.colored_label(p.warn, &self.error);
        }
        self.editor(ui, db, go);
    }
    fn plan(&mut self, go: &mut Option<Go>) {
        let mut sources = vec![(Role::Addresses, self.selected.clone())];
        sources.extend(self.picked.iter().cloned().map(|id| (Role::Tests, id)));
        *go = Some(Go::Jump(Jump::EditTree(TreeEdit::FollowUp(sources))));
    }
    fn overview(&mut self, ui: &mut Ui, db: &Db, t: &Topic, go: &mut Option<Go>) {
        let p = Palette::from_ui(ui);
        let q = self.selected.clone();
        self.picked.retain(|id| t.hypotheses.contains(id));
        ui.horizontal_wrapped(|ui| {
            let plan=theme::primary_button(ui,if self.picked.is_empty() {"＋ 设计实验"} else {"检验勾选的假设"});
            onboarding::mark(ui,onboarding::Spot::Plan,plan.rect);
            if plan.clicked(){self.plan(go);}
            let add=ui.button("＋ 假设");
            onboarding::mark(ui,onboarding::Spot::Hypothesis,add.rect);
            if add.clicked(){
                self.form(Form::Hypothesis);
            }
            if ui.button("关联已有记录").clicked() {
                self.form(Form::Attach);
            }
            if ui.button("提炼子问题").clicked() {
                self.form(Form::Question(true));
            }
        });
        ui.add_space(3.);
        let mut hs = t
            .hypotheses
            .iter()
            .filter_map(|h| db.hypotheses.get(h))
            .collect::<Vec<_>>();
        hs.sort_by_key(|h| h.seq);
        let rivals = derive::unexcluded_competing_hypotheses(db, &q);
        let gaps = t.gaps(db);
        let incomplete = t
            .experiments
            .iter()
            .filter_map(|id| {
                let coverage = Coverage::of(db, id);
                (!coverage.missing.is_empty() || coverage.control_gap()).then_some((id, coverage))
            })
            .collect::<Vec<_>>();
        panel(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            heading(ui, "待核对", gaps.len() + incomplete.len());
            for (id, c) in &incomplete {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text("待补测", 13.).color(p.warn));
                    rec(ui, go, id, &db.experiments[*id].title);
                    for v in &c.missing {
                        ui.weak(version_name(db, v));
                    }
                    if c.control_gap() {
                        ui.weak(if c.needs_ablation && !c.ablation_pair {
                            "需核对同方案、同基线的完整与消融版本"
                        } else {
                            "缺少对照组或实验组的评测"
                        });
                    }
                });
            }
            if gaps.is_empty() && incomplete.is_empty() && !hs.is_empty() {
                ui.weak("当前记录未发现待核对项。");
            }
            for (id, label) in gaps.iter().take(4) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text(*label, 13.).color(p.warn));
                    let what = db
                        .hypotheses
                        .get(id)
                        .map(|h| h.statement.as_str())
                        .or_else(|| db.experiments.get(id).map(|e| e.title.as_str()))
                        .or_else(|| db.predictions.get(id).map(|p| p.expected.as_str()))
                        .or_else(|| db.phenomena.get(id).map(|p| p.title.as_str()))
                        .or_else(|| db.claims.get(id).map(|c| c.statement.as_str()))
                        .unwrap_or(id);
                    rec(ui, go, id, what);
                });
            }
            if gaps.len() > 4 {
                ui.collapsing(format!("其余 {} 项", gaps.len() - 4), |ui| {
                    for (id, label) in &gaps[4..] {
                        rec(ui, go, id, &format!("{label} · {id}"));
                    }
                });
            }
            if t.hypotheses.is_empty() {
                ui.weak("可添加成因假设，也可以先记录探索性实验。");
            }
            if !rivals.is_empty() {
                ui.label(
                    text(
                        format!(
                            "竞争解释    {}    ·    逐项查看适用范围",
                            rivals
                                .iter()
                                .map(|h| format!("H{}", h.seq))
                                .collect::<Vec<_>>()
                                .join("、")
                        ),
                        13.,
                    )
                    .color(p.muted),
                );
            }
        });
        ui.add_space(3.);
        let mut children = db
            .questions
            .values()
            .filter(|child| {
                child.parent_id.as_deref() == Some(&q)
                    || db.links.find(&child.id, Role::Refines, &q).is_some()
            })
            .collect::<Vec<_>>();
        children.sort_by_key(|c| c.seq);
        let width = ui.available_width();
        let cols = if width < 600. { 1 } else { 2 };
        ui.columns(cols, |u| {
            panel(&u[0]).show(&mut u[0], |ui| {
                ui.set_width(ui.available_width());
                heading(ui, "假设与证据", hs.len());
                for h in &hs {
                    let status = derive::hypothesis_status(db, &h.id);
                    let mut picked = self.picked.contains(&h.id);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .checkbox(&mut picked, format!("H{}  {}", h.seq, h.kind.label()))
                            .changed()
                        {
                            if picked {
                                self.picked.insert(h.id.clone());
                            } else {
                                self.picked.remove(&h.id);
                            }
                        }
                        if link(ui, status.label()) {
                            self.tab = 2;
                            self.filter_hyp = h.id.clone();
                            self.condition.clear();
                        }
                    });
                    ui.label(&h.statement);
                    if let Some(d) = db
                        .decisions
                        .values()
                        .filter(|d| {
                            d.review.is_some()
                                && db.links.find(&d.id, Role::About, &q).is_some()
                                && db.links.find(&d.id, Role::About, &h.id).is_some()
                        })
                        .max_by_key(|d| d.created_at)
                    {
                        let r = d.review.as_ref().unwrap();
                        ui.colored_label(
                            p.hyp,
                            format!("最近决定 · {}  {}", r.stance.label(), r.scope),
                        );
                    }
                    ui.separator();
                }
                if hs.is_empty() {
                    ui.weak("暂未关联假设");
                }
                if !self.picked.is_empty()
                    && link(ui, &format!("设计实验 · 已选 {} 个假设", self.picked.len()))
                {
                    self.plan(go);
                }
            });
            let other = &mut u[cols - 1];
            panel(other).show(other, |ui| {
                ui.set_width(ui.available_width());
                heading(ui, "现象与观察", t.phenomena.len() + t.observations.len());
                for id in &t.phenomena {
                    if let Some(f) = db.phenomena.get(id) {
                        rec(ui, go, id, &f.title);
                    }
                }
                for id in &t.observations {
                    if let Some(o) = db.observations.get(id) {
                        rec(ui, go, id, &o.text);
                    }
                }
                if t.observations.is_empty() && t.phenomena.is_empty() {
                    ui.weak("关联现象或记录实验观察后会汇集在这里。");
                }
                ui.separator();
                heading(ui, "关联实验", t.experiments.len());
                for e in t.experiments.iter().filter_map(|id| db.experiments.get(id)) {
                    rec(ui, go, &e.id, &format!("E{}   {}", e.seq, e.title));
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(derive::experiment_status(db, &e.id).label());
                        if link(ui, "失败样本") {
                            *go = Some(Go::Jump(Jump::ExperimentErrors(e.id.clone())));
                        }
                    });
                }
                if !children.is_empty() {
                    ui.separator();
                    heading(ui, "子问题", children.len());
                    for c in children {
                        if link(ui, &c.title) {
                            self.select(&c.id);
                        }
                    }
                }
                if !t.claims.is_empty() {
                    ui.separator();
                    heading(ui, "相关结论", t.claims.len());
                    for id in &t.claims {
                        if let Some(cl) = db.claims.get(id) {
                            rec(ui, go, id, &cl.statement);
                        }
                    }
                }
            });
        });
    }
    fn matrix(&mut self, ui: &mut Ui, db: &Db, t: &Topic, go: &mut Option<Go>) {
        let p = Palette::from_ui(ui);
        let mut hs = t
            .hypotheses
            .iter()
            .filter_map(|id| db.hypotheses.get(id))
            .collect::<Vec<_>>();
        hs.sort_by_key(|h| h.seq);
        panel(ui).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui|{
                ui.strong("实验 × 假设");
                ui.weak("每格显示预测、对应观察和人工判定");
                if link(ui,"设计实验"){self.plan(go);}
            });
            if hs.is_empty()||t.experiments.is_empty(){ui.weak("在研究概览添加假设，勾选后设计实验。");return;}
            let w=((ui.available_width()-202.)/hs.len() as f32-14.).clamp(178.,290.);
            egui::ScrollArea::horizontal().id_salt("matrix-scroll").show(ui,|ui|{
                egui::Grid::new("study-matrix").striped(true).spacing([14.,14.]).show(ui,|ui|{
                    ui.vertical(|ui|{ui.set_width(180.);ui.strong("检验设计");});
                    for h in &hs{
                        ui.vertical(|ui|{ui.set_width(w);ui.label(text(format!("H{} · {}",h.seq,h.kind.label()),14.).color(p.hyp).strong());ui.label(&h.statement);});
                    }
                    ui.end_row();
                    for e in t.experiments.iter().filter_map(|id|db.experiments.get(id)){
                        ui.vertical(|ui|{ ui.set_width(180.);rec(ui,go,&e.id,&format!("E{}   {}",e.seq,e.title));
                            ui.weak(e.purpose_kind.label());
                            if link(ui,"＋ 检验假设"){self.form(Form::Test(e.id.clone()));}
                        });
                        for h in &hs{
                            ui.vertical(|ui|{
                                ui.set_width(w);
                                if db.links.find(&e.id,Role::Tests,&h.id).is_none(){ui.weak("未列入检验");return;}
                                for pred in db.predictions.values().filter(|pr|pr.hypothesis_id==h.id&&wb::applies(db,pr,&e.id)){
                                    ui.label(text(if pred.retrospective{"事后补记"}else{"预测"},13.).color(if pred.retrospective{p.warn}else{p.hyp}));
                                    if !pred.conditions.is_empty()||!pred.target.is_empty(){ui.weak(format!("{}  {}",pred.conditions,pred.target));}
                                    ui.label(&pred.expected);
                                    for o in db.observations.values().filter(|o|o.prediction_ids.contains(&pred.id)&&o.experiment_ids.contains(&e.id)){
                                        ui.push_id((&e.id,&pred.id,&o.id),|ui|{
                                            ui.menu_button(o.prediction_matches.get(&pred.id).map_or("核对观察 ▾",|m|m.label()),|ui|{
                                                for m in rc_core::evidence::PredictionMatch::ALL{
                                                    if ui.button(m.label()).clicked(){
                                                        let mut updated=o.clone();
                                                        updated.prediction_matches.insert(pred.id.clone(),m);
                                                        let cmd=updated.validate(db).map(|()|Command::new(db,"核对预测与观察",vec![Change::put(db,updated)]));
                                                        self.submit(go,cmd,None);ui.close();
                                                    }
                                                }
                                            });
                                        });
                                        rec(ui,go,&o.id,&o.text);
                                    }
                                    let candidates=db.observations.values().filter(|o|o.experiment_ids.contains(&e.id)&&!o.prediction_ids.contains(&pred.id)).collect::<Vec<_>>();
                                    if !candidates.is_empty(){
                                        ui.menu_button("关联实验观察",|ui|{
                                            ui.set_max_width(400.);
                                            for o in candidates{
                                                if ui.button(&o.text).clicked(){
                                                    let mut update=o.clone();
                                                    update.prediction_ids.push(pred.id.clone());
                                                    let cmd=update.validate(db).map(|()|Command::new(db,"关联预测与观察",vec![Change::put(db,update)]));
                                                    self.submit(go,cmd,None);ui.close();
                                                }
                                            }
                                        });
                                    }
                                }
                                for v in db.verdicts.values().filter(|v|v.experiment_id==e.id&&v.hypothesis_id==h.id){
                                    let scope=if v.conditions.is_empty(){v.id.clone()}else{short(&v.conditions)};
                                    rec(ui,go,&v.id,&format!("{} · {scope}",v.verdict.label()));
                                }
                                if link(ui,"＋ 记录预测"){self.form(Form::Prediction(e.id.clone(),h.id.clone()));}
                            });
                        }
                        ui.end_row();
                    }
                });
            });
        });
        let other = db
            .predictions
            .values()
            .filter(|pr| {
                t.hypotheses.contains(&pr.hypothesis_id)
                    && !t.experiments.iter().any(|e| {
                        db.links.find(e, Role::Tests, &pr.hypothesis_id).is_some()
                            && wb::applies(db, pr, e)
                    })
            })
            .collect::<Vec<_>>();
        if !other.is_empty() {
            ui.add_space(5.);
            heading(ui, "未定位到本表实验的预测", other.len());
            for pr in other {
                rec(
                    ui,
                    go,
                    &pr.id,
                    &format!(
                        "H{}   {}",
                        db.hypotheses.get(&pr.hypothesis_id).map_or(0, |h| h.seq),
                        pr.expected
                    ),
                );
            }
        }
    }
    fn conditions(&mut self, ui: &mut Ui, db: &Db, t: &Topic, go: &mut Option<Go>) {
        let p = Palette::from_ui(ui);
        ui.horizontal_wrapped(|ui| {
            opt(
                ui,
                "scope-hyp",
                &mut self.filter_hyp,
                t.hypotheses
                    .iter()
                    .filter_map(|id| db.hypotheses.get(id))
                    .map(|h| (h.id.clone(), format!("H{}  {}", h.seq, h.statement)))
                    .collect(),
                "全部假设",
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.condition)
                    .hint_text("搜索条件、版本、切片或指标")
                    .desired_width(205.),
            );
            if link(ui, "清除筛选") {
                self.condition.clear();
                self.filter_hyp.clear();
            }
        });
        let mut rows = vec![];
        for v in db.verdicts.values().filter(|v| {
            t.hypotheses.contains(&v.hypothesis_id)
                && (self.filter_hyp.is_empty() || v.hypothesis_id == self.filter_hyp)
        }) {
            let mut evals = BTreeSet::new();
            let mut collect = |id: &Id| {
                if db.find_eval(id).is_some() {
                    evals.insert(id.clone());
                }
                if let Some(cmp) = db.comparisons.get(id) {
                    evals.extend(cmp.eval_ids().cloned());
                }
            };
            for id in &v.evidence {
                collect(id);
                if let Some(o) = db.observations.get(id) {
                    for k in &o.evidence {
                        collect(k);
                    }
                }
            }
            let versions = derive::verdict_runs(db, v)
                .iter()
                .map(|r| version_name(db, &r.version_id))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join("  /  ");
            let slices = evals
                .iter()
                .filter_map(|id| db.find_eval(id))
                .map(|(_, ev)| {
                    let name = db
                        .slices
                        .get(&ev.slice_id)
                        .filter(|s| s.version == ev.slice_version)
                        .map_or(ev.slice_id.as_str(), |s| s.name.as_str());
                    format!(
                        "{} {} · {name} v{} · {} · {} {}",
                        ev.dataset_id,
                        ev.dataset_version,
                        ev.slice_version,
                        ev.metric,
                        ev.protocol,
                        ev.eval_script_version
                    )
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join("  /  ");
            let context = if v.conditions.trim().is_empty() {
                "未提供条件"
            } else {
                v.conditions.as_str()
            };
            if !format!("{context} {versions} {slices}")
                .to_lowercase()
                .contains(&self.condition.to_lowercase())
            {
                continue;
            }
            rows.push((v, context, versions, slices));
        }
        rows.sort_by_key(|(v, c, _, _)| (&v.hypothesis_id, *c, v.created_at));
        ui.weak("按条件并列显示研究员的判断。不同条件下方向相反时，可回到原始证据核对失效边界。");
        if rows.is_empty() {
            ui.label("当前范围没有判定记录");
        }
        for (v, scope, versions, slices) in rows {
            panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let color = match v.verdict {
                        rc_core::VerdictKind::Supports => p.ok,
                        rc_core::VerdictKind::Weakens => p.warn,
                        _ => p.muted,
                    };
                    ui.label(text(v.verdict.label(), 15.).strong().color(color));
                    if let Some(h) = db.hypotheses.get(&v.hypothesis_id) {
                        ui.strong(format!("H{}   {}", h.seq, h.statement));
                    }
                });
                ui.label(scope);
                if !versions.is_empty() {
                    ui.weak(&versions);
                }
                if !slices.is_empty() {
                    ui.weak(&slices);
                }
                if !v.note.is_empty() {
                    ui.label(&v.note);
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(e) = db.experiments.get(&v.experiment_id) {
                        rec(ui, go, &e.id, &e.title);
                    }
                    rec(ui, go, &v.id, "查看判定");
                    if link(ui, "据此记录决策 →") {
                        self.hyp = v.hypothesis_id.clone();
                        self.verdict = v.id.clone();
                        self.review.scope = v.conditions.clone();
                        self.tab = 3;
                        self.version.clear();
                        self.reason.clear();
                        self.review.stance = Stance::Explore;
                    }
                });
            });
        }
    }
    fn decisions(&mut self, ui: &mut Ui, db: &Db, t: &Topic, go: &mut Option<Go>) {
        let p = Palette::from_ui(ui);
        if !t.hypotheses.is_empty() {
            panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("记录研究决定");
                ui.horizontal_wrapped(|ui| {
                    let old = self.hyp.clone();
                    opt(
                        ui,
                        "review-hyp",
                        &mut self.hyp,
                        t.hypotheses
                            .iter()
                            .filter_map(|id| db.hypotheses.get(id))
                            .map(|h| (h.id.clone(), format!("H{}  {}", h.seq, h.statement)))
                            .collect(),
                        "选择假设",
                    );
                    if old != self.hyp {
                        self.verdict.clear();
                        self.review = Default::default();
                        self.reason.clear();
                        self.version.clear();
                    }
                    if let Some(h) = db.hypotheses.get(&self.hyp) {
                        ui.weak(format!(
                            "证据方向 · {}",
                            derive::hypothesis_status(db, &h.id).label()
                        ));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for s in Stance::ALL {
                        ui.selectable_value(&mut self.review.stance, s, s.label());
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let vv = db
                        .verdicts
                        .values()
                        .filter(|v| v.hypothesis_id == self.hyp)
                        .map(|v| {
                            (
                                v.id.clone(),
                                format!(
                                    "{} · {} · {}",
                                    v.verdict.label(),
                                    db.experiments
                                        .get(&v.experiment_id)
                                        .map_or("", |e| &e.title),
                                    v.conditions
                                ),
                            )
                        })
                        .collect();
                    opt(
                        ui,
                        "review-verdict",
                        &mut self.verdict,
                        vv,
                        "引用判定（可选）",
                    );
                    let versions = db
                        .versions
                        .keys()
                        .map(|v| (v.clone(), version_name(db, v)))
                        .collect();
                    opt(
                        ui,
                        "review-version",
                        &mut self.version,
                        versions,
                        "关联版本（可选）",
                    );
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.review.scope)
                        .desired_width(f32::INFINITY)
                        .hint_text("适用条件 · 排除或采纳时必填"),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut self.reason)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .hint_text("依据和理由，哪些证据会使你重新考虑？"),
                );
                ui.horizontal_wrapped(|ui| {
                    if theme::primary_button(ui, "保存决定").clicked() {
                        let res = wb::record_review(
                            db,
                            &self.selected,
                            &self.hyp,
                            &self.review,
                            &self.reason,
                            (!self.verdict.is_empty()).then_some(&self.verdict),
                            (!self.version.is_empty()).then_some(&self.version),
                        );
                        self.submit(go, res, None);
                    }
                    ui.weak("追加到历史，保留原始判定和其他条件下的解释。");
                });
                if self.draft.is_none() && !self.error.is_empty() {
                    ui.colored_label(p.warn, &self.error);
                }
            });
        }
        let keys = t
            .experiments
            .iter()
            .chain(&t.hypotheses)
            .chain(&t.claims)
            .chain(std::iter::once(&self.selected))
            .cloned()
            .collect();
        let decisions = wb::decisions_for(db, &keys);
        heading(ui, "相关决定 · 最新在前", decisions.len());
        for d in decisions {
            panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.weak(rc_core::format_timestamp_ms(d.created_at));
                ui.strong(&d.chose);
                ui.label(&d.reason);
                if !d.rejected.is_empty() {
                    ui.weak(format!("放弃的选项 · {}", d.rejected.join("、")));
                }
                ui.horizontal_wrapped(|ui| {
                    rec(ui, go, &d.id, "原始记录");
                    for id in db.links.targets(&d.id, Role::About) {
                        if db.versions.contains_key(id) {
                            rec(ui, go, id, &version_name(db, id));
                        }
                        if let Some(e) = db.experiments.get(id) {
                            rec(ui, go, id, &e.title);
                        }
                    }
                    for r in db.revisions.values().filter(|r| r.current.id == d.id) {
                        for (_, origin) in &r.current.evidence {
                            if let rc_core::evolution::SourcePin::Verdict(v) = origin {
                                rec(ui, go, &v.id, &format!("判定 · {}", v.verdict.label()));
                            }
                        }
                    }
                });
            });
        }
    }
    fn traces(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        t: &Topic,
        source_root: &std::path::Path,
        go: &mut Option<Go>,
    ) {
        let p = Palette::from_ui(ui);
        let ids = t
            .experiments
            .iter()
            .flat_map(|e| derive::experiment_measurements(db, e).map(|r| &r.id))
            .collect::<BTreeSet<_>>();
        let traces = db
            .traces
            .values()
            .filter(|tr| ids.contains(&tr.run_id))
            .collect::<Vec<_>>();
        if traces.is_empty() {
            panel(ui).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.strong("尚无实测轨迹");
                ui.label("关联实验的运行需提供样本编号、计算图、目标与节点统计。缺失的特征和梯度不会由结构推算。");
                if link(ui,"查看模型架构"){*go=Some(Go::Mode(Mode::Methods));}
            });
            return;
        }
        let name = |tr: &rc_core::Trace| {
            format!(
                "{} · {} · {} · {}",
                tr.sample_key,
                version_name(db, &db.runs[&tr.run_id].version_id),
                tr.target,
                tr.run_id
            )
        };
        if !traces.iter().any(|tr| tr.id == self.trace) {
            self.trace = traces[0].id.clone();
            self.operator.clear();
            self.compare.clear();
        }
        let old = self.trace.clone();
        ui.horizontal_wrapped(|ui| {
            ui.strong("实测轨迹");
            egui::ComboBox::from_id_salt("choose-trace")
                .selected_text(short(&name(&db.traces[&self.trace])))
                .width(310.)
                .show_ui(ui, |ui| {
                    for tr in &traces {
                        ui.selectable_value(&mut self.trace, tr.id.clone(), name(tr));
                    }
                });
        });
        if self.trace != old {
            self.operator.clear();
            self.compare.clear();
        }
        let tr = &db.traces[&self.trace];
        let run = &db.runs[&tr.run_id];
        let Some(graph) = graph_for(db, tr) else {
            ui.weak("当前版本没有与该轨迹匹配的计算图快照。");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(&tr.sample_key);
            rec(ui, go, &run.id, &version_name(db, &run.version_id));
            ui.weak(format!("目标 · {}", tr.target));
            for e in &t.experiments {
                if db.links.find(e, Role::Uses, &run.id).is_some() {
                    rec(ui, go, e, &db.experiments[e].title);
                }
            }
        });
        let counterparts = traces
            .iter()
            .copied()
            .filter(|other| compatible(db, tr, other))
            .collect::<Vec<_>>();
        if !counterparts.iter().any(|x| x.id == self.compare) {
            self.compare.clear();
        }
        if !counterparts.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label("同样本跨版本");
                opt(
                    ui,
                    "other-trace",
                    &mut self.compare,
                    counterparts
                        .iter()
                        .map(|other| (other.id.clone(), name(other)))
                        .collect(),
                    "选择对照运行",
                );
            });
        } else {
            ui.weak("未找到同一基线、样本、目标和组件的其他版本轨迹。");
        }
        panel(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(text("算子与数据依赖", 16.).strong());
                if ui
                    .button(if self.motion {
                        "暂停"
                    } else {
                        "播放流动"
                    })
                    .clicked()
                {
                    self.motion = !self.motion;
                }
                ui.selectable_value(&mut self.reverse, false, "前向");
                ui.selectable_value(&mut self.reverse, true, "反向");
            });
            ui.weak("动画按结构示意依赖方向。节点数值来自轨迹，点选查看统计与源码。");

            egui::ScrollArea::horizontal()
                .id_salt(("graph", &tr.id))
                .show(ui, |ui| {
                    let n = graph.nodes.len();
                    let mut pulse = (ui.input(|i| i.time) * 0.72).fract() as f32;
                    if self.reverse {
                        pulse = 1. - pulse;
                    }
                    if self.motion {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(25));
                    }
                    let pulse_color = if self.reverse { p.hyp } else { p.flow };
                    let (rect, _) = ui.allocate_exact_size(
                        vec2((n as f32 * 239. + 10.).max(180.), 137.),
                        Sense::hover(),
                    );
                    let pos = |i: usize| {
                        Rect::from_min_size(
                            rect.min + vec2(4. + i as f32 * 239., 46.),
                            vec2(187., 78.),
                        )
                    };
                    let ix = |id: &str| graph.nodes.iter().position(|x| x.id == id);
                    for (from, to) in &graph.edges {
                        let (Some(i), Some(j)) = (ix(from), ix(to)) else {
                            continue;
                        };
                        let col = if from == &self.operator || to == &self.operator {
                            p.flow
                        } else {
                            p.muted
                        };
                        if j == i + 1 {
                            let a = pos(i).right_center();
                            let b = pos(j).left_center();
                            let (start, end) = if self.reverse { (b, a) } else { (a, b) };
                            ui.painter()
                                .arrow(start, end - start, Stroke::new(1.4, col));
                            if self.motion {
                                ui.painter()
                                    .circle_filled(a + (b - a) * pulse, 3.6, pulse_color);
                            }
                        } else {
                            let a = pos(i).center_top() + vec2(12., 0.);
                            let b = pos(j).center_top() - vec2(12., 0.);
                            let y = rect.top() + 8. + (i.abs_diff(j) % 4) as f32 * 7.;
                            let points = [a, pos2(a.x, y), pos2(b.x, y), b];
                            for k in 0..3 {
                                let (start, end) = if self.reverse {
                                    (points[k + 1], points[k])
                                } else {
                                    (points[k], points[k + 1])
                                };
                                if (self.reverse && k == 0) || (!self.reverse && k == 2) {
                                    ui.painter()
                                        .arrow(start, end - start, Stroke::new(1.2, col));
                                } else {
                                    ui.painter()
                                        .line_segment([start, end], Stroke::new(1.2, col));
                                }
                            }
                            if self.motion {
                                let step = (pulse * 3.).min(2.999);
                                let k = step.floor() as usize;
                                ui.painter().circle_filled(
                                    points[k] + (points[k + 1] - points[k]) * step.fract(),
                                    3.6,
                                    pulse_color,
                                );
                            }
                        }
                    }
                    for (i, node) in graph.nodes.iter().enumerate() {
                        let r = pos(i);
                        let hit = ui
                            .interact(r, ui.scope_id().with((&tr.id, &node.id)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if hit.clicked() {
                            self.operator = node.id.clone();
                        }
                        let active = self.operator == node.id;
                        ui.painter().rect_filled(
                            r,
                            9,
                            if active || hit.hovered() {
                                p.flow_bg
                            } else {
                                p.panel
                            },
                        );
                        ui.painter().rect_stroke(
                            r,
                            9,
                            Stroke::new(1.5, if active { p.flow } else { p.line }),
                            egui::StrokeKind::Inside,
                        );
                        let stats = tr.node_stats.get(&node.id);
                        line(ui, r.shrink2(vec2(10., 9.)), &node.op, 14., p.ink, 2);
                        let caption = stats
                            .map(|s| {
                                s.get("grad_norm").map_or_else(
                                    || "有节点实测".to_owned(),
                                    |g| format!("梯度范数  {g}"),
                                )
                            })
                            .unwrap_or_else(|| "未提供统计".into());
                        line(
                            ui,
                            Rect::from_min_size(r.left_bottom() + vec2(10., -25.), vec2(130., 23.)),
                            &caption,
                            12.,
                            if stats.is_some() { p.ok } else { p.muted },
                            1,
                        );
                    }
                });
        });
        if let Some(node) = graph.nodes.iter().find(|node| node.id == self.operator) {
            panel(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong(format!("{}   ·   {}", node.op, node.id));
                if let Some(code) = &node.code_ref {
                    crate::views::source_code::show(ui, Some(source_root), code);
                } else {
                    ui.weak("未提供源码定位");
                }
                let other = counterparts.iter().find(|v| v.id == self.compare).copied();
                ui.columns(if other.is_some() { 2 } else { 1 }, |cells| {
                    for (u, v) in cells.iter_mut().zip(std::iter::once(tr).chain(other)) {
                        let r = &db.runs[&v.run_id];
                        rec(u, go, &r.id, &version_name(db, &r.version_id));
                        let aligned = graph_for(db, v).and_then(|g| {
                            g.nodes.iter().find(|n| n.id == node.id && n.op == node.op)
                        });
                        if aligned.is_none() {
                            u.weak("算子标识或操作不同，无法对齐");
                            continue;
                        }
                        if v.id != tr.id {
                            if let Some(c) = aligned.and_then(|n| n.code_ref.as_ref()) {
                                crate::views::source_code::show(u, Some(source_root), c);
                            }
                        }
                        if let Some(stats) = v.node_stats.get(&node.id) {
                            if let Some(obj) = stats.as_object() {
                                for (key, value) in obj {
                                    u.add(
                                        egui::Label::new(text(format!("{key}    {value}"), 14.))
                                            .wrap(),
                                    );
                                }
                            } else {
                                u.label(stats.to_string());
                            }
                        } else {
                            u.weak("未提供统计");
                        }
                    }
                });
            });
        }
        if !tr.summary.is_empty() {
            ui.label(format!("轨迹备注 · {}", tr.summary));
        }
    }
}
fn graph_for<'a>(db: &'a Db, tr: &rc_core::Trace) -> Option<&'a rc_core::StaticComputeGraph> {
    db.snapshot_of_version(&db.runs.get(&tr.run_id)?.version_id)?
        .graphs
        .iter()
        .find(|g| g.id == tr.graph_id)
}
fn compatible(db: &Db, a: &rc_core::Trace, b: &rc_core::Trace) -> bool {
    let (Some(ar), Some(br)) = (db.runs.get(&a.run_id), db.runs.get(&b.run_id)) else {
        return false;
    };
    let (Some(av), Some(bv)) = (
        db.versions.get(&ar.version_id),
        db.versions.get(&br.version_id),
    ) else {
        return false;
    };
    let (Some(ag), Some(bg)) = (graph_for(db, a), graph_for(db, b)) else {
        return false;
    };
    av.id != bv.id
        && av.baseline_id.is_some()
        && av.baseline_id == bv.baseline_id
        && !a.sample_key.trim().is_empty()
        && a.sample_key == b.sample_key
        && !a.target.trim().is_empty()
        && a.target == b.target
        && !ag.lineage_id.is_empty()
        && ag.lineage_id == bg.lineage_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{history::History, workspace, Store};
    #[test]
    fn workbench_creates_a_question_hypothesis_and_child_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "研究").unwrap();
        let (store, mut db) =
            workspace::create_project(&space, &dir.path().join("project"), "A").unwrap();
        let mut state = State::default();
        let mut history = History::default();
        for (f, title) in [
            (Form::Question(false), "原因是什么"),
            (Form::Hypothesis, "解释一"),
            (Form::Question(true), "什么条件会触发"),
        ] {
            state.form(f.clone());
            state.title = title.into();
            let mut go = None;
            state.save_form(&db, &f, &mut go);
            let Some(Go::CommitStudy(cmd, focus)) = go else {
                panic!("{}", state.error)
            };
            history.submit(&store, &mut db, *cmd).unwrap();
            state.saved(focus);
        }
        let (reopened, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        let q = reopened.questions[&state.selected]
            .parent_id
            .as_deref()
            .unwrap();
        assert_eq!(Topic::build(&reopened, Some(q)).hypotheses.len(), 1);
        assert_eq!(
            Topic::build(&reopened, Some(&state.selected))
                .hypotheses
                .len(),
            0
        );
    }
    #[test]
    fn workbench_only_matches_a_trace_for_the_same_component_sample_and_target() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "示例").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let a = db.traces["tr_a0_042"].clone();
        let mut b = a.clone();
        b.id = "tr_copy".into();
        b.run_id = "run_a1".into();
        let mut v = db.versions["mv_a1"].clone();
        v.snapshot_id = db.versions["mv_a0"].snapshot_id.clone();
        db.put(v);
        assert!(compatible(&db, &a, &b));
        b.target = "other".into();
        assert!(!compatible(&db, &a, &b));
        b.target = a.target.clone();
        b.sample_key = "other".into();
        assert!(!compatible(&db, &a, &b));
    }
}
