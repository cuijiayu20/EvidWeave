use super::data;
use crate::history::Submit;
use egui::{ComboBox, Context, Id, Modal, ScrollArea, TextEdit, Ui};
use rc_core::{
    new_id, Block, BlockKind, Card, Db, EdgeStyle, Kind, Port, PortDir, PortRef, Sourced,
};

fn editor_dialog(ctx: &Context, id: Id, title: &str, contents: impl FnOnce(&mut Ui)) {
    Modal::new(id).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.).clamp(160., 380.));
        ui.heading(title);
        ui.separator();
        ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 110.).max(150.))
            .show(ui, contents);
    });
}

pub(super) struct CardEditor {
    pub draft: Card,
    field_name: String,
    field_value: String,
}

impl CardEditor {
    pub fn new(card: Card) -> Self {
        Self {
            draft: card,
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
        let mut save = false;
        let mut cancel = false;
        editor_dialog(
            ctx,
            Id::unique(("canvas_card", &self.draft.model_id)),
            "卡片详情",
            |ui| {
                ui.label("名称");
                ui.text_edit_singleline(&mut self.draft.title);
                ui.label("组件类型");
                let tag = self.draft.component_type.get_or_insert_with(String::new);
                ui.add(TextEdit::singleline(tag).hint_text("用于跨模型匹配"));
                ui.separator();
                ui.label("说明（支持 $...$ 行内公式与 $$...$$ 独立公式）");
                for b in &mut self.draft.body {
                    ui.add(
                        TextEdit::multiline(&mut b.text)
                            .layouter(&mut crate::theme::body_layout)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                    if crate::math::contains_math(&b.text) {
                        crate::math::show_rich_math_text(ui, &b.text, crate::theme::BODY);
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
                ui.label("模型字段");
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
                ui.horizontal(|ui| {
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
                ui.separator();
                ui.horizontal(|ui| {
                    save = ui
                        .add_enabled(
                            !self.draft.title.trim().is_empty()
                                && (!self.field_name.trim().is_empty()
                                    || self.field_value.trim().is_empty()),
                            egui::Button::new("保存卡片"),
                        )
                        .clicked();
                    cancel = ui.button("取消").clicked();
                });
            },
        );
        if save {
            self.apply_field();
            let mut card = self.draft.clone();
            card.title = card.title.trim().to_owned();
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
        Ok(save || cancel)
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
        let mut cancel = false;
        let mut save = false;
        editor_dialog(
            ctx,
            Id::unique(("canvas_edge", &self.from.card)),
            "连接卡片",
            |ui| {
                for (direction, endpoint) in
                    [(PortDir::Out, &mut self.from), (PortDir::In, &mut self.to)]
                {
                    if let Some(card) = db.cards.get(&endpoint.card) {
                        ui.label(&card.title);
                        let selected = card
                            .ports
                            .iter()
                            .find(|p| p.id == endpoint.port)
                            .map(|p| p.name.as_str())
                            .unwrap_or("请先在卡片详情中添加端口");
                        ComboBox::from_id_salt(("port", &card.id))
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
                ui.add(TextEdit::singleline(&mut self.label).hint_text("连线名称"));
                ui.horizontal(|ui| {
                    save = ui
                        .add_enabled(
                            !self.from.port.is_empty()
                                && !self.to.port.is_empty()
                                && (self.style == EdgeStyle::Dataflow
                                    || !self.label.trim().is_empty()),
                            egui::Button::new("建立连线"),
                        )
                        .clicked();
                    cancel = ui.button("取消").clicked();
                });
            },
        );
        if save {
            data::connect(
                submit,
                db,
                self.from.clone(),
                self.to.clone(),
                self.style,
                self.label.clone(),
            )?;
        }
        Ok(save || cancel)
    }
}
