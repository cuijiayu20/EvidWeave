//! Version history follows recorded parent IDs only. Experiment membership and
//! borrowed components cannot establish ancestry, even for matching metrics.
use super::super::{
    badge,
    comparisons::{change_text, value_text},
    tree_names::{baseline_title, version_short, version_title},
    metric_chart::Scale,
    tree_focus::destination,
    warn_box, JumpTarget,
};
use crate::theme::{self, Palette};
use egui::{pos2, vec2, Frame, Stroke, Ui};
use rc_core::{Db, Id, ModelVersion};
use std::collections::BTreeSet;
use super::ranking::Group;

pub(super) struct Path<'a> {
    nodes: Vec<&'a ModelVersion>,
    warning: Option<&'static str>,
}

impl<'a> Path<'a> {
    fn to(db: &'a Db, selected: &str) -> Self {
        let mut nodes = Vec::new();
        let mut seen = BTreeSet::new();
        let owner = db.versions.get(selected).and_then(|v| v.baseline_id.as_ref());
        let mut next = selected;
        let warning = loop {
            let Some(v) = db.versions.get(next) else {
                break Some("找不到父版本，只展示可追溯的部分。");
            };
            if v.baseline_id.as_ref() != owner {
                break Some("父版本属于其他模型，版本线在此处停止。");
            }
            if !seen.insert(&v.id) {
                break Some("父版本记录成环，已在重复节点处停止追溯。");
            }
            nodes.push(v);
            let Some(parent) = &v.parent_id else {
                break None;
            };
            next = parent;
        };
        nodes.reverse();
        Self { nodes, warning }
    }

    #[cfg(test)]
    fn root(&self) -> Option<&'a Id> {
        self.nodes
            .first()
            .filter(|v| v.parent_id.is_none())
            .map(|v| &v.id)
    }

    pub(super) fn measured_in(&self, g: &Group) -> bool {
        g.rows.iter().any(|r| self.nodes.iter().any(|v| v.id == r.version_id))
    }

    #[cfg(test)]
    fn children(&self, db: &'a Db) -> Vec<&'a ModelVersion> {
        let Some(selected) = self.nodes.last() else {
            return vec![];
        };
        let mut children = db
            .versions
            .values()
            .filter(|v| v.baseline_id == selected.baseline_id && v.parent_id.as_ref() == Some(&selected.id))
            .filter(|v| !self.nodes.iter().any(|ancestor| ancestor.id == v.id))
            .collect::<Vec<_>>();
        children.sort_by_key(|v| (v.created_at, &v.id));
        children
    }
}

// Only branch tips are choices. A fork yields two histories, never one
// chronological list that silently compares sibling versions.
fn tips<'a>(db: &'a Db, model: &str) -> Vec<&'a ModelVersion> {
    let mut versions = db.versions.values()
        .filter(|v| v.baseline_id.as_deref() == Some(model)).collect::<Vec<_>>();
    versions.sort_by_key(|v| (std::cmp::Reverse(v.created_at), &v.id));
    let parents = versions
        .iter()
        .copied()
        .filter_map(|v| v.parent_id.as_deref())
        .collect::<BTreeSet<_>>();
    let first = versions.first().copied();
    versions.retain(|v| !parents.contains(v.id.as_str()));
    // Keep malformed cycles inspectable without ever joining another model.
    if versions.is_empty() {
        versions.extend(first);
    }
    versions
}

pub(super) fn select<'a>(ui: &mut Ui, db: &'a Db, selected: &mut Option<Id>) -> Option<Path<'a>> {
    let mut models = db.baselines.values().filter(|b| !crate::views::evaluation_tools::is_tool_model(db, &b.id)).filter(|b| {
        db.versions.values().any(|v| v.baseline_id.as_ref() == Some(&b.id))
    }).collect::<Vec<_>>();
    models.sort_by_key(|b| (b.created_at, &b.id));
    let mut model = selected.as_deref()
        .and_then(|id| rc_core::derive::baseline_of_version(db, id))
        .or_else(|| models.first().copied())?;
    let width = (ui.available_width() * 0.35).clamp(170., 400.);
    ui.label("模型");
    egui::ComboBox::from_id_salt("line_model")
        .width(width).truncate()
        .selected_text(baseline_title(db, &model.id))
        .show_ui(ui, |ui| {
            for b in models {
                if ui.selectable_label(model.id == b.id, baseline_title(db, &b.id)).clicked() {
                    model = b;
                }
            }
        });
    let branches = tips(db, &model.id);
    let mut tip = selected
        .as_ref()
        .and_then(|id| {
            branches.iter().copied().find(|v| &v.id == id).or_else(|| {
                branches.iter().copied().find(|v| {
                    Path::to(db, &v.id).nodes.iter().any(|n| &n.id == id)
                })
            })
        })
        .or_else(|| branches.first().copied())?;
    if branches.len() > 1 {
        ui.label("查看分支");
        egui::ComboBox::from_id_salt(("line_tip", &model.id))
            .width(width).truncate()
            .selected_text(version_title(db, &tip.id))
            .show_ui(ui, |ui| {
                for v in branches {
                    if ui.selectable_label(tip.id == v.id, version_title(db, &v.id)).clicked() {
                        tip = v;
                    }
                }
            });
    }
    *selected = Some(tip.id.clone());
    Some(Path::to(db, &tip.id))
}

fn difference(value: f64, parent: f64, unit: &str) -> Option<(f64, &str)> {
    let delta = (value - parent) * if unit == "fraction" { 100. } else { 1. };
    let label = if matches!(unit, "percent" | "fraction") {
        "个百分点"
    } else {
        unit
    };
    delta.is_finite().then_some((delta, label))
}

fn summary(ui: &mut Ui, v: &ModelVersion) {
    let useful = |s: &&str| !s.is_empty() && !matches!(*s, "界面派生版本" | "基线初版" | "初始版本");
    let mut notes = v
        .changes_summary
        .iter()
        .map(|s| s.trim())
        .filter(useful);
    let first = notes.next().unwrap_or_else(|| v.note.trim());
    if !useful(&first) {
        if v.parent_id.is_some() {
            ui.weak("尚未记录这次改了什么");
        }
        return;
    }
    ui.label(first);
    let additional = notes
        .chain(Some(v.note.trim()).filter(useful).filter(|s| *s != first))
        .collect::<Vec<_>>();
    if !additional.is_empty() {
        ui.collapsing(
            format!("更多改动与备注（{}）", additional.len()),
            |ui| {
                for text in additional {
                    ui.label(text);
                }
            },
        );
    }
}

pub(super) fn show(
    ui: &mut Ui,
    db: &Db,
    path: &Path<'_>,
    group: Option<&Group>,
) -> Option<JumpTarget> {
    let selected = &path.nodes.last()?.id;
    let (unit, direction) = group.map_or(("", ""), |g| (g.unit.as_str(), g.direction.as_str()));
    let p = Palette::from_ui(ui);
    let mut jump = None;
    let row_for = |id: &Id| group?.rows.iter().find(|row| &row.version_id == id);
    let value_for = |id: &Id| row_for(id).map(|row| row.mean).filter(|x| x.is_finite());
    let scale = Scale::new(unit, path.nodes.iter().filter_map(|v| value_for(&v.id)));
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("{} 个版本", path.nodes.iter().filter(|v| !crate::views::tree_names::is_model_root(db, &v.id)).count()));
        if group.is_some() {
            let hint = match direction {
                "higher" => "越高越好",
                "lower" => "越低越好",
                _ => "",
            };
            if !hint.is_empty() {
                badge(ui, hint, p.muted, p.bg);
            }
        }
    });
    if let Some(warning) = path.warning {
        warn_box(ui, warning);
    }
    if path.nodes.len() > 1 && group.is_some() {
        ui.weak("每次改进只与它所依据的版本比较。缺少同条件的结果时保留空缺。");
    }

    let trunk = ui.cursor().left() + 11.;
    let mut last_y = None;
    let line = Stroke::new(1.6, p.flow.gamma_multiply(0.45));
    for (i, v) in path.nodes.iter().copied().enumerate() {
        let current = &v.id == selected;
        let indent = 32;
        let parent = i.checked_sub(1).and_then(|index| path.nodes.get(index));
        ui.add_space(6.);
        let row = ui
            .push_id(("lineage", &v.id), |ui| {
                Frame::new()
                    .outer_margin(egui::Margin {
                        left: indent,
                        ..Default::default()
                    })
                    .fill(if current { p.flow_bg } else { p.panel })
                    .stroke(Stroke::new(1., if current { p.flow } else { p.line }))
                    .corner_radius(theme::CARD_RADIUS)
                    .inner_margin(13)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if current && path.nodes.len() > 1 {
                                badge(ui, if crate::views::tree_names::is_model_root(db, &v.id) { "模型" } else { "当前版本" }, p.flow, p.panel);
                            }
                            let text = theme::text(version_short(db, &v.id), theme::TITLE).strong();
                            if ui.link(text).on_hover_text("查看版本详情").clicked()
                            {
                                jump = destination(db, &v.id);
                            }
                            if v.created_at > 0 {
                                ui.small(rc_core::format_timestamp_ms(v.created_at));
                            }
                        });
                        summary(ui, v);
                        ui.horizontal_wrapped(|ui| {
                            let Some(value) = value_for(&v.id) else {
                                ui.weak("暂无同口径结果");
                                return;
                            };
                            let (bar, _) =
                                ui.allocate_exact_size(vec2(132., 8.), egui::Sense::hover());
                            scale.paint(ui, bar, value, if current { p.flow } else { p.muted });
                            ui.label(theme::text(value_text(value, unit), theme::TITLE).strong())
                                .on_hover_text(format!("原值 {value}"));
                            if let Some(r) = row_for(&v.id) {
                                ui.menu_button(format!("结果证据 · {} 次运行", r.run_count), |ui| {
                                    ui.set_max_width(410.);
                                    egui::ScrollArea::vertical().max_height(270.).show(ui, |ui| {
                                        for id in &r.eval_ids {
                                            if let Some((run, ev)) = db.find_eval(id) {
                                                let label = format!(
                                                    "{} · 随机{} · {}",
                                                    crate::views::experiment_scope::record_title(run).map(str::to_owned)
                                                        .unwrap_or_else(|| rc_core::format_timestamp_ms(run.started_at)),
                                                    crate::views::experiment_scope::seed_label(run),
                                                    value_text(ev.value, unit),
                                                );
                                                if ui.link(label).on_hover_text(id).clicked() {
                                                    jump = Some(JumpTarget::RunEval {
                                                        run_id: run.id.clone(),
                                                        eval_id: Some(id.clone()),
                                                    });
                                                    ui.close();
                                                }
                                            }
                                        }
                                    });
                                });
                            }
                            if let Some(base) = parent {
                                let Some(reference) = value_for(&base.id) else {
                                    ui.weak("父版本缺测");
                                    return;
                                };
                                if let Some((delta, delta_unit)) =
                                    difference(value, reference, unit)
                                {
                                    let color = match (direction, delta) {
                                        (_, 0.) => p.muted,
                                        ("higher", d) if d > 0. => p.ok,
                                        ("lower", d) if d < 0. => p.ok,
                                        ("higher" | "lower", _) => p.bad,
                                        _ => p.muted,
                                    };
                                    let change =
                                        format!("较父版 {}", change_text(delta, delta_unit));
                                    badge(ui, &change, color, color.gamma_multiply(0.10));
                                }
                            }
                        });
                    })
                    .response
                    .rect
            })
            .inner;
        let y = row.top() + 25.;
        if let Some(from) = last_y {
            ui.painter()
                .line_segment([pos2(trunk, from), pos2(trunk, y)], line);
        }
        let end = row.left() + f32::from(indent);
        ui.painter()
            .line_segment([pos2(trunk, y), pos2(end, y)], line);
        ui.painter().circle_filled(
            pos2(trunk, y),
            if current { 6. } else { 4. },
            if current { p.flow } else { p.muted },
        );
        last_y = Some(y);
    }

    jump
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line45_branch_selection_stays_in_model_and_preserves_evidence_gaps() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(temp.path(), "单模型").unwrap();
        let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let keys = |nodes: &[&ModelVersion]| nodes.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&tips(&db, "bl_dense")), ["mv_a2_abl", "mv_a1"]);
        assert_eq!(keys(&tips(&db, "bl_hybrid")), ["mv_b1"]);
        let (mut groups, _) = super::super::ranking::analyze(&db);
        groups[0].rows.retain(|r| r.version_id != "mv_a2");
        let mut selected = Some("mv_a2".to_owned());
        let out = egui::Context::default().run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1250., 1500.))),
                ..Default::default()
            },
            |ui| {
                let path = select(ui, &db, &mut selected).unwrap();
                assert_eq!(keys(&path.nodes), ["mv_a0", "mv_a2", "mv_a2_abl"]);
                assert!(path.measured_in(&groups[0]));
                assert!(show(ui, &db, &path, groups.first()).is_none());
            },
        );
        let text = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect::<Vec<_>>().join(" ");
        assert!(text.contains("结果证据") && text.contains("父版本缺测"));
        assert!(!text.contains("较父版") && !text.contains("HybridBM25"));
        db.versions.get_mut("mv_b1").unwrap().parent_id = Some("mv_a0".into());
        let isolated = Path::to(&db, "mv_b1");
        assert!(isolated.warning.is_some());
        assert_eq!(keys(&isolated.nodes), ["mv_b1"]);
    }

    #[test]
    fn tree_focus_lineage_preserves_unmeasured_parents_and_independent_roots() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(temp.path(), "模型版本线").unwrap();
        let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let path = Path::to(&db, "mv_a2");
        let keys = |nodes: &[&ModelVersion]| nodes.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&path.nodes), ["mv_a0", "mv_a2"]);
        assert_eq!(keys(&path.children(&db)), ["mv_a2_abl"]);
        assert_ne!(path.root(), Path::to(&db, "mv_b1").root());
        assert_eq!(difference(0.75, 0.5, "fraction"), Some((25., "个百分点")));
        assert_eq!(difference(90., 92., "percent"), Some((-2., "个百分点")));
        let ctx = egui::Context::default();
        let (groups, _) = super::super::ranking::analyze(&db);
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = show(ui, &db, &path, groups.first());
            let _ = show(ui, &db, &Path::to(&db, "mv_b1"), None);
        });
        db.versions.get_mut("mv_a0").unwrap().parent_id = Some("mv_a2".into());
        let cycle = Path::to(&db, "mv_a2");
        assert!(cycle.warning.is_some() && cycle.root().is_none());
        assert_eq!(keys(&cycle.children(&db)), ["mv_a2_abl"]);
        db.versions.get_mut("mv_a0").unwrap().parent_id = Some("mv_missing".into());
        assert!(Path::to(&db, "mv_a2").warning.is_some());
    }
}
