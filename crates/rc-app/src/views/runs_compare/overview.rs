//! 已确认样本范围的比较才画差值。每一行都能回到原始比较。
mod table;
use super::{experiment_name, run_name, version_name, JumpTarget, Sections};
use crate::theme::{self, Palette};
use crate::views::metric_chart::{series_colors, Scale};
use crate::views::{
    badge,
    comparisons::{metric_label, value_text},
};
use egui::{pos2, vec2, Align2, Color32, FontId, Frame, Rect, Stroke, Ui};
use rc_core::comparison::{ComparisonAnalysis, ComparisonCounts};
use rc_core::{Comparison, Db, Id, Role, Run};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct WindowPicker {
    choosing: bool,
    charts: bool,
    pub(super) compact: bool,
    selected: BTreeSet<Id>,
}

impl WindowPicker {
    pub(super) fn toolbar(
        &mut self,
        ui: &mut Ui,
        sections: &Sections<'_>,
        jump: &mut Option<JumpTarget>,
    ) {
        if self.compact && !self.choosing && !sections.is_empty() {
            if ui.button(if self.charts { "切换表格" } else { "切换图表" }).clicked() {
                self.charts=!self.charts;
            }
        }
        if sections.values().map(Vec::len).sum::<usize>() < 2 {
            self.choosing=false;
            self.selected.clear();
            return;
        }
        if !self.choosing {
            if ui
                .button("按指标卡片对比")
                .on_hover_text("按选定的指标和条件分开查看已记录的结果")
                .clicked()
            {
                self.choosing = true;
            }
            return;
        }
        let visible = sections
            .values()
            .flatten()
            .map(|c| c.id.as_str())
            .collect::<BTreeSet<_>>();
        self.selected.retain(|id| visible.contains(id.as_str()));
        if ui.small_button("全选").clicked() {
            self.selected = visible.into_iter().map(str::to_owned).collect();
        }
        let label = format!("对比 {} 张卡片", self.selected.len());
        if ui
            .add_enabled(!self.selected.is_empty(), egui::Button::new(label))
            .clicked()
        {
            *jump = Some(JumpTarget::CompareWindows(
                std::mem::take(&mut self.selected).into_iter().collect(),
            ));
            self.choosing = false;
        }
        if ui.small_button("取消").clicked() {
            self.choosing=false;
            self.selected.clear();
        }
    }

    fn link(&mut self, ui: &mut Ui, cmp: &Comparison, title: &str, jump: &mut Option<JumpTarget>) {
        if self.choosing {
            let mut selected = self.selected.contains(&cmp.id);
            if ui
                .checkbox(&mut selected, title)
                .on_hover_text(&cmp.title)
                .changed()
            {
                if selected {
                    self.selected.insert(cmp.id.clone());
                } else {
                    self.selected.remove(&cmp.id);
                }
            }
        } else if ui
            .link(theme::text(title, 14.).strong())
            .on_hover_text(format!("{} · 在画布中查看", cmp.title))
            .clicked()
        {
            *jump = Some(JumpTarget::Comparison(cmp.id.clone()));
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Group<'a> {
    metric: &'a str,
    dataset: (&'a str, &'a str),
    protocol: (&'a str, &'a str),
    unit: &'a str,
    direction: &'a str,
    left: Vec<&'a str>,
    right: Vec<&'a str>,
}

struct Row<'a> {
    cmp: &'a Comparison,
    result: ComparisonAnalysis,
    slice: &'a str,
    n: u32,
}
type Groups<'a> = BTreeMap<Group<'a>, Vec<Row<'a>>>;

fn collect<'a>(db: &'a Db, comparisons: &[&'a Comparison]) -> (Groups<'a>, Vec<Row<'a>>) {
    let mut groups = Groups::new();
    let mut excluded = Vec::new();
    for &cmp in comparisons {
        let result = cmp.analyze(db);
        let Some((_, ev)) = cmp.left.first().and_then(|id| db.find_eval(id)) else {
            excluded.push(Row {
                cmp,
                result,
                slice: "",
                n: 0,
            });
            continue;
        };
        let slice = db
            .slices
            .get(&ev.slice_id)
            .filter(|s| s.version == ev.slice_version)
            .map(|s| s.name.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&cmp.title);
        let row = Row {
            cmp,
            result,
            slice,
            n: ev.sample_count,
        };
        if row.result.delta.is_none() || !row.result.issues.is_empty() {
            excluded.push(row);
            continue;
        }
        let side = |ids: &[Id]| {
            let mut a = ids
                .iter()
                .filter_map(|id| db.find_eval(id).map(|(r, _)| r.id.as_str()))
                .collect::<Vec<_>>();
            a.sort_unstable();
            a
        };
        let key = Group {
            metric: &ev.metric,
            dataset: (&ev.dataset_id, &ev.dataset_version),
            protocol: (&ev.protocol, &ev.eval_script_version),
            unit: &cmp.unit,
            direction: &cmp.direction,
            left: side(&cmp.left),
            right: side(&cmp.right),
        };
        groups.entry(key).or_default().push(row);
    }
    for rows in groups.values_mut() {
        rows.sort_by_key(|r| (r.cmp.created_at, &r.cmp.id));
    }
    (groups, excluded)
}

fn counts(db: &Db, sections: &Sections<'_>) -> ComparisonCounts {
    let comparisons = sections.values().map(Vec::len).sum::<usize>();
    if comparisons == db.comparisons.len() {
        return ComparisonCounts::for_db(db);
    }
    let mut evals = BTreeSet::new();
    let mut runs = BTreeSet::new();
    for c in sections.values().flatten() {
        for id in c.eval_ids() {
            if let Some((run, _)) = db.find_eval(id) {
                evals.insert(id);
                runs.insert(&run.id);
            }
        }
    }
    ComparisonCounts {
        comparisons,
        evaluations: evals.len(),
        runs: runs.len(),
    }
}

fn attribution(db: &Db, cmp: &Comparison) -> Option<&'static str> {
    if cmp.experiment_id.is_some() {
        return None;
    }
    match cmp.experiment_ids(db).len() {
        0 => None,
        1 => Some("按运行推断"),
        _ => Some("多实验复用"),
    }
}

fn origin_badge(ui: &mut Ui, label: &str) {
    let p = Palette::from_ui(ui);
    ui.label(theme::text(label, theme::SMALL).color(p.muted))
        .on_hover_text("没有手动指定所属实验。此处根据同时使用全部参评运行的实验推断关联。");
}

pub(super) fn show(
    ui: &mut Ui,
    db: &Db,
    root: &std::path::Path,
    sections: &Sections<'_>,
    single_experiment: bool,
    labels: Option<&BTreeSet<Id>>,
    windows: &mut WindowPicker,
    jump: &mut Option<JumpTarget>,
) {
    if sections.is_empty() {
        ui.strong("当前范围还没有保存比较");
        ui.label("在「按运行查看」浏览已有指标，或新建比较，选定参照、评测和样本范围。");
        return;
    }
    let totals = counts(db, sections);
    let mut entries = sections.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(ids, _)| {
        (
            ids.is_empty(),
            ids.len() > 1,
            ids.first()
                .and_then(|id| db.experiments.get(id))
                .map(|exp| exp.seq),
        )
    });
    if sections.len() > 1 {
        ui.weak(format!(
            "共 {} 组比较 · {} 条评测 · {} 次运行（去重）",
            totals.comparisons, totals.evaluations, totals.runs
        ));
    }
    for (ids, comparisons) in entries {
        ui.push_id(ids, |ui| {
            // Use one compact caption for uniform sections. A shared run may also
            // have explicitly assigned comparisons, which must not inherit that badge.
            let origins = comparisons
                .iter()
                .map(|cmp| attribution(db, cmp))
                .collect::<BTreeSet<_>>();
            let mixed = origins.len() > 1;
            // A reference run can bring in historical comparisons from another
            // experiment. Keep them accessible without displacing assigned results.
            if single_experiment && mixed && origins.contains(&None) {
                let (assigned, inferred): (Vec<_>, Vec<_>) = comparisons.iter().copied()
                    .partition(|cmp| cmp.experiment_id.is_some());
                if !assigned.is_empty() && !inferred.is_empty() {
                    let own = counts(db, &Sections::from([(ids.clone(), assigned.clone())]));
                    ui.strong(format!(
                        "本实验明确记录 · {} 组比较 · {} 条评测 · {} 次运行（去重）",
                        own.comparisons, own.evaluations, own.runs
                    ));
                    ui.add_space(6.);
                    section(ui, db, root, &assigned, false, false, windows, jump);
                    let header = egui::CollapsingHeader::new(format!(
                        "按运行推断的其他比较 · {} 组", inferred.len()
                    )).id_salt("shared_comparisons").open(windows.choosing.then_some(true));
                    header.show(ui, |ui| {
                        ui.weak("这些比较没有指定实验，但双方运行都被本实验使用。它们可能来自其他实验。");
                        section(ui, db, root, &inferred, false, true, windows, jump);
                    });
                    return;
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ids.is_empty() {
                    ui.strong(if labels.is_some() {
                        "其他相关比较"
                    } else {
                        "跨实验与未关联"
                    });
                } else if !single_experiment {
                    if ids.len() > 1 {
                        ui.strong("多项实验共用这些运行");
                    } else {
                        ui.strong("实验");
                    }
                    for id in ids {
                        let name = theme::text(experiment_name(db, id), theme::BODY).strong();
                        if ui.link(name).on_hover_text("打开实验与判定").clicked() {
                            *jump = Some(JumpTarget::Experiment(id.clone()));
                        }
                    }
                }
                if !mixed {
                    if let Some(Some(label)) = origins.first() {
                        origin_badge(ui, label);
                    }
                }
                if sections.len() == 1 {
                    ui.weak(format!(
                        "{} 组比较，涉及 {} 条评测、{} 次运行（去重）",
                        totals.comparisons, totals.evaluations, totals.runs
                    ));
                } else {
                    ui.weak(format!("{} 组比较", comparisons.len()));
                }
            });
            if ids.len() > 1 {
                ui.weak("尚未指定唯一实验。共享比较在全部结果中只计一次。");
            }
            ui.add_space(6.);
            section(
                ui,
                db,
                root,
                comparisons,
                ids.is_empty() && labels.is_none(),
                mixed,
                windows,
                jump,
            );
        });
    }
    ui.add_space(8.);
    ui.weak("差值按比较组减去参照组计算。共享运行的多个切片不能当作独立重复。");
}

fn section(
    ui: &mut Ui,
    db: &Db,
    root: &std::path::Path,
    comparisons: &[&Comparison],
    outside: bool,
    mixed: bool,
    windows: &mut WindowPicker,
    jump: &mut Option<JumpTarget>,
) {
    let p = Palette::from_ui(ui);
    let (groups, excluded) = collect(db, comparisons);
    if !excluded.is_empty() {
        Frame::new()
            .fill(p.warn_bg)
            .corner_radius(9)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.strong("以下比较暂不计算差值，点击标题可看原始评测");
                for row in &excluded {
                    ui.horizontal_wrapped(|ui| {
                        windows.link(ui, row.cmp, &row.cmp.title, jump);
                        if mixed {
                            if let Some(label) = attribution(db, row.cmp) {
                                origin_badge(ui, label);
                            }
                        }
                        ui.label(
                            row.result
                                .issues
                                .first()
                                .map(String::as_str)
                                .unwrap_or("条件不足"),
                        );
                    });
                    let versions = |ids: &[Id]| {
                        let names = ids
                            .iter()
                            .filter_map(|id| db.find_eval(id))
                            .map(|(r, _)| crate::views::experiment_scope::run_label(db, r))
                            .collect::<BTreeSet<_>>();
                        if names.is_empty() {
                            "版本待核对".to_owned()
                        } else {
                            names.into_iter().collect::<Vec<_>>().join("、")
                        }
                    };
                    ui.small(format!(
                        "参照 {}　比较 {}",
                        versions(&row.cmp.left),
                        versions(&row.cmp.right)
                    ));
                    if row.result.issues.len() > 1 {
                        ui.push_id(&row.cmp.id, |ui| {
                            ui.collapsing("其他原因", |ui| {
                                for issue in &row.result.issues[1..] {
                                    ui.label(issue);
                                }
                            })
                        });
                    }
                }
            });
        ui.add_space(10.);
    }
    if windows.compact && !windows.charts && !windows.choosing && !outside {
        table::render(ui,db,&groups,mixed,jump);
        return;
    }
    let mut cards = groups.into_iter().collect::<Vec<_>>();
    // Keep related slices together and order cards by the first recorded comparison.
    cards.sort_by_key(|(_, rows)| rows[0].cmp.created_at);
    let columns = if ui.available_width() >= 874. && cards.len() > 1 {
        2
    } else {
        1
    };
    for chunk in cards.chunks(columns) {
        ui.columns(chunk.len(), |cols| {
            for (col, (group, rows)) in cols.iter_mut().zip(chunk) {
                col.push_id(&rows[0].cmp.id, |ui| {
                    card(ui, db, root, group, rows, outside, mixed, windows, jump)
                });
            }
        });
        ui.add_space(12.);
    }
}

fn side_name(db: &Db, ids: &[&str], all: &[&Run]) -> String {
    let versions = ids
        .iter()
        .filter_map(|id| db.runs.get(*id))
        .map(|r| version_name(db, &r.version_id))
        .collect::<BTreeSet<_>>();
    if ids.len() == 1 {
        return db
            .runs
            .get(ids[0])
            .map(|r| run_name(db, r, all))
            .unwrap_or_else(|| "版本待核对".to_string());
    }
    format!(
        "{} · {} 次运行均值",
        versions.into_iter().collect::<Vec<_>>().join("、"),
        ids.len()
    )
}

fn card(
    ui: &mut Ui,
    db: &Db,
    root: &std::path::Path,
    g: &Group<'_>,
    rows: &[Row<'_>],
    outside: bool,
    mixed: bool,
    windows: &mut WindowPicker,
    jump: &mut Option<JumpTarget>,
) {
    let p = Palette::from_ui(ui);
    let colors = series_colors(ui);
    let all = g
        .left
        .iter()
        .chain(g.right.iter())
        .filter_map(|id| db.runs.get(*id))
        .collect::<Vec<_>>();
    let left = side_name(db, &g.left, &all);
    let right = side_name(db, &g.right, &all);
    let is_rate = matches!(g.unit, "percent" | "fraction");
    let scale = Scale::new(
        g.unit,
        rows.iter()
            .flat_map(|r| [r.result.left_mean, r.result.right_mean])
            .flatten(),
    );
    Frame::new()
        .fill(p.panel)
        .corner_radius(12)
        .stroke(Stroke::new(1., p.line))
        .inner_margin(17)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    theme::text(metric_label(g.metric), 17.)
                        .strong()
                        .color(p.ink),
                )
                .on_hover_text(g.metric);
                let direction = match g.direction {
                    "higher" => "越高越好",
                    "lower" => "越低越好",
                    _ => "",
                };
                if !direction.is_empty() {
                    badge(ui, direction, p.muted, p.bg);
                }
            });
            ui.add_space(4.);
            for (kind, name, color) in [("参照", left, colors[0]), ("比较", right, colors[1])] {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, color);
                    ui.label(theme::text(kind, theme::SMALL).color(p.muted));
                    ui.add(egui::Label::new(theme::text(&name, theme::BODY)).wrap());
                });
            }
            if outside {
                let sources = all
                    .iter()
                    .flat_map(|r| db.links.sources(&r.id, Role::Uses))
                    .filter(|id| db.experiments.contains_key(*id))
                    .collect::<BTreeSet<_>>();
                ui.horizontal_wrapped(|ui| {
                    if sources.is_empty() {
                        ui.weak("运行尚未关联实验");
                    } else {
                        ui.weak("无共同实验 · 运行来自");
                        for id in sources {
                            if ui.link(experiment_name(db, id)).clicked() {
                                *jump = Some(JumpTarget::Experiment(id.clone()));
                            }
                        }
                    }
                });
            }
            ui.add_space(5.);
            let duplicates =
                rows.iter().map(|r| r.slice).collect::<BTreeSet<_>>().len() != rows.len();
            for row in rows {
                ui.push_id(&row.cmp.id, |ui| {
                    ui.separator();
                    ui.add_space(3.);
                    let delta = row.result.delta.unwrap();
                    let title = if duplicates || rows.len() == 1 {
                        row.cmp.title.as_str()
                    } else {
                        row.slice
                    };
                    ui.horizontal_wrapped(|ui| {
                        windows.link(ui, row.cmp, title, jump);
                        if mixed {
                            if let Some(label) = attribution(db, row.cmp) {
                                origin_badge(ui, label);
                            }
                        }
                        ui.label(
                            theme::text(format!("{} 个样本", row.n), theme::SMALL).color(p.muted),
                        );
                        let positive = match g.direction {
                            "higher" => Some(delta > 0.),
                            "lower" => Some(delta < 0.),
                            _ => None,
                        };
                        let (fg, bg) = match (delta == 0., positive) {
                            (true, _) | (_, None) => (p.muted, p.bg),
                            (_, Some(true)) => (
                                if ui.visuals().dark_mode {
                                    p.ok
                                } else {
                                    Color32::from_rgb(0, 113, 83)
                                },
                                p.ok.gamma_multiply(0.10),
                            ),
                            (_, Some(false)) => (p.bad, p.bad.gamma_multiply(0.09)),
                        };
                        let val = delta_label(delta, &row.result.delta_unit, is_rate);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            badge(ui, &val, fg, bg);
                        });
                    });
                    ui.add_space(4.);
                    for (v, c, tag) in [
                        (row.result.left_mean.unwrap(), colors[0], "参照"),
                        (row.result.right_mean.unwrap(), colors[1], "比较"),
                    ] {
                        let value = value_text(v, g.unit);
                        bar(ui, tag, c, scale, v, &value, p);
                    }
                    super::paired::show(ui, db, row.cmp, root);
                    ui.add_space(4.);
                });
            }
            ui.separator();
            ui.collapsing("口径与原始评测", |ui| {
                if let Some(ds) = db.datasets.get(g.dataset.0) {
                    ui.label(&ds.name);
                }
                ui.label(g.protocol.0);
                ui.small(format!(
                    "数据版本 {} · 评测脚本 {}",
                    g.dataset.1, g.protocol.1
                ));
                for r in rows {
                    ui.strong(&r.cmp.title);
                    ui.label(&r.cmp.coverage);
                    if !r.cmp.other_changes.is_empty() {
                        ui.weak(&r.cmp.other_changes);
                    }
                    for (side, ids) in [("参照", &r.cmp.left), ("比较", &r.cmp.right)] {
                        for id in ids {
                            if let Some((run, ev)) = db.find_eval(id) {
                                let label = format!(
                                    "{side} · {} · {} →",
                                    run_name(db, run, &all),
                                    value_text(ev.value, g.unit)
                                );
                                if ui.link(label).on_hover_text(id).clicked() {
                                    *jump = Some(JumpTarget::RunEval {
                                        run_id: run.id.clone(),
                                        eval_id: Some(id.clone()),
                                    });
                                }
                            }
                        }
                    }
                }
            });
        });
}

fn delta_label(delta: f64, unit: &str, rate: bool) -> String {
    if delta == 0. {
        return "持平".into();
    }
    let sign = if delta > 0. { "+" } else { "−" };
    if rate && delta.abs() >= 0.005 {
        format!("{sign}{:.2} 个百分点", delta.abs())
    } else {
        format!("{sign}{}", value_text(delta.abs(), unit))
    }
}

fn bar(ui: &mut Ui, tag: &str, color: Color32, scale: Scale, v: f64, value: &str, p: Palette) {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 19.), egui::Sense::hover());
    response.on_hover_text(format!("{tag} · {value}"));
    let painter = ui.painter().with_clip_rect(r);
    let value_font = FontId::proportional(13.);
    let label_width = (r.width() * 0.24).clamp(80., 128.);
    let y = r.center().y;
    painter.text(
        pos2(r.left(), y),
        Align2::LEFT_CENTER,
        tag,
        FontId::proportional(11.5),
        p.muted,
    );
    let right = r.right() - label_width - 10.;
    let left = r.left() + 38.;
    if right > left + 24. {
        scale.paint(
            ui,
            Rect::from_min_max(pos2(left, y - 4.5), pos2(right, y + 4.5)),
            v,
            color,
        );
    }
    let label = Rect::from_min_max(
        pos2((r.right() - label_width).max(r.left() + 34.), r.top()),
        r.max,
    );
    if label.width() > 0. {
        ui.put(
            label,
            egui::Label::new(theme::text(value, value_font.size).color(p.ink))
                .halign(egui::Align::RIGHT)
                .truncate(),
        )
        .on_hover_text(value);
    }
}
