//! Render the groups returned by rc-core. No graph traversal in a menu.
use super::*;
use rc_core::card_library::relations::{usage, Usage};

pub(crate) trait RelationsUi {
    fn show(&self, ui: &mut Ui, db: &Db, focus: &Focus, page: Page) -> Option<Go>;
    fn experiment_target(&self, db: &Db, e: &Id) -> Option<Jump>;
    fn scoped(&self, ui: &mut Ui, db: &Db, title: &str) -> Option<Jump>;
    fn flow_target(&self, mid: &Id, node: &str) -> Jump;
}
impl RelationsUi for Relations {
    fn show(&self, ui: &mut Ui, db: &Db, focus: &Focus, _page: Page) -> Option<Go> {
        let (kind, name) = focus.label(db);
        self.scoped(ui, db, &format!("{kind} · {name}"))
            .map(Go::Jump)
    }

    fn experiment_target(&self, db: &Db, e: &Id) -> Option<Jump> {
        if !self.experiments.contains_key(e) || !db.experiments.contains_key(e) {
            return None;
        }
        if let Some(v) = &self.primary_version {
            crate::views::cards::participation(db, v, e)?;
            return Some(Jump::VersionExperiment {
                version: v.clone(),
                experiment: e.clone(),
            });
        }
        Some(Jump::ExperimentResults(e.clone()))
    }

    fn flow_target(&self, mid: &Id, node: &str) -> Jump {
        match &self.primary_version {
            Some(v) if node.is_empty() => Jump::VersionMap {
                version: v.clone(),
                map: mid.clone(),
            },
            Some(v) => Jump::VersionStep {
                version: v.clone(),
                map: mid.clone(),
                node: node.into(),
            },
            None => Jump::MethodNode {
                map_id: mid.clone(),
                node_id: node.into(),
            },
        }
    }

    fn scoped(&self, ui: &mut Ui, db: &Db, title: &str) -> Option<Jump> {
        ui.set_width(248.);
        ui.spacing_mut().item_spacing.y = 4.;
        ui.spacing_mut().button_padding = egui::vec2(8., 5.);
        ui.add(egui::Label::new(egui::RichText::new(title).small().weak()).truncate())
            .on_hover_text(title);
        ui.separator();
        let mut go = None;
        let mut count = 0;
        let mut group = |name: &str, rows: Vec<(String, Jump)>| {
            if rows.is_empty() {
                return;
            }
            count += rows.len();
            ui.menu_button(format!("{name} · {}", rows.len()), |ui| {
                ui.set_width(374.);
                egui::ScrollArea::vertical()
                    .id_salt(name)
                    .max_height(335.)
                    .show(ui, |ui| {
                        for (name, dest) in rows {
                            if ui.add(egui::Button::new(&name).wrap()).clicked() {
                                go = Some(dest);
                                ui.close();
                            }
                        }
                    });
            });
        };
        let mut experiments = Vec::new();
        let mut plans = Vec::new();
        let mut references = Vec::new();
        for eid in self.experiments.keys() {
            let Some(j) = self.experiment_target(db, eid) else {
                continue;
            };
            let rank = self
                .primary_version
                .as_ref()
                .and_then(|v| usage(db, v, eid));
            let items = match rank {
                Some(Usage::Reference) => &mut references,
                Some(Usage::Planned) => &mut plans,
                _ => &mut experiments,
            };
            items.push((db.experiments[eid].seq, experiment_name(db, eid), j));
        }
        for (name, mut items) in [
            ("关联实验", experiments),
            ("仅供参考", references),
            ("仅计划", plans),
        ] {
            items.sort_by_key(|row| row.0);
            group(
                name,
                items
                    .into_iter()
                    .map(|(_, title, jump)| (title, jump))
                    .collect(),
            );
        }
        group(
            "研究记录",
            self.research
                .keys()
                .filter_map(|id| {
                    let (kind, name, jump) = research_item(db, id)?;
                    let jump = if db.cards.contains_key(id) {
                        Jump::DomainCard(id.clone())
                    } else {
                        jump
                    };
                    Some((format!("{kind} · {name}"), jump))
                })
                .collect(),
        );
        let mut evidence = Vec::new();
        for id in &self.comparisons {
            if let Some(c) = db.comparisons.get(id) {
                evidence.push((
                    format!("比较 · {}", c.title),
                    Jump::CompareWindows(vec![id.clone()]),
                ));
            }
        }
        for rid in &self.runs {
            let Some(r) = db.runs.get(rid) else { continue };
            let heading = crate::views::tree_names::version_caption(db, &r.version_id);
            if self.whole_runs.contains(rid)
                || !r
                    .evals
                    .iter()
                    .any(|e| self.evaluations.contains(&e.eval_id))
            {
                evidence.push((
                    format!(
                        "运行 · {}",
                        crate::views::experiment_scope::run_summary(db, r)
                    ),
                    Jump::RunEval {
                        run_id: rid.clone(),
                        eval_id: None,
                    },
                ));
            }
            for ev in r
                .evals
                .iter()
                .filter(|e| self.evaluations.contains(&e.eval_id))
            {
                let label = format!(
                    "{} · {}   {}",
                    heading,
                    crate::views::cards::condition(db, ev),
                    crate::views::cards::raw_value(db, ev)
                );
                evidence.push((
                    label,
                    Jump::RunEval {
                        run_id: rid.clone(),
                        eval_id: Some(ev.eval_id.clone()),
                    },
                ));
            }
        }
        group("原始证据", evidence);
        group(
            "模型与版本",
            self.versions
                .iter()
                .filter_map(|(id, why)| {
                    Some((
                        format!("{} · {}", why[0], version_name(db, id)),
                        destination(db, id)?,
                    ))
                })
                .collect(),
        );
        let mut structure = Vec::new();
        for id in &self.maps {
            if let Some(m) = db.method_maps.get(id) {
                structure.push((
                    format!("流程 · {}", crate::views::tree_names::map_title(db, m)),
                    self.flow_target(id, ""),
                ));
            }
        }
        for ((vid, lin), why) in &self.components {
            if let Some(name) = component_title(db, vid, lin) {
                structure.push((
                    format!("{why} · {name}"),
                    Jump::BaselineComponent {
                        baseline_id: db
                            .versions
                            .get(vid)
                            .and_then(|v| v.baseline_id.clone())
                            .unwrap_or_default(),
                        version_id: vid.clone(),
                        lineage_id: Some(lin.clone()),
                    },
                ));
            }
        }
        for (mid, nid) in &self.nodes {
            if let Some(n) = db
                .method_maps
                .get(mid)
                .and_then(|m| m.nodes.iter().find(|n| n.id == *nid))
            {
                structure.push((format!("步骤 · {}", n.title), self.flow_target(mid, nid)));
            }
        }
        group("方法与组件", structure);
        let mut other = self
            .other
            .iter()
            .map(|(id, n)| {
                let jump = if let Some(e) = &n.issue_experiment {
                    self.primary_version.as_ref().map_or_else(
                        || Jump::ExperimentErrors(e.clone()),
                        |v| Jump::VersionErrors {
                            version: v.clone(),
                            experiment: e.clone(),
                        },
                    )
                } else if db.decisions.contains_key(id) || db.revisions.contains_key(id) {
                    Jump::Revision(id.clone())
                } else if n.kind == rc_core::Kind::Paper {
                    Jump::Paper(id.clone())
                } else if let Some(c) = db.run_contexts.get(id) {
                    Jump::RunContext(c.run_id.clone())
                } else {
                    destination(db, id).unwrap_or_else(|| Jump::LibraryCard(id.clone()))
                };
                (format!("{} · {}", n.label, n.title), jump)
            })
            .collect::<Vec<_>>();
        other.sort_by(|a, b| a.0.cmp(&b.0));
        group("其他卡片", other);
        if count == 0 {
            ui.weak("暂无关联记录");
        }
        go
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::card_library::CardLibrary as Graph;
    fn demo() -> Db {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(dir.path(), "关联记录").unwrap();
        rc_core::workspace::create_demo(&space).unwrap().1
    }

    #[test]
    fn one_card_does_not_inherit_its_neighbours_other_links() {
        let db = demo();
        let graph = Graph::build(&db);
        let records = Relations::research_cards(&db, &graph, &["h_sol_1".into()]);
        assert!(records.experiments.contains_key("exp_verify"));
        assert!(records.research.contains_key("q_sci_1"));
        assert!(!records.research.contains_key("gap_boundaries"));
        assert!(records.runs.is_empty() && records.comparisons.is_empty());
        let whole = Relations::research_cards(
            &db,
            &graph,
            &["h_sol_1".into(), "q_sci_1".into(), "exp_verify".into()],
        );
        assert!(whole.research.contains_key("gap_boundaries"));
        assert!(whole.runs.contains("run_a2"));
    }

    #[test]
    fn result_card_keeps_only_cited_evaluations() {
        let db = demo();
        let card = Relations::results(&db, &["cmp_budget".into()], Some("exp_distinguish"));
        assert_eq!(
            card.evaluations,
            db.comparisons["cmp_budget"].eval_ids().cloned().collect()
        );
        assert_eq!(card.experiment_ids(), ["exp_distinguish"]);
        assert!(!card.comparisons.contains(&"cmp_full".into()));
        let record = Relations::results(&db, &["eval_a2_lat".into()], Some("exp_verify"));
        assert_eq!(record.evaluations.len(), 1);
        assert!(!record.research.contains_key("vd_sol_b"));
        assert!(record.research.contains_key("vd_sol_a"));
    }

    #[test]
    fn step_and_component_do_not_import_every_run_of_the_model_version() {
        let db = demo();
        let lin = "lin_a_ret".to_owned();
        let version = "mv_a0".to_owned();
        let component = Relations::component(&db, &version, &lin);
        assert!(!component.experiments.contains_key("exp_verify"));
        assert!(component.research.contains_key("h_cause_budget"));
        assert!(!component.research.contains_key("h_cause_boundary"));
        let map = &db.method_maps["mm_retrieval_flow"];
        let step = Relations::step(&db, &map.id, &"mn_retrieve".into());
        assert!(step.runs.is_empty());
        assert!(step.comparisons.is_empty());
        assert!(!step.nodes.iter().any(|(_, n)| n == "mn_retrieve"));
    }
}
