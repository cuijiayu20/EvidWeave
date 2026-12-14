//! A read-only projection of the same direct links as the card menu.
use super::*;
use crate::views::{graph_canvas, project_tree, tree_names};
use rc_core::studio::{Content, Face, Library, Studio};

impl Canvas {
    pub(crate) fn relation_center(&self) -> Option<&str> {
        (!self.center.is_empty()).then_some(&self.center)
    }

    pub(crate) fn relations_sidebar(&mut self, ui: &mut Ui, db: &Db, space: &Db) {
        let Some(project) = &db.project else { return };
        let g = Library::new(db, space, &project.studio);
        ui.horizontal(|ui| {
            ui.strong("中心卡片");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("重置").clicked() {
                    self.filter = Default::default();
                    self.query.clear();
                }
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("搜索卡片、模型或版本")
                .desired_width(f32::INFINITY),
        );
        let query = self.query.trim().to_lowercase();
        let mut groups = BTreeMap::new();
        for c in &g.cards {
            if !query.is_empty() {
                let all = format!("{} {} {}", c.title, c.label, c.meta).to_lowercase();
                if !query.split_whitespace().all(|w| all.contains(w)) {
                    continue;
                }
            } else if g.graph.nodes.contains_key(&c.id) && !self.filter.matches(&g.graph, &c.id, "")
            {
                continue;
            }
            groups
                .entry(
                    if db.baselines.contains_key(&c.id) || db.versions.contains_key(&c.id) {
                        "模型与版本"
                    } else {
                        c.label.as_str()
                    },
                )
                .or_insert_with(Vec::new)
                .push(c);
        }
        if self.filter != library::Filter::default() && ui.link("全部分类").clicked() {
            self.filter = Default::default();
        }
        let mut pick = None;
        egui::ScrollArea::vertical()
            .id_salt(("relation-list", &query))
            .show(ui, |ui| {
                for (label, cards) in groups {
                    let focused = cards.iter().any(|c| c.id == self.center);
                    egui::CollapsingHeader::new(format!("{label} · {}", cards.len()))
                        .id_salt(("relations", label, query.is_empty()))
                        .default_open(!query.is_empty() || focused)
                        .show(ui, |ui| {
                            let mut row = |ui: &mut Ui, c: &Face| {
                                let title = if db.versions.contains_key(&c.id) {
                                    tree_names::version_caption(db, &c.id)
                                } else {
                                    c.title.clone()
                                };
                                if ui
                                    .selectable_label(self.center == c.id, &title)
                                    .on_hover_text(&c.title)
                                    .clicked()
                                {
                                    pick = Some(c.id.clone());
                                }
                            };
                            if label == "模型与版本" {
                                graph_canvas::version_folders(
                                    ui,
                                    db,
                                    &cards,
                                    !query.is_empty(),
                                    &mut row,
                                );
                            } else {
                                for c in cards {
                                    ui.push_id(&c.id, |ui| row(ui, c));
                                }
                            }
                        });
                }
            });
        if let Some(key) = pick {
            self.focus(&key);
            self.relation_filter.clear();
        }
    }

    pub(crate) fn relations_view(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        space: &Db,
    ) -> Option<JumpTarget> {
        let st = &db.project.as_ref()?.studio;
        let g = Library::new(db, space, st);
        if g.find(&self.center).is_none() {
            if let Some(card) = g
                .cards
                .iter()
                .find(|c| c.experiment)
                .or_else(|| g.cards.first())
            {
                self.focus(&card.id);
            }
        }
        let Some(center) = g.find(&self.center) else {
            ui.weak("项目还没有卡片");
            return None;
        };
        let links = g.linked(db, std::slice::from_ref(&center.id));
        let p = Palette::from_ui(ui);
        let mut back = false;
        let mut change = None;
        let mut jump = None;
        let kinds = links
            .keys()
            .filter_map(|id| g.find(id))
            .map(|c| c.label.as_str())
            .collect::<BTreeSet<_>>();
        if !kinds.contains(self.relation_kind.as_str()) {
            self.relation_kind.clear();
        }
        ui.horizontal_wrapped(|ui| {
            if !self.previous.is_empty() {
                back = ui.button("← 上一张").clicked();
            }
            ui.selectable_value(&mut self.relation_graph, false, "列表");
            ui.selectable_value(&mut self.relation_graph, true, "关系图");
            ui.separator();
            egui::ComboBox::from_id_salt("relations-kind")
                .width(112.)
                .selected_text(if self.relation_kind.is_empty() {
                    "全部类型"
                } else {
                    &self.relation_kind
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.relation_kind, String::new(), "全部类型");
                    for kind in kinds {
                        ui.selectable_value(&mut self.relation_kind, kind.to_owned(), kind);
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.relation_filter)
                    .desired_width(176.)
                    .hint_text("搜索卡片或关系"),
            );
            if (!self.relation_kind.is_empty() || !self.relation_filter.is_empty())
                && ui.link("清除筛选").clicked()
            {
                self.relation_kind.clear();
                self.relation_filter.clear();
            }
        });
        if back {
            self.back();
            self.relation_kind.clear();
            self.relation_filter.clear();
            ui.ctx().request_repaint();
            return None;
        }
        let q = self.relation_filter.trim().to_lowercase();
        let mut groups = BTreeMap::new();
        for (id, reasons) in &links {
            let Some(c) = g.find(id) else { continue };
            if !self.relation_kind.is_empty() && c.label != self.relation_kind {
                continue;
            }
            let why = reasons.iter().cloned().collect::<Vec<_>>().join(" · ");
            let search = format!("{} {} {}", c.title, c.label, why).to_lowercase();
            if !q.split_whitespace().all(|word| search.contains(word)) {
                continue;
            }
            let rank = match c.label.as_str() {
                "模型" => 0,
                "模型版本" => 1,
                "实验" => 2,
                "评测结果" => 3,
                _ => 4,
            };
            groups
                .entry((rank, c.label.as_str()))
                .or_insert_with(Vec::new)
                .push((c, why));
        }
        ui.add_space(8.);
        let h = ui.available_height().max(130.);
        let w = ui.available_width();
        let left = (w * 0.36).clamp(170., 405.).min(w * 0.48);
        let selected = g.find(&self.selected).filter(|c| {
            groups
                .values()
                .any(|rows| rows.iter().any(|(other, _)| other.id == c.id))
        });
        if !self.relation_graph {
            let count: usize = groups.values().map(Vec::len).sum();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    ui.horizontal(|ui| {
                        ui.strong("直接关联");
                        ui.weak(format!("{} / {}", count, links.len()));
                    });
                    ui.add_space(4.);
                    if ui
                        .add_sized(
                            [left - 6., 32.],
                            egui::Button::new(theme::text(&center.title, 14.).strong())
                                .truncate()
                                .selected(selected.is_none()),
                        )
                        .on_hover_text(&center.title)
                        .clicked()
                    {
                        self.selected = center.id.clone();
                    }
                    ui.separator();
                    if count == 0 {
                        ui.weak(if links.is_empty() {
                            "这张卡还没有直接关联"
                        } else {
                            "没有匹配的关联，请尝试清除筛选。"
                        });
                    }
                    egui::ScrollArea::vertical()
                        .id_salt(("links-master", &center.id, &q, &self.relation_kind))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 6.).max(80.));
                            for ((_, label), mut entries) in groups {
                                entries.sort_by(|a, b| a.0.title.cmp(&b.0.title));
                                ui.add_space(6.);
                                ui.label(
                                    theme::text(format!("{}   {}", label, entries.len()), 12.)
                                        .color(p.muted),
                                );
                                for (card, why) in entries {
                                    let chosen = card.id == self.selected;
                                    let (rect, hit) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 54.),
                                        Sense::click(),
                                    );
                                    if chosen || hit.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            9,
                                            if chosen { p.flow_bg } else { p.control_hover },
                                        );
                                    }
                                    let mut line = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(rect.shrink2(vec2(10., 6.)))
                                            .layout(Layout::top_down(Align::Min)),
                                    );
                                    line.spacing_mut().item_spacing.y = 2.;
                                    line.add(
                                        egui::Label::new(
                                            theme::text(&card.title, 14.).color(if chosen {
                                                p.flow
                                            } else {
                                                p.ink
                                            }),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    line.add(
                                        egui::Label::new(theme::text(&why, 12.).color(p.muted))
                                            .truncate()
                                            .selectable(false),
                                    );
                                    let hit = hit
                                        .on_hover_text(format!(
                                            "{}\n{}\n双击设为中心",
                                            card.title, why
                                        ))
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if hit.double_clicked() {
                                        change = Some(card.id.clone());
                                    } else if hit.clicked() {
                                        self.selected = card.id.clone();
                                        ui.ctx().request_repaint();
                                    }
                                }
                            }
                        });
                });
                ui.separator();
                ui.add_space(6.);
                let right = ui.available_width();
                ui.allocate_ui_with_layout(vec2(right, h), Layout::top_down(Align::Min), |ui| {
                    let card = selected.unwrap_or(center);
                    ui.set_width(right);
                    theme::card_frame(&p).inner_margin(18).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt(("links-detail", &center.id, &card.id))
                            .max_height((h - 40.).max(96.))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if selected.is_some() {
                                        if ui
                                            .link("中心卡片")
                                            .on_hover_text(&center.title)
                                            .clicked()
                                        {
                                            self.selected = center.id.clone();
                                        }
                                        ui.weak("/");
                                    }
                                    ui.colored_label(p.flow, &card.label);
                                });
                                ui.add_space(6.);
                                ui.label(theme::text(&card.title, 19.).strong());
                                if let Some(why) = links.get(&card.id) {
                                    ui.weak(why.iter().cloned().collect::<Vec<_>>().join(" · "));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if selected.is_some() && ui.button("以此为中心").clicked()
                                    {
                                        change = Some(card.id.clone());
                                    }
                                    if ui.button("打开记录").clicked() {
                                        self.card_request = Some((card.id.clone(), false));
                                    }
                                    if ui.button("进入子卡片").clicked() {
                                        self.card_request = Some((card.id.clone(), true));
                                    }
                                    if let Some(v) = g.framework_version(db, &card.id, None) {
                                        if ui.link("查看框架").clicked() {
                                            jump = project_tree::architecture(db, &v);
                                        }
                                    }
                                });
                                ui.add_space(6.);
                                ui.separator();
                                show_details(ui, db, &g, st, card);
                            });
                    });
                });
            });
        } else {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    egui::ScrollArea::vertical()
                        .id_salt(("relation-detail", &self.center, &self.selected))
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .fill(p.flow_bg)
                                .stroke(Stroke::new(1., p.flow))
                                .inner_margin(13)
                                .corner_radius(10)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.colored_label(p.flow, format!("中心 · {}", center.label));
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                theme::text(&center.title, 17.).strong(),
                                            )
                                            .wrap()
                                            .sense(Sense::click()),
                                        )
                                        .clicked()
                                    {
                                        self.selected = center.id.clone();
                                    }
                                });
                            ui.add_space(12.);
                            let card = selected.unwrap_or(center);
                            if selected.is_some() {
                                if ui.link("以此为中心").clicked() {
                                    change = Some(card.id.clone());
                                }
                                ui.strong(&card.title);
                            }
                            let sources = g.source_versions(db, &center.id, None);
                            let matching: Vec<_> = sources
                                .iter()
                                .filter(|v| {
                                    rc_core::derive::baseline_of_version(db, v)
                                        .is_some_and(|m| m.id == card.id)
                                })
                                .collect();
                            let versions = if matching.is_empty() {
                                g.framework_version(db, &card.id, None)
                                    .into_iter()
                                    .collect::<Vec<_>>()
                            } else {
                                matching.into_iter().cloned().collect()
                            };
                            for v in versions {
                                if ui
                                    .link(format!(
                                        "查看框架 · {}",
                                        tree_names::version_caption(db, &v)
                                    ))
                                    .clicked()
                                {
                                    jump = project_tree::architecture(db, &v);
                                }
                            }
                            show_details(ui, db, &g, st, card);
                        });
                });
                let right = ui.available_width();
                ui.allocate_ui_with_layout(vec2(right, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(right);
                    if groups.is_empty() {
                        ui.weak(if q.is_empty() {
                            "没有直接关联"
                        } else {
                            "没有匹配的关联"
                        });
                    }
                    egui::ScrollArea::vertical()
                        .id_salt(("direct-relations", &center.id, &q))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let x = ui.cursor().left() + 9.;
                            let start = ui.cursor().top();
                            let stroke = Stroke::new(1.35, p.border_strong);
                            for ((_, label), mut entries) in groups {
                                entries.sort_by(|a, b| a.0.title.cmp(&b.0.title));
                                ui.horizontal(|ui| {
                                    ui.add_space(20.);
                                    ui.strong(format!("{label} · {}", entries.len()));
                                });
                                for (card, why) in entries {
                                    let chosen = self.selected == card.id;
                                    let top = ui.cursor().top();
                                    ui.horizontal_top(|ui| {
                                        ui.add_space(24.);
                                        let frame = egui::Frame::new()
                                            .fill(if chosen { p.flow_bg } else { p.panel })
                                            .stroke(Stroke::new(
                                                1.,
                                                if chosen { p.flow } else { p.line },
                                            ))
                                            .inner_margin(10)
                                            .corner_radius(9)
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.colored_label(p.flow, &why);
                                                ui.add(
                                                    egui::Label::new(theme::text(&card.title, 15.))
                                                        .wrap(),
                                                );
                                            });
                                        let rect = frame.response.rect;
                                        let y = rect.center().y;
                                        ui.painter().line_segment(
                                            [egui::pos2(x, top - 10.), egui::pos2(x, y)],
                                            stroke,
                                        );
                                        ui.painter().line_segment(
                                            [egui::pos2(x, y), rect.left_center()],
                                            stroke,
                                        );
                                        ui.painter().circle_filled(egui::pos2(x, y), 3., p.flow);
                                        let hit = ui
                                            .interact(
                                                rect,
                                                ui.make_persistent_id(("neighbor", &card.id)),
                                                Sense::click(),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if hit.double_clicked() {
                                            change = Some(card.id.clone());
                                        } else if hit.clicked() {
                                            self.selected = card.id.clone();
                                            ui.ctx().request_repaint();
                                        }
                                    });
                                    ui.add_space(5.);
                                }
                            }
                            let end = ui.cursor().top() - 37.;
                            if end > start {
                                ui.painter().line_segment(
                                    [egui::pos2(x, start), egui::pos2(x, end)],
                                    stroke,
                                );
                            }
                        });
                });
            });
        }
        if let Some(id) = change {
            self.focus(&id);
            self.relation_filter.clear();
            ui.ctx().request_repaint();
        }
        jump
    }
}

fn show_details(ui: &mut Ui, db: &Db, g: &Library, st: &Studio, c: &Face) {
    if !c.meta.is_empty() {
        ui.weak(&c.meta);
    }
    if !c.body.is_empty() {
        ui.label(&c.body);
    }
    for (key, value) in g.attributes(db, &c.id) {
        if !value.is_empty() {
            ui.weak(key);
            ui.label(value);
        }
    }
    if let Some(doc) = st.documents.get(&c.id) {
        for (k, v) in &doc.properties {
            ui.weak(k);
            ui.label(v);
        }
        for block in &doc.blocks {
            match block {
                Content::Paragraph(s) | Content::Heading(s) if *s == c.body => continue,
                Content::Heading(s) => {
                    ui.strong(s);
                }
                Content::Paragraph(s) | Content::Formula(s) => {
                    ui.label(s);
                }
                Content::Mention(key) => {
                    if let Some(f) = g.find(key) {
                        ui.colored_label(Palette::from_ui(ui).flow, &f.title);
                    }
                }
                Content::Table(rows) => {
                    crate::views::table::show(ui, rows, &|_, _| false, 13.);
                }
                Content::Picture(_) => {
                    ui.weak("图片附件");
                }
            }
        }
    }
}
