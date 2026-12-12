//! One framework on the shelf. Navigation uses the existing editable diagram
//! and its original node identifiers, including when jumping to a nested step.
use super::{tree_names, JumpTarget};
use egui::{ComboBox, ScrollArea, Ui};
use rc_core::{
    card_library::{frameworks, Framework},
    Db, Id,
};

#[derive(Clone)]
pub(crate) struct Browser {
    key: Id,
    query: String,
    expanded: std::collections::BTreeSet<(Id, Id)>,
}

fn find<'a>(
    db: &'a Db,
    group: &'a Framework,
    query: &str,
) -> Vec<(&'a Id, &'a rc_core::MethodNode)> {
    let mut hits = vec![];
    let q = query.trim().to_lowercase();
    for map in &group.maps {
        let m = &db.method_maps[map];

        for n in &m.nodes {
            if q.is_empty() && n.parent_id.is_some() {
                continue;
            }
            if q.is_empty()
                || q.split_whitespace().all(|w| {
                    n.title.to_lowercase().contains(w) || n.summary.to_lowercase().contains(w)
                })
            {
                hits.push((map, n));
            }
        }
    }
    hits
}

impl Browser {
    pub(crate) fn new(key: Id, query: String) -> Self {
        Self {
            key,
            query,
            expanded: Default::default(),
        }
    }

    fn item(ui: &mut Ui, n: &rc_core::MethodNode, selected: bool) -> bool {
        let label = tree_names::component_name(&n.title);
        ui.add(egui::Button::selectable(selected, &label).truncate())
            .on_hover_text(if n.summary.is_empty() {
                label
            } else {
                format!("{label}\n{}", n.summary)
            })
            .clicked()
    }

    fn branch(
        &mut self,
        ui: &mut Ui,
        m: &rc_core::MethodMap,
        parent: Option<&Id>,
        selected: Option<&Id>,
        depth: usize,
    ) -> Option<Id> {
        let mut pick = None;
        for n in m.nodes.iter().filter(|n| n.parent_id.as_ref() == parent) {
            let key = (m.id.clone(), n.id.clone());
            let mut open = self.expanded.contains(&key);
            let children = m.nodes.iter().any(|c| c.parent_id.as_ref() == Some(&n.id));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.add_space((depth as f32 * 13.).min(84.));
                if children {
                    if ui
                        .add_sized(
                            [19., 24.],
                            egui::Button::new(if open { "▾" } else { "▸" }).frame(false),
                        )
                        .on_hover_text(if open {
                            "收起子模块"
                        } else {
                            "展开子模块"
                        })
                        .clicked()
                    {
                        if open {
                            self.expanded.remove(&key);
                        } else {
                            self.expanded.insert(key);
                        }
                        open = !open;
                    }
                } else {
                    ui.add_space(21.);
                }
                if Self::item(ui, n, selected == Some(&n.id)) {
                    pick = Some(n.id.clone());
                }
            });
            if open && children && depth < m.nodes.len().min(64) {
                if let Some(child) = self.branch(ui, m, Some(&n.id), selected, depth + 1) {
                    pick = Some(child);
                }
            }
        }
        pick
    }

    pub(crate) fn sidebar(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        space: &Db,
        current: &Id,
        selected: Option<&Id>,
    ) -> Option<(Id, Id)> {
        let groups = frameworks(db, space);
        let group = groups.get(&self.key).filter(|g| g.maps.contains(current))?;
        let mut choice = None;
        let map = &db.method_maps[current];
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.strong("框架目录");
            if self.query.trim().is_empty() {
                ui.weak(format!(
                    "{} 个顶层模块",
                    map.nodes.iter().filter(|n| n.parent_id.is_none()).count()
                ));
                if self.expanded.iter().any(|(m, _)| m == current) && ui.link("收起").clicked() {
                    self.expanded.retain(|(m, _)| m != current);
                }
            }
        });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let has = !self.query.is_empty();
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width((ui.available_width() - if has { 42. } else { 8. }).max(65.))
                    .hint_text("搜索所有版本的模块与步骤"),
            );
            if has && ui.small_button("×").clicked() {
                self.query.clear();
            }
        });
        ui.add_space(6.);
        let available = (ui.available_height() - 89.).max(70.);
        ScrollArea::vertical()
            .id_salt(("framework_outline", &self.key, current, self.query.clone()))
            .max_height(available)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                if self.query.trim().is_empty() {
                    if let Some(node) = self.branch(ui, map, None, selected, 0) {
                        choice = Some((current.clone(), node));
                    }
                    if map.nodes.is_empty() {
                        ui.weak("暂无模块");
                    }
                } else {
                    let hits = find(db, group, &self.query);
                    if hits.is_empty() {
                        ui.weak("没有匹配的模块");
                    } else {
                        ui.weak(format!("匹配模块 · {}", hits.len()));
                    }
                    let mut previous = None;
                    for (mid, n) in hits {
                        if previous != Some(mid) {
                            ui.add_space(5.);
                            ui.strong(tree_names::map_title(db, &db.method_maps[mid]));
                            previous = Some(mid);
                        }
                        if Self::item(ui, n, mid == current && selected == Some(&n.id)) {
                            choice = Some((mid.clone(), n.id.clone()));
                        }
                    }
                }
            });
        choice
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        space: &Db,
        current: &Id,
    ) -> Option<JumpTarget> {
        let groups = frameworks(db, space);
        let group = groups.get(&self.key).filter(|f| f.maps.contains(current))?;
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() * 0.32).min(320.);
            ui.scope(|ui| {
                ui.set_max_width(width);
                ui.add(egui::Label::new(egui::RichText::new(&group.title).strong()).truncate())
                    .on_hover_text(&group.title);
            });
            let m = &db.method_maps[current];
            let title = tree_names::map_title(db, m);
            if group.maps.len() > 1 {
                ComboBox::from_id_salt("framework_diagram")
                    .width(186.)
                    .height(356.)
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        ui.weak(format!("切换流程图  ·  {} 张", group.maps.len()));
                        for id in &group.maps {
                            let title = tree_names::map_title(db, &db.method_maps[id]);
                            if ui.selectable_label(id == current, title).clicked() {
                                action = Some(JumpTarget::MethodNode {
                                    map_id: id.clone(),
                                    node_id: String::new(),
                                });
                            }
                        }
                    });
            } else if group.title != title {
                ui.label(title);
            }
            if let Some(v) = m
                .version_id
                .as_ref()
                .and_then(|id| db.versions.get(id))
                .filter(|v| db.snapshot_of_version(&v.id).is_some())
            {
                if ui
                    .button("实现架构")
                    .on_hover_text("查看当前版本的组件与源码")
                    .clicked()
                {
                    action = Some(JumpTarget::BaselineComponent {
                        baseline_id: v.baseline_id.clone().unwrap_or_default(),
                        version_id: v.id.clone(),
                        lineage_id: None,
                    });
                }
            }
        });
        ui.add_space(4.);
        action
    }
}
