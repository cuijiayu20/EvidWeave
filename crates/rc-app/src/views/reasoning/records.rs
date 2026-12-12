//! Only an explicit request to inspect a group opens its contents.
use super::*;
use rc_core::card_library::Location;

impl Canvas {
    pub(super) fn open(&self, db: &Db, graph: &Graph, id: &str) -> Option<JumpTarget> {
        if let Some(eid) = graph.issue_cards.get(id) {
            return Some(JumpTarget::ExperimentErrors(eid.clone()));
        }
        if let Some(group) = graph.frameworks.get(id) {
            return Some(JumpTarget::MethodFramework {
                framework: id.to_owned(),
                map: group.main.clone(),
                query: self
                    .query
                    .split_whitespace()
                    .filter(|word| {
                        let q = word.to_lowercase();
                        !group.title.to_lowercase().contains(&q)
                            && group.maps.iter().any(|mid| {
                                db.method_maps[mid].nodes.iter().any(|n| {
                                    n.title.to_lowercase().contains(&q)
                                        || n.summary.to_lowercase().contains(&q)
                                })
                            })
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            });
        }
        match graph.locations.get(id) {
            Some(Location::Step { map, node }) => {
                return Some(JumpTarget::MethodNode {
                    map_id: map.clone(),
                    node_id: node.clone(),
                })
            }
            Some(Location::Component { versions }) => {
                if let [version] = versions.as_slice() {
                    return implementation(db, version, id);
                }
                self.preview.replace(Some(id.into()));
                return None;
            }
            Some(Location::Eval { run }) => {
                return Some(JumpTarget::RunEval {
                    run_id: run.clone(),
                    eval_id: Some(id.into()),
                })
            }
            None => {}
        }
        if db.cards.contains_key(id) {
            return Some(JumpTarget::DomainCard(id.into()));
        }
        if db.revisions.contains_key(id) || db.decisions.contains_key(id) {
            return Some(JumpTarget::Revision(id.into()));
        }
        if let Some(c) = db.run_contexts.get(id) {
            return Some(JumpTarget::RunContext(c.run_id.clone()));
        }
        if db.comparisons.contains_key(id) {
            return Some(JumpTarget::CompareWindows(vec![id.into()]));
        }
        if let Some(jump) = super::super::tree_focus::destination(db, id) {
            return Some(jump);
        }
        // Some references (a source excerpt, a data slice, a formula…) have no editor.
        self.preview.replace(Some(id.into()));
        None
    }

    pub(super) fn details_popup(&mut self, ui: &Ui, graph: &Graph, db: &Db) -> Option<JumpTarget> {
        let id = self.preview.borrow().clone()?;
        let Some(n) = graph.nodes.get(&id) else {
            self.preview.take();
            return None;
        };
        let mut jump = None;
        let mut close = false;
        let mut follow = false;
        let response =
            theme::modal(ui.ctx(), ui.scope_id().with("card_content")).show(ui.ctx(), |ui| {
                theme::dialog_body(ui, 480.);
                ui.weak(n.label);
                egui::ScrollArea::vertical()
                    .max_height(theme::dialog_height(ui.ctx(), 180.))
                    .show(ui, |ui| {
                        ui.strong(theme::text(library::title(n), 17.));
                        if !n.body.is_empty() {
                            ui.label(&n.body);
                        }
                        if !n.meta.is_empty() {
                            ui.weak(&n.meta);
                        }
                        if let Some(Location::Component { versions }) = graph.locations.get(&id) {
                            ui.separator();
                            ui.strong("查看当时的实现");
                            for v in versions {
                                let Some(part) = db
                                    .snapshot_of_version(v)
                                    .and_then(|s| s.components.iter().find(|c| c.lineage_id == id))
                                else {
                                    continue;
                                };
                                let mut name = rc_core::card_library::version_name(db, v);
                                if part.title != n.title {
                                    name.push_str(&format!("  ·  {}", part.title));
                                }
                                if ui.button(name).clicked() {
                                    jump = implementation(db, v, &id);
                                    close = true;
                                }
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    close |= ui.button("关闭").clicked();
                    if id != self.center && ui.link("以此为中心").clicked() {
                        follow = true;
                    }
                });
            });
        if follow {
            self.explore(&id);
        }
        if close || follow || response.should_close() {
            self.preview.take();
        }
        jump
    }

    pub fn records(&self, ui: &mut Ui, db: &Db, space: &Db) -> Option<JumpTarget> {
        let graph = self
            .index
            .as_ref()
            .filter(|(pass, _)| *pass == ui.ctx().cumulative_pass_nr())
            .map(|(_, g)| g.clone())
            .unwrap_or_else(|| Rc::new(Graph::build_in(db, space)));
        let (anchors, title) =
            if let Some(n) = graph.nodes.get(&self.selected).filter(|_| self.picked) {
                (
                    BTreeSet::from([self.selected.clone()]),
                    format!("所选卡片 · {}", library::title(n)),
                )
            } else {
                (self.members(&graph), "整个画布 · 推理".into())
            };
        let version = self.picked.then_some(&self.selected).filter(|v|db.versions.contains_key(*v));
        let related = super::super::tree_focus::neighbours(&graph,&anchors,version.map(String::as_str));
        let members = self.members(&graph);
        ui.set_width(240.);
        ui.add(egui::Label::new(egui::RichText::new(&title).small().weak()).truncate())
            .on_hover_text(title);
        ui.separator();
        if related.is_empty() {
            ui.weak("暂无关联记录");
            return None;
        }
        let mut jump = None;
        let ids = graph.ordered();
        egui::ScrollArea::vertical()
            .max_height(380.)
            .show(ui, |ui| {
                for &kind in TYPES {
                    // A related version diagram or step is still addressable, but
                    // neither contributes to the number of whole frameworks.
                    let kinds: &[&str] = if kind == Kind::MethodMap {
                        &["方法", "流程图", "流程步骤"]
                    } else {
                        &[category(kind)]
                    };
                    for &section in kinds {
                        let group = ids
                            .iter()
                            .copied()
                            .filter(|id| related.contains(*id) && graph.nodes[*id].kind == kind)
                            .filter(|id| {
                                kind != Kind::MethodMap
                                    || section
                                        == if graph.frameworks.contains_key(*id) {
                                            "方法"
                                        } else if db.method_maps.contains_key(*id) {
                                            "流程图"
                                        } else {
                                            "流程步骤"
                                        }
                            })
                            .collect::<Vec<_>>();
                        if group.is_empty() {
                            continue;
                        }
                        let name = match kind {
                            Kind::Experiment => "关联实验",
                            Kind::Run => "原始证据",
                            _ => section,
                        };
                        ui.menu_button(format!("{name} · {}", group.len()), |ui| {
                            ui.set_width(324.);
                            egui::ScrollArea::vertical()
                                .max_height(308.)
                                .show(ui, |ui| {
                                    for id in &group {
                                        let n = &graph.nodes[*id];
                                        let title = library::title(n);
                                        let text = if matches!(
                                            graph.locations.get(*id),
                                            Some(Location::Eval { .. })
                                        ) {
                                            format!("{title}  ·  {}", n.body)
                                        } else if matches!(
                                            graph.locations.get(*id),
                                            Some(Location::Step { .. })
                                        ) {
                                            format!("{}  ·  {title}", n.meta)
                                        } else {
                                            title.to_owned()
                                        };
                                        ui.horizontal_top(|ui| {
                                            let here = members.contains(*id);
                                            let action = if here { "定位" } else { "加入" };
                                            let hint = if here {
                                                "在当前画布上选中这张卡"
                                            } else {
                                                "放到当前画布，保留原有记录和关系"
                                            };
                                            if ui.small_button(action).on_hover_text(hint).clicked()
                                            {
                                                self.pending.set(Some((*id).clone()));
                                                ui.close();
                                                ui.ctx().request_repaint();
                                            }
                                            if ui
                                                .add(egui::Button::new(&text).truncate())
                                                .on_hover_text(&text)
                                                .clicked()
                                            {
                                                jump = match version {
                                                    Some(v) if db.experiments.contains_key(*id) =>
                                                        Some(JumpTarget::VersionExperiment{version:v.clone(),experiment:(*id).clone()}),
                                                    Some(v) if db.method_maps.contains_key(*id) =>
                                                        Some(JumpTarget::VersionMap{version:v.clone(),map:(*id).clone()}),
                                                    _=>self.open(db,&graph,id),
                                                };
                                                ui.close();
                                            }
                                        });
                                    }
                                });
                        });
                    }
                }
            });
        jump
    }
}

fn implementation(db: &Db, version: &str, id: &str) -> Option<JumpTarget> {
    Some(JumpTarget::BaselineComponent {
        version_id: version.into(),
        lineage_id: Some(id.into()),
        baseline_id: db
            .versions
            .get(version)?
            .baseline_id
            .clone()
            .unwrap_or_default(),
    })
}
