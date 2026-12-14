//! Project-local continuation, experiment triage and read-only source review.
use super::*;
use rc_core::{
    card_library::{relations::runs, version_name},
    workbench::Coverage,
    Role,
};

impl App {
    pub(in crate::shell) fn remember_research(&mut self) {
        if self.tour.is_some() || self.pref_dir.is_none() {
            return;
        }
        let Some((store, db)) = &self.project else {
            return;
        };
        let next = if self.in_studio() {
            if let Some(card) = self.desk.reader.as_ref() {
                Some((card.clone(), 0))
            } else if self.desk.mode == Mode::Study {
                Some((self.desk.study.selected.clone(), self.desk.study.tab))
            } else if self.desk.mode == Mode::Results && !self.desk.cards_mode {
                self.desk.preview.clone().map(|id| (id, 0))
            } else {
                self.desk.active_card().map(|id| (id.to_string(), 0))
            }
        } else if self.in_notebook() {
            self.book.selected.clone().map(|id| (id, 0))
        } else {
            self.focus.as_ref().map(|f| (f.id().to_owned(), 0))
        };
        let Some((id, tab)) = next else {
            return;
        };
        if !(db.experiments.contains_key(&id)
            || db.questions.contains_key(&id)
            || db.versions.contains_key(&id))
        {
            return;
        }
        let target = (id, tab);
        if self.desk.resume.as_ref() != Some(&target) {
            self.desk.resume = Some(target.clone());
            self.prefs.resume.insert(store.root().to_owned(), target);
            if let Err(e) = self.save_prefs() {
                self.error = Some(e);
            }
        }
    }
}

fn needs_check(db: &Db, id: &str) -> bool {
    let cov = Coverage::of(db, id);
    !cov.complete()
        || cov.control_gap()
        || db
            .links
            .runs_of(id)
            .filter_map(|(rid, _)| db.runs.get(rid))
            .any(|r| {
                db.versions.get(&r.version_id).is_some_and(|v| {
                    !v.reproducible()
                        || r.recorded_code
                            .as_ref()
                            .is_some_and(|c| c.warning(v).is_some())
                        || api::run_changes(v, r)
                            .iter()
                            .any(|(kind, _)| kind == "参数")
                })
            })
}

impl Desk {
    pub(super) fn daily_start(&mut self, ui: &mut Ui, db: &Db, g: &Library, o: &api::Overview) {
        let p = Palette::from_ui(ui);
        let last = self.resume.as_ref().filter(|(id, _)| g.find(id).is_some());
        let picked = last
            .cloned()
            .or_else(|| o.recent.first().cloned().map(|s| (s, 0)))
            .or_else(|| db.questions.keys().next().cloned().map(|s| (s, 0)));
        let pending = o
            .recent
            .iter()
            .filter(|id| needs_check(db, id))
            .collect::<Vec<_>>();
        let any = picked.as_ref().and_then(|(id, _)| g.find(id));
        theme::card_frame(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    text(
                        if last.is_some() {
                            "继续上次研究"
                        } else if any.is_some() {
                            "最近研究"
                        } else {
                            "开始研究"
                        },
                        13.,
                    )
                    .color(p.flow)
                    .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("导入运行")
                        .on_hover_text("从项目 runs 和登记目录读取 rc_run.json")
                        .clicked()
                    {
                        self.action = Some(Go::ImportRuns);
                    }
                    if ui.button("导入材料").clicked() {
                        self.action = Some(Go::Page(Page::Submissions));
                    }
                });
            });
            if let Some(((id, tab), card)) = picked.as_ref().zip(any) {
                let open = if db.questions.contains_key(id) {
                    Go::Study(id.clone(), *tab)
                } else if db.experiments.contains_key(id) {
                    Go::Review(Some(id.clone()), false)
                } else {
                    Go::Open(id.clone())
                };
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 112.).max(96.);
                    let (area, title) = ui.allocate_exact_size(vec2(w, 32.), Sense::click());
                    cell(ui, area, &card.title, 18., p.ink);
                    let title = title.on_hover_text(&card.title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(
                            ui,
                            if db.experiments.contains_key(id) {
                                "核对结果  →"
                            } else {
                                "继续  →"
                            },
                        )
                        .clicked()
                            || title.clicked()
                        {
                            self.action = Some(open);
                        }
                    });
                });
                let summary = if !card.body.is_empty() {
                    &card.body
                } else {
                    &card.meta
                };
                ui.add(egui::Label::new(text(summary, 13.).color(p.muted)).truncate())
                    .on_hover_text(summary);
            } else {
                ui.label(text("从研究问题、已有模型或一份运行记录开始", 18.).strong());
                ui.horizontal_wrapped(|ui| {
                    if link(ui, "新建研究问题") {
                        self.action = Some(Go::Mode(Mode::Study));
                    }
                    if link(ui, "添加基线模型") {
                        self.action = Some(Go::Tree(View::Versions));
                    }
                });
            }
            ui.add_space(3.);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if link(ui, &format!("待核对实验  {}", pending.len())) {
                    self.action = Some(Go::Review(None, true));
                }
                ui.separator();
                if link(ui, "比较实验") {
                    self.compare_picks.clear();
                    self.action = Some(Go::Review(None, false));
                }
                ui.separator();
                if link(ui, "核对模型改动") {
                    self.action = Some(Go::Mode(Mode::Methods));
                }
                ui.separator();
                if link(ui, &format!("研究问题  {}", o.questions)) {
                    self.action = Some(Go::Mode(Mode::Study));
                }
            });
        });
        ui.add_space(8.);
    }

    pub(super) fn review_list(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        g: &Library,
        items: &mut Vec<(Id, Vec<Id>)>,
    ) {
        let p = Palette::from_ui(ui);
        self.compare_picks
            .retain(|id| db.experiments.contains_key(id));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.only_pending, false, "全部");
            ui.selectable_value(&mut self.only_pending, true, "待核对")
                .on_hover_text("待补测、缺少对照或消融、源码快照不完整、版本与实测不一致");
            if self.only_pending {
                items.retain(|(id, _)| needs_check(db, id));
            }
            ui.weak(format!("{} 项", items.len()));
            ui.separator();
            let n = self.compare_picks.len();
            if ui
                .add_enabled(n >= 2, Button::new(format!("比较所选 ({n})")))
                .on_disabled_hover_text("请勾选至少两项实验")
                .clicked()
            {
                self.action = Some(Go::Pair(self.compare_picks.clone()));
            }
            if n > 0 && ui.button("清空").clicked() {
                self.compare_picks.clear();
            }
            if !self.view_query.is_empty() && ui.button("清除搜索").clicked() {
                self.view_query.clear();
            }
            if n < 2 {
                ui.weak("勾选两项进行比较");
            }
        });
        if items.is_empty() {
            ui.add_space(16.);
            ui.label(if db.experiments.is_empty() {
                "还没有实验，可以新建实验或导入已有材料。"
            } else if self.only_pending {
                "当前范围没有待核对的实验。"
            } else {
                "没有匹配的实验。"
            });
            if ui.button("显示全部实验").clicked() {
                self.action = Some(Go::Review(None, false));
            }
            return;
        }
        let w = ui.available_width();
        let h = ui.available_height().max(120.);
        let split = w >= 685.;
        let list_w = if split {
            (w * 0.37).clamp(270., 420.)
        } else {
            w
        };
        let list_h = if split { h } else { (h * 0.38).min(220.) };
        let active = self
            .preview
            .as_ref()
            .filter(|k| items.iter().any(|(id, _)| id == *k))
            .unwrap_or(&items[0].0)
            .clone();
        let mut show = |ui: &mut Ui| {
            ui.allocate_ui_with_layout(vec2(list_w, list_h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list_w);
                ui.set_height(list_h);
                egui::ScrollArea::vertical()
                    .id_salt("experiment-picks")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (id, versions) in items.iter() {
                            let exp = &db.experiments[id];
                            let chosen = &active == id;
                            let cov = Coverage::of(db, id);
                            let (rect, row) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 76.),
                                Sense::click(),
                            );
                            let over = row.hovered() || row.has_focus();
                            ui.painter().rect_filled(
                                rect,
                                9,
                                if chosen {
                                    p.flow_bg
                                } else if over {
                                    p.control_hover
                                } else {
                                    p.panel
                                },
                            );
                            let check = Rect::from_center_size(
                                pos2(rect.left() + 20., rect.center().y),
                                vec2(28., 34.),
                            );
                            let mut checked = self.compare_picks.contains(id);
                            let tick = ui
                                // The row above owns its full height. Placing the checkbox must
                                // not move the layout cursor back to its own bottom edge.
                                .place(check, egui::Checkbox::without_text(&mut checked))
                                .on_hover_text("加入或移出比较");
                            if tick.changed() {
                                toggle(&mut self.compare_picks, id, true);
                            }
                            let x = rect.left() + 40.;
                            let block = |y, h| {
                                Rect::from_min_size(
                                    pos2(x, rect.top() + y),
                                    vec2(rect.width() - 52., h),
                                )
                            };
                            line(
                                ui,
                                block(8., 37.),
                                &exp.title,
                                14.,
                                if chosen { p.flow } else { p.ink },
                                2,
                            );
                            let status = if !cov.assessed {
                                "待实测"
                            } else if !cov.missing.is_empty() {
                                "待补测"
                            } else if cov.control_gap() {
                                "待补对照"
                            } else {
                                "已有实测"
                            };
                            cell(
                                ui,
                                block(48., 22.),
                                &format!(
                                    "E{}    {}   ·   {} 个版本",
                                    exp.seq,
                                    status,
                                    versions.len()
                                ),
                                12.5,
                                p.muted,
                            );
                            if row.double_clicked() {
                                self.action = Some(Go::Jump(Jump::ExperimentResults(id.clone())));
                            } else if row.clicked() && !tick.changed() {
                                self.preview = Some(id.clone());
                            }
                            if row.hovered() {
                                row.on_hover_text(&exp.title);
                            }
                        }
                    });
            });
            let id = self
                .preview
                .as_ref()
                .filter(|k| items.iter().any(|(i, _)| i == *k))
                .unwrap_or(&items[0].0)
                .clone();
            let size = vec2(ui.available_width(), ui.available_height());
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                theme::card_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt(("run-review", &id, &self.view_version))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.experiment_details(ui, db, g, &id);
                        });
                });
            });
        };
        if split {
            ui.with_layout(Layout::left_to_right(Align::Min), &mut show);
        } else {
            show(ui);
        }
    }
    fn experiment_details(&mut self, ui: &mut Ui, db: &Db, g: &Library, id: &str) {
        let p = Palette::from_ui(ui);
        let experiment = &db.experiments[id];
        let version = self.view_version.as_deref();
        ui.label(text(&experiment.title, 17.).strong());
        ui.horizontal_wrapped(|ui| {
            if link(ui, "指标明细") {
                self.action = Some(Go::Jump(Jump::ExperimentResults(id.into())));
            }
            if ui.button("关联运行").clicked() {
                self.action = Some(Go::Jump(Jump::EditExperimentLinks(id.into())));
            }
            if ui.button("记异常").clicked() {
                self.action = Some(Go::Sample(id.into(), version.map(str::to_owned)));
            }
            if ui.button("打开实验卡").clicked() {
                self.action = Some(Go::Related(id.into(), version.map(str::to_owned)));
            }
        });
        let questions = db
            .links
            .targets(id, Role::Addresses)
            .chain(
                db.links
                    .targets(id, Role::Tests)
                    .flat_map(|h| db.links.targets(h, Role::Addresses)),
            )
            .collect::<std::collections::BTreeSet<_>>();
        for q in questions
            .into_iter()
            .filter_map(|key| db.questions.get(key))
        {
            if ui.link(format!("Q{}   {}", q.seq, q.title)).clicked() {
                self.action = Some(Go::Study(q.id.clone(), 0));
            }
        }
        let tested = db.links.targets(id, Role::Tests).collect::<Vec<_>>();
        if !tested.is_empty() {
            ui.collapsing(format!("假设与判定   {}", tested.len()), |ui| {
                for key in tested {
                    if let Some(card) = g.find(key) {
                        if ui.link(&card.title).clicked() {
                            self.action = Some(Go::Open(key.clone()));
                        }
                        for result in db
                            .verdicts
                            .values()
                            .filter(|v| v.experiment_id == id && &v.hypothesis_id == key)
                        {
                            ui.label(format!(
                                "{}   {}",
                                result.verdict.label(),
                                result.conditions
                            ));
                        }
                    }
                }
            });
        }
        if version.is_none() {
            if let Some(card) = g.find(id).filter(|f| !f.body.is_empty()) {
                ui.label(text(&card.body, 14.).color(p.muted));
            }
        }
        let scope = runs(db, id, version);
        let cov = Coverage::of(db, id);
        if version.is_none() {
            for key in &cov.missing {
                ui.colored_label(p.warn, format!("待补测   {}", version_name(db, key)));
            }
            if cov.control_gap() {
                ui.colored_label(p.warn, "对照或消融不完整，结论需核对。");
            }
        }
        ui.separator();
        ui.label(text(format!("实际运行   {}", scope.len()), 15.).strong());
        if scope.is_empty() {
            ui.weak("尚未关联运行。导入后点「关联运行」建立联系。");
        }
        for run in scope.into_iter().rev() {
            let Some(v) = db.versions.get(&run.version_id) else {
                continue;
            };
            ui.push_id(&run.id, |ui| {
                let name = version_name(db, &v.id);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(Button::new(text(&name, 14.).strong().color(p.flow)).frame(false))
                        .on_hover_text("打开版本报告")
                        .clicked()
                    {
                        self.action = Some(Go::Open(v.id.clone()));
                    }
                    if !run.finished {
                        ui.colored_label(p.warn, "运行中");
                    }
                    if let Some(jump) = crate::views::project_tree::architecture(db, &v.id) {
                        if ui.button("结构与源码").clicked() {
                            self.action = Some(Go::Jump(jump));
                        }
                    }
                });
                ui.weak(format!("{}   ·   seed {}", run.id, run.seed));
                if let Some(code) = &run.recorded_code {
                    ui.label(
                        text(
                            format!("登记 Git   {}     实际 Git   {}", v.commit, code.commit),
                            13.,
                        )
                        .monospace(),
                    );
                    if let Some(hash) = &code.diff_hash {
                        ui.weak(format!("改动指纹   {hash}"));
                    }
                    for file in &code.files {
                        ui.label(text(file, 13.).monospace().color(p.muted));
                    }
                } else {
                    ui.weak(format!(
                        "版本 Git   {}    ·    运行未单独记录提交",
                        if v.commit.is_empty() {
                            "未提供"
                        } else {
                            &v.commit
                        }
                    ));
                }
                if !v.reproducible() {
                    ui.colored_label(p.warn, "旧版改动快照不完整，请核对源码。");
                }
                for (tag, msg) in api::run_changes(v, run) {
                    ui.colored_label(
                        if tag == "缺记录" { p.muted } else { p.warn },
                        format!("登记 → 实际    {msg}"),
                    );
                }
                for msg in &v.changes_summary {
                    ui.label(text(msg, 13.).color(p.muted));
                }
                let diffs = api::version_changes(db, &v.id);
                if !diffs.is_empty() {
                    ui.collapsing(format!("相比父版本   {} 项", diffs.len()), |ui| {
                        for (k, v) in diffs {
                            ui.label(format!("{k}   {v}"));
                        }
                    });
                }
                if !run.metrics.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for (key, value) in &run.metrics {
                            ui.label(text(format!("{key}   {value}"), 14.).color(p.flow));
                        }
                    });
                }
                if !run.evals.is_empty() {
                    ui.collapsing(format!("切片与指标   {} 条", run.evals.len()), |ui| {
                        for ev in &run.evals {
                            ui.label(format!(
                                "{}   {}",
                                crate::views::cards::condition(db, ev),
                                crate::views::cards::raw_value(db, ev)
                            ));
                        }
                    });
                }
                ui.separator();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_height_rows_and_independent_compare_checkboxes() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(
            &ctx,
            Options {
                space: Some(dir.path().to_owned()),
                demo: true,
                page: Some(crate::StartPage::Work(Page::Overview)),
                ..Default::default()
            },
        )
        .unwrap();
        app.desk.change(Mode::Results);
        let frame = |app: &mut App, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(985., 760.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| app.content(ui));
                },
            )
        };
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
        let rows = out
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let name = t.galley.text();
                (name.starts_with("E1    ") || name.starts_with("E2    ")).then_some(s.clip_rect)
            })
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 2);
        assert!(
            rows[1].top() - rows[0].top() >= 76.,
            "row overlap: {rows:?}"
        );
        for row in rows {
            let pos = pos2(row.left() - 20., row.top() - 10.);
            for pressed in [true, false] {
                frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        }
        assert_eq!(app.desk.compare_picks.len(), 2);
        assert!(app.desk.preview.is_none());
    }
}
