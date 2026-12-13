//! Per-view playback state. The backend computes the order, values and adjoints.
use super::*;
use api::flow::{Flow, Op};
#[derive(Clone, Default)]
struct Player {
    step: usize,
    playing: bool,
    start: f64,
    speed: usize,
}
fn number(v: f64) -> String {
    if v != 0. && !(0.001..10000.).contains(&v.abs()) {
        format!("{v:.2e}")
    } else {
        format!("{v:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}
pub(super) fn show(ui: &mut Ui, id: &str, flow: &Flow) {
    let tape = match flow.compile() {
        Ok(t) => t,
        Err(e) => {
            ui.weak(format!("此结构不能播放 · {e}"));
            return;
        }
    };
    let key = ui.make_persistent_id(("flow-play", id));
    let mut state = ui.data_mut(|d| d.get_temp::<Player>(key).unwrap_or_default());
    let p = Palette::from_ui(ui);
    let now = ui.input(|i| i.time);
    let nf = tape.forward.len();
    let total = nf + tape.reverse.len();
    state.step = state.step.min(total - 1);
    let duration =
        flow.animation.step_ms.unwrap_or(750) as f64 / 1000. / [1., 2., 0.5][state.speed];
    let numeric = tape.values.is_some();
    if state.playing {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(25));
        if now - state.start >= duration {
            state.start = now;
            if state.step + 1 < total {
                state.step += 1;
            } else {
                state.playing = false;
            }
        }
    }
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        if theme::primary_button(
            ui,
            if state.playing {
                "暂停"
            } else if state.step + 1 == total {
                "重播"
            } else {
                "播放"
            },
        )
        .clicked()
        {
            if !state.playing && state.step + 1 == total {
                state.step = 0;
            }
            state.playing = !state.playing;
            state.start = now;
            ui.ctx().request_repaint();
        }
        let mut reverse = state.step >= nf;
        if ui.selectable_value(&mut reverse, false, "前向").clicked() {
            state.step = 0;
            state.start = now;
        }
        if ui
            .selectable_value(
                &mut reverse,
                true,
                if numeric {
                    "梯度回传"
                } else {
                    "反向路径"
                },
            )
            .clicked()
        {
            state.step = nf;
            state.start = now;
        }
        if ui.button(["1×", "2×", "0.5×"][state.speed]).clicked() {
            state.speed = (state.speed + 1) % 3;
            state.start = now;
        }
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(state.step > 0, Button::new("上一步"))
            .clicked()
        {
            state.step -= 1;
            state.playing = false;
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 137.).clamp(50., 450.);
        if ui
            .add(egui::Slider::new(&mut state.step, 0..=total - 1).show_value(false))
            .changed()
        {
            state.playing = false;
        }
        ui.weak(format!("{}/{}", state.step + 1, total));
        if ui
            .add_enabled(state.step + 1 < total, Button::new("下一步"))
            .clicked()
        {
            state.step += 1;
            state.playing = false;
        }
    });
    let reverse = state.step >= nf;
    let order = if reverse {
        &tape.reverse
    } else {
        &tape.forward
    };
    let local = if reverse { state.step - nf } else { state.step };
    let current = order[local];
    let node = &flow.nodes[current];
    let caption = if reverse {
        &flow.animation.reverse_captions
    } else {
        &flow.animation.captions
    };
    let color = if reverse { p.hyp } else { p.flow };
    let progress = if state.playing {
        ((now - state.start) / duration).clamp(0., 1.) as f32
    } else {
        1.
    };
    let mut seen = vec![false; nf];
    for &i in &order[..=local] {
        seen[i] = true;
    }
    let mut per = vec![0; nf];
    let mut lane = vec![0; nf];
    for &i in &tape.forward {
        let l = tape.levels[i];
        lane[i] = per[l];
        per[l] += 1;
    }
    let widest = per.iter().copied().max().unwrap_or(1);
    let levels = tape.levels.iter().copied().max().unwrap_or(0) + 1;
    let gap = if ui.available_width() < 440. {
        104.
    } else {
        137.
    };
    let width = (ui.available_width() - 10.).max(widest as f32 * gap);
    let height = levels as f32 * 83. + 12.;
    ui.add_space(4.);
    egui::ScrollArea::both()
        .id_salt(("flow-view", id))
        .max_height(398.)
        .show(ui, |ui| {
            let (bounds, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let paint = ui.painter_at(bounds);
            paint.rect_filled(bounds, 10, p.bg);
            let nodes: Vec<_> = (0..nf)
                .map(|i| {
                    let l = tape.levels[i];
                    let center = bounds.min
                        + vec2(
                            width * 0.5 + (lane[i] as f32 + 0.5 - per[l] as f32 * 0.5) * gap,
                            l as f32 * 83. + 47.,
                        );
                    Rect::from_center_size(center, vec2(gap - 10., 54.))
                })
                .collect();
            for (dst, sources) in tape.parents.iter().enumerate() {
                for (port, &src) in sources.iter().enumerate() {
                    let mut start = nodes[src].center_bottom();
                    let mut end = nodes[dst].center_top();
                    end.x += ((port as f32 + 0.5) / sources.len() as f32 - 0.5) * (gap - 32.);
                    if reverse {
                        std::mem::swap(&mut start, &mut end);
                    }
                    let stop = reverse && flow.nodes[dst].op == Op::Stop;
                    let live = current == dst && !stop;
                    let ink = if live {
                        color
                    } else if seen[dst] && !stop {
                        color.gamma_multiply(0.55)
                    } else {
                        p.border_strong
                    };
                    let bend = vec2(0., (end.y - start.y) * 0.48);
                    let [a, b, c, d] = [start, start + bend, end - bend, end];
                    paint.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [a, b, c, d],
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new(if live { 2.4 } else { 1.25 }, ink),
                    ));
                    paint.arrow(
                        end - vec2(0., if reverse { -9. } else { 9. }),
                        vec2(0., if reverse { -9. } else { 9. }),
                        Stroke::new(1.6, ink),
                    );
                    if live && state.playing {
                        let t = progress;
                        let s = 1. - t;
                        let point = pos2(
                            a.x * s * s * s
                                + 3. * b.x * s * s * t
                                + 3. * c.x * s * t * t
                                + d.x * t * t * t,
                            a.y * s * s * s
                                + 3. * b.y * s * s * t
                                + 3. * c.y * s * t * t
                                + d.y * t * t * t,
                        );
                        paint.circle_filled(point, 4., color);
                    }
                }
            }
            for (i, r) in nodes.iter().enumerate() {
                if state.playing
                    && i == current
                    && (ui.clip_rect().top() > r.top()
                        || ui.clip_rect().bottom() < r.bottom()
                        || ui.clip_rect().left() > r.left()
                        || ui.clip_rect().right() < r.right())
                {
                    ui.scroll_to_rect(*r, Some(Align::Center));
                }
                if !ui.is_rect_visible(*r) {
                    continue;
                }
                let active = i == current;
                let n = &flow.nodes[i];
                let bg = if active {
                    if reverse {
                        p.hyp_bg
                    } else {
                        p.flow_bg
                    }
                } else {
                    p.panel
                };
                paint.rect(
                    *r,
                    8,
                    bg,
                    Stroke::new(
                        if active { 1.8 } else { 1. },
                        if seen[i] { color } else { p.line },
                    ),
                    egui::StrokeKind::Inside,
                );
                line(
                    ui,
                    Rect::from_min_size(r.min + vec2(8., 6.), vec2(r.width() - 16., 18.)),
                    &n.label,
                    14.,
                    p.ink,
                    1,
                );
                let detail = if !seen[i] {
                    "".to_owned()
                } else if let (Some(v), Some(d)) = (&tape.values, &tape.gradients) {
                    if reverse {
                        format!("梯度 {}", number(d[i]))
                    } else {
                        format!("值 {}", number(v[i]))
                    }
                } else if reverse {
                    "反向".into()
                } else {
                    "前向".into()
                };
                paint.text(
                    r.center() + vec2(0., 11.),
                    Align2::CENTER_CENTER,
                    detail,
                    FontId::proportional(12.),
                    color,
                );
                if ui
                    .interact(*r, key.with(i), Sense::click())
                    .on_hover_text(&n.label)
                    .clicked()
                {
                    if let Some(k) = order.iter().position(|j| *j == i) {
                        state.step = k + if reverse { nf } else { 0 };
                        state.playing = false;
                    }
                }
            }
        });
    ui.horizontal_wrapped(|ui| {
        ui.label(text(&node.label, 15.).strong().color(color));
        if let Some(desc) = caption.get(&node.id) {
            ui.label(desc);
        }
    });
    if numeric {
        ui.weak("标量算例 · 梯度由图中数值计算，不代表训练实测。");
    } else {
        ui.weak("结构演示 · 反向仅按依赖关系回溯，未推断实际梯度。");
    }
    ui.data_mut(|d| d.insert_temp(key, state));
}
