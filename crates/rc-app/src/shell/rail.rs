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
        33.
    } else {
        39.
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

const SECTIONS: &[(Option<View>, &str, Icon)] = &[
    (None, "工作画布", Icon::Book),
    (Some(View::Versions), "版本树", Icon::Branch),
    (Some(View::Questions), "问题树", Icon::Question),
    (Some(View::Experiments), "实验树", Icon::Lab),
    (Some(View::Components), "组件目录", Icon::Grid),
];

impl App {
    pub(super) fn go_section(&mut self, section: Option<View>) {
        self.tree.select_section(section);
        self.dispatch(Action::Page(Page::Overview));
    }

    pub(super) fn tools(&mut self, ui: &mut Ui) {
        let mut dest = None;
        let mut methods = false;
        ui.set_min_width(166.);
        if self.in_notebook() {
            if ui.button("研究进展").clicked() {
                self.go_section(None);
                self.tree.analysis = true;
                ui.close();
            }
            if ui.button("统计分析").clicked() {
                self.statistics.path = false;
                self.dispatch(Action::Page(Page::Statistics));
                ui.close();
            }
        }
        ui.separator();
        for (group, items) in [
            (
                "现状与目标",
                &[Page::Compare, Page::Domain, Page::Ideal][..],
            ),
            (
                "方法与实现",
                &[Page::MethodMaps, Page::Baselines, Page::RunsCompare][..],
            ),
            (
                "研究记录",
                &[
                    Page::Phenomena,
                    Page::Research,
                    Page::Experiments,
                    Page::Claims,
                ][..],
            ),
            (
                "项目资料",
                &[Page::Submissions, Page::Outputs, Page::Guide][..],
            ),
        ] {
            ui.menu_button(group, |ui| {
                ui.set_min_width(156.);
                if group == "方法与实现" && ui.button("方法框架").clicked() {
                    dest = Some(Page::Metro);
                    methods = true;
                    ui.close();
                }
                for &target in items {
                    if ui
                        .selectable_label(self.page == target, target.name())
                        .on_hover_text(target.help())
                        .clicked()
                    {
                        if target == Page::Phenomena {
                            self.research.phen_tab = 0;
                        }
                        dest = Some(target);
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        if ui.button("实验错误").clicked() {
            self.errors = Some(crate::views::errors::Browser::new(""));
            ui.close();
        }
        if ui.button("错误图像").clicked() {
            self.research.phen_tab = 3;
            self.research.selected_phenomenon = None;
            dest = Some(Page::Phenomena);
            ui.close();
        }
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
            if methods {
                if let Some((_, db)) = &self.project {
                    self.reasoning.methods(db, &self.space_db);
                }
            }
        }
    }

    pub(super) fn rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 3.;
        let current = self.project.as_ref().map(|(_, db)| self.tree.section(db));
        if current.is_none() {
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
        if row(
            ui,
            Icon::Pulse,
            "项目总览",
            self.in_studio() && self.desk.mode == studio::Mode::Home,
        )
        .clicked()
        {
            self.studio_mode(studio::Mode::Home);
        }
        for &(section, label, icon) in SECTIONS {
            if row(
                ui,
                icon,
                label,
                self.page == Page::Overview && current == Some(section) && !self.tree.analysis,
            )
            .clicked()
            {
                if section.is_none() {
                    self.studio_mode(studio::Mode::Mixed);
                } else {
                    self.go_section(section);
                }
            }
        }
        if row(ui, Icon::Canvas, "推理画布", self.page == Page::Metro).clicked() {
            self.dispatch(Action::Page(Page::Metro));
        }
        if row(
            ui,
            Icon::Pulse,
            "研究进展",
            self.page == Page::Overview && self.tree.progress.open && self.tree.analysis,
        )
        .clicked()
        {
            self.go_section(None);
            self.tree.analysis = true;
        }
        if row(ui, Icon::Chart, "统计分析", self.page == Page::Statistics).clicked() {
            self.statistics.path = false;
            self.dispatch(Action::Page(Page::Statistics));
        }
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
        let origin = self.project.as_ref().map(|(_, db)| {
            self.book
                .selected
                .as_ref()
                .and_then(|id| db.experiments.get(id))
                .map(|e| e.title.clone())
                .unwrap_or_default()
        });
        let compact = ui.available_width() < 680.;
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
                .on_hover_text("显示或收起侧栏   ⌘B")
                .clicked()
            {
                self.rail_hidden = !self.rail_hidden;
                ui.ctx().request_repaint();
            }
            if !self.trail.is_empty() {
                let desc = self.trail.last().unwrap().page.name();
                if ui
                    .add(egui::Button::new(theme::text("←", 19.).color(p.ink)).frame(false))
                    .on_hover_text(format!("返回{desc}   ⌘["))
                    .clicked()
                {
                    self.return_to_previous();
                }
            }
            if let Some(name) = origin {
                let home = if self.desk.mode != super::studio::Mode::Book {
                    "回到画布".into()
                } else if compact || name.is_empty() {
                    "回到笔记".into()
                } else {
                    format!("回到笔记  ·  {name}")
                };
                if ui
                    .add_sized(
                        vec2((ui.available_width() - 260.).clamp(94., 310.), 28.),
                        egui::Button::new(theme::text(home, 13.).color(p.flow))
                            .truncate()
                            .frame(false),
                    )
                    .on_hover_text(format!("直接返回上次的工作区  {name}"))
                    .clicked()
                {
                    self.go_section(None);
                }
                if let Some(target) = super::notebook::views_menu(ui) {
                    self.show_place(target);
                }
            } else if let Some(space) = &self.space_db.space {
                ui.label(theme::text(&space.name, 13.).color(p.muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(theme::text("搜索    ⌘K", 13.).color(p.muted))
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
        ui.add_space(6.);
        ui.separator();
        ui.add_space(8.);
    }
}
