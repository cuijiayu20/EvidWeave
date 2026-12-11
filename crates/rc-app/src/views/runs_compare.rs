//! M3 · 运行与版本对照 + 静态算子图跨 Run / 样本 / 目标 Trace 回放（设计.md §3.4、§3.8、§10）。

use super::{badge, id_pill, JumpTarget};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Rect, Stroke, Ui};
use rc_core::derive::{baseline_of_version, version_solution_roles, version_diff};
use rc_core::{Db, EvalRecord, Id, Run, Store, Trace};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct RunsCompareState {
    selected_runs: BTreeSet<Id>,
    selected_graph_id: Option<Id>,
    snapshot_id: Option<Id>,
    curve_metric: String,
    trace_run_id: Option<Id>,
    trace_sample_key: Option<Id>,
    trace_target: Option<Id>,
    initialized: bool,
}

impl RunsCompareState {
    pub fn focus_run(&mut self, run_id: &str) {
        self.initialized = true;
        self.selected_runs.clear();
        self.selected_runs.insert(run_id.to_owned());
        self.trace_run_id = Some(run_id.to_owned());
        self.trace_sample_key = None;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &Db,
    ) -> Option<JumpTarget> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        let mut runs: Vec<&Run> = db.runs.values().collect();
        runs.sort_by_key(|r| r.started_at);

        if !self.initialized && !runs.is_empty() {
            for r in runs.iter().take(3) {
                self.selected_runs.insert(r.id.clone());
            }
            self.initialized = true;
        }
        self.selected_runs.retain(|id| db.runs.contains_key(id));

        ui.columns(2, |cols| {
            // ==================== 左栏：并排运行对照（指标、参数、版本差异与曲线） ====================
            let left = &mut cols[0];
            left.label(
                theme::text("对比各次运行的指标、切片评测、参数和曲线", theme::TITLE)
                    .strong(),
            );
            left.add_space(4.0);

            left.horizontal_wrapped(|ui| {
                ui.small("勾选要对比的实验运行");
                for r in &runs {
                    let mut on = self.selected_runs.contains(&r.id);
                    let vlabel = db
                        .versions
                        .get(&r.version_id)
                        .and_then(|v| v.label.as_deref())
                        .unwrap_or(&r.version_id);
                    if ui.checkbox(&mut on, format!("{} ({vlabel})", r.id)).changed() {
                        if on {
                            self.selected_runs.insert(r.id.clone());
                        } else {
                            self.selected_runs.remove(&r.id);
                        }
                    }
                }
            });
            left.add_space(6.0);

            let chosen: Vec<&Run> = runs
                .iter()
                .copied()
                .filter(|r| self.selected_runs.contains(&r.id))
                .collect();

            egui::ScrollArea::vertical()
                .id_salt("runs_cmp_left")
                .auto_shrink([false, false])
                .show(left, |ui| {
                    if chosen.is_empty() {
                        ui.weak("请勾选至少一次运行 进行并排对比。");
                        return;
                    }

                    // 1. 曲线对比图（从 curves_ref JSON 读取）
                    let mut curves: BTreeMap<String,Vec<(String,Vec<(f64,f64)>)>> = BTreeMap::new();
                    for run in &chosen {
                        if let Some(reference) = &run.curves_ref {
                            let path = store.root().join(reference);
                            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| parse_curves(&raw)) {
                                Ok(metrics) => for (name,points) in metrics {
                                    curves.entry(name).or_default().push((run.id.clone(),points));
                                },
                                Err(e) => { ui.weak(format!("{} 曲线读取失败：{e}",run.id)); }
                            }
                        }
                    }
                    if !curves.contains_key(&self.curve_metric) {
                        self.curve_metric = curves.keys().next().cloned().unwrap_or_default();
                    }
                    if !curves.is_empty() {
                        egui::ComboBox::from_id_salt("compare_curve_metric").selected_text(&self.curve_metric).show_ui(ui, |ui| {
                            for name in curves.keys() { ui.selectable_value(&mut self.curve_metric,name.clone(),name); }
                        });
                        draw_curve_chart(ui, &curves[&self.curve_metric], &palette);
                        ui.add_space(8.0);
                    }

                    ui.strong("对照指标与切片评测");
                    let metric_keys: BTreeSet<_> = chosen.iter().flat_map(|r|r.metrics.keys()).collect();
                    let eval_keys: BTreeSet<_> = chosen.iter().flat_map(|r|r.evals.iter().map(eval_scope)).collect();

                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.line))
                        .corner_radius(theme::CARD_RADIUS)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("runs_cmp_table_h")
                                .show(ui, |ui| {
                                    egui::Grid::new("runs_cmp_grid")
                                        .striped(true)
                                        .spacing(vec2(12.0, 6.0))
                                        .show(ui, |ui| {
                                            ui.strong("指标 / 属性");
                                            for r in &chosen {
                                                let bl = baseline_of_version(db, &r.version_id)
                                                    .map(|b| b.name.as_str())
                                                    .unwrap_or("—");
                                                ui.vertical(|ui| {
                                                    ui.strong(&r.id);
                                                    ui.small(format!(
                                                        "{bl} · {} · {}",
                                                        r.version_id,
                                                        version_solution_roles(db,&r.version_id)
                                                    ));
                                                });
                                            }
                                            ui.end_row();

                                            ui.small("随机种子 / 代码版本");
                                            for r in &chosen {
                                                let commit = db
                                                    .versions
                                                    .get(&r.version_id)
                                                    .map(|v| v.commit.as_str())
                                                    .unwrap_or("—");
                                                ui.small(format!("{} / {commit}", r.seed));
                                            }
                                            ui.end_row();

                                            for key in metric_keys {
                                                ui.small(format!("{key} · 运行汇总"));
                                                for run in &chosen {
                                                    ui.label(run.metrics.get(key).map(|value| format!("{value:.4}")).unwrap_or_else(|| "—".into()));
                                                }
                                                ui.end_row();
                                            }
                                            for key in eval_keys {
                                                let (metric, dataset, dataset_version, slice, version, protocol, count, script) = key;
                                                ui.small(format!("{metric} · {dataset} {dataset_version} · {slice} v{version} · {protocol} · n={count} · {script}"));
                                                for run in &chosen {
                                                    ui.vertical(|ui| {
                                                        let mut found = false;
                                                        for ev in run.evals.iter().filter(|ev| eval_scope(ev) == key) {
                                                            found = true;
                                                            ui.horizontal(|ui| {
                                                                ui.label(format!("{:.4}",ev.value));
                                                                if id_pill(ui,&ev.eval_id).clicked() {
                                                                    jump = Some(JumpTarget::RunEval { run_id:run.id.clone(),eval_id:Some(ev.eval_id.clone()) });
                                                                }
                                                            });
                                                        }
                                                        if !found {ui.weak("—");}
                                                    });
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                        });

                    // 3. 参数差异与版本结构差异
                    ui.add_space(8.0);
                    ui.strong("参数与版本结构差异");
                    if chosen.len() >= 2 {
                        let base_v = &chosen[0].version_id;
                        for other in chosen.iter().skip(1) {
                            if let Some(diff) = version_diff(db, &other.version_id, Some(base_v)) {
                                Frame::new()
                                    .fill(palette.panel)
                                    .stroke(Stroke::new(1.0, palette.line))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(8)
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.strong(format!("{base_v} → {}", other.version_id));
                                            if diff.reused_snapshot {
                                                badge(ui, "复用快照", palette.ok, palette.flow_bg);
                                            }
                                            if !diff.added_lineages.is_empty() {
                                                badge(
                                                    ui,
                                                    &format!("+{} 组件", diff.added_lineages.len()),
                                                    palette.ok,
                                                    palette.flow_bg,
                                                );
                                            }
                                            if !diff.modified_components.is_empty() {
                                                badge(
                                                    ui,
                                                    &format!("~{} 组件", diff.modified_components.len()),
                                                    palette.flow,
                                                    palette.flow_bg,
                                                );
                                            }
                                            if !diff.removed_lineages.is_empty() {
                                                badge(
                                                    ui,
                                                    &format!("-{} 组件", diff.removed_lineages.len()),
                                                    palette.bad,
                                                    palette.warn_bg,
                                                );
                                            }
                                        });
                                        for (k, old, new) in &diff.param_diffs {
                                            ui.small(format!("参数 {k}：{old} → {new}"));
                                        }
                                        if let Some(mv) = db.versions.get(&other.version_id) {
                                            if let Some(bid) = &mv.baseline_id {
                                                if id_pill(ui, "查看基线结构 →").clicked() {
                                                    jump = Some(JumpTarget::BaselineComponent {
                                                        baseline_id: bid.clone(),
                                                        version_id: mv.id.clone(),
                                                        lineage_id: None,
                                                    });
                                                }
                                            }
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    } else {
                        ui.weak("勾选 两次或更多运行 可自动对比版本结构与参数差异。");
                    }
                });

            // ==================== 右栏：静态算子图 + 跨 Run / 样本 / 目标 Trace 回放 ====================
            let right = &mut cols[1];
            right.label(
                theme::text("计算图与执行轨迹 · 按运行、样本或目标查看", theme::TITLE)
                    .strong(),
            );
            right.add_space(4.0);

            if self.trace_run_id.as_ref().is_none_or(|id| !db.runs.contains_key(id)) {
                self.trace_run_id = db.traces.values().find(|t| db.runs.contains_key(&t.run_id))
                    .map(|t| t.run_id.clone()).or_else(|| runs.first().map(|r|r.id.clone()));
            }
            if !runs.is_empty() {
                egui::ComboBox::from_id_salt("rc_trace_run").selected_text(format!("运行：{}", self.trace_run_id.as_deref().unwrap_or("—")))
                    .show_ui(right,|ui| {
                        for r in &runs {
                            let snap = db.snapshot_of_version(&r.version_id);
                            let tag = match snap {
                                None => "无结构快照",
                                Some(s) if db.traces.values().any(|t| t.run_id == r.id && s.graphs.iter().any(|g| g.id == t.graph_id)) => "有执行轨迹",
                                Some(_) => "仅静态图",
                            };
                            if ui.selectable_value(&mut self.trace_run_id,Some(r.id.clone()),format!("{} [{tag}]",r.id)).changed() {
                                self.trace_sample_key = None;
                                self.trace_target = None;
                            }
                        }
                    });
            }
            let snapshot = if let Some(run) = self.trace_run_id.as_ref().and_then(|id| db.runs.get(id)) {
                db.snapshot_of_version(&run.version_id)
            } else {
                let nonempty: Vec<_> = db.snapshots.values().filter(|s| !s.graphs.is_empty()).collect();
                if !nonempty.iter().any(|s| Some(&s.id) == self.snapshot_id.as_ref()) {
                    self.snapshot_id = nonempty.first().map(|s|s.id.clone());
                }
                egui::ComboBox::from_id_salt("rc_static_snapshot").selected_text(self.snapshot_id.as_deref().unwrap_or("选择快照")).show_ui(right,|ui| {
                    for s in nonempty { ui.selectable_value(&mut self.snapshot_id,Some(s.id.clone()),&s.id); }
                });
                self.snapshot_id.as_ref().and_then(|id| db.snapshots.get(id))
            };
            let Some(snapshot) = snapshot else { right.weak("没有可供显示的版本结构快照。"); return; };
            let graphs = &snapshot.graphs;
            if !graphs.iter().any(|g|Some(&g.id)==self.selected_graph_id.as_ref()) {
                self.selected_graph_id = graphs.first().map(|g|g.id.clone());
            }
            if graphs.is_empty() { right.weak("该版本的快照未记录静态算子图。"); return; }
            egui::ComboBox::from_id_salt("rc_graph_sel").selected_text(format!("算子图：{}",self.selected_graph_id.as_deref().unwrap_or("—")))
                .show_ui(right,|ui| {
                    for g in graphs { ui.selectable_value(&mut self.selected_graph_id,Some(g.id.clone()),format!("{} ({})", g.id,g.lineage_id)); }
                });
            let Some(graph) = graphs.iter().find(|g|Some(&g.id)==self.selected_graph_id.as_ref()) else { return; };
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
                .filter(|t| self.trace_sample_key.as_deref() == Some(t.sample_key.as_str()))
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
                                ui.selectable_value(&mut self.trace_target, Some(tg.clone()), tg);
                            }
                        });
                });
            }

            let active_trace: Option<&Trace> = matching_traces.iter().copied().find(|t| {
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
                        ui.weak("这次运行还没有执行轨迹，仅展示静态算子图结构与代码位置。");
                    });
            }

            right.add_space(6.0);

            // 绘制静态算子图（节点叠加动态 Trace 张量/梯度统计）
            let canvas_w = right.available_width().max(320.0);
            let canvas_h = 270.0;
            let (rect, _) = right.allocate_exact_size(vec2(canvas_w, canvas_h), egui::Sense::hover());
            let painter = right.painter().with_clip_rect(rect);
            painter.rect_filled(rect, CornerRadius::same(10), palette.bg);
            painter.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, palette.line),
                egui::StrokeKind::Inside,
            );

            let node_count = graph.nodes.len().max(1);
            let node_w = ((canvas_w - 40.0) / node_count as f32 - 18.0).clamp(130.0, 210.0);
            let node_h = 112.0;
            let mut node_rects: BTreeMap<String, Rect> = BTreeMap::new();
            for (idx, n) in graph.nodes.iter().enumerate() {
                let x = rect.left() + 20.0 + idx as f32 * (node_w + 22.0);
                let y = rect.center().y - node_h * 0.5;
                node_rects.insert(n.id.clone(), Rect::from_min_size(pos2(x, y), vec2(node_w, node_h)));
            }

            for (from, to) in &graph.edges {
                if let (Some(a), Some(b)) = (node_rects.get(from), node_rects.get(to)) {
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
                    if high_grad { palette.warn_bg } else { palette.panel },
                    Stroke::new(if stat.is_some() { 1.5 } else { 1.0 }, stroke_col),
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
                if let Some(cr) = &n.code_ref {
                    pclip.text(
                        nr.min + vec2(8.0, 28.0),
                        Align2::LEFT_TOP,
                        format!("{}:{}", cr.file, cr.line),
                        FontId::monospace(theme::CAPTION),
                        palette.muted,
                    );
                }
                if let Some(sv) = stat {
                    let text = sv.to_string();
                    pclip.text(
                        nr.min + vec2(8.0, 48.0),
                        Align2::LEFT_TOP,
                        text,
                        FontId::monospace(theme::CAPTION),
                        if high_grad { palette.warn } else { palette.flow },
                    );
                } else {
                    pclip.text(
                        nr.min + vec2(8.0, 52.0),
                        Align2::LEFT_TOP,
                        "静态算子（无执行轨迹）",
                        FontId::proportional(theme::CAPTION),
                        palette.muted,
                    );
                }
            }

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
                    if id_pill(ui, &format!("基线组件 ({})", graph.lineage_id)).clicked() {
                        jump = Some(JumpTarget::BaselineComponent {
                            baseline_id: bl_id.clone(),
                            version_id: ver_id,
                            lineage_id: Some(graph.lineage_id.clone()),
                        });
                    }
                }
                // 查找同样本关联的异常和现象
                if let Some(sk) = &self.trace_sample_key {
                    for anom in db.anomalies.values().filter(|a| &a.sample_key == sk) {
                        for phen_id in db.links.targets(&anom.id, rc_core::Role::Exhibits) {
                            if let Some(p) = db.phenomena.get(phen_id) {
                                if id_pill(ui, &format!("现象 · {}", p.title)).clicked() {
                                    jump = Some(JumpTarget::Phenomenon(p.id.clone()));
                                }
                            }
                        }
                    }
                }
                // 查找怀疑该组件的假设
                for hid in db.links.sources(&graph.lineage_id, rc_core::Role::Concerns) {
                    if let Some(h) = db.hypotheses.get(hid) {
                        if id_pill(ui, &format!("假设 {}", h.seq)).clicked() {
                            jump = Some(JumpTarget::Hypothesis(h.id.clone()));
                        }
                    }
                }
            });
        });

        jump
    }
}

fn eval_scope(e: &EvalRecord) -> (&str,&str,&str,&str,u32,&str,u32,&str) {
    (&e.metric,&e.dataset_id,&e.dataset_version,&e.slice_id,e.slice_version,&e.protocol,e.sample_count,&e.eval_script_version)
}

type Curves = BTreeMap<String,Vec<(f64,f64)>>;

fn parse_curves(data: &str) -> Result<Curves,String> {
    // 既有项目存储指标到坐标对的映射，Python recorder 每行写一条 step 与指标。
    if let Ok(curves) = serde_json::from_str::<Curves>(data) {
        return Ok(curves.into_iter().filter(|(_,points)| !points.is_empty()).map(|(k,v)|(format!("{k} · 训练步数"),v)).collect());
    }
    let mut curves = Curves::new();
    for (n,line) in data.lines().enumerate().filter(|(_,s)| !s.trim().is_empty()) {
        let row: serde_json::Map<String,serde_json::Value> = serde_json::from_str(line)
            .map_err(|e|format!("第 {} 行：{e}",n+1))?;
        let (axis,x) = if let Some(step) = row.get("step").and_then(|v|v.as_f64()) { ("训练步数",step) }
            else { ("记录序号",(n+1) as f64) };
        for (metric,value) in row {
            if metric != "step" && metric != "ts" {
                if let Some(y) = value.as_f64() { curves.entry(format!("{metric} · {axis}")).or_default().push((x,y)); }
            }
        }
    }
    Ok(curves)
}

fn draw_curve_chart(ui: &mut Ui, series: &[(String, Vec<(f64, f64)>)], palette: &Palette) {
    let colors = [palette.flow, palette.ok, palette.hyp, palette.warn, palette.bad];
    ui.horizontal_wrapped(|ui| {
        ui.strong("曲线对比：");
        for (i, (name, _)) in series.iter().enumerate() {
            badge(ui, name, colors[i % colors.len()], palette.panel);
        }
    });
    let w = ui.available_width().max(260.0);
    let h = 150.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(8), palette.bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, palette.line),
        egui::StrokeKind::Inside,
    );

    let plot = rect.shrink2(vec2(34.0, 18.0));
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (_, pts) in series {
        for &(x, y) in pts {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if (max_x - min_x).abs() < 1e-9 {
        max_x = min_x + 1.0;
    }
    if (max_y - min_y).abs() < 1e-9 {
        max_y = min_y + 1.0;
    }
    min_y -= 0.05;
    max_y = max_y + 0.05;

    // 网格与刻度
    for step in 0..=2 {
        let frac = step as f32 / 2.0;
        let y = plot.bottom() - frac * plot.height();
        let val = min_y + frac as f64 * (max_y - min_y);
        p.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(0.8, palette.line));
        p.text(
            pos2(rect.left() + 4.0, y),
            Align2::LEFT_CENTER,
            format!("{val:.2}"),
            FontId::monospace(10.0),
            palette.muted,
        );
    }

    for (idx, (_, pts)) in series.iter().enumerate() {
        let col: Color32 = colors[idx % colors.len()];
        let screen_pts: Vec<egui::Pos2> = pts
            .iter()
            .map(|&(x, y)| {
                let nx = ((x - min_x) / (max_x - min_x)) as f32;
                let ny = ((y - min_y) / (max_y - min_y)) as f32;
                pos2(plot.left() + nx * plot.width(), plot.bottom() - ny * plot.height())
            })
            .collect();
        for pair in screen_pts.windows(2) {
            p.line_segment([pair[0], pair[1]], Stroke::new(2.0, col));
        }
        for &pt in &screen_pts {
            p.circle_filled(pt, 3.0, col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recorder_jsonl_and_legacy_curves_share_step_axis() {
        let live=parse_curves("{\"step\":0,\"loss\":-1,\"ts\":90}\n{\"step\":1,\"loss\":-2,\"acc\":0.5}\n{\"loss\":0.3,\"ts\":100}").unwrap();
        let disk=parse_curves("{\"loss\":[[0,-1],[1,-2]]}").unwrap();
        assert_eq!(live["loss · 训练步数"],disk["loss · 训练步数"]);
        assert_eq!(live["loss · 记录序号"],vec![(3.,0.3)]);
        assert_eq!(live["acc · 训练步数"],vec![(1.,0.5)]);
        assert!(!live.keys().any(|k| k.starts_with("ts")));
        assert!(parse_curves("{broken").is_err());
    }
}
