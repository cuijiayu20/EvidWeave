//! Experiment workspaces and individual saved comparisons share viewport placement.
use super::{
    badge,
    comparisons::{metric_label, sample_label},
    experiment_scope::{experiment_name, owners, run_label, seed_label},
    metric_chart::{series_colors, Scale},

    warn_box, JumpTarget,
};
#[cfg(test)] use super::runs_compare::RunsCompareState;
use crate::theme::{self, Palette};
use egui::{
    vec2, Context, Frame, Rect, ScrollArea, Stroke, Ui, ViewportBuilder, ViewportCommand,
    ViewportId,
};
use rc_core::{Comparison, Db, Id, Store};
use std::path::Path;
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct ComparisonWindows {
    windows: Vec<Detail>,
}

enum Content {
    Saved { experiment: Option<Id> },
    #[cfg(test)]
    Experiment(Box<RunsCompareState>),
}

struct Detail {
    id: Id,
    content: Content,
    slot: usize,
    placement: Option<Rect>,
    raise: bool,
}

impl ComparisonWindows {
    fn add(&mut self, id: &Id, content: Content) {
        let mut slot = 0;
        while self.windows.iter().any(|w| w.slot == slot) {
            slot += 1;
        }
        self.windows.push(Detail {
            id: id.clone(),
            content,
            slot,
            placement: None,
            raise: true,
        });
    }

    pub(crate) fn open(&mut self, db: &Db, experiment: Option<&str>, ids: &[Id]) {
        for id in ids {
            let Some(c) = db.comparisons.get(id) else {
                continue;
            };
            if experiment.is_some_and(|e| !owners(db, c).iter().any(|owner| owner == e)) {
                continue;
            }
            let content = Content::Saved { experiment: experiment.map(str::to_owned) };
            if let Some(w) = self.windows.iter_mut().find(|w| {
                &w.id == id && matches!(w.content, Content::Saved { .. })
            }) {
                w.content = content;
                w.raise = true;
            } else {
                self.add(id, content);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn open_experiments(&mut self, db: &Db, ids: &[Id]) {
        self.windows.retain(|w| {
            matches!(w.content, Content::Saved { .. })
                || (ids.contains(&w.id) && db.experiments.contains_key(&w.id))
        });
        for id in ids.iter().filter(|id| db.experiments.contains_key(*id)) {
            if let Some(w) = self.windows.iter_mut().find(|w| {
                &w.id == id && matches!(w.content, Content::Experiment(_))
            }) {
                w.raise = true;
            } else {
                self.add(id, Content::Experiment(Box::default()));
            }
        }
    }

    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        _store: &Store,
        db: &Db,
        _source_root: &Path,
    ) -> Option<(Option<Id>, JumpTarget)> {
        if self.windows.is_empty() {
            return None;
        }
        let embedded = ctx.embed_viewports();
        let bounds = ctx.input(|i| {
            if embedded {
                i.viewport_rect()
            } else {
                i.viewport().inner_rect.unwrap_or_else(|| i.viewport_rect())
            }
        });
        let project = db.project.as_ref().map(|p| &p.id);
        #[cfg(test)]
        let mut jump = None;
        #[cfg(not(test))]
        let jump = None;
        self.windows.retain_mut(|window| {
            let slot = window.slot;
            let frame = *window.placement.get_or_insert_with(|| placement(bounds, slot));
            let raise = std::mem::take(&mut window.raise);
            let id = &window.id;
            match &mut window.content {
                #[cfg(test)]
                Content::Experiment(state) => {
                    if !db.experiments.contains_key(id) {
                        return false;
                    }
                    state.restrict_to(Some(id), None, None);
                    let vid = ViewportId::from_hash_of(("experiment_results", project, id));
                    let title = format!("{} · 研脉", experiment_name(db, id));
                    show_window(ctx, vid, title, frame, raise, |ui| {
                        let next = ui.push_id(vid, |ui| {
                            state.show_detached(ui, _store, db, _source_root)
                        }).inner;
                        if let Some(target) = next {
                            jump = Some((Some(id.clone()), target));
                        }
                    })
                }
                Content::Saved { experiment } => {
                    let Some(c) = db.comparisons.get(id) else {
                        return false;
                    };
                    let mut experiments = owners(db, c);
                    if let Some(eid) = experiment.as_ref() {
                        // Unlinking must never expand a focused window to other experiments.
                        experiments.retain(|owner| owner == eid);
                        if experiments.is_empty() {
                            return false;
                        }
                    }
                    let vid = ViewportId::from_hash_of(("comparison_detail", project, id));
                    let title = format!("{} · 研脉", c.title);
                    show_window(ctx, vid, title, frame, raise, |ui| {
                        ScrollArea::vertical()
                            .id_salt(vid)
                            .auto_shrink([false, false])
                            .show(ui, |ui| comparison_detail(ui, db, c, &experiments));
                    })
                }
            }
        });
        jump
    }
}

fn show_window(
    ctx: &Context,
    vid: ViewportId,
    title: String,
    frame: Rect,
    raise: bool,
    mut body: impl FnMut(&mut Ui),
) -> bool {
    if ctx.embed_viewports() {
        let mut open = true;
        let response = egui::Window::new(title)
            .id(vid.0)
            .open(&mut open)
            .collapsible(false)
            .default_pos(frame.min)
            .default_size(frame.size())
            .show(ctx, body);
        if let Some(r) = response.filter(|_| raise) {
            ctx.move_to_top(r.response.layer_id);
        }
        return open;
    }

    let builder = ViewportBuilder::default()
        .with_title(title)
        .with_position(frame.min)
        .with_inner_size(frame.size())
        .with_min_inner_size([340., 280.]);
    let open = ctx.show_viewport_immediate(vid, builder, |ui, class| {
        if class == egui::ViewportClass::EmbeddedWindow {
            let close = ui.small_button("关闭此比较").clicked();
            body(ui);
            return !close;
        }
        if ui.input(|i| i.viewport().close_requested())
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::W))
        {
            return false;
        }
        if raise {
            ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(false));
            ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(Palette::from_ui(ui).bg).inner_margin(18))
            .show(ui, &mut body);
        true
    });
    if !open {
        ctx.request_repaint();
    }
    open
}

// Tile the first row, then stagger further windows. Remember the initial position so
// neither moving the parent nor closing a sibling disturbs a manually arranged window.
fn placement(bounds: Rect, slot: usize) -> Rect {
    let columns = ((bounds.width() / 452.).floor() as usize).clamp(2, 4);
    let width = ((bounds.width() - 36.) / columns as f32 - 12.).clamp(340., 560.);
    let height = (bounds.height() - 122.).clamp(280., 582.);
    let row = slot / columns;
    let x = (slot % columns) as f32 * (width + 12.) + 12. + (row % 5) as f32 * 6.;
    let y = 14. + (row % 4) as f32 * 24.;
    Rect::from_min_size(bounds.min + vec2(x, y), vec2(width, height))
}

pub(super) fn comparison_detail(ui: &mut Ui, db: &Db, c: &Comparison, experiments: &[Id]) {
    let p = Palette::from_ui(ui);
    let result = c.analyze(db);
    super::data_scope::spread(ui, c, &result);
    let colors = series_colors(ui);
    let scale = Scale::new(
        &c.unit,
        [result.left_mean, result.right_mean].into_iter().flatten(),
    );
    ui.spacing_mut().item_spacing.y = 7.;
    ui.label(theme::text(&c.title, 20.).strong().color(p.ink));
    if experiments.is_empty() {
        ui.weak("跨实验或尚无共同实验");
    } else {
        for id in experiments {
            ui.weak(format!("实验 · {}", experiment_name(db, id)));
        }
    }
    ui.add_space(3.);
    Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1., p.line))
        .inner_margin(14)
        .corner_radius(theme::CARD_RADIUS)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(delta) = result.delta {
                ui.horizontal_wrapped(|ui| {
                    if let Some((_, ev)) = c.left.first().and_then(|id| db.find_eval(id)) {
                        ui.strong(metric_label(&ev.metric))
                            .on_hover_text(&ev.metric);
                    }
                    badge(
                        ui,
                        &super::cards::difference(delta, &result.delta_unit),
                        p.flow,
                        p.flow_bg,
                    );
                    match c.direction.as_str() {
                        "higher" => {
                            ui.small("越高越好");
                        }
                        "lower" => {
                            ui.small("越低越好");
                        }
                        _ => {}
                    }
                });
            } else {
                warn_box(ui, &format!("暂不计算差值 · {}", result.issues.join("、")));
            }
            for (kind, ids, value, color) in [
                ("参照", &c.left, result.left_mean, colors[0]),
                ("比较", &c.right, result.right_mean, colors[1]),
            ] {
                let versions = ids
                    .iter()
                    .filter_map(|id| db.find_eval(id))
                    .map(|(r, _)| run_label(db, r))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>();
                ui.add_space(3.);
                ui.horizontal_wrapped(|ui| {
                    badge(ui, kind, color, color.gamma_multiply(0.10));
                    ui.label(versions.join("、"));
                    if let Some(v) = value {
                        ui.strong(super::comparisons::precise_value(v, &c.unit))
                            .on_hover_text(format!("原值 {v}"));
                    }
                });
                if let Some(v) = value {
                    let (rect, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 9.), egui::Sense::hover());
                    scale.paint(ui, rect, v, color);
                }
            }
            if c.left.len() > 1 || c.right.len() > 1 {
                ui.weak("组内按运行等权平均，差值为比较组减去参照组。");
            }
        });
    ui.add_space(4.);
    ui.strong("比较口径");
    if !c.coverage.trim().is_empty() {
        ui.label(&c.coverage);
    }
    ui.horizontal_wrapped(|ui| {
        ui.weak(match c.paired {
            Some(true) => "已配对",
            Some(false) => "未配对",
            None => "配对情况未知",
        });
        if let Some(n) = c.overlap_count {
            ui.weak(format!("交集 {n} 个样本"));
        }
    });
    if !c.controlled.trim().is_empty() {
        ui.label(format!("保持一致 · {}", c.controlled));
    }
    if !result.changes.is_empty() {
        ui.collapsing(
            format!("条件差异与运行复用（{}）", result.changes.len()),
            |ui| {
                for change in &result.changes {
                    ui.label(change);
                }
            },
        );
    }
    ui.separator();
    ui.strong(format!("原始评测 · {} 条", c.left.len() + c.right.len()));
    for (side, ids) in [("参照", &c.left), ("比较", &c.right)] {
        for id in ids {
            let Some((r, ev)) = db.find_eval(id) else {
                warn_box(ui, &format!("无法唯一定位评测 {id}"));
                continue;
            };
            let slice = db
                .slices
                .get(&ev.slice_id)
                .filter(|s| s.version == ev.slice_version)
                .map_or("历史切片", |s| s.name.as_str());
            let value = if result.delta.is_some() {
                super::comparisons::precise_value(ev.value, &c.unit)
            } else {
                format!("原值 {}", ev.value)
            };
            ui.push_id((side, id), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(side);
                    ui.label(slice);
                    ui.label(metric_label(&ev.metric));
                    ui.strong(value);
                    ui.small(sample_label(ev.sample_count));
                });
                ui.collapsing(
                    format!("出处 · {}", run_label(db, r)),
                    |ui| {
                        ui.label(format!("运行 {} · {}", r.id, seed_label(r)));
                        ui.label(format!("评测 {id} · {} · 原值 {}", ev.metric, ev.value));
                        ui.label(format!("切片 {} · v{}", ev.slice_id, ev.slice_version));
                        let dataset = db
                            .datasets
                            .get(&ev.dataset_id)
                            .map_or(&ev.dataset_id, |d| &d.name);
                        ui.label(format!("数据集 {dataset} · {}", ev.dataset_version));
                        ui.label(format!(
                            "{} · 评测脚本 {}",
                            ev.protocol, ev.eval_script_version
                        ));
                    },
                );
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn experiment46_windows_follow_experiments_without_saved_comparisons() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "实验分窗").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        db.comparisons.clear();
        let a = "exp_distinguish".to_owned();
        let b = "exp_verify".to_owned();
        let mut state = ComparisonWindows::default();
        state.open_experiments(&db, &[a.clone(), b.clone(), a.clone(), "missing".into()]);
        let ctx = Context::default();
        let render = |state: &mut ComparisonWindows, db: &Db| {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1220., 760.))),
                    ..Default::default()
                },
                |ui| { assert!(state.show(ui.ctx(), &store, db, store.root()).is_none()); },
            );
        };
        render(&mut state, &db);
        assert_eq!(state.windows.len(), 2);
        for w in &state.windows {
            let Content::Experiment(result) = &w.content else { panic!() };
            assert_eq!(result.active_experiment(), Some(w.id.as_str()));
        }
        let pos = state.windows[1].placement.unwrap();
        assert!(!pos.intersects(state.windows[0].placement.unwrap()));
        state.open_experiments(&db, std::slice::from_ref(&b));
        assert_eq!(state.windows.len(), 1);
        assert_eq!(state.windows[0].id, b);
        assert_eq!(state.windows[0].placement, Some(pos));
        assert!(state.windows[0].raise);
        db.experiments.remove(&b);
        render(&mut state, &db);
        assert!(state.windows.is_empty());
    }

    #[test]
    fn tree_focus_comparisons_stay_separate_and_reopen_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(temp.path(), "分窗比较").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut other = db.comparisons["cmp_budget"].clone();
        other.id = "cmp_secondary".into();
        db.put(other);
        let mut state = ComparisonWindows::default();
        let ids = ["cmp_budget".to_owned(), "cmp_secondary".to_owned()];
        state.open(&db, Some("exp_verify"), &ids);
        assert!(state.windows.is_empty());
        state.open(&db, Some("exp_distinguish"), &ids);
        let ctx = Context::default();
        let render = |state: &mut ComparisonWindows, db: &Db| {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 760.))),
                    ..Default::default()
                },
                |ui| { assert!(state.show(ui.ctx(), &store, db, store.root()).is_none()); },
            );
        };
        render(&mut state, &db);
        assert_eq!(state.windows.len(), 2);
        let a = state.windows[0].placement.unwrap();
        let b = state.windows[1].placement.unwrap();
        assert!(!a.intersects(b));
        state.open(&db, Some("exp_distinguish"), &ids[..1]);
        assert_eq!(state.windows.len(), 2);
        assert!(state.windows[0].raise);
        db.comparisons.remove(&ids[0]);
        render(&mut state, &db);
        assert_eq!(state.windows.len(), 1);
        assert_eq!(state.windows[0].id, ids[1]);
        assert_eq!(state.windows[0].placement, Some(b));
    }
}
