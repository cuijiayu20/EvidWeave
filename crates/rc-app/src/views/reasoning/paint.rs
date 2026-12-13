use super::*;
use egui::{pos2, Color32, FontId, Painter};
use rc_core::Pos;

pub(super) fn text(
    painter: &Painter,
    r: Rect,
    s: &str,
    size: f32,
    color: Color32,
    rows: usize,
    centered: bool,
) -> f32 {
    if !r.is_positive() || s.is_empty() {
        return 0.;
    }
    let mut job = egui::text::LayoutJob::simple(
        s.replace(['\r', '\n'], " "),
        FontId::proportional(size),
        color,
        r.width(),
    );
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    let g = painter.layout_job(job);
    let h = g.size().y;
    let y = if centered {
        r.top() + ((r.height() - h) / 2.).max(0.)
    } else {
        r.top()
    };
    painter
        .with_clip_rect(r)
        .galley(pos2(r.left(), y), g, color);
    h
}

fn wire(painter: &Painter, a: Rect, b: Rect, color: Color32, z: f32) {
    let dx = b.center().x - a.center().x;
    let dy = b.center().y - a.center().y;
    let axis = if dx.abs() > (a.width() + b.width()) * 0.49 || dy.abs() < 1. {
        vec2(dx.signum(), 0.)
    } else {
        vec2(0., dy.signum())
    };
    let start = a.center() + axis * a.size() * 0.5;
    let end = b.center() - axis * b.size() * 0.5;
    let v = if axis.x != 0. {
        vec2((end.x - start.x) * 0.48, 0.)
    } else {
        vec2(0., (end.y - start.y) * 0.48)
    };
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [start, start + v, end - v, end],
        false,
        Color32::TRANSPARENT,
        Stroke::new(1.8 * z, color),
    ));
    for point in [start, end] {
        painter.circle_filled(point, 3.5 * z, color);
    }
}

// Project the real top-level graph into the free area of the card. No auto-layout
// or changes to node positions, including when a card is dragged or resized.
fn thumbnail(painter: &Painter, area: Rect, map: &rc_core::MethodMap, p: &Palette, z: f32) {
    if area.height() < 28. * z || !area.is_positive() {
        return;
    }
    let nodes = map
        .nodes
        .iter()
        .filter(|n| n.parent_id.is_none())
        .collect::<Vec<_>>();
    let mut bounds = Rect::NOTHING;
    let size = super::super::method_maps::NODE_SIZE;
    for n in &nodes {
        bounds.extend_with(pos2(n.pos.x, n.pos.y));
        bounds.extend_with(pos2(n.pos.x, n.pos.y) + size);
    }
    if !bounds.is_positive() || !bounds.is_finite() {
        return;
    }
    let area = area.shrink2(vec2(1., 2.) * z);
    let scale = (area.width() / bounds.width())
        .min(area.height() / bounds.height())
        .min(0.22 * z);
    let shapes = nodes
        .iter()
        .map(|n| {
            let at = area.center() + (pos2(n.pos.x, n.pos.y) - bounds.center()) * scale;
            (&n.id, Rect::from_min_size(at, size * scale))
        })
        .collect::<BTreeMap<_, _>>();
    let canvas = painter.with_clip_rect(area.expand(2. * z));
    for edge in &map.edges {
        if let (Some(a), Some(b)) = (shapes.get(&edge.from), shapes.get(&edge.to)) {
            wire(&canvas, *a, *b, p.flow.gamma_multiply(0.8), 0.6 * z);
        }
    }
    for r in shapes.values() {
        canvas.rect_filled(*r, 2. * z, p.flow_bg);
        canvas.rect_stroke(
            *r,
            2. * z,
            Stroke::new(1. * z, p.flow),
            egui::StrokeKind::Inside,
        );
    }
}

fn card(
    painter: &Painter,
    rect: Rect,
    node: &Node,
    center: bool,
    p: &Palette,
    z: f32,
    map: Option<&rc_core::MethodMap>,
) {
    let area = rect.shrink(13. * z);
    library::badge(painter, area.min, node, p, z);
    let title = Rect::from_min_max(area.min + vec2(0., 31. * z), area.max);
    let h = text(
        painter,
        title,
        library::title(node),
        if center { 17. * z } else { 15. * z },
        p.ink,
        3,
        false,
    );
    let y = title.top() + h + 7. * z;
    if area.bottom() - y >= 17. * z && !node.body.is_empty() {
        let rows = ((area.bottom() - y) / (17. * z)).floor().max(1.) as usize;
        let body_height = text(
            painter,
            Rect::from_min_max(pos2(area.left(), y), area.max),
            &node.body,
            13. * z,
            p.muted,
            rows,
            false,
        );
        if let Some(map) = map {
            thumbnail(
                painter,
                Rect::from_min_max(pos2(area.left(), y + body_height + 6. * z), area.max),
                map,
                p,
                z,
            );
        }
    }
}

const SIZE: Vec2 = vec2(268., 138.);

#[derive(Clone)]
struct Tile {
    id: Id,
    pos: Pos,
    size: Vec2,
}

impl Tile {
    fn world(&self) -> Rect {
        Rect::from_min_size(pos2(self.pos.x, self.pos.y), self.size)
    }
}

// Keep a drop at the pointer when possible. When occupied, try adjacent slots,
// preferring the visible part of the canvas over moving the camera.
fn vacant(tiles: &[Tile], id: &str, requested: egui::Pos2, size: Vec2, view: Rect) -> Pos {
    let occupied = tiles
        .iter()
        .filter(|t| t.id != id)
        .map(|t| t.world().expand(16.))
        .collect::<Vec<_>>();
    let fits = |r: Rect| occupied.iter().all(|o| !o.intersects(r));
    let desired = Rect::from_center_size(requested, size);
    let first = if view.width() >= size.x && view.height() >= size.y {
        Rect::from_min_size(desired.min.clamp(view.min, view.max - size), size)
    } else {
        desired
    };
    if fits(first) {
        return Pos::new(first.min.x, first.min.y);
    }
    let mut best = None;
    let mut cost = f32::INFINITY;
    for o in &occupied {
        let d = size * 0.5 + vec2(1., 1.);
        let near = o.center();
        for center in [
            pos2(o.right() + d.x, near.y),
            pos2(o.left() - d.x, near.y),
            pos2(near.x, o.bottom() + d.y),
            pos2(near.x, o.top() - d.y),
            pos2(o.right() + d.x, requested.y),
            pos2(o.left() - d.x, requested.y),
            pos2(requested.x, o.bottom() + d.y),
            pos2(requested.x, o.top() - d.y),
        ] {
            let r = Rect::from_center_size(center, size);
            let score = center.distance(requested) + if view.contains_rect(r) { 0. } else { 600. };
            if score < cost && fits(r) {
                cost = score;
                best = Some(r.min);
            }
        }
    }
    let at = best.unwrap_or(first.min);
    Pos::new(at.x, at.y)
}

impl Canvas {
    fn tiles(&self, graph: &Graph, rect: Rect, sides: [&[(Id, String)]; 2]) -> Vec<Tile> {
        let cols = 1 + sides.iter().filter(|v| !v.is_empty()).count();
        let width =
            ((rect.width() - 50. - (cols - 1) as f32 * 63.) / cols as f32).clamp(221., 312.);
        let gap = if rect.width() < 780. { 42. } else { 65. };
        let mut tiles = Vec::new();
        let board = self.board();
        let position = |id: &Id, default: Pos| {
            board
                .and_then(|b| b.placed.get(id))
                .copied()
                .unwrap_or(default)
        };
        if !self.center.is_empty() {
            tiles.push(Tile {
                id: self.center.clone(),
                pos: position(&self.center, Pos::new(0., -90.)),
                size: vec2(width, 180.),
            });
            for (side, list) in sides.iter().enumerate() {
                let x = (width + gap) * if side == 0 { -1. } else { 1. };
                for (i, (id, _)) in list.iter().enumerate() {
                    let y = (i as f32 + 0.5 - list.len() as f32 / 2.) * 138. - 60.;
                    tiles.push(Tile {
                        id: id.clone(),
                        pos: position(id, Pos::new(x, y)),
                        size: vec2(width, 120.),
                    });
                }
            }
        }
        if let Some(b) = board {
            for (id, pos) in &b.placed {
                if !graph.nodes.contains_key(id) || tiles.iter().any(|t| t.id == *id) {
                    continue;
                }
                tiles.push(Tile {
                    id: id.clone(),
                    pos: *pos,
                    size: SIZE,
                });
            }
        }
        tiles
    }

    fn fit(&mut self, rect: Rect, tiles: &[Tile]) {
        let layout = tiles.iter().map(|t| (t.pos, t.size)).collect::<Vec<_>>();
        self.camera.fit_nodes(rect, &layout);
        self.last_size = rect.size();
    }

    fn to_world(&self, rect: Rect, at: egui::Pos2) -> egui::Pos2 {
        let pt = self.camera.screen_to_world(rect, at);
        pos2(pt.x, pt.y)
    }

    fn placement(&self, rect: Rect, tiles: &[Tile], id: &str, at: egui::Pos2) -> Tile {
        let size = tiles.iter().find(|t| t.id == id).map_or(SIZE, |t| t.size);
        let view = Rect::from_min_max(self.to_world(rect, rect.min), self.to_world(rect, rect.max))
            .shrink(9.);
        Tile {
            id: id.into(),
            pos: vacant(tiles, id, self.to_world(rect, at), size, view),
            size,
        }
    }

    fn keep_in_view(&mut self, rect: Rect, tiles: &[Tile], id: &str) {
        if let Some(t) = tiles.iter().find(|t| t.id == id) {
            if !rect.contains_rect(self.camera.node_rect(rect, t.pos, t.size)) {
                self.fit(rect, tiles);
                let r = self.camera.node_rect(rect, t.pos, t.size);
                if !rect.contains_rect(r) {
                    self.camera.offset += rect.center() - r.center();
                }
            }
        }
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        bg: &egui::Response,
        graph: &Graph,
        db: &Db,
        space:&Db,
        sides: [&[(Id, String)]; 2],
        p: &Palette,
    ) -> Option<Id> {
        let diagram = |id: &Id| {
            graph
                .frameworks
                .get(id)
                .and_then(|f| db.method_maps.get(&f.main))
        };
        if let Some(id) = self.pending.get_mut().as_ref() {
            if let Some(n) = graph.nodes.get(id) {
                self.unfold_kind(n.kind);
            }
        }
        let mut tiles = self.tiles(graph, rect, sides);
        let mut stacks = BTreeMap::new();
        if let Some(board) = self.board().filter(|b| !b.stacked.is_empty()) {
            let members = self.members(graph);
            for &k in &board.stacked {
                let ids = members
                    .iter()
                    .filter(|id| *id != &self.center && graph.nodes[*id].kind == k)
                    .collect::<BTreeSet<_>>();
                if ids.len() < 2 {
                    continue;
                }
                let Some(i) = tiles.iter().position(|t| ids.contains(&t.id)) else {
                    continue;
                };
                let anchor = tiles[i].id.clone();
                tiles[i].size = vec2(196., 78.);
                tiles.retain(|t| t.id == anchor || !ids.contains(&t.id));
                stacks.insert(anchor, (k, ids.len()));
            }
        }
        let just_added = self.picked
            && tiles.len() == 1
            && self.center.is_empty()
            && (rect.width() - self.last_size.x).abs() < 2.
            && (self.last_size.y - rect.height()) > 60.;
        if just_added && !self.camera.needs_fit(rect) {
            // Opening the inspector should not move a just-dropped card away from its pointer.
            let r = self.camera.node_rect(rect, tiles[0].pos, tiles[0].size);
            self.camera.offset.y -= (r.bottom() + 9. - rect.bottom()).max(0.);
            self.last_size = rect.size();
        } else if self.camera.needs_fit(rect) || (rect.size() - self.last_size).length() > 2. {
            self.fit(rect, &tiles);
        }
        let input_allowed =
            ui.memory(|m| m.top_modal_layer().is_none()) && !egui::Popup::is_any_open(ui.ctx());
        let dragging = egui::DragAndDrop::payload::<library::Drag>(ui.ctx());
        if input_allowed && dragging.is_none() {
            self.camera.handle_interaction(ui, rect, bg);
        }
        let painter = ui.painter().with_clip_rect(rect);
        if let Some(id) = self
            .pending
            .take()
            .filter(|id| graph.nodes.contains_key(id))
        {
            if !tiles.iter().any(|t| t.id == id) {
                let tile = self.placement(rect, &tiles, &id, rect.center());
                self.place(&id, tile.pos);
                tiles.push(tile);
            } else {
                self.select(&id);
            }
            self.keep_in_view(rect, &tiles, &id);
            ui.ctx().request_repaint();
        }

        let mut preview = None;
        if let (Some(payload), Some(at)) = (dragging, ui.input(|i| i.pointer.interact_pos())) {
            let id = &payload.0;
            if let Some(node) = graph.nodes.get(id).filter(|_| input_allowed) {
                if rect.contains(at) && ui.clip_rect().contains(at) {
                    let tile = self.placement(rect, &tiles, id, at);
                    if ui.input(|i| i.pointer.primary_released()) {
                        egui::DragAndDrop::take_payload::<library::Drag>(ui.ctx());
                        self.unfold_kind(node.kind);
                        self.place(id, tile.pos);
                        tiles.retain(|t| t.id != *id);
                        tiles.push(tile);
                        self.keep_in_view(rect, &tiles, id);
                        ui.ctx().request_repaint();
                    } else {
                        preview = Some(tile);
                    }
                } else {
                    let floating = ui.ctx().layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        ui.scope_id().with("card_drag"),
                    ));
                    let r = Rect::from_min_size(at + vec2(9., 12.), vec2(216., 118.));
                    floating.rect_filled(r, 10., p.panel);
                    floating.rect_stroke(
                        r,
                        10.,
                        Stroke::new(1.4, p.flow),
                        egui::StrokeKind::Inside,
                    );
                    card(&floating, r, node, false, p, 1., diagram(id));
                }
            }
        }
        self.camera.draw_background(&painter, rect, p);
        if tiles.is_empty() && preview.is_none() {
            let mid = rect.center();
            for (dx, dy) in [(-6., -7.), (4., 0.)] {
                let r = Rect::from_center_size(mid + vec2(dx, dy - 34.), vec2(64., 43.));
                painter.rect_filled(r, 6., p.panel);
                painter.rect_stroke(r, 6., Stroke::new(1.2, p.subtle), egui::StrokeKind::Inside);
                painter.rect_filled(
                    Rect::from_min_size(r.min + vec2(8., 8.), vec2(20., 8.)),
                    3.,
                    p.flow_bg,
                );
                for (y, w) in [(23., 46.), (30., 35.)] {
                    painter.hline(
                        r.left() + 9. ..=r.left() + 9. + w,
                        r.top() + y,
                        Stroke::new(1.5, p.dot),
                    );
                }
            }
            painter.text(
                mid + vec2(0., 15.),
                egui::Align2::CENTER_CENTER,
                if graph.nodes.is_empty() {
                    "新建你的第一张卡片"
                } else {
                    "把卡片拖到这里"
                },
                FontId::proportional(18.),
                p.ink,
            );
            painter.text(
                mid + vec2(0., 43.),
                egui::Align2::CENTER_CENTER,
                if graph.nodes.is_empty() {
                    "先从研究问题或实验观察开始"
                } else {
                    "也可以直接点选左侧的卡片"
                },
                FontId::proportional(13.),
                p.muted,
            );
        }

        let mut open = None;
        let mut bodies = BTreeMap::new();
        let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        canvas.set_clip_rect(painter.clip_rect());
        let z = self.camera.zoom;
        tiles.sort_by_key(|t| self.picked && t.id == self.selected);
        for tile in &mut tiles {
            let r = self.camera.node_rect(rect, tile.pos, tile.size);
            if let Some(&(kind, count)) = stacks.get(&tile.id) {
                let hit = canvas
                    .interact(r, canvas.scope_id().with(("stack", kind)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.clicked() {
                    self.unfold_kind(kind);
                    ui.ctx().request_repaint();
                }
                let stroke = Stroke::new(1.2, if hit.hovered() { p.flow } else { p.line });
                for d in [9., 4.5, 0.] {
                    let outline = r.translate(vec2(d, d) * z);
                    painter.rect_filled(outline, 9., p.panel);
                    painter.rect_stroke(outline, 9., stroke, egui::StrokeKind::Inside);
                }
                painter.text(
                    r.center() - vec2(0., 11. * z),
                    egui::Align2::CENTER_CENTER,
                    format!(
                        "{} · {count} 张",
                        if kind == Kind::MethodMap {
                            "框架与流程"
                        } else {
                            category(kind)
                        }
                    ),
                    FontId::proportional(16. * z),
                    p.ink,
                );
                painter.text(
                    r.center() + vec2(0., 14. * z),
                    egui::Align2::CENTER_CENTER,
                    "点击展开",
                    FontId::proportional(13. * z),
                    p.flow,
                );
                continue;
            }
            let hit = canvas
                .interact(r, canvas.scope_id().with(&tile.id), Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "{}\n单击写笔记，双击进子卡，右键查看关联",
                    library::title(&graph.nodes[&tile.id])
                ));
            if hit.clicked() || hit.secondary_clicked() || hit.drag_started() {
                self.select(&tile.id);
            }
            hit.context_menu(|menu|{
                menu.set_min_width(152.);
                let node=&graph.nodes[&tile.id];
                if menu.button("进入子卡片").clicked(){self.card_request=Some((tile.id.clone(),true));menu.close();}
                use crate::views::graph_canvas as canvas;
                if menu.button("详情与笔记").clicked(){canvas::request(menu,canvas::Inspect::Read(tile.id.clone()));menu.close();}
                canvas::related(menu,db,space,vec![tile.id.clone()]);
                if menu.button(if node.kind==Kind::Experiment {"查看实验结果"} else {"打开原始资料"}).clicked(){
                    open=Some(tile.id.clone());menu.close();
                }
                if menu.button("以此为中心").on_hover_text("只展开这张卡的直接联系").clicked(){
                    self.explore(&tile.id);
                    menu.close();
                }
                if edit::can_link(node.kind) && menu.button("连接已有卡片").clicked(){
                    self.draft=Some(edit::Draft::link(&tile.id));
                    menu.close();
                }
                if menu.button("复制标题").clicked(){
                    menu.ctx().copy_text(library::title(node).to_string());
                    menu.close();
                }
                if self.center!=tile.id {
                    menu.separator();
                    if menu.button("移出画布").on_hover_text("原始卡片及关联仍保存在卡片库").clicked(){
                        self.select(&tile.id);
                        self.remove(graph);
                        menu.close();
                    }
                }
            });
            if hit.clicked() && !hit.double_clicked(){
                crate::views::graph_canvas::preview(ui,tile.id.clone());
            }
            if hit.double_clicked() {
                crate::views::graph_canvas::request(ui,crate::views::graph_canvas::Inspect::Close);
                self.card_request=Some((tile.id.clone(),true));
            }
            if hit.dragged() {
                let d = hit.drag_delta() / z;
                tile.pos.x += d.x;
                tile.pos.y += d.y;
                self.place(&tile.id, tile.pos);
            }
            bodies.insert(
                tile.id.clone(),
                (self.camera.node_rect(rect, tile.pos, tile.size), hit),
            );
        }
        if self.show_lines {
            for (a, b) in graph.edges.keys() {
                if let (Some((start, h1)), Some((end, h2))) = (bodies.get(a), bodies.get(b)) {
                    let hot = (self.picked && (self.selected == *a || self.selected == *b))
                        || h1.hovered()
                        || h2.hovered();
                    wire(
                        &painter,
                        *start,
                        *end,
                        if hot { p.flow } else { p.subtle },
                        z,
                    );
                }
            }
        }
        for t in &tiles {
            let Some((r, hit)) = bodies.get(&t.id) else {
                continue;
            };
            let draw = super::super::graph_canvas::paint_interactive_card(
                &painter,
                *r,
                z,
                self.picked && t.id == self.selected,
                hit.hovered(),
                hit.dragged(),
                p,
            );
            card(
                &painter,
                draw,
                &graph.nodes[&t.id],
                self.center == t.id,
                p,
                z,
                diagram(&t.id),
            );
        }
        if let Some(t) = preview {
            let r = self.camera.node_rect(rect, t.pos, t.size);
            for area in [rect, r] {
                if area == r {
                    painter.rect_filled(area, 10., p.panel);
                }
                painter.rect_stroke(
                    area,
                    10.,
                    Stroke::new(1.6, p.flow),
                    egui::StrokeKind::Inside,
                );
            }
            card(
                &painter,
                r,
                &graph.nodes[&t.id],
                self.center == t.id,
                p,
                z,
                diagram(&t.id),
            );
        }
        open
    }
}
