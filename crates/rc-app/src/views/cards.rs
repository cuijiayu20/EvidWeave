//! Session-only cards. The board holds IDs and the user's arrangement, never
//! copies or writes the measurements it displays.
mod paint;
mod pair;
mod results;
pub(crate) use results::{condition, raw_value, metric_groups, Results};
#[cfg(test)]
mod tests;
use super::{
    comparison_windows::{comparison_detail, ComparisonWindows},
    comparisons::{metric_label, precise_value, value_text},
    experiment_scope::{experiment_name, owners, record_title, run_label},
    graph_canvas::GraphCamera, project_tree::Edit, runs_compare::RunsCompareState,
    tree_names::version_title, JumpTarget as Jump,
};
use crate::theme::{self, Palette};
use egui::{vec2, pos2, Align, Context, Layout, Rect, ScrollArea, Sense, Stroke, Ui};
use rc_core::{Comparison, Db, Id, Store};
#[cfg(test)] use rc_core::Role;
use std::{collections::BTreeSet, path::Path};

pub(crate) use rc_core::card_library::relations::{participation,experiments,metrics};
use rc_core::card_library::relations::{belongs,uses_run};

pub(super) fn difference(d: f64, unit: &str) -> String {
    if d == 0. { return "持平".into(); }
    if unit == "个百分点" && d.abs() >= 0.00005 { return format!("{d:+.4} 个百分点"); }
    let sign = if d > 0. { "+" } else { "" };
    format!("{sign}{}", value_text(d, unit))
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum Card {
    Evaluation(Id,Id),
    Metric(Id),
    Run(Id),
}
impl Card {
    fn id(&self) -> &str {
        match self { Self::Evaluation(_,id) | Self::Metric(id) | Self::Run(id) => id }
    }
    fn title(&self, db: &Db) -> String {
        match self {
            Self::Evaluation(r,id) => db.runs[r].evals.iter().find(|e|e.eval_id==*id)
                .map(|ev|results::condition(db,ev)).unwrap_or_default(),
            Self::Metric(id) => db.comparisons[id].title.clone(),
            Self::Run(id) => record_title(&db.runs[id]).map(str::to_owned)
                .unwrap_or_else(|| run_label(db, &db.runs[id])),
        }
    }
    fn valid(&self, db: &Db, origin: Option<&str>) -> bool {
        match self {
            Self::Evaluation(r,id) => db.runs.get(r).is_some_and(|run| run.evals.iter().any(|e|e.eval_id==*id))
                && origin.is_none_or(|eid| uses_run(db,eid,r)),
            Self::Metric(id) => db.comparisons.get(id).is_some_and(|c| origin.is_none_or(|e| belongs(db, c, e))),
            Self::Run(id) => db.runs.contains_key(id) && origin.is_none_or(|e| uses_run(db,e,id)),
        }
    }
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub(crate) results: Results,
    pair: Option<pair::Canvas>,
    popup: Option<Board>,
}

#[derive(Default)]
struct Board {
    cards: Vec<Card>,
    origin: Option<Id>,
    selected: Option<Card>,
    hide_properties: bool,
    inspector_delay: GraphCamera,
    stack: Vec<Card>,
    results: RunsCompareState,
    drag: Option<usize>,
    marked: BTreeSet<Id>,
}

impl Board {
    fn sync(&mut self, available: Vec<Card>) {
        self.cards.retain(|c| available.contains(c));
        for c in available {
            if !self.cards.contains(&c) { self.cards.push(c); }
        }
        if !self.selected.as_ref().is_some_and(|s| self.cards.contains(s)) {
            self.selected = None;
            self.hide_properties = true;
            self.inspector_delay = GraphCamera::default();
        }
        self.marked.retain(|id| self.cards.iter().any(|c| c.id() == id));
        if self.stack.first().is_some_and(|c| !self.cards.contains(c)) { self.stack.clear(); }
    }

    fn drill(&mut self, card: Card) {
        if self.stack.last() == Some(&card) { return; }
        if let Card::Evaluation(r,e) = &card { self.results.restrict_to(self.origin.as_deref(), Some(r), Some(e)); }
        if let Card::Run(r) = &card { self.results.restrict_to(self.origin.as_deref(), Some(r), None); }
        self.stack.push(card);
    }

    fn back(&mut self, ui: &mut Ui) {
        if ui.button("↑ 返回画布").clicked() {
            self.stack.clear();
        } else if self.stack.len() > 1 && ui.button("返回上层").clicked() {
            self.stack.pop();
        }
        if let Some(top) = self.stack.last() {
            ui.weak(match top { Card::Evaluation(..) => "原始评测", Card::Metric(_) => "原始记录", Card::Run(_) => "运行详情" });
        }
    }

    fn detail(&mut self, ui: &mut Ui, store: &Store, db: &Db, root: &Path) -> Option<Jump> {
        let top = self.stack.last()?.clone();
        if let Card::Metric(id) = &top {
            let c = db.comparisons.get(id)?;
            let mut ids = owners(db, c);
            if let Some(eid) = &self.origin {
                ids.retain(|o| o == eid);
                if ids.is_empty() { self.stack.pop(); return None; }
            }
            ScrollArea::vertical().id_salt(("evidence", id)).auto_shrink([false,false])
                .show(ui, |ui| comparison_detail(ui, db, c, &ids));
            return None;
        }
        let next = ui.push_id(("full_result", &top), |ui| {
            self.results.show_detached(ui, store, db, root)
        }).inner;
        match next {
            Some(Jump::Comparison(id)) => { self.drill(Card::Metric(id)); None }
            other => other,
        }
    }

    fn properties(&mut self, ui: &mut Ui, db: &Db) {
        let Some(card) = self.selected.clone() else { return; };
        let p = Palette::from_ui(ui);
        let mut open = false;
        ui.spacing_mut().item_spacing.y = 8.;
        ui.horizontal(|ui| {
            ui.strong("属性");
            if ui.add(egui::Button::new("×").frame(false)).on_hover_text("收起属性").clicked(){
                self.hide_properties=true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                open = ui.small_button(match &card {
                    Card::Metric(_) | Card::Evaluation(..) => "原始记录 →", Card::Run(_) => "运行详情 →",
                }).clicked();
            });
        });
        ui.separator();
        ScrollArea::vertical().id_salt(("property", &card)).auto_shrink([false,false]).show(ui, |ui| {
            ui.label(theme::text(card.title(db), 16.).strong());
            let mut field = |title: &str, value: &str| {
                if value.trim().is_empty() { return; }
                ui.add_space(3.);
                ui.label(theme::text(title, 12.).color(p.muted));
                ui.label(value);
            };
            match &card {
                Card::Evaluation(r,id) => {
                    let run=&db.runs[r];
                    field("运行",&run_label(db,run));
                    if let Some(ev)=run.evals.iter().find(|ev| ev.eval_id==*id) {
                        field("计分口径",&ev.protocol);
                        field("数据版本",&ev.dataset_version);
                        field("评测脚本",&ev.eval_script_version);
                    }
                }
                Card::Metric(id) => {
                    let c = &db.comparisons[id];
                    let a = c.analyze(db);
                    if let Some((_, ev)) = c.left.first().and_then(|v| db.find_eval(v)) {
                        field("指标", &format!("{}  ·  {}", metric_label(&ev.metric), paint::direction(c)));
                    }
                    for (label, ids, value) in [("参照", &c.left, a.left_mean), ("比较", &c.right, a.right_mean)] {
                        let names = ids.iter().filter_map(|v| db.find_eval(v)).map(|(r,_)|run_label(db,r))
                            .collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join("\n");
                        let score = value.map(|v|precise_value(v, &c.unit)).unwrap_or_default();
                        field(&format!("{label}   {score}"), &names);
                    }
                    if !a.issues.is_empty() { field("可比性", &a.issues.join("、")); }
                    field("比较范围", &c.coverage);
                    field("保持一致", &c.controlled);
                    field("其他变化", &c.other_changes);
                    if c.experiment_id.is_none() { field("实验归属", "按共同参与的运行推断，尚未明确指定。"); }
                }
                Card::Run(id) => {
                    let r = &db.runs[id];
                    field("版本", &version_title(db, &r.version_id));
                    field("运行", &super::experiment_scope::run_summary(db, r));
                    field("评测", &format!("{} 条", r.evals.len()));
                    field("随机种子", &super::experiment_scope::seed_label(r));
                }
            }
        });
        if open { self.drill(card); }
    }


    fn grid(&mut self, ui: &mut Ui, db: &Db, marking: bool) {
        let p = Palette::from_ui(ui);
        // A context menu handles Escape while drawing the card. Capture
        // its initial state so that closing it cannot also clear the card.
        let had_popup=egui::Popup::is_any_open(ui.ctx());
        let mut show = !self.hide_properties;
        self.inspector_delay.update_inspector(ui, &mut show);
        self.hide_properties = !show;
        let full = ui.available_rect_before_wrap();
        let side = if self.hide_properties { 0. } else { (full.width() * 0.29).clamp(222., 308.) };
        let mut area = full;
        if side > 0. { area.max.x -= side + 16.; }
        GraphCamera::default().draw_background(ui.painter(), area, &p);
        let mut main = ui.new_child(egui::UiBuilder::new().id_salt("grid").max_rect(area.shrink(6.)));
        let mut enter = None;
        let mut swap = None;
        let mut over_card = false;
        let scroll = ("cards", self.origin.clone(), self.cards.first().map(std::mem::discriminant),
            self.cards.iter().filter_map(|c|if let Card::Evaluation(r,_)|Card::Run(r)=c {Some(&db.runs[r].version_id)} else {None}).min());
        ScrollArea::vertical().id_salt(scroll).auto_shrink([false, false]).show(&mut main, |ui| {
            let total = ui.available_width() - 20.;
            let multiple = self.cards.len() > 1;
            let gap = 14.;
            let cols = if matches!(self.cards.first(),Some(Card::Evaluation(..))) && total >= 844. && self.cards.len() >= 3 { 3 }
                else if !multiple || total < 520. { 1 } else if total > 1050. && self.cards.len() > 2 { 3 } else { 2 };
            let width = ((total + gap) / cols as f32 - gap).min(680.);
            let height = if matches!(self.cards.first(),Some(Card::Metric(_))) { 174. } else if matches!(self.cards.first(),Some(Card::Evaluation(..))) { 142. } else { 158. };
            let start = ui.cursor().min + vec2(10., 10.);
            ui.allocate_space(vec2(total, 20. + self.cards.len().div_ceil(cols) as f32 * (height + gap)));
            for (i, card) in self.cards.iter().enumerate() {
                let origin = start + vec2((width + gap) * (i % cols) as f32, (height + gap) * (i / cols) as f32);
                let r = Rect::from_min_size(origin, vec2(width, height));
                if !ui.is_rect_visible(r) { continue; }
                let id = ui.scope_id().with(card);
                over_card |= ui.input(|i|i.pointer.interact_pos().is_some_and(|pos|r.contains(pos)));
                let mut body = r;
                body.max.y -= 34.;
                let hit = ui.interact(body, id, Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("{}\n单击看属性，双击打开原始记录，右键查看更多", card.title(db)));
                if hit.clicked() {
                    self.selected = Some(card.clone());
                    if self.hide_properties { self.inspector_delay.inspect(ui, true, &mut show); }
                }
                if hit.secondary_clicked() {
                    self.selected=Some(card.clone());
                    self.inspector_delay=GraphCamera::default();
                }
                hit.context_menu(|menu|{
                    menu.set_min_width(152.);
                    if menu.button("查看原始记录").clicked(){
                        enter=Some(card.clone());
                        menu.close();
                    }
                    if menu.button("查看属性").clicked(){
                        self.selected=Some(card.clone());
                        self.hide_properties=false;
                        menu.close();
                    }
                    if let Card::Evaluation(run,ev)=card {
                        if let Some(e)=db.runs[run].evals.iter().find(|e|e.eval_id==*ev){
                            menu.separator();
                            if menu.button("复制数值").clicked(){
                                menu.ctx().copy_text(results::raw_value(db,e));
                                menu.close();
                            }
                            if menu.button("复制带条件的结果").clicked(){
                                let v=version_title(db,&db.runs[run].version_id);
                                let mut fields=vec![v,card.title(db),results::raw_value(db,e),results::samples(e.sample_count)];
                                if !e.protocol.trim().is_empty() {fields.push(e.protocol.clone());}
                                menu.ctx().copy_text(fields.join("\t"));
                                menu.close();
                            }
                        }
                    }
                });
                if hit.drag_started() { self.drag = Some(i); }
                let drop = self.drag.is_some_and(|n| n != i)
                    && ui.input(|s|s.pointer.interact_pos().is_some_and(|pos| r.contains(pos)));
                if drop && ui.input(|s|s.pointer.any_released()) { swap = Some(i); }
                let selected = self.selected.as_ref() == Some(card);
                let draw = super::graph_canvas::paint_interactive_card(
                    ui.painter(), r, 1., selected || drop, hit.hovered(), hit.dragged(), &p,
                );
                paint::card(ui, db, card, draw, &p);
                let mut footer = Rect::from_min_max(pos2(r.left()+10.,body.bottom()),r.right_bottom()-vec2(10.,0.));
                ui.painter().hline(footer.x_range(), footer.top(), Stroke::new(1., p.line));
                footer.min.y += 2.;
                let mut actions = ui.new_child(egui::UiBuilder::new().id_salt(id.with("actions"))
                    .max_rect(footer).layout(Layout::right_to_left(Align::Center)));
                let link = match card {
                    Card::Metric(_) | Card::Evaluation(..) => "原始记录 →", Card::Run(_) => "查看运行 →",
                };
                if actions.link(link).clicked() || hit.double_clicked() { enter = Some(card.clone()); }
                actions.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Card::Evaluation(run,ev)=card {
                        if let Some(e)=db.runs[run].evals.iter().find(|e|e.eval_id==*ev) {
                            ui.label(theme::text(results::samples(e.sample_count),12.).color(p.muted));
                        }
                    }
                    if marking && multiple {
                        let mut yes = self.marked.contains(card.id());
                        if ui.checkbox(&mut yes, "对比").changed() {
                            if yes { self.marked.insert(card.id().into()); } else { self.marked.remove(card.id()); }
                        }
                    }
                });
            }
        });
        let idle=!had_popup && !egui::Popup::is_any_open(ui.ctx()) && ui.memory(|m|m.top_modal_layer().is_none())
            && !ui.ctx().egui_wants_keyboard_input();
        if idle && self.selected.is_some() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){
            enter=self.selected.clone();
        }
        let escape=idle && self.selected.is_some() && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
        if escape || (!had_popup && !over_card && ui.rect_contains_pointer(area) && ui.input(|i|i.pointer.primary_clicked())) {
            self.selected = None;
            self.hide_properties = true;
            self.inspector_delay = GraphCamera::default();
        }
        if ui.input(|s|!s.pointer.any_down()) {
            if let (Some(a), Some(b)) = (self.drag.take(), swap) {
                if a < self.cards.len() { self.cards.swap(a,b); ui.ctx().request_repaint(); }
            }
        }
        if let Some(card) = enter {
            self.selected = Some(card.clone());
            self.inspector_delay = GraphCamera::default();
            self.drill(card);
        }
        if side > 0. {
            let prop = Rect::from_min_max(pos2(full.right() - side, full.top()), full.max);
            let mut inspector = ui.new_child(egui::UiBuilder::new().id_salt("inspector").max_rect(prop.shrink(3.)));
            self.properties(&mut inspector, db);
        }
        ui.advance_cursor_after_rect(full);
    }

    fn records(&self, ui: &mut Ui, db: &Db, version:Option<&str>) -> Option<Jump> {
        use super::tree_focus::{Relations,RelationsUi};
        let active = self.stack.last().or(self.selected.as_ref())
            .filter(|c|c.valid(db,self.origin.as_deref()));
        if let Some(c) = active {
            return Relations::result_menu(db,&[c.id().into()],self.origin.as_deref(),version)
                .scoped(ui,db,&format!("所选卡片 · {}",c.title(db)));
        }
        let ids: Vec<Id> = self.cards.iter().map(|c|c.id().into()).collect();
        Relations::result_menu(db,&ids,self.origin.as_deref(),version)
            .scoped(ui,db,&format!("整个画布 · {} 张卡片",ids.len()))
    }

    fn toggle(&mut self, ui: &mut Ui) {
        if self.selected.is_none() { return; }
        if ui.button(if self.hide_properties { "显示属性" } else { "收起属性" }).clicked() {
            self.inspector_delay = GraphCamera::default();
            self.hide_properties = !self.hide_properties;
        }
    }
}

impl Workspace {
    pub(crate) fn open_metrics(&mut self, db: &Db, origin: Option<&str>, ids: &[Id]) {
        let mut board = Board { origin: origin.map(str::to_owned), ..Default::default() };
        board.sync(ids.iter().cloned().map(Card::Metric).filter(|c|c.valid(db,origin)).collect());
        if board.cards.len() == 1 { board.drill(board.cards[0].clone()); }
        if !board.cards.is_empty() { self.pair=None; self.popup = Some(board); }
    }

    pub(crate) fn open_experiments(&mut self, db: &Db, ids: &[Id]) {
        self.popup=None;
        self.pair=Some(pair::Canvas::new(db,ids));
    }

    pub(crate) fn scope_comparison(&mut self, experiment:&str, version:&str) {
        if let Some(pair)=&mut self.pair {pair.scope(experiment,version);}
    }

    pub(crate) fn show_popup(&mut self, ctx: &Context, store: &Store, db: &Db,
        root: &Path, windows: &mut ComparisonWindows) -> Option<(Option<Id>, Jump)> {
        if let Some(pair)=&mut self.pair {
            let (close,go)=pair.show(ctx,store,db,root,windows);
            if close || go.is_some(){self.pair=None;ctx.request_repaint();}
            return go;
        }
        let board = self.popup.as_mut()?;
        let origin = board.origin.clone();
        board.sync(board.cards.iter().filter(|c| c.valid(db,origin.as_deref())).cloned().collect());
        if board.cards.is_empty() { self.popup = None; return None; }
        board.stack.retain(|c| c.valid(db,origin.as_deref()));
        let mut close = false;
        let mut next = None;
        let scope = origin.clone();
        let key = egui::Id::unique("compare_cards");
        let modal = theme::modal(ctx, key).area(egui::Modal::default_area(key).fade_in(false)).show(ctx, |ui| {
            let size = ctx.content_rect().size();
            let wide = board.cards.len() > 1;
            let w = (size.x - 100.).min(if wide { 1410. } else { 970. });
            let preferred = if board.stack.is_empty() {
                match board.cards.first() {
                    Some(Card::Metric(_)) if board.cards.len() <= 4 => 492.,
                    _ => 940.,
                }
            } else { 760. };
            let h = (size.y - 105.).min(preferred);
            ui.set_width(w);
            ui.set_height(h);
            ui.horizontal(|ui| {
                ui.heading(if wide { "指标画布" } else { "原始记录" });
                if !board.stack.is_empty() && (wide || board.stack.len() > 1) { board.back(ui); }
                else if board.stack.is_empty() { ui.weak(format!("{} 张卡片", board.cards.len())); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("关闭").clicked() { close = true; }
                    if board.stack.is_empty() { board.toggle(ui); }
                    ui.menu_button("关联记录 ▾", |ui| {
                        next = board.records(ui,db,None);
                        if next.is_some() { ui.close(); }
                    });
                    if ui.button("独立窗口").on_hover_text("在独立窗口保留当前内容").clicked() {
                        let items = board.stack.last().map(std::slice::from_ref).unwrap_or(&board.cards);
                        let ids = items.iter().map(|c|c.id().to_owned()).collect::<Vec<_>>();
                        windows.open(db, origin.as_deref(), &ids);
                        close = true;
                    }
                });
            });
            ui.separator();
            if board.stack.is_empty() {
                ui.weak("单击查看属性，双击进入详情。拖动卡片可以交换位置。");
                ui.add_space(4.);
                board.grid(ui, db, false);
            } else {
                if let Some(j) = board.detail(ui, store, db, root) { next = Some(j); }
            }
        });
        if modal.should_close() {
            if board.stack.len() > 1 || (board.cards.len() > 1 && !board.stack.is_empty()) {
                board.stack.pop();
            } else { close = true; }
        }
        if close || next.is_some() { self.popup = None; ctx.request_repaint(); }
        next.map(|target|(scope, target))
    }
}
