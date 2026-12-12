//! R13 评测比较。临时选择只放在界面里，保存后可从两组原始评测回查。
use super::{badge, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{Frame, ScrollArea, TextEdit, Ui};
use rc_core::comparison::{context_fields, latest_context, ComparisonCounts};
use rc_core::{
    format_timestamp_ms, new_id, now_ms, Comparison, Db, EvalRecord, Id, Kind, Role, Run,
};

#[derive(Default)]
pub struct ComparisonState {
    opened: bool,
    pub(super) selected: Option<Id>,
    draft: Comparison,
    overlap: String,
    pub(super) query: String,
    eval_query: String,
}

impl ComparisonState {
    pub fn focus(&mut self, id: &str) {
        self.selected = Some(id.to_owned());
        self.query.clear();
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let p = Palette::from_ui(ui);
        let counts = ComparisonCounts::for_db(db);
        let pending = self.draft != Comparison::default() || !self.overlap.is_empty();
        // Present saved results on first entry, while respecting explicit links
        // and keeping an in-progress selection when the user returns.
        if !self.opened {
            self.opened = true;
            if self.selected.is_none() && !pending {
                self.selected = db
                    .comparisons
                    .values()
                    .max_by_key(|c| c.created_at)
                    .map(|c| c.id.clone());
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text("评测比较", theme::TITLE).strong());
            badge(
                ui,
                &format!(
                    "{} 组比较 · {} 条评测 · {} 次运行（去重）",
                    counts.comparisons, counts.evaluations, counts.runs
                ),
                p.flow,
                p.flow_bg,
            );
            if ui
                .selectable_label(
                    self.selected.is_none(),
                    if pending {
                        "返回比较草稿"
                    } else {
                        "＋ 新建比较"
                    },
                )
                .clicked()
            {
                self.selected = None;
            }
        });
        if !db.comparisons.is_empty() {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("搜索比较标题、版本、实验或评测")
                    .desired_width(330.0),
            );
            let q = self.query.trim().to_lowercase();
            let mut matching_ids = std::collections::BTreeSet::new();
            if !q.is_empty() {
                for r in db.runs.values() {
                    for e in &r.evals {
                        if matches_eval(db, r, e, &q) {
                            matching_ids.insert(&e.eval_id);
                        }
                    }
                }
            }
            let mut saved: Vec<_> = db
                .comparisons
                .values()
                .filter(|c| {
                    q.is_empty()
                        || c.title.to_lowercase().contains(&q)
                        || c.eval_ids().any(|id| matching_ids.contains(id))
                })
                .collect();
            saved.sort_by_key(|c| std::cmp::Reverse(c.created_at));
            ScrollArea::vertical()
                .id_salt("comparisons_saved")
                .max_height(90.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if saved.is_empty() {
                            ui.weak("没有匹配的比较");
                        }
                        for c in saved {
                            if ui
                                .selectable_label(self.selected.as_ref() == Some(&c.id), &c.title)
                                .on_hover_text(format!(
                                    "{} · {}",
                                    format_timestamp_ms(c.created_at),
                                    c.id
                                ))
                                .clicked()
                            {
                                self.selected = Some(c.id.clone());
                            }
                        }
                    });
                });
        }
        ui.separator();
        ScrollArea::vertical()
            .id_salt(("comparison_current", self.selected.clone()))
            .auto_shrink([false, false])
            .show(ui, |ui| -> Result<(), String> {
                if let Some(c) = self.selected.as_ref().and_then(|id| db.comparisons.get(id)) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text(&c.title, theme::TITLE).strong());
                        ui.small(format_timestamp_ms(c.created_at));
                        if ui
                            .add_enabled(!pending, egui::Button::new("复制为新比较"))
                            .on_disabled_hover_text("请先保存当前比较草稿，以免丢失选择。")
                            .clicked()
                        {
                            self.draft = c.clone();
                            self.draft.id.clear();
                            self.draft.created_at = 0;
                            self.overlap =
                                c.overlap_count.map(|n| n.to_string()).unwrap_or_default();
                            self.selected = None;
                            self.eval_query.clear();
                        }
                    });
                    if !c.controlled.is_empty() {
                        ui.label(format!("保持一致 · {}", c.controlled));
                    }
                    ui.label(format!(
                        "样本范围 · {}   {}   {}",
                        if c.coverage.is_empty() {
                            "未确认"
                        } else {
                            &c.coverage
                        },
                        match c.paired {
                            Some(true) => "已配对",
                            Some(false) => "未配对",
                            None => "配对情况未知",
                        },
                        c.overlap_count
                            .map(|n| format!("交集 {n} 个"))
                            .unwrap_or_default()
                    ));
                    show_result(ui, db, c, &mut jump);
                    ui.horizontal_wrapped(|ui| {
                        for o in db
                            .observations
                            .values()
                            .filter(|o| o.evidence.contains(&c.id))
                        {
                            if ui.link(format!("相关观察 · {}", o.text)).clicked() {
                                jump = Some(JumpTarget::Observation(o.id.clone()));
                            }
                        }
                        for v in db.verdicts.values().filter(|v| v.evidence.contains(&c.id)) {
                            if ui
                                .link(format!("相关判定 · {}", v.verdict.label()))
                                .clicked()
                            {
                                jump = Some(JumpTarget::Verdict(v.id.clone()));
                            }
                        }
                        if db.revisions.values().any(|r| r.references(&c.id))
                            && ui.button("查看引用本比较的结论和决策").clicked()
                        {
                            jump = Some(JumpTarget::Revision(c.id.clone()));
                        }
                    });
                } else {
                    self.selected = None;
                    self.show_draft(ui, submit, db, &mut jump)?;
                }
                Ok(())
            })
            .inner?;
        Ok(jump)
    }

    fn show_draft(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        jump: &mut Option<JumpTarget>,
    ) -> Result<(), String> {
        field(
            ui,
            "比较目的",
            &mut self.draft.title,
            "例如，控制训练预算后，改变锚点能否提高召回率？",
        );
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "参照 {} 条   比较对象 {} 条",
                self.draft.left.len(),
                self.draft.right.len()
            ));
            ui.add(
                TextEdit::singleline(&mut self.eval_query)
                    .hint_text("筛选版本、运行、切片、实验或指标")
                    .desired_width(240.0),
            );
            if ui.small_button("交换两组").clicked() {
                std::mem::swap(&mut self.draft.left, &mut self.draft.right);
            }
            if ui.small_button("清空已选评测").clicked() {
                self.draft.left.clear();
                self.draft.right.clear();
                self.reset_scope();
            }
        });
        let q = self.eval_query.trim().to_lowercase();
        let mut found = false;
        ScrollArea::vertical()
            .id_salt("comparison_pick")
            .max_height(202.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for run in db.runs.values() {
                    for ev in &run.evals {
                        if !matches_eval(db, run, ev, &q) {
                            continue;
                        }
                        found = true;
                        ui.horizontal_wrapped(|ui| {
                            let left = self.draft.left.contains(&ev.eval_id);
                            let right = self.draft.right.contains(&ev.eval_id);
                            let choose_left = ui.selectable_label(left, "参照").clicked();
                            let choose_right = ui.selectable_label(right, "比较对象").clicked();
                            if choose_left || choose_right {
                                self.draft.left.retain(|id| id != &ev.eval_id);
                                self.draft.right.retain(|id| id != &ev.eval_id);
                                if choose_left && !left {
                                    self.draft.left.push(ev.eval_id.clone());
                                }
                                if choose_right && !right {
                                    self.draft.right.push(ev.eval_id.clone());
                                }
                                self.reset_scope();
                            }
                            ui.label(version_name(db, run));
                            ui.label(format!(
                                "{}  {:.5} · {} v{} · {} 个",
                                ev.metric,
                                ev.value,
                                slice_name(db, ev),
                                ev.slice_version,
                                ev.sample_count
                            ))
                            .on_hover_text(format!(
                                "{} · {} · {} · {}",
                                run.id, ev.eval_id, ev.protocol, ev.eval_script_version
                            ));
                            ui.small(format!("{} · 种子 {}", run.id, run.seed));
                        });
                    }
                }
                if !found {
                    ui.weak(if q.is_empty() {
                        "还没有可选评测。在实验中追加切片评测或导入运行后即可比较。"
                    } else {
                        "没有匹配的评测"
                    });
                }
            });
        ui.add_space(5.);
        field(
            ui,
            "保持一致",
            &mut self.draft.controlled,
            "例如，训练预算、输入尺寸、评测设备",
        );
        field(
            ui,
            "同时变化",
            &mut self.draft.other_changes,
            "其他已知差异，例如，权重不同",
        );
        field(
            ui,
            "共同样本",
            &mut self.draft.coverage,
            "核对后填写共同范围或清单标识。若未知，留空保留原值。",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("样本配对");
            ui.selectable_value(&mut self.draft.paired, None, "未知");
            ui.selectable_value(&mut self.draft.paired, Some(true), "已配对");
            ui.selectable_value(&mut self.draft.paired, Some(false), "未配对");
            ui.label("交集数量");
            ui.add(
                TextEdit::singleline(&mut self.overlap)
                    .hint_text("选填")
                    .desired_width(76.),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("改善方向");
            for (k, name) in [
                ("", "未指定"),
                ("higher", "越高越好"),
                ("lower", "越低越好"),
            ] {
                ui.selectable_value(&mut self.draft.direction, k.to_owned(), name);
            }
            ui.label("原始单位");
            for (k, name) in [
                ("", "原值"),
                ("fraction", "比例 0–1"),
                ("percent", "百分数 0–100"),
            ] {
                ui.selectable_value(&mut self.draft.unit, k.to_owned(), name);
            }
        });
        let overlap = self.overlap.trim();
        let valid_overlap = overlap.is_empty() || overlap.parse::<u32>().is_ok();
        self.draft.overlap_count = overlap.parse().ok();
        let ready = !self.draft.left.is_empty() && !self.draft.right.is_empty();
        if ready {
            if !valid_overlap {
                warn_box(ui, "交集数量请填写非负整数。");
            } else {
                show_result(ui, db, &self.draft, jump);
            }
        }
        let validation = self.draft.validate(db);
        if let Err(reason) = &validation {
            ui.weak(reason);
        }
        if ui
            .add_enabled(
                validation.is_ok() && valid_overlap,
                egui::Button::new("保存这组比较"),
            )
            .clicked()
        {
            self.save(db, submit)?;
        }
        Ok(())
    }

    fn reset_scope(&mut self) {
        // Scope confirmation for the previous selection must not silently carry over.
        self.draft.coverage.clear();
        self.draft.paired = None;
        self.overlap.clear();
    }

    fn save(&mut self, db: &mut Db, submit: &mut Submit) -> Result<(), String> {
        let mut comparison = self.draft.clone();
        comparison.id = new_id(Kind::Comparison);
        comparison.title = comparison.title.trim().to_owned();
        comparison.created_at = now_ms();
        comparison.validate(db)?;
        let id = comparison.id.clone();
        submit(
            db,
            Command::new(db, "保存评测比较", vec![Change::put(db, comparison)]),
        )?;
        self.focus(&id);
        self.draft = Comparison::default();
        self.overlap.clear();
        self.eval_query.clear();
        Ok(())
    }
}

fn field(ui: &mut Ui, label: &str, s: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            TextEdit::singleline(s)
                .hint_text(hint)
                .desired_width(ui.available_width()),
        );
    });
}

fn version_name(db: &Db, r: &Run) -> String {
    super::version_label(db, &r.version_id)
}
fn slice_name<'a>(db: &'a Db, ev: &'a EvalRecord) -> &'a str {
    db.slices
        .get(&ev.slice_id)
        .map_or(&ev.slice_id, |s| &s.name)
}
fn matches_eval(db: &Db, r: &Run, e: &EvalRecord, q: &str) -> bool {
    q.is_empty()
        || [
            &r.id,
            &r.version_id,
            &e.eval_id,
            &e.metric,
            &e.slice_id,
            &e.dataset_id,
        ]
        .iter()
        .any(|s| s.to_lowercase().contains(q))
        || version_name(db, r).to_lowercase().contains(q)
        || slice_name(db, e).to_lowercase().contains(q)
        || db
            .links
            .sources(&r.id, Role::Uses)
            .filter_map(|id| db.experiments.get(id))
            .any(|ex| ex.title.to_lowercase().contains(q))
}

fn show_result(ui: &mut Ui, db: &Db, c: &Comparison, jump: &mut Option<JumpTarget>) {
    let p = Palette::from_ui(ui);
    let result = c.analyze(db);
    ui.add_space(6.);
    Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1., p.line))
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 1.).max(0.));
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "{} 条评测 · {} 次运行",
                    c.left.len() + c.right.len(),
                    result.run_ids.len()
                ));
                ui.small("每次运行等权平均 · 比较对象减参照");
                ui.small(match c.direction.as_str() {
                    "higher" => "越高越好",
                    "lower" => "越低越好",
                    _ => "改善方向未指定",
                });
            });
            if let (Some(left), Some(right), Some(delta)) =
                (result.left_mean, result.right_mean, result.delta)
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("参照 {left:.5}    比较对象 {right:.5}"));
                    badge(
                        ui,
                        &format!("差值 {delta:+.5} {}", result.delta_unit),
                        p.flow,
                        p.flow_bg,
                    );
                });
            } else {
                warn_box(ui, &format!("仅展示原值 · {}", result.issues.join("、")));
            }
            if !result.changes.is_empty() {
                ui.label(format!("同时变化或复用 · {}", result.changes.join("、")));
            }
            for (side, ids) in [("参照", &c.left), ("比较对象", &c.right)] {
                for id in ids {
                    if let Some((r, ev)) = db.find_eval(id) {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(side);
                            if ui.link(version_name(db, r)).clicked() {
                                *jump = Some(JumpTarget::RunEval {
                                    run_id: r.id.clone(),
                                    eval_id: Some(id.clone()),
                                });
                            }
                            ui.label(format!(
                                "{} {:.5}{} · {} v{} · {} 个",
                                ev.metric,
                                ev.value,
                                if c.unit == "percent" { "%" } else { "" },
                                slice_name(db, ev),
                                ev.slice_version,
                                ev.sample_count
                            ))
                            .on_hover_text(format!("原值 {}", ev.value));
                            if ui.small_button("数据与运行条件").clicked() {
                                *jump = Some(JumpTarget::RunContext(r.id.clone()));
                            }
                            for e in db
                                .links
                                .sources(&r.id, Role::Uses)
                                .filter_map(|id| db.experiments.get(id))
                            {
                                if ui.small_button(&e.title).clicked() {
                                    *jump = Some(JumpTarget::Experiment(e.id.clone()));
                                }
                            }
                        });
                        ui.small(format!(
                            "{} · {} · {} {} · {} · {} · 种子 {}",
                            r.id,
                            id,
                            ev.dataset_id,
                            ev.dataset_version,
                            ev.protocol,
                            ev.eval_script_version,
                            r.seed
                        ));
                        ui.horizontal_wrapped(|ui| {
                            for other in db.comparisons.values().filter(|other| {
                                other.id != c.id
                                    && other
                                        .eval_ids()
                                        .any(|id| r.evals.iter().any(|e| e.eval_id == *id))
                            }) {
                                if ui.link(format!("共用此运行 · {}", other.title)).clicked()
                                {
                                    *jump = Some(JumpTarget::Comparison(other.id.clone()));
                                }
                            }
                        });
                        if let Some(scope) = &r.rerun_scope {
                            ui.small(format!("补跑范围 · {scope}"));
                        }
                        ui.push_id(id, |ui| {
                            ui.collapsing("运行条件与参数", |ui| {
                                if let Some(v) = db.versions.get(&r.version_id) {
                                    ui.small(format!(
                                        "版本 {} · 代码 {} · 参数 {}",
                                        v.id, v.commit, v.params
                                    ));
                                }
                                ui.small(format!("运行参数 {}", r.params));
                                if let Some(ctx) = latest_context(db, &r.id) {
                                    ui.small(format!(
                                        "最近补录 · {}",
                                        format_timestamp_ms(ctx.created_at)
                                    ));
                                    for (name, value) in context_fields(ctx) {
                                        if !value.is_empty() {
                                            ui.label(format!("{name} · {value}"));
                                        }
                                    }
                                }
                                for a in &r.artifacts {
                                    ui.small(format!("产物 {} · {}", a.path, a.hash));
                                }
                            });
                        });
                    } else {
                        warn_box(ui, &format!("无法定位评测 {id}"));
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use egui::{Context, Pos2, RawInput, Rect, Theme};
    use rc_core::{workspace, Store};

    #[test]
    fn reopens_latest_result_without_replacing_explicit_focus_or_new_draft() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut state = ComparisonState::default();
        let ctx = Context::default();
        for expected in [Some("cmp_rerank"), None, Some("cmp_budget")] {
            if expected.is_none() {
                state.selected = None;
            }
            if expected == Some("cmp_budget") {
                state.focus("cmp_budget");
            }
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                state
                    .show(ui, &mut |_, _| panic!("只读浏览"), &mut db)
                    .unwrap();
            });
            out.textures_delta.clear();
            assert_eq!(state.selected.as_deref(), expected);
        }
    }
    #[test]
    fn compare_in_both_themes_only_persists_on_save_and_supports_undo() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let before = db.comparisons.len();
        let mut history = History::default();
        let mut state = ComparisonState {
            draft: Comparison {
                title: "跨段召回比较".to_owned(),
                left: vec!["eval_a0_v1".to_owned()],
                right: vec!["eval_a1_v1".to_owned()],
                unit: "fraction".to_owned(),
                coverage: "长文本跨界 200 题".to_owned(),
                ..Default::default()
            },
            ..Default::default()
        };
        let ctx = Context::default();
        for saved in [false, true] {
            if saved {
                state
                    .save(&mut db, &mut |db, c| history.submit(&store, db, c))
                    .unwrap();
                let id = state.selected.clone().unwrap();
                assert_eq!(
                    store.load().unwrap().0.comparisons[&id].title,
                    "跨段召回比较"
                );
                state.focus(&id);
            }
            for (theme, width) in [(Theme::Light, 1070.), (Theme::Dark, 440.)] {
                ctx.set_theme(theme);
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 510.))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let width = ui.available_width();
                    state
                        .show(ui, &mut |db, c| history.submit(&store, db, c), &mut db)
                        .unwrap();
                    assert!(
                        ui.min_rect().width() <= width + 1.0,
                        "比较视图溢出 {} > {width}",
                        ui.min_rect().width()
                    );
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty());
            }
            assert_eq!(db.comparisons.len(), before + usize::from(saved));
        }
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(store.load().unwrap().0.comparisons.len(), before);
        history.step(true, &store, &mut db).unwrap();
        assert_eq!(store.load().unwrap().0.comparisons.len(), before + 1);
    }
}
