use super::data;
use crate::{history::Submit, theme};
use egui::{ComboBox, Context, Id, ScrollArea, TextEdit, Ui};
use rc_core::{
    new_id, Block, BlockKind, Card, CardRole, Db, EdgeStyle, Kind, ModelKind, Port, PortDir,
    PortRef, Role, Sourced,
};

pub(super) fn roles(kind: ModelKind) -> &'static [CardRole] {
    use CardRole::*;
    match kind {
        ModelKind::Domain => &[Route, Direction, Mechanism, Assumption],
        ModelKind::Ideal => &[Capability, Condition, Constraint],
    }
}

pub(crate) fn role_help(role: CardRole) -> &'static str {
    match role {
        CardRole::Route => "记录已有方法怎么做。例如，先分段检索，再合并证据。",
        CardRole::Direction => "概括一类研究要解决的问题。例如，长文本推理。",
        CardRole::Mechanism => "解释方法为什么起作用。例如，重排能把相关证据移到前面。",
        CardRole::Assumption => "写出方法成立需要的前提。例如，每个段落都含有足够的上下文。",
        CardRole::Capability => "写出希望模型做到什么。例如，能把跨段落的证据组合起来回答问题。",
        CardRole::Condition => "记录在哪些情况下考察能力。例如，证据分散在十个段落中。",
        CardRole::Constraint => "记录需要遵守的上限或要求。例如，单次回答不超过两秒。",
    }
}

fn editor_dialog(
    ctx: &Context,
    id: Id,
    title: &str,
    action: &str,
    contents: impl FnOnce(&mut Ui) -> bool,
) -> Option<bool> {
    theme::modal(ctx, id)
        .show(ctx, |ui| {
            theme::dialog_body(ui, 464.);
            theme::dialog_heading(ui, title, "");
            let valid = ScrollArea::vertical()
                .max_height(theme::dialog_height(ctx, 182.))
                .show(ui, contents)
                .inner;
            theme::dialog_actions(ui, action, valid, false)
        })
        .inner
}

pub(super) struct CardEditor {
    pub draft: Card,
    field_name: String,
    field_value: String,
    empty_body_id: Option<String>,
    focus_name: bool,
}

impl CardEditor {
    pub fn new(mut card: Card) -> Self {
        let empty_body_id = card.body.is_empty().then(|| {
            let id = format!("blk_{}", new_id(Kind::Card));
            card.body.push(Block {
                id: id.clone(),
                kind: BlockKind::Paragraph,
                text: String::new(),
            });
            id
        });
        Self {
            draft: card,
            empty_body_id,
            focus_name: true,
            field_name: String::new(),
            field_value: String::new(),
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        submit: &mut Submit,
        db: &mut Db,
    ) -> Result<bool, String> {
        let creating = !db.cards.contains_key(&self.draft.id);
        let kind = db
            .models
            .get(&self.draft.model_id)
            .ok_or("找不到卡片所属的画布")?
            .kind;
        let choice = editor_dialog(
            ctx,
            Id::unique(("canvas_card", &self.draft.id)),
            if creating {
                "新建卡片"
            } else {
                "编辑卡片"
            },
            if creating {
                "创建卡片"
            } else {
                "保存修改"
            },
            |ui| {
                ui.strong("卡片名称（必填）");
                let name = ui.add(
                    TextEdit::singleline(&mut self.draft.title)
                        .margin(egui::Margin::symmetric(10, 8))
                        .hint_text(if kind == ModelKind::Domain {
                            "例如：分段检索"
                        } else {
                            "例如：跨段证据整合"
                        })
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.focus_name) {
                    name.request_focus();
                }
                ui.strong("这张卡用来记录什么？");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding.x = 8.;
                    ui.selectable_value(&mut self.draft.role, None, "普通卡片")
                        .on_hover_text("随手记录想法，或用来归拢子卡片。");
                    for &role in roles(kind) {
                        ui.selectable_value(&mut self.draft.role, Some(role), role.label())
                            .on_hover_text(role_help(role));
                    }
                });
                let explanation = self
                    .draft
                    .role
                    .map(role_help)
                    .unwrap_or("随手记录想法，或用来归拢子卡片。");
                let palette = theme::Palette::from_ui(ui);
                ui.label(theme::text(explanation, theme::BODY).color(palette.muted));
                ui.strong("说明（选填）");
                for b in &mut self.draft.body {
                    if b.kind == BlockKind::Code {
                        egui::CollapsingHeader::new(format!("代码 · {} 行", b.text.lines().count()))
                            .id_salt(("card_code", &b.id))
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::multiline(&mut b.text)
                                        .code_editor()
                                        .desired_rows(4)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        continue;
                    }
                    ui.add(
                        TextEdit::multiline(&mut b.text)
                            .hint_text("用自己的话写一两句；公式可以放在 $…$ 中")
                            .layouter(&mut crate::theme::body_layout)
                            .margin(egui::Margin::symmetric(10, 8))
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if crate::math::contains_math(&b.text) {
                        let width = ui.available_width();
                        ScrollArea::horizontal()
                            .id_salt(("card_formula", &b.id))
                            .max_width(width)
                            .show(ui, |ui| {
                                ui.set_max_width(width);
                                crate::math::show_rich_math_text(ui, &b.text, theme::BODY);
                            });
                    }
                }
                if ui.small_button("＋ 段落").clicked() {
                    self.draft.body.push(Block {
                        id: format!("blk_{}", new_id(Kind::Card)),
                        kind: BlockKind::Paragraph,
                        text: String::new(),
                    });
                }
                ui.separator();
                let versions: std::collections::BTreeSet<_> = db
                    .links
                    .sources(&self.draft.id, Role::Modifies)
                    .chain(db.links.sources(&self.draft.id, Role::Realizes))
                    .filter(|id| db.versions.contains_key(*id))
                    .collect();
                if !versions.is_empty() {
                    ui.collapsing(format!("关联版本 · {}", versions.len()), |ui| {
                        for id in versions {
                            let version = &db.versions[id];
                            ui.strong(crate::views::tree_names::version_title(db, id));
                            for change in &version.changes_summary {
                                ui.label(format!("• {change}"));
                            }
                        }
                    });
                }
                ui.collapsing("更多选项 · 自定义属性与连线端口", |ui| {
                    ui.label("组件类型（用于匹配两张画布上的同类组件）");
                    let tag = self.draft.component_type.get_or_insert_with(String::new);
                    ui.add(TextEdit::singleline(tag).hint_text("例如：检索器"));
                    ui.label("自定义属性（例如，窗口大小 = 512）");
                    for (key, s) in &self.draft.fields {
                        let val = s
                            .value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| s.value.to_string());
                        if ui
                            .selectable_label(self.field_name == *key, format!("{key}  ·  {val}"))
                            .clicked()
                        {
                            self.field_name = key.clone();
                            self.field_value = val;
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.field_name)
                                .hint_text("字段名")
                                .desired_width(97.),
                        );
                        ui.add(
                            TextEdit::singleline(&mut self.field_value)
                                .hint_text("文本值")
                                .desired_width(116.),
                        );
                        if ui
                            .add_enabled(
                                !self.field_name.trim().is_empty(),
                                egui::Button::new("写入"),
                            )
                            .clicked()
                        {
                            self.apply_field();
                        }
                    });
                    ui.separator();
                    ui.collapsing("输入与输出端口", |ui| {
                        for p in &mut self.draft.ports {
                            ui.horizontal(|ui| {
                                ui.label(if p.dir == PortDir::In {
                                    "输入"
                                } else {
                                    "输出"
                                });
                                ui.text_edit_singleline(&mut p.name);
                            });
                        }
                        ui.horizontal(|ui| {
                            for (name, dir) in [("输入", PortDir::In), ("输出", PortDir::Out)] {
                                if ui.small_button(format!("＋ {name}")).clicked() {
                                    self.draft.ports.push(Port {
                                        id: format!("port_{}", new_id(Kind::Card)),
                                        name: name.into(),
                                        dir,
                                    });
                                }
                            }
                        });
                    });
                });
                let complete =
                    !self.field_name.trim().is_empty() || self.field_value.trim().is_empty();
                if !complete {
                    ui.weak("请补充属性名，或清空未命名的属性值。");
                }
                !self.draft.title.trim().is_empty() && complete
            },
        );
        if choice == Some(true) {
            self.apply_field();
            let mut card = self.draft.clone();
            card.title = card.title.trim().to_owned();
            card.body.retain(|block| {
                Some(&block.id) != self.empty_body_id.as_ref() || !block.text.trim().is_empty()
            });
            card.component_type = card
                .component_type
                .and_then(|s| (!s.trim().is_empty()).then(|| s.trim().to_owned()));
            // Keep navigation and layout updates made while this inspector was open.
            if let Some(existing) = db.cards.get(&card.id) {
                card.pos = existing.pos;
                card.parent_id = existing.parent_id.clone();
            }
            data::write(submit, db, card, "保存卡片")?;
        }
        Ok(choice.is_some())
    }

    fn apply_field(&mut self) {
        let key = self.field_name.trim();
        if key.is_empty() {
            return;
        }
        let value = self.field_value.trim();
        // Opening an existing field without editing must preserve its JSON type and provenance.
        let unchanged = self.draft.fields.get(key).is_some_and(|field| {
            field
                .value
                .as_str()
                .map_or_else(|| field.value.to_string() == value, |old| old == value)
        });
        if !unchanged {
            self.draft
                .fields
                .insert(key.to_owned(), Sourced::confirmed(value));
        }
        self.field_name.clear();
        self.field_value.clear();
    }
}

pub(super) struct EdgeEditor {
    from: PortRef,
    to: PortRef,
    style: EdgeStyle,
    label: String,
}
impl EdgeEditor {
    pub fn new(a: &Card, b: &Card) -> Self {
        let endpoint = |card: &Card, dir| PortRef {
            card: card.id.clone(),
            port: card
                .ports
                .iter()
                .find(|p| p.dir == dir)
                .map(|p| p.id.clone())
                .unwrap_or_default(),
        };
        Self {
            from: endpoint(a, PortDir::Out),
            to: endpoint(b, PortDir::In),
            style: EdgeStyle::Dataflow,
            label: String::new(),
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        submit: &mut Submit,
        db: &mut Db,
    ) -> Result<bool, String> {
        let choice = editor_dialog(
            ctx,
            Id::unique(("canvas_edge", &self.from.card, &self.to.card)),
            "连接卡片",
            "建立连线",
            |ui| {
                for (direction, endpoint) in
                    [(PortDir::Out, &mut self.from), (PortDir::In, &mut self.to)]
                {
                    if let Some(card) = db.cards.get(&endpoint.card) {
                        let side = if direction == PortDir::Out {
                            "从"
                        } else {
                            "到"
                        };
                        ui.strong(format!("{side} · {}", card.title));
                        let selected = card
                            .ports
                            .iter()
                            .find(|p| p.id == endpoint.port)
                            .map(|p| p.name.as_str())
                            .unwrap_or("请先在卡片详情中添加端口");
                        ComboBox::from_id_salt(("port", &card.id, side))
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                for port in card.ports.iter().filter(|p| p.dir == direction) {
                                    ui.selectable_value(
                                        &mut endpoint.port,
                                        port.id.clone(),
                                        &port.name,
                                    );
                                }
                            });
                    }
                }
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.style, EdgeStyle::Dataflow, "数据流");
                    ui.selectable_value(&mut self.style, EdgeStyle::Relation, "研究关系");
                });
                let is_flow = self.style == EdgeStyle::Dataflow;
                ui.weak(if is_flow {
                    "表示前一张卡的输出会传给后一张卡。"
                } else {
                    "请用连线名称说明两者的关系，例如“支持”或“依赖”。"
                });
                ui.add(
                    TextEdit::singleline(&mut self.label)
                        .hint_text(if is_flow {
                            "连线名称（选填）"
                        } else {
                            "连线名称（必填）"
                        })
                        .margin(egui::Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY),
                );
                !self.from.port.is_empty()
                    && !self.to.port.is_empty()
                    && (is_flow || !self.label.trim().is_empty())
            },
        );
        if choice == Some(true) {
            data::connect(
                submit,
                db,
                self.from.clone(),
                self.to.clone(),
                self.style,
                self.label.clone(),
            )?;
        }
        Ok(choice.is_some())
    }
}
