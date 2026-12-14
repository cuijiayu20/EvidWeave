//! Spotlight the actual widgets. Store just the user's view while showing the
//! real project through temporary navigation state; never create a demo project.
use super::*;
use crate::views::project_tree::View;
use egui::{pos2, Align, Color32, Id, Rect, Stroke};
use studio::Mode;
use theme::text;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Spot {
    Picker,
    File,
    New,
    Study,
    Question,
    Hypothesis,
    Plan,
    Prediction,
    Versions,
    Results,
    Relations,
    Settings,
    Cli,
    Help,
}
impl Spot {
    fn copy(self) -> (&'static str, &'static str) {
        match self {
            Self::Picker=>("从这里切换项目","顶栏左侧可切换工作空间和项目。切换项目时，其他项目仍保留在原工作区。"),
            Self::File=>("创建或打开工作区","在「文件」里选择新建空间、打开空间或关联已有项目。新建空间时可以自己选目录。"),
            Self::New=>("创建第一个研究项目","给项目取个名字就可以开始。创建后，引导会继续介绍研究问题、模型版本和实验记录。"),
            Self::Study=>("从研究问题出发","把值得研究的现象写成问题。这里可以回看同一个问题下的假设、实验和证据。"),
            Self::Question=>("把问题写具体","点「＋ 新问题」记录想弄清的现象。比如，暴雨中漏检的车，是在哪一步被过滤掉的？"),
            Self::Hypothesis=>("保留不同的解释","点「＋ 假设」分别写下可能原因。比如候选框没有生成，或是分数低于保留阈值。"),
            Self::Plan=>("用实验区分假设","勾选假设后，在这里设计实验。一次实验可同时检验多个解释，也能比较多个基线。"),
            Self::Prediction=>("先写预期，再看结果","在每个实验和假设的交叉处写下预期。结果回来后关联观察，逐条核对。"),
            Self::Versions=>("追查 AI 改了什么","从基线展开版本，在「相比父版本」里核对组件和参数变化。结合实际运行提交查回源码。"),
            Self::Results=>("回到实验和数据","点实验看实测版本和改动。勾选列表中的两项实验，点「创建比较卡」对照结果。"),
            Self::Relations=>("沿关联继续追问","在这里按类型筛选相关记录。单击查看详情，双击将这张卡设为中心。"),
            Self::Settings=>("配置你的工作环境","左下角设置中可以指定模型源码目录、安装命令行工具，或导出空间备份。"),
            Self::Cli=>("一键安装命令行","开启后自动安装 rc-cli 并加入 PATH。关闭时卸载并移除相应路径。引导不会替你打开开关。"),
            Self::Help=>("随时回来查操作","「帮助」中有可搜索的使用手册、快捷键和常见问题。也可以在这里重新开始引导。"),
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
pub(crate) fn target(ui: &Ui, spot: Spot) -> bool {
    ui.ctx()
        .data(|d| d.get_temp::<Spot>(Id::unique("tour-current")))
        == Some(spot)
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
            self.rail_hidden = self.project.is_some();
            self.nav_folded = false;
            t.steps = vec![Picker, File];
            if let Some((_, db)) = &self.project {
                t.steps.extend([Study, Question]);
                if !db.questions.is_empty() {
                    t.steps.extend([Hypothesis, Plan, Prediction]);
                }
                t.steps.extend([Versions, Results, Relations]);
            }
            t.steps.push(Settings);
            #[cfg(any(windows, target_os = "macos"))]
            t.steps.push(Cli);
            t.steps.push(Help);
            if self.project.is_none() && self.titles.is_empty() {
                t.steps.push(New);
            }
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
        self.tree
            .select_section((spot == Versions).then_some(View::Versions));
        let mode = match spot {
            Study | Question | Hypothesis | Plan | Prediction => Mode::Study,
            Results | Relations => Mode::Results,
            _ => Mode::Home,
        };
        if self.desk.mode != mode {
            self.desk.change(mode);
        }
        self.desk.study.tab = usize::from(spot == Prediction);
        self.preferences.visible = spot == Cli;
        if spot == Cli {
            self.preferences.select_commands();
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
        let focus = anchor.map(|r| r.expand(5.).intersect(screen.shrink(2.)));
        let w = 354_f32.min(screen.width() - 32.);
        let h = 198.;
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
                        ui.add(egui::Label::new(text(description, 14.).color(muted)).wrap());
                        ui.add_space(12.);
                        ui.horizontal(|ui| {
                            if t.index > 0 {
                                prev |= ui
                                    .add(Button::new(text("上一步", 14.).color(fg)).frame(false))
                                    .clicked();
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let label = if spot == Spot::New {
                                    "新建项目"
                                } else if last {
                                    "完成"
                                } else {
                                    "下一步"
                                };
                                let clicked =
                                    theme::primary_button_sized(ui, label, vec2(91., 32.))
                                        .clicked();
                                if spot == Spot::New {
                                    create = clicked;
                                } else {
                                    next |= clicked;
                                }
                                if spot == Spot::New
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
                        .exact_size(48.)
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
            assert_eq!(steps.contains(&Spot::New), !demo);
            assert_eq!(steps.contains(&Spot::Prediction), demo);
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
