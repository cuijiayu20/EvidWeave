use crate::theme::{logo, spring, Palette, CARD_RADIUS, HEADING};
use egui::{vec2, Align2, FontId, Rect, Stroke, Ui};
use std::time::{Duration, Instant};

pub struct Splash {
    started: Option<Instant>,
    duration: f32,
}

impl Splash {
    pub fn new(repeat: bool, reduce: bool) -> Self {
        Self {
            started: None,
            duration: if reduce {
                0.0
            } else if repeat {
                0.6
            } else {
                2.0
            },
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> bool {
        if self.duration == 0.0 {
            return false;
        }
        // Reopening the last project can take longer than the short animation.
        let started = self.started.get_or_insert_with(Instant::now);
        let t = started.elapsed().as_secs_f32() / self.duration;
        if t >= 1.0 || ui.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape)) {
            self.duration = 0.0;
            return false;
        }
        Self::paint(ui, t, self.duration < 1.0);
        ui.ctx().request_repaint_after(Duration::from_millis(16));
        true
    }

    pub fn paint(ui: &Ui, t: f32, short: bool) {
        let center = ui.max_rect().center() - vec2(0.0, 18.0);
        let p = ui.painter();
        let colors = Palette::from_ui(ui);
        let (fill, flow, ink) = (colors.panel, colors.flow, colors.ink);
        p.rect_filled(ui.max_rect(), 0.0, fill);
        let close_at = if short { 0.40 } else { 0.70 };
        let spread = spring(t * 2.0) * (1.0 - spring((t - close_at).max(0.0) * 2.0));
        let stops = [
            (-1.0, 0.0),
            (-0.52, -0.52),
            (0.0, 0.10),
            (0.52, -0.35),
            (1.0, 0.05),
        ];
        let positions = stops.map(|(x, y)| center + vec2(x * 128.0, y * 74.0) * spread);
        let lines = ((t - 0.17) / 0.20).clamp(0.0, 1.0);
        let signal = (t - 0.36) / 0.30;
        for (n, pair) in positions.windows(2).enumerate() {
            let progress = (lines * 4.0 - n as f32).clamp(0.0, 1.0);
            if progress > 0.0 {
                p.line_segment(
                    [pair[0], pair[0].lerp(pair[1], progress)],
                    Stroke::new(1.5, flow),
                );
            }
            if !short && (0.0..1.0).contains(&signal) {
                let pulse = (signal * 2.0 - n as f32 * 0.16).rem_euclid(1.0);
                p.circle_filled(pair[0].lerp(pair[1], pulse), 3.5, flow);
            }
        }
        for point in positions {
            let rect = Rect::from_center_size(point, vec2(34.0, 24.0));
            p.rect_filled(rect, CARD_RADIUS, fill);
            p.rect_stroke(
                rect,
                CARD_RADIUS,
                Stroke::new(1.25, flow),
                egui::StrokeKind::Inside,
            );
        }
        let logo_scale = spring((t - close_at - 0.06).max(0.0) * 2.0);
        if logo_scale > 0.0 {
            logo(p, center, 44.0 * logo_scale);
        }
        p.text(
            center + vec2(0.0, 64.0),
            Align2::CENTER_CENTER,
            "EvidWeave",
            FontId::proportional(HEADING),
            ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_rebounds_and_settles_at_target() {
        assert!(spring(0.0).abs() < f32::EPSILON);
        assert!(spring(0.30) > 1.01);
        assert!((spring(1.0) - 1.0).abs() < 0.0001);
        assert_eq!(Splash::new(false, false).duration, 2.0);
        assert_eq!(Splash::new(true, false).duration, 0.6);
        assert_eq!(Splash::new(false, true).duration, 0.0);
    }
}
