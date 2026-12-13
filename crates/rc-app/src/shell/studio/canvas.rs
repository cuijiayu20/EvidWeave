use super::*;
use egui::epaint::CubicBezierShape;
use std::collections::BTreeSet;
fn cable(ui: &egui::Painter, a: egui::Pos2, b: egui::Pos2, color: Color32, weight: f32) {
    let bend = vec2(((a.x - b.x).abs() * 0.5).clamp(38., 190.), 0.);
    ui.add(CubicBezierShape::from_points_stroke(
        [a, a + bend, b - bend, b],
        false,
        Color32::TRANSPARENT,
        Stroke::new(weight, color),
    ));
}
fn index(scene: Scene) -> usize {
    if scene == Scene::Mixed {
        0
    } else {
        1
    }
}
impl Desk {
    pub(super) fn free(&self, st: &Studio, g: &Library, s: Scene, function: bool) -> Point {
        let x = if function { 405. } else { 32. };
        let y = g
            .tree
            .board(st, s, self.parent())
            .iter()
            .filter(|(_, p)| (p.x - x).abs() < 320.)
            .map(|(id, p)| {
                p.y + if st.functions.contains_key(id) {
                    240.
                } else {
                    200.
                }
            })
            .fold(if function { 112. } else { 32. }, f32::max);
        Point { x, y }
    }
    pub(super) fn catalog(&mut self, ui: &mut Ui, g: &Library, st: &Studio) {
        let p = Palette::from_ui(ui);
        let scene = self.scene().unwrap();
        ui.horizontal(|ui| {
            if link(ui, "项目总览") {
                self.action = Some(Go::Mode(Mode::Home));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("更多 ▾", |ui| self.switcher(ui));
            });
        });
        ui.add_space(6.);
        if self.focus_search {
            self.functions_open = false;
            self.outline_open = false;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            if ui
                .selectable_label(!self.functions_open && !self.outline_open, "卡片列表")
                .clicked()
            {
                self.functions_open = false;
                self.outline_open = false;
            }
            if ui.selectable_label(self.functions_open, "功能卡").clicked() {
                self.functions_open = true;
                self.outline_open = false;
            }
            if ui.selectable_label(self.outline_open, "本层目录").clicked() {
                self.functions_open = false;
                self.outline_open = true;
            }
        });
        ui.add_space(6.);
        if self.functions_open {
            self.tools_shelf(ui);
            return;
        }
        if self.outline_open {
            self.outline(ui, g, st, scene);
            return;
        }
        let here = self.parent().map(str::to_string);
        let board = g.tree.board(st, scene, here.as_deref());
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("搜索卡片")
                .desired_width(f32::INFINITY),
        );
        if self.focus_search {
            edit.request_focus();
            self.focus_search = false;
        }
        let (suggestion, relevant) = g.palette(scene, here.as_deref());
        let cats = g
            .cards
            .iter()
            .map(|c| c.label.as_str())
            .collect::<BTreeSet<_>>();
        let label = match self.category.as_str() {
            "" => format!("本画布 · {suggestion}"),
            "*" => "全部卡片".to_owned(),
            _ => self.category.clone(),
        };
        egui::ComboBox::from_id_salt("studio-type")
            .width(ui.available_width())
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.category,
                    String::new(),
                    format!("本画布 · {suggestion}"),
                );
                ui.selectable_value(&mut self.category, "*".into(), "全部卡片");
                for cat in cats {
                    ui.selectable_value(&mut self.category, cat.to_owned(), cat);
                }
            });
        ui.add_space(5.);
        let q = self.filter.trim().to_lowercase();
        let list = if self.category.is_empty() {
            relevant
        } else {
            g.cards
                .iter()
                .filter(|c| {
                    (self.category == "*" || c.label == self.category)
                        && !here
                            .as_deref()
                            .is_some_and(|id| g.tree.would_cycle(id, &c.id))
                })
                .collect()
        };
        let mut items = list
            .into_iter()
            .filter(|c| {
                q.is_empty()
                    || format!("{} {} {}", c.title, c.label, c.body)
                        .to_lowercase()
                        .contains(&q)
            })
            .peekable();
        if items.peek().is_none() {
            ui.weak("当前列表没有匹配的卡片");
            if link(ui, "查看全部卡片") {
                self.category = "*".into();
                self.filter.clear();
            }
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt((
                "canvas-library",
                scene == Scene::Lab,
                &here,
                &self.category,
                &q,
            ))
            .show(ui, |ui| {
                for c in items {
                    let on = board.contains_key(&c.id);
                    let (r, hit) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 64.),
                        Sense::click_and_drag(),
                    );
                    if ui.is_rect_visible(r) {
                        ui.painter().rect(
                            r,
                            7,
                            if on { p.flow_bg } else { p.panel },
                            Stroke::new(1., if hit.hovered() { p.flow } else { p.line }),
                            egui::StrokeKind::Inside,
                        );
                        let inside = r.shrink2(vec2(10., 6.));
                        cell(
                            ui,
                            Rect::from_min_size(inside.min, vec2(inside.width(), 18.)),
                            &c.label,
                            12.,
                            p.flow,
                        );
                        ui.painter().text(
                            inside.right_top(),
                            Align2::RIGHT_TOP,
                            if on { "已放入" } else { "＋" },
                            FontId::proportional(12.),
                            p.muted,
                        );
                        line(
                            ui,
                            Rect::from_min_max(
                                inside.min + vec2(0., 18.),
                                inside.max + vec2(0., 2.),
                            ),
                            &c.title,
                            13.,
                            p.ink,
                            2,
                        );
                    }
                    hit.dnd_set_drag_payload(Drag(c.id.clone()));
                    if hit.clicked() {
                        if on {
                            self.selection = vec![c.id.clone()];
                            self.reveal = Some(c.id.clone());
                        } else {
                            self.action = Some(Go::Edit(
                                scene,
                                Edit::Place(c.id.clone(), self.free(st, g, scene, c.function)),
                            ));
                        }
                    }
                    hit.context_menu(|ui| card_menu(ui, c, &mut self.action));
                    hit.on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text(format!(
                            "{}\n拖到画布 · 单击添加或定位 · 右键看记录",
                            c.title
                        ));
                }
            });
    }
    pub(super) fn canvas_bar(&mut self, ui: &mut Ui, _db: &Db, _g: &Library, st: &Studio) {
        let idx = if self.is_inside() {
            2
        } else {
            index(self.scene().unwrap())
        };
        let zoom = if self.zoom[idx] <= 0. {
            1.
        } else {
            self.zoom[idx]
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.selection.len() >= 2 {
                if self
                    .selection
                    .iter()
                    .all(|id| !st.functions.contains_key(id))
                    && button(ui, "比较所选")
                {
                    self.action = Some(Go::NewFunction(api::Tool::Compare, None));
                }
                if ui.available_width() > 205. && button(ui, "组卡") {
                    self.action = Some(Go::Group);
                }
            }

            if !(self.selection.len() >= 2 && ui.available_width() < 220.)
                && button(
                    ui,
                    if self.is_inside() {
                        "＋ 子卡"
                    } else {
                        "＋ 笔记"
                    },
                )
            {
                self.action = Some(Go::NewNote);
            }
            if !self.is_inside()
                && self.selection.len() < 2
                && ui.available_width() > 142.
                && button(ui, "＋ 实验")
            {
                self.action = Some(Go::Jump(Jump::EditTree(TreeEdit::Experiment(None))));
            }
            if ui.available_width() > 190. && button(ui, "适配") {
                self.fit = true;
            }
            if ui.available_width() > 146. {
                if button(ui, "＋") {
                    self.zoom[idx] = (zoom + 0.1).min(1.8);
                }
                if button(ui, &format!("{:.0}%", zoom * 100.)) {
                    self.pan[idx] = Vec2::ZERO;
                    self.zoom[idx] = 1.;
                }
                if button(ui, "−") {
                    self.zoom[idx] = (zoom - 0.1).max(0.22);
                }
            }
        });
    }
    pub(super) fn board(&mut self, ui: &mut Ui, db: &Db, g: &Library, st: &Studio) {
        let scene = self.scene().unwrap();
        let idx = if self.is_inside() { 2 } else { index(scene) };
        let mut z = if self.zoom[idx] <= 0. {
            self.zoom[idx] = 1.;
            1.
        } else {
            self.zoom[idx]
        };
        let map = g.tree.board(st, scene, self.parent());
        let p = Palette::from_ui(ui);
        let (area, bg) = ui.allocate_exact_size(
            ui.available_size().max(vec2(1., 1.)),
            Sense::click_and_drag(),
        );
        let paint = ui.painter_at(area);
        if self.fit || !self.focus_set.is_empty() {
            let mut extent = Rect::NOTHING;
            for (key, pt) in map {
                if !self.fit && !self.focus_set.contains(key) {
                    continue;
                }
                let size = if st.functions.contains_key(key) {
                    vec2(347., 212.)
                } else {
                    vec2(295., 170.)
                };
                extent = extent.union(Rect::from_min_size(pos2(pt.x, pt.y), size));
            }
            if extent.is_positive() {
                let fit = ((area.width() - 70.) / extent.width())
                    .min((area.height() - 70.) / extent.height());
                z = fit.clamp(0.22, if self.fit { 1. } else { z.max(0.22) });
                self.zoom[idx] = z;
                let focus = if fit < 0.22 && !self.fit {
                    self.focus_set
                        .last()
                        .and_then(|id| map.get(id))
                        .map(|pt| vec2(pt.x + 170., pt.y + 102.))
                        .unwrap_or(extent.center().to_vec2())
                } else {
                    extent.center().to_vec2()
                };
                self.pan[idx] = area.size() * 0.5 - focus * z;
            }
            self.fit = false;
            self.focus_set.clear();
        }
        paint.rect_filled(area, 12, p.bg);
        if bg.drag_started() && ui.input(|i| i.modifiers.shift) {
            self.marquee = ui.input(|i| i.pointer.press_origin());
        }
        if bg.dragged() && self.marquee.is_none() {
            self.pan[idx] += bg.drag_delta();
        }
        if bg.clicked() {
            self.selection.clear();
            self.wire = None;
        }
        if ui.rect_contains_pointer(area) && self.quick.is_none() {
            let (scroll, scale, at) =
                ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            self.pan[idx] += scroll;
            if let Some(pt) = at.filter(|_| (scale - 1.).abs() > 0.0001) {
                let next = (z * scale).clamp(0.22, 1.8);
                let mouse = pt - area.min;
                self.pan[idx] = mouse - (mouse - self.pan[idx]) * (next / z);
                z = next;
                self.zoom[idx] = z;
            }
        }
        let mouse = ui.input(|i| i.pointer.interact_pos());
        if self.quick.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.wire = None;
            self.selection.clear();
        }
        if let Some(id) = self.reveal.take() {
            if let Some(point) = map.get(&id) {
                let at = vec2(point.x, point.y) * z + self.pan[idx];
                if at.x < 0.
                    || at.y < 0.
                    || at.x + 315. * z > area.width()
                    || at.y + 200. * z > area.height()
                {
                    self.pan[idx] = area.size() * 0.5 - vec2(point.x + 155., point.y + 90.) * z;
                }
            }
        }
        let origin = area.min + self.pan[idx];
        let to_point = |pos: egui::Pos2| Point {
            x: (pos.x - origin.x) / z,
            y: (pos.y - origin.y) / z,
        };
        if bg.double_clicked() {
            if let Some(pos) = mouse {
                self.quick = Some(super::explorer::Quick {
                    pos,
                    at: to_point(pos),
                    query: String::new(),
                    first: true,
                    source: None,
                });
            }
        }
        let step = (24. * z).max(11.);
        let mut y = area.top() + self.pan[idx].y.rem_euclid(step);
        while y < area.bottom() {
            let mut x = area.left() + self.pan[idx].x.rem_euclid(step);
            while x < area.right() {
                paint.circle_filled(pos2(x, y), 1., p.dot);
                x += step;
            }
            y += step;
        }
        if map.is_empty() {
            paint.text(
                area.center() - vec2(0., 24.),
                Align2::CENTER_CENTER,
                if self.is_inside() {
                    "在这里组织子卡片"
                } else {
                    "从左侧卡片列表拖入第一张卡片"
                },
                FontId::proportional(21.),
                p.ink,
            );
            paint.text(
                area.center() + vec2(0., 14.),
                Align2::CENTER_CENTER,
                if self.is_inside() {
                    "从左边拖入组件，或双击空白处添加"
                } else {
                    "双击空白处添加 · 拖到功能卡上连线"
                },
                FontId::proportional(14.),
                p.muted,
            );
        }
        let group_delta = self.moving.as_ref().and_then(|(key, to)| {
            let start = map.get(key)?;
            (self.selection.len() > 1 && self.selection.contains(key)).then_some(Point {
                x: to.x - start.x,
                y: to.y - start.y,
            })
        });
        let rects = map
            .iter()
            .map(|(id, at)| {
                let pt = if let Some(d) = group_delta.filter(|_| self.selection.contains(id)) {
                    Point {
                        x: at.x + d.x,
                        y: at.y + d.y,
                    }
                } else {
                    self.moving
                        .as_ref()
                        .filter(|(k, _)| k == id)
                        .map_or(*at, |m| m.1)
                };
                let size = if st.functions.contains_key(id) {
                    vec2(347., 212.)
                } else {
                    vec2(295., 170.)
                };
                (
                    id.clone(),
                    Rect::from_min_size(origin + vec2(pt.x, pt.y) * z, size * z),
                )
            })
            .collect::<BTreeMap<_, _>>();
        if let (Some(start), Some(end)) = (self.marquee, mouse) {
            let r = Rect::from_two_pos(start, end).intersect(area);
            paint.rect_filled(r, 2, p.flow.linear_multiply(0.09));
            paint.rect_stroke(r, 2, Stroke::new(1., p.flow), egui::StrokeKind::Inside);
            self.selection = rects
                .iter()
                .filter(|(_, b)| r.intersects(**b))
                .map(|(key, _)| key.clone())
                .collect();
            if ui.input(|i| i.pointer.any_released()) {
                self.marquee = None;
            }
        }
        let active = self.selection.last().cloned();
        let summaries = st
            .functions
            .iter()
            .filter(|(id, _)| {
                rects.get(*id).is_some_and(|r| area.intersects(*r)) || active.as_ref() == Some(*id)
            })
            .map(|(id, _)| (id, api::report(db, g, st, id)))
            .collect::<BTreeMap<_, _>>();
        for ((a, b), name) in &g.links {
            let (Some(l), Some(r)) = (rects.get(a), rects.get(b)) else {
                continue;
            };
            let is_function = st.functions.get(b).is_some_and(|ids| ids.contains(a));
            if !is_function && a > b && g.links.contains_key(&(b.clone(), a.clone())) {
                continue;
            }
            if !is_function && scene == Scene::Compare {
                continue;
            }
            let focus = active.as_ref().is_some_and(|id| id == a || id == b);
            let color = if is_function {
                p.flow
            } else if focus {
                p.hyp
            } else {
                p.subtle
            };
            let weight = if is_function || focus { 2. } else { 1. };
            let (start, end) = if !is_function && (l.center().x - r.center().x).abs() < 190. * z {
                let (top, bottom) = if l.center().y < r.center().y {
                    (l, r)
                } else {
                    (r, l)
                };
                let (s, e) = (top.center_bottom(), bottom.center_top());
                let bend = vec2(0., (e.y - s.y) * 0.5);
                paint.add(CubicBezierShape::from_points_stroke(
                    [s, s + bend, e - bend, e],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(weight, color),
                ));
                (s, e)
            } else {
                let (s, e) = if !is_function && l.center().x > r.center().x {
                    (r.right_center(), l.left_center())
                } else {
                    let end = if is_function {
                        let inputs = &st.functions[b];
                        crate::views::graph_canvas::port_at(
                            *r,
                            inputs.iter().position(|x| x == a).unwrap_or(0),
                            inputs.len(),
                        )
                    } else {
                        r.left_center()
                    };
                    (l.right_center(), end)
                };
                cable(&paint, s, e, color, weight);
                (s, e)
            };
            if focus && !is_function {
                let mid = start.lerp(end, 0.5);
                let label = name.split(" · ").next().unwrap_or(name);
                paint.rect_filled(
                    Rect::from_center_size(
                        mid,
                        vec2(label.chars().count() as f32 * 13. + 12., 22.),
                    ),
                    4,
                    p.panel,
                );
                paint.text(
                    mid,
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(12.5),
                    color,
                );
            }
        }
        if let (Some(a), Some(m)) = (self.wire.as_ref().and_then(|id| rects.get(id)), mouse) {
            cable(&paint, a.right_center(), m, p.flow, 2.);
        }
        let payload = egui::DragAndDrop::payload::<Drag>(ui.ctx());
        let source = self
            .wire
            .as_ref()
            .or_else(|| {
                self.moving
                    .as_ref()
                    .filter(|_| group_delta.is_none())
                    .map(|p| &p.0)
            })
            .or_else(|| payload.as_ref().map(|d| &d.0))
            .filter(|id| !st.functions.contains_key(*id))
            .cloned();
        let target = mouse
            .filter(|m| area.contains(*m) && source.is_some())
            .and_then(|m| {
                rects
                    .iter()
                    .rev()
                    .find(|(k, r)| st.functions.contains_key(*k) && r.contains(m))
                    .map(|(k, _)| k.clone())
            });
        for (id, r) in &rects {
            let Some(c) = g.find(id) else { continue };
            let selected = self.selection.contains(id);
            let color = if c.function {
                p.hyp
            } else if c.experiment {
                p.flow
            } else {
                p.ok
            };
            if !area.intersects(*r) && !self.moving.as_ref().is_some_and(|m| &m.0 == id) {
                continue;
            }
            let hit = ui.interact(
                r.shrink2(vec2(10. * z, 0.)).intersect(area),
                ui.scope_id().with(("desk_card", id)),
                Sense::click_and_drag(),
            );
            let hover = hit.hovered();
            let clip = paint.with_clip_rect(area.intersect(*r));
            let hot = target.as_ref() == Some(id);
            clip.rect(
                *r,
                12,
                p.panel,
                Stroke::new(
                    if selected || hot { 2. } else { 1. },
                    if selected || hover || hot || c.function {
                        color
                    } else {
                        p.line
                    },
                ),
                egui::StrokeKind::Inside,
            );
            let frame = |x: f32, y: f32, h: f32| {
                Rect::from_min_size(r.min + vec2(x, y) * z, vec2(r.width() - 2. * x * z, h * z))
            };
            let textline = |x: f32, y: f32, h: f32, s: &str, size: f32, col: Color32, n: usize| {
                let dest = frame(x, y, h);
                if dest.width() <= 0. {
                    return;
                }
                let mut job = egui::text::LayoutJob::simple(
                    s.split_whitespace().collect::<Vec<_>>().join(" "),
                    FontId::proportional(size * z),
                    col,
                    dest.width(),
                );
                job.wrap.max_rows = n;
                clip.galley(dest.min, clip.layout_job(job), col);
            };
            textline(16., 12., 20., &c.label, 12.5, color, 1);
            let count = g.tree.children(id).len();
            let note_zone =
                Rect::from_min_size(r.right_top() + vec2(-160., 5.) * z, vec2(54., 28.) * z);
            let note_hot = mouse.is_some_and(|pt| note_zone.contains(pt));
            if hover || selected || note_hot {
                clip.text(
                    note_zone.center(),
                    Align2::CENTER_CENTER,
                    "记录",
                    FontId::proportional(12.5 * z),
                    if note_hot { p.flow } else { p.muted },
                );
            }
            if count > 0 || hover || selected {
                clip.text(
                    r.right_top() + vec2(-14., 12.) * z,
                    Align2::RIGHT_TOP,
                    if count == 0 {
                        "进入子层  →".to_owned()
                    } else {
                        format!("{} 张子卡  →", count)
                    },
                    FontId::proportional(12.5 * z),
                    p.muted,
                );
            }
            let over_title = mouse.is_some_and(|m| frame(16., 34., 40.).contains(m));
            textline(
                16.,
                36.,
                40.,
                &c.title,
                16.,
                if over_title { p.flow } else { p.ink },
                2,
            );
            if c.function {
                let inputs = &st.functions[id];
                let Some(table) = summaries.get(id) else {
                    continue;
                };
                textline(
                    16.,
                    68.,
                    22.,
                    &format!("{} 张输入卡", inputs.len()),
                    13.,
                    p.muted,
                    1,
                );
                textline(16., 95., 44., &table.note, 14., p.ink, 2);
                let kind = st.tool(id);
                if kind == api::Tool::Trend && table.series.len() >= 2 {
                    library::curve(&clip, frame(25., 139., 29.), &table.series, color);
                    let parts = table.rows[0]
                        .1
                        .iter()
                        .map(|s| s.split_whitespace().next().unwrap_or(""))
                        .collect::<Vec<_>>();
                    textline(16., 178., 22., &parts.join("   →   "), 13., p.flow, 1);
                } else if kind != api::Tool::Compare && !inputs.is_empty() {
                    let summary = table
                        .rows
                        .first()
                        .map(|(key, v)| {
                            format!(
                                "{}   {}",
                                key,
                                v.iter()
                                    .map(|x| if x.is_empty() { "—" } else { x })
                                    .collect::<Vec<_>>()
                                    .join("  /  ")
                            )
                        })
                        .unwrap_or_else(|| kind.hint().to_owned());
                    textline(16., 143., 57., &summary, 13.5, p.flow, 3);
                } else if inputs.len() >= 2 {
                    let summary = if table.aligned > 0 {
                        let (name, values) = &table.rows[0];
                        let vals = values
                            .iter()
                            .map(|s| s.lines().next().unwrap_or(""))
                            .collect::<Vec<_>>();
                        format!("{}    {}", name, vals.join("  →  "))
                    } else if let Some((name, values)) = table.rows.iter().find(|(name, v)| {
                        name.starts_with("属性 · ") && v.iter().all(|x| !x.is_empty())
                    }) {
                        format!("{}    {}", name, values.join("  /  "))
                    } else {
                        table.names.join("  /  ")
                    };
                    textline(16., 144., 55., &summary, 13.5, p.flow, 3);
                } else {
                    textline(
                        16.,
                        144.,
                        52.,
                        "拖入卡片，或从卡片右侧圆点连线",
                        13.,
                        p.muted,
                        2,
                    );
                }
            } else {
                let mut matching = summaries.iter().filter_map(|(&key, t)| {
                    let i = st.functions[key].iter().position(|k| k == id)?;
                    if t.aligned == 0 {
                        return None;
                    }
                    let (name, vals) = &t.rows[0];
                    Some((key, name, &vals[i]))
                });
                let first = matching.next();
                let show = if matching.next().is_none() {
                    first
                } else {
                    summaries.iter().find_map(|(&key, t)| {
                        if active.as_ref() != Some(key) || t.aligned == 0 {
                            return None;
                        }
                        let i = st.functions[key].iter().position(|k| k == id)?;
                        Some((key, &t.rows[0].0, &t.rows[0].1[i]))
                    })
                };
                if let Some((_, name, value)) = show {
                    let (value, model) = value.split_once('\n').unwrap_or((value.as_str(), ""));
                    textline(16., 80., 20., name, 13., p.muted, 1);
                    textline(16., 103., 27., value, 16., p.flow, 1);
                    textline(16., 136., 22., model, 12.5, p.ink, 1);
                } else {
                    textline(16., 83., 51., &c.body, 13.5, p.muted, 3);
                    let attr = st
                        .documents
                        .get(id)
                        .and_then(|d| d.properties.first())
                        .map(|(k, v)| format!("{k}  ·  {v}"));
                    textline(
                        16.,
                        139.,
                        19.,
                        attr.as_deref().unwrap_or(&c.meta),
                        12.,
                        color,
                        1,
                    );
                }
            }
            let port = if c.function {
                r.left_center()
            } else {
                r.right_center()
            };
            if !c.function || st.functions[id].is_empty() {
                paint.circle_filled(port, 7. * z, color);
                paint.circle_filled(port, 3. * z, p.panel);
            }
            if !c.function {
                let plug = ui.interact(
                    Rect::from_center_size(port, vec2(25., 30.) * z).intersect(area),
                    ui.scope_id().with(("port", id)),
                    Sense::drag(),
                );
                if plug.drag_started() {
                    self.wire = Some(id.clone());
                }
                plug.on_hover_cursor(egui::CursorIcon::Crosshair)
                    .on_hover_text("拖到功能卡连接，拖到空白处新建功能卡");
            }
            if hit.dragged() {
                let at = to_point(r.min + hit.drag_delta());
                self.moving = Some((id.clone(), at));
            }
            if hit.drag_stopped() {
                if let Some((key, at)) = self.moving.take() {
                    let edit = if let Some(delta) = group_delta {
                        Edit::MoveSet {
                            cards: self.selection.clone(),
                            delta,
                        }
                    } else {
                        Edit::Place(key, at)
                    };
                    self.action = Some(Go::Edit(scene, edit));
                }
            }
            let count_hit =
                mouse.is_some_and(|m| m.x >= r.right() - 102. * z && m.y < r.top() + 33. * z);
            if hit.double_clicked()
                || hit.clicked()
                    && count_hit
                    && !ui.input(|i| i.modifiers.shift || i.modifiers.command)
            {
                self.action = Some(Go::Dive(id.clone()));
            } else if hit.clicked()
                && note_hot
                && !ui.input(|i| i.modifiers.command || i.modifiers.shift)
            {
                self.action = Some(Go::Open(id.clone()));
            } else if hit.clicked()
                && over_title
                && !ui.input(|i| i.modifiers.command || i.modifiers.shift)
            {
                self.defer_title(ui, id);
            } else if hit.clicked() {
                toggle(
                    &mut self.selection,
                    id,
                    ui.input(|i| i.modifiers.command || i.modifiers.shift),
                );
            }
            hit.context_menu(|ui| {
                card_menu(ui, c, &mut self.action);
                ui.separator();
                let ids = if self.selection.contains(id) {
                    self.selection.clone()
                } else {
                    vec![id.clone()]
                };
                library::records(
                    ui,
                    db,
                    g,
                    &ids,
                    false,
                    &mut self.action,
                    &mut self.links_filter,
                );
                if self.selection.len() >= 2
                    && self.selection.contains(id)
                    && self.selection.iter().all(|k| !st.functions.contains_key(k))
                    && ui.button("比较所选卡片").clicked()
                {
                    self.action = Some(Go::NewFunction(api::Tool::Compare, None));
                    ui.close();
                }
                if db.versions.contains_key(id) && ui.button("本版实测").clicked() {
                    self.action = Some(Go::Jump(Jump::VersionExperiments(id.clone())));
                    ui.close();
                }
                if self.selection.len() >= 2
                    && self.selection.contains(id)
                    && ui.button("组成卡片").clicked()
                {
                    self.action = Some(Go::Group);
                    ui.close();
                }
                if st.names.contains_key(id)
                    && !c.function
                    && count > 0
                    && ui
                        .button("展开到本层")
                        .on_hover_text("子卡回到本层，组合卡及其记录保留在卡片库")
                        .clicked()
                {
                    self.action = Some(Go::Edit(scene, Edit::Spread(id.clone())));
                    ui.close();
                }
                if ui
                    .button(if self.is_inside() {
                        "从本层移除"
                    } else {
                        "从画布移除"
                    })
                    .clicked()
                {
                    self.action = Some(Go::Edit(scene, Edit::Remove(id.clone())));
                    ui.close();
                }
            });
            hit.on_hover_cursor(if over_title || count_hit || note_hot {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Grab
            })
            .on_hover_text("点标题看记录 · 双击进子卡 · ⌘E 写笔记 · 按住 ⌘ 多选");
        }
        let sockets = rects
            .keys()
            .filter_map(|dst| st.functions.get(dst).map(|list| (dst, list)))
            .flat_map(|(dst, list)| list.iter().map(move |src| (src.clone(), dst.clone())))
            .enumerate()
            .map(|(i, (a, b))| (i.to_string(), a, b))
            .collect::<Vec<_>>();
        if let Some(crate::views::graph_canvas::Wiring::Remove(slot)) =
            crate::views::graph_canvas::wire_handles(ui, area, &rects, &sockets, false)
        {
            if let Some((_, src, dst)) = slot.parse::<usize>().ok().and_then(|k| sockets.get(k)) {
                self.action = Some(Go::Edit(
                    scene,
                    Edit::Connect {
                        src: src.clone(),
                        dst: dst.clone(),
                        add: false,
                    },
                ));
            }
        }
        let released = ui.input(|i| i.pointer.any_released());
        if released && target.is_none() && self.wire.is_some() {
            if let Some(pos) =
                mouse.filter(|pt| area.contains(*pt) && !rects.values().any(|r| r.contains(*pt)))
            {
                self.quick = Some(super::explorer::Quick {
                    pos,
                    at: to_point(pos - vec2(0., 106.) * z),
                    query: String::new(),
                    first: true,
                    source: self.wire.clone(),
                });
            }
        }
        if released {
            self.wire = None;
        }
        if let (Some(src), Some(dst)) = (source, target) {
            let r = rects[&dst];
            paint.rect_stroke(r, 12, Stroke::new(2.5, p.flow), egui::StrokeKind::Inside);
            let label = if st.functions[&dst].contains(&src) {
                "已连接"
            } else {
                "松开即可连接"
            };
            let hint = r.center_top() + vec2(0., 19.);
            paint.rect_filled(Rect::from_center_size(hint, vec2(122., 25.)), 8, p.flow_bg);
            paint.text(
                hint,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.),
                p.flow,
            );
            if released {
                self.moving = None;
                self.action = Some(Go::Edit(
                    scene,
                    Edit::Connect {
                        src,
                        dst,
                        add: true,
                    },
                ));
                egui::DragAndDrop::take_payload::<Drag>(ui.ctx());
            }
        } else if let Some(drag) = payload {
            if let Some(m) = mouse.filter(|m| area.contains(*m)) {
                let at = m - vec2(100., 28.) * z;
                paint.rect_stroke(
                    Rect::from_min_size(at, vec2(295., 170.) * z),
                    10,
                    Stroke::new(2., p.flow),
                    egui::StrokeKind::Inside,
                );
                if ui.input(|i| i.pointer.any_released()) {
                    self.action = Some(Go::Edit(scene, Edit::Place(drag.0.clone(), to_point(at))));
                    egui::DragAndDrop::take_payload::<Drag>(ui.ctx());
                }
            }
        }
        if let Some(kind) = egui::DragAndDrop::payload::<api::Tool>(ui.ctx()) {
            if let Some(m) = mouse.filter(|m| area.contains(*m)) {
                let at = m - vec2(100., 28.) * z;
                let r = Rect::from_min_size(at, vec2(347., 212.) * z);
                paint.rect(
                    r,
                    10,
                    p.panel,
                    Stroke::new(1.8, p.hyp),
                    egui::StrokeKind::Inside,
                );
                paint.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    kind.label(),
                    FontId::proportional(16. * z),
                    p.hyp,
                );
                if released {
                    self.action = Some(Go::NewFunction(*kind, Some(to_point(at))));
                    egui::DragAndDrop::take_payload::<api::Tool>(ui.ctx());
                }
            }
        }
        bg.context_menu(|ui| {
            let ids = map.keys().cloned().collect::<Vec<_>>();
            library::records(
                ui,
                db,
                g,
                &ids,
                true,
                &mut self.action,
                &mut self.links_filter,
            );
            if ui.button("在此添加卡片…").clicked() {
                if let Some(pos) = bg.interact_pointer_pos().or(mouse) {
                    self.quick = Some(super::explorer::Quick {
                        pos,
                        at: to_point(pos),
                        query: String::new(),
                        first: true,
                        source: None,
                    });
                }
                ui.close();
            }
            if ui.button("适配全部卡片").clicked() {
                self.fit = true;
                ui.close();
            }
            if self.selection.len() >= 2 && ui.button("组成卡片   ⌘G").clicked() {
                self.action = Some(Go::Group);
                ui.close();
            }
            if ui
                .button(if self.is_inside() {
                    "新建子卡"
                } else {
                    "新建笔记卡"
                })
                .clicked()
            {
                self.action = Some(Go::NewNote);
                ui.close();
            }
            ui.menu_button("添加功能卡", |ui| {
                for tool in api::Tool::ALL {
                    if ui.button(tool.label()).clicked() {
                        self.action = Some(Go::NewFunction(tool, None));
                        ui.close();
                    }
                }
            });
            if ui.button("回到原点").clicked() {
                self.pan[idx] = Vec2::ZERO;
                self.zoom[idx] = 1.;
                ui.close();
            }
        });
    }
}
