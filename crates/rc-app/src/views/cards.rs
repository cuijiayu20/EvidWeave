//! Read-only ordering over the same cards used by the editable canvases.
mod paint;
#[cfg(test)]
#[allow(dead_code)]
mod pair;
mod results;
pub(crate) use results::{condition, metric_groups, raw_value, Results};
#[cfg(test)]
mod tests;
use super::{
    comparison_windows::{comparison_detail, ComparisonWindows},
    comparisons::{metric_label, precise_value, value_text},
    experiment_scope::{experiment_name, owners, record_title, run_label},
    project_tree::Edit,
    runs_compare::RunsCompareState,
    tree_names::version_title,
    JumpTarget as Jump,
};
use crate::theme::{self, Palette};
#[cfg(test)]
use egui::pos2;
use egui::{vec2, Align, Context, Layout, Rect, ScrollArea, Sense, Ui};
#[cfg(test)]
use rc_core::Role;
use rc_core::{Comparison, Db, Id, Store};
use std::{collections::BTreeSet, path::Path};

use rc_core::card_library::relations::{belongs, uses_run};
pub(crate) use rc_core::card_library::relations::{experiments, metrics, participation};

pub(super) fn difference(d: f64, unit: &str) -> String {
    if d == 0. {
        return "持平".into();
    }
    if unit == "个百分点" && d.abs() >= 0.00005 {
        return format!("{d:+.4} 个百分点");
    }
    let sign = if d > 0. { "+" } else { "" };
    format!("{sign}{}", value_text(d, unit))
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum Card {
    Evaluation(Id, Id),
    Metric(Id),
    Run(Id),
}
impl Card {
    fn id(&self) -> &str {
        match self {
            Self::Evaluation(_, id) | Self::Metric(id) | Self::Run(id) => id,
        }
    }
    fn title(&self, db: &Db) -> String {
        match self {
            Self::Evaluation(r, id) => db.runs[r]
                .evals
                .iter()
                .find(|e| e.eval_id == *id)
                .map(|ev| results::condition(db, ev))
                .unwrap_or_default(),
            Self::Metric(id) => db.comparisons[id].title.clone(),
            Self::Run(id) => record_title(&db.runs[id])
                .map(str::to_owned)
                .unwrap_or_else(|| run_label(db, &db.runs[id])),
        }
    }
    fn valid(&self, db: &Db, origin: Option<&str>) -> bool {
        match self {
            Self::Evaluation(r, id) => {
                db.runs
                    .get(r)
                    .is_some_and(|run| run.evals.iter().any(|e| e.eval_id == *id))
                    && origin.is_none_or(|eid| uses_run(db, eid, r))
            }
            Self::Metric(id) => db
                .comparisons
                .get(id)
                .is_some_and(|c| origin.is_none_or(|e| belongs(db, c, e))),
            Self::Run(id) => db.runs.contains_key(id) && origin.is_none_or(|e| uses_run(db, e, id)),
        }
    }
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub(crate) results: Results,
    popup: Option<Board>,
}

#[derive(Default)]
struct Board {
    cards: Vec<Card>,
    origin: Option<Id>,
    selected: Option<Card>,
    stack: Vec<Card>,
    results: RunsCompareState,
    marked: BTreeSet<Id>,
}

impl Board {
    fn sync(&mut self, available: Vec<Card>) {
        self.cards.retain(|c| available.contains(c));
        for c in available {
            if !self.cards.contains(&c) {
                self.cards.push(c);
            }
        }
        if !self
            .selected
            .as_ref()
            .is_some_and(|s| self.cards.contains(s))
        {
            self.selected = None;
        }
        self.marked
            .retain(|id| self.cards.iter().any(|c| c.id() == id));
        if self.stack.first().is_some_and(|c| !self.cards.contains(c)) {
            self.stack.clear();
        }
    }

    fn drill(&mut self, card: Card) {
        if self.stack.last() == Some(&card) {
            return;
        }
        if let Card::Evaluation(r, e) = &card {
            self.results
                .restrict_to(self.origin.as_deref(), Some(r), Some(e));
        }
        if let Card::Run(r) = &card {
            self.results
                .restrict_to(self.origin.as_deref(), Some(r), None);
        }
        self.stack.push(card);
    }

    fn back(&mut self, ui: &mut Ui) {
        if ui.button("↑ 返回实验视图").clicked() {
            self.stack.clear();
        } else if self.stack.len() > 1 && ui.button("返回上层").clicked() {
            self.stack.pop();
        }
        if let Some(top) = self.stack.last() {
            ui.weak(match top {
                Card::Evaluation(..) => "原始评测",
                Card::Metric(_) => "原始记录",
                Card::Run(_) => "运行详情",
            });
        }
    }

    fn detail(&mut self, ui: &mut Ui, store: &Store, db: &Db, root: &Path) -> Option<Jump> {
        let top = self.stack.last()?.clone();
        if let Card::Metric(id) = &top {
            let c = db.comparisons.get(id)?;
            let mut ids = owners(db, c);
            if let Some(eid) = &self.origin {
                ids.retain(|o| o == eid);
                if ids.is_empty() {
                    self.stack.pop();
                    return None;
                }
            }
            ScrollArea::vertical()
                .id_salt(("evidence", id))
                .auto_shrink([false, false])
                .show(ui, |ui| comparison_detail(ui, db, c, &ids));
            return None;
        }
        let next = ui
            .push_id(("full_result", &top), |ui| {
                self.results.show_detached(ui, store, db, root)
            })
            .inner;
        match next {
            Some(Jump::Comparison(id)) => {
                self.drill(Card::Metric(id));
                None
            }
            other => other,
        }
    }

    fn arranged(&mut self, ui: &mut Ui, db: &Db, space: &Db, scope: Option<&str>) {
        use super::graph_canvas::{self as canvas, Inspect};
        use rc_core::studio::Scene;
        let p = Palette::from_ui(ui);
        let mut raw = None;
        if !self.marked.is_empty() {
            ui.horizontal(|ui| {
                ui.weak(format!("已选 {} 张", self.marked.len()));
                if ui.link("放入比较卡").clicked() {
                    let ids = self
                        .cards
                        .iter()
                        .filter(|c| self.marked.contains(c.id()))
                        .map(|c| c.id().to_owned())
                        .collect();
                    canvas::request(ui, Inspect::Compare(ids));
                    self.marked.clear();
                }
                if ui.link("清除选择").clicked() {
                    self.marked.clear();
                }
            });
        }
        ScrollArea::vertical()
            .id_salt((
                "result-view",
                self.origin.clone(),
                scope,
                self.cards.first().map(std::mem::discriminant),
            ))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width() - 12.;
                let minimum = if matches!(self.cards.first(), Some(Card::Metric(_))) {
                    388.
                } else {
                    302.
                };
                let cols = (((width + 12.) / minimum).floor().clamp(1., 4.) as usize)
                    .min(self.cards.len().max(1));
                let w = ((width - 12. * (cols - 1) as f32) / cols as f32).max(120.);
                let h = match self.cards.first() {
                    Some(Card::Metric(_)) => 229.,
                    Some(Card::Run(_)) => 158.,
                    _ => 158.,
                };
                let start = ui.cursor().min + vec2(5., 5.);
                ui.allocate_space(vec2(
                    width,
                    10. + self.cards.len().div_ceil(cols) as f32 * (h + 12.),
                ));
                for (i, card) in self.cards.iter().enumerate() {
                    let r = Rect::from_min_size(
                        start + vec2((i % cols) as f32 * (w + 12.), (i / cols) as f32 * (h + 12.)),
                        vec2(w, h),
                    );
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let id = card.id();
                    let hit = ui
                        .interact(r, ui.make_persistent_id(("record", card)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let version = match card {
                        Card::Evaluation(run, _) | Card::Run(run) => {
                            Some(db.runs[run].version_id.clone())
                        }
                        _ => scope.map(str::to_owned),
                    };
                    if hit.double_clicked() {
                        canvas::request(ui, Inspect::Dive(id.into()));
                    } else if hit.clicked() {
                        if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                            if self.marked.is_empty() {
                                if let Some(previous) = &self.selected {
                                    if previous != card {
                                        self.marked.insert(previous.id().into());
                                    }
                                }
                            }
                            if !self.marked.remove(id) {
                                self.marked.insert(id.into());
                            }
                            canvas::request(ui, Inspect::Close);
                        } else {
                            self.marked.clear();
                            canvas::preview_in(ui, id.into(), version.clone());
                        }
                        self.selected = Some(card.clone());
                    } else if hit.secondary_clicked() {
                        self.selected = Some(card.clone());
                    }
                    hit.context_menu(|menu| {
                        if menu.button("详情与笔记").clicked() {
                            canvas::request(menu, Inspect::Related(id.into(), version.clone()));
                            menu.close();
                        }
                        if menu.button("进入子画布").clicked() {
                            canvas::request(menu, Inspect::Dive(id.into()));
                            menu.close();
                        }
                        canvas::related_in(menu, db, space, vec![id.into()], version.as_deref());
                        menu.separator();
                        if menu
                            .button("复制到实验画布")
                            .on_hover_text("保留原卡和全部笔记，只增加画布位置")
                            .clicked()
                        {
                            canvas::request(menu, Inspect::Place(id.into(), Scene::Lab));
                            menu.close();
                        }
                        if menu.button("用比较卡比较").clicked() {
                            let ids = if self.marked.contains(id) {
                                self.cards
                                    .iter()
                                    .filter(|c| self.marked.contains(c.id()))
                                    .map(|c| c.id().to_owned())
                                    .collect()
                            } else {
                                vec![id.into()]
                            };
                            canvas::request(menu, Inspect::Compare(ids));
                            menu.close();
                        }
                        if menu.button("查看原始记录").clicked() {
                            raw = Some(card.clone());
                            menu.close();
                        }
                        if let Card::Evaluation(run, ev) = card {
                            if let Some(e) = db.runs[run].evals.iter().find(|e| e.eval_id == *ev) {
                                if menu.button("复制数值").clicked() {
                                    menu.ctx().copy_text(results::raw_value(db, e));
                                    menu.close();
                                }
                                if menu.button("复制带条件的结果").clicked() {
                                    menu.ctx().copy_text(
                                        [
                                            rc_core::card_library::relations::result_source(db,id),
                                            version_title(db, &db.runs[run].version_id),
                                            card.title(db),
                                            results::raw_value(db, e),
                                            results::samples(e.sample_count),
                                            e.protocol.clone(),
                                        ]
                                        .join("\t"),
                                    );
                                    menu.close();
                                }
                            }
                        }
                    });
                    let marked = self.marked.contains(id);
                    let draw = canvas::paint_interactive_card(
                        ui.painter(),
                        r,
                        1.,
                        marked || self.selected.as_ref() == Some(card),
                        hit.hovered(),
                        false,
                        &p,
                    );
                    let source=rc_core::card_library::relations::result_source(db,id);
                    let mut content=draw;
                    content.min.y+=24.;
                    super::project_tree::desk::cell(ui,Rect::from_min_max(draw.min+vec2(15.,8.),draw.min+vec2(draw.width()-15.,30.)),&source,12.5,p.muted);
                    paint::card(ui, db, card, content, &p);
                    let footer = match card {
                        Card::Evaluation(run, ev) => db.runs[run]
                            .evals
                            .iter()
                            .find(|e| e.eval_id == *ev)
                            .map_or(String::new(), |e| results::samples(e.sample_count)),
                        Card::Run(_) => "运行记录".into(),
                        Card::Metric(_) => "比较记录".into(),
                    };
                    let pos = draw.left_bottom() + vec2(15., -18.);
                    ui.painter().text(
                        pos,
                        egui::Align2::LEFT_CENTER,
                        footer,
                        egui::FontId::proportional(12.),
                        p.muted,
                    );
                    let available = draw.right_bottom() - vec2(15., 18.);
                    let label = if marked {
                        "已选"
                    } else if db
                        .project
                        .as_ref()
                        .is_some_and(|p| p.studio.lab.contains_key(id))
                    {
                        "已在实验画布"
                    } else if hit.hovered() {
                        "详情与笔记"
                    } else {
                        ""
                    };
                    ui.painter().text(
                        available,
                        egui::Align2::RIGHT_CENTER,
                        label,
                        egui::FontId::proportional(12.),
                        p.flow,
                    );
                    hit.on_hover_ui(|ui| {
                        ui.label(&source);
                        ui.label(card.title(db));
                        if let Card::Metric(id) = card {
                            let c = &db.comparisons[id];
                            for (side, ids) in [("参照", &c.left), ("实测", &c.right)] {
                                for key in ids {
                                    if let Some((run, _)) = db.find_eval(key) {
                                        ui.label(format!(
                                            "{side} · {} · {}",
                                            version_title(db, &run.version_id),
                                            record_title(run).unwrap_or("未命名运行")
                                        ));
                                    }
                                }
                            }
                        }
                        ui.weak("单击写作 · 双击进入子卡 · 右键查看关系 · Shift 多选");
                    });
                }
            });
        if !egui::Popup::is_any_open(ui.ctx())
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.memory(|m| m.top_modal_layer().is_none())
        {
            if let Some(card) = self.selected.as_ref() {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                    canvas::request(ui, Inspect::Dive(card.id().into()));
                }
            }
        }
        if let Some(c) = raw {
            canvas::request(ui, Inspect::Close);
            self.drill(c);
        }
    }
    fn selected_record(&self) -> Option<&Card> {
        self.stack.last().or(self.selected.as_ref())
    }
    fn records(&self, ui: &mut Ui, db: &Db, space: &Db, version: Option<&str>) -> bool {
        let selected = self
            .selected_record()
            .filter(|c| c.valid(db, self.origin.as_deref()));
        let ids = if !self.marked.is_empty() && self.stack.is_empty() {
            self.cards
                .iter()
                .filter(|c| self.marked.contains(c.id()))
                .map(|c| c.id().to_owned())
                .collect()
        } else if let Some(c) = selected {
            vec![c.id().to_owned()]
        } else {
            self.cards.iter().map(|c| c.id().to_owned()).collect()
        };
        super::graph_canvas::result_records(ui, db, space, &ids, version)
    }
}

impl Workspace {
    pub(crate) fn open_metrics(&mut self, db: &Db, origin: Option<&str>, ids: &[Id]) {
        let mut board = Board {
            origin: origin.map(str::to_owned),
            ..Default::default()
        };
        board.sync(
            ids.iter()
                .cloned()
                .map(Card::Metric)
                .filter(|c| c.valid(db, origin))
                .collect(),
        );
        if board.cards.len() == 1 {
            board.drill(board.cards[0].clone());
        }
        if !board.cards.is_empty() {
            self.popup = Some(board);
        }
    }

    pub(crate) fn show_popup(
        &mut self,
        ctx: &Context,
        store: &Store,
        db: &Db,
        root: &Path,
        windows: &mut ComparisonWindows,
    ) -> Option<(Option<Id>, Jump)> {
        let board = self.popup.as_mut()?;
        let origin = board.origin.clone();
        board.sync(
            board
                .cards
                .iter()
                .filter(|c| c.valid(db, origin.as_deref()))
                .cloned()
                .collect(),
        );
        if board.cards.is_empty() {
            self.popup = None;
            return None;
        }
        board.stack.retain(|c| c.valid(db, origin.as_deref()));
        let mut close = false;
        let mut next = None;
        let scope = origin.clone();
        let key = egui::Id::unique("compare_cards");
        let modal = theme::modal(ctx, key)
            .area(egui::Modal::default_area(key).fade_in(false))
            .show(ctx, |ui| {
                let size = ctx.content_rect().size();
                let wide = board.cards.len() > 1;
                let w = (size.x - 100.).min(if wide { 1410. } else { 970. });
                let preferred = if board.stack.is_empty() {
                    match board.cards.first() {
                        Some(Card::Metric(_)) if board.cards.len() <= 4 => 492.,
                        _ => 940.,
                    }
                } else {
                    760.
                };
                let h = (size.y - 105.).min(preferred);
                ui.set_width(w);
                ui.set_height(h);
                ui.horizontal(|ui| {
                    ui.heading(if wide { "指标记录" } else { "原始记录" });
                    if !board.stack.is_empty() && (wide || board.stack.len() > 1) {
                        board.back(ui);
                    } else if board.stack.is_empty() {
                        ui.weak(format!("{} 张卡片", board.cards.len()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("关闭").clicked() {
                            close = true;
                        }
                        crate::views::graph_canvas::relations_menu(ui, |ui| {
                            if board.records(ui, db, db, None) {
                                close = true;
                                ui.close();
                            }
                        });
                        if ui
                            .button("独立窗口")
                            .on_hover_text("在独立窗口保留当前内容")
                            .clicked()
                        {
                            let items = board
                                .stack
                                .last()
                                .map(std::slice::from_ref)
                                .unwrap_or(&board.cards);
                            let ids = items.iter().map(|c| c.id().to_owned()).collect::<Vec<_>>();
                            windows.open(db, origin.as_deref(), &ids);
                            close = true;
                        }
                    });
                });
                ui.separator();
                if board.stack.is_empty() {
                    ui.weak("单击写作，双击进入子卡，右键查看关系。");
                    ui.add_space(4.);
                    board.arranged(ui, db, db, None);
                } else {
                    if let Some(j) = board.detail(ui, store, db, root) {
                        next = Some(j);
                    }
                }
            });
        if modal.should_close() {
            if board.stack.len() > 1 || (board.cards.len() > 1 && !board.stack.is_empty()) {
                board.stack.pop();
            } else {
                close = true;
            }
        }
        if close || next.is_some() {
            self.popup = None;
            ctx.request_repaint();
        }
        next.map(|target| (scope, target))
    }
}
