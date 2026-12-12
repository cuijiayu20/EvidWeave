//! 比较总览、评测详情和运行表共享同一数轴规则。
use crate::theme::Palette;
use egui::{pos2, vec2, Color32, Rect, Stroke, Ui};

pub(super) fn series_colors(ui: &Ui) -> [Color32; 2] {
    if ui.visuals().dark_mode {
        [
            Color32::from_rgb(133, 161, 255),
            Color32::from_rgb(67, 207, 177),
        ]
    } else {
        [
            Color32::from_rgb(85, 110, 216),
            Color32::from_rgb(16, 147, 128),
        ]
    }
}

// A shared zero baseline per metric, also for losses and signed scores.
#[derive(Clone, Copy)]
pub(super) struct Scale {
    min: f64,
    max: f64,
}
impl Scale {
    pub(super) fn new(unit: &str, values: impl Iterator<Item = f64>) -> Self {
        let end: f64 = match unit {
            "percent" => 100.,
            "fraction" => 1.,
            _ => 0.,
        };
        let (min, max) = values
            .filter(|n| n.is_finite())
            .fold((0_f64, end), |(a, b), v| (a.min(v), b.max(v)));
        Self {
            min,
            max: if min == max { 1. } else { max },
        }
    }
    fn x(self, value: f64) -> f32 {
        let magnitude = self.max.abs().max(self.min.abs());
        let lo = self.min / magnitude;
        ((value / magnitude - lo) / (self.max / magnitude - lo)).clamp(0., 1.) as f32
    }

    pub(super) fn paint(self, ui: &Ui, rect: Rect, value: f64, color: Color32) {
        if !value.is_finite() || rect.width() <= 0. {
            return;
        }
        let p = Palette::from_ui(ui);
        let painter = ui.painter().with_clip_rect(rect.expand(2.));
        let radius = rect.height() / 2.;
        painter.rect_filled(rect, radius, p.line.gamma_multiply(0.62));
        let base = rect.left() + rect.width() * self.x(0.);
        let point = rect.left() + rect.width() * self.x(value);
        if point != base {
            painter.rect_filled(
                Rect::from_two_pos(pos2(base, rect.top()), pos2(point, rect.bottom())),
                radius,
                color,
            );
        }
        if self.min < 0. {
            painter.vline(base, rect.y_range().expand(1.), Stroke::new(1., p.muted));
        }
    }

    pub(super) fn mini(self, ui: &mut Ui, value: f64) {
        let (rect, _) = ui.allocate_exact_size(vec2(104., 5.), egui::Sense::hover());
        self.paint(ui, rect, value, series_colors(ui)[0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scales_keep_zero_and_make_percentage_axes_consistent() {
        let a = Scale::new("percent", [10., 13.].into_iter());
        let b = Scale::new("fraction", [0.1, 0.86].into_iter());
        assert_eq!(a.x(10.), b.x(0.1));
        assert_eq!(a.x(10.), 0.1);
        let signed = Scale::new("", [-2., 6.].into_iter());
        assert_eq!((signed.x(-2.), signed.x(0.), signed.x(6.)), (0., 0.25, 1.));
        assert_eq!(Scale::new("", [0., 0.].into_iter()).x(0.), 0.);
        assert_eq!(Scale::new("", [-f64::MAX, f64::MAX].into_iter()).x(0.), 0.5);
    }
}
