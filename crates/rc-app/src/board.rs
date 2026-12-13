use crate::theme::{self, Palette};
use crate::views::badge;
use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Stroke, Ui, Vec2};
use crate::history::{Change, Command, Submit};
use rc_core::{
    new_id, now_ms, Db, Kind, Layer, Link, Pos, ProjectRef, Question, Role, Space, Store,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct BoardState {
    space_id: String,
    projects: Vec<ProjectRef>,
    summaries: BTreeMap<String, ProjectSummary>,
    pan: Vec2,
    drag: Option<(String, Pos)>,
    editor: Option<QuestionEditor>,
    pending_question: Option<QuestionAction>,
}

struct ProjectSummary {
    title: String,
    detail: String,
    questions: Vec<(String, String)>,
}

enum QuestionAction {
    New,
    Edit(String),
}

struct QuestionEditor {
    question: Question,
    targets: BTreeSet<String>,
}

impl QuestionEditor {
    fn blank(db: &Db) -> Self {
        Self::new(
            db,
            Question {
                id: new_id(Kind::Question),
                seq: db.next_seq(Kind::Question),
                kind: rc_core::QuestionKind::Exploratory,
                title: String::new(),
                parent_id: None,
                body: Vec::new(),
                closed: false,
                created_at: now_ms(),
            },
        )
    }

    fn new(db: &Db, question: Question) -> Self {
        let targets = db
            .links
            .targets(&question.id, Role::Refines)
            .cloned()
            .collect();
        Self { question, targets }
    }

    fn command(&self, db: &Db) -> Result<Command, String> {
        let mut links = db.links.clone();
        let id = &self.question.id;
        let previous: Vec<_> = links.targets(id, Role::Refines).cloned().collect();
        for target in previous {
            if !self.targets.contains(&target) {
                links.remove(id, Role::Refines, &target);
            }
        }
        for target in &self.targets {
            links
                .insert_checked(Link::new(id, Role::Refines, target), Layer::Space)
                .map_err(|e| e.to_string())?;
        }
        let mut changes = vec![Change::put(db, self.question.clone())];
        if links != db.links {
            changes.push(Change::Links {
                before: db.links.clone(),
                after: links,
            });
        }
        Ok(Command::new(db, "保存跨项目问题", changes))
    }
}

struct BoardNode {
    id: String,
    title: String,
    detail: String,
    question: bool,
    pos: Pos,
}

impl BoardState {
    pub fn editor_open(&self) -> bool {
        self.editor.is_some()
    }

    pub fn after_replay(&mut self) {
        self.summaries.clear();
        self.drag = None;
        self.editor = None;
        self.pending_question = None;
    }

    pub fn focus_question(&mut self, id: &str) {
        self.pending_question = Some(QuestionAction::Edit(id.to_owned()));
    }

    pub fn start_question(&mut self) {
        self.pending_question = Some(QuestionAction::New);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        submit: &mut Submit,
    ) -> Result<Option<String>, String> {
        let space = db.space.as_ref().ok_or("请先打开空间")?;
        if self.space_id != space.id {
            self.pan = Vec2::ZERO;
            self.drag = None;
            self.editor = None;
            self.summaries.clear();
            self.space_id = space.id.clone();
        }
        if self.projects != space.projects || self.summaries.len() != space.projects.len() {
            self.refresh(store, space);
        }
        if let Some(action) = self.pending_question.take() {
            self.editor = match action {
                QuestionAction::New => Some(QuestionEditor::blank(db)),
                QuestionAction::Edit(id) => db
                    .questions
                    .get(&id)
                    .map(|q| QuestionEditor::new(db, q.clone())),
            };
        }
        let bar_p = Palette::from_ui(ui);
        theme::toolbar_card(&bar_p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    &format!("{} 个项目", space.projects.len()),
                    bar_p.flow,
                    bar_p.flow_bg,
                );
                badge(
                    ui,
                    &format!("{} 个跨项目问题", db.questions.len()),
                    bar_p.muted,
                    bar_p.bg,
                );
                ui.separator();
                if theme::primary_button(ui, "＋ 跨项目问题").clicked() {
                    self.editor = Some(QuestionEditor::blank(db));
                }
                if ui
                    .button("刷新")
                    .on_hover_text("重新读取空间内的项目")
                    .clicked()
                {
                    self.refresh(store, space);
                }
                if ui.button("回到原点").clicked() {
                    self.pan = Vec2::ZERO;
                }
            });
        });
        ui.add_space(8.0);
        let mut nodes = Vec::new();
        for (index, project) in space.projects.iter().enumerate() {
            let Some(summary) = self.summaries.get(&project.id) else {
                continue;
            };
            let pos = space
                .board_layout
                .get(&project.id)
                .copied()
                .unwrap_or_else(|| grid(index, 24.0));
            nodes.push(BoardNode {
                id: project.id.clone(),
                title: summary.title.clone(),
                detail: summary.detail.clone(),
                question: false,
                pos,
            });
        }
        let y = 52.0 + 128.0 * space.projects.len().div_ceil(3) as f32;
        for (index, q) in db.questions.values().enumerate() {
            let count = db.links.targets(&q.id, Role::Refines).count();
            let pos = space
                .board_layout
                .get(&q.id)
                .copied()
                .unwrap_or_else(|| grid(index, y));
            nodes.push(BoardNode {
                id: q.id.clone(),
                title: q.title.clone(),
                detail: format!("Q{}  ·  {} 个项目问题", q.seq, count),
                question: true,
                pos,
            });
        }
        let (surface, background) =
            ui.allocate_exact_size(ui.available_size().max(vec2(1.0, 1.0)), Sense::drag());
        if background.dragged() {
            self.pan += background.drag_delta();
        }
        if ui.rect_contains_pointer(surface) {
            self.pan += ui.input(|i| i.smooth_scroll_delta);
        }
        let origin = surface.min + self.pan;
        let paint = ui.painter_at(surface);
        let colors = Palette::from_ui(ui);
        paint.rect_filled(surface, theme::CARD_RADIUS, colors.panel);
        paint.rect_stroke(
            surface,
            theme::CARD_RADIUS,
            Stroke::new(1.0, colors.line),
            egui::StrokeKind::Inside,
        );
        let dot = colors.dot;
        let mut y = surface.top() + self.pan.y.rem_euclid(20.0);
        while y < surface.bottom() {
            let mut x = surface.left() + self.pan.x.rem_euclid(20.0);
            while x < surface.right() {
                paint.circle_filled(pos2(x, y), 0.85, dot);
                x += 20.0;
            }
            y += 20.0;
        }
        if nodes.is_empty() {
            paint.text(
                surface.center(),
                Align2::CENTER_CENTER,
                "从侧栏添加项目，或在这里创建跨项目问题",
                FontId::proportional(theme::BODY),
                colors.muted,
            );
        }
        let mut rects = BTreeMap::new();
        let mut open_project = None;
        let mut final_position = None;
        for node in &nodes {
            let mut pos = self
                .drag
                .as_ref()
                .filter(|(id, _)| id == &node.id)
                .map(|(_, p)| *p)
                .unwrap_or(node.pos);
            let bounds = |p: Pos| Rect::from_min_size(origin + vec2(p.x, p.y), vec2(218.0, 104.0));
            let response = ui
                .interact(
                    bounds(pos).intersect(surface),
                    ui.scope_id().with(("board-node", &node.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(format!("{}\n{}", node.title, if node.question {
                    "点击编辑问题 · 拖动调整位置"
                } else {
                    "点击打开项目 · 拖动调整位置"
                }));
            if response.dragged() {
                let delta = response.drag_delta();
                pos = Pos::new(pos.x + delta.x, pos.y + delta.y);
                self.drag = Some((node.id.clone(), pos));
            }
            if response.drag_stopped() {
                final_position = self.drag.take();
            }
            if response.clicked() {
                if node.question {
                    if let Some(q) = db.questions.get(&node.id) {
                        self.editor = Some(QuestionEditor::new(db, q.clone()));
                    }
                } else {
                    open_project = Some(node.id.clone());
                }
            }
            rects.insert(node.id.clone(), (bounds(pos), response.hovered()));
        }
        let mut relationships = BTreeSet::new();
        for link in db.links.iter() {
            let from = board_endpoint(&link.from);
            let to = board_endpoint(&link.to);
            if from != to {
                relationships.insert((from, to, link.role));
            }
        }
        for (from, to, role) in relationships {
            if let (Some((a, _)), Some((b, _))) = (rects.get(from), rects.get(to)) {
                paint.extend(egui::Shape::dashed_line(
                    &[a.center(), b.center()],
                    Stroke::new(1.0, colors.subtle),
                    5.0,
                    5.0,
                ));
                let mid = a.center().lerp(b.center(), 0.5);
                let title_rect = Rect::from_center_size(mid, vec2(50.0, 19.0));
                paint.rect_filled(title_rect, theme::CARD_RADIUS, colors.panel);
                paint.text(
                    mid,
                    Align2::CENTER_CENTER,
                    role.label(),
                    FontId::proportional(theme::CAPTION),
                    colors.ink,
                );
            }
        }
        for node in nodes {
            let Some(&(rect, hovered)) = rects.get(&node.id) else {
                continue;
            };
            if !surface.intersects(rect) {
                continue;
            }
            let ink = colors.ink;
            let accent = if node.question {
                colors.focus(&paint, rect, theme::Focus::Status).hyp
            } else {
                colors.muted
            };
            let card_colors = if hovered {
                colors.focus(&paint, rect, theme::Focus::Interaction)
            } else {
                colors
            };
            theme::card(&paint, rect, 1.0, hovered, &card_colors);
            let top = rect.left_top() + vec2(13.0, 10.0);
            let clip = paint.with_clip_rect(surface.intersect(rect.shrink(7.0)));
            clip.text(
                top,
                Align2::LEFT_TOP,
                if node.question {
                    "跨项目问题"
                } else {
                    "项目"
                },
                FontId::proportional(theme::CAPTION),
                accent,
            );
            let mut title = egui::text::LayoutJob::simple(
                node.title.clone(),
                FontId::proportional(theme::TITLE),
                ink,
                rect.width() - 26.0,
            );
            title.wrap.max_rows = 2;
            clip.galley(top + vec2(0.0, 19.0), paint.layout_job(title), ink);
            clip.text(
                top + vec2(0.0, 64.0),
                Align2::LEFT_TOP,
                &node.detail,
                FontId::proportional(theme::CAPTION),
                colors.muted,
            );
        }
        if let Some((id, pos)) = final_position {
            let mut after = space.clone();
            after.board_layout.insert(id, pos);
            let change = Change::Space {
                before: space.clone(),
                after,
            };
            submit(db, Command::new(db, "移动总画布节点", vec![change]))?;
        }
        self.edit_dialog(ui, submit, db)?;
        Ok(open_project)
    }

    fn refresh(&mut self, store: &Store, space: &Space) {
        self.projects = space.projects.clone();
        self.summaries.clear();
        for project in &space.projects {
            let path = store.root().join(&project.path);
            let summary = match Store::new(&path).load() {
                Ok((db, _)) if db.project.as_ref().is_some_and(|p| p.id == project.id) => {
                    let title = db.project.as_ref().unwrap().name.clone();
                    let models = db.baselines.keys()
                        .filter(|id| !crate::views::evaluation_tools::is_tool_model(&db, id))
                        .count();
                    let detail = format!(
                        "{} 个模型  ·  {} 项实验  ·  {} 个问题",
                        models, db.experiments.len(), db.questions.len()
                    );
                    let questions = db
                        .questions
                        .values()
                        .map(|q| {
                            (
                                format!("{}/{}", project.id, q.id),
                                format!("Q{}  {}", q.seq, q.title),
                            )
                        })
                        .collect();
                    ProjectSummary {
                        title,
                        detail,
                        questions,
                    }
                }
                _ => ProjectSummary {
                    title: path
                        .file_name()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|| project.id.clone()),
                    detail: "项目路径不可用或标识不匹配".into(),
                    questions: Vec::new(),
                },
            };
            self.summaries.insert(project.id.clone(), summary);
        }
    }

    fn edit_dialog(&mut self, ui: &mut Ui, submit: &mut Submit, db: &mut Db) -> Result<(), String> {
        let Some(editor) = &mut self.editor else {
            return Ok(());
        };
        let mut open = true;
        let mut choice = None;
        theme::editor_window(ui.ctx(), "跨项目问题", 460.)
            .id(egui::Id::unique("board-question-editor"))
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                theme::dialog_fields(ui);
                ui.strong("问题");
                ui.add(
                    egui::TextEdit::multiline(&mut editor.question.title)
                        .hint_text("写下多个项目都需要回答的问题")
                        .margin(egui::Margin::symmetric(10, 8))
                        .layouter(&mut crate::theme::body_layout)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
                ui.separator();
                ui.strong(format!("关联项目问题 · 已选 {}", editor.targets.len()));
                ui.weak("可从不同项目中勾选相关问题，也可以稍后关联。");
                egui::ScrollArea::vertical()
                    .max_height(theme::dialog_height(ui.ctx(), 336.).min(236.))
                    .show(ui, |ui| {
                        let mut any = false;
                        for summary in self.summaries.values().filter(|s| !s.questions.is_empty()) {
                            any = true;
                            ui.small(&summary.title);
                            for (id, label) in &summary.questions {
                                let mut checked = editor.targets.contains(id);
                                if ui.checkbox(&mut checked, label).changed() {
                                    if checked {
                                        editor.targets.insert(id.clone());
                                    } else {
                                        editor.targets.remove(id);
                                    }
                                }
                            }
                        }
                        if !any {
                            ui.weak("当前空间的项目中还没有可关联的问题。");
                        }
                    });
                choice = theme::dialog_actions(
                    ui,
                    "保存",
                    !editor.question.title.trim().is_empty(),
                    false,
                );
            });
        if choice == Some(true) {
            submit(db, editor.command(db)?)?;
        }
        if !open || choice.is_some() {
            self.editor = None;
        }
        Ok(())
    }
}

fn board_endpoint(id: &str) -> &str {
    id.split_once('/').map(|(owner, _)| owner).unwrap_or(id)
}
fn grid(index: usize, y: f32) -> Pos {
    Pos::new(
        24.0 + (index % 3) as f32 * 250.0,
        y + (index / 3) as f32 * 130.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_persists_board_position_and_click_opens_the_project() {
        use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

        let root = std::env::temp_dir().join(new_id(Kind::Space));
        let (store, mut db) = Store::init_space(&root, "空间").unwrap();
        let (_, project_db) = Store::init_project(root.join("example"), "示例").unwrap();
        let project_id = project_db.project.unwrap().id;
        let space = db.space.as_mut().unwrap();
        space.projects.push(ProjectRef {
            id: project_id.clone(),
            path: "example".into(),
        });
        store.save_space(space).unwrap();
        let ctx = Context::default();
        let mut board = BoardState::default();
        let mut history = crate::history::History::default();
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 650.0))),
                events,
                ..Default::default()
            };
            let mut result = None;
            let mut output = ctx.run_ui(input, |ui| {
                result = board
                    .show(ui, &store, &mut db, &mut |db, c| {
                        history.submit(&store, db, c)
                    })
                    .unwrap();
            });
            output.textures_delta.clear();
            result
        };
        frame(vec![]);
        let start = pos2(110.0, 100.0);
        let end = start + vec2(76.0, 43.0);
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        frame(vec![Event::PointerMoved(start), pointer(start, true)]);
        frame(vec![Event::PointerMoved(end)]);
        assert_eq!(frame(vec![pointer(end, false)]), None);
        let (read, _) = store.load().unwrap();
        assert_eq!(
            read.space.unwrap().board_layout[&project_id],
            Pos::new(100., 67.)
        );
        frame(vec![pointer(end, true)]);
        assert_eq!(frame(vec![pointer(end, false)]).as_ref(), Some(&project_id));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn board_question_keeps_only_chosen_project_links_after_reopen() {
        let root = std::env::temp_dir().join(new_id(Kind::Space));
        let (store, mut db) = Store::init_space(&root, "空间").unwrap();
        let space_question = Question {
            id: new_id(Kind::Question),
            seq: 1,
            parent_id: None,
            kind: rc_core::QuestionKind::Exploratory,
            title: "跨项目边界".into(),
            body: vec![],
            closed: false,
            created_at: now_ms(),
        };
        let id = space_question.id.clone();
        let mut editor = QuestionEditor::new(&db, space_question);
        let mut history = crate::history::History::default();
        editor.targets.insert("proj_a/q_a".into());
        editor.targets.insert("proj_b/q_b".into());
        let c = editor.command(&db).unwrap();
        history.submit(&store, &mut db, c).unwrap();
        editor.targets.remove("proj_a/q_a");
        let c = editor.command(&db).unwrap();
        history.submit(&store, &mut db, c).unwrap();
        let (reopened, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(reopened.questions[&id].title, "跨项目边界");
        let targets: Vec<_> = reopened.links.targets(&id, Role::Refines).collect();
        assert_eq!(targets, vec!["proj_b/q_b"]);
        assert_eq!(board_endpoint(targets[0]), "proj_b");
        history.step(false, &store, &mut db).unwrap();
        let restored = store.load().unwrap().0;
        assert_eq!(restored.links, db.links);
        assert_eq!(restored.links.targets(&id, Role::Refines).count(), 2);
        history.step(false, &store, &mut db).unwrap();
        let restored = store.load().unwrap().0;
        assert!(!restored.questions.contains_key(&id));
        assert_eq!(restored.links.targets(&id, Role::Refines).count(), 0);
        std::fs::remove_dir_all(root).unwrap();
    }
}
