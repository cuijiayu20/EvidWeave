//! A stable project switcher and path. The navigator becomes the card
//! library or a compact tree when the current task needs one.
use super::*;
use crate::views::project_tree::View;
use egui::{pos2, Align, Align2, FontId, Rect, Sense, Stroke};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Icon {
    Pulse,
    Lab,
    Branch,
    Grid,
    Question,
    Canvas,
    Chart,
    Settings,
    Folder,
    Inbox,
    Book,
    More,
}

fn line_icon(ui: &Ui, r: Rect, icon: Icon, color: egui::Color32) {
    let paint = ui.painter();
    let at = |x: f32, y: f32| pos2(r.left() + x, r.top() + y);
    let stroke = Stroke::new(1.55, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        paint.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
    };
    let path = |coords: &[(f32, f32)]| {
        for pair in coords.windows(2) {
            line(pair[0], pair[1]);
        }
    };
    let dot = |x, y| {
        paint.circle_filled(at(x, y), 1.55, color);
    };
    let ring = |x, y, d| {
        paint.circle_stroke(at(x, y), d, stroke);
    };
    let bx = |x, y, w, h| {
        paint.rect_stroke(
            Rect::from_min_size(at(x, y), vec2(w, h)),
            2,
            stroke,
            egui::StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Pulse => {
            path(&[
                (1., 10.),
                (5., 10.),
                (8., 3.),
                (12., 16.),
                (15., 9.),
                (19., 9.),
            ]);
        }
        Icon::Lab => {
            line((6., 2.), (14., 2.));
            path(&[
                (8., 2.),
                (8., 8.),
                (3., 16.),
                (4., 18.),
                (16., 18.),
                (17., 16.),
                (12., 8.),
                (12., 2.),
            ]);
            line((6., 12.), (14., 12.));
        }
        Icon::Branch => {
            ring(5., 4., 2.3);
            ring(5., 16., 2.3);
            ring(15., 5., 2.3);
            line((5., 6.), (5., 14.));
            path(&[(5., 12.), (11., 12.), (15., 9.), (15., 7.)]);
        }
        Icon::Grid => {
            for x in [2., 11.5] {
                for y in [2., 11.5] {
                    bx(x, y, 6.5, 6.5);
                }
            }
        }
        Icon::Question => {
            ring(10., 10., 8.);
            path(&[
                (7., 7.),
                (8.5, 5.4),
                (11.5, 5.4),
                (13., 7.),
                (12.7, 9.),
                (10., 11.),
                (10., 12.),
            ]);
            paint.circle_filled(at(10., 14.8), 0.95, color);
        }
        Icon::Canvas => {
            bx(1., 7., 6., 6.);
            bx(13., 2., 6., 6.);
            bx(13., 12., 6., 6.);
            path(&[(7., 10.), (10., 10.), (10., 5.), (13., 5.)]);
            path(&[(10., 10.), (10., 15.), (13., 15.)]);
        }
        Icon::Chart => {
            line((2., 18.), (18., 18.));
            for (x, y) in [(4., 10.), (10., 3.), (16., 7.)] {
                line((x, y), (x, 15.));
            }
        }
        Icon::Settings => {
            for (x, y) in [(6., 5.), (14., 10.), (8., 15.)] {
                line((2., y), (x - 2., y));
                ring(x, y, 1.9);
                line((x + 2., y), (18., y));
            }
        }
        Icon::Folder => {
            path(&[
                (2., 5.),
                (2., 16.),
                (18., 16.),
                (18., 7.),
                (10., 7.),
                (8., 4.),
                (2., 4.),
                (2., 5.),
            ]);
        }
        Icon::Book => {
            bx(3., 2., 14., 16.);
            line((7., 2.), (7., 18.));
        }
        Icon::Inbox => {
            path(&[
                (2., 11.),
                (5., 4.),
                (15., 4.),
                (18., 11.),
                (18., 17.),
                (2., 17.),
                (2., 11.),
                (7., 11.),
                (8., 13.),
                (12., 13.),
                (13., 11.),
                (18., 11.),
            ]);
        }
        Icon::More => {
            dot(4., 10.);
            dot(10., 10.);
            dot(16., 10.);
        }
    }
}

pub(super) fn row(ui: &mut Ui, icon: Icon, label: &str, on: bool) -> egui::Response {
    let p = theme::Palette::from_ui(ui);
    let height = if ui.ctx().content_rect().height() < 695. {
        29.
    } else {
        33.
    };
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let color = if on { p.flow } else { p.ink };
    if on || res.hovered() || res.has_focus() {
        ui.painter().rect_filled(
            r,
            7,
            if on {
                if ui.visuals().dark_mode {
                    p.flow_bg
                } else {
                    egui::Color32::from_rgb(222, 233, 253)
                }
            } else {
                p.track
            },
        );
    }
    line_icon(
        ui,
        Rect::from_center_size(pos2(r.left() + 21., r.center().y), vec2(20., 20.)),
        icon,
        if on { p.flow } else { p.muted },
    );
    ui.painter().text(
        pos2(r.left() + 43., r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.5),
        color,
    );
    if icon == Icon::More {
        let m = r.right_center() - vec2(17., 0.);
        for d in [-1., 1.] {
            ui.painter().line_segment(
                [m + vec2(-2., 3.5 * d), m + vec2(1.5, 0.)],
                Stroke::new(1.4, p.muted),
            );
        }
    }
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    res.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl App {
    pub(super) fn go_section(&mut self, section: Option<View>) {
        self.tree.select_section(section);
        self.dispatch(Action::Page(Page::Overview));
    }

    pub(super) fn tools(&mut self, ui: &mut Ui) {
        let mut dest = None;
        ui.set_min_width(166.);
        ui.separator();
        for (group, items) in [
            (
                "现状与目标",
                &[Page::Compare, Page::Domain, Page::Ideal][..],
            ),
            (
                "项目资料",
                &[Page::Submissions, Page::Outputs, Page::Guide][..],
            ),
        ] {
            ui.menu_button(group, |ui| {
                ui.set_min_width(156.);
                for &target in items {
                    if ui
                        .selectable_label(self.page == target, target.name())
                        .on_hover_text(target.help())
                        .clicked()
                    {
                        dest = Some(target);
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        if ui.button("待办事项").clicked() {
            dest = Some(Page::Today);
            ui.close();
        }
        if ui.button("备份与恢复").clicked() {
            dest = Some(Page::Backup);
            ui.close();
        }
        if let Some(page) = dest {
            self.dispatch(Action::Page(page));
        }
    }

    fn tour_link(&mut self, ui: &mut Ui) {
        if row(ui, Icon::Book, "新手引导", false)
            .on_hover_text("在独立示例里走一遍研究流程")
            .clicked()
        {
            self.tour = Some(Default::default());
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 3.;
        let current = self.project.as_ref().map(|(_, db)| self.tree.section(db));
        if current.is_none() {
            self.tour_link(ui);
            for (page, icon) in [
                (Page::Board, Icon::Folder),
                (Page::SpaceDomain, Icon::Book),
                (Page::Inbox, Icon::Inbox),
            ] {
                if row(ui, icon, page.name(), self.page == page).clicked() {
                    self.dispatch(Action::Page(page));
                }
            }
            return;
        }
        use studio::Mode;
        ui.spacing_mut().item_spacing.y = 1.;
        use super::notebook::Destination as D;
        let current_view = self.current_destination();
        let mut go = None;
        for (label, items) in [
            ("",&[(D::Mode(Mode::Home),Icon::Pulse)][..]),
            ("研究",&[(D::Mode(Mode::Study),Icon::Question),(D::Page(Page::Compare),Icon::Book),(D::Mode(Mode::Mixed),Icon::Grid),(D::Mode(Mode::Reasoning),Icon::Canvas)][..]),
            ("实验",&[(D::Section(Some(View::Versions)),Icon::Branch),(D::Mode(Mode::Methods),Icon::Grid),(D::Results,Icon::Lab),(D::Mode(Mode::Lab),Icon::Canvas),(D::Mode(Mode::Samples),Icon::Inbox),(D::Page(Page::Statistics),Icon::Chart)][..]),
            ("成果",&[(D::Progress,Icon::Pulse),(D::Page(Page::Claims),Icon::Book)][..]),
        ] {
            if label == "研究" {
                self.tour_link(ui);
            }
            if !label.is_empty() {
                ui.add_space(5.);
                ui.label(theme::text(format!("   {label}"),12.).color(theme::Palette::from_ui(ui).muted));
            }
            for &(dest, icon) in items {
                let name = match dest {
                    D::Page(Page::Compare)=>"领域与理想模型",
                    D::Page(Page::Claims)=>"结论与决策",
                    D::Mode(Mode::Samples)=>"异常样本",
                    D::Results=>"实验记录",
                    _=>dest.title(),
                };
                if row(ui,icon,name,current_view==dest).clicked() {go=Some(dest);}
            }
        }
        ui.separator();
        let secondary=[
            D::Section(Some(View::Questions)),D::Section(Some(View::Experiments)),D::Section(Some(View::Components)),
            D::Mode(Mode::Hypotheses),D::Mode(Mode::Phenomena),D::Mode(Mode::Collections),D::Page(Page::Metro),
            D::Page(Page::Research),D::Page(Page::Domain),D::Page(Page::Ideal),D::Page(Page::Today)
        ];
        let menu=row(ui,Icon::Folder,"全部视图",secondary.contains(&current_view));
        egui::Popup::menu(&menu).show(|ui|{
            ui.set_min_width(170.);
            for dest in secondary {
                if ui.selectable_label(current_view==dest,dest.title()).clicked(){go=Some(dest);ui.close();}
            }
        });
        if let Some(dest)=go {self.show_place(dest);ui.ctx().request_repaint();}
        let res = row(ui, Icon::More, "更多", false);
        egui::Popup::menu(&res).show(|ui| self.tools(ui));
    }

    pub(super) fn rail_footer(&mut self, ui: &mut Ui) {
        let p = theme::Palette::from_ui(ui);
        ui.separator();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14., 18.), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, p.ok);
            ui.label(theme::text("本地空间", 12.).color(p.muted))
                .on_hover_text(self.space.root().display().to_string());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, hit) = ui.allocate_exact_size(vec2(62., 30.), Sense::click());
                line_icon(
                    ui,
                    Rect::from_center_size(r.left_center() + vec2(12., 0.), vec2(20., 20.)),
                    Icon::Settings,
                    p.muted,
                );
                ui.painter().text(
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    "设置",
                    FontId::proportional(13.),
                    if hit.hovered() { p.flow } else { p.muted },
                );
                if hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("设置与备份")
                    .clicked()
                {
                    self.dispatch(Action::Page(Page::Settings));
                }
            });
        });
    }

    pub(super) fn nav_path(&mut self, ui: &mut Ui) {
        let p = theme::Palette::from_ui(ui);
        let mut destination = None;
        let mut inspect = None;
        ui.horizontal(|ui| {
            ui.set_min_height(30.);
            ui.spacing_mut().item_spacing.x = 7.;
            let (r, toggle) = ui.allocate_exact_size(vec2(26., 30.), Sense::click());
            let stroke = Stroke::new(1.35, if toggle.hovered() { p.flow } else { p.muted });
            let glyph = Rect::from_center_size(r.center(), vec2(18., 14.));
            ui.painter()
                .rect_stroke(glyph, 3, stroke, egui::StrokeKind::Middle);
            ui.painter()
                .vline(glyph.left() + 6., glyph.y_range(), stroke);
            if toggle
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("显示或收起侧栏   {}", theme::shortcut("B")))
                .clicked()
            {
                self.rail_hidden = !self.rail_hidden;
                ui.ctx().request_repaint();
            }
            if !self.trail.is_empty() {
                let desc = self.trail.last().unwrap().page.name();
                if ui
                    .add(egui::Button::new(theme::text("←", 19.).color(p.ink)).frame(false))
                    .on_hover_text(format!("返回{desc}   {}", theme::shortcut("[")))
                    .clicked()
                {
                    self.return_to_previous();
                }
            }
            if let Some((_, db)) = &self.project {
                use super::notebook::Destination;
                use super::studio::Mode;
                let name = db
                    .project
                    .as_ref()
                    .map_or("项目", |project| project.name.as_str());
                if ui
                    .add_sized(
                        vec2((ui.available_width() * 0.17).clamp(50., 170.), 26.),
                        egui::Button::new(theme::text(name, 14.).color(p.muted))
                            .frame(false)
                            .truncate(),
                    )
                    .on_hover_text(format!("{} · 项目总览", name))
                    .clicked()
                {
                    destination = Some(Destination::Mode(Mode::Home));
                }
                ui.weak("/");
                if self.in_studio() {
                    self.desk.navigation(ui, db, &self.space_db);
                } else {
                    if let Some(target) =
                        super::notebook::views_menu(ui, self.current_destination())
                    {
                        destination = Some(target);
                    }
                    let key = if self.in_notebook() {
                        self.book.selected.as_deref()
                    } else if self.page == Page::Metro {
                        self.reasoning.relation_center()
                    } else {
                        self.focus.as_ref().map(Focus::id)
                    };
                    let mut crumbs = Vec::new();
                    if let Some(v) = self
                        .focus
                        .as_ref()
                        .and_then(Focus::version)
                        .filter(|_| !self.in_notebook())
                    {
                        if let Some(model) = rc_core::derive::baseline_of_version(db, v) {
                            crumbs.push((model.id.clone(), model.name.clone()));
                        }
                        crumbs.push((
                            v.to_owned(),
                            crate::views::tree_names::version_caption(db, v),
                        ));
                    }
                    if let Some(key) = key.filter(|k| !crumbs.iter().any(|(id, _)| id == *k)) {
                        let label =
                            db.experiments
                                .get(key)
                                .map(|e| e.title.clone())
                                .or_else(|| {
                                    let st = &db.project.as_ref()?.studio;
                                    let g = rc_core::studio::Library::new(db, &self.space_db, st);
                                    g.find(key).map(|f| f.title.clone())
                                });
                        if let Some(label) = label {
                            crumbs.push((key.to_owned(), label));
                        }
                    }
                    let max = ((ui.available_width() - 95.) / crumbs.len().max(1) as f32 - 18.)
                        .clamp(48., 325.);
                    for (key, label) in crumbs {
                        ui.weak("/");
                        let w = (label.chars().count() as f32 * 13. + 12.).min(max);
                        if ui
                            .add_sized(
                                vec2(w, 25.),
                                egui::Button::new(theme::text(&label, 13.).color(p.ink))
                                    .truncate()
                                    .frame(false),
                            )
                            .on_hover_text(&label)
                            .clicked()
                        {
                            inspect = Some(key);
                        }
                    }
                }
            } else if let Some(space) = &self.space_db.space {
                ui.label(theme::text(&space.name, 13.).color(p.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            theme::text(format!("搜索    {}", theme::shortcut("K")), 13.)
                                .color(p.muted),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    self.open_palette();
                }
                let (_, drag) =
                    ui.allocate_exact_size(vec2(ui.available_width().max(0.), 30.), Sense::drag());
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            });
        });
        if let Some(dest) = destination {
            self.show_place(dest);
        }
        if let Some(key) = inspect {
            if self.page == Page::Metro {
                self.reasoning.focus(&key);
            } else {
                crate::views::graph_canvas::request(
                    ui,
                    crate::views::graph_canvas::Inspect::Related(
                        key,
                        self.focus
                            .as_ref()
                            .and_then(Focus::version)
                            .map(str::to_owned),
                    ),
                );
            }
        }
        ui.add_space(6.);
        ui.separator();
        ui.add_space(8.);
    }
}
