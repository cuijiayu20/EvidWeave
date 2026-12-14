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
    match scene {
        Scene::Mixed => 0,
        Scene::Reasoning => 3,
        _ => 1,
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
    pub(super) fn catalog(&mut self, ui: &mut Ui, db: &Db, g: &Library, st: &Studio) {
        let p = Palette::from_ui(ui);
        let scene = self.scene().unwrap();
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
            self.tools_shelf(ui, st);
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
        let category = |c: &Face| {
            if db.baselines.contains_key(&c.id) || db.versions.contains_key(&c.id) {
                Some("模型与版本")
            } else {
                None
            }
        };
        let cats = g
            .cards
            .iter()
            .map(|c| category(c).unwrap_or(c.label.as_str()))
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
                    (self.category == "*" || category(c).unwrap_or(&c.label) == self.category)
                        && !here
                            .as_deref()
                            .is_some_and(|id| g.tree.would_cycle(id, &c.id))
                })
                .collect()
        };
        let mut items = list
            .into_iter()
            .filter(|c| {
                q.is_empty() || {
                    let haystack = format!("{} {} {}", c.title, c.label, c.body).to_lowercase();
                    q.split_whitespace().all(|word| haystack.contains(word))
                }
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
            .id_salt(("canvas-library", index(scene), &here, &self.category, &q))
            .show(ui, |ui| {
                let items = items.collect::<Vec<_>>();
                let mut draw = |ui: &mut Ui, c: &Face| {
                    let version = db.versions.contains_key(&c.id);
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
                            &if c.status.starts_with("来源实验") || c.status.starts_with("参照实验") {
                                format!("{} · {}",c.label,c.status)
                            } else { c.label.clone() },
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
                            &if version {
                                crate::views::tree_names::version_caption(db, &c.id)
                            } else {
                                c.title.clone()
                            },
                            13.,
                            p.ink,
                            2,
                        );
                    }
                    hit.dnd_set_drag_payload(Drag(c.id.clone()));
                    let plus = !on
                        && hit
                            .interact_pointer_pos()
                            .is_some_and(|pt| pt.x > r.right() - 34. && pt.y < r.top() + 30.);
                    let mut add = hit.clicked() && plus;
                    if hit.double_clicked() && !plus {
                        self.action = Some(
                            g.framework_version(db, &c.id, None)
                                .and_then(|v| crate::views::project_tree::architecture(db, &v))
                                .map(Go::Jump)
                                .unwrap_or_else(|| Go::Dive(c.id.clone())),
                        );
                    } else if hit.clicked() && !plus {
                        if on {
                            self.selection = vec![c.id.clone()];
                            self.reveal = Some(c.id.clone());
                        }
                        self.defer_title(ui, &c.id);
                    }
                    hit.context_menu(|ui| {
                        if !on && ui.button("放到画布").clicked() {
                            add = true;
                            ui.close();
                        }
                        card_menu(ui, c, &mut self.action);
                        library::records(
                            ui,
                            db,
                            g,
                            std::slice::from_ref(&c.id),
                            false,
                            &mut self.action,
                            &mut self.links_filter,
                        );
                    });
                    if add {
                        self.action = Some(Go::Edit(
                            scene,
                            Edit::Place(c.id.clone(), self.free(st, g, scene, c.function)),
                        ));
                    }
                    hit.on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text(format!(
                            "{}\n单击看报告 · 双击{} · 拖动或点 ＋ 放到画布",
                            c.title,
                            if category(c).is_some() {
                                "查看框架"
                            } else {
                                "进入子层"
                            }
                        ));
                };
                let mut folders_shown = false;
                for c in &items {
                    if category(c).is_some() {
                        if !folders_shown {
                            crate::views::graph_canvas::version_folders(
                                ui,
                                db,
                                &items,
                                !q.is_empty(),
                                &mut draw,
                            );
                            folders_shown = true;
                        }
                    } else {
                        ui.push_id(&c.id, |ui| draw(ui, c));
                    }
                }
            });
    }
    pub(super) fn canvas_tabs(&mut self, ui: &mut Ui, g: &Library) {
        let p = Palette::from_ui(ui);
        let top_level = !self.is_inside();
        let active_parent = self.parent().map(str::to_owned);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            theme::segmented_bar(ui, |ui| {
                for (mode, label) in [
                    (Mode::Mixed, "工作画布"),
                    (Mode::Reasoning, "推理画布"),
                    (Mode::Lab, "实验画布"),
                ] {
                    if theme::segment(ui, top_level && self.mode == mode, label).clicked() {
                        self.action = Some(Go::Mode(mode));
                    }
                }
            });
            for id in self.pinned_canvases.clone() {
                let Some(card) = g.find(&id) else {
                    continue;
                };
                let on = active_parent.as_deref() == Some(id.as_str());
                let bg = if on { p.flow_bg } else { p.track };
                let stroke = Stroke::new(1., if on { p.flow } else { p.line });
                Frame::new()
                    .fill(bg)
                    .stroke(stroke)
                    .corner_radius(7)
                    .inner_margin(egui::Margin::symmetric(7, 2))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        let max_w = 132.;
                        let w = theme::crumb_width(ui, &card.title, 12.5, max_w);
                        if ui
                            .add_sized(
                                vec2(w, 22.),
                                Button::new(
                                    text(&card.title, 12.5).color(if on { p.flow } else { p.ink }),
                                )
                                .frame(false)
                                .truncate(),
                            )
                            .on_hover_text(format!("固定子画布 · {}", card.title))
                            .clicked()
                        {
                            self.action = Some(Go::PinSubcanvas(id.clone()));
                        }
                        if ui
                            .add(Button::new(text("×", 12.).color(p.muted)).frame(false))
                            .on_hover_text("取消固定标签（保留原卡片与子画布）")
                            .clicked()
                        {
                            self.action = Some(Go::UnpinSubcanvas(id.clone()));
                        }
                    });
            }
            let plus = ui
                .add(Button::new(text("＋", 15.).color(p.muted)).frame(false))
                .on_hover_text("固定或新建子画布快捷标签");
            egui::Popup::menu(&plus).show(|ui| {
                ui.set_min_width(188.);
                if let Some(curr) = active_parent.as_deref() {
                    if !self.pinned_canvases.iter().any(|k| k == curr) {
                        let name = g.find(curr).map_or("当前子画布", |c| c.title.as_str());
                        if ui.button(format!("固定当前子画布 · {name}")).clicked() {
                            self.action = Some(Go::PinSubcanvas(curr.to_owned()));
                            ui.close();
                        }
                    }
                }
                if ui.button("＋ 新建子画布并固定").clicked() {
                    self.action = Some(Go::NewPinnedSubcanvas);
                    ui.close();
                }
                let candidates: Vec<_> = g
                    .cards
                    .iter()
                    .filter(|c| {
                        !self.pinned_canvases.contains(&c.id)
                            && !g.tree.children(&c.id).is_empty()
                    })
                    .take(12)
                    .collect();
                if !candidates.is_empty() {
                    ui.separator();
                    ui.weak("固定已有子画布");
                    for c in candidates {
                        if ui.button(&c.title).clicked() {
                            self.action = Some(Go::PinSubcanvas(c.id.clone()));
                            ui.close();
                        }
                    }
                }
            });
        });
    }

    pub(super) fn canvas_bar(&mut self, ui: &mut Ui, _db: &Db, g: &Library, st: &Studio) {
        let scene = self.scene().unwrap_or(Scene::Mixed);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.selection.len() >= 2 {
                if self
                    .selection
                    .iter()
                    .all(|id| !st.functions.contains_key(id))
                {
                    let existing = find_existing_compare(
                        g,
                        st,
                        scene,
                        self.parent(),
                        &self.selection,
                        &BTreeMap::new(),
                    );
                    let label = if existing.is_some() {
                        "打开比较卡"
                    } else {
                        "创建比较卡"
                    };
                    if button(ui, label) {
                        if let Some(key) = existing {
                            self.action = Some(Go::OpenCompareCard(key, self.selection.clone()));
                        } else {
                            self.action = Some(Go::NewFunction(api::Tool::Compare, None));
                        }
                    }
                }
                if ui.available_width() > 130. && button(ui, "归纳 / 组卡") {
                    self.action = Some(Go::Group);
                }
            }

            if self.mode == Mode::Lab && self.selection.len() < 2 && button(ui, "记录失败样例") {
                let key = self
                    .selection
                    .first()
                    .filter(|id| _db.experiments.contains_key(*id))
                    .cloned()
                    .unwrap_or_default();
                self.action = Some(Go::Sample(key, None));
            }
            if self.mode == Mode::Reasoning && self.selection.len() < 2 {
                self.research_editor.research_menu(
                    ui,
                    &g.graph,
                    self.selection.first().map(String::as_str).unwrap_or(""),
                );
            }
            if !self.is_inside()
                && self.mode != Mode::Reasoning
                && self.selection.len() < 2
                && ui.available_width() > 110.
                && button(ui, "＋ 实验")
            {
                self.action = Some(Go::Jump(Jump::EditTree(TreeEdit::Experiment(None))));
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
        if bg.drag_started()
            && (self.canvas_tool == CanvasTool::Select
                || ui.input(|i| i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift))
        {
            self.pending_title = None;
            self.moving = None;
            self.wire = None;
            self.marquee = ui.input(|i| i.pointer.press_origin());
        }
        if bg.dragged() && self.marquee.is_none() {
            self.pan[idx] += bg.drag_delta();
        }
        if bg.clicked() {
            crate::views::graph_canvas::request(ui, crate::views::graph_canvas::Inspect::Close);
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
        if self.quick.is_none()
            && ui.memory(|m| m.top_modal_layer().is_none())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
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
                    "拖动圆点连线 · 双击线写关系 · 重叠组卡"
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
        let sockets = rects
            .keys()
            .flat_map(|dst| {
                let manual = st
                    .connections
                    .iter()
                    .filter(move |(_, targets)| targets.contains(dst))
                    .map(|(src, _)| src);
                st.functions
                    .get(dst)
                    .into_iter()
                    .flatten()
                    .chain(manual)
                    .filter(|src| rects.contains_key(*src))
                    .map(move |src| (src.clone(), dst.clone()))
            })
            .enumerate()
            .map(|(i, (a, b))| (i.to_string(), a, b))
            .collect::<Vec<_>>();
        let describe = |a: &str, b: &str| {
            format!(
                "{} → {}",
                g.find(a).map_or("来源卡片", |c| c.title.as_str()),
                g.find(b).map_or("目标卡片", |c| c.title.as_str())
            )
        };
        for ((a, b), name) in &g.links {
            let (Some(l), Some(r)) = (rects.get(a), rects.get(b)) else {
                continue;
            };
            let manual = st.connections.get(a).is_some_and(|ids| ids.contains(b));
            let is_function = manual || st.functions.get(b).is_some_and(|ids| ids.contains(a));
            if !is_function
                && (st.connections.get(b).is_some_and(|s| s.contains(a))
                    || (a > b && g.links.contains_key(&(b.clone(), a.clone()))))
            {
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
                        let incoming = sockets.iter().filter(|e| &e.2 == b).collect::<Vec<_>>();
                        crate::views::graph_canvas::port_at(
                            *r,
                            incoming.iter().position(|e| &e.1 == a).unwrap_or(0),
                            incoming.len(),
                        )
                    } else {
                        r.left_center()
                    };
                    (l.right_center(), end)
                };
                cable(&paint, s, e, color, weight);
                (s, e)
            };
            let vertical = !is_function && (l.center().x - r.center().x).abs() < 190. * z;
            let bend = if vertical {
                vec2(0., (end.y - start.y) * 0.5)
            } else {
                vec2(((start.x - end.x).abs() * 0.5).clamp(38., 190.), 0.)
            };
            let value = st.connection_label(a, b).unwrap_or("");
            let shown = if value.is_empty() && !is_function && focus {
                name.split(" · ").next().unwrap_or(name)
            } else {
                value
            };
            let key = ui.make_persistent_id(("wire-text", index(scene), self.parent(), a, b));
            if let Some(change) = crate::views::graph_canvas::edge_text(
                ui,
                &paint,
                key,
                [start, start + bend, end - bend, end],
                shown,
                value,
                if is_function { p.flow } else { p.hyp },
                !manual,
                is_function,
                || describe(a, b),
            ) {
                use crate::views::graph_canvas::WireEdit;
                let edit = match change {
                    WireEdit::Disconnect => Edit::Connect {
                        src: a.clone(),
                        dst: b.clone(),
                        add: false,
                    },
                    WireEdit::Label(label) => Edit::Label {
                        src: a.clone(),
                        dst: b.clone(),
                        label,
                    },
                };
                self.action = Some(Go::Edit(scene, edit));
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
            .filter(|id| self.wire.is_some() || !st.functions.contains_key(*id))
            .cloned();
        let target = mouse
            .filter(|m| area.contains(*m) && source.is_some())
            .and_then(|m| {
                rects
                    .iter()
                    .rev()
                    .find(|(k, r)| {
                        source.as_ref() != Some(*k)
                            && (self.wire.is_some() || st.functions.contains_key(*k))
                            && r.expand(9.).contains(m)
                    })
                    .map(|(k, _)| k.clone())
            });
        let grouping = self.moving.as_ref().and_then(|(src, _)| {
            if self.wire.is_some()
                || group_delta.is_some()
                || target.is_some()
                || st.functions.contains_key(src)
            {
                return None;
            }
            crate::views::graph_canvas::overlap(&rects, src).map(|dst| (src.clone(), dst))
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
            if count > 0 {
                clip.text(
                    r.right_top() + vec2(-14., 12.) * z,
                    Align2::RIGHT_TOP,
                    format!("{} 张子卡", count),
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
                let sources=inputs.iter().filter_map(|key|g.find(key)).filter_map(|input|{
                    if input.experiment {Some(input.title.clone())}
                    else if input.status.starts_with("来源实验")||input.status.starts_with("参照实验"){Some(input.status.trim_start_matches("来源实验 · ").to_owned())}
                    else {None}
                }).collect::<Vec<_>>();
                textline(
                    16.,
                    68.,
                    22.,
                    &if sources.is_empty(){format!("{} 张输入卡",inputs.len())}
                        else {format!("实验 · {}",sources.join(" / "))},
                    13.,
                    p.muted,
                    1,
                );
                textline(16., 95., 44., &table.note, 14., p.ink, 2);
                let kind = st.tool(id);
                if st.external_instances.contains_key(id) {
                    textline(16., 144., 55., &c.status, 13.5, p.flow, 2);
                } else if kind == api::Tool::Trend && table.series.len() >= 2 {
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
                    let source=c.status.starts_with("来源实验") || c.status.starts_with("参照实验");
                    textline(16., 80., 20., if source {&c.status} else {name}, 13., p.muted, 1);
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
                    .on_hover_text("拖到另一张卡片连线，拖到功能卡作为输入");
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
            if hit.double_clicked() {
                self.pending_title = None;
                self.action = Some(
                    g.framework_version(db, id, None)
                        .and_then(|v| crate::views::project_tree::architecture(db, &v))
                        .map(Go::Jump)
                        .unwrap_or_else(|| Go::Dive(id.clone())),
                );
            } else if hit.clicked() {
                if ui.input(|i| i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift) {
                    self.pending_title = None;
                    toggle(&mut self.selection, id, true);
                } else {
                    self.selection = vec![id.clone()];
                    self.defer_title(ui, id);
                }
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
                if self.selection.len() >= 2 && self.selection.contains(id) {
                    ui.menu_button(format!("复制所选 {} 张卡上下文", self.selection.len()), |ui| {
                        ui.set_min_width(188.);
                        for task in crate::cli_panel::CopyTask::ALL {
                            if ui.button(task.label()).clicked() {
                                self.action = Some(Go::CopyContext(self.selection.clone(), task));
                                ui.close();
                            }
                        }
                    });
                }
                if self.selection.len() >= 2
                    && self.selection.contains(id)
                    && self.selection.iter().all(|k| !st.functions.contains_key(k))
                {
                    let existing = find_existing_compare(
                        g,
                        st,
                        scene,
                        self.parent(),
                        &self.selection,
                        &BTreeMap::new(),
                    );
                    let label = if existing.is_some() {
                        "打开比较卡"
                    } else {
                        "创建比较卡"
                    };
                    if ui.button(label).clicked() {
                        if let Some(key) = existing {
                            self.action = Some(Go::OpenCompareCard(key, self.selection.clone()));
                        } else {
                            self.action = Some(Go::NewFunction(api::Tool::Compare, None));
                        }
                        ui.close();
                    }
                }
                if g.links.keys().any(|(a,b)|a!=b && map.contains_key(a) && map.contains_key(b) && (a==id || b==id))
                    && ui.button(if ids.len()>1 {"将所选存为关系卡"} else {"将整组连线存为关系卡"}).clicked(){
                    let mut linked=ids.into_iter().collect::<std::collections::BTreeSet<_>>();
                    if linked.len()==1 {
                        // One connected component of the current layer only.
                        let mut stack=vec![id.clone()];
                        while let Some(key)=stack.pop(){
                            for (a,b) in g.links.keys() {
                                let other=if a==&key {b} else if b==&key {a} else {continue};
                                if map.contains_key(other) && linked.insert(other.clone()){ stack.push(other.clone()); }
                            }
                        }
                    }
                    self.selection=linked.into_iter().collect();
                    self.start_group();
                    if let Some(draft)=self.group.as_mut() {
                        draft.category="关系".into();
                        draft.title=format!("{} · 关联",c.title);
                    }
                    ui.close();
                }
                if self.mode == Mode::Reasoning {
                    self.research_editor.research_menu(ui, &g.graph, id);
                }
                if g.graph.nodes.contains_key(id) && ui.button("以此为中心查看关联").clicked()
                {
                    self.action = Some(Go::Explore(id.clone()));
                    ui.close();
                }
                if (db.baselines.contains_key(id) || db.versions.contains_key(id))
                    && ui.button("查看关联实验").clicked()
                {
                    self.action = Some(Go::ViewFor(id.clone()));
                    ui.close();
                }
                if db.versions.contains_key(id) && ui.button("本版实测").clicked() {
                    self.action = Some(Go::Jump(Jump::VersionExperiments(id.clone())));
                    ui.close();
                }
                if self.selection.len() >= 2
                    && self.selection.contains(id)
                    && ui.button("归纳 / 组卡").clicked()
                {
                    self.action = Some(Go::Group);
                    ui.close();
                }
                if (st.names.contains_key(id) || st.sources.contains_key(id))
                    && (!c.function || st.is_sample_set(id))
                    && count > 0
                    && ui
                        .button(if c.label=="关系卡" {"还原为子卡片"}else{"展开到本层"})
                        .on_hover_text("子卡回到本层，组合卡及其记录保留在卡片库")
                        .clicked()
                {
                    self.action = Some(Go::Edit(scene, Edit::Spread(id.clone())));
                    ui.close();
                }
                if self.selection.len()>1 && self.selection.contains(id) {
                    if ui.button(format!("从本层移除所选 {} 张卡片",self.selection.len())).on_hover_text("保留原卡、资料和关联，可撤销").clicked() {
                        self.action=Some(Go::Edit(scene,Edit::RemoveSet(self.selection.clone())));
                        ui.close();
                    }
                } else {
                    let archivable = !self.is_inside() && (st.names.contains_key(id) || st.sources.contains_key(id) || db.phenomena.contains_key(id) || db.hypotheses.contains_key(id) || db.anomalies.contains_key(id));
                    if archivable && ui.button("归档到视图").on_hover_text("收起卡片，画布上建立的关系保留，可在视图里找到").clicked() {
                        self.action = Some(Go::Edit(scene, Edit::Remove(id.clone())));
                        ui.close();
                    }
                    if ui.button(if self.is_inside() { "从本层移除" } else { "从画布移除" })
                        .on_hover_text("移出画布并去掉画布上的连线，卡片内容仍在卡片库，可撤销")
                        .clicked()
                    {
                        self.action = Some(Go::Edit(scene, Edit::Discard(id.clone())));
                        ui.close();
                    }
                }
            });
            hit.on_hover_cursor(if over_title {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Grab
            })
            .on_hover_text(
                if db.baselines.contains_key(id) || db.versions.contains_key(id) {
                    "单击看报告 · 双击查看框架 · 右键进入子卡片"
                } else {
                    "单击看报告 · 双击进入子层 · 拖动圆点连线 · 卡片重叠组卡"
                },
            );
        }
        if let Some((src, dst)) = grouping {
            crate::views::graph_canvas::group_hint(&paint, rects[&dst], p);
            if ui.input(|i| i.pointer.primary_released()) {
                self.moving = None;
                self.selection = vec![dst, src];
                self.action = Some(Go::Group);
                crate::views::graph_canvas::request(ui, crate::views::graph_canvas::Inspect::Close);
            }
        }
        if let Some(crate::views::graph_canvas::Wiring::Remove(slot)) =
            crate::views::graph_canvas::wire_handles(ui, area, &rects, &sockets, false, describe)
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
            let label = if st
                .functions
                .get(&dst)
                .is_some_and(|inputs| inputs.contains(&src))
                || st
                    .connections
                    .get(&src)
                    .is_some_and(|targets| targets.contains(&dst))
            {
                "已连接"
            } else {
                if st.functions.contains_key(&dst) {
                    "松开作为输入"
                } else {
                    "松开连接"
                }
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
        if let Some(ext) = egui::DragAndDrop::payload::<library::ExternalDefDrag>(ui.ctx()) {
            if let Some(m) = mouse.filter(|m| area.contains(*m)) {
                let at = m - vec2(100., 28.) * z;
                let r = Rect::from_min_size(at, vec2(347., 212.) * z);
                let title = st
                    .external_defs
                    .get(&ext.0)
                    .map(|d| d.name.as_str())
                    .unwrap_or(ext.0.as_str());
                paint.rect(
                    r,
                    10,
                    p.panel,
                    Stroke::new(1.8, p.flow),
                    egui::StrokeKind::Inside,
                );
                paint.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    title,
                    FontId::proportional(16. * z),
                    p.flow,
                );
                if released {
                    self.action = Some(Go::NewExternal(ext.0.clone(), Some(to_point(at))));
                    egui::DragAndDrop::take_payload::<library::ExternalDefDrag>(ui.ctx());
                }
            }
        }
        bg.context_menu(|ui| {
            if self.mode == Mode::Reasoning {
                self.research_editor.research_menu(ui, &g.graph, "");
            }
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
            if self.selection.len()>1 && ui.button("移出所选卡片    Delete").clicked() {
                self.action=Some(Go::Edit(scene, Edit::RemoveSet(self.selection.clone())));
                ui.close();
            }
            if !self.selection.is_empty() && ui.button("定位所选卡片    Shift+2").clicked() {
                self.focus_set = self.selection.clone();
                ui.close();
            }
            if ui.button("适配全部卡片    Shift+1").clicked() {
                self.fit = true;
                ui.close();
            }
            if self.selection.len() >= 2
                && ui
                    .button(format!("归纳 / 组卡   {}", crate::theme::shortcut("G")))
                    .clicked()
            {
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
                if !st.external_defs.is_empty() {
                    ui.separator();
                    for def in st.external_defs.values() {
                        if ui.button(format!("{} (v{})", def.name, def.version)).clicked() {
                            self.action = Some(Go::NewExternal(def.definition_id.clone(), None));
                            ui.close();
                        }
                    }
                }
            });
            if ui.button("回到原点").clicked() {
                self.pan[idx] = Vec2::ZERO;
                self.zoom[idx] = 1.;
                ui.close();
            }
        });
        self.canvas_dock(ui, area, idx, z, &to_point, st);
    }

    fn canvas_dock(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        idx: usize,
        zoom: f32,
        to_point: &impl Fn(egui::Pos2) -> Point,
        st: &Studio,
    ) {
        if area.width() < 260. || area.height() < 120. {
            return;
        }
        let p = Palette::from_ui(ui);
        let compact = area.width() < 760.;
        let functions_in_rail = !self.rail_closed && self.functions_open;
        let anchor = pos2(area.center().x, area.bottom() - 14.);
        egui::Area::new(ui.make_persistent_id(("canvas-bottom-dock", idx)))
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(anchor)
            .movable(false)
            .fade_in(false)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1., p.border_strong))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .shadow(egui::Shadow {
                        offset: [0, 3],
                        blur: 10,
                        spread: 0,
                        color: Color32::from_black_alpha(if ui.visuals().dark_mode {
                            70
                        } else {
                            22
                        }),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            theme::segmented_bar(ui, |ui| {
                                if theme::compact_segment(
                                    ui,
                                    self.canvas_tool == CanvasTool::Pan,
                                    if compact { "平移" } else { "平移 H" },
                                )
                                .on_hover_text("拖动画布平移 (H) · 按住 Ctrl 拖拽仍可框选")
                                .clicked()
                                {
                                    self.canvas_tool = CanvasTool::Pan;
                                }
                                if theme::compact_segment(
                                    ui,
                                    self.canvas_tool == CanvasTool::Select,
                                    if compact { "选择" } else { "选择 V" },
                                )
                                .on_hover_text("左键直接框选多张卡片 (V)")
                                .clicked()
                                {
                                    self.canvas_tool = CanvasTool::Select;
                                }
                            });
                            ui.separator();
                            let wire_tip = if self.selection.len() == 1
                                && !st.functions.contains_key(&self.selection[0])
                            {
                                "从所选卡片发起连线，拖到目标卡片或功能卡"
                            } else {
                                "从任意卡片右侧圆点拖到目标卡片建立连线"
                            };
                            if ui
                                .add(Button::new(text("连线", 13.)).frame(false))
                                .on_hover_text(wire_tip)
                                .clicked()
                            {
                                if self.selection.len() == 1
                                    && !st.functions.contains_key(&self.selection[0])
                                {
                                    self.wire = Some(self.selection[0].clone());
                                    self.notify(ui, "移到目标卡片点击完成连线，Esc 取消");
                                } else {
                                    self.notify(ui, "拖任意卡片右侧圆点到目标卡即可连线");
                                }
                            }
                            if ui
                                .add(Button::new(text("＋ 卡片", 13.)).frame(false))
                                .on_hover_text("在当前视野居中位置添加已有卡片、笔记或功能卡（双击空白也可呼出）")
                                .clicked()
                            {
                                let pos = area.center();
                                self.quick = Some(super::explorer::Quick {
                                    pos,
                                    at: to_point(pos),
                                    query: String::new(),
                                    first: true,
                                    source: None,
                                });
                            }
                            if ui
                                .add(
                                    Button::new(text(
                                        if self.is_inside() { "＋ 子卡" } else { "＋ 笔记" },
                                        13.,
                                    ))
                                    .frame(false),
                                )
                                .on_hover_text(format!("新建自由笔记卡  {}", theme::shortcut("N")))
                                .clicked()
                            {
                                self.action = Some(Go::NewNote);
                            }
                            if !functions_in_rail {
                                let tool_btn = ui
                                    .add(Button::new(text("功能卡 ▾", 13.)).frame(false))
                                    .on_hover_text("插入内置功能卡（结果比较、指标走势、证据追踪等）");
                                egui::Popup::menu(&tool_btn).show(|ui| {
                                    for tool in api::Tool::ALL {
                                        if ui
                                            .button(tool.label())
                                            .on_hover_text(tool.hint())
                                            .clicked()
                                        {
                                            self.action = Some(Go::NewFunction(tool, None));
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    for def in st.external_defs.values() {
                                        if ui
                                            .button(format!("{} (v{})", def.name, def.version))
                                            .on_hover_text(&def.summary)
                                            .clicked()
                                        {
                                            self.action = Some(Go::NewExternal(
                                                def.definition_id.clone(),
                                                None,
                                            ));
                                            ui.close();
                                        }
                                    }
                                    if ui.button("＋ 导入外部功能卡定义…").clicked() {
                                        self.def_import = Some(String::new());
                                        ui.close();
                                    }
                                });
                            }
                            ui.separator();
                            if ui
                                .add(Button::new(text("−", 14.)).frame(false))
                                .on_hover_text("缩小画布")
                                .clicked()
                            {
                                self.zoom[idx] = (zoom - 0.1).max(0.22);
                            }
                            if ui
                                .add(
                                    Button::new(text(format!("{:.0}%", zoom * 100.), 12.5))
                                        .frame(false),
                                )
                                .on_hover_text("点击重置为 100% 并回到原点")
                                .clicked()
                            {
                                self.pan[idx] = Vec2::ZERO;
                                self.zoom[idx] = 1.;
                            }
                            if ui
                                .add(Button::new(text("＋", 14.)).frame(false))
                                .on_hover_text("放大画布")
                                .clicked()
                            {
                                self.zoom[idx] = (zoom + 0.1).min(1.8);
                            }
                            if ui
                                .add(Button::new(text("适配", 13.)).frame(false))
                                .on_hover_text("适配全部卡片  Shift+1")
                                .clicked()
                            {
                                self.fit = true;
                            }
                            if !compact {
                                ui.separator();
                                if ui
                                    .add_enabled(
                                        self.can_undo,
                                        Button::new(text("撤销", 13.)).frame(false),
                                    )
                                    .on_hover_text(format!("撤销  {}", theme::shortcut("Z")))
                                    .clicked()
                                {
                                    self.action = Some(Go::Replay(false));
                                }
                                if ui
                                    .add_enabled(
                                        self.can_redo,
                                        Button::new(text("重做", 13.)).frame(false),
                                    )
                                    .on_hover_text(if cfg!(target_os = "macos") {
                                        "重做  ⇧⌘Z"
                                    } else {
                                        "重做  Ctrl+Y"
                                    })
                                    .clicked()
                                {
                                    self.action = Some(Go::Replay(true));
                                }
                            }
                        });
                    });
            });
    }
}
