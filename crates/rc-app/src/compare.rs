use crate::{canvas::CanvasState, theme};
use crate::history::{Change, Command, Submit};
use egui::{Color32, Pos2, Rect, RichText, Stroke, Ui};
use rc_core::derive::{experiment_status, gap_questions, hypothesis_status};
use rc_core::{new_id, Block, BlockKind, Db, Gap, Kind, ModelKind, Question, Role, Store};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct CompareState {
    pub domain: CanvasState,
    pub ideal: CanvasState,
    project: String,
    pinned: Option<String>,
    scroll_to: Option<DocumentTarget>,
    editor: Option<Editor>,
}

enum DocumentTarget {
    Gap(String),
    Paragraph(String),
}

enum Editor {
    Paragraph { block: Block, anchor_after: bool },
    Anchors(Gap),
}

impl CompareState {
    pub fn editor_open(&self) -> bool {
        self.editor.is_some()
    }

    pub fn after_replay(&mut self, db: &Db) {
        self.pinned = self.pinned.take().filter(|id| db.gaps.contains_key(id));
        self.scroll_to = None;
        self.editor = None;
        self.domain.after_replay(db);
        self.ideal.after_replay(db);
    }

    pub fn start_gap(&mut self, _store: &Store, db: &mut Db) -> Result<(), String> {
        let project = db.project.as_ref().ok_or("请先打开项目")?;
        if self.project != project.id {
            *self = Self {
                project: project.id.clone(),
                ..Default::default()
            };
        }
        self.new_paragraph(true);
        Ok(())
    }

    fn new_paragraph(&mut self, anchor_after: bool) {
        self.editor = Some(Editor::Paragraph {
            block: Block {
                id: format!("blk_{}", new_id(Kind::Gap).trim_start_matches("gap_")),
                kind: BlockKind::Paragraph,
                text: String::new(),
            },
            anchor_after,
        });
    }

    pub fn focus_paragraph(&mut self, db: &Db, id: &str) {
        if let Some(project) = &db.project {
            self.project = project.id.clone();
        }
        self.pinned = None;
        self.scroll_to = Some(DocumentTarget::Paragraph(id.to_owned()));
    }

    pub fn focus_gap(&mut self, db: &Db, id: &str) {
        if let Some(project) = &db.project {
            self.project = project.id.clone();
        }
        if let Some(gap) = db.gaps.get(id) {
            if let Some(id) = gap.domain_cards.first() {
                self.domain.reveal(db, id);
            }
            if let Some(id) = gap.ideal_cards.first() {
                self.ideal.reveal(db, id);
            }
            self.pinned = Some(id.to_owned());
            self.scroll_to = Some(DocumentTarget::Gap(id.to_owned()));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, submit: &mut Submit, db: &mut Db) -> Result<(), String> {
        let project = db.project.as_ref().ok_or("请先打开项目")?;
        if self.project != project.id {
            *self = Self {
                project: project.id.clone(),
                ..Default::default()
            };
        }

        ui.columns(3, |panes| -> Result<(), String> {
            for pane in panes.iter_mut() {
                pane.set_clip_rect(pane.clip_rect().intersect(pane.max_rect()));
            }
            let mut hovered = None;
            let mut positions = Vec::new();
            self.document(&mut panes[1], db, &mut hovered, &mut positions);
            let current = hovered.as_ref().or(self.pinned.as_ref());
            let gap = current.and_then(|id| db.gaps.get(id)).cloned();
            let empty = Vec::new();
            for (side, kind, title, canvas, hilites) in [
                (
                    0,
                    ModelKind::Domain,
                    "领域模型",
                    &mut self.domain,
                    gap.as_ref().map(|g| &g.domain_cards),
                ),
                (
                    2,
                    ModelKind::Ideal,
                    "理想模型",
                    &mut self.ideal,
                    gap.as_ref().map(|g| &g.ideal_cards),
                ),
            ] {
                let pane = &mut panes[side];
                pane.label(theme::text(title, theme::TITLE).strong());
                pane.add_space(6.0);
                canvas.show(pane, submit, db, kind, hilites.unwrap_or(&empty), true, None)?;
            }

            if let Some(gap) = gap {
                if let Some((_, chip)) = positions.iter().find(|(id, _)| id == &gap.id) {
                    let painter = panes[1]
                        .ctx()
                        .layer_painter(panes[1].layer_id())
                        .with_clip_rect(panes[0].clip_rect().union(panes[2].clip_rect()));
                    for (ids, canvas, left) in [
                        (&gap.domain_cards, &self.domain, true),
                        (&gap.ideal_cards, &self.ideal, false),
                    ] {
                        for id in ids {
                            if let Some(target) = canvas.card_rects.get(id) {
                                let (a, b) = if left {
                                    (target.right_center(), chip.left_center())
                                } else {
                                    (chip.right_center(), target.left_center())
                                };
                                let mid = (a.x + b.x) * 0.5;
                                let color = theme::Palette::from_ui(&panes[1])
                                    .focus(
                                        &painter,
                                        Rect::from_two_pos(a, b),
                                        theme::Focus::Connection,
                                    )
                                    .flow
                                    .gamma_multiply(0.6);
                                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                                    [a, Pos2::new(mid, a.y), Pos2::new(mid, b.y), b],
                                    false,
                                    Color32::TRANSPARENT,
                                    Stroke::new(1.3, color),
                                ));
                            }
                        }
                    }
                }
            }
            Ok(())
        })?;
        self.edit_dialog(ui, submit, db)
    }

    fn document(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        hovered: &mut Option<String>,
        positions: &mut Vec<(String, Rect)>,
    ) {
        ui.horizontal(|ui| {
            ui.label(theme::text("差距观察", theme::TITLE).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("＋ 段落").clicked() {
                    self.new_paragraph(false);
                }
            });
        });
        ui.add_space(6.0);
        let width = ui.available_width();
        let bg = ui.visuals().panel_fill;
        egui::Frame::new()
            .fill(bg)
            .corner_radius(theme::CARD_RADIUS)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width((width - 24.0).max(30.0));
                egui::ScrollArea::vertical()
                    .id_salt("gap_doc")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if db.gap_doc.body.is_empty() {
                            ui.weak("添加段落，记录领域模型与理想模型之间的差距。");
                        }
                        for (index, block) in db.gap_doc.body.iter().enumerate() {
                            ui.push_id(&block.id, |ui| {
                                let gaps: Vec<_> = db
                                    .gaps
                                    .values()
                                    .filter(|gap| gap.block_id == block.id)
                                    .collect();
                                let header = ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{:02}", index + 1))
                                            .monospace()
                                            .small()
                                            .weak(),
                                    );
                                    if ui.small_button("编辑").clicked() {
                                        self.editor = Some(Editor::Paragraph {
                                            block: block.clone(),
                                            anchor_after: false,
                                        });
                                    }
                                    if gaps.is_empty() && ui.small_button("关联卡片").clicked()
                                    {
                                        self.editor = Some(Editor::Anchors(Gap {
                                            id: new_id(Kind::Gap),
                                            block_id: block.id.clone(),
                                            title: String::new(),
                                            domain_cards: self.domain.selected.clone(),
                                            ideal_cards: self.ideal.selected.clone(),
                                            domain_pins: Vec::new(),
                                        }));
                                    }
                                });
                                if matches!(&self.scroll_to, Some(DocumentTarget::Paragraph(id)) if id == &block.id) {
                                    header.response.scroll_to_me(Some(egui::Align::TOP));
                                    self.scroll_to = None;
                                }
                                ui.add_space(5.0);
                                let text = theme::text(&block.text, theme::BODY);
                                if block.kind == BlockKind::Code {
                                    ui.collapsing(format!("查看代码（{} 行）", block.text.lines().count()), |ui| {
                                        egui::ScrollArea::both()
                                            .id_salt("observation_code")
                                            .max_height(220.)
                                            .show(ui, |ui| {
                                                ui.add(egui::Label::new(text.monospace()).extend().selectable(true));
                                            });
                                    });
                                } else if block.kind == BlockKind::Paragraph
                                    && crate::math::contains_math(&block.text)
                                {
                                    crate::math::show_rich_math_text(ui, &block.text, theme::BODY);
                                } else {
                                    ui.label(match block.kind {
                                        BlockKind::Heading => {
                                            theme::text(&block.text, theme::TITLE).strong()
                                        }
                                        BlockKind::Quote => text.italics(),
                                        _ => text,
                                    });
                                }
                                for gap in gaps {
                                    let caption = anchor_label(db, gap);
                                    if !gap.title.is_empty() && gap.title != caption {
                                        ui.small(&gap.title);
                                    }
                                    let pinned = self.pinned.as_deref() == Some(&gap.id);
                                    let mut button = egui::Button::new(
                                        RichText::new(caption)
                                            .color(theme::Palette::from_ui(ui).ink),
                                    )
                                    .selected(pinned)
                                    .wrap();
                                    if pinned {
                                        // 对照卡片保留焦点时，观察段落仍显示轮廓。
                                        let quiet = theme::Palette::from_ui(ui).quiet();
                                        button = button
                                            .fill(quiet.flow_bg)
                                            .stroke(Stroke::new(1.0, quiet.flow));
                                    }
                                    let response = ui.add(button);
                                    if matches!(&self.scroll_to, Some(DocumentTarget::Gap(id)) if id == &gap.id) {
                                        response.scroll_to_me(Some(egui::Align::Center));
                                        self.scroll_to = None;
                                    }
                                    if response.hovered() {
                                        *hovered = Some(gap.id.clone());
                                    }
                                    if response.clicked() {
                                        if self.pinned.as_deref() == Some(&gap.id) {
                                            self.pinned = None;
                                        } else {
                                            self.focus_gap(db, &gap.id);
                                        }
                                    }
                                    if ui.is_rect_visible(response.rect) {
                                        positions.push((gap.id.clone(), response.rect));
                                    }
                                    let questions = gap_questions(db, gap);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!("关联问题 {}", questions.len()))
                                                .small()
                                                .weak(),
                                        );
                                        if ui.small_button("修改锚点").clicked() {
                                            self.editor = Some(Editor::Anchors(gap.clone()));
                                        }
                                    });
                                    derived_items(ui, db, &questions);
                                }
                                ui.add_space(7.0);
                                if index + 1 < db.gap_doc.body.len() {
                                    ui.separator();
                                }
                            });
                        }
                    });
            });
    }

    fn edit_dialog(&mut self, ui: &mut Ui, submit: &mut Submit, db: &mut Db) -> Result<(), String> {
        let Some(editor) = self.editor.as_mut() else {
            return Ok(());
        };
        let mut open = true;
        let mut choice = None;
        let title = match editor {
            Editor::Paragraph { .. } => "编辑观察段落",
            Editor::Anchors(_) => "关联模型卡片",
        };
        theme::editor_window(ui.ctx(), title, 490.)
            .id(egui::Id::unique(("observation_editor", title)))
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                theme::dialog_fields(ui);
                let valid = match editor {
                    Editor::Paragraph {
                        block,
                        anchor_after,
                    } => {
                        ui.weak(if *anchor_after {
                            "保存这段观察后可选择相关卡片。"
                        } else {
                            "先记录观察，之后可以再关联卡片。"
                        });
                        ui.add(
                            egui::TextEdit::multiline(&mut block.text)
                                .margin(egui::Margin::symmetric(10, 8))
                                .layouter(&mut crate::theme::body_layout)
                                .hint_text("描述当前做法、理想目标及两者的差距")
                                .desired_width(f32::INFINITY)
                                .desired_rows(5),
                        );
                        !block.text.trim().is_empty()
                    }
                    Editor::Anchors(gap) => {
                        ui.strong("锚点标题（选填）");
                        ui.add(
                            egui::TextEdit::singleline(&mut gap.title)
                                .margin(egui::Margin::symmetric(10, 8))
                                .hint_text("留空时使用所选卡片名称")
                                .desired_width(f32::INFINITY),
                        );
                        ui.separator();
                        ui.weak("至少选择一张相关卡片，可以只选其中一侧。");
                        egui::ScrollArea::vertical()
                            .max_height(theme::dialog_height(ui.ctx(), 302.).min(270.))
                            .show(ui, |ui| {
                                ui.columns(2, |cols| {
                                    for (column, kind, heading, chosen) in [
                                        (0, ModelKind::Domain, "领域模型", &mut gap.domain_cards),
                                        (1, ModelKind::Ideal, "理想模型", &mut gap.ideal_cards),
                                    ] {
                                        let col = &mut cols[column];
                                        col.strong(format!("{heading} · 已选 {}", chosen.len()));
                                        if let Some(model) = db.model_of_kind(kind) {
                                            let mut cards: Vec<_> = db
                                                .cards
                                                .values()
                                                .filter(|c| {
                                                    c.model_id == model.id
                                                        && c.id != model.root_card_id
                                                })
                                                .collect();
                                            cards.sort_by(|a, b| {
                                                a.title.cmp(&b.title).then(a.id.cmp(&b.id))
                                            });
                                            if cards.is_empty() {
                                                col.weak("暂无可关联的卡片");
                                            }
                                            for card in cards {
                                                let mut checked = chosen.contains(&card.id);
                                                if col
                                                    .checkbox(&mut checked, &card.title)
                                                    .on_hover_text(&card.id)
                                                    .changed()
                                                {
                                                    if checked {
                                                        chosen.push(card.id.clone());
                                                    } else {
                                                        chosen.retain(|id| id != &card.id);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                });
                            });
                        !gap.domain_cards.is_empty() || !gap.ideal_cards.is_empty()
                    }
                };
                choice = theme::dialog_actions(ui, "保存", valid, false);
            });
        if choice == Some(true) {
            match editor {
                Editor::Paragraph {
                    block,
                    anchor_after,
                } => {
                    submit(db, paragraph_command(db, block))?;
                    if *anchor_after {
                        let anchor = Gap {
                            id: new_id(Kind::Gap),
                            block_id: block.id.clone(),
                            title: String::new(),
                            domain_cards: self.domain.selected.clone(),
                            ideal_cards: self.ideal.selected.clone(),
                            domain_pins: Vec::new(),
                        };
                        self.editor = Some(Editor::Anchors(anchor));
                        return Ok(());
                    }
                }
                Editor::Anchors(gap) => {
                    if gap.title.trim().is_empty() {
                        gap.title = anchor_label(db, gap);
                    }
                    let command =
                        Command::new(db, "保存差距锚点", vec![Change::put(db, gap.clone())]);
                    submit(db, command)?;
                    let id = gap.id.clone();
                    self.focus_gap(db, &id);
                }
            }
        }
        if !open || choice.is_some() {
            self.editor = None;
        }
        Ok(())
    }
}

fn paragraph_command(db: &Db, block: &Block) -> Command {
    let mut document = db.gap_doc.clone();
    if let Some(existing) = document.body.iter_mut().find(|b| b.id == block.id) {
        *existing = block.clone();
    } else {
        document.body.push(block.clone());
    }
    Command::new(
        db,
        "保存观察段落",
        vec![Change::GapDoc {
            before: db.gap_doc.clone(),
            after: document,
        }],
    )
}

fn anchor_label(db: &Db, gap: &Gap) -> String {
    let names = |ids: &[String]| -> String {
        ids.iter()
            .map(|id| db.cards.get(id).map(|c| c.title.as_str()).unwrap_or(id))
            .collect::<Vec<_>>()
            .join("、")
    };
    let domain = names(&gap.domain_cards);
    let ideal = names(&gap.ideal_cards);
    match (domain.is_empty(), ideal.is_empty()) {
        (false, false) => format!("{domain} ↔ {ideal}"),
        (false, true) => domain,
        (true, false) => ideal,
        (true, true) => gap.title.clone(),
    }
}

fn derived_items(ui: &mut Ui, db: &Db, questions: &[&Question]) {
    let mut seen = BTreeSet::new();
    for q in questions {
        let state = if q.closed { "已关闭" } else { "开放" };
        ui.label(format!("Q{}  {} · {state}", q.seq, q.title));
        for hid in db.links.sources(&q.id, Role::Addresses) {
            let Some(h) = db.hypotheses.get(hid) else {
                continue;
            };
            if !seen.insert(hid) {
                continue;
            }
            let status = hypothesis_status(db, hid);
            ui.horizontal_wrapped(|ui| {
                if matches!(status, rc_core::derive::HypothesisStatus::Contested(_)) {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    theme::contested_dot(
                        ui.painter(),
                        rect.center(),
                        5.0,
                        &theme::Palette::from_ui(ui).focus(
                            ui.painter(),
                            rect,
                            theme::Focus::Status,
                        ),
                    );
                }
                ui.label(theme::text(
                    format!("H{}  {} · {}", h.seq, h.statement, status.label()),
                    theme::BODY,
                ));
            });
            for eid in db.links.sources(hid, Role::Tests) {
                if let Some(e) = db.experiments.get(eid) {
                    if seen.insert(eid) {
                        ui.label(format!(
                            "E{}  {} · {}",
                            e.seq,
                            e.title,
                            experiment_status(db, eid).label()
                        ));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_panes_share_three_accents_with_multiple_statuses_on_each_side() {
        use egui::{Context, RawInput, Shape};
        use rc_core::Sourced;
        let root = std::env::temp_dir().join(new_id(Kind::Space));
        let (space, _) = Store::init_space(&root, "测试空间").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        for card in db.cards.values_mut() {
            card.fields.insert("复核".into(), Sourced::unverified(1));
        }
        let gap = db.gaps.values().next().unwrap().id.clone();
        let mut state = CompareState::default();
        state.focus_gap(&db, &gap);
        let mut history = crate::history::History::default();
        let ctx = Context::default();
        for dark in [false, true] {
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let colors = theme::Palette::new(dark);
            let quiet = colors.quiet();
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200., 800.))),
                    ..Default::default()
                },
                |ui| {
                    state
                        .show(ui, &mut |db, cmd| history.submit(&store, db, cmd), &mut db)
                        .unwrap();
                },
            );
            output.textures_delta.clear();
            let mut focused_status = 0;
            let mut muted_stripes = [0, 0]; // domain and ideal
            let mut card_outlines = [0, 0]; // full saturation and muted
            let mut anchor_lines = [0, 0];
            let mut muted_flow_arrows = 0;
            for painted in output.shapes {
                match painted.shape {
                    Shape::LineSegment { stroke, .. } if stroke.color == colors.warn => {
                        focused_status += 1
                    }
                    Shape::LineSegment { points, stroke } if stroke.color == quiet.warn => {
                        muted_stripes[usize::from(points[0].x > 600.)] += 1
                    }
                    Shape::LineSegment { stroke, .. } if stroke == Stroke::new(1.5, quiet.flow) => {
                        muted_flow_arrows += 1
                    }
                    Shape::Rect(r) if r.fill == colors.panel && r.stroke.color == colors.flow => {
                        card_outlines[0] += 1
                    }
                    Shape::Rect(r) if r.fill == colors.panel && r.stroke.color == quiet.flow => {
                        card_outlines[1] += 1
                    }
                    Shape::CubicBezier(b)
                        if b.stroke
                            == egui::epaint::PathStroke::new(
                                1.3,
                                colors.flow.gamma_multiply(0.6),
                            ) =>
                    {
                        anchor_lines[0] += 1
                    }
                    Shape::CubicBezier(b)
                        if b.stroke
                            == egui::epaint::PathStroke::new(
                                1.3,
                                quiet.flow.gamma_multiply(0.6),
                            ) =>
                    {
                        anchor_lines[1] += 1
                    }
                    _ => {}
                }
            }
            assert_eq!(focused_status, 1);
            assert!(
                muted_stripes[0] >= 2 && muted_stripes[1] >= 3,
                "{muted_stripes:?}"
            );
            assert_eq!(card_outlines, [1, 1]);
            assert_eq!(anchor_lines, [1, 1]);
            assert!(muted_flow_arrows >= 8);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pointing_at_a_gap_draws_both_connections_and_clicking_keeps_them_visible() {
        use egui::{Context, Event, Modifiers, PointerButton, RawInput, Shape};
        let root = std::env::temp_dir().join(new_id(Kind::Space));
        let (space, _) = Store::init_space(&root, "测试空间").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let gap = db.gaps.values().next().expect("demo gap");
        let caption = anchor_label(&db, gap);
        let mut state = CompareState::default();
        let ctx = Context::default();
        let mut frame = |events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000., 650.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                state
                    .show(
                        ui,
                        &mut |db, c| crate::history::History::default().submit(&store, db, c),
                        &mut db,
                    )
                    .unwrap();
            });
            output.textures_delta.clear();
            let mut chip = None;
            let mut curves = 0;
            for shape in output.shapes {
                match shape.shape {
                    Shape::Text(text) if text.galley.text() == caption => {
                        chip = Some(text.visual_bounding_rect().center());
                    }
                    Shape::CubicBezier(_) => curves += 1,
                    _ => {}
                }
            }
            (chip, curves)
        };
        let (chip, baseline) = frame(vec![]);
        let pos = chip.expect("anchor is visible at desktop width");
        let (_, highlighted) = frame(vec![Event::PointerMoved(pos)]);
        assert_eq!(highlighted, baseline + 2);
        for pressed in [true, false] {
            frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            }]);
        }
        let (_, pinned) = frame(vec![Event::PointerGone]);
        assert_eq!(pinned, highlighted);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn editing_observation_preserves_its_two_model_anchors_on_disk() {
        let root = std::env::temp_dir().join(new_id(Kind::Project));
        let (store, mut db) = Store::init_project(&root, "长文本推理").unwrap();
        let anchor_card = |db: &mut Db, kind: ModelKind, title: &str| {
            let model = db.model_of_kind(kind).unwrap();
            let mut card = db.cards[&model.root_card_id].clone();
            card.parent_id = Some(card.id);
            card.id = new_id(Kind::Card);
            card.title = title.to_owned();
            let id = card.id.clone();
            store.save(&card).unwrap();
            db.put(card);
            id
        };
        let domain = anchor_card(&mut db, ModelKind::Domain, "定长分块");
        let ideal = anchor_card(&mut db, ModelKind::Ideal, "语义分段");
        let mut history = crate::history::History::default();
        let mut block = Block {
            id: "blk_boundary".into(),
            kind: BlockKind::Paragraph,
            text: "记录分段差距".into(),
        };
        let command = paragraph_command(&db, &block);
        history.submit(&store, &mut db, command).unwrap();
        let gap = Gap {
            id: new_id(Kind::Gap),
            block_id: block.id.clone(),
            title: "分段".into(),
            domain_cards: vec![domain],
            ideal_cards: vec![ideal],
            domain_pins: vec![],
        };
        store.save(&gap).unwrap();
        block.text = "补充跨段指代现象".into();
        let command = paragraph_command(&db, &block);
        history.submit(&store, &mut db, command).unwrap();
        let (reopened, issues) = Store::new(&root).load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(reopened.gap_doc.body, vec![block]);
        let anchored = &reopened.gaps[&gap.id];
        assert_eq!(anchored, &gap);
        assert_eq!(anchor_label(&reopened, anchored), "定长分块 ↔ 语义分段");
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.gap_doc.body[0].text, "记录分段差距");
        assert_eq!(db.gap_doc, store.load().unwrap().0.gap_doc);
        history.step(true, &store, &mut db).unwrap();
        assert_eq!(store.load().unwrap().0.gap_doc, reopened.gap_doc);
        std::fs::remove_dir_all(root).unwrap();
    }
}
