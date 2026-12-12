use crate::theme::{self, Focus, Palette};
use egui::text::{LayoutJob, TextWrapping};
use egui::{pos2, vec2, Color32, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke};
use rc_core::{derive, BlockKind, Card, Db, EdgeStyle, FieldStatus, ModelKind, Role};
use std::sync::Arc;

pub(super) fn background(p: &Painter, rect: Rect, origin: Pos2, zoom: f32, colors: &Palette) {
    p.rect_filled(rect, theme::CARD_RADIUS, colors.track);
    p.rect_stroke(
        rect.shrink(0.5),
        theme::CARD_RADIUS,
        Stroke::new(1.0, colors.line),
        egui::StrokeKind::Inside,
    );
    let step = (20. * zoom).max(11.);
    let mut y = rect.top() + (origin.y - rect.top()).rem_euclid(step);
    while y < rect.bottom() {
        let mut x = rect.left() + (origin.x - rect.left()).rem_euclid(step);
        while x < rect.right() {
            p.circle_filled(pos2(x, y), 0.8, colors.dot);
            x += step;
        }
        y += step;
    }
}

/// Keep each card row to its own space, including at fractional zoom and during drills.
fn single_row(p: &Painter, value: &str, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(
        value.replace(['\n', '\r', '\t'], " "),
        FontId::proportional(size),
        color,
    );
    job.wrap = TextWrapping::truncate_at_width(width.max(0.));
    p.layout_job(job)
}

pub(super) fn node(
    p: &Painter,
    rect: Rect,
    card: &Card,
    db: &Db,
    kind: ModelKind,
    active: bool,
    dragging: bool,
    zoom: f32,
    c: &Palette,
) {
    let ideal = (kind == ModelKind::Ideal).then(|| derive::ideal_status(db, card));
    let novelty = matches!(ideal, Some(derive::IdealStatus::New));
    let changed = matches!(ideal, Some(derive::IdealStatus::Differs { .. }));
    let uncertain = card
        .fields
        .values()
        .any(|s| matches!(s.status, FieldStatus::Unverified | FieldStatus::Conflict));
    let pointer = p
        .ctx()
        .pointer_hover_pos()
        .filter(|pos| p.clip_rect().contains(*pos));
    let hovered = pointer.is_some_and(|pos| rect.contains(pos));
    let reduce_motion = p.ctx().global_style().animation_time <= 0.0;
    let lift_progress = if reduce_motion {
        f32::from(hovered || dragging)
    } else {
        p.ctx().animate_bool_with_time_and_easing(
            p.layer_id().id.with(("canvas-card-lift", &card.id)),
            hovered || dragging,
            0.22,
            theme::spring,
        )
    };
    let card_colors = if active {
        c.focus(p, rect, Focus::Interaction)
    } else {
        *c
    };
    let draw_rect = theme::card_elevated(
        p,
        rect,
        zoom,
        active,
        lift_progress,
        dragging,
        reduce_motion,
        &card_colors,
    );
    if uncertain {
        let x = draw_rect.left() + 2.0 * zoom;
        let stripe = Rect::from_min_max(
            pos2(x - zoom, draw_rect.top()),
            pos2(x + zoom, draw_rect.bottom()),
        );
        let warn = c.focus(p, stripe, Focus::Status).warn;
        p.line_segment(
            [
                pos2(x, draw_rect.top() + 9.0 * zoom),
                pos2(x, draw_rect.bottom() - 9.0 * zoom),
            ],
            Stroke::new(3.0 * zoom, warn),
        );
    }
    let text = p.with_clip_rect(
        p.clip_rect()
            .intersect(draw_rect.shrink2(vec2(7., 3.) * zoom)),
    );
    let left = draw_rect.left() + 12. * zoom;
    let tag = card
        .component_type
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| card.role.map(rc_core::CardRole::label))
        .unwrap_or("普通卡片");
    // 状态图标占用元数据行右侧，较长的类型名在图标前截断。
    let badges_left = status_marks(&text, card, db, draw_rect, zoom, c);
    let tag_painter = text.with_clip_rect(text.clip_rect().intersect(Rect::from_min_max(
        draw_rect.min,
        pos2(badges_left, draw_rect.bottom()),
    )));
    let tag_at = pos2(left, draw_rect.top() + 10.0 * zoom);
    let tag_colors = if novelty || changed {
        c.focus(
            &tag_painter,
            Rect::from_min_size(tag_at, vec2(50.0, 12.0) * zoom),
            Focus::Status,
        )
    } else {
        *c
    };
    let tag_color = if novelty || changed { tag_colors.hyp } else { c.muted };
    let label = single_row(
        &tag_painter,
        tag,
        theme::CAPTION * zoom,
        tag_color,
        badges_left - left - 6. * zoom,
    );
    if novelty || changed {
        tag_painter.rect_filled(
            Rect::from_min_size(tag_at, label.size()).expand2(vec2(3.0, 1.0) * zoom),
            4.0 * zoom,
            tag_colors.hyp_bg,
        );
    }
    tag_painter.galley(tag_at, label, tag_color);
    let row_width = draw_rect.width() - 24. * zoom;
    let title = single_row(&text, &card.title, theme::TITLE * zoom, c.ink, row_width);
    text.galley(pos2(left, draw_rect.top() + 28. * zoom), title, c.ink);
    let mut labels = Vec::new();
    let count = db.children(&card.id).len();
    if uncertain {
        labels.push("待核实".into());
    }
    if count > 0 {
        labels.push(format!("{count} 张子卡 · 双击进入"));
    }
    if let Some(status) = ideal {
        labels.push(format!("理想{}", status.label()));
    }
    let badges = derive::card_badges(db, &card.id);
    if badges.hypotheses > 0 {
        labels.push(format!("假设 {}", badges.hypotheses));
    }
    if badges.anomalies > 0 {
        labels.push(format!("异常 {}", badges.anomalies));
    }
    if labels.is_empty() {
        if let Some(first) = card.body.first() {
            if first.kind == BlockKind::Code {
                labels.push("含代码 · 编辑时展开".into());
            } else if crate::math::contains_math(&first.text) {
                labels.push("含公式".into());
            } else {
                labels.push(first.text.lines().next().unwrap_or("").to_owned());
            }
        }
    }
    let summary = single_row(
        &text,
        &labels.join(" · "),
        theme::CAPTION * zoom,
        c.muted,
        row_width,
    );
    text.galley(pos2(left, draw_rect.top() + 55. * zoom), summary, c.muted);
    for (side, point) in [rect.left_center(), rect.right_center()]
        .into_iter()
        .enumerate()
    {
        let hovered = pointer.is_some_and(|pos| pos.distance(point) <= 6.0 * zoom);
        let progress = if p.ctx().global_style().animation_time > 0.0 {
            p.ctx().animate_bool_with_time_and_easing(
                p.layer_id().id.with(("canvas-port", &card.id, side)),
                hovered,
                0.32,
                port_spring,
            )
        } else {
            f32::from(hovered)
        };
        let stroke = if active {
            card_colors.flow
        } else if hovered {
            c.focus(
                p,
                Rect::from_center_size(point, vec2(12., 12.) * zoom),
                Focus::Interaction,
            )
            .flow
        } else {
            c.subtle
        };
        p.circle(
            point,
            (4.0 + 2.0 * progress) * zoom,
            c.panel,
            Stroke::new(zoom, stroke),
        );
    }
}

fn port_spring(progress: f32) -> f32 {
    if progress >= 1.0 {
        return 1.0;
    }
    theme::spring(0.32 * progress)
}

fn status_marks(p: &Painter, card: &Card, db: &Db, rect: Rect, zoom: f32, c: &Palette) -> f32 {
    let mut x = rect.right() - 10.0 * zoom;
    let y = rect.top() + 17.0 * zoom;
    let missing = card
        .fields
        .values()
        .any(|f| f.status == FieldStatus::Missing || f.value.is_null());
    if missing {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            "null",
            0.0,
            egui::TextFormat {
                font_id: FontId::monospace(theme::CAPTION * zoom),
                line_height: Some(theme::CAPTION * theme::LINE_HEIGHT * zoom),
                color: c.muted,
                italics: true,
                ..Default::default()
            },
        );
        let galley = p.layout_job(job);
        let inner = Rect::from_center_size(
            pos2(x - (galley.size().x * 0.5 + 3.0 * zoom), y),
            galley.size(),
        );
        let bounds = inner.expand2(vec2(3.0, 0.0) * zoom);
        p.extend(Shape::dashed_line(
            &[
                bounds.left_top(),
                bounds.right_top(),
                bounds.right_bottom(),
                bounds.left_bottom(),
                bounds.left_top(),
            ],
            Stroke::new(zoom, c.none),
            2.5 * zoom,
            2.0 * zoom,
        ));
        p.galley(inner.min, galley, c.muted);
        x = bounds.left() - 4.0 * zoom;
    }
    let unreproducible = db
        .links
        .sources(&card.id, Role::Modifies)
        .chain(db.links.sources(&card.id, Role::Realizes))
        .filter_map(|id| db.versions.get(id))
        .any(|v| !v.reproducible());
    if unreproducible {
        let at = pos2(x - 5.0 * zoom, y);
        let mark = c.focus(
            p,
            Rect::from_center_size(at, vec2(10., 10.) * zoom),
            Focus::Status,
        );
        p.add(Shape::convex_polygon(
            [vec2(0., -5.), vec2(5., 4.), vec2(-5., 4.)]
                .map(|d| at + d * zoom)
                .to_vec(),
            mark.warn_bg,
            Stroke::new(1.25 * zoom, mark.warn),
        ));
        x -= 14.0 * zoom;
    }
    if db.links.sources(&card.id, Role::Concerns).any(|id| {
        matches!(
            derive::hypothesis_status(db, id),
            derive::HypothesisStatus::Contested(_)
        )
    }) {
        let at = pos2(x - 4.0 * zoom, y);
        let mark = c.focus(
            p,
            Rect::from_center_size(at, vec2(8., 8.) * zoom),
            Focus::Status,
        );
        theme::contested_dot(p, at, 4.0 * zoom, &mark);
        x -= 12.0 * zoom;
    }
    x
}

pub(super) fn wire(
    p: &Painter,
    a: Rect,
    b: Rect,
    style: EdgeStyle,
    label: Option<&str>,
    phase: f32,
    focus_flow: bool,
    zoom: f32,
    c: &Palette,
) {
    let vertical = (a.center().x - b.center().x).abs() < a.width() * 0.55
        && (a.center().y - b.center().y).abs() > a.height();
    let (from, to, dir) = if vertical && a.center().y < b.center().y {
        (a.center_bottom(), b.center_top(), vec2(0., 1.))
    } else if vertical {
        (a.center_top(), b.center_bottom(), vec2(0., -1.))
    } else {
        (a.right_center(), b.left_center(), vec2(1., 0.))
    };
    let bend = ((to - from).dot(dir).abs() * 0.48).clamp(12. * zoom, 100. * zoom);
    let ctl1 = from + dir * bend;
    let ctl2 = to - dir * bend;
    let mut points = Vec::with_capacity(29);
    for i in 0..=28 {
        let t = i as f32 / 28.;
        let u = 1. - t;
        points.push(pos2(
            u * u * u * from.x
                + 3. * u * u * t * ctl1.x
                + 3. * u * t * t * ctl2.x
                + t * t * t * to.x,
            u * u * u * from.y
                + 3. * u * u * t * ctl1.y
                + 3. * u * t * t * ctl2.y
                + t * t * t * to.y,
        ));
    }
    let flow = style == EdgeStyle::Dataflow;
    let color = if flow && focus_flow {
        c.focus(p, Rect::from_points(&points), Focus::Connection)
            .flow
    } else if flow {
        c.quiet().flow
    } else {
        c.muted
    };
    let stroke = Stroke::new(if flow { 1.5 } else { 1. }, color);
    let (dash, gap) = if flow { (5., 3.) } else { (2., 4.) };
    p.extend(Shape::dashed_line_with_offset(
        &points,
        stroke,
        &[dash],
        &[gap],
        if flow { phase } else { 0. },
    ));
    let tip = to - dir * (2. * zoom);
    let base = tip - dir * (6. * zoom);
    let normal = vec2(-dir.y, dir.x) * 3. * zoom;
    p.line_segment([base + normal, tip], stroke);
    p.line_segment([base - normal, tip], stroke);
    if let Some(label) = label.filter(|s| !s.is_empty()) {
        let mid = points[14];
        // Horizontal neighbors leave only the inter-card gap for the caption.
        let clear = |r: Rect| (mid.y - r.center().y).abs() > r.height() / 2. + 11. * zoom;
        let max_width = if clear(a) && clear(b) {
            148. * zoom
        } else {
            let gap = (a.center().x - b.center().x).abs() - (a.width() + b.width()) / 2.;
            (gap - 20. * zoom).min(148. * zoom)
        };
        if max_width < theme::CAPTION * zoom {
            return;
        }
        let galley = single_row(p, label, theme::CAPTION * zoom, c.muted, max_width);
        let r = Rect::from_center_size(mid, galley.size());
        p.rect_filled(
            r.expand2(vec2(4., 2.) * zoom),
            f32::from(theme::CARD_RADIUS) * zoom,
            c.panel,
        );
        p.with_clip_rect(r.expand(zoom)).galley(r.min, galley, c.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, RawInput};
    use rc_core::{Link, ModelVersion, Sourced, Verdict, VerdictKind};
    use serde_json::json;

    #[test]
    fn card_rows_and_edge_labels_scale_and_elide_without_showing_code() {
        let card: Card = serde_json::from_value(json!({
            "id":"card_zoom", "model_id":"model_d",
            "title":"多尺度\nFeature projection_".repeat(12),
            "component_type":"模型组件及版本说明".repeat(12),
            "pos":{"x":0,"y":0},
            "body":[{"id":"blk_code","kind":"code","text":"fn private_helper() {}"}]
        })).unwrap();
        let colors = Palette::new(false);
        let ctx = Context::default();
        for zoom in [0.2, 0.75, 1.0, 2.6] {
            let rect = Rect::from_min_size(pos2(10., 10.), super::super::CARD_SIZE * zoom);
            let other = rect.translate(vec2(230. * zoom, 0.));
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                node(ui.painter(), rect, &card, &Db::default(), ModelKind::Domain,
                     false, false, zoom, &colors);
                wire(ui.painter(), rect, other, EdgeStyle::Relation,
                     Some("长连线说明 long unbroken_identifier_more_than_fits"), 0., false,
                     zoom, &colors);
            });
            out.textures_delta.clear();
            let mut count = 0;
            for clipped in &out.shapes {
                let Shape::Text(t) = &clipped.shape else { continue };
                count += 1;
                let g = &t.galley;
                assert_eq!(g.rows.len(), 1);
                assert!(!g.text().contains("private_helper"));
                let size = if g.text().starts_with("多尺度") { theme::TITLE } else { theme::CAPTION };
                assert_eq!(g.job.sections[0].format.font_id.size, size * zoom);
                if g.text().starts_with("长连线") {
                    assert!(g.elided);
                    assert!(clipped.clip_rect.left() >= rect.right());
                    assert!(clipped.clip_rect.right() <= other.left());
                } else {
                    assert!(rect.contains_rect(clipped.clip_rect));
                    if !g.text().starts_with("含代码") {
                        assert!(g.elided);
                    }
                }
            }
            assert_eq!(count, 4);
        }
    }

    #[test]
    fn selected_card_draws_semantic_marks_and_expands_only_hovered_port() {
        let mut db = Db::default();
        let mut card: Card = serde_json::from_value(json!({
            "id": "card_a", "model_id": "model_d", "title":"模型", "pos":{"x":0,"y":0}
        }))
        .unwrap();
        card.fields.insert("throughput".into(), Sourced::missing());
        card.fields.insert("width".into(), Sourced::unverified(3));
        let version: ModelVersion = serde_json::from_value(json!({
            "id":"mv_a", "commit":"123", "dirty":true, "fingerprint":"f", "created_at":0
        }))
        .unwrap();
        db.put(version);
        db.links
            .insert(Link::new("mv_a", Role::Modifies, "card_a"))
            .unwrap();
        db.links
            .insert(Link::new("h_a", Role::Concerns, "card_a"))
            .unwrap();
        for (index, verdict) in [VerdictKind::Supports, VerdictKind::Weakens]
            .into_iter()
            .enumerate()
        {
            db.put(Verdict {
                id: format!("vd_{index}"),
                experiment_id: "e_a".into(),
                hypothesis_id: "h_a".into(),
                verdict,
                evidence: vec!["run_a".into()],
                conditions: String::new(),
                note: String::new(),
                author: Default::default(),
                domain_pins: vec![],
                created_at: index as i64,
            });
        }
        let ctx = Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let rect = Rect::from_min_size(pos2(40., 40.), vec2(168., 78.));
        let colors = Palette::new(true);
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
                events: vec![Event::PointerMoved(rect.left_center())],
                ..Default::default()
            },
            |ui| {
                node(
                    ui.painter(),
                    rect,
                    &card,
                    &db,
                    ModelKind::Domain,
                    true,
                    false,
                    1.0,
                    &colors,
                )
            },
        );
        output.textures_delta.clear();
        let shapes: Vec<_> = output.shapes.iter().map(|s| &s.shape).collect();
        let has = |f: &dyn Fn(&Shape) -> bool| shapes.iter().any(|s| f(s));
        assert!(has(
            &|s| matches!(s, Shape::Rect(r) if r.rect == rect && r.stroke == Stroke::new(1., colors.flow))
        ));
        assert!(has(
            &|s| matches!(s, Shape::Rect(r) if r.rect == rect.expand(3.) && r.fill == colors.flow_bg)
        ));
        assert!(has(
            &|s| matches!(s, Shape::Text(t) if t.galley.text() == "null" && t.galley.job.sections[0].format.italics)
        ));
        assert!(has(
            &|s| matches!(s, Shape::LineSegment{stroke, ..} if *stroke == Stroke::new(3., colors.warn))
        ));
        let quiet = colors.quiet();
        for color in [quiet.warn_bg, quiet.ok, quiet.bad] {
            assert!(has(
                &|s| matches!(s, Shape::Path(path) if path.fill == color)
            ));
        }
        for (at, radius) in [(rect.left_center(), 6.0), (rect.right_center(), 4.0)] {
            assert!(has(
                &|s| matches!(s, Shape::Circle(c) if c.center == at && c.radius == radius)
            ));
        }
    }

    #[test]
    fn card_hover_lifts_with_motion_and_only_switches_shadow_with_reduced_motion() {
        use egui::{Context, Event, Pos2, RawInput};
        let db = Db::default();
        let card = Card {
            id: "card_fx".into(),
            model_id: "m_1".into(),
            parent_id: Some("card_root".into()),
            title: "公式卡".into(),
            component_type: Some("判据".into()),
            ports: vec![],
            fields: Default::default(),
            body: vec![rc_core::Block {
                id: "blk_fx".into(),
                kind: rc_core::BlockKind::Paragraph,
                text: r"均值 $\frac{1}{N}\sum_{i=1}^{N} x_i$".into(),
            }],
            compute_graph_id: None,
            pos: rc_core::Pos::new(0., 0.),
            role: None,
            rev: 1,
            origin: None,
            supplement: false,
            criterion_target: None,
            slice_id: None,
        };
        let rect = Rect::from_min_size(pos2(40., 40.), vec2(168., 78.));

        for dark in [false, true] {
            let colors = Palette::new(dark);
            // 1) 开启动效：拖动时卡面视觉上浮，逻辑端口仍固定在 rect.left_center()
            let ctx = Context::default();
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            ctx.global_style_mut(|s| s.animation_time = 0.22);
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
                    events: vec![Event::PointerMoved(rect.center())],
                    ..Default::default()
                },
                |ui| {
                    node(ui.painter(), rect, &card, &db, ModelKind::Domain, true, true, 1.0, &colors);
                },
            );
            out.textures_delta.clear();
            let lifted = out.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Rect(r) if r.fill == colors.panel && r.rect.top() < rect.top() - 1.5)
            });
            let port_anchored = out.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Circle(c) if (c.center - rect.left_center()).length() < 0.01)
            });
            assert!(lifted, "开启动效拖动时卡面应视觉上浮 (dark={dark})");
            assert!(port_anchored, "锚点端口必须留在逻辑 rect 上不漂移 (dark={dark})");

            // 2) 减少动态效果：禁止位移，只切换静态阴影
            let ctx_rm = Context::default();
            ctx_rm.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            ctx_rm.global_style_mut(|s| s.animation_time = 0.0);
            let mut out_rm = ctx_rm.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 200.))),
                    events: vec![Event::PointerMoved(rect.center())],
                    ..Default::default()
                },
                |ui| {
                    node(ui.painter(), rect, &card, &db, ModelKind::Domain, false, true, 1.0, &colors);
                },
            );
            out_rm.textures_delta.clear();
            let unmoved = out_rm.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Rect(r) if r.fill == colors.panel && (r.rect.top() - rect.top()).abs() < 0.01)
            });
            assert!(unmoved, "减少动态效果时卡面不得位移 (dark={dark})");
        }
    }
}
