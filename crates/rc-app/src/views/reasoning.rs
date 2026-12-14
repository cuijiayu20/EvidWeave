//! The project library backs both free layouts and focused views of direct relationships.
mod edit;
mod explore;
pub(crate) mod layout;
mod library;
pub(crate) mod model;
mod paint;
mod records;
#[cfg(test)]
mod tests;

use super::{graph_canvas::GraphCamera, JumpTarget};
use crate::history::Submit;
use crate::theme::{self, Palette};
use egui::{vec2, Align, Frame, Layout, Rect, Sense, Stroke, Ui, Vec2};
use model::{category, Graph, Node};
use rc_core::{Db, Id, Kind};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use rc_core::card_library::TYPES;
struct Visit {
    center: Id,
    selected: Id,
    picked: bool,
    expanded: bool,
    show_lines: bool,
    page: usize,
    camera: GraphCamera,
    size: Vec2,
}

#[derive(Default)]
pub(crate) struct Canvas {
    pub(crate) card_request: Option<(Id,bool)>,
    center: Id,
    selected: Id,
    picked: bool,
    relation_filter: String,
    relation_kind: String,
    relation_graph: bool,
    previous: Vec<Visit>,
    query: String,
    filter: library::Filter,
    page: usize,
    camera: GraphCamera,
    index: Option<(u64, Rc<Graph>)>,
    layouts: layout::Layouts,
    pending: std::cell::Cell<Option<Id>>,
    show_lines: bool,
    expanded: bool,
    preview: std::cell::RefCell<Option<Id>>,

    draft: Option<edit::Draft>,
    last_size: Vec2,
    reveal: bool,
}

impl Canvas {
    pub fn focus(&mut self, id: &str) {
        if self.center != id {
            if !self.center.is_empty() && !id.is_empty() {
                self.remember();
            }
            if id.is_empty() {
                self.previous.clear();
            }
            self.center = id.to_owned();
            self.relation_kind.clear();
            self.relation_filter.clear();
            self.reset_view();
        }
        self.picked = false;
        self.selected = id.to_owned();
        self.reveal = true;
    }

    fn remember(&mut self) {
        if self.previous.len() == 64 {
            self.previous.remove(0);
        }
        self.previous.push(Visit {
            center: self.center.clone(),
            selected: self.selected.clone(),
            picked: self.picked,
            expanded: self.expanded,
            show_lines: self.show_lines,
            page: self.page,
            camera: self.camera.clone(),
            size: self.last_size,
        });
    }

    fn back(&mut self) {
        if let Some(v) = self.previous.pop() {
            self.center = v.center;
            self.selected = v.selected;
            self.picked = v.picked;
            self.expanded = v.expanded;
            self.show_lines = v.show_lines;
            self.page = v.page;
            self.camera = v.camera;
            self.last_size = v.size;
            self.reveal = false;
        } else {
            self.focus("");
        }
    }

    fn reset_view(&mut self) {
        self.picked = false;
        self.page = 0;
        self.camera.request_fit();
        self.show_lines = false;
        self.expanded = false;
    }

    fn ensure(&mut self, graph: &Graph) {
        self.previous
            .retain(|v| v.center.is_empty() || graph.nodes.contains_key(&v.center));
        if !self.center.is_empty() && !graph.nodes.contains_key(&self.center) {
            self.back();
        }
        if !graph.nodes.contains_key(&self.selected) {
            self.selected = self.center.clone();
            self.picked = false;
        }
    }

    // Share a single index across the library, canvas and related-records popup.
    fn index(&mut self, ui: &Ui, db: &Db, space: &Db) -> Rc<Graph> {
        let pass = ui.ctx().cumulative_pass_nr();
        if let Some((at, graph)) = self.index.as_ref() {
            if *at == pass {
                return graph.clone();
            }
        }
        let graph = Rc::new(Graph::build_in(db, space));
        self.index = Some((pass, graph.clone()));
        graph
    }

    fn explore(&mut self, id: &str) {
        if !id.is_empty() && (self.center.is_empty() || (self.center == id && !self.expanded)) {
            self.remember();
        }
        self.focus(id);
        self.expanded = !id.is_empty();
        self.show_lines = self.expanded;
        self.camera.request_fit();
    }

    fn in_scope(&self, graph: &Graph, id: &str) -> bool {
        self.expanded || rc_core::card_library::is_research(graph.nodes[id].kind)
    }

    #[allow(dead_code)] // Compatibility renderer for legacy layouts and migration fixtures.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        db: &mut Db,
        space: &Db,
        submit: &mut Submit,
    ) -> Result<Option<JumpTarget>, String> {
        let graph = self.index(ui, db, space);
        self.ensure(&graph);
        let p = Palette::from_ui(ui);
        let mut jump = None;
        let mut recenter = None;
        let mut back = false;
        let mut sides = graph.sides(&self.center);
        for side in &mut sides {
            side.retain(|(id, _)| {
                self.in_scope(&graph, id) && !self.board().is_some_and(|b| b.hidden.contains(id))
            });
        }
        let per_side = ((ui.available_height() - 168.) / 132.)
            .floor()
            .clamp(2., 5.) as usize;
        let pages = sides[0].len().max(sides[1].len()).div_ceil(per_side).max(1);
        if let Some(id) = self.pending.get_mut().as_ref() {
            if let Some(i) = sides
                .iter()
                .find_map(|s| s.iter().position(|(other, _)| other == id))
            {
                self.page = i / per_side;
                self.camera.request_fit();
            }
        }
        self.page = self.page.min(pages - 1);
        let visible = sides.each_ref().map(|side| {
            let skip =
                (self.page * per_side).min(side.len().saturating_sub(1) / per_side * per_side);
            &side[skip..(skip + per_side).min(side.len())]
        });
        if self.selected != self.center
            && !self
                .board()
                .is_some_and(|b| b.placed.contains_key(&self.selected))
            && !visible
                .iter()
                .flat_map(|v| v.iter())
                .any(|(id, _)| id == &self.selected)
        {
            self.selected = self.center.clone();
            self.picked = false;
        }
        theme::toolbar_card(&p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if !self.center.is_empty() {
                    let caption = if self.previous.last().is_some_and(|v| !v.center.is_empty()) {
                        "← 上一张"
                    } else {
                        "← 自由画布"
                    };
                    back = ui
                        .button(caption)
                        .on_hover_text("返回原来的画布和选中位置")
                        .clicked();
                }
                self.create_menu(ui, &graph);
                if let Some(ids) = self.comparison(&graph) {
                    if theme::primary_button(ui, "比较这两个实验")
                        .on_hover_text("先加入的实验为 A，另一项为 B。拖动结果卡可交换位置")
                        .clicked()
                    {
                        jump = Some(JumpTarget::CompareExperiments(ids));
                    }
                }
                if let Some(node) = graph.nodes.get(&self.selected) {
                    if edit::can_link(node.kind)
                        && ui
                            .button("连线…")
                            .on_hover_text("选择另一张卡片和关系")
                            .clicked()
                    {
                        self.draft = Some(edit::Draft::link(&self.selected));
                    }
                }

                if pages > 1 {
                    let page = self.page;
                    if ui.add_enabled(page > 0, egui::Button::new("‹")).clicked() {
                        self.page -= 1;
                    }
                    ui.label(format!("{} / {pages}", page + 1));
                    if ui
                        .add_enabled(page + 1 < pages, egui::Button::new("›"))
                        .clicked()
                    {
                        self.page += 1;
                    }
                    if self.page != page {
                        self.selected = self.center.clone();
                        self.picked = false;
                        self.camera.request_fit();
                        ui.ctx().request_repaint();
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button("画布 ▾", |ui| {
                        let available = self.stackable(&graph);
                        let folded = self.board().map(|b| b.stacked.clone()).unwrap_or_default();
                        if !available.is_empty() {
                            if self.picked && self.selected != self.center {
                                let k = graph.nodes[&self.selected].kind;
                                if available.contains(&k)
                                    && ui
                                        .button(format!(
                                            "折叠「{}」",
                                            if k == Kind::MethodMap {
                                                "框架与流程"
                                            } else {
                                                category(k)
                                            }
                                        ))
                                        .clicked()
                                {
                                    let mut set = folded.clone();
                                    set.insert(k);
                                    self.fold_cards(set);
                                    ui.close();
                                }
                            }
                            if !available.is_subset(&folded) && ui.button("按类别折叠").clicked() {
                                self.fold_cards(available);
                                ui.close();
                            }
                        }
                        if !folded.is_empty() && ui.button("全部展开").clicked() {
                            self.fold_cards(BTreeSet::new());
                            ui.close();
                        }
                        if ui.button("适应窗口").clicked() {
                            self.camera.request_fit();
                            ui.close();
                        }
                        if ui.button("整理画布").clicked() {
                            self.arrange(&graph);
                            ui.close();
                        }
                        ui.separator();
                        if ui.checkbox(&mut self.show_lines, "显示连线").changed() {
                            ui.close();
                        }
                    });
                    if ui.available_width() > 104. {
                        let possible = self.stackable(&graph);
                        if !possible.is_empty() {
                            let closed = self.board().is_some_and(|b| possible.is_subset(&b.stacked));
                            if ui
                                .small_button(if closed {
                                    "全部展开"
                                } else {
                                    "折叠同类"
                                })
                                .clicked()
                            {
                                self.fold_cards(if closed { BTreeSet::new() } else { possible });
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                });
            });
        });
        ui.add_space(8.);
        let size = ui.available_size();
        let detail = if self.center.is_empty() && self.members(&graph).is_empty() {
            30.
        } else {
            (size.y * 0.22).clamp(112., 156.)
        };
        // Keep the board stationary through selection / double clicks.
        let (rect, response) = ui.allocate_exact_size(
            vec2(size.x.max(1.), (size.y - detail - 8.).max(80.)),
            Sense::click_and_drag(),
        );
        let idle=!egui::Popup::is_any_open(ui.ctx()) && ui.memory(|m|m.top_modal_layer().is_none())
            && !ui.ctx().egui_wants_keyboard_input() && self.draft.is_none();
        if idle && self.picked && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){
            self.card_request=Some((self.selected.clone(),true));
        }
        if response.clicked() || (idle && self.picked && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape))) {
            self.deselect();
        }
        response.context_menu(|ui|{
            let ids=self.members(&graph).into_iter().map(|k|k.to_owned()).collect();
            super::graph_canvas::related(ui,db,space,ids);
        });
        if let Some(id) = self.paint(ui, rect, &response, &graph, db, space,visible, &p) {
            jump = self.open(db, &graph, &id);
        }
        if let Some(n) = graph.nodes.get(&self.selected).filter(|_| detail > 40.) {
            let info = model::details(&graph, db, space, &self.selected);
            ui.add_space(3.);
            Frame::new()
                .fill(p.panel)
                .inner_margin(12)
                .corner_radius(10)
                .stroke(Stroke::new(1., p.line))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.strong(if self.picked {
                            n.label
                        } else if graph.frameworks.contains_key(&self.selected) {
                            "方法框架"
                        } else if n.kind == Kind::Experiment {
                            "实验设计"
                        } else {
                            "当前中心"
                        });
                        if self.selected != self.center || !self.expanded {
                            if ui
                                .link("以此为中心")
                                .on_hover_text("查看这张卡直接相连的卡片")
                                .clicked()
                            {
                                recenter = Some(self.selected.clone());
                            }
                            if self.selected != self.center
                                && ui
                                    .small_button("移出画布")
                                    .on_hover_text("保留卡片库中的原记录")
                                    .clicked()
                            {
                                self.remove(&graph);
                                ui.ctx().request_repaint();
                                return;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let title = if n.kind == Kind::Experiment {
                                "查看实验结果 →"
                            } else if graph.frameworks.contains_key(&self.selected) {
                                "打开框架图 →"
                            } else if graph.issue_cards.contains_key(&self.selected) {
                                "查看实验错误 →"
                            } else {
                                "打开详情 →"
                            };
                            if ui.button("查看记录").clicked(){self.card_request=Some((self.selected.clone(),false));}
                            if ui.button(title).clicked() {
                                jump = self.open(db, &graph, &self.selected);
                            }
                            if model::capability(db, &self.selected)
                                && ui.link("达成情况").clicked()
                            {
                                jump =
                                    Some(JumpTarget::CapabilityDiagnostics(self.selected.clone()));
                            }
                        });
                    });
                    egui::ScrollArea::vertical()
                        .id_salt(("research_details", &self.selected))
                        .max_height((detail - 58.).max(48.))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if !info.warn.is_empty() {
                                ui.colored_label(p.warn, info.warn.join("  ·  "));
                            }
                            if let Some(e) =
                                db.experiments.get(&self.selected).filter(|_| !self.picked)
                            {
                                ui.label(
                                    theme::text(
                                        if e.purpose.is_empty() {
                                            &e.title
                                        } else {
                                            &e.purpose
                                        },
                                        15.,
                                    )
                                    .strong(),
                                );
                                for b in e.design.iter().filter(|b| !b.text.trim().is_empty()) {
                                    ui.label(&b.text);
                                }
                            } else {
                                ui.label(theme::text(library::title(n), 15.).strong());
                                if !n.body.is_empty() {
                                    ui.label(&n.body);
                                }
                            }
                            if !info.meta.is_empty() {
                                ui.weak(&info.meta);
                            }
                        });
                });
        } else {
            ui.add_space(8.);
            ui.weak(if graph.nodes.is_empty() {
                "用「新建卡片」记下第一个问题或观察。"
            } else if self.members(&graph).is_empty() {
                "放入两张实验卡即可比较结果。排布自动保存。"
            } else {
                "选择画布中的卡片查看内容。"
            });
        }
        if back {
            self.back();
            ui.ctx().request_repaint();
        } else if let Some(id) = recenter {
            self.explore(&id);
            ui.ctx().request_repaint();
        }
        self.editor(ui, &graph, db, submit)?;
        if let Some(j) = self.details_popup(ui, &graph, db) {
            jump = Some(j);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.layouts.save()?;
        }
        Ok(jump)
    }
}
