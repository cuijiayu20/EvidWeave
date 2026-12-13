//! Model canvas. IDs, ports, nested cards and edges are the same entities used by the validator.
mod data;
mod editor;
pub(crate) use editor::role_help;
mod navigation;
mod paint;
pub(crate) mod removal;

use crate::history::{Change, Command, Submit};
use crate::theme;
use editor::{CardEditor, EdgeEditor};
use egui::{vec2, Align2, Button, FontId, Pos2, Rect, Sense, Ui, Vec2};
use navigation::{Camera, ParentView, Transition};
use rc_core::{Card, Db, EdgeStyle, Kind, ModelKind, Pos};
use removal::DeleteRequest;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const CARD_SIZE: Vec2 = vec2(168., 78.);

#[derive(Default)]
pub struct CanvasState {
    pub selected: Vec<String>,
    pub card_rects: BTreeMap<String, Rect>,
    pub card_centers: BTreeMap<String, Pos2>,
    parent: String,
    camera: Camera,
    ancestors: BTreeMap<String, ParentView>,
    transition: Option<Transition>,
    fit: bool,
    edit: Option<CardEditor>,
    deletion: Option<DeleteRequest>,
    edge: Option<EdgeEditor>,
    connecting: Option<String>,
    drag: Option<(String, Pos)>,
}

impl CanvasState {
    pub(crate) fn layer_ids(&self, db: &Db) -> Vec<String> {
        db.children(&self.parent).into_iter().map(|c|c.id.clone()).collect()
    }

    pub fn after_replay(&mut self, db: &Db) {
        self.selected.retain(|id| db.cards.contains_key(id));
        self.edit = None;
        self.edge = None;
        self.deletion = None;
        self.drag = None;
        self.connecting = None;
        self.card_rects.clear();
        self.card_centers.clear();
    }

    fn enter(&mut self, parent: &str) {
        self.transition = None;
        self.deletion = None;
        self.parent = parent.to_owned();
        self.selected.clear();
        self.connecting = None;
        self.drag = None;
        self.fit = true;
    }

    fn drill(&mut self, child: &str, outer: ParentView, time: f64, animate: bool) {
        let parent = self.parent.clone();
        self.ancestors.insert(parent.clone(), outer);
        self.enter(child);
        if animate {
            self.transition = Some(Transition {
                parent,
                branch: child.to_owned(),
                outer,
                initial: 0.,
                returning: false,
                start: time,
            });
        }
    }

    fn return_to(&mut self, parent: &str, db: &Db, bounds: Rect, time: f64, animate: bool) {
        let outer = self
            .ancestors
            .get(parent)
            .copied()
            .unwrap_or_else(|| ParentView {
                camera: Camera::fit(bounds, db.children(parent)),
                origin: bounds.min,
            });
        let branch = data::displayed(db, &self.parent, parent);
        if let Some(card) = branch.filter(|_| animate) {
            let initial = self
                .transition
                .as_ref()
                .filter(|t| t.parent == parent && t.branch == card.id)
                .map_or(1., |t| t.progress(time));
            self.transition = Some(Transition {
                parent: parent.to_owned(),
                branch: card.id.clone(),
                outer,
                initial,
                returning: true,
                start: time,
            });
        } else {
            self.enter(parent);
            self.camera = outer.camera;
            self.fit = false;
        }
    }

    fn finish_transition(&mut self, time: f64, animate: bool, db: &Db) {
        if self.transition.as_ref().is_some_and(|t| {
            !animate || time - t.start >= navigation::DURATION || !db.cards.contains_key(&t.branch)
        }) {
            if let Some(t) = self.transition.take().filter(|t| t.returning) {
                self.enter(&t.parent);
                self.camera = t.outer.camera;
                self.fit = false;
            }
        }
    }

    pub fn reveal(&mut self, db: &Db, id: &str) {
        if let Some(card) = db.cards.get(id) {
            self.enter(card.parent_id.as_deref().unwrap_or(&card.id));
            self.selected.push(id.to_owned());
        }
    }

    pub fn start_create(&mut self, db: &Db, kind: ModelKind) {
        let Some(model) = db.model_of_kind(kind) else {
            return;
        };
        if !db
            .cards
            .get(&self.parent)
            .is_some_and(|c| c.model_id == model.id)
        {
            self.enter(&model.root_card_id);
        }
        let Some(parent) = db.cards.get(&self.parent) else {
            return;
        };
        let siblings = db.children(&parent.id);
        let mut slot = 0;
        let pos = loop {
            let pos = Pos::new((slot % 3) as f32 * 211., (slot / 3) as f32 * 120.);
            if !siblings.iter().any(|card| {
                (card.pos.x - pos.x).abs() < CARD_SIZE.x && (card.pos.y - pos.y).abs() < CARD_SIZE.y
            }) {
                break pos;
            }
            slot += 1;
        };
        let mut draft = data::card(parent, "", pos);
        draft.role = Some(editor::roles(kind)[0]);
        self.edit = Some(CardEditor::new(draft));
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        kind: ModelKind,
        highlights: &[String],
        compact: bool,
        space_db: Option<&Db>,
    ) -> Result<(), String> {
        let time = ui.input(|i| i.time);
        let animate = ui.style().animation_time > 0.;
        self.finish_transition(time, animate, db);
        let model = db.model_of_kind(kind).cloned().ok_or("找不到对应模型")?;
        if !db
            .cards
            .get(&self.parent)
            .is_some_and(|c| c.model_id == model.id)
        {
            self.ancestors.clear();
            self.enter(&model.root_card_id);
            self.edit = None;
            self.edge = None;
            self.deletion = None;
        }
        let mut target = None;
        if !compact || self.parent != model.root_card_id {
            ui.horizontal_wrapped(|ui| {
                let trail = data::chain(db, &self.parent);
                for (i, card) in trail.iter().enumerate() {
                    if i > 0 {
                        ui.weak("›");
                    }
                    if i + 1 == trail.len() {
                        ui.strong(&card.title);
                    } else if ui.link(&card.title).clicked() {
                        target = Some(card.id.clone());
                    }
                }
            });
        }
        let parent = db
            .cards
            .get(&self.parent)
            .cloned()
            .ok_or("找不到模型根卡片")?;
        self.selected.retain(|id| db.cards.contains_key(id));
        if !compact {
            let p = theme::Palette::from_ui(ui);
            theme::toolbar_card(&p).show(ui, |ui| -> Result<(), String> {
                ui.set_min_width(ui.available_width());
                self.toolbar(ui, submit, db, &parent, space_db)
            }).inner?;
            ui.add_space(6.0);
            if !self.selected.is_empty()
                && self.edit.is_none()
                && self.edge.is_none()
                && self.deletion.is_none()
                && !ui.ctx().egui_wants_keyboard_input()
                && ui.memory(|m| m.top_modal_layer().is_none())
                && ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                        || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                })
            {
                self.deletion = Some(DeleteRequest::new(
                    db,
                    Kind::Card,
                    &self.selected,
                    space_db,
                )?);
            }
        }
        let size = ui
            .available_size_before_wrap()
            .max(vec2(1., 1.))
            .min(vec2(16000., 16000.));
        let (bounds, bg) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let nodes: Vec<Card> = db
            .children(&parent.id)
            .into_iter()
            .filter(|c| c.model_id == model.id)
            .cloned()
            .collect();
        if self.camera.zoom == 0. || self.fit {
            self.fit = false;
            self.camera = Camera::fit(bounds, &nodes);
        }
        let viewport = self
            .transition
            .as_ref()
            .and_then(|t| db.cards.get(&t.branch).map(|c| t.viewport(bounds, c, time)))
            .unwrap_or(bounds);
        if self.transition.is_some() {
            ui.ctx().request_repaint();
        }
        let scale = (viewport.width() / bounds.width()).min(viewport.height() / bounds.height());
        if ui.rect_contains_pointer(viewport.intersect(bounds)) {
            let (scroll, zoom, pointer) = ui.ctx().input(|i| {
                (
                    i.smooth_scroll_delta(),
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            if zoom != 1. {
                let focus = (pointer.unwrap_or(viewport.center()) - viewport.center()) / scale
                    + bounds.size() * 0.5;
                let next = (self.camera.zoom * zoom).clamp(0.2, 2.6);
                self.camera.offset =
                    focus - (focus - self.camera.offset) * (next / self.camera.zoom);
                self.camera.zoom = next;
            } else {
                self.camera.offset += scroll / scale;
            }
        }
        if bg.dragged() {
            self.camera.offset += bg.drag_delta() / scale;
        }
        if bg.clicked() {
            self.selected.clear();
            self.connecting = None;
        }
        let camera = self.camera.inside(bounds, viewport);
        let to_rect = |pos: Pos| camera.rect(bounds, pos);
        let visible: BTreeMap<_, _> = nodes
            .iter()
            .map(|c| {
                let position = self
                    .drag
                    .as_ref()
                    .filter(|(id, _)| id == &c.id)
                    .map(|(_, p)| *p)
                    .unwrap_or(c.pos);
                (c.id.clone(), to_rect(position))
            })
            .collect();
        self.card_rects.clear();
        self.card_centers.clear();
        for c in db.cards.values().filter(|c| c.model_id == model.id) {
            if let Some(rect) =
                data::displayed(db, &c.id, &parent.id).and_then(|v| visible.get(&v.id))
            {
                self.card_rects.insert(c.id.clone(), *rect);
                self.card_centers.insert(c.id.clone(), rect.center());
            }
        }
        let colors = theme::Palette::from_ui(ui);
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(bounds));
        let phase = if animate {
            ui.ctx().input(|i| (i.time * 12.).rem_euclid(8.) as f32)
        } else {
            0.
        };
        if let Some(t) = &self.transition {
            t.paint_parent(&painter, bounds, db, kind, &colors, phase);
        }
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(viewport));
        paint::background(
            &painter,
            viewport,
            bounds.min + camera.offset,
            camera.zoom,
            &colors,
        );
        let mut flowing = false;
        for e in db.edges_in(&model.id) {
            if let (Some(a), Some(b)) = (
                self.card_rects.get(&e.from.card),
                self.card_rects.get(&e.to.card),
            ) {
                if a != b && bounds.intersects(a.union(*b).expand(80.)) {
                    paint::wire(
                        &painter,
                        *a,
                        *b,
                        e.style,
                        e.label.as_deref(),
                        phase,
                        !compact || highlights.is_empty(),
                        camera.zoom,
                        &colors,
                    );
                    flowing |= e.style == EdgeStyle::Dataflow;
                }
            }
        }
        if flowing && animate {
            ui.ctx().request_repaint_after(Duration::from_millis(90));
        }
        if nodes.is_empty() {
            if compact || self.transition.is_some() {
                painter.text(
                    viewport.center(),
                    Align2::CENTER_CENTER,
                    "尚无卡片",
                    FontId::proportional(theme::BODY * scale),
                    colors.muted,
                );
            } else {
                let target = Rect::from_center_size(viewport.center(), vec2(156., 36.));
                if ui.place(target, Button::new("添加第一张卡片")).clicked() {
                    self.start_create(db, kind);
                }
            }
        }
        let highlight_ids: BTreeSet<_> = highlights
            .iter()
            .filter_map(|id| data::displayed(db, id, &parent.id))
            .map(|c| c.id.clone())
            .collect();
        let mut navigate = None;
        for c in &nodes {
            let Some(&rect) = visible.get(&c.id) else {
                continue;
            };
            let dragging = self.drag.as_ref().is_some_and(|(id, _)| id == &c.id);
            paint::node(
                &painter,
                rect,
                c,
                db,
                kind,
                highlight_ids.contains(&c.id) || self.selected.contains(&c.id),
                dragging,
                camera.zoom,
                &colors,
            );
            let hit = ui.interact(
                rect.intersect(bounds).intersect(viewport),
                ui.scope_id().with((&model.id, &c.id)),
                Sense::click_and_drag(),
            );
            if hit.double_clicked() {
                navigate = Some(c.id.clone());
            } else if hit.clicked() {
                if let Some(start) = self.connecting.take().and_then(|id| db.cards.get(&id)) {
                    if start.id != c.id {
                        self.edge = Some(EdgeEditor::new(start, c));
                    }
                } else if ui.ctx().input(|i| i.modifiers.shift || i.modifiers.command) {
                    if let Some(ix) = self.selected.iter().position(|s| s == &c.id) {
                        self.selected.remove(ix);
                    } else {
                        self.selected.push(c.id.clone());
                    }
                } else {
                    self.selected = vec![c.id.clone()];
                }
            }
            if !compact {
                if hit.dragged() {
                    let shift = hit.total_drag_delta().unwrap_or_default() / camera.zoom;
                    self.drag =
                        Some((c.id.clone(), Pos::new(c.pos.x + shift.x, c.pos.y + shift.y)));
                    self.selected = vec![c.id.clone()];
                    ui.ctx().request_repaint();
                }
                if hit.drag_stopped() {
                    if let Some((id, pos)) = self.drag.take() {
                        if id == c.id {
                            let mut edited = c.clone();
                            edited.pos = pos;
                            data::write(submit, db, edited, "移动卡片")?;
                        }
                    }
                }
                let mut delete = false;
                hit.context_menu(|ui| {
                    if ui.button("编辑卡片").clicked() {
                        self.edit = Some(CardEditor::new(c.clone()));
                        ui.close();
                    }
                    if ui.button("进入子层").clicked() {
                        navigate = Some(c.id.clone());
                        ui.close();
                    }
                    if ui.button("从此卡连线").clicked() {
                        self.connecting = Some(c.id.clone());
                        self.selected = vec![c.id.clone()];
                        ui.close();
                    }
                    if ui.button("删除所选卡片…").clicked() {
                        delete = true;
                        ui.close();
                    }
                });
                if delete {
                    if !self.selected.contains(&c.id) {
                        self.selected = vec![c.id.clone()];
                    }
                    self.deletion = Some(DeleteRequest::new(
                        db,
                        Kind::Card,
                        &self.selected,
                        space_db,
                    )?);
                }
            }
        }
        if let Some(id) = target {
            self.return_to(&id, db, bounds, time, animate);
            ui.ctx().request_repaint();
        } else if let Some(id) = navigate {
            self.drill(
                &id,
                ParentView {
                    camera,
                    origin: bounds.min,
                },
                time,
                animate,
            );
            ui.ctx().request_repaint();
        }
        if let Some(answer) = self
            .deletion
            .as_ref()
            .and_then(|request| request.confirm(ui.ctx()))
        {
            let request = self.deletion.take().unwrap();
            if answer {
                submit(db, request.command(db, space_db)?)?;
                self.selected.clear();
                self.connecting = None;
                self.fit = true;
            }
        }
        if let Some(edit) = &mut self.edit {
            let new = !db.cards.contains_key(&edit.draft.id);
            if edit.show(ui.ctx(), submit, db)? {
                if new && db.cards.contains_key(&edit.draft.id) {
                    self.selected = vec![edit.draft.id.clone()];
                    self.fit = true;
                }
                self.edit = None;
            }
        }
        if let Some(edge) = &mut self.edge {
            if edge.show(ui.ctx(), submit, db)? {
                self.edge = None;
                self.deletion = None;
            }
        }
        Ok(())
    }

    fn toolbar(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        parent: &Card,
        space_db: Option<&Db>,
    ) -> Result<(), String> {
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            if theme::primary_button(ui, "新建卡片").clicked() {
                if let Some(model) = db.models.get(&parent.model_id) {
                    self.start_create(db, model.kind);
                }
            }
            let one = self
                .selected
                .first()
                .and_then(|id| db.cards.get(id))
                .cloned()
                .filter(|_| self.selected.len() == 1);
            if ui.add_enabled(one.is_some(), Button::new("编辑")).clicked() {
                if let Some(card) = one.clone() {
                    self.edit = Some(CardEditor::new(card));
                }
            }
            if ui
                .add_enabled(one.is_some(), Button::new("连线"))
                .on_hover_text("选中起点，再点目标卡片")
                .clicked()
            {
                self.connecting = one.as_ref().map(|c| c.id.clone());
            }
            if ui
                .add_enabled(self.selected.len() >= 2, Button::new("组合"))
                .on_hover_text(format!("按住 Shift 或 {} 多选同层卡片", theme::CMD_KEY))
                .clicked()
            {
                let c = data::group(submit, db, parent, &self.selected)?;
                self.selected = vec![c.id.clone()];
                self.edit = Some(CardEditor::new(c));
                self.fit = true;
            }
            if ui
                .add_enabled(!self.selected.is_empty(), Button::new("删除所选卡片…"))
                .on_disabled_hover_text(
                    "先点击卡片；按住 Shift 可多选。画布根卡片用于容纳其他卡片，无法删除。",
                )
                .clicked()
            {
                self.deletion = Some(DeleteRequest::new(
                    db,
                    Kind::Card,
                    &self.selected,
                    space_db,
                )?);
            }
            if ui.small_button("自动布局").clicked() {
                data::arrange(submit, db, parent)?;
                self.fit = true;
            }
            if ui.small_button("适应画布").clicked() {
                self.fit = true;
            }
            if let Some(from) = self.connecting.as_deref().and_then(|id| db.cards.get(id)) {
                ui.colored_label(
                    theme::Palette::from_ui(ui).quiet().flow,
                    format!("从「{}」连至…", from.title),
                );
                if ui.small_button("取消").clicked() {
                    self.connecting = None;
                }
            } else if let Some(card) = one {
                let edges: Vec<_> = db
                    .edges_in(&card.model_id)
                    .filter(|e| e.from.card == card.id || e.to.card == card.id)
                    .cloned()
                    .collect();
                let mut remove = None;
                if !edges.is_empty() {
                    ui.menu_button("管理连线", |ui| {
                        for e in edges {
                            let endpoint = |key: &str| {
                                db.cards
                                    .get(key)
                                    .map(|c| c.title.as_str())
                                    .unwrap_or("未知卡片")
                            };
                            let text = format!(
                                "移除  {} → {}  {}",
                                endpoint(&e.from.card),
                                endpoint(&e.to.card),
                                e.label.as_deref().unwrap_or("")
                            );
                            if ui.button(text).clicked() {
                                remove = Some(e.id);
                                ui.close();
                            }
                        }
                    });
                }
                if let Some(id) = remove {
                    if let Some(edge) = db.edges.get(&id) {
                        let command = Command::new(db, "移除连线", vec![Change::remove(edge)]);
                        submit(db, command)?;
                    }
                }
            }
            Ok(())
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};
    use rc_core::{Kind, Store};
    #[test]
    fn compact_canvas_selects_the_clicked_anchor() {
        let dir = std::env::temp_dir().join(rc_core::new_id(Kind::Space));
        let (store, mut db) = Store::init_project(&dir, "演示").unwrap();
        let root = db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        let card = data::card(&root, "分块切分", Pos::default());
        let id = card.id.clone();
        let mut history = History::default();
        let mut submit = |db: &mut Db, command| history.submit(&store, db, command);
        data::write(&mut submit, &mut db, card, "写入卡片").unwrap();
        let ctx = Context::default();
        let mut state = CanvasState::default();
        let mut frame = |events, state: &mut CanvasState| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 430.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                state
                    .show(ui, &mut submit, &mut db, ModelKind::Domain, &[], true, None)
                    .unwrap();
            });
            output.textures_delta.clear();
        };
        frame(vec![], &mut state);
        let pos = state.card_centers[&id];
        for pressed in [true, false] {
            frame(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::default(),
                    },
                ],
                &mut state,
            );
        }
        assert_eq!(state.selected, vec![id]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn create_edit_and_delete_from_canvas_buttons() {
        let dir = rc_core::testutil::tmpdir("canvas-card-buttons");
        let (store, mut db) = Store::init_project(&dir, "新项目").unwrap();
        let mut history = History::default();
        let mut state = CanvasState::default();
        let ctx = Context::default();
        let mut clock = 0.;
        let mut frame = |events, state: &mut CanvasState, db: &mut Db| {
            clock += 0.12;
            let mut output = ctx.run_ui(
                RawInput {
                    time: Some(clock),
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1070., 760.))),
                    ..Default::default()
                },
                |ui| {
                    let submit = &mut |db: &mut Db, cmd| history.submit(&store, db, cmd);
                    state
                        .show(ui, submit, db, ModelKind::Ideal, &[], false, None)
                        .unwrap();
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<BTreeMap<String, Pos2>>()
        };
        macro_rules! click {
            ($label:expr) => {{
                frame(vec![], &mut state, &mut db);
                let labels = frame(vec![], &mut state, &mut db);
                let pos = *labels
                    .get($label)
                    .unwrap_or_else(|| panic!("Missing {:?} in {:?}", $label, labels.keys()));
                for pressed in [true, false] {
                    frame(
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        &mut state,
                        &mut db,
                    );
                }
            }};
        }
        click!("添加第一张卡片");
        click!("例如：跨段证据整合");
        frame(
            vec![Event::Text("跨段证据整合".into())],
            &mut state,
            &mut db,
        );
        click!("创建卡片");
        let id = state.selected.first().expect("建卡后应保持选中").clone();
        assert_eq!(db.cards[&id].role, Some(rc_core::CardRole::Capability));
        assert!(db.cards[&id].body.is_empty());
        click!("编辑");
        click!("用自己的话写一两句；公式可以放在 $…$ 中");
        frame(
            vec![Event::Text("需要同时找到两条证据".into())],
            &mut state,
            &mut db,
        );
        click!("保存修改");
        assert_eq!(db.cards[&id].body[0].text, "需要同时找到两条证据");
        click!("删除所选卡片…");
        click!("取消");
        assert!(db.cards.contains_key(&id));
        click!("删除所选卡片…");
        click!("确认删除");
        assert!(!store.load().unwrap().0.cards.contains_key(&id));
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(
            store.load().unwrap().0.cards[&id].body[0].text,
            "需要同时找到两条证据"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn drill_and_breadcrumb_restore_pan_zoom_and_keep_hit_targets_on_cards() {
        let dir = rc_core::testutil::tmpdir("canvas-navigation");
        let (_, mut db) = Store::init_project(&dir, "导航").unwrap();
        let root = db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        let branch = data::card(&root, "组合", Pos::new(40., 70.));
        let leaf = data::card(&branch, "叶", Pos::new(190., -25.));
        db.put(branch.clone());
        db.put(leaf.clone());
        let data_before = db.cards.clone();
        let ctx = Context::default();
        let mut state = CanvasState::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 520.));
        let mut frame = |state: &mut CanvasState, time, events| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    state
                        .show(
                            ui,
                            &mut |_, _| panic!("导航不写盘"),
                            &mut db,
                            ModelKind::Domain,
                            &[],
                            true,
                            None,
                        )
                        .unwrap();
                },
            );
            let breadcrumb = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == root.title => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            });
            output.textures_delta.clear();
            breadcrumb
        };
        let pointer = |pos: Pos2, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(&mut state, 0., vec![]);
        state.camera.zoom = 0.85;
        state.camera.offset = vec2(89., 53.);
        frame(&mut state, 0.1, vec![]);
        let original = state.card_rects[&branch.id];
        for (time, pressed) in [(0.2, true), (0.21, false), (0.3, true), (0.31, false)] {
            frame(&mut state, time, pointer(original.center(), pressed));
        }
        assert_eq!(state.parent, branch.id);
        frame(&mut state, 0.311, vec![]);
        let small = state.card_rects[&leaf.id];
        assert!(original.expand(2.).contains_rect(small));
        frame(&mut state, 0.40, vec![]);
        let mid = state.card_rects[&leaf.id];
        assert!(mid.width() > small.width());
        frame(&mut state, 0.401, pointer(mid.center(), true));
        frame(&mut state, 0.402, pointer(mid.center(), false));
        assert_eq!(state.selected, [leaf.id.clone()]);
        let breadcrumb = frame(&mut state, 0.60, vec![]).unwrap();
        let end = state.card_rects[&leaf.id];
        assert!(end.width() > mid.width());
        for (time, pressed) in [(0.8, true), (0.81, false)] {
            frame(&mut state, time, pointer(breadcrumb, pressed));
        }
        assert!(state.transition.as_ref().unwrap().returning);
        frame(&mut state, 0.91, vec![]);
        assert!(state.card_rects[&leaf.id].width() < end.width());
        frame(&mut state, 1.10, vec![]);
        assert_eq!(state.parent, root.id);
        assert_eq!(state.card_rects[&branch.id], original);
        assert_eq!(db.cards, data_before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reduced_motion_skips_navigation_and_return_can_reverse_midway() {
        let dir = rc_core::testutil::tmpdir("canvas-reduced-motion");
        let (_, mut db) = Store::init_project(&dir, "导航").unwrap();
        let root = db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        let branch = data::card(&root, "组合", Pos::new(20., 30.));
        db.put(branch.clone());
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(600., 480.));
        let outer = ParentView {
            camera: Camera {
                offset: vec2(15., 20.),
                zoom: 0.7,
            },
            origin: bounds.min,
        };
        let mut state = CanvasState::default();
        state.enter(&root.id);
        state.drill(&branch.id, outer, 0., false);
        assert!(state.transition.is_none() && state.parent == branch.id);
        state.return_to(&root.id, &db, bounds, 0., false);
        assert!(state.transition.is_none() && state.parent == root.id);
        assert_eq!(state.camera.zoom, outer.camera.zoom);
        state.drill(&branch.id, outer, 1., true);
        let halfway = state
            .transition
            .as_ref()
            .unwrap()
            .viewport(bounds, &branch, 1.08);
        state.return_to(&root.id, &db, bounds, 1.08, true);
        assert_eq!(
            state
                .transition
                .as_ref()
                .unwrap()
                .viewport(bounds, &branch, 1.08),
            halfway
        );
        state.finish_transition(1.09, false, &db);
        assert!(state.transition.is_none() && state.parent == root.id);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
