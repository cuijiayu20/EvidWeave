//! Spotlight the actual widgets. Store just the user's view while showing the
//! real project through temporary navigation state; never create a demo project.
use super::*;
use egui::{pos2, Align, Color32, Id, Rect, Stroke};
use studio::Mode;
use theme::text;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Spot {
    Tree,
    Write,
    Dive,
    Links,
    Canvas,
    New,
}
pub(super) const GESTURES: [(&str, &str); 3] = [
    ("单击", "打开写作"),
    ("双击", "进入子卡"),
    ("右键", "查看卡片关系"),
];
pub(super) const VIEW_HELP: &str =
    "点左侧「版本树」图标，在侧面查看模型。视图按规则自动汇集记录，版本树按模型列出各版，点三角展开分支。";
pub(super) const CANVAS_HELP: &str =
    "画布只放你选的卡片。拖入、摆放、连线，移出画布仍保留原卡。两处共用同一份内容。";

impl Spot {
    fn copy(self) -> (&'static str, &'static str) {
        match self {
            Self::Tree => ("从模型版本树开始", VIEW_HELP),
            Self::Write => (
                "单击卡片，打开写作",
                "单击模型或版本名称，在写作区记录想法、改动和结果。再次打开同一张卡，就能继续写。",
            ),
            Self::Dive => (
                "双击卡片，进入子卡",
                "双击同一张卡，打开它的子画布。可以继续深入，也可以点顶部路径返回上层。",
            ),
            Self::Links => (
                "右键卡片，查看关系",
                "右键打开「卡片关系」，沿关联找到实验、运行和其他卡片。查看架构也在右键菜单里。",
            ),
            Self::Canvas => ("在画布上自由组织", CANVAS_HELP),
            Self::New => (
                "新建项目",
                "在「文件 → 新建项目」给课题命名、选择文件夹。建好后，打开版本树，点「新建模型」。",
            ),
        }
    }
    fn gesture(self) -> Option<usize> {
        match self {
            Self::Write => Some(0),
            Self::Dive => Some(1),
            Self::Links => Some(2),
            _ => None,
        }
    }
}
fn key(spot: Spot) -> Id {
    Id::unique(("evidweave-spot", spot))
}
pub(crate) fn mark(ui: &Ui, spot: Spot, rect: Rect) {
    let clip = ui.clip_rect();
    ui.ctx()
        .data_mut(|d| d.insert_temp(key(spot), rect.intersect(clip)));
}
// Anchor the three gestures to the same visible row, without selecting or editing it.
pub(crate) fn mark_card(ui: &Ui, rect: Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let spot = ui
        .ctx()
        .data(|d| d.get_temp::<Spot>(Id::unique("tour-current")));
    if let Some(s) = spot.filter(|s| s.gesture().is_some()) {
        let r = rect.intersect(ui.clip_rect());
        if r.height() >= 22. && ui.ctx().data(|d| d.get_temp::<Rect>(key(s)).is_none()) {
            mark(ui, s, r);
        }
    }
}

// Self-contained sample: the real card stays untouched even on an empty project.
fn example(ui: &mut Ui, step: usize, start: f64) {
    use egui::{Align2, FontId};
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 86.), egui::Sense::hover());
    let p = ui.painter();
    let at = |x, y| r.min + vec2(x, y);
    let ink = Color32::from_rgb(225, 234, 255);
    let blue = Color32::from_rgb(150, 193, 255);
    let gray = Color32::from_rgb(130, 149, 179);
    let node = |x, y, w, h, title: &str, color| {
        let area = Rect::from_min_size(at(x, y), vec2(w, h));
        p.rect_filled(area, 6., Color32::from_rgb(40, 57, 82));
        p.text(
            area.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(12.),
            color,
        );
    };
    p.rect_filled(r, 9., Color32::from_rgb(15, 23, 38));
    let t = (ui.input(|i| i.time) - start).max(0.) as f32;
    let (gesture, _) = GESTURES[step];
    p.text(
        at(59., 17.),
        Align2::CENTER_CENTER,
        format!("示例 · {gesture}"),
        FontId::proportional(11.5),
        gray,
    );
    node(12., 32., 94., 34., "检索模型 v1", blue);
    let click = at(92., 60.);
    let delay = if step == 1 { 0.32 } else { 0. };
    for dt in [0., delay] {
        let phase = (t - dt) / 0.34;
        if (0.0..1.0).contains(&phase) {
            p.circle_stroke(
                click,
                3. + 11. * phase,
                Stroke::new(1.7, blue.gamma_multiply(1. - phase)),
            );
        }
        if delay == 0. {
            break;
        }
    }
    p.circle_filled(click, 3., blue);
    p.arrow(at(115., 47.), vec2(23., 0.), Stroke::new(1.3, gray));
    if t < delay + 0.55 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(32));
    }
    if t < delay + 0.15 {
        return;
    }
    let w = r.width() - 158.;
    match step {
        0 => {
            node(148., 10., w, 65., "", ink);
            p.text(
                at(158., 26.),
                Align2::LEFT_CENTER,
                "写作",
                FontId::proportional(12.),
                blue,
            );
            p.text(
                at(158., 53.),
                Align2::LEFT_CENTER,
                "增加候选数量",
                FontId::proportional(12.5),
                ink,
            );
            p.line_segment([at(238., 46.), at(238., 60.)], Stroke::new(1.4, blue));
        }
        1 => {
            p.text(
                at(148., 21.),
                Align2::LEFT_CENTER,
                "检索模型 v1  /  子卡",
                FontId::proportional(12.),
                ink,
            );
            let width = (w - 9.) * 0.5;
            node(148., 39., width, 31., "召回", ink);
            node(157. + width, 39., width, 31., "重排", ink);
        }
        _ => {
            node(148., 9., w, 29., "卡片关系", blue);
            p.text(
                at(156., 57.),
                Align2::LEFT_CENTER,
                "实验  ·  召回率对照",
                FontId::proportional(12.),
                ink,
            );
        }
    }
}

struct Original {
    desk: studio::Desk,
    tree: ProjectTree,
    page: Page,
    focus: Option<Focus>,
    sheet: Option<(Page, String)>,
    hidden: bool,
    folded: bool,
    preferences: preferences::Window,
}
#[derive(Default)]
pub(super) struct Tour {
    steps: Vec<Spot>,
    index: usize,
    original: Option<Box<Original>>,
    applied: Option<usize>,
    started: f64,
}
impl App {
    pub(super) fn begin_tour(&mut self) {
        self.tour = Some(Tour::default());
    }
    pub(super) fn prepare_tour(&mut self, ui: &Ui) {
        use Spot::*;
        let Some(t) = self.tour.as_mut() else { return };
        if t.original.is_none() {
            t.original = Some(Box::new(Original {
                desk: std::mem::take(&mut self.desk),
                tree: std::mem::take(&mut self.tree),
                page: self.page,
                focus: self.focus.take(),
                sheet: self.sheet.take(),
                hidden: self.rail_hidden,
                folded: self.nav_folded,
                preferences: std::mem::take(&mut self.preferences),
            }));
            self.rail_hidden = true;
            self.nav_folded = false;
            t.steps = if self.project.is_some() {
                vec![Tree, Write, Dive, Links, Canvas, New]
            } else {
                vec![New]
            };
        }
        let spot = t.steps[t.index];
        ui.ctx().data_mut(|d| {
            d.remove::<Rect>(key(spot));
            d.insert_temp(Id::unique("tour-current"), spot);
        });
        if t.applied == Some(t.index) {
            return;
        }
        t.applied = Some(t.index);
        self.page = if self.project.is_some() {
            Page::Overview
        } else {
            Page::Board
        };
        t.started = ui.input(|i| i.time);
        self.rail_hidden = spot != Canvas;
        if self.project.is_some() {
            if spot == Canvas {
                self.tree.select_section(None);
                self.desk.change(Mode::Mixed);
            } else {
                self.tree.show_versions();
            }
        }
        ui.ctx().request_repaint();
    }

    pub(super) fn show_tour(&mut self, ui: &mut Ui) {
        let Some(t) = self.tour.as_mut() else { return };
        if t.steps.is_empty() {
            ui.ctx().request_repaint();
            return;
        }
        let ctx = ui.ctx();
        let spot = t.steps[t.index];
        let (heading, description) = spot.copy();
        let screen = ctx.content_rect();
        let anchor = ctx
            .data(|d| d.get_temp::<Rect>(key(spot)))
            .filter(|r| r.is_positive());
        let (mut prev, mut next, mut skip, mut create) = (false, false, false, false);
        ctx.input_mut(|i| {
            skip = i.consume_key(Modifiers::NONE, Key::Escape);
            prev = i.consume_key(Modifiers::NONE, Key::ArrowLeft);
            next = i.consume_key(Modifiers::NONE, Key::ArrowRight);
        });
        let anchor = anchor.or_else(|| {
            spot.gesture()
                .and_then(|_| ctx.data(|d| d.get_temp::<Rect>(key(Spot::Tree))))
        });
        let focus = anchor.map(|r| r.expand(5.).intersect(screen.shrink(2.)));
        let w = 354_f32.min(screen.width() - 32.);
        let h = if spot.gesture().is_some() { 288. } else { 198. };
        let first_project = self.project.is_none();
        let r = focus.unwrap_or(Rect::from_center_size(screen.center(), vec2(0., 0.)));
        let (x, y) = if focus.is_none() {
            (screen.center().x - w / 2., screen.center().y - h / 2.)
        } else if r.right() + w + 28. < screen.right() {
            (r.right() + 16., r.center().y - 58.)
        } else if r.bottom() + h + 32. < screen.bottom() {
            (r.center().x - w / 2., r.bottom() + 16.)
        } else if r.left() > w + 28. {
            (r.left() - w - 16., r.center().y - 58.)
        } else {
            (r.center().x - w / 2., r.top() - h - 14.)
        };
        let pos = pos2(
            x.clamp(12., (screen.right() - w - 12.).max(12.)),
            y.clamp(32., (screen.bottom() - h - 12.).max(32.)),
        );
        let area = egui::Area::new(Id::unique("tour-window"))
            .movable(false)
            .fade_in(false)
            .order(egui::Order::Foreground)
            .sense(egui::Sense::hover())
            .fixed_pos(pos);
        ctx.move_to_top(area.layer());
        let last = t.index + 1 == t.steps.len();
        let _modal = egui::Modal::new(Id::unique("tour-dialog"))
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                let painter = ui.painter().with_clip_rect(screen);
                let dim = Color32::from_rgba_unmultiplied(8, 13, 25, 186);
                if let Some(rect) = focus {
                    for patch in [
                        Rect::from_min_max(screen.min, pos2(screen.right(), rect.top())),
                        Rect::from_min_max(pos2(screen.left(), rect.bottom()), screen.max),
                        Rect::from_min_max(pos2(screen.left(), rect.top()), rect.left_bottom()),
                        Rect::from_min_max(rect.right_top(), pos2(screen.right(), rect.bottom())),
                    ] {
                        painter.rect_filled(patch, 0, dim);
                    }
                    painter.rect_stroke(
                        rect,
                        7,
                        Stroke::new(2., Color32::from_rgb(144, 183, 255)),
                        egui::StrokeKind::Outside,
                    );
                    painter.rect_stroke(
                        rect.expand(3.),
                        10,
                        Stroke::new(4., Color32::from_rgba_unmultiplied(104, 148, 255, 56)),
                        egui::StrokeKind::Outside,
                    );
                } else {
                    painter.rect_filled(screen, 0, dim);
                }
                let fg = Color32::from_rgb(241, 245, 255);
                let muted = Color32::from_rgb(186, 199, 222);
                let accent = Color32::from_rgb(154, 193, 255);
                ui.visuals_mut().override_text_color = Some(fg);
                ui.visuals_mut().widgets.hovered.weak_bg_fill = Color32::from_rgb(55, 69, 96);
                ui.visuals_mut().widgets.active.weak_bg_fill = Color32::from_rgb(63, 82, 117);
                Frame::NONE
                    .fill(Color32::from_rgb(24, 32, 49))
                    .corner_radius(15)
                    .inner_margin(17)
                    .stroke(Stroke::new(1., Color32::from_rgb(71, 86, 113)))
                    .show(ui, |ui| {
                        ui.set_width(w - 36.);
                        ui.horizontal(|ui| {
                            ui.label(
                                text(
                                    format!("研脉指引    {} / {}", t.index + 1, t.steps.len()),
                                    13.,
                                )
                                .color(accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                skip |= ui
                                    .add(Button::new(text("跳过", 13.).color(muted)).frame(false))
                                    .on_hover_text("Esc")
                                    .clicked();
                            });
                        });
                        ui.add_space(4.);
                        ui.label(text(heading, 18.).strong().color(fg));
                        ui.add_space(4.);
                        if let Some(step) = spot.gesture() {
                            example(ui, step, t.started);
                            ui.add_space(5.);
                        }
                        ui.add(egui::Label::new(text(description, 14.).color(muted)).wrap());
                        ui.add_space(12.);
                        ui.horizontal(|ui| {
                            if t.index > 0 {
                                prev |= ui
                                    .add(Button::new(text("上一步", 14.).color(fg)).frame(false))
                                    .clicked();
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let label = if first_project && spot == Spot::New {
                                    "新建项目"
                                } else if last {
                                    "完成"
                                } else {
                                    "下一步"
                                };
                                let clicked =
                                    theme::primary_button_sized(ui, label, vec2(91., 32.))
                                        .clicked();
                                if first_project && spot == Spot::New {
                                    create = clicked;
                                } else {
                                    next |= clicked;
                                }
                                if first_project
                                    && spot == Spot::New
                                    && ui
                                        .add(
                                            Button::new(text("稍后再建", 13.).color(muted))
                                                .frame(false),
                                        )
                                        .clicked()
                                {
                                    skip = true;
                                }
                            });
                        });
                    });
            });
        if skip || create || (last && next) {
            let original = self.tour.take().unwrap().original.unwrap();
            self.desk = original.desk;
            self.tree = original.tree;
            self.page = original.page;
            self.focus = original.focus;
            self.sheet = original.sheet;
            self.preferences = original.preferences;
            self.rail_hidden = original.hidden;
            self.nav_folded = original.folded;
            ctx.data_mut(|d| d.remove::<Spot>(Id::unique("tour-current")));
            self.prefs.onboarding_seen = true;
            self.prefs.spotlight_seen = true;
            self.prefs.continue_project_tour = create;
            if let Err(e) = self.save_prefs() {
                self.error = Some(e);
            }
            if create {
                self.dispatch(Action::Dialog(DialogKind::NewProject));
            }
            ctx.request_repaint();
        } else if prev || next {
            t.index = if prev {
                t.index.saturating_sub(1)
            } else {
                t.index + 1
            };
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_tree_toggle_keeps_the_current_view_and_original_sidebar() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(
            &ctx,
            Options {
                space: Some(root.path().join("space")),
                demo: true,
                page: Some(crate::StartPage::Work(Page::Overview)),
                ..Default::default()
            },
        ).unwrap();
        app.studio_mode(Mode::Results);
        let original = app.current_destination();
        let was_open = app.sidebar_is_open();
        let frame = |app: &mut App, events| {
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1440., 850.))),
                events,
                ..Default::default()
            }, |ui| {
                egui::Panel::left("activity").exact_size(48.).show(ui, |ui| app.activity_bar(ui));
                if app.sidebar_is_open() {
                    egui::Panel::left("side").exact_size(252.).show(ui, |ui| app.sidebar(ui));
                }
                egui::CentralPanel::default().show(ui, |ui| app.content(ui));
            })
        };
        frame(&mut app, vec![]);
        let toggle = |app: &mut App| {
            let pos = ctx.data(|d| d.get_temp::<Rect>(key(Spot::Tree))).unwrap().center();
            for pressed in [true, false] {
                frame(app, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                }]);
            }
            frame(app, vec![]);
        };
        toggle(&mut app);
        assert!(app.sidebar_is_open() && app.side_versions.is_some());
        assert!(app.current_destination() == original);
        let output = frame(&mut app, vec![]);
        let visible = |label: &str| output.shapes.iter().any(|s| {
            let egui::Shape::Text(t) = &s.shape else { return false };
            t.galley.text().contains(label) && s.clip_rect.intersects(Rect::from_min_size(t.pos, t.galley.size()))
        });
        assert!(visible("完整视图") && visible("实验记录") && visible("DenseRAG"));
        assert!(!visible("卡片操作"));
        toggle(&mut app);
        assert!(app.side_versions.is_none());
        assert_eq!(app.sidebar_is_open(), was_open);
        assert!(app.current_destination() == original);
    }

    #[test]
    fn spotlight_follows_live_controls_and_restores_the_workspace() {
        for demo in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let mut app = App::new(
                &ctx,
                Options {
                    space: Some(dir.path().join("space")),
                    demo,
                    page: Some(crate::StartPage::Onboarding),
                    ..Default::default()
                },
            )
            .unwrap();
            let original = app.page;
            app.rail_hidden = true;
            app.nav_folded = true;
            let frame = |app: &mut App, advance: bool| {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100., 760.))),
                    ..Default::default()
                };
                if advance {
                    for pressed in [true, false] {
                        input.events.push(egui::Event::Key {
                            key: Key::ArrowRight,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
                let _ = ctx.run_ui(input, |ui| {
                    app.prepare_tour(ui);
                    app.top_menu(ui);
                    egui::Panel::left("test-activity")
                        .exact_size(48.0)
                        .show(ui, |ui| app.activity_bar(ui));
                    if app.sidebar_is_open() {
                        egui::Panel::left("test-left")
                            .default_size(252.)
                            .show(ui, |ui| app.sidebar(ui));
                    }
                    egui::CentralPanel::default().show(ui, |ui| app.content(ui));
                    app.preferences_window(ui.ctx());
                    app.show_tour(ui);
                });
            };
            frame(&mut app, false);
            let steps = app.tour.as_ref().unwrap().steps.clone();
            if demo {
                assert_eq!(
                    steps,
                    [
                        Spot::Tree,
                        Spot::Write,
                        Spot::Dive,
                        Spot::Links,
                        Spot::Canvas,
                        Spot::New
                    ]
                );
            } else {
                assert_eq!(steps, [Spot::New]);
            }
            for spot in steps {
                for _ in 0..12 {
                    frame(&mut app, false);
                }
                let r = ctx.data(|d| d.get_temp::<Rect>(key(spot)));
                assert!(
                    r.is_some_and(|r| r.is_positive()),
                    "missing target {spot:?} (demo={demo}): {r:?}"
                );
                frame(&mut app, true);
            }
            assert!(app.tour.is_none());
            assert_eq!(app.page, original);
            assert!(app.rail_hidden && app.nav_folded && !app.preferences.visible);
            assert!(app.prefs.spotlight_seen);
        }
    }
}
