//! Project-wide descriptive statistics. Only comparable evaluations share a column.
mod lineage;
mod ranking;

use super::{
    badge,
    comparisons::{metric_label, value_text},
    experiment_scope::experiment_name,
    tree_names::version_title as version_name,
    metric_chart::{series_colors, Scale},
    tree_focus::destination,
    JumpTarget as Jump,
};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Color32, FontId, Frame, Rect, ScrollArea, Sense, Stroke, Ui};
use ranking::{Group, Row};
use rc_core::{Db, Id};
use std::collections::{BTreeMap, BTreeSet};

/// Use the full statistics page's comparability rules before combining measurements.
pub(super) fn progress_versions(
    ui: &mut Ui,
    db: &Db,
    experiments: Option<&BTreeSet<Id>>,
    selected: &mut String,
) -> Option<Id> {
    let (mut groups, _) = ranking::analyze_for(db, experiments);
    groups.retain(|g| g.rows.len() > 1);
    let current = groups.iter().position(|g| &g.key == selected).unwrap_or(0);
    let Some(first) = groups.get(current) else {
        ui.weak("当前范围还没有口径一致的跨版本比较。");
        return None;
    };
    let mut choice = current;
    egui::ComboBox::from_id_salt("comparison_scope")
        .width(ui.available_width())
        .truncate()
        .selected_text(&first.label)
        .show_ui(ui, |ui| {
            for (i, g) in groups.iter().enumerate() {
                ui.selectable_value(&mut choice, i, &g.label)
                    .on_hover_text(&g.detail);
            }
        });
    let g = &mut groups[choice];
    selected.clone_from(&g.key);
    ui.small(&g.sample_label).on_hover_text(&g.detail);
    g.rows.sort_by_key(|r| {
        db.versions
            .get(&r.version_id)
            .map(|v| (&v.baseline_id, v.created_at))
    });
    let mut version = None;
    for row in &g.rows {
        ui.horizontal(|ui| {
            let score = value_text(row.mean, &g.unit);
            if row.rank == Some(1) {
                ui.colored_label(Palette::from_ui(ui).ok, score)
                    .on_hover_text("该口径下的最佳值，含并列");
            } else {
                ui.label(score);
            }
            let title = version_name(db, &row.version_id);
            if ui
                .add(egui::Button::new(&title).frame(false).truncate())
                .on_hover_text(format!("{} · {} 次运行", title, row.run_count))
                .clicked()
            {
                version = Some(row.version_id.clone());
            }
        });
    }
    version
}

#[derive(Default)]
pub(crate) struct Statistics {
    pub(crate) path: bool,
    dataset: Option<String>,
    metric: Option<String>,
    selected_group: Option<String>,
    selected_version: Option<Id>,
}

#[derive(Default)]
struct Summary {
    // Each comparison task counts once, regardless of run count or shared experiments.
    versions: Vec<(Id, Score)>,
    experiments: BTreeSet<Id>,
    runs: BTreeSet<Id>,
    compared: usize,
    tied: usize,
}

#[derive(Default)]
struct Score {
    leading: usize,
    tied: usize,
    present: usize,
}

impl Summary {
    fn new(db: &Db, groups: &[&Group]) -> Self {
        let mut stats = Self::default();
        let mut counts: BTreeMap<Id, Score> = BTreeMap::new();
        for g in groups {
            stats.experiments.extend(g.experiment_ids.iter().cloned());
            stats.compared += usize::from(g.rows.iter().any(|r| r.rank == Some(1)));
            stats.tied += usize::from(g.rows.iter().any(|r| r.rank == Some(1) && r.tied));
            for r in &g.rows {
                let score = counts.entry(r.version_id.clone()).or_default();
                score.present += 1;
                if r.rank == Some(1) {
                    if r.tied {
                        score.tied += 1;
                    } else {
                        score.leading += 1;
                    }
                }
                for id in &r.eval_ids {
                    if let Some((run, _)) = db.find_eval(id) {
                        stats.runs.insert(run.id.clone());
                    }
                }
            }
        }
        stats.versions = counts.into_iter().collect();
        stats.versions.sort_by(|(a, x), (b, y)| {
            (y.leading, y.tied, y.present)
                .cmp(&(x.leading, x.tied, x.present))
                .then_with(|| version_name(db, a).cmp(&version_name(db, b)))
        });
        stats
    }

    fn summary(&self, ui: &mut Ui, db: &Db) {
        let p = Palette::from_ui(ui);
        ui.columns(5, |cols| {
            for (col, (value, caption)) in cols.iter_mut().zip([
                (self.experiments.len().to_string(), "涉及实验"),
                (
                    format!(
                        "{} / {}",
                        self.versions.len(),
                        db.versions
                            .keys()
                            .filter(|id| !super::evaluation_tools::is_tool(db, id))
                            .count()
                    ),
                    "模型和版本 · 已选 / 全部",
                ),
                (self.runs.len().to_string(), "运行次数（去重）"),
                (self.compared.to_string(), "可排名项"),
                (self.tied.to_string(), "并列第一项"),
            ]) {
                theme::sub_card_frame(&p)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(col, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(theme::text(caption, theme::SMALL).color(p.muted));
                        ui.add_space(2.);
                        ui.label(theme::text(value, 22.).strong().color(p.ink));
                    });
            }
        });
    }
}

fn filter(
    ui: &mut Ui,
    caption: &str,
    current: &mut Option<String>,
    values: &BTreeSet<&str>,
    metric: bool,
) {
    let label = |s: &str| {
        if metric {
            metric_label(s).to_string()
        } else {
            s.to_string()
        }
    };
    if current
        .as_ref()
        .is_some_and(|x| !values.contains(x.as_str()))
    {
        *current = None;
    }
    egui::ComboBox::from_id_salt(caption)
        .width(if ui.available_width() > 380. {
            166.
        } else {
            125.
        })
        .truncate()
        .selected_text(
            current
                .as_deref()
                .map(label)
                .unwrap_or_else(|| caption.into()),
        )
        .show_ui(ui, |ui| {
            ui.selectable_value(current, None, caption);
            for &s in values {
                ui.selectable_value(current, Some(s.to_string()), label(s));
            }
        });
}

fn direction(g: &Group) -> &'static str {
    match g.direction.as_str() {
        "higher" => "越高越好",
        "lower" => "越低越好",
        _ => "未指定方向",
    }
}
fn margin(g: &Group) -> String {
    let [a, b, ..] = &g.rows[..] else {
        return "—".into();
    };
    if a.rank.is_none() {
        return "—".into();
    }
    if a.tied {
        return "并列第一".into();
    }
    let difference = (a.mean - b.mean).abs();
    if !difference.is_finite() {
        return "—".into();
    }
    match g.unit.as_str() {
        "fraction" | "percent" => {
            let points = if g.unit == "fraction" {
                100. * difference
            } else {
                difference
            };
            if points < 0.005 {
                "< 0.01 个百分点".into()
            } else {
                format!("{points:.2} 个百分点")
            }
        }
        _ => value_text(difference, &g.unit),
    }
}
fn place(r: &Row) -> String {
    match r.rank {
        None => "仅展示".into(),
        Some(k) if r.tied => format!("并列第 {k}"),
        Some(1) => "领先".into(),
        Some(k) => format!("第 {k} 名"),
    }
}
fn title(g: &Group) -> String {
    format!("{} · {}", metric_label(&g.metric), g.slice)
}
fn card(p: &Palette) -> Frame {
    theme::card_frame(p)
}
fn label(ui: &Ui, area: Rect, s: &str, color: Color32, size: f32, center: bool) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = area.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.append(
        &s.replace(['\n', '\r'], " "),
        0.,
        egui::TextFormat {
            font_id: FontId::proportional(size),
            color,
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let x = if center {
        area.center().x - galley.size().x * 0.5
    } else {
        area.left()
    };
    ui.painter()
        .with_clip_rect(area.intersect(ui.clip_rect()))
        .galley(
            pos2(x, area.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
}
fn halves(rect: Rect) -> (Rect, Rect) {
    let mut top = rect.shrink2(vec2(5., 3.));
    let mut bottom = top;
    top.max.y = rect.center().y;
    bottom.min.y = rect.center().y;
    (top, bottom)
}

impl Statistics {
    pub(crate) fn open_model(&mut self, db: &Db, model: &str) -> bool {
        let Some(version) = db.versions.values()
            .filter(|v| v.baseline_id.as_deref() == Some(model))
            .max_by_key(|v| (v.created_at, &v.id)) else { return false };
        self.path = true;
        self.selected_version = Some(version.id.clone());
        self.selected_group = None;
        true
    }

    pub(crate) fn selected_model<'a>(&self, db: &'a Db) -> Option<&'a Id> {
        self.selected_version.as_ref().and_then(|id| db.versions.get(id))?.baseline_id.as_ref()
    }

    pub fn show(&mut self, ui: &mut Ui, db: &Db) -> Option<Jump> {
        let mut jump = None;
        let (all, excluded) = ranking::analyze(db);
        let p = Palette::from_ui(ui);
        theme::toolbar_card(&p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                theme::segmented_bar(ui, |ui| {
                    if theme::segment(ui, !self.path, "统计总览").clicked() {
                        self.path = false;
                    }
                    if theme::segment(ui, self.path, "模型版本线").clicked() {
                        self.path = true;
                    }
                });
                ui.add_space(8.);
                if !self.path && !all.is_empty() {
                    let datasets = all.iter().map(|g| g.dataset.as_str()).collect();
                    filter(ui, "全部数据集", &mut self.dataset, &datasets, false);
                    let metrics = all
                        .iter()
                        .filter(|g| self.dataset.as_ref().is_none_or(|x| x == &g.dataset))
                        .map(|g| g.metric.as_str())
                        .collect();
                    filter(ui, "全部指标", &mut self.metric, &metrics, true);
                }
                if !self.path && !excluded.is_empty() {
                    ui.menu_button(format!("未纳入 · {}", excluded.len()), |ui| {
                        ui.set_max_width(420.);
                        ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                            for (id, why) in &excluded {
                                if let Some(c) = db.comparisons.get(id) {
                                    if ui.link(&c.title).clicked() {
                                        jump = Some(Jump::Comparison(id.clone()));
                                        ui.close();
                                    }
                                    ui.weak(why);
                                    ui.separator();
                                }
                            }
                        });
                    });
                }
            });
        });
        let mut groups = all
            .iter()
            .filter(|g| {
                self.path || (self.dataset.as_ref().is_none_or(|x| x == &g.dataset)
                    && self.metric.as_ref().is_none_or(|x| x == &g.metric))
            })
            .collect::<Vec<_>>();
        groups.sort_by_key(|g| {
            let first = g
                .comparison_ids
                .iter()
                .filter_map(|id| db.comparisons.get(id))
                .map(|c| (c.created_at, &c.id))
                .min();
            (&g.dataset, &g.metric, first, &g.key)
        });
        let stats = Summary::new(db, &groups);
        if !groups
            .iter()
            .any(|g| Some(&g.key) == self.selected_group.as_ref())
        {
            self.selected_group = groups.first().map(|g| g.key.clone());
        }
        if self
            .selected_version
            .as_ref()
            .is_none_or(|v| !db.versions.contains_key(v))
        {
            self.selected_version = stats
                .versions
                .first()
                .map(|(v, _)| v)
                .or_else(|| db.versions.keys().find(|id| !super::evaluation_tools::is_tool(db, id)))
                .cloned();
        }
        ui.add_space(9.);
        ScrollArea::vertical()
            .id_salt(("cross_analysis", self.path, &self.dataset, &self.metric))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !self.path {
                    stats.summary(ui, db);
                    ui.add_space(12.);
                    if groups.is_empty() {
                        ui.label("还没有能按同一口径比较的结果。保存比较后，这里会自动统计。");
                        if ui.button("新建比较").clicked() {
                            jump = Some(Jump::NewComparison(None));
                        }
                        if !db.versions.is_empty() && ui.button("查看模型版本线").clicked() {
                            self.path = true;
                        }
                        return;
                    }
                    self.matrix(ui, db, &groups, &stats);
                    ui.add_space(12.);
                }
                if self.path {
                    self.path_view(ui, db, &groups, &mut jump);
                } else if let Some(g) = groups
                    .iter()
                    .find(|g| Some(&g.key) == self.selected_group.as_ref())
                {
                    self.detail(ui, db, g, &mut jump);
                }
                ui.add_space(10.);
                ui.label(
                    theme::text(
                        if self.path {
                            "点版本名查看改动和相关实验。"
                        } else {
                            "每列单独比较。同一次运行复用时只计一次，缺测不算零。"
                        },
                        theme::SMALL,
                    )
                    .color(p.muted),
                );
            });
        jump
    }
    fn matrix(&mut self, ui: &mut Ui, db: &Db, groups: &[&Group], stats: &Summary) {
        let p = Palette::from_ui(ui);
        let [blue, green] = series_colors(ui);
        card(&p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text("版本表现", theme::TITLE).strong());
                badge(ui, "单独领先", green, green.gamma_multiply(0.12));
                badge(ui, "并列第一", blue, p.flow_bg);
                ui.weak("点数值看排名，点版本看改进线");
            });
            ui.add_space(8.);
            let width = ui.available_width();
            let left = (width * 0.23).clamp(188., 256.);
            let w = ((width - left - 2.) / groups.len().max(1) as f32).clamp(130., 238.);
            let total = w * groups.len() as f32 + left;
            let height = 52.;
            let datasets = groups
                .iter()
                .map(|g| g.dataset.as_str())
                .collect::<BTreeSet<_>>();
            let mut duplicate = BTreeMap::new();
            for g in groups {
                *duplicate.entry((&g.metric, &g.slice)).or_insert(0usize) += 1;
            }
            let mut order = BTreeMap::new();
            let header = if datasets.len() > 1 || duplicate.values().any(|&n| n > 1) {
                72.
            } else {
                52.
            };
            let scales = groups
                .iter()
                .map(|g| Scale::new(&g.unit, g.rows.iter().map(|r| r.mean)))
                .collect::<Vec<_>>();
            ScrollArea::horizontal()
                .auto_shrink([false, true])
                .id_salt("scores")
                .show(ui, |ui| {
                    let (head, _) = ui.allocate_exact_size(vec2(total, header), Sense::hover());
                    let cell = |r: Rect, i: usize| {
                        Rect::from_min_size(
                            r.min + vec2(left + i as f32 * w, 0.),
                            vec2(w, r.height()),
                        )
                        .shrink2(vec2(3., 1.))
                    };
                    let named = |r: Rect| Rect::from_min_size(r.min, vec2(left - 5., r.height()));
                    let (a, b) = halves(named(head));
                    label(ui, a, "模型版本", p.ink, 14., false);
                    label(ui, b, "领先 / 并列 / 缺测", p.muted, 12., false);
                    for (i, &g) in groups.iter().enumerate() {
                        let rect = cell(head, i);
                        let selected = Some(&g.key) == self.selected_group.as_ref();
                        let response =
                            ui.interact(rect, ui.scope_id().with(("stat", i)), Sense::click());
                        let color = if selected { p.flow } else { p.ink };
                        if selected || response.hovered() {
                            ui.painter().rect_filled(rect, 7, p.flow_bg);
                        }
                        let cut = |y: f32, h: f32| {
                            Rect::from_min_size(rect.min + vec2(3., y), vec2(rect.width() - 6., h))
                        };
                        let arrow = match g.direction.as_str() {
                            "higher" => "↑",
                            "lower" => "↓",
                            _ => "",
                        };
                        label(
                            ui,
                            cut(3., 21.),
                            &format!("{} {arrow}", metric_label(&g.metric)),
                            color,
                            13.,
                            true,
                        );
                        label(ui, cut(24., 21.), &g.slice, p.muted, 12., true);
                        if header > 52. {
                            let index = order.entry((&g.metric, &g.slice)).or_insert(0);
                            *index += 1;
                            let sub = if datasets.len() > 1 {
                                format!("{} · {}", g.dataset, *index)
                            } else {
                                format!("口径 {}", *index)
                            };
                            label(ui, cut(45., 19.), &sub, p.muted, 11., true);
                        }
                        if response
                            .on_hover_text(format!(
                                "{}\n{} · {}\n{}",
                                g.label,
                                g.dataset,
                                direction(g),
                                g.detail
                            ))
                            .clicked()
                        {
                            self.selected_group = Some(g.key.clone());
                        }
                    }
                    for (id, score) in &stats.versions {
                        let (row, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
                        if !ui.is_rect_visible(row) {
                            continue;
                        }
                        let name = version_name(db, id);
                        let name_rect = named(row);
                        let response =
                            ui.interact(name_rect, ui.scope_id().with(("v", id)), Sense::click());
                        if response.hovered() {
                            ui.painter().rect_filled(name_rect, 7, p.flow_bg);
                        }
                        let (a, b) = halves(name_rect);
                        label(ui, a, &name, p.flow, 14., false);
                        label(
                            ui,
                            b,
                            &format!(
                                "领先 {}    并列 {}    缺测 {}",
                                score.leading,
                                score.tied,
                                groups.len() - score.present
                            ),
                            p.muted,
                            12.,
                            false,
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("{name} · 查看模型版本线"))
                            .clicked()
                        {
                            self.selected_version = Some(id.clone());
                            self.path = true;
                        }
                        for (i, g) in groups.iter().enumerate() {
                            let rect = cell(row, i);
                            let Some(r) = g.rows.iter().find(|r| r.version_id == *id) else {
                                label(ui, rect, "—", p.muted, 14., true);
                                continue;
                            };
                            let response = ui.interact(
                                rect,
                                ui.scope_id().with(("cell", id, i)),
                                Sense::click(),
                            );
                            let (bg, fg) = match (r.rank, r.tied) {
                                (Some(1), false) => (green.gamma_multiply(0.14), green),
                                (Some(1), true) => (p.flow_bg, blue),
                                _ => (p.bg, p.muted),
                            };
                            ui.painter().rect_filled(rect, 7, bg);
                            if response.hovered()
                                || (Some(&g.key) == self.selected_group.as_ref()
                                    && Some(id) == self.selected_version.as_ref())
                            {
                                ui.painter().rect_stroke(
                                    rect,
                                    7,
                                    Stroke::new(1.4, p.flow),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let mut value = rect.shrink2(vec2(4., 0.));
                            value.max.y -= 11.;
                            label(
                                ui,
                                value,
                                &value_text(r.mean, &g.unit),
                                if r.rank == Some(1) { fg } else { p.ink },
                                15.,
                                true,
                            );
                            let bar = Rect::from_min_size(
                                rect.left_bottom() + vec2(13., -12.),
                                vec2(rect.width() - 26., 4.),
                            );
                            scales[i].paint(ui, bar, r.mean, fg);
                            if response
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!(
                                    "{}\n{} · {} · {} 次运行\n{}",
                                    name,
                                    title(g),
                                    place(r),
                                    r.run_count,
                                    g.detail
                                ))
                                .clicked()
                            {
                                self.selected_group = Some(g.key.clone());
                                self.selected_version = Some(id.clone());
                            }
                        }
                    }
                    if stats.compared > 0 {
                        let (gap, _) = ui.allocate_exact_size(vec2(total, 30.), Sense::hover());
                        label(
                            ui,
                            named(gap).shrink2(vec2(5., 0.)),
                            "前两名差距",
                            p.muted,
                            13.,
                            false,
                        );
                        for (i, g) in groups.iter().enumerate() {
                            label(ui, cell(gap, i), &margin(g), p.ink, 12., true);
                        }
                    }
                });
        });
    }

    fn detail(&mut self, ui: &mut Ui, db: &Db, g: &Group, jump: &mut Option<Jump>) {
        let p = Palette::from_ui(ui);
        let [blue, green] = series_colors(ui);
        let scale = Scale::new(&g.unit, g.rows.iter().map(|r| r.mean));
        card(&p).show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui|{
                ui.label(theme::text(title(g),theme::TITLE).strong());
                badge(ui,direction(g),p.muted,p.bg);
                if g.comparison_ids.len()>1 && ui.small_button(format!("画布对比 · {} 组",g.comparison_ids.len())).clicked(){
                    *jump=Some(Jump::CompareWindows(g.comparison_ids.clone()));
                }
                if g.comparison_ids.len()==1 && ui.small_button("原始比较").clicked(){
                    *jump=Some(Jump::Comparison(g.comparison_ids[0].clone()));
                }
                ui.menu_button("统计口径",|ui|{
                    ui.set_max_width(410.);
                    ui.label(&g.dataset);
                    ui.label(&g.detail);
                    ui.separator();
                    ui.label("同次运行的重复引用只计一次。多条评测先在运行内取均值，再按运行等权平均。排名只描述已记录的结果。");
                });
            });
            ui.weak(&g.sample_label).on_hover_text(&g.dataset);
            ui.add_space(6.);
            for row in &g.rows{
                let selected=Some(&row.version_id)==self.selected_version.as_ref();
                let name=version_name(db,&row.version_id);
                let color=if row.rank==Some(1)&&!row.tied{green}else{blue};
                let width=ui.available_width();
                ui.push_id(&row.version_id,|ui|ui.horizontal(|ui|{
                    let (r,_)=ui.allocate_exact_size(vec2(69.,30.),Sense::hover());
                    label(ui,r,&place(row),if row.rank==Some(1){color}else{p.muted},13.,false);
                    let tw=(width*0.30).clamp(120.,300.);
                    let (r,resp)=ui.allocate_exact_size(vec2(tw,30.),Sense::click());
                    label(ui,r,&name,if selected{p.flow}else{p.ink},14.,false);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{name} · 查看版本详情")).clicked(){*jump=destination(db,&row.version_id);}
                    let w=(ui.available_width()-222.).max(30.);
                    let (bar,_)=ui.allocate_exact_size(vec2(w,9.),Sense::hover());
                    scale.paint(ui,bar,row.mean,color);
                    let (r,value)=ui.allocate_exact_size(vec2(82.,30.),Sense::hover());
                    label(ui,r,&value_text(row.mean,&g.unit),p.ink,14.,true);
                    value.on_hover_text(format!("{} 次运行 · {} 条评测",row.run_count,row.eval_ids.len()));
                    if ui.small_button("版本线").clicked(){self.selected_version=Some(row.version_id.clone());self.path=true;}
                    ui.menu_button(format!("{} 次运行",row.run_count),|ui|{
                        ui.set_max_width(430.);
                        ScrollArea::vertical().max_height(300.).show(ui,|ui|{
                            for e in &row.experiment_ids{
                                if ui.link(format!("实验 · {}",experiment_name(db,e))).clicked(){
                                    *jump=Some(Jump::ExperimentResults(e.clone()));ui.close();
                                }
                            }
                            for id in &row.comparison_ids{
                                if let Some(c)=db.comparisons.get(id){
                                    if ui.link(format!("比较 · {}",c.title)).clicked(){*jump=Some(Jump::Comparison(id.clone()));ui.close();}
                                }
                            }
                            ui.separator();
                            for id in &row.eval_ids{
                                if let Some((r,ev))=db.find_eval(id){
                                    let stamp = if let Some(title) = super::experiment_scope::record_title(r) {
                                        title.to_owned()
                                    } else if r.started_at > 0 {
                                        rc_core::format_timestamp_ms(r.started_at)
                                    } else { format!("随机{}", super::experiment_scope::seed_label(r)) };
                                    if ui.link(format!("评测 · {stamp} · {}",value_text(ev.value,&g.unit))).on_hover_text(id).clicked(){
                                        *jump=Some(Jump::RunEval{run_id:r.id.clone(),eval_id:Some(id.clone())});ui.close();
                                    }
                                }
                            }
                        });
                    });
                }));
            }
        });
    }

    fn path_view(&mut self, ui: &mut Ui, db: &Db, groups: &[&Group], jump: &mut Option<Jump>) {
        if db.versions.is_empty() {
            ui.weak("还没有模型版本。");
            return;
        }
        let p = Palette::from_ui(ui);
        let Some(path) = ui.horizontal_wrapped(|ui| {
            lineage::select(ui, db, &mut self.selected_version)
        }).inner else {
            ui.weak("暂无归属模型的版本，请先在版本管理中关联模型。");
            return;
        };
        let relevant = groups.iter().copied().filter(|g| path.measured_in(g)).collect::<Vec<_>>();
        let mut current = relevant.iter().copied()
            .find(|g| Some(&g.key) == self.selected_group.as_ref())
            .or_else(|| relevant.first().copied());
        if let Some(g) = current {
            ui.horizontal_wrapped(|ui| {
                ui.label("对照指标");
                egui::ComboBox::from_id_salt("path_metric")
                    .width(ui.available_width().min(520.))
                    .truncate()
                    .selected_text(&g.label)
                    .show_ui(ui, |ui| {
                        for choice in relevant {
                            if ui.selectable_label(choice.key == g.key, &choice.label)
                                .on_hover_text(&choice.detail).clicked()
                            {
                                self.selected_group = Some(choice.key.clone());
                                current = Some(choice);
                            }
                        }
                    });
            });
        }
        if let Some(g) = current {
            ui.horizontal_wrapped(|ui| {
                ui.weak(&g.sample_label);
                ui.menu_button("统计口径", |ui| {
                    ui.set_max_width(410.);
                    ui.label(&g.detail);
                });
            });
        }
        ui.add_space(5.);
        card(&p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            *jump = lineage::show(ui, db, &path, current);
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_focus_statistics_overview_deduplicates_runs_and_opens_paths() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(dir.path(), "统计").unwrap();
        let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
        let (groups, _) = ranking::analyze(&db);
        let summary = Summary::new(&db, &groups.iter().collect::<Vec<_>>());
        assert_eq!(summary.compared, 1);
        assert_eq!(margin(&groups[0]), "17.00 个百分点");
        assert_eq!(summary.runs.len(), 4);
        assert_eq!(summary.experiments.len(), 2);
        let ctx = egui::Context::default();
        let mut state = Statistics::default();
        for path in [false, true] {
            state.path = path;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1090., 870.))),
                    ..Default::default()
                },
                |ui| {
                    assert!(state.show(ui, &db).is_none());
                },
            );
            assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(if path{"个版本"}else{"可排名项"}))));
        }
    }
}
