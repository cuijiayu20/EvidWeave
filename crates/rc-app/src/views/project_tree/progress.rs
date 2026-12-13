//! The home canvas is a projection. Switching topics never rewrites experiment membership.
mod connect;
use super::*;
use crate::{
    history::History,
    views::{
        comparisons::{change_text, value_text},
        tree_focus,
    },
};
use egui::{Color32, ComboBox, ScrollArea, Sense};
use rc_core::{
    card_library::CardLibrary,
    derive::{experiment_status, hypothesis_status, HypothesisStatus},
    research::Topic,
    Store,
};
use std::cmp::Reverse;

pub(crate) enum Next {
    Open(Jump),
    Matrix,
    Trend,
    Conditions,
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Side {
    #[default]
    Recent,
    Versions,
    Retests,
}
#[derive(Default)]
pub(crate) struct Dashboard {
    pub open: bool,
    topic: Option<Id>,
    initialized: bool,
    selected: Option<Id>,
    simple: bool,
    side: Side,
    measure: String,
    comparison: Option<Id>,
    link: Option<connect::Editor>,
    status: String,
}

fn panel(p: Palette) -> Frame {
    theme::card_frame(&p)
        .corner_radius(13)
        .inner_margin(15)
}
fn name<'a>(g: &'a CardLibrary, id: &str) -> &'a str {
    g.nodes.get(id).map_or("未命名卡片", |e| e.title.as_str())
}
fn target(db: &Db, id: &str) -> Option<Next> {
    if db.decisions.contains_key(id) || db.revisions.contains_key(id) {
        return Some(Next::Open(Jump::Revision(id.into())));
    }
    if let Some(c) = db.run_contexts.get(id) {
        return Some(Next::Open(Jump::RunContext(c.run_id.clone())));
    }
    if let Some(e) = db
        .experiments
        .values()
        .find(|e| e.figures.iter().any(|f| f.id == id))
    {
        return Some(Next::Open(Jump::Experiment(e.id.clone())));
    }
    tree_focus::destination(db, id).map(Next::Open)
}
fn compact(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(theme::text(label, 14.))
            .truncate()
            .frame(false),
    )
    .on_hover_text(label)
    .clicked()
}
fn recent(db: &Db, topic: &Topic, all: bool) -> Vec<(i64, Id, &'static str)> {
    let mut events = vec![];
    let mut scope = topic.experiments.clone();
    scope.extend(topic.hypotheses.iter().cloned());
    scope.extend(topic.claims.iter().cloned());
    scope.extend(topic.observations.iter().cloned());
    scope.extend(topic.phenomena.iter().cloned());
    for r in db.runs.values() {
        if all
            || db
                .links
                .sources(&r.id, Role::Uses)
                .any(|e| topic.experiments.contains(e))
        {
            events.push((r.started_at, r.id.clone(), "启动运行"));
        }
    }
    for o in db
        .observations
        .values()
        .filter(|o| topic.observations.contains(&o.id))
    {
        events.push((
            o.observed_at.unwrap_or(o.created_at),
            o.id.clone(),
            if o.observed_at.is_some() {
                "观察"
            } else {
                "记录观察"
            },
        ));
    }
    for v in db.verdicts.values().filter(|v| {
        topic.experiments.contains(&v.experiment_id) || topic.hypotheses.contains(&v.hypothesis_id)
    }) {
        events.push((v.created_at, v.id.clone(), v.verdict.label()));
    }
    for d in db.decisions.values() {
        if !all
            && !db
                .links
                .targets(&d.id, Role::About)
                .any(|i| scope.contains(i))
        {
            continue;
        }
        scope.insert(d.id.clone());
        if !db.revisions.values().any(|r| r.current.id == d.id) {
            events.push((d.created_at, d.id.clone(), "研究决策"))
        }
    }
    for r in db.revisions.values().filter(|r| {
        all || scope.contains(&r.current.id) || r.current.subjects.iter().any(|i| scope.contains(i))
    }) {
        events.push((r.recorded_at, r.id.clone(), r.action.label()));
    }
    events.sort_by_key(|e| Reverse(e.0));
    events
}

struct Canvas<'a> {
    db: &'a Db,
    graph: &'a CardLibrary,
    topic: &'a Topic,
    question: Option<&'a Id>,
    anchors: BTreeSet<Id>,
    selected: Option<Id>,
    action: Option<Next>,
    side: Side,
    measure: String,
    comparison: Option<Id>,
    simple: bool,
}
impl Canvas<'_> {
    fn pick(&mut self, id: &str) {
        self.selected = Some(id.into());
    }
    fn go(&mut self, id: &str) {
        self.pick(id);
        self.action = target(self.db, id);
    }
    fn tile(
        &mut self,
        ui: &mut Ui,
        id: &str,
        label: &str,
        color: Color32,
        title: &str,
        body: &str,
        detail: &str,
    ) {
        self.anchors.insert(id.into());
        let p = Palette::from_ui(ui);
        let chosen = self.selected.as_deref() == Some(id);
        let frame = panel(p).stroke(Stroke::new(
            if chosen { 1.8 } else { 1. },
            if chosen { p.flow } else { p.line },
        ));
        let result = frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                badge(ui, label, color, color.gamma_multiply(0.11));
                if !detail.is_empty() {
                    ui.add(egui::Label::new(theme::text(detail, 13.).color(p.muted)).truncate())
                        .on_hover_text(detail);
                }
            });
            ui.add_space(6.);
            ui.add(
                egui::Label::new(theme::text(title, 16.).strong().color(p.ink))
                    .wrap()
                    .selectable(false),
            );
            if !body.is_empty() {
                ui.add_space(3.);
                ui.add(
                    egui::Label::new(theme::text(body, 14.).color(p.muted))
                        .wrap()
                        .selectable(false),
                );
            }
        });
        let hit = ui
            .interact(
                result.response.rect,
                ui.auto_id_with(("tile", id)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        // 语义左竖条：让实验卡、增量结果卡、假设卡拥有清晰的卡片分类色带
        let bar = Rect::from_min_size(
            hit.rect.min + vec2(3.0, 11.0),
            vec2(3.5, (hit.rect.height() - 22.0).max(12.0)),
        );
        ui.painter()
            .rect_filled(bar, 2, color.gamma_multiply(if chosen { 1.0 } else { 0.72 }));
        if hit.hovered() {
            ui.painter().rect_stroke(
                hit.rect,
                13,
                Stroke::new(1.2, p.flow),
                egui::StrokeKind::Inside,
            );
        }
        if hit.secondary_clicked(){self.pick(id);}
        hit.context_menu(|menu|{
            if self.db.experiments.contains_key(id){
                let mut dest=None;
                super::desk::more(menu,id,&mut dest);
                if let Some(jump)=dest {self.action=Some(Next::Open(jump));}
            }else if target(self.db,id).is_some() && menu.button("打开详情").clicked(){
                self.go(id);
                menu.close();
            }
            if menu.button("复制内容").clicked(){
                let text=[title,body].into_iter().filter(|s|!s.trim().is_empty()).collect::<Vec<_>>().join("\n");
                menu.ctx().copy_text(text);
                menu.close();
            }
        });
        if hit.double_clicked() {
            self.go(id);
        } else if hit.clicked() {
            self.pick(id);
        }
    }
    fn results(&mut self, ui: &mut Ui) {
        let db = self.db;
        let p = Palette::from_ui(ui);
        let mut exps: Vec<_> = self
            .topic
            .experiments
            .iter()
            .filter_map(|id| db.experiments.get(id))
            .collect();
        exps.sort_by_key(|e| Reverse((e.updated_at, e.seq)));
        let mut cmps: Vec<_> = db
            .comparisons
            .values()
            .filter(|c| {
                c.experiment_ids(db)
                    .iter()
                    .any(|i| self.topic.experiments.contains(i))
            })
            .collect();
        cmps.sort_by_key(|c| Reverse((Some(&c.id) == self.comparison.as_ref(), c.created_at)));
        self.anchors.extend(cmps.iter().map(|c| c.id.clone()));
        self.anchors.extend(self.topic.experiments.iter().cloned());
        self.anchors.extend(self.topic.observations.iter().cloned());
        if !self.simple {
            self.anchors.extend(self.topic.phenomena.iter().cloned());
            self.anchors.extend(self.topic.predictions.iter().cloned());
            self.anchors.extend(self.topic.hypotheses.iter().cloned());
        }
        if exps.is_empty() && self.topic.hypotheses.is_empty() {
            ui.weak("还没有关联实验。可以先记录结果，稍后再补充解释。");
        }
        for e in exps.iter().take(2) {
            let summary = e
                .result
                .iter()
                .find(|b| !b.text.trim().is_empty())
                .map_or_else(
                    || {
                        db.observations
                            .values()
                            .filter(|o| o.experiment_ids.contains(&e.id))
                            .max_by_key(|o| o.created_at)
                            .map_or(e.purpose.as_str(), |o| o.text.as_str())
                    },
                    |b| b.text.as_str(),
                );
            self.tile(
                ui,
                &e.id,
                "实验",
                p.flow,
                &e.title,
                summary,
                experiment_status(db, &e.id).label(),
            );
        }
        if exps.len() > 2 {
            ui.collapsing(format!("其他实验 · {}", exps.len() - 2), |ui| {
                for e in &exps[2..] {
                    self.anchors.insert(e.id.clone());
                    if compact(ui, &e.title) {
                        self.go(&e.id);
                    }
                }
            });
        }
        if !cmps.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.strong("结果比较");
                if cmps.len() > 1 {
                    ui.menu_button(format!("选择比较 · {} ▾", cmps.len()), |ui| {
                        ui.set_max_width(410.);
                        ScrollArea::vertical().max_height(290.).show(ui, |ui| {
                            for c in &cmps {
                                if compact(ui, &c.title) {
                                    self.comparison = Some(c.id.clone());
                                    self.pick(&c.id);
                                    ui.close();
                                }
                            }
                        });
                    });
                }
            });
            let n = if ui.available_width() > 485. {
                cmps.len().min(2)
            } else {
                1
            };
            let draw = |this: &mut Self, ui: &mut Ui, group: &[&rc_core::Comparison]| {
                for row in group.chunks(n) {
                    ui.columns(row.len(), |cols| {
                        for (c, col) in row.iter().zip(cols) {
                            let a = c.analyze(db);
                            let (label, value, tone) = match (a.delta, a.left_mean, a.right_mean) {
                                (Some(d), Some(x), Some(y)) => {
                                    let txt = format!(
                                        "{}  →  {}",
                                        value_text(x, &c.unit),
                                        value_text(y, &c.unit)
                                    );
                                    let tone = match c.direction.as_str() {
                                        _ if d == 0. => p.muted,
                                        "higher" if d > 0. => p.ok,
                                        "lower" if d < 0. => p.ok,
                                        "higher" | "lower" => p.warn,
                                        _ => p.flow,
                                    };
                                    (change_text(d, &a.delta_unit), txt, tone)
                                }
                                _ => (
                                    "口径待核对".to_string(),
                                    a.issues.first().cloned().unwrap_or_default(),
                                    p.warn,
                                ),
                            };
                            this.tile(col, &c.id, &label, tone, &c.title, &value, "");
                        }
                    });
                }
            };
            let limit = cmps.len().min(if exps.len() == 1 && n > 1 { 4 } else { 2 });
            draw(self, ui, &cmps[..limit]);
            if limit < cmps.len() {
                ui.collapsing(format!("其余 {} 组比较", cmps.len() - limit), |ui| {
                    draw(self, ui, &cmps[limit..])
                });
            }
        }
        if !self.simple {
            let mut hs: Vec<_> = self
                .topic
                .hypotheses
                .iter()
                .filter_map(|id| db.hypotheses.get(id))
                .collect();
            hs.sort_by_key(|h| h.seq);
            if !hs.is_empty() {
                egui::CollapsingHeader::new("假设与判定").default_open(true).show(ui,|ui|{
                    let count=if ui.available_width()>520.{2}else{1};
                    for row in hs.chunks(count){
                        ui.columns(row.len(),|cols|{
                            for (col,h) in cols.iter_mut().zip(row){
                                let st=hypothesis_status(db,&h.id);
                                let color=match st{
                                    HypothesisStatus::Judged(rc_core::VerdictKind::Supports)=>p.ok,
                                    HypothesisStatus::Contested(_)|HypothesisStatus::Judged(rc_core::VerdictKind::Weakens)=>p.warn,
                                    _=>p.muted
                                };
                                let vs:Vec<_>=db.verdicts.values().filter(|v|v.hypothesis_id==h.id).collect();
                                let sources:BTreeSet<_>=vs.iter().flat_map(|v|rc_core::derive::verdict_runs(db,v)).map(|r|&r.id).collect();
                                let note=if vs.is_empty(){String::new()}else{format!("{} 条判定 · 可追溯 {} 次运行",vs.len(),sources.len())};
                                self.tile(col,&h.id,st.label(),color,&h.statement,&note,h.kind.label());
                            }
                        });
                    }
                });
            }
            for claim in self.topic.claims.iter().filter_map(|i| db.claims.get(i)) {
                self.tile(
                    ui,
                    &claim.id,
                    "研究结论",
                    p.hyp,
                    &claim.statement,
                    &claim.scope,
                    "研究者记录",
                );
            }
        }
        let obs: Vec<_> = self
            .topic
            .observations
            .iter()
            .filter_map(|i| db.observations.get(i))
            .collect();
        if !obs.is_empty() {
            ui.collapsing(format!("查看观察与出处 · {}", obs.len()), |ui| {
                for o in obs {
                    self.anchors.insert(o.id.clone());
                    if compact(ui, &o.text) {
                        self.go(&o.id);
                    }
                }
            });
        }
    }
    fn inspector(&mut self, ui: &mut Ui, all: bool, editor: &mut Option<connect::Editor>) {
        let db = self.db;
        let p = Palette::from_ui(ui);
        let graph = self.graph;
        if let Some(id) = self
            .selected
            .clone()
            .filter(|id| graph.nodes.contains_key(id))
        {
            let n = &graph.nodes[&id];
            panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    badge(ui, n.label, p.flow, p.flow_bg);
                    if ui.small_button("取消选择").clicked() {
                        self.selected = None;
                    }
                });
                ui.label(theme::text(&n.title, 16.).strong());
                if !n.body.is_empty() {
                    ui.label(&n.body);
                }
                if !n.meta.is_empty() {
                    ui.weak(&n.meta);
                }
                if let Some(c) = db.comparisons.get(&id) {
                    let analysis = c.analyze(db);
                    for issue in &analysis.issues {
                        ui.colored_label(p.warn, issue);
                    }
                    if !c.coverage.is_empty() {
                        ui.small(&c.coverage);
                    }
                }
                if let Some(h) = db.hypotheses.get(&id) {
                    for v in db.verdicts.values().filter(|v| v.hypothesis_id == h.id) {
                        ui.label(format!("{} · {}", v.verdict.label(), v.conditions));
                        if compact(ui, &v.note) {
                            self.go(&v.id);
                        }
                    }
                }
                if let Some(phen) = db.phenomena.get(&id) {
                    let mut seen = BTreeSet::new();
                    for o in db.observations.values().filter(|o| o.references(&phen.id)) {
                        let Some(version) = o.version_id(db) else {
                            continue;
                        };
                        for loc in rc_core::research::locations(db, o) {
                            if seen.insert((version, loc.clone())) {
                                let title = format!(
                                    "实测位置 · {} · {}",
                                    tree_names::version_caption(db, version),
                                    name(graph, &loc)
                                );
                                if compact(ui, &title) {
                                    self.go(&o.id);
                                }
                            }
                        }
                    }
                }
                if let Some(o) = db.observations.get(&id) {
                    for pid in &o.prediction_ids {
                        let status = o
                            .prediction_matches
                            .get(pid)
                            .map_or("待核对", |m| m.label());
                        if compact(ui, &format!("{} · {}", status, name(graph, pid))) {
                            self.go(pid);
                        }
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(action) = target(db, &id).or_else(|| {
                        (n.kind == rc_core::Kind::Paper)
                            .then(|| Next::Open(Jump::Paper(id.clone())))
                    }) {
                        let title = if db.experiments.contains_key(&id) {
                            "查看结果"
                        } else if db.comparisons.contains_key(&id) {
                            "打开比较"
                        } else {
                            "查看详情"
                        };
                        if ui.button(title).clicked() {
                            self.action = Some(action);
                        }
                    }
                    let choices: &[(Role, &str)] = match n.kind {
                        rc_core::Kind::Experiment => &[
                            (Role::Replicates, "复现这项实验"),
                            (Role::Extends, "继续探索"),
                        ],
                        rc_core::Kind::Observation
                        | rc_core::Kind::Phenomenon
                        | rc_core::Kind::Decision => &[(Role::TriggeredBy, "据此设计实验")],
                        rc_core::Kind::Hypothesis => &[(Role::Tests, "检验这条假设")],
                        _ => &[],
                    };
                    if !choices.is_empty() {
                        ui.menu_button("新实验 ▾", |ui| {
                            for (role, label) in choices {
                                if ui.button(*label).clicked() {
                                    let mut links = vec![(*role, id.clone())];
                                    if let Some(q) = self.question {
                                        links.push((Role::Addresses, q.clone()));
                                    }
                                    self.action =
                                        Some(Next::Open(Jump::EditTree(Edit::FollowUp(links))));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if connect::supported(n.kind) && ui.button("关联卡片").clicked() {
                        *editor = Some(connect::Editor::new(Some((&id, n.kind))));
                    }
                });
            });
        } else {
            let gaps = self.topic.gaps(db);
            if !gaps.is_empty() && !self.simple {
                panel(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    badge(ui, "待核对", p.warn, p.warn_bg);
                    let mut rows = |ui: &mut Ui, entries: &[(Id, &'static str)]| {
                        for (id, hint) in entries {
                            ui.small(*hint);
                            if compact(ui, name(graph, id)) {
                                self.go(id);
                            }
                        }
                    };
                    rows(ui, &gaps[..gaps.len().min(2)]);
                    if gaps.len() > 2 {
                        ui.collapsing(format!("其余 {} 项", gaps.len() - 2), |ui| {
                            rows(ui, &gaps[2..])
                        });
                    }
                });
            }
            panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ComboBox::from_id_salt("right_panel")
                    .width(ui.available_width())
                    .selected_text(match self.side {
                        Side::Recent => "近期变化",
                        Side::Versions => "版本走势",
                        Side::Retests => "现象复测",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.side, Side::Recent, "近期变化");
                        ui.selectable_value(&mut self.side, Side::Versions, "版本走势");
                        ui.selectable_value(&mut self.side, Side::Retests, "现象复测");
                    });
                if self.side == Side::Versions {
                    if let Some(id) = crate::views::cross_analysis::progress_versions(
                        ui,
                        db,
                        (!all).then_some(&self.topic.experiments),
                        &mut self.measure,
                    ) {
                        self.go(&id);
                    }
                    if ui.button("查看完整版本线").clicked() {
                        self.action = Some(Next::Trend);
                    }
                } else if self.side == Side::Retests {
                    if self.topic.phenomena.is_empty() {
                        ui.weak("当前范围没有登记现象。");
                    }
                    for id in &self.topic.phenomena {
                        if compact(ui, name(graph, id)) {
                            self.go(id);
                        }
                        let mut any = false;
                        for o in db.observations.values().filter(|o| o.references(id)) {
                            let Some(version) = o.version_id(db) else {
                                continue;
                            };
                            any = true;
                            let condition =
                                rc_core::research::Scope::of(db, &o.id, &o.conditions).label(db);
                            if !condition.is_empty() {
                                ui.small(condition);
                            }
                            if compact(
                                ui,
                                &format!(
                                    "{} · {}",
                                    tree_names::version_caption(db, version),
                                    o.summary()
                                ),
                            ) {
                                self.go(&o.id);
                            }
                        }
                        if !any {
                            ui.weak(
                                if rc_core::evidence::planned_retests(db, id).next().is_some() {
                                    "已计划，暂无单版本复测记录"
                                } else {
                                    "暂无单版本复测记录"
                                },
                            );
                        }
                    }
                    if ui.button("查看完整复测矩阵").clicked() {
                        self.action = Some(Next::Matrix);
                    }
                } else {
                    let events = recent(db, self.topic, all);
                    if events.is_empty() {
                        ui.weak("暂无变化记录");
                    }
                    let mut show = |ui: &mut Ui, rows: &[(i64, Id, &'static str)]| {
                        for (time, id, kind) in rows {
                            ui.small(format!(
                                "{}   {}",
                                rc_core::format_timestamp_ms(*time),
                                kind
                            ));
                            if compact(ui, name(graph, id)) {
                                self.go(id);
                            }
                            ui.add_space(3.);
                        }
                    };
                    show(ui, &events[..events.len().min(3)]);
                    if events.len() > 3 {
                        ui.collapsing("展开历史", |ui| show(ui, &events[3..]));
                    }
                }
            });
        }
        let scope = if let Some(id) = &self.selected {
            BTreeSet::from([id.clone()])
        } else {
            self.anchors.clone()
        };
        let mut related = graph.related(&scope);
        for id in &scope {
            related.remove(id);
        }
        let heading = if self.selected.is_some() {
            "关联记录 · 当前卡片"
        } else {
            "关联记录 · 当前画布"
        };
        egui::CollapsingHeader::new(heading)
            .default_open(self.selected.is_some())
            .id_salt(("related", self.selected.is_some()))
            .show(ui, |ui| {
                if related.is_empty() {
                    ui.weak("暂无直接关联");
                }
                for id in graph
                    .ordered()
                    .into_iter()
                    .filter(|id| related.contains(*id))
                {
                    let n = &graph.nodes[id];
                    let mut label = n.label.to_owned();
                    if let Some(focus) = self.selected.as_ref() {
                        if let Some(edge) = graph
                            .edges
                            .get(&(focus.clone(), id.clone()))
                            .or_else(|| graph.edges.get(&(id.clone(), focus.clone())))
                        {
                            label = edge.join("、");
                        }
                    }
                    if compact(ui, &format!("{label} · {}", n.title)) {
                        self.pick(id);
                    }
                }
            });
    }
}

impl Dashboard {
    pub(super) fn new_experiment(&self) -> Edit {
        match &self.topic {
            Some(q) => Edit::FollowUp(vec![(Role::Addresses, q.clone())]),
            None => Edit::Experiment(None),
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        space_store: &Store,
        space: &mut Db,
        history: &mut History,
    ) -> Option<Next> {
        let mut questions: Vec<_> = db.questions.values().collect();
        questions.sort_by_key(|q| Reverse((!q.closed, q.created_at, q.seq)));
        if !self.initialized {
            self.topic = questions.first().map(|q| q.id.clone());
            self.initialized = true;
        }
        if self
            .topic
            .as_ref()
            .is_some_and(|q| !db.questions.contains_key(q))
        {
            self.topic = None;
            self.selected = None;
        }
        let mut next = None;
        let before = self.topic.clone();
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("topic")
                .width((ui.available_width() - 300.).clamp(150., 520.))
                .truncate()
                .selected_text(
                    self.topic
                        .as_ref()
                        .map_or("全部研究问题", |id| db.questions[id].title.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.topic, None, "全部研究问题");
                    for q in questions {
                        ui.selectable_value(&mut self.topic, Some(q.id.clone()), &q.title);
                    }
                });
            ComboBox::from_id_salt("progress-mode")
                .selected_text(if self.simple {
                    "只看实验结果"
                } else {
                    "结果与研究推理"
                })
                .show_ui(ui, |ui| {
                    let changed = ui
                        .selectable_value(&mut self.simple, false, "结果与研究推理")
                        .changed();
                    if ui
                        .selectable_value(&mut self.simple, true, "只看实验结果")
                        .changed()
                        || changed
                    {
                        self.selected = None;
                    }
                });
            ui.menu_button("更多 ▾", |ui| {
                if ui.button("关联已有卡片").clicked() {
                    self.link = Some(connect::Editor::new(None));
                    ui.close();
                }
                if ui.button("查看版本走势").clicked() {
                    next = Some(Next::Trend);
                    ui.close();
                }
                if ui.button("按版本看现象复测").clicked() {
                    next = Some(Next::Matrix);
                    ui.close();
                }
                if ui.button("数据与重复组").clicked() {
                    next = Some(Next::Conditions);
                    ui.close();
                }
            });
        });
        if before != self.topic {
            self.comparison = None;
            self.measure.clear();
            self.selected = None;
        }
        if !self.status.is_empty() {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if ui.small_button("关闭").clicked() {
                    self.status.clear();
                }
            });
        }
        ui.add_space(9.);
        let graph = CardLibrary::build_in(db, space);
        let topic = Topic::build(db, self.topic.as_deref());
        let mut view = Canvas {
            db,
            graph: &graph,
            topic: &topic,
            question: self.topic.as_ref(),
            anchors: self.topic.iter().cloned().collect(),
            selected: self
                .selected
                .clone()
                .filter(|id| graph.nodes.contains_key(id)),
            action: None,
            comparison: self.comparison.take(),
            side: self.side,
            measure: std::mem::take(&mut self.measure),
            simple: self.simple,
        };
        let bounds = ui.available_rect_before_wrap();
        let background = ui.interact(bounds, ui.scope_id().with("progress_blank"), Sense::click());
        let wide = ui.available_width() > 735.;
        ui.spacing_mut().item_spacing.y = 10.;
        if wide {
            let side = (ui.available_width() * 0.30).clamp(262., 352.);
            let (r, _) = ui.allocate_exact_size(bounds.size(), Sense::hover());
            let left = Rect::from_min_max(r.min, pos2(r.right() - side - 16., r.bottom()));
            let right = Rect::from_min_max(pos2(r.right() - side, r.top()), r.max);
            for (is_left, rect) in [(true, left), (false, right)] {
                let mut col = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .id_salt(("progress", is_left)),
                );
                ScrollArea::vertical()
                    .id_salt((
                        "scroll",
                        is_left,
                        &self.topic,
                        if is_left {
                            None
                        } else {
                            self.selected.as_ref()
                        },
                    ))
                    .auto_shrink([false, false])
                    .show(&mut col, |ui| {
                        ui.add_space(2.);
                        if is_left {
                            view.results(ui)
                        } else {
                            view.inspector(ui, self.topic.is_none(), &mut self.link);
                        }
                    });
            }
        } else {
            ScrollArea::vertical()
                .id_salt(("progress_small", &self.topic))
                .show(ui, |ui| {
                    if view.selected.is_some() {
                        view.inspector(ui, self.topic.is_none(), &mut self.link);
                        view.results(ui);
                    } else {
                        view.results(ui);
                        view.inspector(ui, self.topic.is_none(), &mut self.link);
                    }
                });
        }
        if self.link.is_none()
            && (ui.input(|i| i.key_pressed(egui::Key::Escape)) || background.clicked())
        {
            view.selected = None;
        }
        self.measure = view.measure;
        self.side = view.side;
        self.comparison = view.comparison;
        self.selected = view.selected;
        let action = view.action.or(next);
        if let Some(editor) = &mut self.link {
            if let Some(result) = editor.show(ui, db, space, &graph) {
                match result {
                    Ok(Some((shared, cmd))) => {
                        let saved = if shared {
                            history.submit(space_store, space, cmd)
                        } else {
                            history.submit(store, db, cmd)
                        };
                        match saved {
                            Ok(()) => {
                                self.status = "已保存联系，可撤销".into();
                                self.link = None;
                            }
                            Err(e) => editor.error = e,
                        }
                    }
                    Ok(None) => self.link = None,
                    Err(e) => editor.error = e,
                }
            }
        }
        action
    }
}
