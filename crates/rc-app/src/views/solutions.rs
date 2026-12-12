//! R15/R16. One row per baseline. The role belongs to the version–solution link,
//! so an ablation of one solution cannot appear as its full implementation.
use super::{badge, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::Palette;
use egui::{Frame, Stroke, Ui};
use rc_core::derive::{
    capability_diagnostics, evidence_to_run, solution_implementations, CapabilityDiagnostics,
    EvalMatch, SolutionImplSummary,
};
use rc_core::{
    new_id, now_ms, Card, Dataset, Kind, Layer, Link, MetricCriterion, ModelKind, Slice,
    SliceRevision,
};
use rc_core::{CardRole, Db, Id, ImplRole, Role, RunRole, ThresholdDir};
use std::collections::{BTreeMap, BTreeSet};

type Matrix = BTreeMap<Option<Id>, Vec<SolutionImplSummary>>;

fn matrix(db: &Db, solution: &str) -> Matrix {
    let mut rows: Matrix = db
        .baselines
        .keys()
        .map(|id| (Some(id.clone()), Vec::new()))
        .collect();
    for imp in solution_implementations(db, solution) {
        rows.entry(imp.baseline_id.clone()).or_default().push(imp);
    }
    for items in rows.values_mut() {
        items.sort_by_key(|item| db.versions.get(&item.version_id).map(|v| v.created_at));
    }
    rows
}

// A measurement-only experiment can supply raw measurements. When an experiment
// tests specific solutions, keep its evidence in the declared scope.
fn measured(db: &Db, run: &str, card: &str, solution: &str) -> bool {
    db.links.sources(card, Role::Measures).any(|experiment| {
        if !db
            .links
            .runs_of(experiment)
            .any(|(r, role)| r == run && role != RunRole::Reference)
        {
            return false;
        }
        let mut scoped = false;
        for hypothesis in db.links.targets(experiment, Role::Tests) {
            for target in db.links.targets(hypothesis, Role::Concerns) {
                if target == solution {
                    return true;
                }
                scoped |= db.solutions.contains_key(target);
            }
        }
        !scoped
    })
}

fn show_result(
    ui: &mut Ui,
    db: &Db,
    row: &EvalMatch,
    constraint: bool,
    direction: ThresholdDir,
    jump: &mut Option<JumpTarget>,
) {
    let p = Palette::from_ui(ui);
    let (status, color) = if let Some(reason) = &row.incomparable {
        (format!("口径待核对 · {reason}"), p.muted)
    } else if row.satisfied {
        ("达标".into(), p.ok)
    } else if constraint {
        ("约束越界".into(), p.warn)
    } else {
        ("未达目标".into(), p.warn)
    };
    ui.horizontal_wrapped(|ui| {
        if ui
            .link(format!("{} · {}", row.metric, row.value))
            .on_hover_text(format!("{} / {}", row.run_id, row.eval_id))
            .clicked()
        {
            *jump = Some(JumpTarget::RunEval {
                run_id: row.run_id.clone(),
                eval_id: Some(row.eval_id.clone()),
            });
        }
        ui.small(format!("要求 {} {}", direction.symbol(), row.target));
        if let Some(delta) = row.delta {
            let caption = if direction == ThresholdDir::MaxDrop {
                "相对参照下降"
            } else {
                "实测减目标"
            };
            ui.small(format!("{caption} {delta:+.4}"));
        }
        badge(ui, &status, color, p.bg);
    });
    if let Some((_, ev)) = db.find_eval(&row.eval_id) {
        let slice = db
            .slices
            .get(&ev.slice_id)
            .map(|s| &s.name)
            .unwrap_or(&ev.slice_id);
        ui.small(format!(
            "{slice} · 规则 v{} · {} 个样本",
            ev.slice_version, ev.sample_count
        ));
    }
}

fn show_implementation(
    ui: &mut Ui,
    db: &Db,
    solution: &str,
    imp: &SolutionImplSummary,
    diagnostics: &[&CapabilityDiagnostics],
    jump: &mut Option<JumpTarget>,
) {
    let Some(version) = db.versions.get(&imp.version_id) else {
        return;
    };
    let v = version.label.as_deref().unwrap_or(&version.id);
    if let Some(bid) = &imp.baseline_id {
        if ui.link(v).on_hover_text("打开版本与改动记录").clicked() {
            *jump = Some(JumpTarget::BaselineComponent {
                baseline_id: bid.clone(),
                version_id: version.id.clone(),
                lineage_id: None,
            });
        }
    } else {
        ui.strong(v);
    }
    if !imp.ablated_lineages.is_empty() {
        let names = imp
            .ablated_lineages
            .iter()
            .map(|id| {
                version
                    .parent_id
                    .as_ref()
                    .and_then(|pid| db.snapshot_of_version(pid))
                    .and_then(|s| s.components.iter().find(|c| &c.lineage_id == id))
                    .map(|c| c.title.as_str())
                    .unwrap_or(id)
            })
            .collect::<Vec<_>>();
        ui.small(format!("移除 · {}", names.join("、")));
    }
    let runs: Vec<_> = imp
        .run_ids
        .iter()
        .filter_map(|id| db.runs.get(id))
        .collect();
    if runs.is_empty() {
        ui.weak("此版本尚无运行");
        return;
    }
    if imp.role == ImplRole::Full {
        for diag in diagnostics {
            let cap = &diag.capability_id;
            ui.strong(&diag.capability_title);
            let mut found = false;
            for row in &diag.gap_matches {
                if row.version_id == version.id && measured(db, &row.run_id, cap, solution) {
                    if let Some(goal) = &diag.criterion {
                        show_result(ui, db, row, false, goal.direction, jump);
                        found = true;
                    }
                }
            }
            if !found {
                ui.weak(if diag.criterion.is_some() {
                    "未找到关联实验的目标评测"
                } else {
                    "尚未定义达成标准"
                });
            }
            for cid in db.links.targets(cap, Role::Under) {
                let Some(card) = db
                    .cards
                    .get(cid)
                    .filter(|c| c.role == Some(CardRole::Constraint))
                else {
                    continue;
                };
                ui.small(format!("约束 · {}", card.title));
                let mut seen = false;
                for check in &diag.constraint_checks {
                    if check.constraint_id == *cid
                        && check.eval.version_id == version.id
                        && measured(db, &check.eval.run_id, cid, solution)
                    {
                        show_result(ui, db, &check.eval, true, check.criterion.direction, jump);
                        seen = true;
                    }
                }
                if !seen {
                    ui.weak(if card.criterion_target.is_some() {
                        "暂无对应约束评测"
                    } else {
                        "尚未设置限制值"
                    });
                }
            }
        }
    }
    let mut raw = |ui: &mut Ui| {
        for run in &runs {
            ui.horizontal_wrapped(|ui| {
                if ui.link(&run.id).clicked() {
                    *jump = Some(JumpTarget::RunEval {
                        run_id: run.id.clone(),
                        eval_id: None,
                    });
                }
                if !run.finished {
                    ui.weak("运行未完成");
                }
                if run.evals.is_empty() {
                    ui.weak("尚无切片评测");
                }
            });
            for ev in &run.evals {
                let slice = db
                    .slices
                    .get(&ev.slice_id)
                    .map(|s| &s.name)
                    .unwrap_or(&ev.slice_id);
                if ui
                    .small_button(format!(
                        "{slice} v{} · {} = {}",
                        ev.slice_version, ev.metric, ev.value
                    ))
                    .on_hover_text(&ev.eval_id)
                    .clicked()
                {
                    *jump = Some(JumpTarget::RunEval {
                        run_id: run.id.clone(),
                        eval_id: Some(ev.eval_id.clone()),
                    });
                }
            }
        }
    };
    if imp.role == ImplRole::Ablation || diagnostics.is_empty() {
        raw(ui);
    } else {
        ui.collapsing(format!("原始评测 · {} 次运行", runs.len()), raw);
    }
    for cmp in db.comparisons.values() {
        if cmp.eval_ids().any(|id| {
            db.find_eval(id)
                .is_some_and(|(r, _)| r.version_id == version.id)
        }) {
            let analysis = cmp.analyze(db);
            let delta = analysis.delta.map_or_else(
                || "口径待核对".to_owned(),
                |d| format!("{d:+.4} {}", analysis.delta_unit),
            );
            if ui
                .link(format!("比较 · {} · {delta}", cmp.title))
                .on_hover_text("比较对象减去参照。点击核对双方、单位和其他变化。")
                .clicked()
            {
                *jump = Some(JumpTarget::Comparison(cmp.id.clone()));
            }
        }
    }
    for verdict in db.verdicts.values() {
        if db
            .links
            .find(&verdict.hypothesis_id, Role::Concerns, solution)
            .is_some()
            && verdict
                .evidence
                .iter()
                .any(|id| evidence_to_run(db, id).is_some_and(|r| r.version_id == version.id))
            && ui
                .link(format!("引用此版本的判定 · {}", verdict.verdict.label()))
                .on_hover_text(&verdict.conditions)
                .clicked()
        {
            *jump = Some(JumpTarget::Verdict(verdict.id.clone()));
        }
    }
}

fn render_matrix(ui: &mut Ui, db: &Db, space_db: &Db) -> Option<JumpTarget> {
    let mut jump = None;
    let p = Palette::from_ui(ui);
    let caps = db
        .solutions
        .keys()
        .flat_map(|id| db.links.targets(id, Role::Realizes))
        .collect::<BTreeSet<_>>();
    let diagnostics = caps
        .into_iter()
        .filter_map(|id| capability_diagnostics(db, Some(space_db), id).map(|d| (id, d)))
        .collect::<BTreeMap<_, _>>();
    if db.solutions.is_empty() {
        ui.label("还没有方案。可以在研究问题下记录方案，再关联版本。");
    }
    for sol in db.solutions.values() {
        let goals: Vec<_> = db
            .links
            .targets(&sol.id, Role::Realizes)
            .filter_map(|id| diagnostics.get(id))
            .collect();
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            if ui.link(format!("S{} · {}", sol.seq, sol.title)).clicked() {
                jump = Some(JumpTarget::Solution(sol.id.clone()));
            }
            for q in db
                .links
                .targets(&sol.id, Role::Solves)
                .filter_map(|id| db.questions.get(id))
            {
                if ui.small_button(format!("问题 · {}", q.title)).clicked() {
                    jump = Some(JumpTarget::Question(q.id.clone()));
                }
            }
            for d in &goals {
                if ui
                    .small_button(format!("能力 · {}", d.capability_title))
                    .clicked()
                {
                    jump = Some(JumpTarget::CapabilityDiagnostics(d.capability_id.clone()));
                }
                for phen in d
                    .phenomenon_ids
                    .iter()
                    .filter_map(|id| db.phenomena.get(id))
                {
                    if ui.small_button(format!("现象 · {}", phen.title)).clicked() {
                        jump = Some(JumpTarget::Phenomenon(phen.id.clone()));
                    }
                }
            }
        });
        if goals.is_empty() {
            ui.weak("未关联目标能力，现有实现仍可查看原始评测。");
        }
        let rows = matrix(db, &sol.id);
        if rows.values().all(Vec::is_empty) {
            ui.weak("方案尚未关联实现版本。");
            continue;
        }
        for (bid, items) in &rows {
            let baseline = bid
                .as_ref()
                .and_then(|id| db.baselines.get(id))
                .map(|b| b.name.as_str())
                .unwrap_or("未归属基线");
            Frame::new()
                .fill(p.panel)
                .stroke(Stroke::new(1.0, p.line))
                .inner_margin(10)
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.strong(baseline);
                    if items.is_empty() {
                        ui.weak("该基线尚未关联此方案的实现");
                        return;
                    }
                    ui.columns(2, |columns| {
                        for (column, role) in
                            columns.iter_mut().zip([ImplRole::Full, ImplRole::Ablation])
                        {
                            badge(
                                column,
                                role.label(),
                                if role == ImplRole::Full {
                                    p.flow
                                } else {
                                    p.muted
                                },
                                p.bg,
                            );
                            if !items.iter().any(|item| item.role == role) {
                                column.weak("暂无该类版本");
                            }
                            for imp in items.iter().filter(|item| item.role == role) {
                                column.push_id((&sol.id, &imp.version_id), |ui| {
                                    show_implementation(ui, db, &sol.id, imp, &goals, &mut jump);
                                });
                                column.add_space(6.);
                            }
                        }
                    });
                });
            ui.add_space(5.);
        }
    }
    jump
}

fn criterion_editor(ui: &mut Ui, db: &Db, card: &Card, change: &mut Option<Change>) {
    ui.collapsing("设置指标、切片与阈值", |ui| {
        if db.slices.is_empty() {
            ui.weak("需先登记评测切片，才能核对同一口径的指标。");
            return;
        }
        let key = ui.make_persistent_id((
            "target",
            &card.id,
            db.project.as_ref().map(|p| &p.id),
            format!("{:?}", card.criterion_target),
        ));
        let mut draft = ui
            .ctx()
            .data(|data| data.get_temp::<MetricCriterion>(key))
            .or_else(|| card.criterion_target.clone())
            .unwrap_or_else(|| MetricCriterion {
                metric: String::new(),
                slice_id: String::new(),
                slice_version: 1,
                direction: if card.role == Some(CardRole::Constraint) {
                    ThresholdDir::Le
                } else {
                    ThresholdDir::Ge
                },
                target: 0.0,
            });
        ui.horizontal_wrapped(|ui| {
            let label = db
                .slices
                .get(&draft.slice_id)
                .map(|s| format!("{} v{}", s.name, draft.slice_version))
                .unwrap_or_else(|| "选择切片".into());
            egui::ComboBox::from_id_salt("slice")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for s in db.slices.values() {
                        if ui
                            .selectable_label(
                                s.id == draft.slice_id && s.version == draft.slice_version,
                                format!("{} v{}", s.name, s.version),
                            )
                            .clicked()
                        {
                            draft.slice_id.clone_from(&s.id);
                            draft.slice_version = s.version;
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut draft.metric)
                    .hint_text("指标名，与评测相同")
                    .desired_width(160.),
            );
            egui::ComboBox::from_id_salt("direction")
                .selected_text(draft.direction.symbol())
                .show_ui(ui, |ui| {
                    for dir in [ThresholdDir::Ge, ThresholdDir::Le, ThresholdDir::MaxDrop] {
                        ui.selectable_value(&mut draft.direction, dir, dir.symbol());
                    }
                });
            ui.add(egui::DragValue::new(&mut draft.target).speed(0.01));
        });
        ui.horizontal_wrapped(|ui| {
            ui.small("从已有评测选指标");
            let names = db
                .runs
                .values()
                .flat_map(|r| r.evals.iter())
                .filter(|ev| {
                    ev.slice_id == draft.slice_id && ev.slice_version == draft.slice_version
                })
                .map(|ev| &ev.metric)
                .collect::<BTreeSet<_>>();
            for name in names {
                if ui.small_button(name).clicked() {
                    draft.metric.clone_from(name);
                }
            }
        });
        let valid = db.slices.contains_key(&draft.slice_id)
            && !draft.metric.trim().is_empty()
            && draft.target.is_finite()
            && (draft.direction != ThresholdDir::MaxDrop || draft.target >= 0.);
        if ui
            .add_enabled(valid, egui::Button::new("保存标准"))
            .on_disabled_hover_text("请选择切片并填写指标与有效阈值。")
            .clicked()
        {
            let mut next = card.clone();
            draft.metric = draft.metric.trim().to_owned();
            next.criterion_target = Some(draft);
            *change = Some(Change::put(db, next));
            ui.ctx()
                .data_mut(|data| data.remove::<MetricCriterion>(key));
        } else {
            ui.ctx().data_mut(|data| data.insert_temp(key, draft));
        }
    });
}

fn link_change(db: &Db, from: &str, role: Role, to: &str) -> Result<Change, String> {
    let mut after = db.links.clone();
    if after.remove(from, role, to).is_none() {
        after
            .insert_checked(Link::new(from, role, to), Layer::Project)
            .map_err(|e| e.to_string())?;
    }
    Ok(Change::Links {
        before: db.links.clone(),
        after,
    })
}

fn edit_goals(
    ui: &mut Ui,
    db: &Db,
    jump: &mut Option<JumpTarget>,
) -> Result<Option<Change>, String> {
    let mut pending = None;
    let mut change = None;
    let model = db.model_of_kind(ModelKind::Ideal).map(|m| &m.id);
    let cards: Vec<_> = db
        .cards
        .values()
        .filter(|c| {
            c.parent_id.is_some()
                && Some(&c.model_id) == model
                && matches!(
                    c.role,
                    Some(CardRole::Capability | CardRole::Constraint) | None
                )
        })
        .collect();
    if cards.is_empty() {
        ui.weak("在理想模型中添加能力卡或现实约束卡后，可以在这里关联现象、方案与测量实验。");
    }
    for &card in &cards {
        let constraint = card.role == Some(CardRole::Constraint);
        ui.push_id(&card.id, |ui| {
            let name = if constraint {
                "现实约束"
            } else {
                "目标能力"
            };
            ui.collapsing(format!("{name} · {}", card.title), |ui| {
                if !constraint && ui.link("查看能力诊断与实测").clicked() {
                    *jump = Some(JumpTarget::CapabilityDiagnostics(card.id.clone()));
                }
                if let Some(c) = &card.criterion_target {
                    let slice = db
                        .slices
                        .get(&c.slice_id)
                        .map(|s| &s.name)
                        .unwrap_or(&c.slice_id);
                    ui.small(format!(
                        "{slice} v{} · {} {} {}",
                        c.slice_version,
                        c.metric,
                        c.direction.symbol(),
                        c.target
                    ));
                }
                criterion_editor(ui, db, card, &mut change);
                let mut option = |ui: &mut Ui,
                                  from: &str,
                                  role: Role,
                                  to: &str,
                                  label: &str,
                                  dest: Option<JumpTarget>| {
                    let mut selected = db.links.find(from, role, to).is_some();
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut selected, label).changed() {
                            pending = Some(link_change(db, from, role, to));
                        }
                        if let Some(dest) = dest {
                            if ui.small_button("查看").clicked() {
                                *jump = Some(dest);
                            }
                        }
                    });
                };
                if !constraint {
                    ui.strong("希望改善这项能力的方案");
                    for s in db.solutions.values() {
                        option(
                            ui,
                            &s.id,
                            Role::Realizes,
                            &card.id,
                            &s.title,
                            Some(JumpTarget::Solution(s.id.clone())),
                        );
                    }
                    ui.strong("影响这项能力的现象");
                    for p in db.phenomena.values() {
                        option(
                            ui,
                            &p.id,
                            Role::Affects,
                            &card.id,
                            &p.title,
                            Some(JumpTarget::Phenomenon(p.id.clone())),
                        );
                    }
                    ui.strong("需要同时核对的现实约束");
                    for limit in cards
                        .iter()
                        .filter(|c| c.role == Some(CardRole::Constraint))
                    {
                        option(ui, &card.id, Role::Under, &limit.id, &limit.title, None);
                    }
                }
                ui.strong("实际测量这项指标的实验");
                for exp in db.experiments.values() {
                    option(
                        ui,
                        &exp.id,
                        Role::Measures,
                        &card.id,
                        &exp.title,
                        Some(JumpTarget::Experiment(exp.id.clone())),
                    );
                }
            });
        });
    }
    Ok(pending.transpose()?.or(change))
}

pub fn show(
    ui: &mut Ui,
    submit: &mut Submit,
    db: &mut Db,
    space_db: &Db,
) -> Result<Option<JumpTarget>, String> {
    egui::ScrollArea::vertical()
        .id_salt("solutions_matrix")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.heading("方案与代价");
            ui.weak("按基线查看完整实现的目标和约束。消融只列原始观测，点击评测可回到证据。");
            let mut jump = None;
            dataset_editor(ui, submit, db)?;
            let panel = ui.collapsing("关联能力、现象与约束", |ui| {
                edit_goals(ui, db, &mut jump)
            });
            if let Some(change) = panel.body_returned.transpose()?.flatten() {
                let cmd = Command::new(db, "更新方案、现象与能力的关联或标准", vec![change]);
                submit(db, cmd)?;
            }
            Ok(jump.or(render_matrix(ui, db, space_db)))
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use rc_core::{workspace, Store};

    #[test]
    fn new_project_registers_and_revises_slice_without_overwriting_history() {
        let temp = tempfile::tempdir().unwrap();
        let (store, mut db) = Store::init_project(temp.path(), "空白项目").unwrap();
        let mut history = History::default();
        let mut draft = SliceDraft {
            name: "天气观察".into(),
            version: "2026-12".into(),
            slice_name: "远处".into(),
            rule: "距离 > 40 米".into(),
            ..Default::default()
        };
        let (dataset, changes) = draft.prepare(&db).unwrap();
        let cmd = Command::new(&db, "登记", changes);
        history.submit(&store, &mut db, cmd).unwrap();
        assert!(draft.prepare(&db).is_err());
        draft.dataset = dataset;
        draft.slice = db.slices.keys().next().unwrap().clone();
        assert!(draft.prepare(&db).is_err());
        draft.rule = "距离 > 50 米".into();
        let (_, changes) = draft.prepare(&db).unwrap();
        let cmd = Command::new(&db, "规则升版", changes);
        history.submit(&store, &mut db, cmd).unwrap();
        let (reopened, _) = store.load().unwrap();
        let revised = &reopened.slices[&draft.slice];
        assert_eq!(revised.version, 2);
        assert_eq!(revised.previous_versions[0].rule, "距离 > 40 米");
        assert_eq!(revised.rule, draft.rule);
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.slices[&draft.slice].version, 1);
        history.step(false, &store, &mut db).unwrap();
        assert!(db.slices.is_empty() && db.datasets.is_empty());
    }

    #[test]
    fn full_version_gains_and_costs_stay_separate_from_ablation() {
        let temp = tempfile::tempdir().unwrap();
        let (space, space_db) = Store::init_space(temp.path(), "方案与代价").unwrap();
        let (_store, mut db) = workspace::create_demo(&space).unwrap();
        let rows = matrix(&db, "sol_1");
        let dense = &rows[&Some("bl_dense".to_owned())];
        assert!(dense
            .iter()
            .any(|r| r.version_id == "mv_a2" && r.role == ImplRole::Full));
        assert!(dense
            .iter()
            .any(|r| r.version_id == "mv_a2_abl" && r.role == ImplRole::Ablation));
        let diag = capability_diagnostics(&db, Some(&space_db), "card_i1").unwrap();
        assert!(diag
            .gap_matches
            .iter()
            .any(|e| e.run_id == "run_a2" && e.satisfied));
        assert!(diag.gap_matches.iter().all(|e| e.run_id != "run_a2_abl"));
        assert!(diag
            .constraint_checks
            .iter()
            .any(|c| c.eval.run_id == "run_a2" && c.violated));
        assert!(measured(&db, "run_a2", "card_i1", "sol_1"));
        assert!(!measured(&db, "run_a2", "card_i1", "sol_unrelated"));
        let ctx = egui::Context::default();
        for dark in [false, true] {
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1090., 900.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    show(
                        ui,
                        &mut |_, _| panic!("view must not edit"),
                        &mut db,
                        &space_db,
                    )
                    .unwrap();
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn capability_links_survive_reopen_and_undo() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "能力关系").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let mut history = History::default();
        for (from, role, to) in [
            ("sol_1", Role::Realizes, "card_i1"),
            ("phen_own", Role::Affects, "card_i1"),
            ("card_i1", Role::Under, "card_i_constraint"),
            ("exp_verify", Role::Measures, "card_i_constraint"),
        ] {
            let before = db.links.find(from, role, to).is_some();
            let change = link_change(&db, from, role, to).unwrap();
            let command = Command::new(&db, "切换关联", vec![change]);
            history.submit(&store, &mut db, command).unwrap();
            let (reopened, _) = store.load().unwrap();
            assert_ne!(reopened.links.find(from, role, to).is_some(), before);
            history.step(false, &store, &mut db).unwrap();
            let (undone, _) = store.load().unwrap();
            assert_eq!(undone.links.find(from, role, to).is_some(), before);
        }
    }
}

#[derive(Clone, Default)]
struct SliceDraft {
    dataset: Id,
    name: String,
    version: String,
    path: String,
    hash: String,
    slice: Id,
    slice_name: String,
    rule: String,
}

impl SliceDraft {
    fn prepare(&self, db: &Db) -> Result<(Id, Vec<Change>), String> {
        let mut changes = Vec::new();
        let dataset = if self.dataset.is_empty() {
            let name = self.name.trim();
            let version = self.version.trim();
            if name.is_empty() || version.is_empty() {
                return Err("请填写数据集名称与版本。".into());
            }
            if db
                .datasets
                .values()
                .any(|d| d.name == name && d.version == version)
            {
                return Err("已登记同名同版本的数据集，请在上方选择并添加切片。".into());
            }
            let d = Dataset {
                id: new_id(Kind::Dataset),
                name: name.to_owned(),
                version: version.to_owned(),
                path: self.path.trim().to_owned(),
                hash: self.hash.trim().to_owned(),
            };
            changes.push(Change::put(db, d.clone()));
            d
        } else {
            db.datasets
                .get(&self.dataset)
                .cloned()
                .ok_or("请选择已有数据集")?
        };
        let name = self.slice_name.trim();
        let rule = self.rule.trim();
        if name.is_empty() || rule.is_empty() {
            return Err("请填写切片名称和筛选规则。若使用全部样本，可写明「全部样本」。".into());
        }
        let slice = if self.slice.is_empty() {
            if db
                .slices
                .values()
                .any(|s| s.dataset_id == dataset.id && s.name == name)
            {
                return Err("已有同名切片，修改筛选条件时请为原切片增加规则版本。".into());
            }
            Slice {
                id: new_id(Kind::Slice),
                name: name.to_owned(),
                dataset_id: dataset.id.clone(),
                dataset_version: dataset.version,
                version: 1,
                rule: rule.to_owned(),
                description: String::new(),
                previous_versions: Vec::new(),
            }
        } else {
            let mut next = db
                .slices
                .get(&self.slice)
                .filter(|s| s.dataset_id == dataset.id && s.dataset_version == dataset.version)
                .cloned()
                .ok_or("原切片与当前数据版本不一致，请重新选择。")?;
            if next.rule.trim() == rule {
                return Err("规则没有变化，无需升版。".into());
            }
            next.previous_versions.push(SliceRevision {
                version: next.version,
                rule: next.rule,
                updated_at: now_ms(),
            });
            next.version = next.version.checked_add(1).ok_or("切片版本号已达上限")?;
            next.rule = rule.to_owned();
            next
        };
        changes.push(Change::put(db, slice));
        Ok((dataset.id, changes))
    }
}

/// 共用同一份词表。登记或升版只写定义，不改动已有实验、评测和判定。
pub fn dataset_editor(ui: &mut Ui, submit: &mut Submit, db: &mut Db) -> Result<(), String> {
    let key = ui.make_persistent_id(("slice_draft", db.project.as_ref().map(|p| &p.id)));
    ui.collapsing("登记数据集与切片", |ui| -> Result<(), String> {
        let mut draft = ui
            .ctx()
            .data(|d| d.get_temp::<SliceDraft>(key))
            .unwrap_or_default();
        let mut message = ui
            .ctx()
            .data(|d| d.get_temp::<String>(key))
            .unwrap_or_default();
        let old = draft.dataset.clone();
        let label = db
            .datasets
            .get(&old)
            .map(|d| format!("{} · {}", d.name, d.version))
            .unwrap_or_else(|| "新增数据集或版本".into());
        egui::ComboBox::from_id_salt("dataset")
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.dataset, String::new(), "新增数据集或版本");
                for d in db.datasets.values() {
                    ui.selectable_value(
                        &mut draft.dataset,
                        d.id.clone(),
                        format!("{} · {}", d.name, d.version),
                    );
                }
            });
        if old != draft.dataset {
            message.clear();
            draft = SliceDraft {
                dataset: draft.dataset,
                ..Default::default()
            };
        }
        if draft.dataset.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (field, hint) in [
                    (&mut draft.name, "数据集名称"),
                    (&mut draft.version, "数据版本"),
                    (&mut draft.path, "路径（可选）"),
                    (&mut draft.hash, "内容指纹（可选）"),
                ] {
                    ui.add(
                        egui::TextEdit::singleline(field)
                            .desired_width(165.)
                            .hint_text(hint),
                    );
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(draft.slice.is_empty(), "新切片")
                    .clicked()
                {
                    message.clear();
                    draft.slice.clear();
                    draft.slice_name.clear();
                    draft.rule.clear();
                }
                for s in db.slices.values().filter(|s| s.dataset_id == draft.dataset) {
                    if ui
                        .selectable_label(draft.slice == s.id, format!("{} v{}", s.name, s.version))
                        .clicked()
                    {
                        message.clear();
                        draft.slice.clone_from(&s.id);
                        draft.slice_name.clone_from(&s.name);
                        draft.rule.clone_from(&s.rule);
                    }
                }
            });
        }
        if let Some(existing) = db.slices.get(&draft.slice) {
            for old in &existing.previous_versions {
                ui.small(format!("原规则 v{} · {}", old.version, old.rule));
            }
            ui.small(format!(
                "现行规则 v{} · {}。升版后保留原评测与引用。",
                existing.version, existing.rule
            ));
        } else {
            ui.add(
                egui::TextEdit::singleline(&mut draft.slice_name)
                    .hint_text("切片名，例如雨天远距离目标"),
            );
        }
        ui.add(
            egui::TextEdit::singleline(&mut draft.rule)
                .desired_width(f32::INFINITY)
                .hint_text("记录筛选规则，例如雨天且目标距离大于 40 米"),
        );
        let action = if draft.slice.is_empty() {
            "登记切片"
        } else {
            "保存为新版规则"
        };
        if ui.button(action).clicked() {
            match draft.prepare(db) {
                Ok((dataset, changes)) => {
                    let command = Command::new(db, action, changes);
                    submit(db, command)?;
                    message.clear();
                    draft = SliceDraft {
                        dataset,
                        ..Default::default()
                    };
                }
                Err(reason) => {
                    message = reason;
                }
            }
        }
        if !message.is_empty() {
            super::warn_box(ui, &message);
        }
        ui.ctx().data_mut(|d| {
            d.insert_temp(key, draft);
            d.insert_temp(key, message);
        });
        Ok(())
    })
    .body_returned
    .transpose()?;
    Ok(())
}
