//! Add a card at a chosen position or create a tool from a loose wire.
use super::*;

pub(super) struct Quick {
    pub(super) pos: egui::Pos2,
    pub(super) at: Point,
    pub(super) query: String,
    pub(super) first: bool,
    pub(super) source: Option<Id>,
}

fn match_card(c: &Face, q: &str) -> bool {
    q.is_empty()
        || format!("{} {} {}", c.title, c.label, c.meta)
            .to_lowercase()
            .contains(q)
}

impl Desk {
    pub(super) fn focus_tool(&mut self, id: Id, mut inputs: Vec<Id>) {
        self.selection = vec![id.clone()];
        inputs.push(id);
        self.focus_set = inputs;
        self.reveal = None;
    }
    pub(super) fn quick_picker(&mut self, ui: &mut Ui, g: &Library, st: &Studio) {
        let Some(mut picker) = self.quick.take() else {
            return;
        };
        let mut choice = None;
        let mut open = true;
        let mut cancel = false;
        let at = picker.at;
        let layer = self.parent();
        let scene = self.scene().unwrap_or(Scene::Mixed);
        let board = g.tree.board(st, scene, layer);
        let dialog = egui::Window::new("添加到这里")
            .id(ui.make_persistent_id("studio-add-here"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .current_pos(picker.pos)
            .show(ui.ctx(), |ui| {
                ui.set_width(290.);
                let search = ui.add(
                    egui::TextEdit::singleline(&mut picker.query)
                        .hint_text("搜索组件、实验或功能")
                        .desired_width(f32::INFINITY),
                );
                if picker.first {
                    search.request_focus();
                }
                let q = picker.query.trim().to_lowercase();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                cancel = ui.input(|i| i.key_pressed(Key::Escape));
                if let Some(source) = picker.source.as_ref().and_then(|id| g.find(id)) {
                    ui.add(egui::Label::new(format!("连线起点 · {}", source.title)).truncate());
                } else if q.is_empty() && ui.button("＋ 新建笔记").clicked() {
                    choice = Some(Go::NoteAt(at));
                }
                let mut first = enter && !q.is_empty();
                ui.horizontal_wrapped(|ui| {
                    for kind in api::Tool::ALL {
                        if !q.is_empty() && !kind.label().to_lowercase().contains(&q) {
                            continue;
                        }
                        if ui.button(kind.label()).clicked() || first {
                            choice = Some(Go::NewFunction(kind, Some(at)));
                            first = false;
                        }
                    }
                });

                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(226.)
                    .show(ui, |ui| {
                        for c in g
                            .cards
                            .iter()
                            .filter(|c| {
                                match_card(c, &q)
                                    && picker
                                        .source
                                        .as_ref()
                                        .is_none_or(|source| !c.function && &c.id != source)
                                    && !layer.is_some_and(|id| g.tree.would_cycle(id, &c.id))
                            })
                            .take(60)
                        {
                            let on = board.contains_key(&c.id);
                            let name = format!(
                                "{}  ·  {}{}",
                                c.label,
                                c.title,
                                if on { "  · 已放入" } else { "" }
                            );
                            if ui
                                .add(Button::new(&name).frame(false).truncate())
                                .on_hover_text(&name)
                                .clicked()
                                || first
                            {
                                choice = Some(Go::Edit(
                                    scene,
                                    if let Some(src) = picker.source.clone() {
                                        Edit::PlaceConnected {
                                            src,
                                            dst: c.id.clone(),
                                            at,
                                        }
                                    } else {
                                        Edit::Place(c.id.clone(), at)
                                    },
                                ));
                                first = false;
                            }
                        }
                    });
            });
        if let Some(pick) = choice {
            if let Some(id) = picker.source {
                self.selection = vec![id];
            }
            self.action = Some(pick);
        } else if open
            && !cancel
            && (picker.first || !dialog.is_some_and(|w| w.response.clicked_elsewhere()))
        {
            picker.first = false;
            self.quick = Some(picker);
        }
    }
}
