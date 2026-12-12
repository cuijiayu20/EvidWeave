//! 无限画布相机与通用交互辅助（供「绘制方法流程」与「管理基线版本」复用）：
//! 支持无限平移、双指/滚轮缩放、适应画布、点阵背景、悬浮缩放条。

use crate::theme::{self, Palette};
use egui::{
    pos2, vec2, CornerRadius, Frame, Pos2, Rect, Response, RichText, Stroke, Ui, Vec2,
};
use rc_core::Pos;

#[derive(Clone, Debug)]
pub struct GraphCamera {
    pub offset: Vec2,
    pub zoom: f32,
    pub needs_fit: bool,
}

impl Default for GraphCamera {
    fn default() -> Self {
        Self {
            offset: vec2(32.0, 32.0),
            zoom: 1.0,
            needs_fit: true,
        }
    }
}

impl GraphCamera {
    pub fn request_fit(&mut self) {
        self.needs_fit = true;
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
        Rect::from_min_size(self.world_to_screen(canvas_rect, pos), world_size * self.zoom)
    }

    pub fn fit_nodes(&mut self, canvas_rect: Rect, nodes: &[(Pos, Vec2)]) {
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
        let pad = 48.0;
        let avail_w = (canvas_rect.width() - pad * 2.0).max(120.0);
        let avail_h = (canvas_rect.height() - pad * 2.0).max(80.0);
        let z = (avail_w / content_w).min(avail_h / content_h).clamp(0.55, 1.15);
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
        painter.rect_filled(rect, CornerRadius::same(10), palette.bg);
        let step = (24.0 * self.zoom).max(12.0);
        let start_x = rect.min.x + self.offset.x.rem_euclid(step);
        let start_y = rect.min.y + self.offset.y.rem_euclid(step);
        let mut y = start_y;
        while y < rect.max.y {
            let mut x = start_x;
            while x < rect.max.x {
                painter.circle_filled(pos2(x, y), 1.1, palette.dot);
                x += step;
            }
            y += step;
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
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
        let bar_rect = Rect::from_min_size(
            pos2(canvas_rect.max.x - 224.0, canvas_rect.max.y - 38.0),
            vec2(216.0, 30.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
        Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(1.0, palette.line))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(&mut child, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui
                        .small_button("−")
                        .on_hover_text("缩小画布")
                        .clicked()
                    {
                        self.zoom_around_center(canvas_rect, 0.85);
                    }
                    ui.label(
                        RichText::new(format!("{:.0}%", self.zoom * 100.0))
                            .monospace()
                            .size(theme::CAPTION)
                            .color(palette.muted),
                    );
                    if ui
                        .small_button("＋")
                        .on_hover_text("放大画布")
                        .clicked()
                    {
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
    theme::card_elevated(painter, rect, zoom, selected, lift, dragging, reduce, palette)
}
