//! M2 原生界面视图（方法与流程、基线实现结构、今日与空间共享、研究推理链、推理画布与诊断矩阵）。

pub mod baselines;
pub mod comparisons;
pub(crate) mod comparison_windows;
pub(crate) mod cards;
pub(crate) mod tree_focus;
pub(crate) mod tree_names;
pub(crate) mod cross_analysis;
pub(crate) mod evaluation_tools;
pub(crate) mod error_image_io;
pub(crate) mod image_anomaly;
pub(crate) mod errors;
pub mod experiment_scope;
pub mod project_tree;
pub mod table;
pub(crate) mod tree_create;
pub(crate) mod version_relations;
pub(crate) mod version_detail;
mod metric_chart;
pub mod evolution;
pub mod observations;
pub mod run_context;
mod data_scope;
pub mod solutions;
pub mod graph_canvas;
pub(crate) mod source_code;
pub mod method_maps;
pub(crate) mod framework;
pub mod metro;
pub(crate) mod reasoning;
pub mod outputs;
pub mod research;
pub mod runs_compare;
pub mod submissions;
pub mod today;

use crate::theme::{self, Palette};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use rc_core::Id;

fn version_label(db: &rc_core::Db, id: &str) -> String {
    tree_names::version_title(db, id)
}

/// 跨视图直达跳转目标（点击地铁图站点、证据胶囊、映射节点或今日待办均可往返）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JumpTarget {
    MethodFramework { framework:Id, map:Id, query:String },
    MethodNode {
        map_id: Id,
        node_id: Id,
    },
    BaselineComponent {
        baseline_id: Id,
        version_id: Id,
        lineage_id: Option<Id>,
    },
    CapabilityDiagnostics(Id),
    Phenomenon(Id),
    Observation(Id),
    ErrorImage(Id),
    ExperimentErrors(Id),
    Comparison(Id),
    CompareWindows(Vec<Id>),
    CompareExperiments(Vec<Id>),
    VersionMap { version: Id, map: Id },
    ModelTree(Id),
    VersionDetails(Id),
    VersionExperiments(Id),
    VersionExperiment { version: Id, experiment: Id },
    VersionStep { version: Id, map: Id, node: Id },
    VersionErrors { version: Id, experiment: Id },
    LibraryCard(Id),
    EditTree(project_tree::Edit),
    NewComparison(Option<Id>),
    EditExperimentLinks(Id),
    ExperimentResults(Id),
    ExperimentMetric { experiment: Id, metric: String },
    Revision(Id),
    Prediction(Id),
    RunContext(Id),
    Hypothesis(Id),
    Question(Id),
    Solution(Id),
    Experiment(Id),
    RunEval {
        run_id: Id,
        eval_id: Option<Id>,
    },
    Verdict(Id),
    Claim(Id),
    DomainCard(Id),
    Paper(Id),
    Gap(Id),
}

pub fn badge(ui: &mut Ui, text: &str, fg: egui::Color32, bg: egui::Color32) {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.22)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(theme::META).color(fg).strong());
        });
}

pub fn warn_box(ui: &mut Ui, text: &str) {
    let p = Palette::from_ui(ui);
    Frame::new()
        .fill(p.warn_bg)
        .stroke(Stroke::new(1.0, p.warn.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(11, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("⚠").color(p.warn).strong());
                ui.label(theme::text(text, theme::BODY).color(p.ink));
            });
        });
}

pub fn id_pill(ui: &mut Ui, id: &str) -> egui::Response {
    let p = Palette::from_ui(ui);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(7.0, 3.0);
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = p.flow_bg;
        w.inactive.bg_stroke = Stroke::new(1.0, p.flow.gamma_multiply(0.32));
        w.hovered.weak_bg_fill = p.flow.gamma_multiply(0.18);
        w.hovered.bg_stroke = Stroke::new(1.0, p.flow);
        ui.add(
            egui::Button::new(
                RichText::new(id)
                    .monospace()
                    .size(theme::META)
                    .color(p.flow)
                    .strong(),
            )
            .corner_radius(CornerRadius::same(6))
            .min_size(egui::vec2(0.0, 22.0)),
        )
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use egui::{Context, Pos2, RawInput, Rect};
    use rc_core::{new_id, workspace, Kind, Store};

    #[test]
    fn all_m2_views_render_demo_cleanly_in_light_and_dark() {
        let root = std::env::temp_dir().join(new_id(Kind::Space));
        let (space, _) = Store::init_space(&root, "M2测试空间").unwrap();
        let (proj_store, mut proj_db) = workspace::create_demo(&space).unwrap();
        let (mut space_db, _) = space.load().unwrap();

        let mut today = today::TodayState::default();
        let mut inbox = today::InboxState::default();
        let mut space_domain = today::SpaceDomainState::default();
        let mut method_maps = method_maps::MethodMapsState::default();
        let mut baselines = baselines::BaselinesState::default();
        let mut research = research::ResearchState::default();
        let mut metro = metro::MetroState::default();
        let mut history = History::default();

        let ctx = Context::default();
        for dark in [false, true] {
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1360., 850.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let _ = today.show(ui, &space_db, Some(&proj_db));
                let _ = inbox
                    .show(
                        ui,
                        &mut |db, c| history.submit(&space, db, c),
                        &mut space_db,
                        None,
                    )
                    .unwrap();
                let _ = space_domain
                    .show(
                        ui,
                        &space,
                        &mut |db, c| history.submit(&space, db, c),
                        &mut space_db,
                        None,
                    )
                    .unwrap();
                let _ = method_maps
                    .show(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                // 验证多层级下钻（进入 mn_retrieve 子层 + 展开右栏源码面板）
                method_maps.current_parent = Some("mn_retrieve".into());
                method_maps.selected_node = Some("mn_ret_enc".into());
                method_maps.show_right = true;
                let _ = method_maps
                    .show(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                method_maps.current_parent = None;

                let _ = baselines
                    .show(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                // 验证基线三层下钻：子模块画布 + 全画布静态算子图与 Trace
                baselines.selected_baseline = Some("bl_dense".into());
                baselines.selected_version = Some("mv_a0".into());
                baselines.drill = baselines::DrillLevel::SubComponents("lin_a_ret".into());
                baselines.show_right = true;
                let _ = baselines
                    .show(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                baselines.drill = baselines::DrillLevel::ComputeGraph {
                    graph_id: "cg_a_ret".into(),
                    lineage_id: "lin_a_ret".into(),
                };
                let _ = baselines
                    .show(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                baselines.drill = baselines::DrillLevel::Root;
                let _ = research
                    .show_phenomena(
                        ui,
                        &proj_store,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                let _ = research
                    .show_research(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                let _ = research
                    .show_experiments(
                        ui,
                        &proj_store,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                let _ = research
                    .show_claims(
                        ui,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                    )
                    .unwrap();
                let _ = reasoning::Canvas::default().show(
                    ui, &mut proj_db, &space_db, &mut |db, c| history.submit(&proj_store, db, c)
                ).unwrap();
                let _ = metro.show_diagnostics(ui, &proj_db, &space_db);
                let _ = metro.show_coverage_matrix(ui, &proj_db, &space_db);
                let mut subs = submissions::SubmissionsState::default();
                let mut clipboard = crate::clipboard::Clipboard::default();
                let _ = subs.show(ui, &proj_store, &mut proj_db, &space_db, &mut clipboard).unwrap();
                let mut rc_cmp = runs_compare::RunsCompareState::default();
                let _ = rc_cmp.show(ui, &proj_store, &proj_db, proj_store.root());
                let mut outs = outputs::OutputsState::default();
                let _ = outs
                    .show(
                        ui,
                        &proj_store,
                        &mut |db, c| history.submit(&proj_store, db, c),
                        &mut proj_db,
                        &space_db,
                        &space,
                        &mut clipboard,
                    )
                    .unwrap();
                crate::math::show_math_preview(ui, r"\frac{1}{N}\sum_{i=1}^{N} x_i", 15.0, true);
                crate::math::show_rich_math_text(
                    ui,
                    r"行内 $\alpha + \sqrt{x^2}$ 与独立 $$\frac{1}{N}\sum_{i=1}^{N} x_i$$",
                    13.0,
                );
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
