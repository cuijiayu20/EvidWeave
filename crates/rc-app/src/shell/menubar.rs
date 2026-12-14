use super::notebook::Destination;
use super::*;
use egui::{pos2, Rect, Sense, Stroke};
use theme::{text, Palette};

#[derive(Default)]
pub(super) struct Navigation {
    past: Vec<Visit>,
    now: Option<Visit>,
    future: Vec<Visit>,
}
struct Visit {
    destination: Destination,
    location: Location,
    mode: studio::Mode,
    route: Vec<String>,
    card: Option<String>,
    center: Option<String>,
    study: (String, usize),
}
impl Visit {
    fn from(app: &App) -> Self {
        let mode = app.desk.mode;
        Self {
            location: Location {
                page: app.page,
                tab: app.compare_tab,
                research: app.research.location(),
                focus: app.focus.clone(),
                choices: app.choices.clone(),
                tree: app.tree.location(),
            },
            destination: app.current_destination(),
            mode,
            route: app.desk.route(),
            card: app.desk.reader.clone(),
            center: if app.page == Page::Metro {
                app.reasoning.relation_center().map(str::to_owned)
            } else {
                None
            },
            study: (app.desk.study.selected.clone(), app.desk.study.tab),
        }
    }
    fn same_place(&self, b: &Self) -> bool {
        self.location.page == b.location.page
            && self.destination == b.destination
            && self.location.focus == b.location.focus
            && self.card == b.card
            && self.route == b.route
            && self.center == b.center
            && (self.mode != studio::Mode::Study || self.study == b.study)
    }
    fn restore(self, app: &mut App) {
        app.sheet = None;
        app.page = self.location.page;
        app.compare_tab = self.location.tab;
        app.focus = self.location.focus;
        app.choices = self.location.choices;
        app.tree.restore(self.location.tree);
        app.research.restore(self.location.research);
        if app.desk.mode != self.mode {
            app.desk.change(self.mode);
        }
        app.desk.follow_route(self.route);
        app.desk.reader = self.card;
        app.desk.study.selected = self.study.0;
        app.desk.study.tab = self.study.1;
        if let Some(id) = self.center {
            app.reasoning.focus(&id);
        }
        app.trail.clear();
    }
}

fn icon(ui: &mut Ui, side: i8, enabled: bool, hint: &str) -> bool {
    let p = Palette::from_ui(ui);
    let (r, res) = ui.allocate_exact_size(
        vec2(30., 28.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hover = enabled && (res.hovered() || res.has_focus());
    if hover {
        ui.painter().rect_filled(r, 8, p.control_hover);
    }
    let stroke = Stroke::new(
        1.45,
        if !enabled {
            p.muted.gamma_multiply(0.33)
        } else if hover {
            p.ink
        } else {
            p.muted
        },
    );
    let c = r.center();
    if side == 0 {
        let glyph = Rect::from_center_size(c, vec2(17., 14.));
        ui.painter()
            .rect_stroke(glyph, 3, stroke, egui::StrokeKind::Middle);
        ui.painter()
            .vline(glyph.left() + 5.6, glyph.y_range(), stroke);
    } else {
        let x = c.x + side as f32 * 2.7;
        for y in [-5., 5.] {
            ui.painter()
                .line_segment([pos2(2. * c.x - x, c.y + y), pos2(x, c.y)], stroke);
        }
    }
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, hint));
    enabled
        && res
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
}

impl App {
    fn observe_view(&mut self) {
        if self.tour.is_some() {
            return;
        }
        let next = Visit::from(self);
        if let Some(old) = self.nav.now.replace(next) {
            if !old.same_place(self.nav.now.as_ref().unwrap()) {
                self.nav.future.clear();
                if self.nav.past.len() >= 64 {
                    self.nav.past.remove(0);
                }
                self.nav.past.push(old);
            }
        }
    }
    pub(super) fn travel(&mut self, forward: bool) {
        let next = if forward {
            self.nav.future.pop()
        } else {
            self.nav.past.pop()
        };
        if let Some(visit) = next {
            if let Some(old) = self.nav.now.take() {
                if forward {
                    self.nav.past.push(old);
                } else {
                    self.nav.future.push(old);
                }
            }
            visit.restore(self);
            self.nav.now = Some(Visit::from(self));
        } else if !forward {
            self.return_to_previous();
        }
    }
    pub(super) fn top_menu(&mut self, ui: &mut Ui) {
        self.observe_view();
        let p = Palette::from_ui(ui);
        let project = self.project.is_some();
        Panel::top("main-menu")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(p.bg)
                    .inner_margin(egui::Margin::symmetric(9, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    #[cfg(target_os = "macos")]
                    ui.add_space(78. / ui.ctx().zoom_factor());
                    ui.spacing_mut().item_spacing.x = 7.;
                    if icon(
                        ui,
                        0,
                        true,
                        &format!("显示或收起左栏  {}", theme::shortcut("B")),
                    ) {
                        self.toggle_sidebar();
                    }
                    if icon(
                        ui,
                        -1,
                        !self.nav.past.is_empty() || !self.trail.is_empty(),
                        if cfg!(target_os = "macos") {
                            "后退  ⌘["
                        } else {
                            "后退  Alt+←"
                        },
                    ) {
                        self.travel(false);
                    }
                    if icon(
                        ui,
                        1,
                        !self.nav.future.is_empty(),
                        if cfg!(target_os = "macos") {
                            "前进  ⌘]"
                        } else {
                            "前进  Alt+→"
                        },
                    ) {
                        self.travel(true);
                    }
                    ui.add_space(6.);
                    ui.spacing_mut().button_padding = vec2(11., 5.);
                    ui.visuals_mut().widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                    ui.visuals_mut().widgets.open.weak_bg_fill = p.control_hover;
                    ui.visuals_mut().widgets.hovered.weak_bg_fill = p.control_hover;
                    let color = if ui.visuals().dark_mode {
                        p.muted
                    } else {
                        egui::Color32::from_rgb(105, 111, 119)
                    };
                    let title = |s: &str| text(s, 15.).color(color);
                    let file = ui.menu_button(title("文件"), |ui| {
                        ui.set_min_width(180.);
                        for kind in [
                            DialogKind::NewProject,
                            DialogKind::Register,
                            DialogKind::NewSpace,
                            DialogKind::OpenSpace,
                        ] {
                            if ui.button(kind.title()).clicked() {
                                self.dispatch(Action::Dialog(kind));
                                ui.close();
                            }
                        }
                        ui.separator();
                        for (name, page) in [
                            ("导入与审阅", Page::Submissions),
                            ("导出成果", Page::Outputs),
                            ("备份与恢复", Page::Backup),
                            ("设置", Page::Settings),
                        ] {
                            if ui
                                .add_enabled(project || page.is_space_page(), Button::new(name))
                                .clicked()
                            {
                                self.dispatch(Action::Page(page));
                                ui.close();
                            }
                        }
                    });
                    onboarding::mark(ui, onboarding::Spot::New, file.response.rect);
                    ui.menu_button(title("编辑"), |ui| {
                        ui.set_min_width(168.);
                        for (redo, label) in [(false, "撤销"), (true, "重做")] {
                            if ui
                                .add_enabled(self.history.layer(redo).is_some(), Button::new(label))
                                .clicked()
                            {
                                self.replay(redo);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui
                            .button(format!("搜索卡片     {}", theme::shortcut("K")))
                            .clicked()
                        {
                            self.open_palette();
                            ui.close();
                        }
                        if ui.add_enabled(project, Button::new("项目与源码")).clicked() {
                            self.dispatch(Action::Page(Page::Settings));
                            self.preferences.select_project();
                            ui.close();
                        }
                    });
                    ui.menu_button(title("视图"), |ui| {
                        ui.set_min_width(189.);
                        let open = self.sidebar_is_open();
                        if ui
                            .button(format!(
                                "{}    {}",
                                if open { "收起左栏" } else { "显示左栏" },
                                theme::shortcut("B")
                            ))
                            .clicked()
                        {
                            self.toggle_sidebar();
                            ui.close();
                        }
                        if project && ui.button("刷新项目    F5").clicked() {
                            self.refresh_cards(ui);
                            ui.close();
                        }
                        if ui.button("空间总览").clicked() {
                            self.dispatch(Action::Page(Page::Board));
                            ui.close();
                        }
                        if project {
                            if ui.button("关联探索").clicked() {
                                self.dispatch(Action::Page(Page::Metro));
                                ui.close();
                            }
                            ui.menu_button("全部视图", |ui| {
                                if let Some(place) =
                                    notebook::destinations(ui, self.current_destination())
                                {
                                    self.show_place(place);
                                    ui.close();
                                }
                            });
                            self.tools(ui);
                        }
                    });
                    ui.menu_button(title("帮助"), |ui| {
                        ui.set_min_width(186.);
                        if ui.button("使用手册     F1").clicked() {
                            self.manual.open(0);
                            ui.close();
                        }
                        ui.menu_button("卡片操作", |ui| {
                            ui.set_width(274.);
                            ui.label(onboarding::VIEW_HELP);
                            ui.separator();
                            for (gesture, effect) in onboarding::GESTURES {
                                ui.horizontal(|ui| {
                                    ui.strong(gesture);
                                    ui.label(effect);
                                });
                            }
                            ui.separator();
                            ui.label(onboarding::CANVAS_HELP);
                        });
                        if ui.button("重新开始新手引导").clicked() {
                            self.begin_tour();
                            ui.close();
                        }
                        ui.separator();
                        for (label, index) in [
                            ("追查 AI 的改动", 3),
                            ("命令行与 Codex", 6),
                            ("快捷键", 8),
                            ("常见问题", 9),
                        ] {
                            if ui.button(label).clicked() {
                                self.manual.open(index);
                                ui.close();
                            }
                        }
                        if ui.button("关于研脉").clicked() {
                            self.manual.open(10);
                            ui.close();
                        }
                    });
                    let (_, drag) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(1.), 28.),
                        Sense::drag(),
                    );
                    if drag.drag_started() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                });
            });
    }
}
