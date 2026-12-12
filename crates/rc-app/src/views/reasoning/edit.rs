//! All graph edits use the same typed relations and undo history as the record editors.
use super::*;
use crate::history::{Change, Command};
use rc_core::{
    new_id, now_ms, Hypothesis, HypothesisKind, HypothesisOrigin, Layer, Link, NoveltyKind,
    Observation, Phenomenon, PhenomenonLevel, Prediction, Question, QuestionKind, Role, Solution,
};

pub(super) use rc_core::card_library::{can_link, candidate, Pair, Relation};

fn connect(db: &Db, from: &str, to: &str, role: Role) -> Result<Change, String> {
    let mut after = db.links.clone();
    if !after
        .insert_checked(Link::new(from, role, to), Layer::Project)
        .map_err(|e| e.to_string())?
    {
        return Err("这两张卡片已经关联。".into());
    }
    Ok(Change::Links {
        before: db.links.clone(),
        after,
    })
}

#[derive(Default)]
pub(super) struct Draft {
    source: Id,
    target: Id,
    create: Option<Kind>,
    title: String,
    note: String,
    attached: bool,
    retrospective: bool,
    error: String,
    filter: library::Filter,
}

impl Draft {
    pub fn link(id: &str) -> Self {
        Self {
            source: id.into(),
            ..Default::default()
        }
    }

    fn new(kind: Kind, source: &str, graph: &Graph) -> Self {
        let attached = graph
            .nodes
            .get(source)
            .is_some_and(|s| kind == Kind::Prediction || Pair::between(s.kind, kind).is_some());
        Self {
            source: source.into(),
            create: Some(kind),
            attached,
            ..Default::default()
        }
    }

    fn command(&self, db: &Db, graph: &Graph) -> Result<(Id, Command), String> {
        let a = &self.source;
        let Some(k) = self.create else {
            let b = &self.target;
            let pair = candidate(db, graph, a, b).ok_or("请重新选择要连接的卡片。")?;
            let (from, to) = pair.ends(a, b);
            let change = match pair.relation {
                Relation::Link(role) => connect(db, from, to, role)?,
                Relation::Observation => {
                    let mut o = db.observations[from].clone();
                    o.experiment_ids.push(to.into());
                    o.validate(db)?;
                    Change::put(db, o)
                }
            };
            return Ok((a.clone(), Command::new(db, "连接研究卡片", vec![change])));
        };
        let title = self.title.trim().to_owned();
        if title.is_empty() {
            return Err("请先填写卡片内容。".into());
        }
        let id = new_id(k);
        let seq = db.next_seq(k);
        let created_at = now_ms();
        let mut links = None;
        let mut experiments = vec![];
        if self.attached && k != Kind::Prediction {
            let source = graph.nodes.get(a).ok_or("原卡片已不存在。")?;
            let pair = Pair::for_new(db, a, source.kind, k).ok_or("不能建立这种关系。")?;
            let (from, to) = pair.ends(a, &id);
            match pair.relation {
                Relation::Link(role) => links = Some(connect(db, from, to, role)?),
                Relation::Observation => experiments.push(to.to_owned()),
            }
        }
        let note = self.note.trim().to_owned();
        let put = match k {
            Kind::Question => Change::put(
                db,
                Question {
                    id: id.clone(),
                    seq,
                    kind: QuestionKind::Exploratory,
                    parent_id: None,
                    title,
                    body: vec![],
                    closed: false,
                    created_at,
                },
            ),
            Kind::Hypothesis => Change::put(
                db,
                Hypothesis {
                    id: id.clone(),
                    seq,
                    kind: if self.attached && db.solutions.contains_key(a) {
                        HypothesisKind::Solution
                    } else {
                        HypothesisKind::Cause
                    },
                    origin: HypothesisOrigin::Own,
                    statement: title,
                    predictions: vec![],
                    created_at,
                },
            ),
            Kind::Phenomenon => Change::put(
                db,
                Phenomenon {
                    id: id.clone(),
                    title: title.clone(),
                    statement: title,
                    level: PhenomenonLevel::Own,
                    novelty: NoveltyKind::Unknown,
                    novelty_basis: String::new(),
                    conditions: note,
                    boundary: String::new(),
                    source_quote: None,
                    source_block_id: None,
                    source_ref: None,
                    created_at,
                },
            ),
            Kind::Solution => Change::put(
                db,
                Solution {
                    id: id.clone(),
                    seq,
                    title,
                    intent: String::new(),
                    mechanism: note,
                    expected_effect: String::new(),
                    created_at,
                },
            ),
            Kind::Observation => {
                let row = Observation {
                    id: id.clone(),
                    text: title,
                    source: note,
                    experiment_ids: experiments,
                    created_at,
                    ..Default::default()
                };
                row.validate(db)?;
                Change::put(db, row)
            }
            Kind::Prediction => {
                let row = Prediction {
                    id: id.clone(),
                    hypothesis_id: a.clone(),
                    expected: title,
                    conditions: note,
                    retrospective: self.retrospective,
                    created_at,
                    ..Default::default()
                };
                row.validate(db)?;
                Change::put(db, row)
            }
            _ => return Err("请从对应的记录页建立这类卡片。".into()),
        };
        let mut changes = vec![put];
        changes.extend(links);
        Ok((id, Command::new(db, "新建研究卡片", changes)))
    }

    fn fields(&mut self, ui: &mut Ui, graph: &Graph, db: &Db, members: &BTreeSet<Id>) {
        let source = graph.nodes.get(&self.source);
        if let Some(k) = self.create {
            ui.heading(format!("新建{}", name(k)));
            if let Some(n) = source {
                if k == Kind::Prediction {
                    ui.label(format!("对应假设  {}", library::title(n)));
                } else if let Some(pair) = Pair::for_new(db, &self.source, n.kind, k) {
                    ui.checkbox(
                        &mut self.attached,
                        format!("连线 · {}", pair.caption(n.label, name(k))),
                    );
                    ui.add(egui::Label::new(library::title(n)).truncate())
                        .on_hover_text(library::title(n));
                }
            }
            ui.add(
                egui::TextEdit::multiline(&mut self.title)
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
                    egui::TextEdit::singleline(&mut self.note)
                        .desired_width(f32::INFINITY)
                        .hint_text(hint),
                );
            }
            if k == Kind::Prediction {
                ui.checkbox(&mut self.retrospective, "看到实验结果后补记");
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
                .filter(|id| candidate(db, graph, &self.source, id).is_some())
                .collect();
            choices.sort_by_key(|id| !members.contains(*id));
            let before = self.filter;
            let mut changed = false;
            ui.horizontal(|ui| {
                self.filter.menu(ui, graph, &choices, 132.);
                changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.title)
                            .hint_text("搜索卡片")
                            .desired_width(ui.available_width()),
                    )
                    .changed();
            });
            if before != self.filter || changed {
                self.target.clear();
            }
            let query = self.title.trim().to_lowercase();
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
                                .selectable_label(self.target == *id, library::title(other))
                                .clicked()
                            {
                                self.target = id.clone();
                            }
                        });
                    }
                    if group.is_none() {
                        ui.weak("没有可选择的卡片。已连接的卡片不会重复列出。");
                    }
                });
            if let Some(target) = graph.nodes.get(&self.target) {
                ui.separator();
                ui.label(format!("已选  {}", library::title(target)));
                if let Some(pair) = candidate(db, graph, &self.source, &self.target) {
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
        let members = self.members(graph);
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
                        let (ready, caption) = if d.create.is_some() {
                            (!d.title.trim().is_empty(), "保存卡片")
                        } else {
                            (!d.target.is_empty(), "确认连线")
                        };
                        save = ui.add_enabled(ready, egui::Button::new(caption)).clicked();
                    });
                });
            });
        if save {
            match d.command(db, graph) {
                Ok((id, cmd)) => {
                    submit(db, cmd)?;
                    self.pending.set(Some(if d.create.is_some() {
                        id
                    } else {
                        d.target.clone()
                    }));
                    self.show_lines |= d.create.is_none() || d.attached;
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
    use rc_core::{workspace, Store};

    #[test]
    fn saving_card_and_connection_is_one_undoable_change() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "推理").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let graph = Graph::build(&db);
        let mut history = History::default();
        let before = db.links.clone();
        let mut draft = Draft::new(Kind::Hypothesis, "q_sci_1", &graph);
        assert!(draft.command(&db, &graph).is_err());
        draft.title = "更长窗口可能减少跨段截断".into();
        let (id, cmd) = draft.command(&db, &graph).unwrap();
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
        draft.title = "仅记录现象".into();
        let (id, cmd) = draft.command(&db, &graph).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        let g = Graph::build(&db);
        assert_eq!(db.observations[&id].experiment_ids, ["exp_verify"]);
        assert!(candidate(&db, &g, &id, "exp_verify").is_none());
        assert!(candidate(&db, &g, &id, "h_sol_1").is_none());
        let mut link = Draft::link("exp_distinguish");
        link.target = id.clone();
        let (_, cmd) = link.command(&db, &g).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        assert_eq!(Graph::build(&db).sides(&id)[0].len(), 2);
        assert_eq!(db.verdicts, before);
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.observations[&id].experiment_ids, ["exp_verify"]);
    }
}
