//! 无限画布相机与通用交互辅助（供「绘制方法流程」与「管理基线版本」复用）：
//! 支持无限平移、双指/滚轮缩放、适应画布、点阵背景、悬浮缩放条。

use crate::theme::{self, Palette};
use egui::{
    pos2, vec2, CornerRadius, FontId, Frame, Pos2, Rect, Response, RichText, Stroke, Ui, Vec2,
};
use rc_core::Pos;

#[derive(Clone, Debug)]
pub struct GraphCamera {
    pub offset: Vec2,
    pub zoom: f32,
    pending_inspector: Option<f64>,
    needs_fit: bool,
    last_width: f32,
}

impl Default for GraphCamera {
    fn default() -> Self {
        Self {
            offset: vec2(32.0, 32.0),
            zoom: 1.0,
            pending_inspector: None,
            needs_fit: true,
            last_width: 0.,
        }
    }
}

impl GraphCamera {
    pub fn request_fit(&mut self) {
        self.pending_inspector = None;
        self.needs_fit = true;
    }

    // 首次点击不挤动画布，否则第二次点击会落在已经移开的模块旁边。
    pub fn inspect(&mut self, ui: &Ui, can_enter: bool, visible: &mut bool) {
        if can_enter && !*visible {
            let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
            self.pending_inspector = Some(ui.input(|i| i.time) + delay);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(delay));
        } else {
            self.pending_inspector = None;
            *visible = true;
        }
    }

    pub fn update_inspector(&mut self, ui: &Ui, visible: &mut bool) {
        if self
            .pending_inspector
            .is_some_and(|at| ui.input(|i| i.time >= at))
        {
            self.pending_inspector = None;
            *visible = true;
        }
    }

    pub fn needs_fit(&self, rect: Rect) -> bool {
        self.needs_fit || (self.last_width - rect.width()).abs() > 2.0
    }

    pub fn world_to_screen(&self, canvas_rect: Rect, p: Pos) -> Pos2 {
        canvas_rect.min + self.offset + vec2(p.x * self.zoom, p.y * self.zoom)
    }

    #[allow(dead_code)]
    pub fn screen_to_world(&self, canvas_rect: Rect, screen: Pos2) -> Pos {
        let rel = (screen - canvas_rect.min - self.offset) / self.zoom.max(0.1);
        Pos::new(rel.x, rel.y)
    }

    pub fn node_rect(&self, canvas_rect: Rect, pos: Pos, world_size: Vec2) -> Rect {
        Rect::from_min_size(
            self.world_to_screen(canvas_rect, pos),
            world_size * self.zoom,
        )
    }

    pub fn fit_nodes(&mut self, canvas_rect: Rect, nodes: &[(Pos, Vec2)]) {
        self.last_width = canvas_rect.width();
        self.needs_fit = false;
        if canvas_rect.width() < 40.0 || canvas_rect.height() < 40.0 {
            return;
        }
        if nodes.is_empty() {
            self.zoom = 1.0;
            self.offset = vec2(36.0, 36.0);
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (p, sz) in nodes {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x + sz.x);
            max_y = max_y.max(p.y + sz.y);
        }
        let content_w = (max_x - min_x).max(120.0);
        let content_h = (max_y - min_y).max(80.0);
        let pad = 32.0;
        let avail_w = (canvas_rect.width() - pad * 2.0).max(120.0);
        let avail_h = (canvas_rect.height() - pad * 2.0).max(80.0);
        let z = (avail_w / content_w)
            .min(avail_h / content_h)
            .clamp(0.4, 1.15);
        self.zoom = z;
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        self.offset = vec2(
            canvas_rect.width() * 0.5 - cx * z,
            canvas_rect.height() * 0.5 - cy * z,
        );
    }

    /// 处理画布拖拽平移、触控板双指平移与缩放。
    pub fn handle_interaction(&mut self, ui: &Ui, canvas_rect: Rect, bg_resp: &Response) {
        if bg_resp.dragged() {
            self.offset += bg_resp.drag_delta();
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if bg_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
            if canvas_rect.contains(pointer) {
                let (zoom_delta, scroll_delta, ctrl_or_cmd) = ui.input(|i| {
                    (
                        i.zoom_delta(),
                        i.smooth_scroll_delta,
                        i.modifiers.ctrl || i.modifiers.command,
                    )
                });
                let factor = if (zoom_delta - 1.0).abs() > 0.001 {
                    Some(zoom_delta)
                } else if ctrl_or_cmd && scroll_delta.y.abs() > 0.5 {
                    Some((1.0 + scroll_delta.y * 0.003).clamp(0.85, 1.15))
                } else {
                    None
                };
                if let Some(f) = factor {
                    let old_z = self.zoom;
                    let new_z = (old_z * f).clamp(0.4, 2.2);
                    let world_under = (pointer - canvas_rect.min - self.offset) / old_z;
                    self.zoom = new_z;
                    self.offset = (pointer - canvas_rect.min) - world_under * new_z;
                } else if scroll_delta.length_sq() > 0.1 {
                    self.offset += scroll_delta;
                }
            }
        }
    }

    pub fn draw_background(&self, painter: &egui::Painter, rect: Rect, palette: &Palette) {
        painter.rect_filled(rect, CornerRadius::same(theme::CARD_RADIUS), palette.panel);
        let step = (24.0 * self.zoom).max(12.0);
        let start_x = rect.min.x + self.offset.x.rem_euclid(step);
        let start_y = rect.min.y + self.offset.y.rem_euclid(step);
        let mut y = start_y;
        while y < rect.max.y {
            let mut x = start_x;
            while x < rect.max.x {
                painter.circle_filled(pos2(x, y), 1.05, palette.dot);
                x += step;
            }
            y += step;
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(theme::CARD_RADIUS),
            Stroke::new(1.0, palette.line),
            egui::StrokeKind::Inside,
        );
    }

    /// 画布右下角悬浮控制条：缩小 / 缩放百分比 / 放大 / 适应画布。
    pub fn show_controls(
        &mut self,
        ui: &mut Ui,
        canvas_rect: Rect,
        nodes: &[(Pos, Vec2)],
        palette: &Palette,
    ) {
        let dark = ui.visuals().dark_mode;
        let bar_rect = Rect::from_min_size(
            pos2(canvas_rect.max.x - 228.0, canvas_rect.max.y - 40.0),
            vec2(220.0, 32.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
        Frame::new()
            .fill(palette.raised)
            .stroke(Stroke::new(1.0, palette.border_strong))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::symmetric(7, 3))
            .shadow(egui::epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: egui::Color32::from_black_alpha(if dark { 52 } else { 18 }),
            })
            .show(&mut child, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.small_button("−").on_hover_text("缩小画布").clicked() {
                        self.zoom_around_center(canvas_rect, 0.85);
                    }
                    ui.label(
                        RichText::new(format!("{:.0}%", self.zoom * 100.0))
                            .monospace()
                            .size(theme::CAPTION)
                            .color(palette.muted),
                    );
                    if ui.small_button("＋").on_hover_text("放大画布").clicked() {
                        self.zoom_around_center(canvas_rect, 1.18);
                    }
                    ui.separator();
                    if ui
                        .small_button("适应画布")
                        .on_hover_text("自动缩放并居中当前层全部节点")
                        .clicked()
                    {
                        self.fit_nodes(canvas_rect, nodes);
                    }
                });
            });
    }

    fn zoom_around_center(&mut self, canvas_rect: Rect, factor: f32) {
        let center = canvas_rect.center();
        let old_z = self.zoom;
        let new_z = (old_z * factor).clamp(0.4, 2.2);
        let world_c = (center - canvas_rect.min - self.offset) / old_z;
        self.zoom = new_z;
        self.offset = (center - canvas_rect.min) - world_c * new_z;
    }
}

/// 绘制交互卡片的悬停轻微抬起效果（复用 M3 卡片浮动风格）。
pub fn paint_interactive_card(
    painter: &egui::Painter,
    rect: Rect,
    zoom: f32,
    selected: bool,
    hovered: bool,
    dragging: bool,
    palette: &Palette,
) -> Rect {
    let reduce = crate::settings::reduce_motion();
    let lift = if dragging {
        1.0
    } else if hovered {
        0.9
    } else {
        0.0
    };
    theme::card_elevated(
        painter, rect, zoom, selected, lift, dragging, reduce, palette,
    )
}

pub(super) fn column_widths(ui: &Ui, left: bool, right: bool) -> (f32, f32, f32) {
    let total = ui.available_width();
    let list = if left { 194.0 } else { 0.0 };
    let details = if right {
        (total * 0.46).min(320.0)
    } else {
        0.0
    };
    let gap = ui.spacing().item_spacing.x * 2.0 + 8.0;
    let gaps = gap * (usize::from(left) + usize::from(right)) as f32;
    (list, (total - list - details - gaps).max(145.0), details)
}

pub(super) fn footer_clicked(hit: &Response, r: Rect) -> bool {
    hit.clicked()
        && hit
            .interact_pointer_pos()
            .is_some_and(|pos| pos.y >= r.bottom() - r.height() * 0.36)
}

/// 只绘制名称与操作提示。两行名称和单行说明使用独立的裁切范围。
pub(super) fn paint_node_text(
    painter: &egui::Painter,
    r: Rect,
    z: f32,
    title: &str,
    hint: &str,
    ink: egui::Color32,
    accent: egui::Color32,
) {
    let content = r.shrink2(vec2(12.0, 6.0) * z);
    let split = content.bottom() - 21.0 * z;
    let mut name = content;
    name.max.y = split;
    let mut footer = content;
    footer.min.y = split;
    for (area, text, font_size, max_rows, color) in
        [(name, title, 15.0, 2, ink), (footer, hint, 12.0, 1, accent)]
    {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = area.width();
        job.wrap.max_rows = max_rows;
        job.wrap.break_anywhere = true;
        job.append(
            &text.replace(['\r', '\n'], " "),
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(font_size * z),
                color,
                ..Default::default()
            },
        );
        let galley = painter.layout_job(job);
        let pos = pos2(area.left(), area.center().y - galley.size().y * 0.5);
        painter.with_clip_rect(area).galley(pos, galley, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_text_scales_and_stays_inside_its_lane() {
        for z in [0.4, 1.0, 2.2] {
            let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(174., 74.) * z);
            let mut output = egui::Context::default().run_ui(Default::default(), |ui| {
                paint_node_text(
                    ui.painter(),
                    rect,
                    z,
                    &"long_name_中文模块".repeat(12),
                    &"a".repeat(128),
                    egui::Color32::WHITE,
                    egui::Color32::GRAY,
                );
            });
            output.textures_delta.clear();
            let mut count = 0;
            for shape in output.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    let size = if count == 0 { 15.0 } else { 12.0 };
                    assert!(rect.contains_rect(shape.clip_rect));
                    assert_eq!(t.galley.job.sections[0].format.font_id.size, size * z);
                    assert!(t.galley.elided);
                    assert!(t.galley.rows.len() <= 2 - count);
                    count += 1;
                }
            }
            assert_eq!(count, 2);
        }
    }
}

/// Graph clicks never change the canvas geometry during the double-click interval.
#[derive(Clone)]
pub(crate) enum Inspect {
    Read(String),
    Edit(String),
    Dive(String),
    Close,
}
fn inspect_id() -> egui::Id {
    egui::Id::unique("graph-article")
}
fn timer_id() -> egui::Id {
    egui::Id::unique("graph-article-timer")
}
pub(crate) fn request(ui: &Ui, action: Inspect) {
    ui.ctx().data_mut(|d| {
        d.remove::<(String, f64)>(timer_id());
        d.insert_temp(inspect_id(), action);
    });
    ui.ctx().request_repaint();
}
pub(crate) fn preview(ui: &Ui, id: String) {
    let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
    let until = ui.input(|i| i.time) + delay;
    ui.ctx()
        .data_mut(|d| d.insert_temp(timer_id(), (id, until)));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(delay));
}
pub(crate) fn take_request(ui: &Ui) -> Option<Inspect> {
    let (time, pressed) =
        ui.input(|i| (i.time, i.pointer.any_pressed() && !i.pointer.any_released()));
    ui.ctx().data_mut(|d| {
        let x = d.get_temp::<Inspect>(inspect_id());
        d.remove::<Inspect>(inspect_id());
        if pressed {
            d.remove::<(String, f64)>(timer_id());
        }
        if x.is_some() {
            return x;
        }
        if let Some((id, until)) = d.get_temp::<(String, f64)>(timer_id()) {
            if time >= until {
                d.remove::<(String, f64)>(timer_id());
                return Some(Inspect::Read(id));
            }
        }
        None
    })
}
pub(crate) fn related(ui: &mut Ui, db: &rc_core::Db, space: &rc_core::Db, ids: Vec<String>) {
    ui.menu_button("关联记录", |ui| {
        let Some(project) = db.project.as_ref() else {
            return;
        };
        let graph = rc_core::studio::Library::new(db, space, &project.studio);
        let rows = graph.linked(db, &ids);
        ui.set_width(300.);
        if rows.is_empty() {
            ui.weak("暂无直接关联");
        }
        egui::ScrollArea::vertical()
            .max_height(340.)
            .show(ui, |ui| {
                for (id, links) in rows {
                    let Some(c) = graph.find(&id) else { continue };
                    if ui
                        .add(
                            egui::Button::new(format!("{} · {}", c.label, c.title))
                                .frame(false)
                                .truncate(),
                        )
                        .on_hover_text(format!(
                            "{}\n{}",
                            c.title,
                            links.into_iter().collect::<Vec<_>>().join(" · ")
                        ))
                        .clicked()
                    {
                        request(ui, Inspect::Read(id));
                        ui.close();
                    }
                }
            });
    });
}
pub(crate) fn node_menu(ui: &mut Ui, db: &rc_core::Db, space: &rc_core::Db, id: &str) -> u8 {
    let mut choice = 0;
    if ui.button("查看详情").clicked() {
        request(ui, Inspect::Read(id.into()));
        ui.close();
    }
    if ui.button("写笔记").clicked() {
        request(ui, Inspect::Edit(id.into()));
        ui.close();
    }
    if ui.button("进入子画布").clicked() {
        choice = 1;
        ui.close();
    }
    related(ui, db, space, vec![id.into()]);
    ui.separator();
    if ui.button("编辑结构与映射…").clicked() {
        choice = 2;
        request(ui, Inspect::Close);
        ui.close();
    }
    choice
}
pub(crate) fn hint(db: &rc_core::Db, id: &str, base: String) -> String {
    if let Some((k, v)) = db
        .project
        .as_ref()
        .and_then(|p| p.studio.documents.get(id))
        .and_then(|d| d.properties.iter().find(|(_, v)| !v.is_empty()))
    {
        return format!("{base} · {k} {v}");
    }
    base
}

#[derive(Clone)]
pub(crate) enum Wiring {
    New(String, String),
    Remove(String),
    Move(String, String),
}
pub(crate) fn port_at(r: Rect, index: usize, count: usize) -> Pos2 {
    pos2(
        r.left(),
        r.center().y
            + (index as f32 - (count as f32 - 1.) / 2.)
                * (r.height() / (count + 1) as f32).min(22.),
    )
}
/// Each input has its own stable handle, even when several lines share a target.
/// Dragging off the graph or pressing Esc cancels without touching the model.
pub(crate) fn wire_handles(
    ui: &Ui,
    area: Rect,
    boxes: &std::collections::BTreeMap<String, Rect>,
    links: &[(String, String, String)],
    outputs: bool,
) -> Option<Wiring> {
    let mut change = None;
    let p = Palette::from_ui(ui);
    let painter = ui.painter_at(area);
    let mouse = ui.input(|i| i.pointer.interact_pos());
    let cancel = ui.make_persistent_id("port-drag-cancel");
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(cancel, true));
    }
    for (key, r) in boxes {
        let inputs = links
            .iter()
            .filter(|(_, _, dst)| dst == key)
            .collect::<Vec<_>>();
        let mut draw = |at: Pos2, edge: Option<&(String, String, String)>| {
            if !area.contains(at) {
                return;
            }
            let id = ui.scope_id().with(("socket", key, edge.map(|e| &e.0)));
            let h = ui.interact(
                Rect::from_center_size(at, vec2(17., 17.)).intersect(area),
                id,
                egui::Sense::click_and_drag(),
            );
            let hot = h.hovered() || h.dragged();
            let color = if edge.is_some() { p.hyp } else { p.flow };
            painter.circle_filled(at, if hot { 7. } else { 5. }, color);
            painter.circle_filled(at, 2.5, p.panel);
            if h.drag_started() {
                ui.data_mut(|d| d.insert_temp(cancel, false));
            }
            if let Some(e) = edge {
                if h.clicked()
                    && ui.input(|i| {
                        (i.modifiers.command || i.modifiers.ctrl)
                            && i.modifiers.alt
                            && !i.modifiers.shift
                    })
                {
                    change = Some(Wiring::Remove(e.0.clone()));
                }
                h.context_menu(|ui| {
                    if ui.button("断开这条线").clicked() {
                        change = Some(Wiring::Remove(e.0.clone()));
                        ui.close();
                    }
                });
            }
            if !ui.data(|d| d.get_temp::<bool>(cancel).unwrap_or(false)) {
                if let Some(m) = mouse.filter(|m| area.contains(*m)) {
                    let target = boxes.iter().find(|(_, b)| b.expand(6.).contains(m));
                    if h.dragged() {
                        let origin = edge
                            .and_then(|e| boxes.get(&e.1))
                            .map(Rect::right_center)
                            .unwrap_or(at);
                        painter.line_segment([origin, m], Stroke::new(2., color));
                        if edge.is_some() && target.is_none() {
                            painter.text(
                                m + vec2(0., -14.),
                                egui::Align2::CENTER_BOTTOM,
                                "松开断线 · Esc 取消",
                                FontId::proportional(13.),
                                p.warn,
                            );
                        }
                    }
                    if h.drag_stopped() {
                        match (edge, target) {
                            (None, Some((to, _))) if to != key => {
                                change = Some(Wiring::New(key.clone(), to.clone()))
                            }
                            (Some(e), None) => change = Some(Wiring::Remove(e.0.clone())),
                            (Some(e), Some((to, _))) if outputs && to != key && to != &e.1 => {
                                change = Some(Wiring::Move(e.0.clone(), to.clone()))
                            }
                            _ => {}
                        }
                    }
                }
            }
            h.on_hover_cursor(egui::CursorIcon::Crosshair)
                .on_hover_text(if edge.is_some() {
                    "拖到空白处断线 · ⌘⌥ 单击断线"
                } else {
                    "拖到另一张卡片连接"
                });
        };
        if outputs {
            draw(r.right_center(), None);
        }
        for (i, e) in inputs.iter().enumerate() {
            draw(port_at(*r, i, inputs.len()), Some(*e));
        }
    }
    change
}
