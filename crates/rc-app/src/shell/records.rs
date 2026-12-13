//! Read the live card selection only when the menu opens. The project tree
//! keeps its navigation anchor, so clearing a selection never clears a filter.
use super::*;
use crate::views::baselines::DrillLevel;

impl App {
    pub(super) fn records_menu(&self, ui: &mut Ui, db: &Db) -> Option<Go> {
        let jump =
            |menu: Relations, ui: &mut Ui, title: String| menu.scoped(ui, db, &title).map(Go::Jump);
        match self.page {
            Page::Metro => return self.reasoning.records(ui, db, &self.space_db).map(Go::Jump),
            Page::Domain | Page::Ideal | Page::Compare => {
                let mut ids = Vec::new();
                let mut selected = Vec::new();
                let label = match self.page {
                    Page::Compare => {
                        for canvas in [&self.compare.domain, &self.compare.ideal] {
                            ids.extend(canvas.layer_ids(db));
                            selected.extend(canvas.selected.clone());
                        }
                        "现状与目标"
                    }
                    page => {
                        ids = self.canvas.layer_ids(db);
                        selected = self.canvas.selected.clone();
                        page.name()
                    }
                };
                let graph = crate::views::reasoning::model::Graph::build(db);
                let title = if selected.is_empty() {
                    format!("整个画布 · {label}")
                } else if let [id] = &selected[..] {
                    format!("所选卡片 · {}", db.cards.get(id).map_or("", |c| &c.title))
                } else {
                    format!("所选卡片 · {} 张", selected.len())
                };
                let active = if selected.is_empty() { &ids } else { &selected };
                return jump(Relations::research_cards(db, &graph, active), ui, title);
            }
            Page::Baselines => {
                if let Some(id) = &self.baselines.selected_version {
                    if let DrillLevel::ComputeGraph {
                        graph_id,
                        lineage_id,
                    } = &self.baselines.drill
                    {
                        if let Some(op) = &self.baselines.selected_operator {
                            let label = db
                                .snapshot_of_version(id)
                                .and_then(|s| s.graphs.iter().find(|g| g.id == *graph_id))
                                .and_then(|g| g.nodes.iter().find(|n| n.id == *op))
                                .map_or(op, |n| &n.op);
                            return jump(
                                Relations::operator(db, id, lineage_id, graph_id, op),
                                ui,
                                format!("所选算子 · {label}"),
                            );
                        }
                        return jump(
                            Relations::component(db, id, lineage_id),
                            ui,
                            "整个画布 · 算子图".into(),
                        );
                    }
                    if let Some(lin) = &self.baselines.selected_lineage {
                        if let Some(c) = db
                            .snapshot_of_version(id)
                            .and_then(|s| s.components.iter().find(|c| c.lineage_id == *lin))
                        {
                            return jump(
                                Relations::component(db, id, lin),
                                ui,
                                format!("所选卡片 · {}", c.title),
                            );
                        }
                    }
                    let anchor = Focus::Version {
                        id: id.clone(),
                        lineage: None,
                    };
                    return jump(
                        Relations::for_menu(db, &self.space_db, &anchor),
                        ui,
                        format!(
                            "整个画布 · {}",
                            crate::views::tree_names::version_title(db, id)
                        ),
                    );
                }
            }
            Page::MethodMaps => {
                if let Some(id) = &self.method_maps.selected_map {
                    if let Some(map) = db.method_maps.get(id) {
                        let version = match &self.focus {
                            Some(Focus::Version { id, .. }) => Some(id.as_str()),
                            Some(Focus::Experiment(_) | Focus::Run { .. }) => {
                                self.choices.version.as_deref()
                            }
                            _ => None,
                        };
                        let node = map.nodes.iter().find(|n| {
                            Some(&n.id) == self.method_maps.selected_node.as_ref()
                                && n.parent_id == self.method_maps.current_parent
                        });
                        let title = if let Some(n) = node {
                            format!("所选卡片 · {}", n.title)
                        } else {
                            format!(
                                "整个画布 · {}",
                                crate::views::tree_names::map_title(db, map)
                            )
                        };
                        return jump(
                            Relations::flow(db, id, node.map(|n| &n.id), version),
                            ui,
                            title,
                        );
                    }
                }
            }
            Page::Experiments | Page::RunsCompare => {
                let e = match (&self.focus, self.page) {
                    (Some(Focus::Experiment(e)), Page::RunsCompare) => Some(e),
                    (Some(Focus::Version { lineage: None, .. }), Page::Experiments) => {
                        self.choices.experiment.as_ref()
                    }
                    _ => None,
                };
                if let Some(id) = e {
                    self.cards.results.records(ui,db,&self.space_db,id);
                    return None;
                }
            }
            _ => {}
        }
        if let Some(focus) = &self.focus {
            return Relations::for_menu(db, &self.space_db, focus).show(ui, db, focus, self.page);
        }
        ui.weak("暂无关联记录");
        None
    }
}
