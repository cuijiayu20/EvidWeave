//! M2b · 今日页（注意力汇总，零项隐藏）、空间收集箱、共享领域模型与文献卡。

use super::{badge, id_pill, warn_box, JumpTarget};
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
                                    if id_pill(ui, "打开流程图 →").clicked() {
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
                                    .map(|h| format!("H{}", h.seq))
                                    .collect::<Vec<_>>()
                                    .join("、");
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!("Q{} {} · 未排除：{names}", q.seq, q.title));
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
                    badge(ui, &format!("方法图 {}", db.method_maps.len()), palette.flow, palette.flow_bg);
                    badge(ui, &format!("基线 {}", db.baselines.len()), palette.flow, palette.flow_bg);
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
        mut project: Option<(&mut Submit, &mut Db)>,
    ) -> Result<Option<JumpTarget>, String> {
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
            if let Some((proj_submit, proj_db)) = project.as_mut() {
                let next_seq = proj_db
                    .questions
                    .values()
                    .map(|q| q.seq)
                    .max()
                    .unwrap_or(0)
                    + 1;
                let title: String = item.content.chars().take(40).collect();
                let q = Question {
                    id: new_id(Kind::Question),
                    seq: next_seq,
                    parent_id: None,
                    kind: QuestionKind::Exploratory,
                    title,
                    body: vec![Block {
                        id: format!("blk_{}", now_ms() % 1_000_000),
                        kind: BlockKind::Paragraph,
                        text: item.content.clone(),
                    }],
                    closed: false,
                    created_at: now_ms(),
                };
                let qid = q.id.clone();
                let pcmd = Command::new(
                    proj_db,
                    "收集箱转为探索问题",
                    vec![Change::put(proj_db, q)],
                );
                proj_submit(proj_db, pcmd)?;
                let scmd = Command::new(space_db, "移出收集箱", vec![Change::remove(&item)]);
                space_submit(space_db, scmd)?;
                jump = Some(JumpTarget::Question(qid));
            }
        } else if let Some(id) = delete_id {
            if let Some(item) = space_db.inbox.get(&id).cloned() {
                let scmd = Command::new(space_db, "删除收集箱条目", vec![Change::remove(&item)]);
                space_submit(space_db, scmd)?;
            }
        }

        Ok(jump)
    }
}

#[derive(Default)]
pub struct SpaceDomainState {
    pub selected_card: Option<Id>,
    pub selected_paper: Option<Id>,
    new_card_title: String,
    new_card_role: usize,
    new_card_body: String,
    edit_card_id: Option<Id>,
    edit_card_body: String,
    new_paper_title: String,
    new_paper_authors: String,
    new_paper_year: String,
    new_paper_inspiration: String,
    new_paper_idea: String,
    new_paper_explanation: String,
    notice: Option<String>,
}

impl SpaceDomainState {
    pub fn focus_card(&mut self, id: &str) {
        self.selected_card = Some(id.to_owned());
        self.edit_card_id = None;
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
                    "空间共享领域模型（修改自动留存历史修订版 r1/r2…）",
                    theme::TITLE,
                )
                .strong(),
            );
            left.add_space(6.0);

            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(8)
                .show(left, |ui| -> Result<(), String> {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_card_title)
                                .hint_text("新共享领域卡标题")
                                .desired_width(150.0),
                        );
                        let roles = [
                            (0, CardRole::Route, "技术路线"),
                            (1, CardRole::Assumption, "基本假设"),
                            (2, CardRole::Mechanism, "适应机制"),
                            (3, CardRole::Direction, "研究方向"),
                        ];
                        egui::ComboBox::from_id_salt("sd_role")
                            .selected_text(roles[self.new_card_role].2)
                            .show_ui(ui, |ui| {
                                for (idx, _, label) in roles {
                                    ui.selectable_value(&mut self.new_card_role, idx, label);
                                }
                            });
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_card_body)
                            .hint_text("核心陈述 / 假设前提 / 适用范围")
                            .desired_width(f32::INFINITY),
                    );
                    if ui.small_button("＋ 新建空间共享领域卡").clicked()
                        && !self.new_card_title.trim().is_empty()
                    {
                        let model_id = space_store
                            .ensure_space_domain(space_db)
                            .map_err(|e| e.to_string())?;
                        let root_card_id = space_db
                            .models
                            .get(&model_id)
                            .map(|m| m.root_card_id.clone())
                            .ok_or("找不到空间领域模型根卡片")?;
                        let role = match self.new_card_role {
                            0 => CardRole::Route,
                            1 => CardRole::Assumption,
                            2 => CardRole::Mechanism,
                            _ => CardRole::Direction,
                        };
                        let body = if self.new_card_body.trim().is_empty() {
                            vec![]
                        } else {
                            vec![Block {
                                id: format!("blk_{}", now_ms() % 1_000_000),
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
                                        self.edit_card_id = Some(c.id.clone());
                                        self.edit_card_body = excerpt.clone();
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
                                if self.edit_card_id.as_deref() == Some(c.id.as_str()) {
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.edit_card_body)
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY),
                                    );
                                    ui.horizontal(|ui| -> Result<(), String> {
                                        if ui.small_button("保存新修订版（旧版留档）").clicked() {
                                            let _ = space_store.pin_domain_revision(space_db, c);
                                            let mut updated = c.clone();
                                            updated.rev += 1;
                                            updated.body = vec![Block {
                                                id: format!("blk_{}", now_ms() % 1_000_000),
                                                kind: BlockKind::Paragraph,
                                                text: self.edit_card_body.trim().to_owned(),
                                            }];
                                            let cmd = Command::new(
                                                space_db,
                                                "更新共享领域卡并留版",
                                                vec![Change::put(space_db, updated)],
                                            );
                                            space_submit(space_db, cmd)?;
                                            self.edit_card_id = None;
                                            self.notice = Some(format!(
                                                "已留存 {} 的 r{} 快照并更新至 r{}。",
                                                c.title,
                                                c.rev,
                                                c.rev + 1
                                            ));
                                        }
                                        if ui.small_button("取消").clicked() {
                                            self.edit_card_id = None;
                                        }
                                        Ok(())
                                    })
                                    .inner?;
                                } else if ui.small_button("修订此卡").clicked() {
                                    self.edit_card_id = Some(c.id.clone());
                                    self.edit_card_body = excerpt;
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
                        "当前项目的领域补充卡（可无损升格至空间共享，保留原 ID）",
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
                        if ui.small_button("升格到空间共享 ↑").clicked() {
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
                    "空间文献卡（可被多个基线与方法图共享，结构化记录启示/思路/解释）",
                    theme::TITLE,
                )
                .strong(),
            );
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
                    if ui.small_button("＋ 新增文献卡").clicked()
                        && !self.new_paper_title.trim().is_empty()
                    {
                        let paper = Paper {
                            id: new_id(Kind::Paper),
                            title: self.new_paper_title.trim().to_owned(),
                            authors: self.new_paper_authors.trim().to_owned(),
                            year: self.new_paper_year.trim().parse().ok(),
                            venue: String::new(),
                            inspiration: self.new_paper_inspiration.trim().to_owned(),
                            idea: self.new_paper_idea.trim().to_owned(),
                            explanation: self.new_paper_explanation.trim().to_owned(),
                            material_ids: vec![],
                            source: None,
                            created_at: now_ms(),
                        };
                        let pid = paper.id.clone();
                        let cmd = Command::new(
                            space_db,
                            "新增文献卡",
                            vec![Change::put(space_db, paper)],
                        );
                        space_submit(space_db, cmd)?;
                        self.selected_paper = Some(pid);
                        self.new_paper_title.clear();
                        self.new_paper_authors.clear();
                        self.new_paper_year.clear();
                        self.new_paper_inspiration.clear();
                        self.new_paper_idea.clear();
                        self.new_paper_explanation.clear();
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
                                    ui.weak(&p.id);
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

        Ok(None)
    }
}
