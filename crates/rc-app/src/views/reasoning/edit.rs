//! Presentation and transient picker state for a research card draft.
use super::*;
use rc_core::card_library::draft::CardDraft;
pub(super) use rc_core::card_library::{can_link, candidate, Pair};

#[derive(Default)]
pub(super) struct Draft {
    card: CardDraft,
    error: String,
    filter: library::Filter,
}

impl Draft {
    pub fn link(id: &str) -> Self {
        Self {
            card: CardDraft::link(id),
            ..Default::default()
        }
    }

    fn new(kind: Kind, source: &str, graph: &Graph) -> Self {
        Self {
            card: CardDraft::new(kind, source, graph),
            ..Default::default()
        }
    }

    fn fields(&mut self, ui: &mut Ui, graph: &Graph, db: &Db, members: &BTreeSet<Id>) {
        let source = graph.nodes.get(&self.card.source);
        if let Some(k) = self.card.create {
            ui.heading(format!("新建{}", name(k)));
            if let Some(n) = source {
                if k == Kind::Prediction {
                    ui.label(format!("对应假设  {}", library::title(n)));
                } else if let Some(pair) = Pair::for_new(db, &self.card.source, n.kind, k) {
                    ui.checkbox(
                        &mut self.card.attached,
                        format!("连线 · {}", pair.caption(n.label, name(k))),
                    );
                    ui.add(egui::Label::new(library::title(n)).truncate())
                        .on_hover_text(library::title(n));
                }
            }
            ui.add(
                egui::TextEdit::multiline(&mut self.card.title)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text(name(k)),
            );
            let hint = match k {
                Kind::Observation => "出处（可稍后补充）",
                Kind::Phenomenon | Kind::Prediction => "适用条件（可选）",
                Kind::Solution => "实现原理（可选）",
                _ => "",
            };
            if !hint.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut self.card.note)
                        .desired_width(f32::INFINITY)
                        .hint_text(hint),
                );
            }
            if k == Kind::Prediction {
                ui.checkbox(&mut self.card.retrospective, "看到实验结果后补记");
            }
        } else {
            ui.heading("连接已有卡片");
            let Some(n) = source else {
                ui.weak("原卡片已不存在");
                return;
            };
            ui.label(theme::text(library::title(n), 15.).strong());
            let mut choices: Vec<_> = graph
                .ordered()
                .into_iter()
                .filter(|id| candidate(db, graph, &self.card.source, id).is_some())
                .collect();
            choices.sort_by_key(|id| !members.contains(*id));
            let before = self.filter;
            let mut changed = false;
            ui.horizontal(|ui| {
                self.filter.menu(ui, graph, &choices, 132.);
                changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.card.title)
                            .hint_text("搜索卡片")
                            .desired_width(ui.available_width()),
                    )
                    .changed();
            });
            if before != self.filter || changed {
                self.card.target.clear();
            }
            let query = self.card.title.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(theme::dialog_height(ui.ctx(), 364.).min(255.))
                .id_salt(("link_choices", self.filter, &query))
                .show(ui, |ui| {
                    let mut group = None;
                    for id in choices {
                        let other = &graph.nodes[id];
                        if !self.filter.matches(graph, id, &query) {
                            continue;
                        }
                        let here = members.contains(id);
                        if group != Some(here) {
                            ui.weak(if here { "当前画布" } else { "卡片库" });
                            group = Some(here);
                        }
                        ui.horizontal_top(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(vec2(68., 22.), egui::Sense::hover());
                            library::badge(ui.painter(), r.min, other, &Palette::from_ui(ui), 1.);
                            if ui
                                .selectable_label(self.card.target == *id, library::title(other))
                                .clicked()
                            {
                                self.card.target = id.clone();
                            }
                        });
                    }
                    if group.is_none() {
                        ui.weak("没有可选择的卡片。已连接的卡片不会重复列出。");
                    }
                });
            if let Some(target) = graph.nodes.get(&self.card.target) {
                ui.separator();
                ui.label(format!("已选  {}", library::title(target)));
                if let Some(pair) = candidate(db, graph, &self.card.source, &self.card.target) {
                    ui.weak(pair.caption(n.label, target.label));
                }
            }
        }
    }
}

fn name(k: Kind) -> &'static str {
    match k {
        Kind::Question => "探索问题",
        Kind::Hypothesis => "成因假设",
        Kind::Phenomenon => "实验现象",
        _ => category(k),
    }
}

impl Canvas {
    pub(crate) fn has_draft(&self) -> bool {
        self.draft.is_some()
    }
    pub(crate) fn edit_on_board(
        &mut self,
        ui: &mut Ui,
        graph: &Graph,
        members: BTreeSet<Id>,
        db: &mut Db,
        submit: &mut Submit,
    ) -> Result<Option<Id>, String> {
        self.show_editor(ui, graph, db, submit, members)?;
        Ok(self.pending.take())
    }
    pub(crate) fn research_menu(&mut self, ui: &mut Ui, graph: &Graph, source: &str) {
        self.selected = source.to_owned();
        self.create_menu(ui, graph);
        if graph.nodes.get(source).is_some_and(|n| can_link(n.kind))
            && ui
                .button("登记研究关系…")
                .on_hover_text("在研究记录中保存假设、实验证据等正式关系")
                .clicked()
        {
            self.draft = Some(Draft::link(source));
            ui.close();
        }
    }
    pub(super) fn create_menu(&mut self, ui: &mut Ui, graph: &Graph) {
        ui.menu_button("＋ 新建卡片 ▾", |ui| {
            let current = graph.nodes.get(&self.selected).map(|n| n.kind);
            for k in [
                Kind::Question,
                Kind::Phenomenon,
                Kind::Hypothesis,
                Kind::Prediction,
                Kind::Solution,
                Kind::Observation,
            ] {
                if k == Kind::Prediction && current != Some(Kind::Hypothesis) {
                    continue;
                }
                if ui.button(name(k)).clicked() {
                    self.draft = Some(Draft::new(k, &self.selected, graph));
                    ui.close();
                }
            }
        });
    }

    pub(super) fn editor(
        &mut self,
        ui: &mut Ui,
        graph: &Graph,
        db: &mut Db,
        submit: &mut Submit,
    ) -> Result<(), String> {
        if self.draft.is_none() {
            return Ok(());
        }
        self.show_editor(ui, graph, db, submit, self.members(graph))
    }
    fn show_editor(
        &mut self,
        ui: &mut Ui,
        graph: &Graph,
        db: &mut Db,
        submit: &mut Submit,
        members: BTreeSet<Id>,
    ) -> Result<(), String> {
        if self.draft.is_none() {
            return Ok(());
        }
        let d = self.draft.as_mut().unwrap();
        let mut save = false;
        let mut cancel = false;
        let response =
            theme::modal(ui.ctx(), ui.scope_id().with("reason_edit")).show(ui.ctx(), |ui| {
                theme::dialog_body(ui, 480.);
                egui::ScrollArea::vertical()
                    .max_height(theme::dialog_height(ui.ctx(), 160.))
                    .show(ui, |ui| {
                        d.fields(ui, graph, db, &members);
                        if !d.error.is_empty() {
                            ui.colored_label(Palette::from_ui(ui).bad, &d.error);
                        }
                    });
                ui.horizontal(|ui| {
                    cancel = ui.button("取消").clicked();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (ready, caption) = if d.card.create.is_some() {
                            (!d.card.title.trim().is_empty(), "保存卡片")
                        } else {
                            (!d.card.target.is_empty(), "确认连线")
                        };
                        save = ui.add_enabled(ready, egui::Button::new(caption)).clicked();
                    });
                });
            });
        if save {
            match d.card.command(db, graph) {
                Ok((id, cmd)) => {
                    submit(db, cmd)?;
                    self.pending.set(Some(if d.card.create.is_some() {
                        id
                    } else {
                        d.card.target.clone()
                    }));
                    self.show_lines |= d.card.create.is_none() || d.card.attached;
                    self.draft = None;
                    ui.ctx().request_repaint();
                }
                Err(message) => d.error = message,
            }
        } else if cancel || response.should_close() {
            self.draft = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use rc_core::{workspace, Role, Store};

    #[test]
    fn saving_card_and_connection_is_one_undoable_change() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "推理").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let graph = Graph::build(&db);
        let mut history = History::default();
        let before = db.links.clone();
        let mut draft = Draft::new(Kind::Hypothesis, "q_sci_1", &graph);
        assert!(draft.card.command(&db, &graph).is_err());
        draft.card.title = "更长窗口可能减少跨段截断".into();
        let (id, cmd) = draft.card.command(&db, &graph).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        let (saved, _) = store.load().unwrap();
        assert!(saved.hypotheses.contains_key(&id));
        assert!(saved.links.find(&id, Role::Addresses, "q_sci_1").is_some());
        assert!(candidate(&saved, &Graph::build(&saved), &id, "q_sci_1").is_none());
        history.step(false, &store, &mut db).unwrap();
        assert!(!db.hypotheses.contains_key(&id));
        assert_eq!(db.links, before);
        history.step(true, &store, &mut db).unwrap();
        assert!(Graph::build(&db)
            .edges
            .contains_key(&("q_sci_1".into(), id)));
    }

    #[test]
    fn observation_uses_explicit_owner_and_never_implies_a_verdict() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "观察").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let mut history = History::default();
        let before = db.verdicts.clone();
        let graph = Graph::build(&db);
        let mut draft = Draft::new(Kind::Observation, "exp_verify", &graph);
        draft.card.title = "仅记录现象".into();
        let (id, cmd) = draft.card.command(&db, &graph).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        let g = Graph::build(&db);
        assert_eq!(db.observations[&id].experiment_ids, ["exp_verify"]);
        assert!(candidate(&db, &g, &id, "exp_verify").is_none());
        assert!(candidate(&db, &g, &id, "h_sol_1").is_none());
        let mut link = Draft::link("exp_distinguish");
        link.card.target = id.clone();
        let (_, cmd) = link.card.command(&db, &g).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        assert_eq!(Graph::build(&db).sides(&id)[0].len(), 2);
        assert_eq!(db.verdicts, before);
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.observations[&id].experiment_ids, ["exp_verify"]);
    }
}
