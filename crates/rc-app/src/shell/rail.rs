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
    Settings,
    Folder,
    Inbox,
    Book,
    Relations,
    Search,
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
        Icon::Relations => {
            line((6., 9.), (14., 5.));
            line((6., 11.), (14., 15.));
            for (x, y) in [(4., 10.), (16., 4.), (16., 16.)] {
                paint.circle_stroke(at(x, y), 2.6, stroke);
            }
        }
        Icon::Search => {
            ring(9., 9., 5.4);
            line((13., 13.), (17.5, 17.5));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PrimaryArea {
    Overview,
    Library,
    Canvas,
    Other,
}

fn activity_button(
    ui: &mut Ui,
    icon: Icon,
    active: bool,
    enabled: bool,
    hint: &str,
    badge: usize,
) -> egui::Response {
    let p = theme::Palette::from_ui(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, res) = ui.allocate_exact_size(vec2(36., 36.), sense);
    let over = enabled && (res.hovered() || res.has_focus());
    if active || over {
        ui.painter().rect_filled(
            r,
            9,
            if active {
                if ui.visuals().dark_mode {
                    p.flow_bg
                } else {
                    egui::Color32::from_rgb(222, 233, 253)
                }
            } else {
                p.control_hover
            },
        );
    }
    if active {
        ui.painter().vline(
            r.left() - 4.,
            (r.top() + 8.)..=(r.bottom() - 8.),
            Stroke::new(2.5, p.flow),
        );
    }
    let fg = if !enabled {
        p.muted.gamma_multiply(0.35)
    } else if active {
        p.flow
    } else if over {
        p.ink
    } else {
        p.muted
    };
    line_icon(ui, Rect::from_center_size(r.center(), vec2(20., 20.)), icon, fg);
    if badge > 0 {
        let label = if badge > 9 {
            "9+".to_owned()
        } else {
            badge.to_string()
        };
        let pill = Rect::from_center_size(r.right_top() + vec2(-6., 7.), vec2(17., 14.));
        ui.painter().rect_filled(pill, 7, p.warn);
        ui.painter().text(
            pill.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.5),
            egui::Color32::WHITE,
        );
    }
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, hint));
    let res = if enabled {
        res.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        res
    };
    res.on_hover_text(hint)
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
    if icon == Icon::Relations {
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
    pub(super) fn primary_area(&self) -> PrimaryArea {
        use studio::Mode;
        if self.project.is_none() || self.page.is_space_page() || self.page == Page::Submissions {
            return PrimaryArea::Other;
        }
        if self.in_studio() {
            if self.desk.scene().is_some() || self.desk.is_inside() {
                PrimaryArea::Canvas
            } else if self.desk.mode == Mode::Home && self.desk.reader.is_none() {
                PrimaryArea::Overview
            } else {
                PrimaryArea::Library
            }
        } else {
            PrimaryArea::Library
        }
    }

    pub(super) fn remember_area_destination(&mut self) {
        use super::notebook::Destination as D;
        use studio::Mode;
        if self.project.is_none() {
            return;
        }
        let dest = self.current_destination();
        match dest {
            D::Mode(m @ (Mode::Mixed | Mode::Reasoning | Mode::Lab)) => {
                self.last_canvas = m;
            }
            D::Mode(Mode::Home) | D::Page(Page::Submissions | Page::Outputs) => {}
            D::Page(p) if p.is_space_page() => {}
            other => {
                self.last_library = other;
            }
        }
    }

    /// Fixed 48px primary workspace rail: 3 core entries (Overview / Research Library / Canvas)
    /// and 3 bottom utilities (Submissions Review with real badge, Search, Settings).
    pub(super) fn activity_bar(&mut self, ui: &mut Ui) {
        use studio::Mode;
        let has_project = self.project.is_some();
        let area = self.primary_area();
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.add_space(4.);
            let (logo_rect, logo_hit) = ui.allocate_exact_size(vec2(34., 34.), Sense::click());
            theme::logo(ui.painter(), logo_rect.center(), 27.);
            if logo_hit
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if has_project {
                    "研脉 · 回到总览"
                } else {
                    "研脉 · 空间总览"
                })
                .clicked()
            {
                if has_project {
                    self.studio_mode(Mode::Home);
                } else {
                    self.dispatch(Action::Page(Page::Board));
                }
            }
            ui.add_space(4.);

            let overview_hint = if has_project {
                "总览 · 继续上次研究（再次点击切换左栏）"
            } else {
                "总览（请先新建或打开项目）"
            };
            if activity_button(
                ui,
                Icon::Pulse,
                area == PrimaryArea::Overview,
                has_project,
                overview_hint,
                0,
            )
            .clicked()
            {
                if area == PrimaryArea::Overview {
                    self.toggle_sidebar();
                } else {
                    self.studio_mode(Mode::Home);
                }
                ui.ctx().request_repaint();
            }

            let library_hint = if has_project {
                "研究库 · 实验、问题、版本、异常与架构（再次点击切换左栏）"
            } else {
                "研究库（请先新建或打开项目）"
            };
            if activity_button(
                ui,
                Icon::Lab,
                area == PrimaryArea::Library,
                has_project,
                library_hint,
                0,
            )
            .clicked()
            {
                if area == PrimaryArea::Library {
                    self.toggle_sidebar();
                } else {
                    let target = self.last_library;
                    self.show_place(target);
                }
                ui.ctx().request_repaint();
            }

            let canvas_hint = if has_project {
                "画布 · 工作、推理与实验画布（再次点击切换左栏）"
            } else {
                "画布（请先新建或打开项目）"
            };
            if activity_button(
                ui,
                Icon::Canvas,
                area == PrimaryArea::Canvas,
                has_project,
                canvas_hint,
                0,
            )
            .clicked()
            {
                if area == PrimaryArea::Canvas {
                    self.toggle_sidebar();
                } else {
                    let mode = if self.last_canvas.is_canvas() {
                        self.last_canvas
                    } else {
                        Mode::Mixed
                    };
                    self.studio_mode(mode);
                }
                ui.ctx().request_repaint();
            }
        });

        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.add_space(6.);
            let settings_btn = activity_button(
                ui,
                Icon::Settings,
                self.preferences.visible,
                true,
                &format!("设置与备份  {}", theme::shortcut(",")),
                0,
            );
            onboarding::mark(ui, onboarding::Spot::Settings, settings_btn.rect);
            if settings_btn.clicked() {
                self.dispatch(Action::Page(Page::Settings));
            }

            if activity_button(
                ui,
                Icon::Search,
                self.palette.is_some(),
                true,
                &format!("搜索卡片与命令  {}", theme::shortcut("K")),
                0,
            )
            .clicked()
            {
                self.open_palette();
            }

            let pending = if has_project {
                self.submissions.pending_count()
            } else {
                0
            };
            let review_hint = if !has_project {
                "导入与审阅（请先打开项目）".to_owned()
            } else if pending > 0 {
                format!("导入与审阅 · {pending} 项待审提议")
            } else {
                "导入与审阅 · 材料库与提议审阅".to_owned()
            };
            if activity_button(
                ui,
                Icon::Inbox,
                self.page == Page::Submissions,
                has_project,
                &review_hint,
                pending,
            )
            .clicked()
            {
                if let Some((store, db)) = &self.project {
                    let _ = self.submissions.rescan(store, db, &self.space_db);
                }
                self.dispatch(Action::Page(Page::Submissions));
            }
        });
    }

    pub(super) fn library_bar(&mut self, ui: &mut Ui) {
        use super::notebook::Destination as D;
        use studio::Mode;
        if self.primary_area() != PrimaryArea::Library || self.desk.reader.is_some() {
            return;
        }
        let p = theme::Palette::from_ui(ui);
        let current = self.current_destination();
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            theme::segmented_bar(ui, |ui| {
                for (dest, label, spot) in [
                    (D::Results, "实验记录", Some(onboarding::Spot::Results)),
                    (D::Mode(Mode::Study), "问题工作台", Some(onboarding::Spot::Study)),
                    (
                        D::Section(Some(View::Versions)),
                        "版本树",
                        Some(onboarding::Spot::Versions),
                    ),
                    (D::Mode(Mode::Samples), "异常样本", None),
                    (D::Mode(Mode::Methods), "方法与架构", None),
                ] {
                    let hit = theme::segment(ui, current == dest, label);
                    if let Some(s) = spot {
                        onboarding::mark(ui, s, hit.rect);
                    }
                    if hit.clicked() {
                        go = Some(dest);
                    }
                }
            });
            let all_btn = ui
                .add(
                    Button::new(theme::text("全部视图 ▾", 13.).color(p.muted))
                        .frame(false),
                )
                .on_hover_text("统计分析、结论与决策、领域与理想模型、树与分类视图");
            egui::Popup::menu(&all_btn).show(|ui| {
                if let Some(target) = super::notebook::destinations(ui, current) {
                    go = Some(target);
                }
            });
            let rel_on = self.page == Page::Metro;
            let rel = ui
                .add(
                    Button::new(
                        theme::text("关联探索", 13.)
                            .color(if rel_on { p.flow } else { p.muted }),
                    )
                    .frame(false),
                )
                .on_hover_text("沿关联继续追问双向溯源");
            onboarding::mark(ui, onboarding::Spot::Relations, rel.rect);
            if rel.clicked() {
                go = Some(D::Page(Page::Metro));
            }
        });
        ui.add_space(6.);
        if let Some(dest) = go {
            self.show_place(dest);
            ui.ctx().request_repaint();
        }
    }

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
            .on_hover_text("在当前窗口逐步查看真实操作入口")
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
        ui.spacing_mut().item_spacing.y = 2.;
        use super::notebook::Destination as D;
        let current_view = self.current_destination();
        let mut go = None;
        for (dest, icon, name, spot) in [
            (D::Mode(Mode::Home), Icon::Pulse, "项目总览", None),
            (D::Results, Icon::Lab, "实验记录", Some(onboarding::Spot::Results)),
            (D::Mode(Mode::Study), Icon::Question, "问题工作台", Some(onboarding::Spot::Study)),
            (
                D::Section(Some(View::Versions)),
                Icon::Branch,
                "版本树",
                Some(onboarding::Spot::Versions),
            ),
            (D::Mode(Mode::Samples), Icon::Inbox, "异常样本", None),
            (D::Mode(Mode::Methods), Icon::Grid, "方法与架构", None),
        ] {
            let entry = row(ui, icon, name, current_view == dest);
            if let Some(s) = spot {
                if self.primary_area() != PrimaryArea::Library {
                    onboarding::mark(ui, s, entry.rect);
                }
                if onboarding::target(ui, s) && !ui.clip_rect().contains_rect(entry.rect) {
                    entry.scroll_to_me(Some(Align::Center));
                }
            }
            if entry.clicked() {
                go = Some(dest);
            }
        }
        let explore = row(ui, Icon::Relations, "关联探索", self.page == Page::Metro);
        if self.primary_area() != PrimaryArea::Library {
            onboarding::mark(ui, onboarding::Spot::Relations, explore.rect);
        }
        if onboarding::target(ui, onboarding::Spot::Relations)
            && !ui.clip_rect().contains_rect(explore.rect)
        {
            explore.scroll_to_me(Some(Align::Center));
        }
        if explore.clicked() {
            self.dispatch(Action::Page(Page::Metro));
        }
        ui.separator();
        let menu = row(ui, Icon::Folder, "全部视图", false);
        egui::Popup::menu(&menu).show(|ui| {
            if let Some(target) = super::notebook::destinations(ui, current_view) {
                go = Some(target);
            }
        });
        if let Some(dest) = go {
            self.show_place(dest);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn rail_footer(&mut self, ui: &mut Ui) {
        let p = theme::Palette::from_ui(ui);
        ui.separator();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14., 18.), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, p.ok);
            ui.label(theme::text("本地空间", 12.).color(p.muted))
                .on_hover_text(self.space.root().display().to_string());
        });
    }

    pub(super) fn nav_path(&mut self, ui: &mut Ui) {
        let p = theme::Palette::from_ui(ui);
        let mut destination = None;
        let mut inspect = None;
        ui.horizontal(|ui| {
            ui.set_min_height(30.);
            ui.spacing_mut().item_spacing.x = 5.;
            self.space_picker(ui);
            ui.label(theme::text("/", 14.).color(p.subtle));
            self.project_picker(ui);
            if let Some((_, db)) = &self.project {
                ui.label(theme::text("/", 14.).color(p.subtle));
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
                        ui.label(theme::text("/", 14.).color(p.subtle));
                        let w = theme::crumb_width(ui, &label, 13., max);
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
