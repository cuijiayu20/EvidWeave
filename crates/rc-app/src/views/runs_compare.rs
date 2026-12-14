//! 实验比较，原始运行，曲线与执行轨迹。
mod overview;
mod paired;
use super::comparisons::{metric_label, parameters, value_text};
use super::experiment_scope::{experiment_name, owners, version_name};
use super::metric_chart::Scale;

use super::{badge, id_pill, JumpTarget};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Frame, Rect, Stroke, Ui};
use rc_core::derive::{version_diff, version_solution_roles};
use rc_core::{Comparison, Db, EvalRecord, Id, Role, Run, Store, Trace};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default, Debug, Hash, PartialEq, Eq)]
enum Scope {
    #[default]
    All,
    Experiment(Id),
    Version(Id),
    Related {
        experiments: BTreeSet<Id>,
        run_ids: BTreeSet<Id>,
        comparison_ids: BTreeSet<Id>,
        evaluation_ids: Option<BTreeSet<Id>>,
    },
    Outside,
}

// Keep shared results as one section. A run reused by two experiments is
// not by itself sufficient to assign a comparison to either one.
type Sections<'a> = BTreeMap<Vec<Id>, Vec<&'a Comparison>>;

impl Scope {
    fn evaluation_filter(&self) -> Option<&BTreeSet<Id>> {
        match self {
            Self::Related { evaluation_ids, .. } => evaluation_ids.as_ref(),
            _ => None,
        }
    }

    fn evals<'a>(&'a self, run: &'a Run) -> impl Iterator<Item = &'a EvalRecord> {
        let allowed = self.evaluation_filter();
        run.evals
            .iter()
            .filter(move |ev| allowed.is_none_or(|ids| ids.contains(&ev.eval_id)))
    }

    fn label_filter(&self) -> Option<&BTreeSet<Id>> {
        match self {
            Self::Related { experiments, .. } if !experiments.is_empty() => Some(experiments),
            _ => None,
        }
    }

    fn selection<'a>(&self, db: &'a Db) -> (Sections<'a>, Vec<&'a Run>) {
        let mut sections = Sections::new();
        let mut outside_runs = BTreeSet::new();
        for cmp in db.comparisons.values() {
            if matches!(self, Self::Related { comparison_ids, .. } if !comparison_ids.contains(&cmp.id))
            {
                continue;
            }
            let mut ids = owners(db, cmp);
            if let Some(labels) = self.label_filter() {
                ids.retain(|id| labels.contains(id));
            }
            ids.sort();
            ids.dedup();
            match self {
                Self::Experiment(id) if !ids.contains(id) => continue,
                Self::Version(id)
                    if !cmp.eval_ids().any(|eval| {
                        db.find_eval(eval)
                            .is_some_and(|(run, _)| &run.version_id == id)
                    }) =>
                {
                    continue
                }
                Self::Outside if !ids.is_empty() => continue,
                Self::Outside => {
                    for eval in cmp.eval_ids() {
                        if let Some((r, _)) = db.find_eval(eval) {
                            outside_runs.insert(r.id.as_str());
                        }
                    }
                }
                _ => {}
            }
            sections.entry(ids).or_default().push(cmp);
        }
        let mut runs = db
            .runs
            .values()
            .filter(|r| match self {
                Self::All => true,
                Self::Experiment(id) => db.links.find(id, Role::Uses, &r.id).is_some(),
                Self::Version(id) => &r.version_id == id,
                Self::Related { run_ids, .. } => run_ids.contains(&r.id),
                Self::Outside => {
                    outside_runs.contains(r.id.as_str())
                        || !db
                            .links
                            .sources(&r.id, Role::Uses)
                            .any(|id| db.experiments.contains_key(id))
                }
            })
            .collect::<Vec<_>>();
        runs.sort_by_key(|r| r.started_at);
        (sections, runs)
    }
}

#[derive(Default)]
pub struct RunsCompareState {
    scope: Scope,
    // A tree destination is a boundary, independent from ordinary dropdown choices.
    locked: bool,
    only_run: Option<Id>,
    only_eval: Option<Id>,
    windows: overview::WindowPicker,
    selected_runs: BTreeSet<Id>,
    selected_graph_id: Option<Id>,
    snapshot_id: Option<Id>,
    curve_metric: String,
    trace_run_id: Option<Id>,
    trace_sample_key: Option<Id>,
    trace_target: Option<Id>,
    initialized: bool,
    panel: Option<Panel>,
}

impl RunsCompareState {
    /// Exact destinations from the navigation tree. Reusing a run never imports
    /// the other results of an experiment in which that run happens to appear.
    pub(crate) fn restrict_related(
        &mut self,
        experiments: &[Id],
        run_ids: &[Id],
        comparison_ids: &[Id],
        evaluation_ids: Option<&[Id]>,
    ) {
        let scope = Scope::Related {
            experiments: experiments.iter().cloned().collect(),
            run_ids: run_ids.iter().cloned().collect(),
            comparison_ids: comparison_ids.iter().cloned().collect(),
            evaluation_ids: evaluation_ids.map(|ids| ids.iter().cloned().collect()),
        };
        if self.locked && self.scope == scope {
            return;
        }
        *self = Self {
            scope,
            locked: true,
            ..Default::default()
        };
    }

    pub(crate) fn restrict_participation(&mut self, db:&Db, version:&str, experiment:&str) {
        let runs=rc_core::card_library::relations::runs(db,experiment,Some(version)).iter().map(|r|r.id.clone()).collect::<Vec<_>>();
        let comparisons=super::cards::metrics(db,experiment,Some(version)).iter()
            .map(|c|c.id.clone()).collect::<Vec<_>>();
        self.restrict_related(&[experiment.to_owned()],&runs,&comparisons,None);
    }

    pub(crate) fn restrict_version(&mut self, version: &str) {
        if self.locked && matches!(&self.scope, Scope::Version(id) if id == version) {
            return;
        }
        *self = Self {
            scope: Scope::Version(version.into()),
            locked: true,
            ..Default::default()
        };
    }

    pub(crate) fn restrict_to(
        &mut self,
        experiment: Option<&str>,
        run: Option<&str>,
        eval: Option<&str>,
    ) {
        if experiment.is_none() && run.is_none() && eval.is_none() {
            if self.locked {
                *self = Self::default();
            }
            return;
        }
        if self.locked
            && self.active_experiment() == experiment
            && self.only_run.as_deref() == run
            && self.only_eval.as_deref() == eval
        {
            return;
        }
        *self = Self {
            scope: experiment.map_or(Scope::All, |id| Scope::Experiment(id.into())),
            locked: true,
            only_run: run.map(str::to_owned),
            only_eval: eval.map(str::to_owned),
            panel: run.map(|_| Panel::Runs),
            ..Default::default()
        };
    }

    fn selection<'a>(&self, db: &'a Db) -> Result<(Sections<'a>, Vec<&'a Run>), &'static str> {
        if !self.locked || matches!(self.scope, Scope::Related { .. }) {
            return Ok(self.scope.selection(db));
        }
        if let Scope::Version(id) = &self.scope {
            if !db.versions.contains_key(id) {
                return Err("找不到这个版本，请返回项目总览。");
            }
            return Ok(self.scope.selection(db));
        }
        let experiment = self.active_experiment();
        if experiment.is_some_and(|id| !db.experiments.contains_key(id)) {
            return Err("找不到这项实验，请返回项目总览。");
        }
        if let Some(id) = &self.only_run {
            let run = db.runs.get(id).ok_or("找不到这次运行，请返回项目总览。")?;
            if experiment.is_some_and(|e| db.links.find(e, Role::Uses, id).is_none()) {
                return Err("这次运行已不属于该实验，请返回项目总览。");
            }
            return Ok((Sections::new(), vec![run]));
        }
        if self.only_eval.is_some() {
            return Err("找不到这条评测对应的运行。");
        }
        let id = experiment.ok_or("未指定要查看的实验。")?;
        // Merge shared and dedicated results under this experiment only.
        let (sections, runs) = self.scope.selection(db);
        let mut selected = Sections::new();
        if !sections.is_empty() {
            selected.insert(vec![id.into()], sections.into_values().flatten().collect());
        }
        Ok((selected, runs))
    }

    pub fn active_experiment(&self) -> Option<&str> {
        match &self.scope {
            Scope::Experiment(id) => Some(id),
            _ => None,
        }
    }

    pub fn focus_experiment(&mut self, id: &str) {
        *self = Self {
            scope: Scope::Experiment(id.to_owned()),
            ..Default::default()
        };
    }

    pub fn focus_run(&mut self, run_id: &str) {
        *self = Self {
            initialized: true,
            panel: Some(Panel::Runs),
            selected_runs: BTreeSet::from([run_id.to_owned()]),
            trace_run_id: Some(run_id.to_owned()),
            ..Default::default()
        };
    }

    fn choose_scope(&mut self, ui: &mut Ui, db: &Db, jump: &mut Option<JumpTarget>) {
        if self
            .active_experiment()
            .is_some_and(|id| !db.experiments.contains_key(id))
        {
            *self = Self::default();
        }
        let mut choice = self.scope.clone();
        let all = format!("全部实验（{} 项）", db.experiments.len());
        let other = "跨实验与未关联";
        let label = match &choice {
            Scope::All => all.clone(),
            Scope::Experiment(id) => experiment_name(db, id),
            Scope::Version(id) => version_name(db, id),
            Scope::Related { .. } => "关联记录".to_owned(),
            Scope::Outside => other.to_owned(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong("查看实验");
            let width = (ui.available_width() - 174.).clamp(152., 460.);
            egui::ComboBox::from_id_salt("compare_scope")
                .width(width)
                .selected_text(&label)
                .truncate()
                .show_ui(ui, |ui| {
                    ui.set_max_width(width.max(230.));
                    ui.selectable_value(&mut choice, Scope::All, all);
                    let mut experiments = db.experiments.values().collect::<Vec<_>>();
                    experiments.sort_by_key(|exp| exp.seq);
                    for exp in experiments {
                        ui.selectable_value(
                            &mut choice,
                            Scope::Experiment(exp.id.clone()),
                            experiment_name(db, &exp.id),
                        );
                    }
                    ui.separator();
                    ui.selectable_value(&mut choice, Scope::Outside, other);
                })
                .response
                .on_hover_text(label);
            if let Scope::Experiment(id) = &choice {
                if ui.link("打开实验 →").clicked() {
                    *jump = Some(JumpTarget::Experiment(id.clone()));
                }
            }
            if choice != Scope::All && ui.small_button("查看全部").clicked() {
                choice = Scope::All;
            }
        });
        if choice != self.scope {
            *self = Self {
                scope: choice,
                panel: self.panel,
                ..Default::default()
            };
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &Db,
        source_root: &std::path::Path,
    ) -> Option<JumpTarget> {
        self.show_results(ui, store, db, source_root, false)
    }

    pub(super) fn show_detached(
        &mut self, ui: &mut Ui, store: &Store, db: &Db, source_root: &std::path::Path,
    ) -> Option<JumpTarget> {
        self.show_results(ui, store, db, source_root, true)
    }

    fn show_results(
        &mut self, ui: &mut Ui, store: &Store, db: &Db, source_root: &std::path::Path, detached: bool,
    ) -> Option<JumpTarget> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        if !self.locked {
            self.choose_scope(ui, db, &mut jump);
        }
        if !detached && self.only_run.is_none() {
            if let Some(id) = self.active_experiment().map(str::to_owned) {
                if self.locked {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text(experiment_name(db, &id),17.).strong());
                        if ui.small_button("实验详情").clicked() {
                            jump = Some(JumpTarget::Experiment(id.clone()));
                        }
                        if let Some(target) = super::experiment_scope::compare_button(ui, db, Some(&id)) {
                            jump = Some(target);
                        }
                    });
                }
            }
        }
        let (sections, runs) = match self.selection(db) {
            Ok(records) => records,
            Err(message) => {
                ui.weak(message);
                return None;
            }
        };
        let related = matches!(self.scope, Scope::Related { .. });
        if related && sections.is_empty() && runs.is_empty() {
            ui.weak("当前记录还没有关联的运行或比较。");
            return None;
        }
        if self.locked {
            if let Scope::Version(id) = &self.scope {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(version_name(db, id));
                    ui.weak(format!(
                        "{} 次运行 · {} 组比较",
                        runs.len(),
                        sections.values().map(Vec::len).sum::<usize>()
                    ));
                });
                if runs.is_empty() {
                    ui.weak("这个版本尚未记录运行或评测。");
                    return None;
                }
            }
            if detached || self.only_run.is_some() {
                if let Some(id) = self.active_experiment() {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(experiment_name(db, id));
                        if ui.small_button("实验与判定").clicked() {
                            jump = Some(JumpTarget::Experiment(id.into()));
                        }
                    });
                }
            }
            if self.only_run.is_some() {
                let run = runs[0];
                ui.horizontal_wrapped(|ui| {
                    ui.strong(super::experiment_scope::run_label(db, run));
                    if run.started_at > 0 {
                        ui.weak(rc_core::format_timestamp_ms(run.started_at));
                    }
                    ui.weak(format!("随机{}", super::experiment_scope::seed_label(run)))
                        .on_hover_text(&run.id);
                });
                if let Some(eval_id) = &self.only_eval {
                    if let Some(ev) = run.evals.iter().find(|ev| &ev.eval_id == eval_id) {
                        single_eval(ui, db, ev);
                    } else {
                        ui.weak("这次运行中找不到指定的评测，请返回项目总览。");
                    }
                    return jump;
                }
            }
        }
        let visible: BTreeSet<&str> = runs.iter().map(|r| r.id.as_str()).collect();
        self.selected_runs
            .retain(|id| visible.contains(id.as_str()));
        if self
            .trace_run_id
            .as_ref()
            .is_some_and(|id| !visible.contains(id.as_str()))
        {
            self.trace_run_id = None;
            self.trace_sample_key = None;
            self.trace_target = None;
            self.selected_graph_id = None;
        }

        if !self.initialized && !runs.is_empty() {
            let initial = if related || self.active_experiment().is_some() { runs.len() } else { 3 };
            for r in runs.iter().take(initial) {
                self.selected_runs.insert(r.id.clone());
            }
            self.initialized = true;
        }
        ui.add_space(4.);
        let default = if sections.is_empty() && !runs.is_empty() {
            Panel::Runs
        } else {
            Panel::Results
        };
        let mut panel = self.panel.unwrap_or(default);
        self.windows.compact=self.locked && self.active_experiment().is_some() && self.only_run.is_none();
        ui.horizontal_wrapped(|ui| {
            for (id, name) in [
                (Panel::Results, "结果概览"),
                (Panel::Runs, "按运行查看"),
                (Panel::Curves, "训练曲线"),
                (Panel::Trace, "计算图与轨迹"),
            ] {
                if self.only_run.is_some() && id == Panel::Results {
                    continue;
                }
                if ui.selectable_value(&mut panel, id, name).clicked() {
                    self.panel = Some(id);
                }
            }
            if (!self.locked || (self.active_experiment().is_some() && self.only_run.is_none()))
                && !runs.is_empty()
                && ui.button("＋ 记录比较").on_hover_text("选定两组评测，保存这次比较和依据").clicked()
            {
                jump = Some(JumpTarget::NewComparison(
                    self.active_experiment().map(str::to_owned),
                ));
            }
            if panel == Panel::Results {
                self.windows.toolbar(ui, &sections, &mut jump);
            }
        });
        ui.add_space(6.);
        ui.separator();
        ui.add_space(5.);
        egui::ScrollArea::vertical()
            .id_salt((
                "compare_content",
                panel,
                &self.scope,
                self.locked,
                &self.only_run,
            ))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if runs.is_empty()
                    && self.scope != Scope::All
                    && (sections.is_empty() || panel != Panel::Results)
                {
                    if related {
                        ui.weak("当前记录没有直接关联的运行。可在「结果概览」查看比较。");
                    } else if let Some(id) = self.active_experiment() {
                        ui.strong(experiment_name(db, id));
                        ui.label("本实验尚未关联实际运行。计划中的版本还没有可比较的测量值。");
                        if ui.button("关联运行").clicked() {
                            jump = Some(JumpTarget::EditExperimentLinks(id.to_owned()));
                        }
                    } else {
                        ui.weak("没有跨实验比较或未关联的运行。");
                    }
                    return;
                }
                match panel {
                    Panel::Results => {
                        let single_experiment = self.locked && self.active_experiment().is_some();
                        if single_experiment {
                            if let Some(e)=self.active_experiment().and_then(|id|db.experiments.get(id)) {
                                if let Some(b)=e.result.iter().find(|b|!b.text.trim().is_empty()) {
                                    ui.horizontal_top(|ui|{
                                        ui.weak("实验记录");
                                        ui.add(egui::Label::new(theme::text(&b.text,14.)).wrap());
                                    });
                                }
                                if let Some(b)=e.design.iter().find(|b|!b.text.trim().is_empty()){
                                    ui.horizontal_top(|ui|{
                                        ui.weak("实验设计");
                                        ui.add(egui::Label::new(theme::text(&b.text,13.).color(palette.muted)).wrap());
                                    });
                                }
                                ui.add_space(6.);
                            }
                        }
                        overview::show(
                            ui,
                            db,
                            store.root(),
                            &sections,
                            single_experiment,
                            self.scope.label_filter(),
                            &mut self.windows,
                            &mut jump,
                        );
                    }
                    Panel::Runs | Panel::Curves => {
                        if runs.is_empty() {
                            ui.label("项目中还没有运行。可在「做实验与判定」记录或导入实验运行。");
                            return;
                        }
                        if self.only_run.is_none() {
                            let title = if self.selected_runs.is_empty() {
                                "选择要查看的运行".to_owned()
                            } else {
                                format!(
                                    "选择运行（已选 {} / {}）",
                                    self.selected_runs.len(),
                                    runs.len()
                                )
                            };
                            egui::CollapsingHeader::new(title)
                                .id_salt(("run_selection", &self.scope))
                                .default_open(runs.len() <= 4 || self.selected_runs.is_empty())
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.small_button("全选").clicked() {
                                            self.selected_runs
                                                .extend(runs.iter().map(|r| r.id.clone()));
                                        }
                                        if ui.small_button("清空选择").clicked() {
                                            self.selected_runs.clear();
                                        }
                                        for r in &runs {
                                            let mut on = self.selected_runs.contains(&r.id);
                                            if ui
                                                .checkbox(&mut on, run_name(db, r, &runs))
                                                .on_hover_text(format!(
                                                    "{} · {}",
                                                    r.id,
                                                    rc_core::format_timestamp_ms(r.started_at)
                                                ))
                                                .changed()
                                            {
                                                if on {
                                                    self.selected_runs.insert(r.id.clone());
                                                } else {
                                                    self.selected_runs.remove(&r.id);
                                                }
                                            }
                                        }
                                    });
                                });
                            ui.add_space(6.);
                        }
                        let chosen = runs
                            .iter()
                            .copied()
                            .filter(|r| self.selected_runs.contains(&r.id))
                            .collect::<Vec<_>>();
                        if chosen.is_empty() {
                            ui.weak("选择至少一次运行即可查看记录。");
                            return;
                        }
                        if panel == Panel::Runs {
                            raw_results(
                                ui,
                                db,
                                &chosen,
                                !self.locked || related,
                                &self.scope,
                                &mut jump,
                            );
                        } else {
                            let mut curves: BTreeMap<String, Vec<PlotSeries>> = BTreeMap::new();
                            let mut missing_curve_runs = Vec::new();
                            for r in &chosen {
                                if let Some(reference) = &r.curves_ref {
                                    let name = run_name(db, r, &chosen);
                                    match std::fs::read_to_string(store.root().join(reference))
                                        .map_err(|e| e.to_string())
                                        .and_then(|raw| parse_curves(&raw))
                                    {
                                        Ok(metrics) => {
                                            for (metric, points) in metrics {
                                                curves
                                                    .entry(metric)
                                                    .or_default()
                                                    .push(PlotSeries {
                                                        name: name.clone(),
                                                        source_id: Some(r.id.clone()),
                                                        tag: None,
                                                        dashed: false,
                                                        points,
                                                    });
                                            }
                                        }
                                        Err(e) => {
                                            ui.weak(format!("{name} 曲线读取失败，{e}"));
                                        }
                                    }
                                } else {
                                    missing_curve_runs.push(run_name(db, r, &chosen));
                                }
                            }
                            if curves.is_empty() {
                                ui.weak(
                                    "所选运行没有训练曲线。单次评测数值可在「按运行查看」中找到。",
                                );
                                return;
                            }
                            if !missing_curve_runs.is_empty() {
                                ui.weak(format!(
                                    "以下运行未提供曲线数据：{}",
                                    missing_curve_runs.join("、")
                                ));
                            }
                            if !curves.contains_key(&self.curve_metric) {
                                self.curve_metric = curves.keys().next().unwrap().clone();
                            }
                            egui::ComboBox::from_id_salt("compare_curve_metric")
                                .selected_text(&self.curve_metric)
                                .show_ui(ui, |ui| {
                                    for name in curves.keys() {
                                        ui.selectable_value(
                                            &mut self.curve_metric,
                                            name.clone(),
                                            name,
                                        );
                                    }
                                });
                            ui.add_space(8.);
                            let (metric_name, x_axis) = self
                                .curve_metric
                                .split_once(" · ")
                                .unwrap_or((self.curve_metric.as_str(), "步数"));
                            let unit = raw_unit(metric_name);
                            if let Some(src_run) = draw_interactive_curves(
                                ui,
                                ("runs_compare_curve", &self.curve_metric),
                                x_axis,
                                unit,
                                &curves[&self.curve_metric],
                                true,
                                &palette,
                            ) {
                                jump = Some(JumpTarget::RunEval {
                                    run_id: src_run,
                                    eval_id: None,
                                });
                            }
                        }
                    }
                    Panel::Trace => {
                        let right = ui;

                        right.label(
                            theme::text("计算图与执行轨迹 · 按运行、样本或目标查看", theme::TITLE)
                                .strong(),
                        );
                        right.add_space(4.0);

                        if self.trace_run_id.is_none() {
                            self.trace_run_id = db
                                .traces
                                .values()
                                .find(|t| visible.contains(t.run_id.as_str()))
                                .map(|t| t.run_id.clone())
                                .or_else(|| runs.first().map(|r| r.id.clone()));
                        }
                        if !runs.is_empty() && self.only_run.is_none() {
                            egui::ComboBox::from_id_salt("rc_trace_run")
                                .selected_text(
                                    self.trace_run_id
                                        .as_ref()
                                        .and_then(|id| db.runs.get(id))
                                        .map(|r| run_name(db, r, &runs))
                                        .unwrap_or_default(),
                                )
                                .show_ui(right, |ui| {
                                    for r in &runs {
                                        let snap = db.snapshot_of_version(&r.version_id);
                                        let tag = match snap {
                                            None => "无结构快照",
                                            Some(s)
                                                if db.traces.values().any(|t| {
                                                    t.run_id == r.id
                                                        && s.graphs
                                                            .iter()
                                                            .any(|g| g.id == t.graph_id)
                                                }) =>
                                            {
                                                "有执行轨迹"
                                            }
                                            Some(_) => "仅静态图",
                                        };
                                        if ui
                                            .selectable_value(
                                                &mut self.trace_run_id,
                                                Some(r.id.clone()),
                                                format!("{} · {tag}", run_name(db, r, &runs)),
                                            )
                                            .changed()
                                        {
                                            self.trace_sample_key = None;
                                            self.trace_target = None;
                                        }
                                    }
                                });
                        }
                        if !self.locked || related {
                            if let Some(id) = &self.trace_run_id {
                                run_experiments(
                                    right,
                                    db,
                                    id,
                                    self.scope.label_filter(),
                                    &mut jump,
                                );
                            }
                        }
                        let snapshot = if let Some(run) =
                            self.trace_run_id.as_ref().and_then(|id| db.runs.get(id))
                        {
                            db.snapshot_of_version(&run.version_id)
                        } else {
                            let nonempty: Vec<_> = db
                                .snapshots
                                .values()
                                .filter(|s| !s.graphs.is_empty())
                                .collect();
                            if !nonempty
                                .iter()
                                .any(|s| Some(&s.id) == self.snapshot_id.as_ref())
                            {
                                self.snapshot_id = nonempty.first().map(|s| s.id.clone());
                            }
                            egui::ComboBox::from_id_salt("rc_static_snapshot")
                                .selected_text(self.snapshot_id.as_deref().unwrap_or("选择快照"))
                                .show_ui(right, |ui| {
                                    for s in nonempty {
                                        ui.selectable_value(
                                            &mut self.snapshot_id,
                                            Some(s.id.clone()),
                                            &s.id,
                                        );
                                    }
                                });
                            self.snapshot_id
                                .as_ref()
                                .and_then(|id| db.snapshots.get(id))
                        };
                        let Some(snapshot) = snapshot else {
                            right.weak("没有可供显示的版本结构快照。");
                            return;
                        };
                        let graphs = &snapshot.graphs;
                        if !graphs
                            .iter()
                            .any(|g| Some(&g.id) == self.selected_graph_id.as_ref())
                        {
                            self.selected_graph_id = graphs.first().map(|g| g.id.clone());
                        }
                        if graphs.is_empty() {
                            right.weak("该版本的快照未记录静态计算图。");
                            return;
                        }
                        let graph_label = |lin: &str| {
                            snapshot
                                .components
                                .iter()
                                .find(|c| c.lineage_id == lin)
                                .map(|c| format!("{} · 计算图", c.title))
                                .unwrap_or_else(|| "计算图".to_string())
                        };
                        egui::ComboBox::from_id_salt("rc_graph_sel")
                            .selected_text(
                                graphs
                                    .iter()
                                    .find(|g| Some(&g.id) == self.selected_graph_id.as_ref())
                                    .map(|g| graph_label(&g.lineage_id))
                                    .unwrap_or_default(),
                            )
                            .show_ui(right, |ui| {
                                for g in graphs {
                                    ui.selectable_value(
                                        &mut self.selected_graph_id,
                                        Some(g.id.clone()),
                                        graph_label(&g.lineage_id),
                                    );
                                }
                            });
                        let Some(graph) = graphs
                            .iter()
                            .find(|g| Some(&g.id) == self.selected_graph_id.as_ref())
                        else {
                            return;
                        };
                        let gid = &graph.id;
                        let bl_id = &snapshot.baseline_id;
                        // 按选中 Run 筛选可用样本与目标
                        let matching_traces: Vec<&Trace> = db
                            .traces
                            .values()
                            .filter(|t| {
                                &t.graph_id == gid
                                    && self.trace_run_id.as_deref() == Some(t.run_id.as_str())
                            })
                            .collect();

                        let sample_keys: Vec<String> = matching_traces
                            .iter()
                            .map(|t| t.sample_key.clone())
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect();
                        if self
                            .trace_sample_key
                            .as_ref()
                            .is_none_or(|k| !sample_keys.contains(k))
                        {
                            self.trace_sample_key = sample_keys.first().cloned();
                        }

                        let targets: Vec<String> = matching_traces
                            .iter()
                            .filter(|t| {
                                self.trace_sample_key.as_deref() == Some(t.sample_key.as_str())
                            })
                            .map(|t| t.target.clone())
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect();
                        if self
                            .trace_target
                            .as_ref()
                            .is_none_or(|k| !targets.contains(k))
                        {
                            self.trace_target = targets.first().cloned();
                        }

                        if !sample_keys.is_empty() {
                            right.horizontal_wrapped(|ui| {
                                egui::ComboBox::from_id_salt("rc_trace_sample")
                                    .selected_text(format!(
                                        "样本：{}",
                                        self.trace_sample_key.as_deref().unwrap_or("—")
                                    ))
                                    .show_ui(ui, |ui| {
                                        for sk in &sample_keys {
                                            if ui
                                                .selectable_value(
                                                    &mut self.trace_sample_key,
                                                    Some(sk.clone()),
                                                    sk,
                                                )
                                                .changed()
                                            {
                                                self.trace_target = None;
                                            }
                                        }
                                    });
                                egui::ComboBox::from_id_salt("rc_trace_target")
                                    .selected_text(format!(
                                        "目标：{}",
                                        self.trace_target.as_deref().unwrap_or("—")
                                    ))
                                    .show_ui(ui, |ui| {
                                        for tg in &targets {
                                            ui.selectable_value(
                                                &mut self.trace_target,
                                                Some(tg.clone()),
                                                tg,
                                            );
                                        }
                                    });
                            });
                        }

                        let active_trace: Option<&Trace> =
                            matching_traces.iter().copied().find(|t| {
                                self.trace_sample_key.as_deref() == Some(t.sample_key.as_str())
                                    && self.trace_target.as_deref() == Some(t.target.as_str())
                            });

                        right.add_space(6.0);
                        if let Some(tr) = active_trace {
                            Frame::new()
                                .fill(palette.flow_bg)
                                .stroke(Stroke::new(1.0, palette.flow))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(8)
                                .show(right, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        badge(ui, &tr.id, palette.flow, palette.panel);
                                        ui.strong(format!("{} · {}", tr.sample_key, tr.target));
                                    });
                                    ui.small(&tr.summary);
                                });
                        } else {
                            Frame::new()
                                .fill(palette.panel)
                                .stroke(Stroke::new(1.0, palette.line))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(8)
                                .show(right, |ui| {
                                    ui.weak("这次运行还没有执行轨迹，仅展示静态计算图结构。");
                                });
                        }

                        right.add_space(6.0);

                        // 绘制静态计算图（节点叠加动态 Trace 张量/梯度统计）
                        egui::ScrollArea::horizontal().id_salt("trace_graph").show(
                            right,
                            |right| {
                                let canvas_w = right
                                    .available_width()
                                    .max(40. + graph.nodes.len() as f32 * 158.);

                                let canvas_h = 165.0;
                                let (rect, _) = right.allocate_exact_size(
                                    vec2(canvas_w, canvas_h),
                                    egui::Sense::hover(),
                                );
                                let painter = right.painter().with_clip_rect(rect);
                                painter.rect_filled(rect, CornerRadius::same(10), palette.bg);
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(10),
                                    Stroke::new(1.0, palette.line),
                                    egui::StrokeKind::Inside,
                                );

                                let node_count = graph.nodes.len().max(1);
                                let node_w = ((canvas_w - 40.0) / node_count as f32 - 22.0)
                                    .clamp(130.0, 210.0);
                                let node_h = 74.0;
                                let mut node_rects: BTreeMap<String, Rect> = BTreeMap::new();
                                for (idx, n) in graph.nodes.iter().enumerate() {
                                    let x = rect.left() + 20.0 + idx as f32 * (node_w + 22.0);
                                    let y = rect.center().y - node_h * 0.5;
                                    node_rects.insert(
                                        n.id.clone(),
                                        Rect::from_min_size(pos2(x, y), vec2(node_w, node_h)),
                                    );
                                }

                                for (from, to) in &graph.edges {
                                    if let (Some(a), Some(b)) =
                                        (node_rects.get(from), node_rects.get(to))
                                    {
                                        painter.line_segment(
                                            [a.right_center(), b.left_center()],
                                            Stroke::new(1.8, palette.flow),
                                        );
                                        let tip = b.left_center();
                                        painter.circle_filled(tip, 3.0, palette.flow);
                                    }
                                }

                                for n in &graph.nodes {
                                    let Some(&nr) = node_rects.get(&n.id) else {
                                        continue;
                                    };
                                    let stat = active_trace.and_then(|tr| tr.node_stats.get(&n.id));
                                    let high_grad = stat
                                        .and_then(|v| v.get("grad_norm"))
                                        .and_then(|x| x.as_f64())
                                        .is_some_and(|g| g >= 1.0);
                                    let stroke_col = if high_grad {
                                        palette.warn
                                    } else if stat.is_some() {
                                        palette.flow
                                    } else {
                                        palette.line
                                    };
                                    painter.rect(
                                        nr,
                                        CornerRadius::same(8),
                                        if high_grad {
                                            palette.warn_bg
                                        } else {
                                            palette.panel
                                        },
                                        Stroke::new(
                                            if stat.is_some() { 1.5 } else { 1.0 },
                                            stroke_col,
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    let pclip = painter.with_clip_rect(nr.shrink(6.0));
                                    pclip.text(
                                        nr.min + vec2(8.0, 8.0),
                                        Align2::LEFT_TOP,
                                        &n.op,
                                        FontId::proportional(theme::BODY),
                                        palette.ink,
                                    );
                                    let status = match stat {
                                        Some(value) => value
                                            .get("grad_norm")
                                            .and_then(|x| x.as_f64())
                                            .map(|value| format!("梯度范数 {value:.3}"))
                                            .unwrap_or_else(|| "已记录轨迹".to_owned()),
                                        None => "静态算子".to_owned(),
                                    };
                                    pclip.text(
                                        nr.min + vec2(8., 38.),
                                        Align2::LEFT_TOP,
                                        status,
                                        FontId::proportional(theme::SMALL),
                                        if high_grad {
                                            palette.warn
                                        } else {
                                            palette.muted
                                        },
                                    );
                                }
                            },
                        );
                        right.collapsing("算子详情与源码", |ui| {
                            for node in &graph.nodes {
                                ui.push_id(&node.id, |ui| {
                                    ui.strong(&node.op);
                                    if let Some(cr) = &node.code_ref {
                                        super::source_code::show(ui, Some(source_root), cr);
                                    }
                                    if let Some(stat) =
                                        active_trace.and_then(|t| t.node_stats.get(&node.id))
                                    {
                                        parameters(ui, "执行数据", stat);
                                    }
                                    ui.separator();
                                });
                            }
                        });
                        // 从组件或样本返回研究线索
                        right.add_space(8.0);
                        right.horizontal_wrapped(|ui| {
                            ui.strong("返回研究线索：");
                            if let Some(ver_id) = self
                                .trace_run_id
                                .as_deref()
                                .and_then(|rid| db.runs.get(rid))
                                .map(|r| r.version_id.clone())
                            {
                                if id_pill(ui, &graph_label(&graph.lineage_id)).clicked() {
                                    jump = Some(JumpTarget::BaselineComponent {
                                        baseline_id: bl_id.clone(),
                                        version_id: ver_id,
                                        lineage_id: Some(graph.lineage_id.clone()),
                                    });
                                }
                            }
                            // 查找同样本关联的异常和现象
                            if let Some(sk) = &self.trace_sample_key {
                                for anom in db.anomalies.values().filter(|a| {
                                    &a.sample_key == sk
                                        && self.trace_run_id.as_deref() == Some(a.run_id.as_str())
                                }) {
                                    for phen_id in
                                        db.links.targets(&anom.id, rc_core::Role::Exhibits)
                                    {
                                        if let Some(p) = db.phenomena.get(phen_id) {
                                            if id_pill(ui, &format!("现象 · {}", p.title)).clicked()
                                            {
                                                jump = Some(JumpTarget::Phenomenon(p.id.clone()));
                                            }
                                        }
                                    }
                                }
                            }
                            // 查找怀疑该组件的假设
                            for hid in db.links.sources(&graph.lineage_id, rc_core::Role::Concerns)
                            {
                                if self.locked {
                                    let relevant =
                                        |eid: &str| db.links.find(eid, Role::Tests, hid).is_some();
                                    let visible = if related {
                                        self.trace_run_id.as_ref().is_some_and(|rid| {
                                            db.links.sources(rid, Role::Uses).any(|eid| {
                                                self.scope
                                                    .label_filter()
                                                    .is_none_or(|ids| ids.contains(eid))
                                                    && relevant(eid)
                                            })
                                        })
                                    } else {
                                        self.active_experiment().is_some_and(relevant)
                                    };
                                    if !visible {
                                        continue;
                                    }
                                }
                                if let Some(h) = db.hypotheses.get(hid) {
                                    if id_pill(ui, &format!("假设 {}", h.seq)).clicked() {
                                        jump = Some(JumpTarget::Hypothesis(h.id.clone()));
                                    }
                                }
                            }
                        });
                    }
                }
            });

        jump
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Panel {
    Results,
    Runs,
    Curves,
    Trace,
}

fn run_name(db: &Db, run: &Run, all: &[&Run]) -> String {
    let mut name = super::experiment_scope::run_label(db, run);
    let title = super::experiment_scope::record_title(run);
    if all.iter().any(|r| r.id != run.id && r.version_id == run.version_id
        && super::experiment_scope::record_title(r) == title)
    {
        let num = db.runs.keys().position(|id| id == &run.id).unwrap_or(0) + 1;
        name.push_str(&format!(" · 运行 {num}"));
    }
    name
}

fn run_experiments(
    ui: &mut Ui,
    db: &Db,
    run: &str,
    labels: Option<&BTreeSet<Id>>,
    jump: &mut Option<JumpTarget>,
) {
    let mut ids = db
        .links
        .sources(run, Role::Uses)
        .filter(|id| db.experiments.contains_key(*id) && labels.is_none_or(|ids| ids.contains(*id)))
        .peekable();
    if ids.peek().is_none() && labels.is_none() {
        ui.weak("未关联实验");
    }
    for id in ids {
        if ui
            .link(theme::text(experiment_name(db, id), theme::SMALL))
            .clicked()
        {
            *jump = Some(JumpTarget::Experiment(id.clone()));
        }
    }
}

fn raw_unit(metric: &str) -> &'static str {
    if metric.ends_with("_pct") {
        "percent"
    } else {
        ""
    }
}

fn single_eval(ui: &mut Ui, db: &Db, ev: &EvalRecord) {
    let palette = Palette::from_ui(ui);
    let slice = db
        .slices
        .get(&ev.slice_id)
        .filter(|s| s.version == ev.slice_version)
        .map_or(ev.slice_id.as_str(), |s| s.name.as_str());
    let dataset = db
        .datasets
        .get(&ev.dataset_id)
        .map_or(ev.dataset_id.as_str(), |d| d.name.as_str());
    ui.add_space(8.);
    Frame::new()
        .fill(palette.panel)
        .stroke(Stroke::new(1., palette.line))
        .corner_radius(10)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                theme::text(super::comparisons::eval_text(ev), theme::HEADING)
                    .strong()
                    .color(palette.flow),
            );
            ui.add_space(8.);
            ui.strong(format!("{slice} · {} 个样本", ev.sample_count));
            ui.label(format!(
                "{dataset} {} · 切片版本 {}",
                ev.dataset_version, ev.slice_version
            ));
            if !ev.protocol.is_empty() {
                ui.label(format!("评测口径　{}", ev.protocol));
            }
            if !ev.eval_script_version.is_empty() {
                ui.label(format!("评测脚本　{}", ev.eval_script_version));
            }
            ui.collapsing("原始记录", |ui| {
                ui.label(&ev.eval_id);
                ui.label(format!("{} = {}", ev.metric, ev.value));
            });
        });
}

fn raw_results(
    ui: &mut Ui,
    db: &Db,
    runs: &[&Run],
    show_experiments: bool,
    scope: &Scope,
    jump: &mut Option<JumpTarget>,
) {
    let palette = Palette::from_ui(ui);
    let labels = scope.label_filter();
    // Run-level summaries cannot be attributed to individual cited evaluations.
    let restricted = scope.evaluation_filter().is_some();
    let summary: BTreeSet<_> = runs
        .iter()
        .filter(|_| !restricted)
        .flat_map(|r| r.metrics.keys())
        .collect();
    let keys: BTreeSet<_> = runs
        .iter()
        .flat_map(|r| scope.evals(r).map(eval_scope))
        .collect();
    ui.strong("运行指标与切片评测");
    if restricted {
        ui.weak("仅显示当前记录引用的评测，运行汇总不计入。");
    } else {
        ui.weak("条形按行显示数值，空缺用「—」标记。汇总值未核对样本范围，确认后可新建比较。");
    }
    ui.add_space(5.);
    if keys.is_empty() && summary.is_empty() {
        ui.weak(if restricted {
            "所选运行没有与当前记录关联的评测。"
        } else {
            "这些运行尚未记录指标。"
        });
    } else {
        Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(1.,palette.line))
            .corner_radius(10)
            .inner_margin(12)
            .show(ui,|ui|{
                ui.set_min_width(ui.available_width());
                egui::ScrollArea::horizontal().id_salt("raw_table").show(ui,|ui|{
                    egui::Grid::new("raw_records")
                        .striped(true)
                        .min_col_width(128.)
                        .max_col_width(255.)
                        .spacing(vec2(19.,10.))
                        .show(ui,|ui|{
                            ui.strong("评测范围");
                            for r in runs {
                                ui.vertical(|ui|{
                                    ui.strong(run_name(db,r,runs)).on_hover_text(&r.id);
                                    if show_experiments {
                                        run_experiments(ui,db,&r.id,labels,jump);
                                    }
                                });
                            }
                            ui.end_row();
                            for key in summary{
                                ui.label(format!("{} · 汇总",metric_label(key)));
                                let unit=raw_unit(key);
                                let scale=Scale::new(unit,runs.iter().filter_map(|r|r.metrics.get(key).copied()));
                                for r in runs{
                                    if let Some(v)=r.metrics.get(key){
                                        ui.vertical(|ui|{
                                            ui.label(value_text(*v,unit)).on_hover_text(v.to_string());
                                            if runs.len()>1 {scale.mini(ui,*v);}
                                        });
                                    }else{ui.weak("—");}
                                }
                                ui.end_row();
                            }
                            for key in keys{
                                let (metric,dataset,dv,slice,sv,protocol,count,script)=key;
                                let slice_name=db.slices.get(slice).filter(|s|s.version==sv).map(|s|s.name.as_str()).unwrap_or(slice);
                                let dataset_name=db.datasets.get(dataset).map(|d|d.name.as_str()).unwrap_or(dataset);
                                ui.vertical(|ui|{
                                    ui.label(metric_label(metric));
                                    ui.small(format!("{slice_name} · {count} 个样本")).on_hover_text(format!("{dataset_name} · {dv} · 切片版本 {sv}\n{protocol}\n评测脚本 {script}"));
                                });
                                let unit=raw_unit(metric);
                                let scale=Scale::new(unit,runs.iter().flat_map(|r|scope.evals(r)).filter(|e|eval_scope(e)==key).map(|e|e.value));
                                for r in runs{
                                    ui.vertical(|ui|{
                                        let mut found=false;
                                        for ev in scope.evals(r).filter(|e|eval_scope(e)==key){
                                            found=true;
                                            let val=value_text(ev.value,unit);
                                            if ui.link(val).on_hover_text(format!("原值 {} · {} · 查看评测",ev.value,ev.eval_id)).clicked(){
                                                *jump=Some(JumpTarget::RunEval{run_id:r.id.clone(),eval_id:Some(ev.eval_id.clone())});
                                            }
                                            if runs.len()>1 {scale.mini(ui,ev.value);}
                                        }
                                        if !found{ui.weak("—");}
                                    });
                                }
                                ui.end_row();
                            }
                        });
                });
            });
    }
    ui.add_space(10.);
    ui.collapsing("版本与运行属性", |ui| {
        for r in runs {
            ui.push_id(&r.id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(run_name(db, r, runs));
                    ui.label(rc_core::format_timestamp_ms(r.started_at));
                    if let Some(v) = db.versions.get(&r.version_id) {
                        if let Some(bid) = &v.baseline_id {
                            if ui.link("查看基线结构 →").clicked() {
                                *jump = Some(JumpTarget::BaselineComponent {
                                    baseline_id: bid.clone(),
                                    version_id: v.id.clone(),
                                    lineage_id: None,
                                });
                            }
                        }
                    }
                });
                ui.small(format!(
                    "随机{} · {} · {}",
                    super::experiment_scope::seed_label(r),
                    r.id,
                    version_solution_roles(db, &r.version_id)
                ));
                if let Some(v) = db.versions.get(&r.version_id) {
                    ui.label(super::version_label(db, &v.id));
                    if !v.commit.is_empty() {
                        ui.small(format!("代码提交 {}", v.commit));
                    }
                    parameters(ui, "版本参数", &v.params);
                }
                parameters(ui, "运行参数", &r.params);
                if scope.evals(r).next().is_some() {
                    ui.collapsing("原始评测与计分口径", |ui| {
                        for ev in scope.evals(r) {
                            ui.label(format!(
                                "{} · {} · {} · 切片版本 {} · {}",
                                ev.eval_id, ev.metric, ev.value, ev.slice_version, ev.protocol
                            ));
                            ui.small(format!(
                                "数据 {} · {} · 脚本 {}",
                                ev.dataset_id, ev.dataset_version, ev.eval_script_version
                            ));
                        }
                    });
                }
                ui.separator();
            });
        }
    });
    if runs.len() >= 2 {
        ui.collapsing("参数与结构差异", |ui| {
            for other in &runs[1..] {
                let Some(d) = version_diff(db, &other.version_id, Some(&runs[0].version_id)) else {
                    continue;
                };
                ui.strong(format!(
                    "{} → {}",
                    run_name(db, runs[0], runs),
                    run_name(db, other, runs)
                ));
                if d.reused_snapshot {
                    ui.label("复用结构快照");
                } else {
                    ui.label(format!(
                        "新增 {} 个组件，修改 {} 个，移除 {} 个",
                        d.added_lineages.len(),
                        d.modified_components.len(),
                        d.removed_lineages.len()
                    ));
                }
                for (k, a, b) in &d.param_diffs {
                    ui.label(format!("{k}   {a} → {b}"));
                }
            }
        });
    }
}

fn eval_scope(e: &EvalRecord) -> (&str, &str, &str, &str, u32, &str, u32, &str) {
    (
        &e.metric,
        &e.dataset_id,
        &e.dataset_version,
        &e.slice_id,
        e.slice_version,
        &e.protocol,
        e.sample_count,
        &e.eval_script_version,
    )
}

type Curves = BTreeMap<String, Vec<(f64, f64)>>;

fn parse_curves(data: &str) -> Result<Curves, String> {
    // 既有项目存储指标到坐标对的映射，Python recorder 每行写一条 step 与指标。
    if let Ok(curves) = serde_json::from_str::<Curves>(data) {
        return Ok(curves
            .into_iter()
            .filter(|(_, points)| !points.is_empty())
            .map(|(k, v)| (format!("{k} · 训练步数"), v))
            .collect());
    }
    let mut curves = Curves::new();
    for (n, line) in data
        .lines()
        .enumerate()
        .filter(|(_, s)| !s.trim().is_empty())
    {
        let row: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(line).map_err(|e| format!("第 {} 行：{e}", n + 1))?;
        let (axis, x) = if let Some(step) = row.get("step").and_then(|v| v.as_f64()) {
            ("训练步数", step)
        } else if let Some(epoch) = row.get("epoch").and_then(|v| v.as_f64()) {
            ("训练轮次", epoch)
        } else {
            ("记录序号", (n + 1) as f64)
        };
        for (metric, value) in row {
            if metric != "step" && metric != "ts" && (metric != "epoch" || axis != "训练轮次") {
                if let Some(y) = value.as_f64() {
                    curves
                        .entry(format!("{metric} · {axis}"))
                        .or_default()
                        .push((x, y));
                }
            }
        }
    }
    Ok(curves)
}

#[derive(Clone, Debug)]
pub(crate) struct PlotSeries {
    pub name: String,
    pub source_id: Option<String>,
    pub tag: Option<String>,
    pub dashed: bool,
    pub points: Vec<(f64, f64)>,
}

#[derive(Clone, Debug, Default)]
struct CurveInteraction {
    hidden: BTreeSet<usize>,
    log_y: bool,
    zoom_x: Option<(f64, f64)>,
    zoom_y: Option<(f64, f64)>,
    drag_start: Option<egui::Pos2>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CurveReadout {
    pub items: Vec<(String, f64, f64, Option<String>)>,
    pub exact_delta: Option<(f64, f64)>,
    pub offset_warning: bool,
}

pub(crate) fn can_log_y(series: &[&PlotSeries]) -> bool {
    let mut has_any = false;
    for s in series {
        for &(_, y) in &s.points {
            has_any = true;
            if !y.is_finite() || y <= 0.0 {
                return false;
            }
        }
    }
    has_any
}

/// Computes exact hover readout using each series's nearest real sampled point (no interpolation).
/// Computes a delta ONLY when two visible series share the exact same sampling X coordinate.
pub(crate) fn compute_curve_readout(
    visible: &[&PlotSeries],
    target_x: f64,
    allow_delta: bool,
) -> CurveReadout {
    let mut items = Vec::new();
    for s in visible {
        if let Some(&(px, py)) = s.points.iter().min_by(|a, b| {
            (a.0 - target_x)
                .abs()
                .partial_cmp(&(b.0 - target_x).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            items.push((s.name.clone(), px, py, s.tag.clone()));
        }
    }
    let mut exact_delta = None;
    let mut offset_warning = false;
    if allow_delta && items.len() == 2 {
        if (items[0].1 - items[1].1).abs() < 1e-9 {
            exact_delta = Some((items[0].1, items[1].2 - items[0].2));
        } else {
            offset_warning = true;
        }
    } else if items.len() > 2 {
        let first_x = items[0].1;
        if items.iter().any(|it| (it.1 - first_x).abs() >= 1e-9) {
            offset_warning = true;
        }
    }
    CurveReadout {
        items,
        exact_delta,
        offset_warning,
    }
}

pub(crate) fn draw_interactive_curves(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    x_axis: &str,
    unit: &str,
    series: &[PlotSeries],
    allow_delta: bool,
    palette: &Palette,
) -> Option<String> {
    let colors = [
        palette.flow,
        palette.ok,
        palette.hyp,
        palette.warn,
        palette.bad,
    ];
    let state_id = ui.make_persistent_id(id_salt);
    let mut st = ui
        .data(|d| d.get_temp::<CurveInteraction>(state_id))
        .unwrap_or_default();
    let mut jump_source: Option<String> = None;

    let visible: Vec<(usize, &PlotSeries)> = series
        .iter()
        .enumerate()
        .filter(|(i, _)| !st.hidden.contains(i))
        .collect();
    let visible_refs: Vec<&PlotSeries> = visible.iter().map(|(_, s)| *s).collect();
    let log_ok = can_log_y(&visible_refs);
    let use_log = st.log_y && log_ok;

    // 图例开关、来源回溯、对数轴与缩放复位
    ui.horizontal_wrapped(|ui| {
        for (i, s) in series.iter().enumerate() {
            let col = colors[i % colors.len()];
            let on = !st.hidden.contains(&i);
            let label_text = match &s.tag {
                Some(t) => format!("{} ({t})", s.name),
                None => s.name.clone(),
            };
            let btn = ui
                .add(
                    egui::Button::new(
                        theme::text(label_text, 12.5)
                            .color(if on { col } else { palette.muted }),
                    )
                    .fill(if on { palette.panel } else { palette.bg })
                    .stroke(Stroke::new(1.0, if on { col } else { palette.line }))
                    .corner_radius(6),
                )
                .on_hover_text(if on { "单击隐藏此曲线" } else { "单击显示此曲线" });
            if btn.clicked() {
                if on {
                    st.hidden.insert(i);
                } else {
                    st.hidden.remove(&i);
                }
            }
            if let Some(src) = &s.source_id {
                if ui
                    .small_button("↗")
                    .on_hover_text(format!("跳回来源记录 ({src})"))
                    .clicked()
                {
                    jump_source = Some(src.clone());
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if st.zoom_x.is_some() && ui.small_button("复位视图").clicked() {
                st.zoom_x = None;
                st.zoom_y = None;
            }
            ui.add_enabled_ui(log_ok, |ui| {
                ui.checkbox(&mut st.log_y, "对数 Y 轴")
                    .on_disabled_hover_text("仅当所有可见点均为正值（y > 0）时启用对数轴");
            });
        });
    });
    if st.log_y && !log_ok {
        ui.weak("当前曲线含非正值（≤ 0），已自动保持线性 Y 轴。");
    }

    let w = ui.available_width().max(260.0);
    let h = 250.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), egui::Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(8), palette.bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, palette.line),
        egui::StrokeKind::Inside,
    );

    if visible.is_empty() || visible.iter().all(|(_, s)| s.points.is_empty()) {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "暂无可见曲线数据",
            FontId::proportional(13.0),
            palette.muted,
        );
        ui.data_mut(|d| d.insert_temp(state_id, st));
        return jump_source;
    }

    let plot = Rect::from_min_max(
        pos2(rect.left() + 52.0, rect.top() + 16.0),
        pos2(rect.right() - 16.0, rect.bottom() - 26.0),
    );
    let map_y = |y: f64| if use_log { y.log10() } else { y };
    let unmap_y = |ty: f64| if use_log { 10f64.powf(ty) } else { ty };

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_ty = f64::INFINITY;
    let mut max_ty = f64::NEG_INFINITY;
    for (_, s) in &visible {
        for &(x, y) in &s.points {
            let ty = map_y(y);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_ty = min_ty.min(ty);
            max_ty = max_ty.max(ty);
        }
    }
    if let Some((zx0, zx1)) = st.zoom_x {
        min_x = zx0;
        max_x = zx1;
    }
    if let Some((zy0, zy1)) = st.zoom_y {
        min_ty = zy0;
        max_ty = zy1;
    }
    if (max_x - min_x).abs() < 1e-9 {
        max_x = min_x + 1.0;
    }
    if (max_ty - min_ty).abs() < 1e-9 {
        max_ty = min_ty + 1.0;
    }
    let pad_y = (max_ty - min_ty) * 0.06;
    min_ty -= pad_y;
    max_ty += pad_y;

    let to_screen = |x: f64, y: f64| -> egui::Pos2 {
        let nx = ((x - min_x) / (max_x - min_x)) as f32;
        let ny = ((map_y(y) - min_ty) / (max_ty - min_ty)) as f32;
        pos2(
            plot.left() + nx * plot.width(),
            plot.bottom() - ny * plot.height(),
        )
    };
    let from_screen = |pt: egui::Pos2| -> (f64, f64) {
        let nx = ((pt.x - plot.left()) / plot.width()).clamp(0.0, 1.0) as f64;
        let ny = ((plot.bottom() - pt.y) / plot.height()).clamp(0.0, 1.0) as f64;
        (min_x + nx * (max_x - min_x), min_ty + ny * (max_ty - min_ty))
    };

    // Y 网格与刻度
    for step in 0..=4 {
        let frac = step as f32 / 4.0;
        let y = plot.bottom() - frac * plot.height();
        let val = unmap_y(min_ty + frac as f64 * (max_ty - min_ty));
        p.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(0.7, palette.line),
        );
        p.text(
            pos2(rect.left() + 4.0, y),
            Align2::LEFT_CENTER,
            if use_log && val.abs() < 1e-2 {
                format!("{val:.1e}")
            } else {
                format!("{val:.3}")
            },
            FontId::monospace(10.0),
            palette.muted,
        );
    }
    // X 刻度与轴标题
    for step in 0..=4 {
        let frac = step as f32 / 4.0;
        let x = plot.left() + frac * plot.width();
        let val = min_x + frac as f64 * (max_x - min_x);
        p.text(
            pos2(x, rect.bottom() - 12.0),
            Align2::CENTER_CENTER,
            format!("{val:.0}"),
            FontId::monospace(10.0),
            palette.muted,
        );
    }
    p.text(
        pos2(plot.right(), rect.bottom() - 12.0),
        Align2::RIGHT_CENTER,
        x_axis,
        FontId::proportional(10.5),
        palette.muted,
    );

    // 绘制曲线
    let plot_painter = p.with_clip_rect(plot.expand(4.0));
    for &(idx, s) in &visible {
        let col = colors[idx % colors.len()];
        let screen_pts: Vec<egui::Pos2> = s.points.iter().map(|&(x, y)| to_screen(x, y)).collect();
        let stroke = Stroke::new(if s.dashed { 1.5 } else { 2.0 }, col);
        for (seg_i, pair) in screen_pts.windows(2).enumerate() {
            if !s.dashed || seg_i % 2 == 0 {
                plot_painter.line_segment([pair[0], pair[1]], stroke);
            }
        }
        for &pt in &screen_pts {
            plot_painter.circle_filled(pt, if s.dashed { 2.2 } else { 3.0 }, col);
        }
    }

    // 框选缩放与双击复位
    if resp.double_clicked() {
        st.zoom_x = None;
        st.zoom_y = None;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        st.drag_start = ui.input(|i| i.pointer.press_origin()).filter(|pt| plot.contains(*pt));
    }
    if let (Some(start), Some(cur)) = (
        st.drag_start,
        resp.interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.latest_pos())),
    ) {
        let box_rect = Rect::from_two_pos(plot.clamp(start), plot.clamp(cur));
        if resp.dragged() {
            p.rect_filled(box_rect, 2, palette.flow.linear_multiply(0.14));
            p.rect_stroke(
                box_rect,
                2,
                Stroke::new(1.0, palette.flow),
                egui::StrokeKind::Inside,
            );
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            if box_rect.width() > 14.0 && box_rect.height() > 10.0 {
                let (x0, ty0) = from_screen(pos2(box_rect.left(), box_rect.bottom()));
                let (x1, ty1) = from_screen(pos2(box_rect.right(), box_rect.top()));
                if x1 > x0 && ty1 > ty0 {
                    st.zoom_x = Some((x0, x1));
                    st.zoom_y = Some((ty0, ty1));
                }
            }
            st.drag_start = None;
        }
    } else if !resp.dragged() {
        st.drag_start = None;
    }

    // 悬停读数（仅用各自真实采样坐标；仅同 X 时计算差值）
    if let Some(hover) = resp.hover_pos().filter(|pt| plot.contains(*pt)) {
        let (target_x, _) = from_screen(hover);
        let readout = compute_curve_readout(&visible_refs, target_x, allow_delta);
        p.line_segment(
            [pos2(hover.x, plot.top()), pos2(hover.x, plot.bottom())],
            Stroke::new(1.0, palette.muted.linear_multiply(0.65)),
        );
        for (&(idx, _), (_, px, py, _)) in visible.iter().zip(&readout.items) {
            let pt = to_screen(*px, *py);
            plot_painter.circle_stroke(pt, 5.0, Stroke::new(2.0, colors[idx % colors.len()]));
        }
        ui.add_space(4.0);
        Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(0.8, palette.line))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (&(idx, _), (name, px, py, tag)) in visible.iter().zip(&readout.items) {
                        let col = colors[idx % colors.len()];
                        let suffix = if unit.is_empty() {
                            String::new()
                        } else {
                            format!(" {unit}")
                        };
                        let origin_txt = tag
                            .as_deref()
                            .map(|t| format!(" [{t}]"))
                            .unwrap_or_default();
                        ui.label(
                            theme::text(
                                format!("{name}{origin_txt}: {x_axis}={px}, 值={py:.4}{suffix}"),
                                12.0,
                            )
                            .color(col),
                        );
                    }
                    if let Some((sx, delta)) = readout.exact_delta {
                        ui.strong(format!("同位置 ({x_axis}={sx}) 差值：{delta:+.4}"));
                    } else if readout.offset_warning {
                        ui.weak("采样位置错开，仅显示各自原坐标（不拼差值）");
                    }
                });
            });
    } else {
        ui.weak("悬停查看精确采样读数 · 框选局部缩放 · 双击复位 · 点图例开关曲线");
    }

    ui.data_mut(|d| d.insert_temp(state_id, st));
    jump_source
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn experiment50_named_run_keeps_version_and_distinguishes_unknown_seed_from_zero() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "运行标题").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let r = db.runs.get_mut("run_a0").unwrap();
        r.seed = 0;
        r.params = serde_json::json!({});
        assert_eq!(crate::views::experiment_scope::seed_label(r), "种子 0");
        r.params = serde_json::json!({"record_title": "雨天检测", "seed_recorded": false});
        let run = &db.runs["run_a0"];
        let expected = format!("{} · 雨天检测", version_name(&db, &run.version_id));
        assert_eq!(run_name(&db, run, &[run]), expected);
        let mut state = RunsCompareState::default();
        state.restrict_to(Some("exp_distinguish"), Some("run_a0"), None);
        let out = egui::Context::default().run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1360., 1650.))),
            ..Default::default()
        }, |ui| {
            parameters(ui, "运行参数", &run.params);
            assert!(state.show(ui, &store, &db, store.root()).is_none());
        });
        let text = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::epaint::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect::<Vec<_>>().join(" ");
        assert!(text.contains(&expected));
        assert!(text.contains("种子未记录") && !text.contains("种子 0"));
        assert!(!text.contains("运行参数（"));
    }

    #[test]
    fn navigator44_exact_records_filter_shared_labels_and_preserve_window_choices() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "关联结果").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let first = String::from("exp_distinguish");
        let second = String::from("exp_verify");
        let runs = vec![
            "run_a0".into(),
            "run_a1".into(),
            "run_a2".into(),
            "run_a2_abl".into(),
        ];
        let comparisons = vec!["cmp_budget".into(), "cmp_full".into(), "cmp_budget".into()];
        let render = |state: &mut RunsCompareState, db: &Db| {
            let out = egui::Context::default().run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1360., 1650.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(state.show(ui, &store, db, store.root()).is_none());
                },
            );
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut state = RunsCompareState::default();
        state.restrict_related(&[first.clone(), second.clone()], &runs, &comparisons, None);
        let (sections, matched) = state.selection(&db).unwrap();
        assert_eq!(matched.len(), runs.len());
        assert_eq!(sections.values().flatten().count(), 2);
        assert!(!sections.values().flatten().any(|c| c.id == "cmp_rerank"));
        let text = render(&mut state, &db);
        assert!(text.contains("按运行推断") && text.contains("卡片对比"));
        assert_eq!(state.selected_runs.len(), 4);

        // Both experiments now share all inputs to this comparison. Restrict
        // labels to the first while keeping the underlying run set independent.
        db.links
            .insert(rc_core::Link::uses(
                second.clone(),
                "run_a1",
                rc_core::RunRole::Treatment,
            ))
            .unwrap();
        state.restrict_related(
            std::slice::from_ref(&first),
            &runs[..2],
            &comparisons[..1],
            None,
        );
        let text = render(&mut state, &db);
        assert!(text.contains("多实验复用"));
        assert!(text.contains(&experiment_name(&db, &first)));
        assert!(!text.contains(&experiment_name(&db, &second)));
        for panel in [Panel::Runs, Panel::Curves, Panel::Trace] {
            state.panel = Some(panel);
            state.restrict_related(
                std::slice::from_ref(&first),
                &runs[..2],
                &comparisons[..1],
                None,
            );
            assert_eq!(state.panel, Some(panel));
            assert!(!render(&mut state, &db).contains(&experiment_name(&db, &second)));
            assert_eq!(state.selected_runs.len(), 2);
        }
        assert!(state
            .trace_run_id
            .as_ref()
            .is_some_and(|id| runs[..2].contains(id)));
        state.restrict_related(&[], &[], &comparisons[..1], None);
        assert_eq!(
            state.selection(&db).unwrap().0.keys().next().unwrap().len(),
            2
        );
        assert!(state.trace_run_id.is_none());
        let mut direct = db.comparisons["cmp_budget"].clone();
        direct.id = "cmp_direct".into();
        direct.experiment_id = Some(first.clone());
        db.comparisons.insert(direct.id.clone(), direct);
        let mut single = RunsCompareState::default();
        single.restrict_to(Some(&first), None, None);
        let text = render(&mut single, &db);
        assert!(text.contains("本实验明确记录 · 1 组比较"));
        assert!(text.contains("按运行推断的其他比较"));
        db.comparisons.remove("cmp_direct");
        db.comparisons.get_mut("cmp_budget").unwrap().experiment_id = Some(first);
        let text = render(&mut state, &db);
        assert!(!text.contains("按运行推断") && !text.contains("多实验复用"));
        // Multiple evaluations with the same metric and slice must be scoped
        // by their own IDs. None restores ordinary browsing, Some(&[]) cites none.
        let run = db.runs.get_mut("run_a1").unwrap();
        run.metrics.insert("all_runs_metric".into(), 1234.);
        let mut ev = run.evals[0].clone();
        ev.metric = "probe_metric".into();
        ev.eval_id = "eval_probe".into();
        ev.value = 17.234;
        run.evals.push(ev.clone());
        ev.eval_id = "eval_unrelated".into();
        ev.value = 72.345;
        run.evals.push(ev);
        state.restrict_related(&[], &runs[1..2], &[], Some(&["eval_probe".into()]));
        let text = render(&mut state, &db);
        assert!(text.contains("probe_metric") && text.contains("17.234"));
        assert!(!text.contains("72.345") && !text.contains("all_runs_metric"));
        state.restrict_related(&[], &runs[1..2], &[], Some(&[]));
        let text = render(&mut state, &db);
        assert!(text.contains("没有与当前记录关联的评测"));
        assert!(!text.contains("probe_metric") && !text.contains("all_runs_metric"));
        state.restrict_related(&[], &runs[1..2], &[], None);
        let text = render(&mut state, &db);
        assert!(text.contains("72.345") && text.contains("all_runs_metric"));

        state.restrict_related(&[], &[], &[], None);
        let (sections, matched) = state.selection(&db).unwrap();
        assert!(sections.is_empty() && matched.is_empty());
        assert!(render(&mut state, &db).contains("还没有关联的运行或比较"));
        state.restrict_to(None, None, None);
        assert_eq!(state.selection(&db).unwrap().1.len(), db.runs.len());
    }

    #[test]
    fn tree_focus_filters_shared_experiments_versions_runs_and_single_evaluations() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "结果聚焦").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let first = "exp_distinguish";
        let second = "exp_verify";
        db.links
            .insert(rc_core::Link::uses(
                second,
                "run_a1",
                rc_core::RunRole::Treatment,
            ))
            .unwrap();

        let render = |state: &mut RunsCompareState, db: &Db| {
            let mut output = egui::Context::default().run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 980.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(state.show(ui, &store, db, store.root()).is_none());
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut state = RunsCompareState::default();
        state.restrict_to(Some(first), None, None);
        let text = render(&mut state, &db);
        assert!(text.contains(&experiment_name(&db, first)));
        assert!(!text.contains(&experiment_name(&db, second)));
        assert!(!text.contains("全部实验") && !text.contains("卡片对比"));
        assert_eq!(
            state.selection(&db).unwrap().0.values().flatten().count(),
            1
        );
        state.panel = Some(Panel::Runs);
        state.restrict_to(Some(first), None, None);
        assert_eq!(state.panel, Some(Panel::Runs));
        assert!(!render(&mut state, &db).contains(&experiment_name(&db, second)));

        state.restrict_version("mv_a0");
        let (sections, runs) = state.selection(&db).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, "run_a0");
        let ids = sections
            .values()
            .flatten()
            .map(|c| c.id.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(ids, BTreeSet::from(["cmp_budget", "cmp_full"]));
        assert!(render(&mut state, &db).contains("卡片对比"));
        state.restrict_version("mv_missing");
        assert!(state.selection(&db).is_err());

        state.restrict_to(Some(first), Some("run_a0"), None);
        let text = render(&mut state, &db);
        assert!(text.contains("延迟（毫秒）"));
        assert!(!text.contains(&version_name(&db, "mv_a1")));
        assert!(!text.contains("选择运行") && !text.contains("结果概览"));
        state.restrict_to(Some(first), Some("run_a0"), Some("eval_a0_v1"));
        let text = render(&mut state, &db);
        assert!(text.contains("recall@5") && text.contains("exact_span_match"));
        assert!(!text.contains("延迟（毫秒）") && !text.contains("训练曲线"));
        state.restrict_to(Some(first), Some("run_a0"), Some("eval_a1_v1"));
        assert!(render(&mut state, &db).contains("找不到指定的评测"));
        state.restrict_to(Some(first), Some("run_a2"), None);
        assert!(state.selection(&db).is_err());
        state.restrict_to(Some("exp_missing"), None, None);
        assert!(state.selection(&db).is_err());
        state.restrict_version("mv_a2");
        state.restrict_to(None, None, None);
        assert_eq!(state.scope, Scope::All);
        assert_eq!(state.selection(&db).unwrap().1.len(), db.runs.len());
    }

    #[test]
    fn project_tree_result_scope_tracks_all_owners_and_resets_trace() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "所属实验").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let first = "exp_distinguish";
        let second = "exp_verify";
        let ids = |db: &Db, scope: Scope| {
            scope
                .selection(db)
                .0
                .values()
                .flatten()
                .map(|cmp| cmp.id.clone())
                .collect::<Vec<_>>()
        };
        let mut state = RunsCompareState::default();
        state.focus_experiment(first);
        assert_eq!(ids(&db, state.scope.clone()), ["cmp_budget"]);
        let mut ctx = egui::Context::default();
        let render = |ctx: &mut egui::Context, state: &mut RunsCompareState, db: &Db| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1060., 900.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(state.show(ui, &store, db, store.root()).is_none());
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let text = render(&mut ctx, &mut state, &db);
        assert!(text.contains(&experiment_name(&db, first)));
        assert!(text.contains(&version_name(&db, "mv_a1")));
        assert!(!text.contains(&db.comparisons["cmp_full"].title));
        state.panel = Some(Panel::Trace);
        state.focus_experiment(second);
        assert!(state.trace_run_id.is_none() && state.selected_runs.is_empty());
        state.panel = Some(Panel::Trace);
        state.trace_run_id = Some("run_a1".into());
        render(&mut ctx, &mut state, &db);
        let run = state.trace_run_id.as_deref().unwrap();
        assert!(db.links.find(second, Role::Uses, run).is_some());
        assert!(!state.selected_runs.contains("run_a1"));
        state.focus_run("run_a1");
        assert_eq!(state.active_experiment(), None);
        assert_eq!(state.selected_runs.len(), 1);

        db.links
            .insert(rc_core::Link::uses(
                second,
                "run_a1",
                rc_core::RunRole::Treatment,
            ))
            .unwrap();
        let all = Scope::All.selection(&db).0;
        assert_eq!(all.values().flatten().count(), db.comparisons.len());
        assert!(all
            .iter()
            .any(|(owners, rows)| owners.len() == 2 && rows.iter().any(|c| c.id == "cmp_budget")));
        db.comparisons.get_mut("cmp_budget").unwrap().experiment_id = Some(first.into());
        assert!(!ids(&db, Scope::Experiment(second.into()))
            .iter()
            .any(|id| id == "cmp_budget"));
        db.comparisons.get_mut("cmp_budget").unwrap().experiment_id = None;
        db.links.remove(second, Role::Uses, "run_a1");
        db.links.remove(first, Role::Uses, "run_a0");
        let (outside, runs) = Scope::Outside.selection(&db);
        assert!(outside.values().flatten().any(|c| c.id == "cmp_budget"));
        assert!(runs.iter().any(|r| r.id == "run_a0"));
        assert!(runs.iter().any(|r| r.id == "run_a1"));
        db.links.remove(first, Role::Uses, "run_a1");
        state.focus_experiment(first);
        assert!(render(&mut ctx, &mut state, &db).contains("尚未关联实际运行"));
    }

    #[test]
    fn compare_tabs_keep_evidence_accessible_without_showing_raw_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "比较测试").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let render = |state: &mut RunsCompareState, db: &Db, width: f32, dark: bool| {
            let ctx = egui::Context::default();
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 860.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(state.show(ui, &store, db, store.root()).is_none());
                },
            );
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        for (width, dark) in [(510., false), (1060., true)] {
            let mut state = RunsCompareState::default();
            let body = render(&mut state, &db, width, dark);
            assert!(
                body.contains("+3.00 个百分点") && body.contains("口径与原始评测"),
                "{body}"
            );
            assert!(!body.contains("eval_a0_v1") && !body.contains("run_a0"));
            for p in [Panel::Runs, Panel::Curves, Panel::Trace] {
                state.panel = Some(p);
                let text = render(&mut state, &db, width, dark);
                assert!(!text.is_empty());
                if p == Panel::Runs {
                    assert!(text.contains("运行指标与切片评测") && !text.contains("eval_a0_v1"));
                }
            }
        }
        db.comparisons.retain(|id, _| id == "cmp_budget");
        db.comparisons
            .get_mut("cmp_budget")
            .unwrap()
            .coverage
            .clear();
        let body = render(&mut RunsCompareState::default(), &db, 960., false);
        assert!(body.contains("尚未确认样本范围") && !body.contains("个百分点"));
        db.comparisons.clear();
        let text = render(&mut RunsCompareState::default(), &db, 960., false);
        assert!(text.contains("运行指标与切片评测"));
    }

    #[test]
    fn experiment50_uses_epoch_for_imported_validation_curves() {
        let curves = parse_curves(r#"{"epoch":6,"已知类 AP50":70.0404}
{"epoch":7,"已知类 AP50":69.0349}"#).unwrap();
        assert_eq!(curves.len(),1);
        assert_eq!(curves["已知类 AP50 · 训练轮次"],[(6.,70.0404),(7.,69.0349)]);
    }

    #[test]
    fn recorder_jsonl_and_legacy_curves_share_step_axis() {
        let live=parse_curves("{\"step\":0,\"loss\":-1,\"ts\":90}\n{\"step\":1,\"loss\":-2,\"acc\":0.5}\n{\"loss\":0.3,\"ts\":100}").unwrap();
        let disk = parse_curves("{\"loss\":[[0,-1],[1,-2]]}").unwrap();
        assert_eq!(live["loss · 训练步数"], disk["loss · 训练步数"]);
        assert_eq!(live["loss · 记录序号"], vec![(3., 0.3)]);
        assert_eq!(live["acc · 训练步数"], vec![(1., 0.5)]);
        assert!(!live.keys().any(|k| k.starts_with("ts")));
        assert!(parse_curves("{broken").is_err());
    }

    #[test]
    fn m3_curve_readout_computes_delta_only_on_exact_step_and_guards_log_axis() {
        let a = PlotSeries {
            name: "基线".into(),
            source_id: Some("run_a0".into()),
            tag: None,
            dashed: false,
            points: vec![(10.0, 0.50), (20.0, 0.30)],
        };
        let b_aligned = PlotSeries {
            name: "候选".into(),
            source_id: Some("run_a1".into()),
            tag: None,
            dashed: false,
            points: vec![(10.0, 0.40), (20.0, 0.25)],
        };
        let b_offset = PlotSeries {
            name: "错步候选".into(),
            source_id: Some("run_a2".into()),
            tag: None,
            dashed: false,
            points: vec![(12.0, 0.41), (22.0, 0.24)],
        };
        let neg = PlotSeries {
            name: "含零曲线".into(),
            source_id: None,
            tag: None,
            dashed: false,
            points: vec![(10.0, 0.0), (20.0, 0.1)],
        };

        // Case 1: Same sampling step -> exact delta computed!
        let r_same = compute_curve_readout(&[&a, &b_aligned], 19.5, true);
        assert_eq!(r_same.items.len(), 2);
        assert!(!r_same.offset_warning);
        let (sx, delta) = r_same.exact_delta.expect("exact step delta");
        assert!((sx - 20.0).abs() < 1e-9);
        assert!((delta - (-0.05)).abs() < 1e-9);

        // Case 2: Offset sampling steps -> NO fabricated delta, exact original coordinates preserved!
        let r_offset = compute_curve_readout(&[&a, &b_offset], 11.0, true);
        assert!(r_offset.exact_delta.is_none());
        assert!(r_offset.offset_warning);
        assert_eq!(r_offset.items[0].1, 10.0);
        assert_eq!(r_offset.items[1].1, 12.0);

        // Case 3: Missing one side (single series) -> exact point, no warning or delta!
        let r_single = compute_curve_readout(&[&a], 10.0, true);
        assert_eq!(r_single.items.len(), 1);
        assert!(r_single.exact_delta.is_none());
        assert!(!r_single.offset_warning);

        // Case 4: Log Y axis only enabled when all visible points are strictly positive!
        assert!(can_log_y(&[&a, &b_aligned]));
        assert!(!can_log_y(&[&a, &neg]));
    }
}
