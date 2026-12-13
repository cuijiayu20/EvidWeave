//! Shared read-only table: columns sized from their contents, numbers right-aligned,
//! `$...$` formulas rendered inside cells.
use crate::theme::Palette;
use egui::{pos2, vec2, Align, FontId, Layout, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};

const PAD_X: f32 = 10.;
const PAD_Y: f32 = 6.;

fn numeric(s: &str) -> bool {
    let t = s.trim().trim_end_matches('%').trim_end_matches("pp").trim_end_matches("个百分点").trim();
    let t = t.trim_start_matches(['+', '−', '-', '±']);
    !t.is_empty() && t.parse::<f64>().is_ok()
}

/// Draws `rows` with the first row as header. Returns the clicked link cell.
pub fn show(ui: &mut Ui, rows: &[Vec<String>], link: &dyn Fn(usize, usize) -> bool, size: f32) -> Option<(usize, usize)> {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    if n == 0 {
        return None;
    }
    let p = Palette::from_ui(ui);
    let font = FontId::proportional(size);
    let painter = ui.painter().clone();
    let natural: Vec<f32> = (0..n)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|s| {
                    let w = s.lines()
                        .map(|l| painter.layout_no_wrap(l.to_owned(), font.clone(), p.ink).size().x)
                        .fold(0f32, f32::max);
                    w + 2. * PAD_X + 2.
                })
                .fold(48f32, f32::max)
                .min(420.)
        })
        .collect();
    let right: Vec<bool> = (0..n)
        .map(|c| {
            let mut body = rows.iter().skip(1).filter_map(|r| r.get(c)).map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "—").peekable();
            body.peek().is_some() && body.all(numeric)
        })
        .collect();
    let avail = ui.available_width().max(120.);
    let mut widths = natural.clone();
    let total: f32 = widths.iter().sum();
    if total > avail {
        // Numbers keep their width; text columns shrink and wrap.
        let fixed: f32 = (0..n).filter(|&c| right[c]).map(|c| widths[c]).sum();
        let flex = total - fixed;
        let room = (avail - fixed).max(0.);
        if flex > 0. {
            for c in (0..n).filter(|&c| !right[c]) {
                widths[c] = (widths[c] * room / flex).max(110.).min(natural[c]);
            }
        }
    }
    let total: f32 = widths.iter().sum();
    let mut clicked = None;
    egui::ScrollArea::horizontal()
        .id_salt(ui.next_auto_id())
        .auto_shrink([true, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let left = ui.cursor().left();
            let top0 = ui.cursor().top();
            let mut bottoms = vec![];
            for (i, row) in rows.iter().enumerate() {
                let top = ui.cursor().top();
                let bg = ui.painter().add(Shape::Noop);
                let mut h = 0f32;
                let mut x = left;
                for c in 0..n {
                    let s = row.get(c).map(String::as_str).unwrap_or("");
                    let inner = Rect::from_min_size(pos2(x + PAD_X, top + PAD_Y), vec2((widths[c] - 2. * PAD_X).max(8.), 10_000.));
                    let align = if right[c] && i > 0 { Align::Max } else { Align::Min };
                    let mut cell = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(align)));
                    cell.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let is_link = i > 0 && link(i, c);
                    if crate::math::contains_math(s) {
                        crate::math::show_rich_math_text(&mut cell, s, size);
                    } else {
                        let t = RichText::new(s).size(size);
                        let t = if i == 0 { t.strong() } else if is_link { t.color(p.flow) } else { t.color(p.ink) };
                        if is_link {
                            if cell.add(egui::Button::new(t).frame(false).wrap()).clicked() {
                                clicked = Some((i, c));
                            }
                        } else {
                            cell.add(egui::Label::new(t).wrap());
                        }
                    }
                    h = h.max(cell.min_rect().height());
                    x += widths[c];
                }
                let rect = Rect::from_min_size(pos2(left, top), vec2(total, h + 2. * PAD_Y));
                let fill = if i == 0 { p.raised } else if i % 2 == 0 { p.panel } else { p.bg };
                ui.painter().set(bg, Shape::rect_filled(rect, 0, fill));
                ui.allocate_rect(rect, Sense::hover());
                bottoms.push(rect.bottom());
            }
            let bottom = bottoms.last().copied().unwrap_or(top0);
            let frame = Rect::from_min_max(pos2(left, top0), pos2(left + total, bottom));
            let stroke = Stroke::new(1., p.line);
            let paint = ui.painter();
            for (i, y) in bottoms.iter().enumerate().take(bottoms.len().saturating_sub(1)) {
                paint.hline(frame.x_range(), *y, if i == 0 { Stroke::new(1., p.border_strong) } else { stroke });
            }
            let mut x = left;
            for w in &widths[..n - 1] {
                x += w;
                paint.vline(x, frame.y_range(), stroke);
            }
            paint.rect_stroke(frame, 0, stroke, egui::StrokeKind::Inside);
        });
    clicked
}
