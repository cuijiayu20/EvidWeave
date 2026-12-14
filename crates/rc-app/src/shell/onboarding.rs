//! First-run practice has no Store or project handle. The only persisted state
//! is the local preference set when leaving the tour.
use super::*;
use egui::{pos2, Align, Align2, Color32, FontId, Rect, Sense, Stroke};
use theme::{text, Palette};

const STEPS: [&str; 4] = ["提出问题", "选择假设", "设计实验", "查看结果"];
const PATHS: [&str; 4] = [
    "问题工作台  /  ＋ 新问题",
    "研究概览  /  ＋ 假设  /  勾选待检验的解释",
    "检验勾选的假设  /  预测矩阵  /  记录预测",
    "实验记录  /  条件与证据  /  决策历史",
];
const TITLES: [&str; 4] = [
    "从一次雨天漏检开始",
    "同一个现象，可以有几种解释？",
    "只改一个条件，先写下预测",
    "找回了多少目标？付出了什么代价？",
];
const EXPLANATIONS: [&str; 2] = [
    "模型给出了位置正确的候选框，但分数低于保留阈值。",
    "模型在候选框生成阶段就漏掉了部分目标。",
];

pub(super) struct Tour {
    step: usize,
    question: String,
    picked: [bool; 2],
    threshold: usize,
    predicted: usize,
    interpretation: Option<usize>,
    revealed: bool,
}
impl Default for Tour {
    fn default() -> Self {
        Self {
            step: 0,
            question: "暴雨样本中，为什么有 38 辆车没被检出？".into(),
            picked: [true, true],
            threshold: 1,
            predicted: 1,
            interpretation: None,
            revealed: false,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Exit {
    Return,
    Start,
}

impl App {
    pub(super) fn show_tour(&mut self, ui: &mut Ui) {
        let Some(tour) = self.tour.as_mut() else {
            return;
        };
        let action = tour.draw(ui, self.project.is_some());
        if let Some(action) = action {
            self.tour = None;
            self.prefs.onboarding_seen = true;
            if let Err(msg) = self.save_prefs() {
                self.error = Some(msg);
            }
            if action == Exit::Start {
                if self.project.is_some() {
                    self.rail_hidden = false;
                    self.studio_mode(studio::Mode::Study);
                } else {
                    self.dispatch(Action::Dialog(DialogKind::NewProject));
                }
            }
            ui.ctx().request_repaint();
        }
    }
}

impl Tour {
    fn ready(&self) -> bool {
        match self.step {
            0 => !self.question.trim().is_empty(),
            1 => self.picked.iter().any(|v| *v),
            _ => true,
        }
    }
    fn advance(&mut self) {
        if self.ready() && self.step < 3 {
            self.step += 1;
            if self.step == 3 {
                self.revealed = true;
                self.interpretation = None;
            }
        }
    }
    fn draw(&mut self, ui: &mut Ui, project: bool) -> Option<Exit> {
        let mut exit = None;
        let p = Palette::from_ui(ui);
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            return Some(Exit::Return);
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg).inner_margin(16))
            .show(ui, |ui| {
                let height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt(("practice", self.step))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.set_max_width(948.);
                            ui.add_space(((height - 680.) * 0.34).clamp(2., 65.));
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                exit = self.content(ui, &p, project);
                            });
                        });
                    });
            });
        exit
    }

    fn content(&mut self, ui: &mut Ui, p: &Palette, project: bool) -> Option<Exit> {
        let mut exit = None;
        ui.spacing_mut().item_spacing.y = 7.;
        ui.horizontal(|ui| {
            ui.label(text("研脉", 22.).strong().color(p.flow));
            ui.label(text("  /  新手引导", 16.).color(p.muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let back = if self.step == 3 {
                    "返回原页面"
                } else {
                    "跳过引导"
                };
                if ui
                    .button(back)
                    .on_hover_text("Esc 退出。可在侧栏重新打开。")
                    .clicked()
                {
                    exit = Some(Exit::Return);
                }
                ui.label(text("独立示例   ·   不写入项目", 13.).color(p.muted));
            });
        });
        ui.add_space(8.);
        self.stepper(ui, p);
        ui.add_space(10.);
        theme::card_frame(p)
            .inner_margin(22)
            .corner_radius(16)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(text(PATHS[self.step], 13.).color(p.flow));
                ui.label(text(TITLES[self.step], 23.).strong().color(p.ink));
                ui.add_space(6.);
                ui.push_id(self.step, |ui| match self.step {
                    0 => self.problem(ui, p),
                    1 => self.hypotheses(ui, p),
                    2 => self.experiment(ui, p),
                    _ => self.results(ui, p),
                });
                ui.add_space(8.);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if self.step > 0 && ui.button("← 上一步").clicked() {
                        self.step -= 1;
                        ui.ctx().request_repaint();
                        return;
                    }
                    if self.step == 0 {
                        ui.weak("约 2 分钟  ·  可随时退出重看");
                    }
                    if !self.ready() {
                        ui.colored_label(
                            p.warn,
                            if self.step == 0 {
                                "请填写问题"
                            } else {
                                "至少选择一个假设"
                            },
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.step == 3 {
                            let finish = if project {
                                "完成并返回项目"
                            } else {
                                "完成并返回空间"
                            };
                            let start = if project {
                                "进入我的问题工作台"
                            } else {
                                "创建我的第一个项目"
                            };
                            if theme::primary_button_sized(ui, finish, vec2(150., 35.)).clicked() {
                                exit = Some(Exit::Return);
                            }
                            if ui.button(start).clicked() {
                                exit = Some(Exit::Start);
                            }
                        } else {
                            let next =
                                ["建立示例问题   →", "设计实验   →", "载入示例结果   →"][self.step];
                            let button = ui.add_enabled_ui(self.ready(), |ui| {
                                theme::primary_button_sized(ui, next, vec2(156., 35.))
                            });
                            if button.inner.clicked() {
                                self.advance();
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                });
            });
        ui.add_space(8.);
        ui.label(text("左栏「新手引导」可随时重新练习。", 13.).color(p.muted));
        exit
    }

    fn stepper(&self, ui: &mut Ui, p: &Palette) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        let width = r.width() / 4.;
        for (i, title) in STEPS.iter().enumerate() {
            let at = pos2(r.left() + width * i as f32 + 17., r.center().y);
            let c = if i == self.step {
                p.flow
            } else if i < self.step {
                p.ok
            } else {
                p.muted
            };
            ui.painter()
                .circle_filled(at, 14., if i <= self.step { c } else { p.track });
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional(14.),
                if i <= self.step { Color32::WHITE } else { c },
            );
            ui.painter().text(
                at + vec2(23., 0.),
                Align2::LEFT_CENTER,
                *title,
                FontId::proportional(15.),
                c,
            );
            if i < 3 && width > 136. {
                ui.painter().line_segment(
                    [at + vec2(100., 0.), at + vec2(width - 29., 0.)],
                    Stroke::new(1.5, if i < self.step { c } else { p.line }),
                );
            }
        }
    }
    fn problem(&mut self, ui: &mut Ui, p: &Palette) {
        ui.label(
            "这是 WeatherOVD 的一组模拟记录。两组各有 100 辆已标注的车，检测器和保留阈值相同。",
        );
        ui.add_space(5.);
        ui.columns(2, |cols| {
            for (i, (name, n, color)) in [("晴天", 89, p.flow), ("暴雨", 62, p.warn)]
                .into_iter()
                .enumerate()
            {
                let u = &mut cols[i];
                Frame::NONE
                    .fill(p.bg)
                    .corner_radius(10)
                    .inner_margin(14)
                    .show(u, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.strong(name);
                            ui.label(text(format!("检出 {n} 个"), 14.).color(color));
                            ui.weak(format!("漏检 {} 个", 100 - n));
                        });
                        let (area, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
                        let w = area.width() / 25.;
                        for dot in 0..100 {
                            let x = area.min.x + (dot % 25) as f32 * w;
                            let y = area.min.y + (dot / 25) as f32 * 13.;
                            ui.painter().rect_filled(
                                Rect::from_min_size(pos2(x, y), vec2((w - 3.).max(1.), 10.)),
                                2,
                                if dot < n { color } else { p.track },
                            );
                        }
                    });
            }
        });
        ui.add_space(6.);
        ui.strong("把观察写成一个问题");
        ui.add(
            egui::TextEdit::singleline(&mut self.question)
                .desired_width(f32::INFINITY)
                .margin(vec2(10., 9.))
                .hint_text("想弄清哪一种失效？"),
        );
        ui.label(text("可以直接用预填的问题。后面的练习会沿用这组雨天数据。", 13.).color(p.muted));
    }
    fn hypotheses(&mut self, ui: &mut Ui, p: &Palette) {
        ui.label(text(format!("Q1   {}", self.question.trim()), 16.).strong());
        ui.label("勾选要放进同一项实验的假设。两种原因可能同时存在。");
        for (i, h) in EXPLANATIONS.iter().enumerate() {
            Frame::NONE
                .fill(if self.picked[i] { p.flow_bg } else { p.bg })
                .corner_radius(10)
                .inner_margin(14)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.checkbox(
                        &mut self.picked[i],
                        text(format!("H{}    {}", i + 1, h), 15.).color(p.ink),
                    );
                    ui.label(
                        text(
                            if i == 0 {
                                "可检验的预测    降低阈值，应该能找回部分已被过滤的目标。"
                            } else {
                                "可检验的预测    缺少候选框的目标，降低阈值仍然找不回来。"
                            },
                            13.,
                        )
                        .color(p.muted),
                    );
                });
        }
        ui.label(
            text(
                format!(
                    "已选择 {} 个假设。还没有证据时，可以同时保留它们。",
                    self.picked.iter().filter(|x| **x).count()
                ),
                13.,
            )
            .color(p.hyp),
        );
    }
    fn experiment(&mut self, ui: &mut Ui, p: &Palette) {
        ui.label("保持同一模型版本、暴雨样本和匹配规则，重新筛选同一批候选框。");
        Frame::NONE
            .fill(p.bg)
            .corner_radius(10)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong("对照组    0.35");
                    ui.label("     →     实验组阈值");
                    for (i, label) in ["0.25", "0.15"].iter().enumerate() {
                        ui.selectable_value(&mut self.threshold, i, *label);
                    }
                });
                for (i, enabled) in self.picked.iter().enumerate() {
                    if *enabled {
                        ui.label(
                            text(format!("H{}    {}", i + 1, EXPLANATIONS[i]), 14.).color(p.hyp),
                        );
                    }
                }
            });
        ui.strong("100 个目标中，你预计会额外检出几个？");
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["0 – 4 个", "5 – 12 个", "13 个或更多"].iter().enumerate() {
                ui.selectable_value(&mut self.predicted, i, *name);
            }
        });
        ui.label(
            text(
                if self.revealed {
                    "你已看过示例结果。这次调整属于事后复盘。"
                } else {
                    "研脉负责整理实验记录。实际模型在外部运行，本练习使用预设的模拟结果。"
                },
                13.,
            )
            .color(p.muted),
        );
    }
    fn results(&mut self, ui: &mut Ui, p: &Palette) {
        let (threshold, hits, fp) = if self.threshold == 0 {
            ("0.25", 71, 13)
        } else {
            ("0.15", 78, 25)
        };
        let gain = hits - 62;
        let matched = match self.predicted {
            0 => gain <= 4,
            1 => (5..=12).contains(&gain),
            _ => gain >= 13,
        };
        ui.columns(2, |cols| {
            for (u, (label, a, b, color)) in cols
                .iter_mut()
                .zip([("正确检出", 62, hits, p.ok), ("误检", 8, fp, p.warn)])
            {
                Frame::NONE
                    .fill(p.bg)
                    .corner_radius(10)
                    .inner_margin(12)
                    .show(u, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            text(format!("{label}    +{} 个", b - a), 16.)
                                .strong()
                                .color(color),
                        );
                        for (name, n, c) in [("0.35", a, p.muted), (threshold, b, color)] {
                            ui.horizontal(|ui| {
                                ui.label(name);
                                let (r, _) = ui.allocate_exact_size(
                                    vec2((ui.available_width() - 48.).max(20.), 9.),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(r, 4, p.track);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        r.min,
                                        vec2(r.width() * n as f32 / 100., r.height()),
                                    ),
                                    4,
                                    c,
                                );
                                ui.strong(n.to_string());
                            });
                        }
                    });
            }
        });
        ui.label(format!(
            "额外检出 {gain} 个，{}你选择的范围。还有 {} 个目标没有检出。",
            if matched { "落在" } else { "没有落在" },
            100 - hits
        ));
        ui.strong("换成你来判断，这组结果说明了什么？");
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                "阈值解释了部分漏检",
                "所有漏检都源于阈值",
                "可以排除候选框问题",
            ]
            .iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.interpretation, Some(i), *label);
            }
        });
        let advice = match self.interpretation {
            Some(0) => {
                "对。阈值能解释一部分漏检。下一步可以检查剩余目标在筛选前有没有匹配的候选框。"
            }
            Some(1) => "降低阈值后仍有漏检，还需要检查剩余样本，才能判断其他原因。",
            Some(_) => "实验只改变了保留阈值。要检验候选框是否缺失，还需要检查筛选前的候选框。",
            None => "选一项查看反馈。回到真实项目后，可以把理由和适用范围写进「决策历史」。",
        };
        ui.label(text(advice, 14.).color(if self.interpretation == Some(0) {
            p.ok
        } else {
            p.muted
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(920., 610.),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_tour(ui),
        )
    }

    fn click(ctx: &egui::Context, app: &mut App, label: &str) {
        frame(ctx, app, vec![]);
        let output = frame(ctx, app, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                let r =
                    egui::Rect::from_min_size(t.pos, t.galley.size()).intersect(shape.clip_rect);
                (t.galley.text().contains(label) && r.is_positive()).then(|| r.center())
            })
            .unwrap_or_else(|| panic!("missing visible button {label}"));
        for pressed in [true, false] {
            frame(
                ctx,
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn interactive_onboarding_returns_without_writing_demo_to_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(
            &ctx,
            Options {
                space: Some(dir.path().join("space")),
                demo: true,
                page: Some(crate::StartPage::Onboarding),
                ..Default::default()
            },
        )
        .unwrap();
        app.pref_dir = Some(dir.path().join("prefs"));
        let before = app.project.as_ref().unwrap().1.questions.clone();
        let original = app.page;
        for label in [
            "建立示例问题",
            "设计实验   →",
            "0.25",
            "载入示例结果",
            "阈值解释了部分漏检",
        ] {
            click(&ctx, &mut app, label);
        }
        let tour = app.tour.as_ref().unwrap();
        assert_eq!(
            (tour.step, tour.threshold, tour.interpretation),
            (3, 0, Some(0))
        );
        click(&ctx, &mut app, "上一步");
        assert!(app.tour.as_ref().unwrap().revealed);
        click(&ctx, &mut app, "载入示例结果");
        click(&ctx, &mut app, "完成并返回项目");
        assert!(app.tour.is_none());
        assert_eq!(app.page, original);
        assert!(
            Preferences::load(app.pref_dir.as_ref().unwrap())
                .unwrap()
                .onboarding_seen
        );
        assert_eq!(
            app.project.as_ref().unwrap().0.load().unwrap().0.questions,
            before
        );
        app.tour = Some(Tour::default());
        click(&ctx, &mut app, "跳过引导");
        assert!(app.tour.is_none());
        assert_eq!(app.project.as_ref().unwrap().1.questions, before);
    }

    #[test]
    fn practice_requires_a_question_and_at_least_one_hypothesis() {
        let mut tour = Tour {
            question: " ".into(),
            ..Default::default()
        };
        tour.advance();
        assert_eq!(tour.step, 0);
        tour.question = "为什么".into();
        tour.advance();
        tour.picked = [false, false];
        tour.advance();
        assert_eq!(tour.step, 1);
    }
}
