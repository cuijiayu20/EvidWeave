//! Optional structured portions of the existing append-only run context.
use super::comparisons::{eval_text, value_text};
use egui::{ComboBox, TextEdit, Ui};
use rc_core::{
    comparison::ComparisonAnalysis,
    research::{Agreement, Conditions, DataUse, PaperCheck, Stage},
    Comparison, Db, Run, RunContext,
};
fn use_label(db: &Db, d: &DataUse) -> String {
    format!(
        "{} · {} {} {}",
        if d.stage == Stage::Training {
            "训练"
        } else {
            "推理"
        },
        db.datasets
            .get(&d.dataset_id)
            .map_or("原数据集", |t| &t.name),
        d.version,
        d.split
    )
}
fn overlap(ui: &mut Ui, c: &Conditions) {
    match c.overlap() {
        Some((n, a, b)) => {
            ui.label(format!("已提供的训练样本 {a} 个，评测样本 {b} 个，共同标识 {n} 个。仅核对这两份清单中的相同标识。"));
        }
        None => {
            ui.weak("需要同一编号体系和两份样本清单，才能核对是否重叠。");
        }
    }
}
pub(super) fn edit(ui: &mut Ui, db: &Db, run: &Run, ctx: &mut RunContext) {
    let c = &mut ctx.conditions;
    ui.collapsing("选择数据卡与重复组", |ui| {
        for stage in [Stage::Training, Stage::Inference] {
            let label = if stage == Stage::Training {
                "添加训练数据"
            } else {
                "添加推理数据"
            };
            ui.menu_button(label, |ui| {
                if db.datasets.is_empty() {
                    ui.weak("请先导入数据集");
                }
                for d in db.datasets.values() {
                    if ui.button(format!("{} · {}", d.name, d.version)).clicked() {
                        c.datasets.push(DataUse {
                            stage: stage.clone(),
                            dataset_id: d.id.clone(),
                            version: d.version.clone(),
                            split: String::new(),
                        });
                        ui.close();
                    }
                }
            });
        }
        let mut remove = None;
        for (i, d) in c.datasets.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(use_label(db, d));
                    ui.add(
                        TextEdit::singleline(&mut d.version)
                            .hint_text("版本")
                            .desired_width(70.),
                    );
                    ui.add(
                        TextEdit::singleline(&mut d.split)
                            .hint_text("划分或范围")
                            .desired_width(145.),
                    );
                    if ui.small_button("移除").clicked() {
                        remove = Some(i);
                    }
                })
            });
        }
        if let Some(i) = remove {
            c.datasets.remove(i);
        }
        ui.label("重复组");
        ui.add(
            TextEdit::singleline(&mut c.repeats)
                .hint_text("同版、同配置、独立重跑填写同一组名")
                .desired_width(f32::INFINITY),
        );
        ui.small("评测范围来自原始评测。仅换种子的完整重跑可以同组，重新计分和局部补跑另存。");
    });
    ui.collapsing("核对训练与评测样本", |ui| {
        ui.add(
            TextEdit::singleline(&mut c.namespace)
                .hint_text("共同的编号体系，例如原视频编号")
                .desired_width(f32::INFINITY),
        );
        ui.columns(2, |col| {
            col[0].add(
                TextEdit::multiline(&mut c.train_keys)
                    .desired_rows(3)
                    .hint_text("训练样本，每行一个"),
            );
            col[1].add(
                TextEdit::multiline(&mut c.eval_keys)
                    .desired_rows(3)
                    .hint_text("评测样本，每行一个"),
            );
        });
        overlap(ui, c);
    });
    ui.collapsing("对照论文报告值", |ui| {
        ui.small(
            "先选本次评测，再选论文中对应的一行。切片、计分方法、单位和样本范围需要逐项核对。",
        );
        if db.baselines.values().all(|b| b.reported_metrics.is_empty()) {
            ui.weak("模型尚未登记文献报告值。");
        }
        for e in &run.evals {
            ui.push_id(&e.eval_id, |ui| {
                let slice = db
                    .slices
                    .get(&e.slice_id)
                    .map_or("切片", |s| s.name.as_str());
                ui.menu_button(format!("{} · {slice} ▾", eval_text(e)), |ui| {
                    for b in db.baselines.values() {
                        for m in &b.reported_metrics {
                            if c.reports.iter().any(|r| {
                                r.eval_id == e.eval_id && r.baseline_id == b.id && &r.report == m
                            }) {
                                continue;
                            }
                            if ui
                                .button(format!(
                                    "{} · {} · {}  {}",
                                    b.name, m.slice_label, m.metric, m.value.value
                                ))
                                .clicked()
                            {
                                c.reports.push(PaperCheck {
                                    eval_id: e.eval_id.clone(),
                                    baseline_id: b.id.clone(),
                                    report: m.clone(),
                                    agreement: Agreement::Unknown,
                                    note: String::new(),
                                });
                                ui.close();
                            }
                        }
                    }
                });
            });
        }
        let mut remove = None;
        for (i, t) in c.reports.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.label(pair(db, t));
                ui.horizontal_wrapped(|ui| {
                    ComboBox::from_id_salt("protocol")
                        .selected_text(t.agreement.label())
                        .show_ui(ui, |ui| {
                            for state in [
                                Agreement::Unknown,
                                Agreement::Same,
                                Agreement::Partial,
                                Agreement::Different,
                            ] {
                                let label = state.label();
                                ui.selectable_value(&mut t.agreement, state, label);
                            }
                        });
                    if ui.small_button("移除").clicked() {
                        remove = Some(i);
                    }
                });
                ui.add(
                    TextEdit::singleline(&mut t.note)
                        .hint_text("写明核对依据与仍有的差异")
                        .desired_width(f32::INFINITY),
                );
            });
        }
        if let Some(i) = remove {
            c.reports.remove(i);
        }
    });
}
fn pair(db: &Db, t: &PaperCheck) -> String {
    let actual = db
        .find_eval(&t.eval_id)
        .map(|(_, e)| eval_text(e))
        .unwrap_or_default();
    let name = db
        .baselines
        .get(&t.baseline_id)
        .map_or("原模型", |b| &b.name);
    format!(
        "本地 {actual}   /   论文 {name} · {} · {}  {}",
        t.report.slice_label, t.report.metric, t.report.value.value
    )
}
pub(super) fn show(ui: &mut Ui, db: &Db, c: &Conditions) {
    for d in &c.datasets {
        ui.label(use_label(db, d));
    }
    if !c.repeats.is_empty() {
        ui.label(format!("重复组 · {}", c.repeats));
    }
    if !c.train_keys.is_empty() || !c.eval_keys.is_empty() {
        overlap(ui, c);
    }
    for t in &c.reports {
        ui.label(pair(db, t));
        ui.small(format!("{} · {}", t.agreement.label(), t.note));
    }
}
pub(super) fn spread(ui: &mut Ui, c: &Comparison, a: &ComparisonAnalysis) {
    for (i, ids) in [&c.left, &c.right].iter().enumerate() {
        if ids.len() < 2 {
            continue;
        }
        let side = if i == 0 { "参照" } else { "比较对象" };
        if let Some(s) = &a.repeats[i] {
            ui.label(format!(
                "{side} · {} · {} 次完整重跑，均值 {}，样本标准差 {}",
                s.group,
                s.count,
                value_text(s.mean, &c.unit),
                value_text(s.sample_sd, &c.unit)
            ));
        } else {
            ui.weak(format!(
                "{side}包含多次测量，尚未核实为同组的不同种子完整重跑，不估算重复波动。"
            ));
        }
    }
}
