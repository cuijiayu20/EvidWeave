//! Use identical renderers for a proposed snapshot and a saved function card.
use crate::theme::Palette;
use egui::{vec2, Ui};
use rc_core::{
    studio::{
        external::{ExternalResult, ResultBlock},
        Library,
    },
    Store,
};

pub(crate) fn show(
    ui: &mut Ui,
    store: &Store,
    g: &Library,
    res: &ExternalResult,
) -> Option<String> {
    let id = &res.card_id;
    let p = Palette::from_ui(ui);
    let mut jump = None;
    for (bi, blk) in res.blocks.iter().enumerate() {
        ui.add_space(8.);
        ui.push_id(("ext-blk", id, bi), |ui| match blk {
            ResultBlock::Text {
                heading,
                body,
                origin,
            } => {
                ui.horizontal_wrapped(|ui| {
                    if !heading.is_empty() {
                        ui.strong(heading);
                    }
                    ui.weak(format!("[{}]", origin.label()));
                });
                crate::math::show_rich_math_text(ui, body, 14.5);
            }
            ResultBlock::Table {
                title,
                headers,
                unit,
                rows,
                origin,
            } => {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(title);
                    ui.weak(format!("[{}]", origin.label()));
                    if !unit.is_empty() {
                        ui.weak(format!("单位：{unit}"));
                    }
                });
                egui::ScrollArea::horizontal()
                    .id_salt(("ext-tbl", id, bi))
                    .show(ui, |ui| {
                        egui::Grid::new(("ext-grid", id, bi))
                            .striped(true)
                            .spacing(vec2(14., 6.))
                            .show(ui, |ui| {
                                for h in headers {
                                    ui.strong(h);
                                }
                                let has_src = rows.iter().any(|r| r.source_id.is_some());
                                if has_src {
                                    ui.strong("来源");
                                }
                                ui.end_row();
                                for r in rows {
                                    for c in &r.cells {
                                        ui.label(c);
                                    }
                                    if has_src {
                                        if let Some(src) = &r.source_id {
                                            let lbl = g
                                                .find(src)
                                                .map(|c| c.title.as_str())
                                                .unwrap_or(src.as_str());
                                            if ui.link(lbl).clicked() {
                                                jump = Some(src.clone());
                                            }
                                        } else {
                                            ui.weak("—");
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
            ResultBlock::Curves {
                title,
                x_axis,
                y_axis,
                unit,
                series,
            } => {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(title);
                    ui.weak(format!("{y_axis} / {x_axis}"));
                });
                let plot_series: Vec<crate::views::runs_compare::PlotSeries> = series
                    .iter()
                    .map(|s| crate::views::runs_compare::PlotSeries {
                        name: s.name.clone(),
                        source_id: s.source_id.clone(),
                        tag: s
                            .smoothing
                            .as_ref()
                            .map(|sm| format!("{} · {sm}", s.origin.label()))
                            .or_else(|| Some(s.origin.label().to_owned())),
                        dashed: s.smoothing.is_some(),
                        points: s.points.clone(),
                    })
                    .collect();
                if let Some(src) = crate::views::runs_compare::draw_interactive_curves(
                    ui,
                    ("ext-curve", id, bi),
                    x_axis,
                    unit,
                    &plot_series,
                    true,
                    &p,
                ) {
                    jump = Some(src);
                }
            }
            ResultBlock::ImageCompare { title, pairs } => {
                ui.strong(title);
                if let Some(src) = crate::views::image_anomaly::show_synced_image_pairs(
                    ui,
                    store,
                    ("ext-img", id, bi),
                    pairs,
                    320.,
                ) {
                    jump = Some(src);
                }
            }
        });
    }
    if !res.evidence_refs.is_empty() {
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.weak("证据溯源：");
            for r in &res.evidence_refs {
                let lbl = g.find(r).map(|c| c.title.as_str()).unwrap_or(r.as_str());
                if ui.link(lbl).clicked() {
                    jump = Some(r.clone());
                }
            }
        });
    }
    jump
}
