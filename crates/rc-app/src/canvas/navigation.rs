//! 下钻和返回共用同一副父层视图；卡片原位也是子层相机的起点或终点。
use super::{data, paint, CARD_SIZE};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Painter, Pos2, Rect, Vec2};
use rc_core::{Card, Db, ModelKind, Pos};

pub(super) const DURATION: f64 = 0.24;

#[derive(Clone, Copy, Default)]
pub(super) struct Camera {
    pub offset: Vec2,
    pub zoom: f32,
}

impl Camera {
    pub fn fit<'a>(bounds: Rect, cards: impl IntoIterator<Item = &'a Card>) -> Self {
        let bbox = cards.into_iter().fold(Rect::NOTHING, |bbox, card| {
            bbox.union(Rect::from_min_size(pos2(card.pos.x, card.pos.y), CARD_SIZE))
        });
        if !bbox.is_finite() {
            return Self {
                offset: vec2(24., 34.),
                zoom: 1.,
            };
        }
        let zoom = ((bounds.width() - 28.) / bbox.width())
            .min((bounds.height() - 38.) / bbox.height())
            .clamp(0.25, 1.);
        Self {
            offset: bounds.size() * 0.5 - bbox.center().to_vec2() * zoom,
            zoom,
        }
    }

    pub fn rect(self, bounds: Rect, position: Pos) -> Rect {
        Rect::from_min_size(
            bounds.min + self.offset + vec2(position.x, position.y) * self.zoom,
            CARD_SIZE * self.zoom,
        )
    }

    /// 将整层映射到动画中的可见矩形，横纵用同一缩放，端口和点击区域保持重合。
    pub fn inside(self, bounds: Rect, visible: Rect) -> Self {
        if visible == bounds {
            return self;
        }
        let scale = (visible.width() / bounds.width()).min(visible.height() / bounds.height());
        Self {
            zoom: self.zoom * scale,
            offset: visible.center() - bounds.min + (self.offset - bounds.size() * 0.5) * scale,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ParentView {
    pub camera: Camera,
    pub origin: Pos2,
}

pub(super) struct Transition {
    pub parent: String,
    pub branch: String,
    pub outer: ParentView,
    pub initial: f32,
    pub returning: bool,
    pub start: f64,
}

impl Transition {
    pub fn progress(&self, time: f64) -> f32 {
        let elapsed = (time - self.start).clamp(0., DURATION);
        let t = if elapsed >= DURATION {
            1.
        } else {
            theme::spring(elapsed as f32).clamp(0., 1.)
        };
        let end = if self.returning { 0. } else { 1. };
        egui::lerp(self.initial..=end, t)
    }

    fn outer_bounds(&self, bounds: Rect) -> Rect {
        Rect::from_min_size(self.outer.origin, bounds.size())
    }

    pub fn viewport(&self, bounds: Rect, card: &Card, time: f64) -> Rect {
        let source = self.outer.camera.rect(self.outer_bounds(bounds), card.pos);
        source.lerp_towards(&bounds, self.progress(time))
    }

    pub fn paint_parent(
        &self,
        painter: &Painter,
        bounds: Rect,
        db: &Db,
        kind: ModelKind,
        palette: &Palette,
        phase: f32,
    ) {
        let camera = self.outer.camera;
        let outer_bounds = self.outer_bounds(bounds);
        paint::background(
            painter,
            bounds,
            outer_bounds.min + camera.offset,
            camera.zoom,
            palette,
        );
        let Some(parent) = db.cards.get(&self.parent) else {
            return;
        };
        for edge in db.edges_in(&parent.model_id) {
            let (Some(a), Some(b)) = (
                data::displayed(db, &edge.from.card, &parent.id),
                data::displayed(db, &edge.to.card, &parent.id),
            ) else {
                continue;
            };
            if a.id != b.id {
                let (a, b) = (
                    camera.rect(outer_bounds, a.pos),
                    camera.rect(outer_bounds, b.pos),
                );
                if bounds.intersects(a.union(b).expand(80.)) {
                    paint::wire(
                        painter,
                        a,
                        b,
                        edge.style,
                        edge.label.as_deref(),
                        phase,
                        false,
                        camera.zoom,
                        palette,
                    );
                }
            }
        }
        for card in db.children(&parent.id) {
            let rect = camera.rect(outer_bounds, card.pos);
            if bounds.intersects(rect) {
                paint::node(painter, rect, card, db, kind, false, false, camera.zoom, palette);
            }
        }
    }
}
