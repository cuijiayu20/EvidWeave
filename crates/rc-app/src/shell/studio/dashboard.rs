use super::*;
use api::dashboard::Section::*;
impl Desk {
    pub(super) fn home(&mut self, ui: &mut Ui, db: &Db, g: &Library, st: &Studio) {
        let p = Palette::from_ui(ui);
        let o = api::overview(db);
        let config = st.dashboard.clone().unwrap_or_default();
        egui::ScrollArea::vertical()
            .id_salt("project-dashboard")
            .show(ui, |ui| {
                for (i, block) in config.panels.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        let title = if !block.title.is_empty() {
                            block.title.as_str()
                        } else {
                            match block.kind {
                                Stats => "",
                                Progress => "实验进度",
                                Recent => "最近实验",
                                Pending => "尚未实测",
                                Observations => "最近观察",
                                Computations => "计算图",
                                Pinned => "置顶卡片",
                            }
                        };
                        if !title.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(text(title, 17.).strong());
                                if block.kind == Recent && link(ui, "全部实验") {
                                    self.action = Some(Go::Mode(Mode::Results));
                                }
                            });
                            ui.add_space(4.);
                        }
                        match block.kind {
                            Stats => {
                                let cols = if ui.available_width() < 530. { 2 } else { 4 };
                                let entries = [
                                    ("研究问题", o.questions, p.hyp),
                                    ("实验", o.experiments, p.flow),
                                    ("模型", o.models, p.ok),
                                    ("观察", o.observations, p.warn),
                                ];
                                for (n, ch) in entries.chunks(cols).enumerate() {
                                    ui.columns(cols, |columns| {
                                        for (j, (col, (label, count, color))) in
                                            columns.iter_mut().zip(ch).enumerate()
                                        {
                                            let r = panel(col).show(col, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(text(*label, 14.).color(p.muted));
                                                ui.label(
                                                    text(count.to_string(), 26.)
                                                        .strong()
                                                        .color(*color),
                                                );
                                            });
                                            if col
                                                .interact(
                                                    r.response.rect,
                                                    col.scope_id().with(*label),
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                self.action = Some(match n * cols + j {
                                                    0 => Go::Tree(View::Questions),
                                                    1 => Go::Mode(Mode::Results),
                                                    2 => Go::Tree(View::Versions),
                                                    _ => Go::Page(Page::Phenomena),
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                            Progress => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        text(
                                            format!("已实测 {} / {}", o.measured, o.experiments),
                                            15.,
                                        )
                                        .strong(),
                                    );
                                    ui.weak(format!(
                                        "{} 项待测   ·   {} 组比较",
                                        o.todo, o.comparisons
                                    ));
                                });
                                let (r, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 6.),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(r, 3, p.track);
                                if o.measured > 0 {
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            r.min,
                                            vec2(
                                                r.width() * o.measured as f32
                                                    / o.experiments.max(1) as f32,
                                                6.,
                                            ),
                                        ),
                                        3,
                                        p.flow,
                                    );
                                }
                            }
                            _ => {
                                let ids = block.resolve(db, g, &o);
                                if ids.is_empty() {
                                    if block.kind == Computations {
                                        if link(ui, "新建计算图示例") {
                                            self.action = Some(Go::Edit(
                                                Scene::Mixed,
                                                Edit::ExampleFlow(api::fresh()),
                                            ));
                                        }
                                    } else {
                                        ui.weak(match block.kind {
                                            Pending => "没有待测实验",
                                            Recent => "还没有实验",
                                            _ => "暂无记录",
                                        });
                                    }
                                }
                                if matches!(block.kind, Pinned | Recent) {
                                    let cols = ((ui.available_width() / 250.) as usize)
                                        .clamp(1, 3)
                                        .min(ids.len().max(1));
                                    for batch in ids.chunks(cols) {
                                        ui.columns(cols, |u| {
                                            for (col, id) in u.iter_mut().zip(batch) {
                                                if let Some(c) = g.find(id) {
                                                    self.tile(col, db, g, c, true);
                                                } else {
                                                    col.weak("卡片已不可用");
                                                }
                                            }
                                        });
                                    }
                                } else {
                                    for id in ids {
                                        if let Some(c) = g.find(&id) {
                                            ui.horizontal(|ui| {
                                                if block.kind == Computations {
                                                    ui.label(text(&c.meta, 12.).color(p.flow));
                                                }
                                                let hit = ui
                                                    .add(
                                                        Button::new(
                                                            text(&c.title, 14.).color(p.ink),
                                                        )
                                                        .frame(false)
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&c.title);
                                                if hit.double_clicked() {
                                                    self.action = Some(Go::Dive(id.clone()));
                                                } else if hit.clicked() {
                                                    self.defer_title(ui, &id);
                                                }
                                                hit.context_menu(|ui| {
                                                    card_menu(ui, c, &mut self.action);
                                                    library::records(
                                                        ui,
                                                        db,
                                                        g,
                                                        std::slice::from_ref(&id),
                                                        false,
                                                        &mut self.action,
                                                        &mut self.links_filter,
                                                    );
                                                });
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    });
                    ui.add_space(16.);
                }
            });
    }
}
