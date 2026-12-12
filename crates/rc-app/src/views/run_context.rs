//! R7 运行条件。只读评测原值，补录条件时追加一份新记录，保留旧依据。
use super::comparisons::{eval_text, metric_label, parameters, sample_label};
use super::{badge, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{ScrollArea, TextEdit, Ui};
use rc_core::comparison::{context_fields, latest_context};
use rc_core::{
    format_timestamp_ms, new_id, now_ms, Db, EvalRecord, Id, Kind, Role, Run, RunContext, RunRole,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct ContextState {
    pub(super) selected: Id,
    pub(super) dataset: Option<(Id, String)>,
    pub(super) query: String,
    drafts: BTreeMap<Id, RunContext>,
}

impl ContextState {
    pub fn focus(&mut self, id: &str) {
        self.selected = id.to_owned();
        self.dataset = None;
        self.query.clear();
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        experiment: Option<&str>,
        only_run: Option<&str>,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let allowed = |id: &str| {
            only_run.is_none_or(|run| id == run)
                && experiment.is_none_or(|eid| db.links.find(eid, Role::Uses, id).is_some())
        };
        let mut runs: Vec<_> = db.runs.values().filter(|r| allowed(&r.id)).collect();
        if runs.is_empty() {
            ui.label(if only_run.is_some() {
                "这次运行已不存在或已从实验解除关联。"
            } else if experiment.is_some() {
                "此实验没有关联运行。请先在实验卡片中关联运行。"
            } else {
                "导入运行后，可追溯每条评测的数据版本、切片与代码，并补录训练及推理条件。"
            });
            return Ok(None);
        }
        if let Some(eid) = experiment {
            ui.strong(super::experiment_scope::experiment_name(db, eid));
        }
        if only_run.is_none() {
            let datasets: BTreeSet<_> = runs.iter()
                .flat_map(|r| &r.evals)
                .map(|e| (e.dataset_id.clone(), e.dataset_version.clone()))
                .collect();
            if self.dataset.as_ref().is_some_and(|d| !datasets.contains(d)) {
                self.dataset = None;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text("从数据查运行", theme::TITLE).strong());
                egui::ComboBox::from_id_salt("context_dataset")
                    .selected_text(self.dataset.as_ref().map_or_else(
                        || "所有评测数据".into(),
                        |(id, rev)| dataset_name(db, id, rev),
                    ))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.dataset, None, "所有评测数据");
                        for d in datasets {
                            let label = dataset_name(db, &d.0, &d.1);
                            ui.selectable_value(&mut self.dataset, Some(d), label);
                        }
                    });
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width(350.)
                        .hint_text("查训练、推理数据、环境、版本、实验或切片"),
                );
            });
            let q = self.query.trim().to_lowercase();
            runs.retain(|r| {
                (self.dataset.is_none() || r.evals.iter().any(|e| self.matches(e)))
                    && (q.is_empty() || searchable(db, r, &q))
            });
        }
        runs.sort_by_key(|r| std::cmp::Reverse(r.started_at));
        if runs.is_empty() {
            ui.weak("没有匹配的运行。可以清空筛选条件或改用数据集名称查询。");
            return Ok(None);
        }
        if !runs.iter().any(|r| r.id == self.selected) {
            self.selected = runs[0].id.clone();
        }
        if only_run.is_none() {
            ScrollArea::vertical()
                .id_salt(("context_runs", experiment))
                .max_height(90.)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in runs.iter().enumerate() {
                            let label = version_name(db, r);
                            ui.selectable_value(
                                &mut self.selected,
                                r.id.clone(),
                                format!("{} · {label}", i + 1),
                            )
                            .on_hover_text(format!(
                                "{} · {} · {} 条评测",
                                r.id,
                                format_timestamp_ms(r.started_at),
                                r.evals.len()
                            ));
                        }
                    });
                });
            ui.separator();
        }
        let run = &db.runs[&self.selected];
        let p = Palette::from_ui(ui);
        let mut follow = None;
        let mut save = None;
        ScrollArea::vertical()
            .id_salt(("context_detail", &run.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::text(&version_name(db, run), theme::TITLE).strong());
                    badge(
                        ui,
                        if run.parent_run_id.is_some() {
                            "补跑或重跑"
                        } else {
                            "原始运行"
                        },
                        p.flow,
                        p.flow_bg,
                    );
                    ui.label(format_timestamp_ms(run.started_at))
                        .on_hover_text(&run.id);
                    if let Some(parent) = run.parent_run_id.as_ref().filter(|id| allowed(id)) {
                        if db.runs.contains_key(parent) {
                            if ui.link("原运行").on_hover_text(parent).clicked() {
                                follow = Some(parent.clone());
                            }
                        } else {
                            ui.colored_label(p.warn, format!("原运行 {parent} 未找到"));
                        }
                    }
                    for child in db
                        .runs
                        .values()
                        .filter(|r| r.parent_run_id.as_ref() == Some(&run.id) && allowed(&r.id))
                    {
                        if ui
                            .link(format!(
                                "后续运行 · {}",
                                super::experiment_scope::run_summary(db, child)
                            ))
                            .on_hover_text(&child.id)
                            .clicked()
                        {
                            follow = Some(child.id.clone());
                        }
                    }
                });
                if let Some(scope) = &run.rerun_scope {
                    ui.label(format!("本次实际补跑范围 · {scope}"));
                }
                if let Some(v) = db.versions.get(&run.version_id) {
                    ui.horizontal_wrapped(|ui| {
                        if ui.link("查看版本详情").clicked() {
                            jump = Some(JumpTarget::VersionDetails(v.id.clone()));
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("引用实验");
                    let mut any = false;
                    for id in db.links.sources(&run.id, Role::Uses).filter(|id| experiment.is_none_or(|eid| *id == eid)) {
                        if let Some(exp) = db.experiments.get(id) {
                            any = true;
                            let name = match db
                                .links
                                .find(id, Role::Uses, &run.id)
                                .and_then(|l| l.run_role)
                            {
                                Some(RunRole::Control) => "对照",
                                Some(RunRole::Treatment) => "处理",
                                Some(RunRole::Reference) => "仅供参考",
                                None => "用途未记录",
                            };
                            if ui.link(format!("{} · {name}", exp.title)).clicked() {
                                jump = Some(JumpTarget::Experiment(id.clone()));
                            }
                        }
                    }
                    if !any {
                        ui.weak("尚未关联实验");
                    }
                });
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.strong("训练与推理条件");
                    if !self.drafts.contains_key(&run.id) && ui.small_button("补录或修正").clicked()
                    {
                        self.drafts.insert(
                            run.id.clone(),
                            latest_context(db, &run.id)
                                .cloned()
                                .unwrap_or_else(|| RunContext {
                                    run_id: run.id.clone(),
                                    ..Default::default()
                                }),
                        );
                    }
                });
                if let Some(draft) = self.drafts.get_mut(&run.id) {
                    for (label, value, hint) in [
                        (
                            "训练数据",
                            &mut draft.training,
                            "数据集、版本、训练划分与样本范围",
                        ),
                        (
                            "推理数据",
                            &mut draft.inference,
                            "实际输入的数据集、版本与样本范围",
                        ),
                        (
                            "预处理",
                            &mut draft.preprocessing,
                            "预处理脚本版本、数据生成规则和参数",
                        ),
                        ("权重", &mut draft.weights, "权重版本、文件或内容摘要"),
                        (
                            "运行环境",
                            &mut draft.environment,
                            "软件、硬件、训练预算与设备设置",
                        ),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(label);
                            ui.add(
                                TextEdit::singleline(value)
                                    .desired_width(ui.available_width())
                                    .hint_text(hint),
                            );
                        });
                    }
                    super::data_scope::edit(ui, db, run, draft);
                    if let Err(message) = draft.validate(db) {
                        ui.weak(message);
                    }
                    let mut cancel = false;
                    ui.horizontal_wrapped(|ui| {
                        let changed = latest_context(db, &run.id).is_none_or(|old| {
                            context_fields(old) != context_fields(draft)
                                || old.conditions != draft.conditions
                        });
                        if ui
                            .add_enabled(
                                changed && draft.validate(db).is_ok(),
                                egui::Button::new("追加保存，保留旧记录"),
                            )
                            .on_disabled_hover_text("请补充至少一项新的条件")
                            .clicked()
                        {
                            save = Some(draft.clone());
                        }
                        cancel = ui.button("取消补录").clicked();
                    });
                    if cancel {
                        self.drafts.remove(&run.id);
                    }
                }
                let mut contexts: Vec<_> = db
                    .run_contexts
                    .values()
                    .filter(|c| c.run_id == run.id)
                    .collect();
                contexts.sort_by_key(|c| (c.created_at, &c.id));
                if let Some(active) = contexts.pop() {
                    super::data_scope::show(ui, db, &active.conditions);
                    ui.collapsing("查看训练与推理参数", |ui| show_context(ui, active));
                    if !contexts.is_empty() {
                        ui.collapsing(
                            format!("此前的 {} 份条件记录", contexts.len()),
                            |ui| {
                                for c in contexts.into_iter().rev() {
                                    show_context(ui, c);
                                    super::data_scope::show(ui, db, &c.conditions);
                                }
                            },
                        );
                    }
                } else if !self.drafts.contains_key(&run.id) {
                    ui.weak("未补录训练和推理条件。评测的样本范围见下方。");
                }
                ui.collapsing("运行编号、版本与产物", |ui| {
                    ui.label(format!("运行 {} · {}", run.id, super::experiment_scope::seed_label(run)));
                    if let Some(v) = db.versions.get(&run.version_id) {
                        ui.small(format!(
                            "版本 {} · 代码 {} · 结构 {}",
                            v.id,
                            display(&v.commit),
                            v.snapshot_id.as_deref().unwrap_or("未记录")
                        ));
                        parameters(ui, "版本参数", &v.params);
                    }
                    parameters(ui, "运行参数", &run.params);
                    for a in &run.artifacts {
                        ui.small(format!("{} · {}", a.path, a.hash));
                    }
                });
                ui.separator();
                ui.strong("本次运行的切片评测");
                if run.evals.is_empty() {
                    ui.weak("尚无切片评测。");
                }
                if run.evals.len() > 1 {
                    ui.small("各条评测共用同一次运行，切片重评不会增加运行次数。");
                }
                for ev in run.evals.iter().filter(|e| only_run.is_some() || self.matches(e)) {
                    ui.push_id(&ev.eval_id, |ui| {
                        ui.group(|ui| {
                            let slice = db.slices.get(&ev.slice_id);
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(eval_text(ev))
                                    .on_hover_text(format!("{} · 原值 {}", ev.metric, ev.value));
                                ui.label(slice.map_or(ev.slice_id.as_str(), |s| s.name.as_str()));
                                ui.small(sample_label(ev.sample_count));
                                if ui.link("查看评测").on_hover_text(&ev.eval_id).clicked() {
                                    jump = Some(JumpTarget::RunEval {
                                        run_id: run.id.clone(),
                                        eval_id: Some(ev.eval_id.clone()),
                                    });
                                }
                            });
                            if slice.is_some_and(|s| s.version != ev.slice_version) {
                                ui.colored_label(p.warn, "与当前切片版本不同，不能直接同比。");
                            }
                            ui.collapsing("原值、计分口径与数据来源", |ui| {
                                ui.label(format!("{} · {} = {}", ev.eval_id, ev.metric, ev.value));
                                ui.label(dataset_name(db, &ev.dataset_id, &ev.dataset_version));
                                ui.label(format!(
                                    "切片 v{} · {}",
                                    ev.slice_version,
                                    rule_for_eval(db, ev).unwrap_or("该版本的规则未记录")
                                ));
                                ui.small(format!(
                                    "计分口径 {} · 评测脚本 {} · {}",
                                    display(&ev.protocol),
                                    display(&ev.eval_script_version),
                                    format_timestamp_ms(ev.created_at)
                                ));
                                if let Some(d) = db.datasets.get(&ev.dataset_id).filter(|d| {
                                    !d.version.is_empty() && d.version == ev.dataset_version
                                }) {
                                    ui.small(format!(
                                        "数据来源 {} · 摘要 {}",
                                        display(&d.path),
                                        display(&d.hash)
                                    ));
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for c in db
                                    .comparisons
                                    .values()
                                    .filter(|c| c.eval_ids().any(|id| id == &ev.eval_id)
                                        && experiment.is_none_or(|eid| c.experiment_ids(db).iter().any(|id| id == eid)))
                                {
                                    if ui.link(format!("比较 · {}", c.title)).clicked() {
                                        jump = Some(JumpTarget::Comparison(c.id.clone()));
                                    }
                                }
                                for o in db
                                    .observations
                                    .values()
                                    .filter(|o| o.evidence.contains(&ev.eval_id) && experiment.is_none_or(|eid| o.experiment_ids.iter().any(|id| id == eid)))
                                {
                                    if ui.link(format!("观察 · {}", o.text)).clicked() {
                                        jump = Some(JumpTarget::Observation(o.id.clone()));
                                    }
                                }
                            });
                        })
                    });
                }
            });
        if let Some(id) = follow {
            self.focus(&id);
        }
        if let Some(mut c) = save {
            c.id = new_id(Kind::RunContext);
            c.created_at = now_ms();
            c.validate(db)?;
            let key = c.run_id.clone();
            submit(
                db,
                Command::new(db, "补录运行条件", vec![Change::put(db, c)]),
            )?;
            self.drafts.remove(&key);
        }
        Ok(jump)
    }

    fn matches(&self, ev: &EvalRecord) -> bool {
        self.dataset
            .as_ref()
            .is_none_or(|(id, rev)| id == &ev.dataset_id && rev == &ev.dataset_version)
    }
}

fn display(value: &str) -> &str {
    if value.trim().is_empty() {
        "未记录"
    } else {
        value
    }
}

fn show_context(ui: &mut Ui, c: &RunContext) {
    ui.small(format_timestamp_ms(c.created_at));
    for (label, value) in context_fields(c) {
        if !value.is_empty() {
            ui.label(format!("{label} · {value}"));
        }
    }
}

fn dataset_name(db: &Db, id: &str, rev: &str) -> String {
    let name = db.datasets.get(id).map_or(id, |d| d.name.as_str());
    format!("{name} · {}", display(rev))
}

fn version_name(db: &Db, r: &Run) -> String {
    super::experiment_scope::run_label(db, r)
}

fn searchable(db: &Db, run: &Run, term: &str) -> bool {
    let has = |s: &str| s.to_lowercase().contains(term);
    has(&run.id)
        || has(&run.version_id)
        || has(&version_name(db, run))
        || db
            .links
            .sources(&run.id, Role::Uses)
            .filter_map(|id| db.experiments.get(id))
            .any(|e| has(&e.title))
        || db
            .run_contexts
            .values()
            .filter(|c| c.run_id == run.id)
            .any(|c| {
                context_fields(c).iter().any(|(_, v)| has(v))
                    || has(&c.conditions.repeats)
                    || c.conditions
                        .datasets
                        .iter()
                        .any(|d| has(&d.split) || has(&dataset_name(db, &d.dataset_id, &d.version)))
            })
        || run.evals.iter().any(|e| {
            has(&e.eval_id)
                || has(&e.metric)
                || has(metric_label(&e.metric))
                || has(&e.slice_id)
                || has(&e.dataset_id)
                || has(&dataset_name(db, &e.dataset_id, &e.dataset_version))
                || db.slices.get(&e.slice_id).is_some_and(|s| has(&s.name))
        })
}

fn rule_for_eval<'a>(db: &'a Db, ev: &EvalRecord) -> Option<&'a str> {
    let slice = db.slices.get(&ev.slice_id)?;
    if slice.dataset_id != ev.dataset_id
        || ev.slice_version == 0
        || (!slice.dataset_version.is_empty() && slice.dataset_version != ev.dataset_version)
    {
        return None;
    }
    if slice.version == ev.slice_version {
        return (!slice.rule.is_empty()).then_some(&slice.rule);
    }
    slice
        .previous_versions
        .iter()
        .find(|rev| rev.version == ev.slice_version && !rev.rule.is_empty())
        .map(|rev| rev.rule.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use rc_core::{workspace, SliceRevision, Store};

    #[test]
    fn data_scope_search_preserves_historical_slice_and_context_revisions() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "运行条件测试").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let run_id = "run_a0";
        let ev = db.runs[run_id].evals[0].clone();
        let s = db.slices.get_mut(&ev.slice_id).unwrap();
        let original = s.rule.clone();
        s.previous_versions.push(SliceRevision {
            version: ev.slice_version,
            rule: original.clone(),
            updated_at: 1,
        });
        s.version = ev.slice_version + 1;
        s.rule = "切片新定义".to_owned();
        assert_eq!(rule_for_eval(&db, &ev), Some(original.as_str()));
        let mut h = History::default();
        for t in [1, 2] {
            let c = RunContext {
                id: new_id(Kind::RunContext),
                run_id: run_id.into(),
                training: format!("train-batch-{t}"),
                created_at: now_ms() + t,
                ..Default::default()
            };
            let cmd = Command::new(&db, "补录运行条件", vec![Change::put(&db, c)]);
            h.submit(&store, &mut db, cmd).unwrap();
        }
        let (mut db, _) = store.load().unwrap();
        assert!(searchable(&db, &db.runs[run_id], "train-batch-1"));
        assert_eq!(
            latest_context(&db, run_id).unwrap().training,
            "train-batch-2"
        );
        let mut state = ContextState::default();
        state.focus(run_id);
        state.dataset = Some((ev.dataset_id.clone(), ev.dataset_version.clone()));
        assert!(state.matches(&ev));
        state.dataset = Some((ev.dataset_id.clone(), "different-version".into()));
        assert!(!state.matches(&ev));
        state.focus(run_id);
        let ctx = egui::Context::default();
        for (theme, width) in [(egui::Theme::Light, 1070.), (egui::Theme::Dark, 440.)] {
            if width < 500. {
                state.drafts.insert(
                    run_id.to_owned(),
                    latest_context(&db, run_id).unwrap().clone(),
                );
            }
            ctx.set_theme(theme);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 510.),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let width = ui.available_width();
                state
                    .show(ui, &mut |db, c| h.submit(&store, db, c), &mut db, None, None)
                    .unwrap();
                assert!(
                    ui.min_rect().width() <= width + 1.0,
                    "运行条件溢出 {} > {width}",
                    ui.min_rect().width()
                );
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
    }
}
