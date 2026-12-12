//! R13 评测比较。临时选择只放在界面里，保存后可从两组原始评测回查。
use super::experiment_scope::{experiment_name, owners};
use super::{badge, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{Frame, ScrollArea, TextEdit, Ui};
use rc_core::comparison::{context_fields, latest_context, ComparisonCounts};
use rc_core::{
    format_timestamp_ms, new_id, now_ms, Comparison, Db, EvalRecord, Id, Kind, Role, Run,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct ComparisonState {
    opened: bool,
    pub(super) selected: Option<Id>,
    pub(super) filter: Option<Id>,
    // Unsaved selections belong to the scope in which they were made.
    pending: BTreeMap<Option<Id>, (Comparison, String, String)>,
    draft: Comparison,
    overlap: String,
    pub(super) query: String,
    eval_query: String,
}

impl ComparisonState {
    fn has_draft(&self) -> bool {
        self.draft
            != (Comparison {
                experiment_id: self.draft.experiment_id.clone(),
                ..Default::default()
            })
            || !self.overlap.is_empty()
    }

    pub fn open_draft_for(&mut self, experiment: Option<Id>) {
        if experiment != self.draft.experiment_id {
            if self.has_draft() {
                self.pending.insert(
                    self.draft.experiment_id.clone(),
                    (
                        std::mem::take(&mut self.draft),
                        std::mem::take(&mut self.overlap),
                        std::mem::take(&mut self.eval_query),
                    ),
                );
            }
            (self.draft, self.overlap, self.eval_query) =
                self.pending.remove(&experiment).unwrap_or_default();
            self.draft.experiment_id = experiment.clone();
        }
        self.filter = experiment;
        self.query.clear();
        self.open_draft();
    }

    pub(super) fn select_experiment(&mut self, db: &Db, experiment: Option<Id>) {
        self.opened = true;
        self.query.clear();
        self.selected = db
            .comparisons
            .values()
            .filter(|c| {
                experiment
                    .as_ref()
                    .is_none_or(|id| owners(db, c).contains(id))
            })
            .max_by_key(|c| c.created_at)
            .map(|c| c.id.clone());
        if self.selected.is_none() {
            self.open_draft_for(experiment);
        } else {
            self.filter = experiment;
        }
    }

    pub fn open_draft(&mut self) {
        self.opened = true;
        self.selected = None;
    }

    pub fn focus(&mut self, id: &str) {
        self.filter = None;
        self.selected = Some(id.to_owned());
        self.query.clear();
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        experiment: Option<&str>,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let p = Palette::from_ui(ui);
        let scoped_count = if let Some(eid) = experiment {
            let mut count = 0;
            let mut selected_here = false;
            for c in db.comparisons.values() {
                if owners(db, c).iter().any(|id| id == eid) {
                    count += 1;
                    selected_here |= self.selected.as_ref() == Some(&c.id);
                }
            }
            // A jump can target a saved comparison or a new draft. Preserve either
            // if it is in scope, even when another experiment uses the same runs.
            if selected_here {
                self.opened = true;
                if self.filter.as_deref() != Some(eid) {
                    self.filter = Some(eid.to_owned());
                    self.query.clear();
                }
            } else if self.selected.is_some() || self.filter.as_deref() != Some(eid)
                || self.draft.experiment_id.as_deref() != Some(eid) {
                self.select_experiment(db, Some(eid.to_owned()));
            }
            Some(count)
        } else {
            None
        };
        if self
            .filter
            .as_ref()
            .is_some_and(|id| !db.experiments.contains_key(id))
        {
            self.filter = None;
        }
        let pending = self.has_draft();
        // Present saved results on first entry, while respecting explicit links
        // and keeping an in-progress selection when the user returns.
        if !self.opened && experiment.is_none() {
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
            let summary = if let (Some(eid), Some(count)) = (experiment, scoped_count) {
                format!("{} · {count} 组比较", experiment_name(db, eid))
            } else {
                let counts = ComparisonCounts::for_db(db);
                format!("全项目 {} 组比较 · {} 条评测 · {} 次运行（去重）",
                    counts.comparisons, counts.evaluations, counts.runs)
            };
            badge(ui, &summary, p.flow, p.flow_bg);
            let pending_here = (pending && self.filter == self.draft.experiment_id)
                || self.pending.contains_key(&self.filter);
            if ui
                .selectable_label(
                    self.selected.is_none(),
                    if pending_here {
                        "返回比较草稿"
                    } else {
                        "＋ 新建比较"
                    },
                )
                .clicked()
            {
                self.open_draft_for(self.filter.clone());
            }
            if experiment.is_none() && (!self.pending.is_empty() || (pending && self.filter != self.draft.experiment_id)) {
                let mut drafts = self.pending.keys().cloned().collect::<Vec<_>>();
                if pending && self.filter != self.draft.experiment_id {
                    drafts.push(self.draft.experiment_id.clone());
                }
                ui.menu_button(format!("已保留的草稿（{}）", drafts.len()), |ui| {
                    for scope in drafts {
                        let label = scope
                            .as_ref()
                            .map_or_else(|| "跨实验比较".into(), |id| experiment_name(db, id));
                        if ui.button(label).clicked() {
                            self.open_draft_for(scope);
                            ui.close();
                        }
                    }
                });
            }
        });
        if scoped_count.unwrap_or(db.comparisons.len()) > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label("已保存");
                if experiment.is_none() {
                    let mut filter = self.filter.clone();
                    experiment_picker(ui, db, "saved_cmp_scope", "全部实验", &mut filter);
                    if self.filter != filter {
                        self.select_experiment(db, filter);
                    }
                }
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("搜索比较、版本、实验或评测")
                        .desired_width(240.0),
                );
            });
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
                    let associated = owners(db, c);
                    self.filter
                        .as_ref()
                        .is_none_or(|id| associated.contains(id))
                        && (q.is_empty()
                            || c.title.to_lowercase().contains(&q)
                            || associated
                                .iter()
                                .any(|id| experiment_name(db, id).to_lowercase().contains(&q))
                            || c.eval_ids().any(|id| matching_ids.contains(id)))
                })
                .collect();
            saved.sort_by_key(|c| std::cmp::Reverse(c.created_at));
            ScrollArea::vertical()
                .id_salt(("comparisons_saved", experiment))
                .max_height(90.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if saved.is_empty() {
                            ui.weak("没有匹配的比较");
                        }
                        for c in saved {
                            let associated = owners(db, c);
                            let label = if self.filter.is_some() || db.experiments.len() < 2 {
                                c.title.clone()
                            } else {
                                let prefix = match associated.as_slice() {
                                    [eid] => experiment_name(db, eid),
                                    [] => "项目比较".into(),
                                    _ => "多实验共用".into(),
                                };
                                format!("{prefix} · {}", c.title)
                            };
                            if ui
                                .selectable_label(self.selected.as_ref() == Some(&c.id), label)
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
            .id_salt(("comparison_current", &self.selected, &self.filter))
            .auto_shrink([false, false])
            .show(ui, |ui| -> Result<(), String> {
                if let Some(c) = self.selected.clone().and_then(|id| db.comparisons.get(&id)) {
                    let copy_scope = c.experiment_id.clone().or_else(|| self.filter.clone());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text(&c.title, theme::TITLE).strong());
                        ui.small(format_timestamp_ms(c.created_at));
                        if ui
                            .add_enabled(
                                !self.pending.contains_key(&copy_scope)
                                    && !(pending && self.draft.experiment_id == copy_scope),
                                egui::Button::new("复制为新比较"),
                            )
                            .on_disabled_hover_text("请先保存当前比较草稿，以免丢失选择。")
                            .clicked()
                        {
                            self.open_draft_for(copy_scope.clone());
                            self.draft = c.clone();
                            self.draft.experiment_id = copy_scope;
                            self.draft.id.clear();
                            self.draft.created_at = 0;
                            self.overlap =
                                c.overlap_count.map(|n| n.to_string()).unwrap_or_default();
                            self.selected = None;
                            self.eval_query.clear();
                        }
                    });
                    show_result(ui, db, c, &mut jump, experiment);
                    ui.add_space(6.);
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
                    ui.horizontal_wrapped(|ui| {
                        for o in db
                            .observations
                            .values()
                            .filter(|o| o.evidence.contains(&c.id) && experiment.is_none_or(|eid| o.experiment_ids.iter().any(|id| id == eid)))
                        {
                            if ui.link(format!("相关观察 · {}", o.text)).clicked() {
                                jump = Some(JumpTarget::Observation(o.id.clone()));
                            }
                        }
                        for v in db.verdicts.values().filter(|v| v.evidence.contains(&c.id) && experiment.is_none_or(|eid| v.experiment_id == eid)) {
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
                    self.show_draft(ui, submit, db, &mut jump, experiment)?;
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
        experiment: Option<&str>,
    ) -> Result<(), String> {
        ui.horizontal_wrapped(|ui| {
            if experiment.is_none() {
                ui.strong("所属实验");
                let mut scope = self.draft.experiment_id.clone();
                experiment_picker(ui, db, "new_cmp_scope", "不限实验（可跨实验）", &mut scope);
                if scope != self.draft.experiment_id {
                    self.open_draft_for(scope);
                }
            }
            if let Some(id) = &self.draft.experiment_id {
                if ui.link("打开实验").clicked() {
                    *jump = Some(JumpTarget::Experiment(id.clone()));
                }
                ui.weak("只列本实验已关联的运行，切换时分别保留草稿。");
            } else {
                ui.weak("可选项目内任一评测。保存后按两侧共同所属的实验归类。");
            }
        });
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
            .id_salt(("comparison_pick", &self.draft.experiment_id))
            .max_height(202.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for run in db.runs.values() {
                    if let Some(eid) = &self.draft.experiment_id {
                        if db.links.find(eid, Role::Uses, &run.id).is_none() {
                            continue;
                        }
                    }
                    for ev in &run.evals {
                        if !matches_eval(db, run, ev, &q)
                            && !db
                                .links
                                .sources(&run.id, Role::Uses)
                                .any(|eid| experiment_name(db, eid).to_lowercase().contains(&q))
                        {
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
                            if self.draft.experiment_id.is_none() {
                                let sources = db
                                    .links
                                    .sources(&run.id, Role::Uses)
                                    .map(|id| experiment_name(db, id))
                                    .collect::<Vec<_>>();
                                ui.small(if sources.is_empty() {
                                    "未关联实验".to_string()
                                } else {
                                    sources.join("、")
                                });
                            }
                            ui.label(format!(
                                "{} · {} · {}",
                                slice_name(db, ev),
                                eval_text(ev),
                                sample_label(ev.sample_count)
                            ))
                            .on_hover_text(format!(
                                "{} · {} · {} · {}",
                                run.id, ev.eval_id, ev.protocol, ev.eval_script_version
                            ));
                            ui.small(super::experiment_scope::seed_label(run))
                                .on_hover_text(format!("{} · {}", run.id, ev.eval_id));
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
            } else if experiment.is_some_and(|eid| !owners(db, &self.draft).iter().any(|id| id == eid)) {
                warn_box(ui, "部分评测已与本实验解除关联。请重新关联运行或清空已选评测。");
            } else {
                show_result(ui, db, &self.draft, jump, experiment);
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
        self.filter = self.draft.experiment_id.clone();
        self.draft = Comparison::default();
        self.overlap.clear();
        self.eval_query.clear();
        Ok(())
    }
}

fn experiment_picker(ui: &mut Ui, db: &Db, salt: &str, all: &str, scope: &mut Option<Id>) {
    let mut experiments: Vec<_> = db.experiments.values().collect();
    experiments.sort_by_key(|e| e.seq);
    let current = scope
        .as_ref()
        .map_or_else(|| all.to_string(), |id| experiment_name(db, id));
    egui::ComboBox::from_id_salt(salt)
        .selected_text(current)
        .width(ui.available_width().clamp(125., 360.))
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(scope, None, all);
            for exp in experiments {
                ui.selectable_value(scope, Some(exp.id.clone()), experiment_name(db, &exp.id));
            }
        });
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

/// Keep unfamiliar metric names unchanged, with the recorded key available on hover.
pub(super) fn metric_label(metric: &str) -> &str {
    match metric {
        "novel_top_correct_pct" => "正确类别居首比例",
        "novel_top_base_pct" => "基础类居首比例",
        "latency_ms" => "延迟（毫秒）",
        "recall" => "召回率",
        "precision" => "精确率",
        "accuracy" => "准确率",
        _ => metric,
    }
}

pub(super) fn precise_value(value: f64, unit: &str) -> String {
    match unit {
        "percent" => format!("{value:.4}%"),
        "fraction" => format!("{:.4}%", value * 100.),
        _ => value_text(value, unit),
    }
}

pub(super) fn value_text(value: f64, unit: &str) -> String {
    match unit {
        "fraction" => format!("{:.2}%", value * 100.0),
        "percent" => format!("{value:.2}%"),
        _ if value != 0.0 && (value.abs() < 0.00001 || value.abs() >= 1e9) => {
            format!("{value:.3e} {unit}").trim_end().to_owned()
        }
        _ => {
            let number = format!("{value:.5}");
            let number = number.trim_end_matches('0').trim_end_matches('.');
            if unit.is_empty() {
                number.to_owned()
            } else {
                format!("{number} {unit}")
            }
        }
    }
}

// The original evaluation carries no general unit. Only scale values in a comparison
// with a declared unit. A metric explicitly logged as a percent is already 0–100.
pub(super) fn eval_text(ev: &EvalRecord) -> String {
    let unit = if ev.metric.ends_with("_pct") {
        "percent"
    } else {
        ""
    };
    format!(
        "{}  {}",
        metric_label(&ev.metric),
        value_text(ev.value, unit)
    )
}

pub(super) fn parameters(ui: &mut Ui, label: &str, params: &serde_json::Value) {
    match params {
        serde_json::Value::Null => {}
        serde_json::Value::Object(map) => {
            let fields = map.iter().filter(|(key, _)| {
                label != "运行参数" || !matches!(key.as_str(), "record_title" | "seed_recorded")
            }).collect::<Vec<_>>();
            let count = fields.len();
            if count > 0 {
                ui.collapsing(format!("{label}（{count} 项）"), |ui| {
                    for (k, v) in fields {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(k);
                            if let Some(s) = v.as_str() {
                                ui.label(s);
                            } else {
                                ui.label(v.to_string());
                            }
                        });
                    }
                });
            }
        }
        _ => {
            ui.collapsing(label, |ui| ui.label(params.to_string()));
        }
    }
}

fn version_name(db: &Db, r: &Run) -> String {
    super::experiment_scope::run_label(db, r)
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
        || metric_label(&e.metric).to_lowercase().contains(q)
        || version_name(db, r).to_lowercase().contains(q)
        || slice_name(db, e).to_lowercase().contains(q)
}

pub(super) fn sample_label(count: u32) -> String {
    if count == 0 {
        "样本数未知".into()
    } else {
        format!("{count} 个样本")
    }
}

pub(super) fn change_text(delta: f64, unit: &str) -> String {
    if delta == 0. {
        "两组相同".to_owned()
    } else {
        let sign = if delta > 0. { "增加" } else { "减少" };
        let size = if unit == "个百分点" && delta.abs() >= 0.005 {
            format!("{:.2} 个百分点", delta.abs())
        } else {
            value_text(delta.abs(), unit)
        };
        format!("{sign} {size}")
    }
}

fn comparison_bars(ui: &mut Ui, left: f64, right: f64, unit: &str) {
    use super::metric_chart::{series_colors, Scale};
    let scale = Scale::new(unit, [left, right].into_iter());
    let [reference, comparison] = series_colors(ui);
    for (name, value, color) in [("参照", left, reference), ("比较对象", right, comparison)] {
        ui.horizontal(|ui| {
            ui.add_sized([68., 22.], egui::Label::new(name));
            let available = ui.available_width() - 115.;
            if available > 72. {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(available, 10.), egui::Sense::hover());
                scale.paint(ui, rect, value, color);
            }
            ui.add(egui::Label::new(egui::RichText::new(value_text(value, unit)).strong()).wrap())
                .on_hover_text(format!("原值 {value}"));
        });
    }
}

fn show_result(ui: &mut Ui, db: &Db, c: &Comparison, jump: &mut Option<JumpTarget>, experiment: Option<&str>) {
    let p = Palette::from_ui(ui);
    let result = c.analyze(db);
    super::data_scope::spread(ui, c, &result);
    let mut associated = owners(db, c);
    associated.retain(|id| experiment.is_none_or(|eid| id == eid));
    ui.horizontal_wrapped(|ui| {
        if associated.is_empty() {
            ui.weak("项目级比较 · 跨实验或尚无共同实验");
        } else {
            ui.weak(if c.experiment_id.is_some() {
                "所属实验"
            } else if associated.len() > 1 {
                "多项实验共用"
            } else {
                "按运行匹配的实验"
            });
            for eid in &associated {
                if ui.link(experiment_name(db, eid)).clicked() {
                    *jump = Some(JumpTarget::Experiment(eid.clone()));
                }
            }
        }
    });
    ui.add_space(6.);
    Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1., p.line))
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 1.).max(0.));
            if let (Some(left), Some(right), Some(delta)) =
                (result.left_mean, result.right_mean, result.delta)
            {
                ui.horizontal_wrapped(|ui| {
                    if let Some((_, ev)) = c.left.first().and_then(|id| db.find_eval(id)) {
                        ui.strong(metric_label(&ev.metric))
                            .on_hover_text(&ev.metric);
                    }
                    let change = change_text(delta, &result.delta_unit);
                    badge(ui, &change, p.flow, p.flow_bg);
                    ui.small(match c.direction.as_str() {
                        "higher" => "越高越好",
                        "lower" => "越低越好",
                        _ => "改善方向未指定",
                    });
                });
                comparison_bars(ui, left, right, &c.unit);
                ui.small(format!(
                    "{} 条评测 · {} 次运行 · 各组内按运行等权平均",
                    c.left.len() + c.right.len(),
                    result.run_ids.len()
                ));
            } else {
                warn_box(ui, &format!("仅展示原值 · {}", result.issues.join("、")));
            }
            if !c.other_changes.trim().is_empty() {
                ui.label(format!("同时变化 · {}", c.other_changes));
            }
            if result.run_ids.len() < c.left.len() + c.right.len()
                && c.eval_ids().all(|id| db.find_eval(id).is_some())
            {
                ui.colored_label(p.warn, "多条评测共用运行，不能算作独立重复。");
            }
            let extra: Vec<_> = result
                .changes
                .iter()
                .filter(|s| **s != c.other_changes)
                .collect();
            if !extra.is_empty() {
                ui.collapsing(
                    format!("查看 {} 项条件差异与复用情况", extra.len()),
                    |ui| {
                        for text in extra {
                            ui.label(text);
                        }
                    },
                );
            }
            ui.separator();
            for (side, ids) in [("参照", &c.left), ("比较对象", &c.right)] {
                for id in ids {
                    let Some((r, ev)) = db.find_eval(id) else {
                        warn_box(ui, &format!("无法定位评测 {id}"));
                        continue;
                    };
                    ui.push_id(id, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(side);
                            if ui
                                .link(version_name(db, r))
                                .on_hover_text("打开实验与原始评测")
                                .clicked()
                            {
                                *jump = Some(JumpTarget::RunEval {
                                    run_id: r.id.clone(),
                                    eval_id: Some(id.clone()),
                                });
                            }
                            ui.label(slice_name(db, ev));
                            ui.small(sample_label(ev.sample_count));
                            if result.delta.is_none() || ids.len() > 1 {
                                let value = if result.delta.is_none() {
                                    format!("原值 {}", ev.value)
                                } else {
                                    value_text(ev.value, &c.unit)
                                };
                                ui.strong(format!("{}  {value}", metric_label(&ev.metric)));
                            }
                            if ui.small_button("运行条件").clicked() {
                                *jump = Some(JumpTarget::RunContext(r.id.clone()));
                            }
                        });
                        ui.collapsing("评测出处、参数与关联记录", |ui| {
                            ui.label(format!(
                                "{} · 原值 {} · 切片 v{}",
                                ev.metric, ev.value, ev.slice_version
                            ));
                            ui.small(format!("运行 {} · 评测 {} · {}", r.id, id, super::experiment_scope::seed_label(r)));
                            ui.label(format!(
                                "数据 {} · {} · {} · {}",
                                ev.dataset_id,
                                ev.dataset_version,
                                ev.protocol,
                                ev.eval_script_version
                            ));
                            if let Some(scope) = &r.rerun_scope {
                                ui.label(format!("补跑范围 · {scope}"));
                            }
                            if let Some(v) = db.versions.get(&r.version_id) {
                                ui.small(format!(
                                    "版本 {} · 代码 {}",
                                    v.id,
                                    if v.commit.is_empty() {
                                        "未记录"
                                    } else {
                                        &v.commit
                                    }
                                ));
                                parameters(ui, "版本参数", &v.params);
                            }
                            parameters(ui, "运行参数", &r.params);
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
                            for e in db
                                .links
                                .sources(&r.id, Role::Uses)
                                .filter(|id| experiment.is_none_or(|eid| *id == eid))
                                .filter_map(|id| db.experiments.get(id))
                            {
                                if ui.link(&e.title).clicked() {
                                    *jump = Some(JumpTarget::Experiment(e.id.clone()));
                                }
                            }
                            for other in db.comparisons.values().filter(|other| {
                                other.id != c.id
                                    && experiment.is_none_or(|eid| owners(db, other).iter().any(|id| id == eid))
                                    && other
                                        .eval_ids()
                                        .any(|key| r.evals.iter().any(|e| e.eval_id == *key))
                            }) {
                                if ui.link(format!("共用此运行 · {}", other.title)).clicked()
                                {
                                    *jump = Some(JumpTarget::Comparison(other.id.clone()));
                                }
                            }
                        });
                    });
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
    fn project_tree_comparison_drafts_stay_in_their_own_experiment() {
        let mut state = ComparisonState::default();
        let first = Some("exp_one".to_string());
        let other = Some("exp_two".to_string());
        state.open_draft_for(first.clone());
        assert!(!state.has_draft());
        state.draft.title = "控制训练预算".into();
        state.draft.left.push("reference".into());
        state.overlap = "40".into();
        state.open_draft_for(other.clone());
        assert!(state.draft.left.is_empty() && state.overlap.is_empty());
        state.draft.title = "降低延迟".into();
        state.open_draft_for(None);
        assert!(!state.has_draft());
        state.draft.right.push("cross".into());
        state.open_draft_for(first.clone());
        assert_eq!(state.draft.experiment_id, first);
        assert_eq!(state.draft.left, ["reference"]);
        assert_eq!(state.overlap, "40");
        assert!(state.draft.right.is_empty());
        state.open_draft_for(other);
        assert_eq!(state.draft.title, "降低延迟");
        state.open_draft_for(None);
        assert_eq!(state.draft.right, ["cross"]);
    }

    #[test]
    fn display_keeps_raw_units_and_labels_separate() {
        assert_eq!(value_text(0.51, "fraction"), "51.00%");
        assert_eq!(value_text(51.0, "percent"), "51.00%");
        assert_eq!(value_text(0.51, ""), "0.51");
        assert_eq!(value_text(-3.0, "ms"), "-3 ms");
        assert_ne!(value_text(0.0000001, ""), "0");
        assert_eq!(metric_label("novel_top_correct_pct"), "正确类别居首比例");
        assert_eq!(metric_label("novel_top_base_pct"), "基础类居首比例");
        assert_eq!(metric_label("custom_metric"), "custom_metric");
        assert_eq!(sample_label(0), "样本数未知");
    }

    #[test]
    fn results_show_scores_or_scope_warnings_with_raw_metadata_collapsed() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (_, db) = workspace::create_demo(&space).unwrap();
        let render = |cmp: &Comparison| {
            let mut out = Context::default().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200., 900.))),
                    ..Default::default()
                },
                |ui| show_result(ui, &db, cmp, &mut None, None),
            );
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::epaint::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut cmp = db.comparisons["cmp_budget"].clone();
        let text = render(&cmp);
        assert!(
            text.contains("3.00 个百分点") && text.contains('%'),
            "{text}"
        );
        assert!(text.contains("运行条件") && text.contains("评测出处"));
        assert!(!text.contains("eval_a0_v1") && !text.contains("run_a0"));
        cmp.coverage.clear();
        let warning = render(&cmp);
        assert!(warning.contains("尚未确认样本范围") && warning.contains("原值"));
        assert!(!warning.contains("个百分点"));
    }

    #[test]
    fn reopens_latest_result_without_replacing_explicit_focus_or_new_draft() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (_, mut db) = workspace::create_demo(&space).unwrap();
        let mut state = ComparisonState::default();
        let ctx = Context::default();
        for expected in [Some("cmp_rerank"), None, Some("cmp_budget")] {
            if expected.is_none() {
                state.draft.title = "待完善的比较".into();
                state.open_draft();
            }
            if expected == Some("cmp_budget") {
                state.focus("cmp_budget");
            }
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                state
                    .show(ui, &mut |_, _| panic!("只读浏览"), &mut db, None)
                    .unwrap();
            });
            out.textures_delta.clear();
            assert_eq!(state.selected.as_deref(), expected);
            if expected.is_none() {
                assert_eq!(state.draft.title, "待完善的比较");
            }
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
                        .show(ui, &mut |db, c| history.submit(&store, db, c), &mut db, None)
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
