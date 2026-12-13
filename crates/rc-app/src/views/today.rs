//! M2b · 今日页（注意力汇总，零项隐藏）、空间收集箱、共享领域模型与文献卡。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::canvas::{removal::DeleteRequest, role_help};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{Frame, RichText, Stroke, Ui};
use rc_core::derive::today_summary;
use rc_core::{
    new_id, now_ms, workspace, Block, BlockKind, Card, CardRole, Db, Id, InboxItem, Kind,
    ModelKind, Paper, Pos, Question, QuestionKind, Store,
};

#[derive(Default)]
pub struct TodayState;

impl TodayState {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        space_db: &Db,
        project_db: Option<&Db>,
    ) -> Option<JumpTarget> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        let Some(db) = project_db else {
            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(16)
                .show(ui, |ui| {
                    ui.heading("尚未打开项目");
                    ui.add_space(6.0);
                    ui.label("请从左侧项目列表打开一个项目，或点击「打开长文本推理示例」开始。");
                });
            return None;
        };

        let summary = today_summary(db, Some(space_db));
        let inbox_count = space_db.inbox.len();
        let mut any_card = false;

        egui::ScrollArea::vertical()
            .id_salt("today_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    theme::text(
                        "仅展示当前真正需要关注的条目（数量为 0 的类别自动隐藏）。点击任意条目直达现场。",
                        theme::META,
                    )
                    .color(palette.muted),
                );
                ui.add_space(10.0);

                if !summary.constraint_violations.is_empty() {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("现实约束越界 ({})", summary.constraint_violations.len()),
                        palette.warn,
                        palette.warn_bg,
                        |ui| {
                            for (cap_id, text) in &summary.constraint_violations {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(text);
                                    if id_pill(ui, "查看能力诊断 →").clicked() {
                                        jump = Some(JumpTarget::CapabilityDiagnostics(
                                            cap_id.clone(),
                                        ));
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(8.0);
                }

                if !summary.unspecified_loops.is_empty() {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("流程回路退出条件未说明 ({})", summary.unspecified_loops.len()),
                        palette.warn,
                        palette.warn_bg,
                        |ui| {
                            for (map_id, text) in &summary.unspecified_loops {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(text);
                                    let first_node = db
                                        .method_maps
                                        .get(map_id)
                                        .and_then(|m| m.nodes.first())
                                        .map(|n| n.id.clone())
                                        .unwrap_or_default();
                                    if id_pill(ui, "打开方法流程 →").clicked() {
                                        jump = Some(JumpTarget::MethodNode {
                                            map_id: map_id.clone(),
                                            node_id: first_node,
                                        });
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(8.0);
                }

                if !summary.conflict_cards.is_empty() {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("字段存在冲突需核对 ({})", summary.conflict_cards.len()),
                        palette.warn,
                        palette.warn_bg,
                        |ui| {
                            for (cid, title) in &summary.conflict_cards {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(title);
                                    if id_pill(ui, cid).clicked() {
                                        jump = Some(JumpTarget::DomainCard(cid.clone()));
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(8.0);
                }

                if !summary.awaiting_verdict_exps.is_empty() {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("待人工判定的实验 ({})", summary.awaiting_verdict_exps.len()),
                        palette.flow,
                        palette.flow_bg,
                        |ui| {
                            for (eid, title) in &summary.awaiting_verdict_exps {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(title);
                                    if id_pill(ui, "去下判定 →").clicked() {
                                        jump = Some(JumpTarget::Experiment(eid.clone()));
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(8.0);
                }

                if !summary.untested_hypotheses.is_empty() {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("未检验的假设 ({})", summary.untested_hypotheses.len()),
                        palette.ink,
                        palette.panel,
                        |ui| {
                            for (hid, title, _) in &summary.untested_hypotheses {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(title);
                                    if id_pill(ui, "查看假设 →").clicked() {
                                        jump = Some(JumpTarget::Hypothesis(hid.clone()));
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(8.0);
                }

                let unexcluded_qs: Vec<_> = db
                    .questions
                    .values()
                    .filter_map(|q| {
                        let list = rc_core::derive::unexcluded_competing_hypotheses(db, &q.id);
                        if list.is_empty() {
                            None
                        } else {
                            Some((q, list))
                        }
                    })
                    .collect();
                if !unexcluded_qs.is_empty() {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("仍有未排除竞争解释的科学问题 ({})", unexcluded_qs.len()),
                        palette.warn,
                        palette.warn_bg,
                        |ui| {
                            for (q, list) in unexcluded_qs {
                                let names = list
                                    .iter()
                                    .map(|h| format!("假设 {}", h.seq))
                                    .collect::<Vec<_>>()
                                    .join("、");
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!("问题 {} {} · 未排除：{names}", q.seq, q.title));
                                    if id_pill(ui, "查看问题 →").clicked() {
                                        jump = Some(JumpTarget::Question(q.id.clone()));
                                    }
                                });
                            }
                        },
                    );
                    ui.add_space(8.0);
                }

                if inbox_count > 0 {
                    any_card = true;
                    attention_card(
                        ui,
                        &format!("空间收集箱待整理 ({inbox_count})"),
                        palette.ink,
                        palette.panel,
                        |ui| {
                            ui.label("收集箱中有未整理的灵感、文献摘录或实验想法，可在左侧「收集箱」一键转为探索问题。");
                        },
                    );
                    ui.add_space(8.0);
                }

                if !any_card {
                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.line))
                        .corner_radius(theme::CARD_RADIUS)
                        .inner_margin(16)
                        .show(ui, |ui| {
                            ui.strong("今日暂无阻塞提醒");
                            ui.weak("所有约束均在阈值内，且暂无挂起的冲突字段、未说明回路或待判定实验。");
                        });
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    badge(ui, &format!("方法 {}", rc_core::card_library::frameworks(db,space_db).len()), palette.flow, palette.flow_bg);
                    badge(ui, &format!("模型 {}", db.baselines.keys().filter(|id| !super::evaluation_tools::is_tool_model(db, id)).count()), palette.flow, palette.flow_bg);
                    badge(ui, &format!("现象 {}", db.phenomena.len()), palette.ink, palette.panel);
                    badge(ui, &format!("假设 {}", db.hypotheses.len()), palette.ink, palette.panel);
                    badge(ui, &format!("实验 {}", db.experiments.len()), palette.ink, palette.panel);
                    badge(ui, &format!("判定 {}", db.verdicts.len()), palette.ink, palette.panel);
                    badge(ui, &format!("结论 {}", db.claims.len()), palette.flow, palette.flow_bg);
                });
            });

        jump
    }
}

fn attention_card(
    ui: &mut Ui,
    title: &str,
    fg: egui::Color32,
    bg: egui::Color32,
    body: impl FnOnce(&mut Ui),
) {
    let p = Palette::from_ui(ui);
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 24.0).max(160.0));
            ui.label(RichText::new(title).size(theme::TITLE).strong().color(fg));
            ui.add_space(6.0);
            body(ui);
        });
}

#[derive(Default)]
pub struct InboxState {
    draft_text: String,
    draft_attach: String,
}

impl InboxState {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        space_submit: &mut Submit,
        space_db: &mut Db,
        project: Option<&Db>,
    ) -> Result<Option<(Command, JumpTarget)>, String> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        ui.label(
            theme::text(
                "空间收集箱（跨项目随手记，可一键转为当前项目的探索问题）",
                theme::TITLE,
            )
            .strong(),
        );
        ui.add_space(6.0);

        Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(1.0, palette.line))
            .corner_radius(theme::CARD_RADIUS)
            .inner_margin(10)
            .show(ui, |ui| -> Result<(), String> {
                ui.add(
                    egui::TextEdit::multiline(&mut self.draft_text)
                        .hint_text("记下文献启示、反常观察或待验证想法…")
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| -> Result<(), String> {
                    ui.label("附件/来源：");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.draft_attach)
                            .hint_text("可选，如论文标题或材料路径")
                            .desired_width(240.0),
                    );
                    if ui.button("＋ 收入收集箱").clicked() && !self.draft_text.trim().is_empty() {
                        let attachments = if self.draft_attach.trim().is_empty() {
                            vec![]
                        } else {
                            vec![self.draft_attach.trim().to_owned()]
                        };
                        let item = InboxItem {
                            id: new_id(Kind::Inbox),
                            content: self.draft_text.trim().to_owned(),
                            attachments,
                            created_at: now_ms(),
                        };
                        let cmd = Command::new(
                            space_db,
                            "新增收集箱条目",
                            vec![Change::put(space_db, item)],
                        );
                        space_submit(space_db, cmd)?;
                        self.draft_text.clear();
                        self.draft_attach.clear();
                    }
                    Ok(())
                })
                .inner
            })
            .inner?;

        ui.add_space(10.0);

        let mut items: Vec<InboxItem> = space_db.inbox.values().cloned().collect();
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        if items.is_empty() {
            ui.weak("收集箱为空。");
            return Ok(None);
        }

        let mut delete_id = None;
        let mut promote_item: Option<InboxItem> = None;

        egui::ScrollArea::vertical()
            .id_salt("inbox_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for item in &items {
                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.line))
                        .corner_radius(theme::CARD_RADIUS)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 20.0).max(160.0));
                            ui.label(theme::text(&item.content, theme::BODY));
                            if !item.attachments.is_empty() {
                                ui.weak(format!("附件/来源：{}", item.attachments.join("；")));
                            }
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if project.is_some()
                                    && ui.small_button("转为当前项目探索问题 →").clicked()
                                {
                                    promote_item = Some(item.clone());
                                }
                                if ui.small_button("删除").clicked() {
                                    delete_id = Some(item.id.clone());
                                }
                            });
                        });
                    ui.add_space(6.0);
                }
            });

        if let Some(item) = promote_item {
            if let Some(proj_db) = project {
                jump = Some(Self::conversion(&item, proj_db));
            }
        } else if let Some(id) = delete_id {
            if let Some(item) = space_db.inbox.get(&id).cloned() {
                let scmd = Command::new(space_db, "删除收集箱条目", vec![Change::remove(&item)]);
                space_submit(space_db, scmd)?;
            }
        }

        Ok(jump)
    }

    fn conversion(item: &InboxItem, proj_db: &Db) -> (Command, JumpTarget) {
        let next_seq = proj_db
            .questions
            .values()
            .map(|q| q.seq)
            .max()
            .unwrap_or(0)
            + 1;
        let title: String = item.content.chars().take(40).collect();
        let mut body = vec![Block {
            id: format!("blk_{}", new_id(Kind::Card)),
            kind: BlockKind::Paragraph,
            text: item.content.clone(),
        }];
        for source in &item.attachments {
            body.push(Block {
                id: format!("blk_{}", new_id(Kind::Card)),
                kind: BlockKind::Paragraph,
                text: format!("来源：{source}"),
            });
        }
        let q = Question {
            id: new_id(Kind::Question),
            seq: next_seq,
            parent_id: None,
            kind: QuestionKind::Exploratory,
            title,
            body,
            closed: false,
            created_at: now_ms(),
        };
        let qid = q.id.clone();
        let command = Command::new(
            proj_db,
            "收集箱转为探索问题",
            vec![Change::put(proj_db, q)],
        ).with_space_change(Change::remove(item));
        (command, JumpTarget::Question(qid))
    }

}

#[cfg(test)]
mod inbox_tests {
    use super::*;
    use crate::history::History;
    use std::fs;

    #[test]
    fn conversion_undo_redo_and_write_failure_preserve_both_stores() {
        let root = rc_core::testutil::tmpdir("inbox-conversion");
        let (space, mut sdb) = Store::init_space(&root, "工作空间").unwrap();
        let (project, mut pdb) = workspace::create_project(&space, &root.join("project"), "新项目").unwrap();
        let item = InboxItem {
            id: new_id(Kind::Inbox),
            content: "不同长度的文档会改变检索结果吗？".into(),
            attachments: vec!["阅读笔记第 3 页".into()],
            created_at: now_ms(),
        };
        space.save(&item).unwrap();
        sdb.put(item.clone());
        let mut h = History::default();
        let (command, JumpTarget::Question(id)) = InboxState::conversion(&item, &pdb) else { panic!("应定位新问题"); };
        h.submit_with_space(&project, &mut pdb, command, Some((&space, &mut sdb))).unwrap();
        let read_state = || (space.load().unwrap().0.inbox, project.load().unwrap().0.questions);
        let (items, questions) = read_state();
        assert!(!items.contains_key(&item.id));
        let q = questions.get(&id).unwrap().clone();
        assert!(q.body.iter().any(|b| b.text.contains(&item.attachments[0])));
        h.step_with_space(false, &project, &mut pdb, Some((&space, &mut sdb))).unwrap();
        let (items, questions) = read_state();
        assert_eq!(items.get(&item.id), Some(&item));
        assert!(!questions.contains_key(&id));
        assert!(h.layer(false).is_none());

        // Block the second file change so that redo must roll the created question back.
        let path = space.entity_path(Kind::Inbox, &item.id);
        let backup = path.with_extension("save");
        fs::rename(&path, &backup).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(h.step_with_space(true, &project, &mut pdb, Some((&space, &mut sdb))).is_err());
        assert!(!pdb.questions.contains_key(&id));
        assert!(!project.entity_path(Kind::Question, &id).exists());
        assert!(sdb.inbox.contains_key(&item.id));
        fs::remove_dir(&path).unwrap();
        fs::rename(&backup, &path).unwrap();

        h.step_with_space(true, &project, &mut pdb, Some((&space, &mut sdb))).unwrap();
        let (items, questions) = read_state();
        assert!(!items.contains_key(&item.id));
        assert_eq!(questions.get(&id), Some(&q));
        fs::remove_dir_all(root).unwrap();
    }
}

struct PendingDeletion {
    space: std::path::PathBuf,
    projects: Vec<rc_core::ProjectRef>,
    result: std::sync::mpsc::Receiver<Result<DeleteRequest, String>>,
}

#[derive(Default)]
pub struct SpaceDomainState {
    pub selected_card: Option<Id>,
    pub selected_paper: Option<Id>,
    new_card_title: String,
    new_card_role: usize,
    new_card_body: String,
    edit_card: Option<Card>,
    deletion: Option<DeleteRequest>,
    pending_deletion: Option<PendingDeletion>,
    editing_paper: Option<Paper>,
    new_paper_title: String,
    new_paper_authors: String,
    new_paper_year: String,
    new_paper_inspiration: String,
    new_paper_idea: String,
    new_paper_explanation: String,
    notice: Option<String>,
}

impl SpaceDomainState {
    fn clear_paper_form(&mut self) {
        self.editing_paper = None;
        self.new_paper_title.clear();
        self.new_paper_authors.clear();
        self.new_paper_year.clear();
        self.new_paper_inspiration.clear();
        self.new_paper_idea.clear();
        self.new_paper_explanation.clear();
    }

    pub fn focus_card(&mut self, id: &str) {
        self.selected_card = Some(id.to_owned());
        self.edit_card = None;
    }

    pub fn focus_paper(&mut self, id: &str) {
        self.selected_paper = Some(id.to_owned());
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        space_store: &Store,
        space_submit: &mut Submit,
        space_db: &mut Db,
        mut project: Option<(&Store, &mut Db)>,
    ) -> Result<Option<JumpTarget>, String> {
        let palette = Palette::from_ui(ui);

        if let Some(msg) = &self.notice {
            warn_box(ui, msg);
            ui.add_space(6.0);
        }

        ui.columns(2, |cols| -> Result<(), String> {
            // 左栏：空间共享领域卡（带版本留版与项目补充卡升格）
            let left = &mut cols[0];
            left.label(
                theme::text(
                    "共享领域卡",
                    theme::TITLE,
                )
                .strong(),
            );
            left.weak("记录多个项目都能引用的方法或假设。只有名称必填。");
            left.add_space(6.0);

            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(8)
                .show(left, |ui| -> Result<(), String> {
                    let roles = [CardRole::Route, CardRole::Assumption, CardRole::Mechanism, CardRole::Direction];
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_card_title)
                                .hint_text("卡片名称，例如：分段检索")
                                .desired_width(150.0),
                        );
                        egui::ComboBox::from_id_salt("sd_role")
                            .selected_text(roles[self.new_card_role].label())
                            .show_ui(ui, |ui| {
                                for (idx, role) in roles.iter().enumerate() {
                                    ui.selectable_value(&mut self.new_card_role, idx, role.label());
                                }
                            });
                    });
                    ui.weak(role_help(roles[self.new_card_role]));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_card_body)
                            .hint_text("说明（选填）")
                            .desired_width(f32::INFINITY),
                    );
                    if ui.add_enabled(!self.new_card_title.trim().is_empty(), egui::Button::new("创建共享领域卡")).clicked()
                    {
                        let model_id = space_store
                            .ensure_space_domain(space_db)
                            .map_err(|e| e.to_string())?;
                        let root_card_id = space_db
                            .models
                            .get(&model_id)
                            .map(|m| m.root_card_id.clone())
                            .ok_or("找不到空间领域模型根卡片")?;
                        let role = roles[self.new_card_role];
                        let body = if self.new_card_body.trim().is_empty() {
                            vec![]
                        } else {
                            vec![Block {
                                id: format!("blk_{}", new_id(Kind::Card)),
                                kind: BlockKind::Paragraph,
                                text: self.new_card_body.trim().to_owned(),
                            }]
                        };
                        let card = Card {
                            id: new_id(Kind::Card),
                            model_id,
                            parent_id: Some(root_card_id),
                            title: self.new_card_title.trim().to_owned(),
                            component_type: None,
                            ports: vec![],
                            fields: Default::default(),
                            body,
                            compute_graph_id: None,
                            pos: Pos::new(0., 0.),
                            role: Some(role),
                            rev: 1,
                            origin: None,
                            supplement: false,
                            criterion_target: None,
                            slice_id: None,
                        };
                        let cid = card.id.clone();
                        let cmd = Command::new(
                            space_db,
                            "新增空间共享领域卡",
                            vec![Change::put(space_db, card)],
                        );
                        space_submit(space_db, cmd)?;
                        self.selected_card = Some(cid);
                        self.new_card_title.clear();
                        self.new_card_body.clear();
                    }
                    Ok(())
                })
                .inner?;

            left.add_space(6.0);

            let mut space_cards: Vec<Card> = space_db
                .cards
                .values()
                .filter(|c| c.parent_id.is_some())
                .cloned()
                .collect();
            space_cards.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));

            egui::ScrollArea::vertical()
                .id_salt("sd_cards_scroll")
                .max_height((left.available_height() * 0.56).max(160.0))
                .show(left, |ui| -> Result<(), String> {
                    if space_cards.is_empty() {
                        ui.weak("暂无空间共享领域卡。");
                    }
                    for c in &space_cards {
                        let sel = self.selected_card.as_deref() == Some(c.id.as_str());
                        let excerpt = c.excerpt();
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| -> Result<(), String> {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(r) = c.role {
                                        badge(ui, r.label(), palette.flow, palette.flow_bg);
                                    }
                                    if ui
                                        .selectable_label(sel, RichText::new(&c.title).strong())
                                        .clicked()
                                    {
                                        self.selected_card = Some(c.id.clone());
                                    }
                                    badge(
                                        ui,
                                        &format!("r{}", c.rev),
                                        palette.muted,
                                        palette.panel,
                                    );
                                });
                                if !c.body.is_empty() {
                                    ui.label(theme::text(&excerpt, theme::BODY));
                                }
                                let mut revs: Vec<_> = space_db
                                    .domain_revs
                                    .values()
                                    .filter(|r| r.card_id == c.id)
                                    .collect();
                                revs.sort_by_key(|r| r.rev);
                                if !revs.is_empty() {
                                    ui.collapsing(
                                        format!("历史留版对照 ({} 版)", revs.len()),
                                        |ui| {
                                            for rev in &revs {
                                                let rev_txt = rev
                                                    .body
                                                    .iter()
                                                    .map(|b| b.text.as_str())
                                                    .collect::<Vec<_>>()
                                                    .join(" ");
                                                ui.horizontal_wrapped(|ui| {
                                                    badge(
                                                        ui,
                                                        &format!("r{}", rev.rev),
                                                        palette.muted,
                                                        palette.panel,
                                                    );
                                                    ui.small(if rev_txt.is_empty() {
                                                        &rev.title
                                                    } else {
                                                        &rev_txt
                                                    });
                                                });
                                            }
                                        },
                                    );
                                }
                                if let Some(draft) = self.edit_card.as_mut().filter(|d| d.id == c.id) {
                                    ui.label("卡片名称");
                                    ui.text_edit_singleline(&mut draft.title);
                                    for block in &mut draft.body {
                                        ui.add(egui::TextEdit::multiline(&mut block.text).desired_rows(2).desired_width(f32::INFINITY));
                                    }
                                    let mut done = false;
                                    ui.horizontal(|ui| -> Result<(), String> {
                                        if ui.add_enabled(!draft.title.trim().is_empty(), egui::Button::new("保存修订")).clicked() {
                                            let mut updated = draft.clone();
                                            updated.title = updated.title.trim().to_owned();
                                            if c.body.is_empty() && updated.body.iter().all(|b| b.text.is_empty()) {
                                                updated.body.clear();
                                            }
                                            if &updated != c {
                                                if draft.rev != c.rev { return Err("此卡已有其他修订。请取消编辑，重新打开最新内容。".into()); }
                                                space_store.pin_domain_revision(space_db, c).map_err(|e|e.to_string())?;
                                                updated.rev = space_db.domain_revs.values().filter(|rev|rev.card_id==c.id)
                                                    .map(|rev|rev.rev).max().unwrap_or(c.rev).max(c.rev)+1;
                                                let cmd = Command::new(space_db, "修订共享领域卡", vec![Change::put(space_db, updated)]);
                                                space_submit(space_db, cmd)?;
                                                self.notice = Some("已保存修订，可展开历史版本查看旧内容。".into());
                                            }
                                            done = true;
                                        }
                                        if ui.small_button("取消").clicked() { done = true; }
                                        Ok(())
                                    }).inner?;
                                    if done { self.edit_card = None; }
                                } else {
                                    ui.horizontal(|ui| -> Result<(), String> {
                                        if ui.small_button("编辑卡片").clicked() {
                                            let mut draft=c.clone();
                                            if draft.body.is_empty() {
                                                draft.body.push(Block { id:format!("blk_{}",new_id(Kind::Card)), kind:BlockKind::Paragraph, text:String::new() });
                                            }
                                            self.edit_card=Some(draft);
                                        }
                                        if ui.small_button("删除卡片…").clicked() {
                                            self.deletion=Some(DeleteRequest::new(space_db,Kind::Card,std::slice::from_ref(&c.id),None)?);
                                        }
                                        Ok(())
                                    }).inner?;
                                }
                                Ok(())
                            })
                            .inner?;
                        ui.add_space(6.0);
                    }
                    Ok(())
                })
                .inner?;

            // 项目内领域补充卡 → 一键升格到空间共享层（保留原 card_id 与引用）
            if let Some((proj_store, proj_db)) = project.as_mut() {
                left.add_space(8.0);
                left.separator();
                left.label(
                    theme::text(
                        "当前项目的领域卡（可共享给其他项目）",
                        theme::META,
                    )
                    .strong(),
                );
                let dm = proj_db.model_of_kind(ModelKind::Domain).map(|m| m.id.clone());
                let supps: Vec<Card> = proj_db
                    .cards
                    .values()
                    .filter(|c| c.parent_id.is_some() && Some(&c.model_id) == dm.as_ref())
                    .cloned()
                    .collect();
                let mut promote_id = None;
                for c in &supps {
                    left.horizontal_wrapped(|ui| {
                        ui.label(&c.title);
                        ui.weak(&c.id);
                        if ui.small_button("共享到空间").clicked() {
                            promote_id = Some(c.id.clone());
                        }
                    });
                }
                if let Some(cid) = promote_id {
                    workspace::promote_supplement_card(space_store, proj_store, &cid)
                        .map_err(|e| e.to_string())?;
                    let (new_sdb, _) = space_store.load().map_err(|e| e.to_string())?;
                    *space_db = new_sdb;
                    let (new_pdb, _) = proj_store.load().map_err(|e| e.to_string())?;
                    **proj_db = new_pdb;
                    self.selected_card = Some(cid.clone());
                    self.notice = Some(format!(
                        "已将补充卡 {cid} 无损升格到空间共享领域模型，原引用保持有效。"
                    ));
                }
            }

            // 右栏：空间文献卡（启示 / 思路 / 解释，支持与基线多对多）
            let right = &mut cols[1];
            right.label(
                theme::text(
                    "共享文献卡",
                    theme::TITLE,
                )
                .strong(),
            );
            right.weak("每篇论文建一张卡。只填论文标题就能保存，读完后可补上笔记。");
            right.add_space(6.0);

            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(8)
                .show(right, |ui| -> Result<(), String> {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_paper_title)
                                .hint_text("论文标题")
                                .desired_width(200.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_paper_year)
                                .hint_text("年份")
                                .desired_width(56.0),
                        );
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_paper_authors)
                            .hint_text("作者（可选）")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_paper_inspiration)
                            .hint_text("启示（一个核心启发）")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_paper_idea)
                            .hint_text("思路（方法的核心做法）")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_paper_explanation)
                            .hint_text("解释（为什么有效或失效的机制）")
                            .desired_width(f32::INFINITY),
                    );
                    let year = self.new_paper_year.trim();
                    let year_valid = year.is_empty() || (year.len() == 4 && year.chars().all(|c|c.is_ascii_digit()));
                    if !year_valid { ui.label("年份请填四位数字，例如 2024，或留空。"); }
                    let editing = self.editing_paper.is_some();
                    if ui.add_enabled(!self.new_paper_title.trim().is_empty() && year_valid, egui::Button::new(if editing { "保存文献修改" } else { "创建文献卡" })).clicked() {
                        let mut paper = if let Some(original) = &self.editing_paper {
                            if space_db.papers.get(&original.id) != Some(original) {
                                return Err("文献卡内容已改变。请取消编辑后重新打开。".into());
                            }
                            original.clone()
                        } else {
                            Paper { id: new_id(Kind::Paper), title: String::new(), authors: String::new(), year: None,
                                venue: String::new(), inspiration: String::new(), idea: String::new(), explanation: String::new(),
                                material_ids: vec![], source: None, created_at: now_ms() }
                        };
                        paper.title=self.new_paper_title.trim().to_owned();
                        paper.authors=self.new_paper_authors.trim().to_owned();
                        paper.year=year.parse().ok();
                        paper.inspiration=self.new_paper_inspiration.trim().to_owned();
                        paper.idea=self.new_paper_idea.trim().to_owned();
                        paper.explanation=self.new_paper_explanation.trim().to_owned();
                        let pid=paper.id.clone();
                        let cmd=Command::new(space_db,if editing { "修改文献卡" } else { "新增文献卡" },vec![Change::put(space_db,paper)]);
                        space_submit(space_db,cmd)?;
                        self.selected_paper=Some(pid);
                        self.clear_paper_form();
                    }
                    if editing && ui.small_button("取消编辑").clicked() {
                        self.clear_paper_form();
                    }
                    Ok(())
                })
                .inner?;

            right.add_space(6.0);

            let mut papers: Vec<Paper> = space_db.papers.values().cloned().collect();
            papers.sort_by(|a, b| b.year.cmp(&a.year).then(a.title.cmp(&b.title)));

            egui::ScrollArea::vertical()
                .id_salt("sd_papers_scroll")
                .auto_shrink([false, false])
                .show(right, |ui| {
                    if papers.is_empty() {
                        ui.weak("暂无文献卡。");
                    }
                    for p in &papers {
                        let sel = self.selected_paper.as_deref() == Some(p.id.as_str());
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 20.0).max(140.0));
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(sel, RichText::new(&p.title).strong())
                                        .clicked()
                                    {
                                        self.selected_paper = Some(p.id.clone());
                                    }
                                    if let Some(y) = p.year {
                                        badge(ui, &y.to_string(), palette.muted, palette.panel);
                                    }
                                    let form_empty = self.editing_paper.is_none() && [
                                        &self.new_paper_title,&self.new_paper_authors,&self.new_paper_year,&self.new_paper_inspiration,
                                        &self.new_paper_idea,&self.new_paper_explanation
                                    ].iter().all(|field|field.is_empty());
                                    if ui.add_enabled(form_empty,egui::Button::new("编辑文献卡").small())
                                        .on_disabled_hover_text("请先保存或清空上面的草稿。").clicked() {
                                        self.editing_paper=Some(p.clone());
                                        self.selected_paper=Some(p.id.clone());
                                        self.new_paper_title=p.title.clone(); self.new_paper_authors=p.authors.clone();
                                        self.new_paper_year=p.year.map(|y|y.to_string()).unwrap_or_default();
                                        self.new_paper_inspiration=p.inspiration.clone(); self.new_paper_idea=p.idea.clone();
                                        self.new_paper_explanation=p.explanation.clone();
                                    }
                                    if ui.small_button("删除文献卡…").clicked() {
                                        match DeleteRequest::new(space_db,Kind::Paper,std::slice::from_ref(&p.id),None) {
                                            Ok(request)=>self.deletion=Some(request),
                                            Err(msg)=>self.notice=Some(msg),
                                        }
                                    }
                                });
                                if !p.authors.is_empty() || !p.venue.is_empty() {
                                    ui.weak(format!("{} · {}", p.authors, p.venue));
                                }
                                if !p.inspiration.is_empty() {
                                    ui.label(
                                        RichText::new(format!("启示：{}", p.inspiration))
                                            .size(theme::META)
                                            .color(palette.flow),
                                    );
                                }
                                if !p.idea.is_empty() {
                                    ui.label(
                                        RichText::new(format!("思路：{}", p.idea))
                                            .size(theme::META),
                                    );
                                }
                                if !p.explanation.is_empty() {
                                    ui.label(
                                        RichText::new(format!("解释：{}", p.explanation))
                                            .size(theme::META)
                                            .color(palette.muted),
                                    );
                                }
                            });
                        ui.add_space(6.0);
                    }
                });

            Ok(())
        })?;

        if let Some(answer) = self.deletion.as_ref().and_then(|r| r.confirm(ui.ctx())) {
            let request = self.deletion.take().unwrap();
            if answer {
                let projects = space_db
                    .space
                    .as_ref()
                    .ok_or("当前空间尚未打开")?
                    .projects
                    .clone();
                let registered = projects.clone();
                let store = Store::new(space_store.root());
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ui.ctx().clone();
                std::thread::Builder::new()
                    .name("card-refs".into())
                    .spawn(move || {
                        let result = request.check_projects(&store, &projects).map(|_| request);
                        let _ = tx.send(result);
                        ctx.request_repaint();
                    })
                    .map_err(|e| format!("无法检查卡片引用：{e}"))?;
                self.pending_deletion = Some(PendingDeletion {
                    space: space_store.root().to_owned(),
                    projects: registered,
                    result: rx,
                });
            }
        }
        if let Some(task) = &self.pending_deletion {
            let result = task.result.try_recv();
            if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
                egui::Modal::new(egui::Id::unique("checking_shared_card_refs")).show(
                    ui.ctx(),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("正在检查其他项目是否引用这张卡…");
                        });
                    },
                );
            } else {
                let task = self.pending_deletion.take().unwrap();
                if task.space != space_store.root()
                    || space_db
                        .space
                        .as_ref()
                        .is_none_or(|s| s.projects != task.projects)
                {
                    return Err("空间或项目列表已变更，请重新选择要删除的卡片。".into());
                }
                let request = result.map_err(|_| "卡片引用检查意外中断，请重试。")??;
                space_submit(space_db, request.command(space_db, None)?)?;
                if self
                    .editing_paper
                    .as_ref()
                    .is_some_and(|p| !space_db.papers.contains_key(&p.id))
                {
                    self.clear_paper_form();
                }
                self.selected_card
                    .take_if(|id| !space_db.cards.contains_key(id));
                self.selected_paper
                    .take_if(|id| !space_db.papers.contains_key(id));
                self.notice = Some(format!("已删除卡片。按 {} 可撤销。", theme::shortcut("Z")));
            }
        }
        Ok(None)
    }
}
