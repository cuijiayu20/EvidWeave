use super::*;

pub(super) struct LayerVisit {
    pub id: Id,
    reader: Option<Id>,
    stack: Vec<Id>,
    selection: Vec<Id>,
    filter: String,
    category: String,
    outline: bool,
    functions: bool,
    pan: Vec2,
    zoom: f32,
}
impl LayerVisit {
    pub(super) fn from_record(&self) -> bool {
        self.reader.is_some()
    }
}
pub(super) struct GroupDraft {
    title: String,
    ids: Vec<Id>,
    request_focus: bool,
}
impl Desk {
    pub(super) fn parent(&self) -> Option<&str> {
        self.path.last().map(|v| v.id.as_str())
    }
    pub(super) fn scene(&self) -> Option<Scene> {
        if self.path.is_empty() {
            self.mode.scene()
        } else {
            Some(Scene::Mixed)
        }
    }
    pub(in crate::shell) fn descend(&mut self, id: Id) {
        self.pending_title = None;
        if let Some(i) = self.path.iter().position(|v| v.id == id) {
            self.up(i + 1);
            self.reader = None;
            self.stack.clear();
            return;
        }
        self.path.push(LayerVisit {
            id,
            reader: self.reader.take(),
            stack: std::mem::take(&mut self.stack),
            selection: std::mem::take(&mut self.selection),
            filter: std::mem::take(&mut self.filter),
            category: std::mem::take(&mut self.category),
            outline: self.outline_open,
            functions: self.functions_open,
            pan: self.pan[2],
            zoom: self.zoom[2],
        });
        self.quick = None;
        self.focus_set.clear();
        self.fit = false;
        self.functions_open = false;
        self.outline_open = false;
        self.pan[2] = Vec2::ZERO;
        self.zoom[2] = 1.;
        self.wire = None;
        self.moving = None;
        self.reveal = None;
    }
    pub(super) fn up(&mut self, n: usize) {
        self.quick = None;
        self.fit = false;
        self.focus_set.clear();
        while self.path.len() > n {
            let v = self.path.pop().unwrap();
            self.reader = v.reader;
            self.stack = v.stack;
            self.selection = v.selection;
            self.filter = v.filter;
            self.category = v.category;
            self.outline_open = v.outline;
            self.functions_open = v.functions;
            self.pan[2] = v.pan;
            self.zoom[2] = v.zoom;
        }
        self.wire = None;
        self.moving = None;
        self.reveal = None;
        self.pending_title = None;
    }
    pub(super) fn defer_title(&mut self, ui: &Ui, id: &str) {
        // Let a second click on the same title override the single-click document action.
        let wait = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        self.pending_title = Some((id.into(), ui.input(|i| i.time) + wait));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(wait));
    }
    pub(super) fn keys(&mut self, ui: &Ui) {
        if self.quick.is_some()
            || self.group.is_some()
            || ui.ctx().text_edit_focused()
            || egui::Popup::is_any_open(ui.ctx())
            || ui.memory(|m| m.top_modal_layer().is_some())
        {
            return;
        }
        if self.selection.len() >= 2
            && (self.scene().is_some() || self.mode == Mode::Lab)
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::G))
        {
            self.action = Some(Go::Group);
        }
        if self.selection.len() == 1 {
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E)) {
                self.action = Some(Go::EditRecord(self.selection[0].clone()));
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
                self.action = Some(Go::Open(self.selection[0].clone()));
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                self.action = Some(Go::Dive(self.selection[0].clone()));
            }
        }
        if !self.path.is_empty()
            && ui.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::COMMAND, Key::OpenBracket)
            })
        {
            self.action = Some(Go::Up(self.path.len() - 1));
        }
    }
    pub(super) fn header(&mut self, ui: &mut Ui, db: &Db, g: &Library, st: &Studio) {
        let len = self.path.len();
        let current = self.path[len - 1].id.clone();
        let p = Palette::from_ui(ui);
        let title = |key: &str| g.find(key).map_or("已移除", |f| f.title.as_str());
        ui.horizontal(|ui| {
            if button(ui, "← 上一层") {
                self.action = Some(Go::Up(len - 1));
            }
            ui.separator();
            let root = if self.reason_origin {
                "推理画布"
            } else {
                self.mode.name()
            };
            if link(ui, root) {
                self.action = Some(Go::Root);
            }
            let w = ui.available_width();
            let from = if w < 500. {
                len.saturating_sub(1)
            } else {
                len.saturating_sub(2)
            };
            if from > 0 {
                ui.menu_button("···", |ui| {
                    for (i, v) in self.path[..from].iter().enumerate() {
                        if ui.button(title(&v.id)).clicked() {
                            self.action = Some(Go::Up(i + 1));
                            ui.close();
                        }
                    }
                });
            }
            for (i, v) in self.path.iter().enumerate().skip(from) {
                ui.weak("/");
                let t = title(&v.id);
                let last = i + 1 == len;
                let r = ui
                    .add_sized(
                        [
                            ((w - 106.) / (len - from) as f32)
                                .clamp(68., 246.)
                                .min((t.chars().count() as f32 * 13.5 + 16.).max(48.)),
                            24.,
                        ],
                        Button::new(text(t, 13.).color(if last { p.ink } else { p.flow }))
                            .truncate()
                            .frame(false),
                    )
                    .on_hover_text(if last { "查看本卡记录" } else { t });
                if r.clicked() {
                    self.action = Some(if last {
                        Go::Open(current.clone())
                    } else {
                        Go::Up(i + 1)
                    });
                }
            }
        });
        ui.add_space(5.);
        ui.horizontal(|ui| {
            let label = title(&current);
            let width = (ui.available_width() * 0.34).clamp(88., 410.);
            ui.allocate_ui_with_layout(
                vec2(width, 30.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if ui
                        .add(
                            egui::Label::new(text(label, 20.).strong())
                                .truncate()
                                .sense(Sense::click()),
                        )
                        .on_hover_text(label)
                        .clicked()
                    {
                        self.action = Some(Go::Open(current.clone()));
                    }
                },
            );
            if db.versions.contains_key(&current) && link(ui, "本版实测") {
                self.action = Some(Go::Jump(Jump::VersionExperiments(current.clone())));
            }
            if link(ui, "查看记录") {
                self.action = Some(Go::Open(current.clone()));
            }
            self.canvas_bar(ui, db, g, st);
        });
        ui.horizontal(|ui| {
            if self.rail_closed && link(ui, "卡片库") {
                self.action = Some(Go::Sidebar);
            }
            ui.weak(format!("{} 张子卡", g.tree.children(&current).len()));
            if st
                .layers
                .get(&current)
                .is_some_and(|l| !l.hidden.is_empty())
                && link(ui, "恢复默认子卡")
            {
                self.action = Some(Go::Edit(Scene::Mixed, Edit::ResetLayer));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(text("点标题看记录    ·    双击进入子卡", 12.5).color(p.muted));
            });
        });
        ui.add_space(6.);
    }
    pub(super) fn start_group(&mut self) {
        if self.selection.len() >= 2 {
            self.group = Some(GroupDraft {
                title: String::new(),
                ids: self.selection.clone(),
                request_focus: true,
            });
        }
    }
    pub(super) fn group_modal(&mut self, ui: &mut Ui, g: &Library) {
        let from_lab = false;
        let Some(d) = &mut self.group else { return };
        let mut accept = false;
        let mut cancel = false;
        let win = egui::Modal::new(egui::Id::unique("make-composite-card")).show(ui.ctx(), |ui| {
            ui.set_width(375.);
            ui.heading("组成一张卡片");
            ui.add_space(9.);
            let r = ui.add(
                egui::TextEdit::singleline(&mut d.title)
                    .hint_text("给组合卡起个名字")
                    .desired_width(f32::INFINITY),
            );
            if d.request_focus {
                r.request_focus();
                d.request_focus = false;
            }
            ui.add_space(6.);
            for id in d.ids.iter().take(4) {
                if let Some(c) = g.find(id) {
                    ui.add(egui::Label::new(format!("{}   ·   {}", c.label, c.title)).truncate());
                }
            }
            if d.ids.len() > 4 {
                ui.weak(format!("共 {} 张卡", d.ids.len()));
            }
            ui.add_space(8.);
            ui.weak(if from_lab {
                "组合卡放入综合画布，原实验保留。"
            } else {
                "本层只保留组合卡。双击可进入，子卡的记录和关联不变。"
            });
            ui.add_space(10.);
            ui.horizontal(|ui| {
                if ui.button("取消").clicked() {
                    cancel = true;
                }
                let placed = ui
                    .add_enabled(!d.title.trim().is_empty(), Button::new("创建组合卡"))
                    .clicked();
                accept = !d.title.trim().is_empty()
                    && (placed || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            });
        });
        if accept {
            let draft = self.group.take().unwrap();
            self.action = Some(Go::Edit(
                self.scene().unwrap_or(Scene::Mixed),
                Edit::Group {
                    id: api::fresh(),
                    title: draft.title,
                    children: draft.ids,
                    from_lab,
                },
            ));
        } else if cancel || win.should_close() {
            self.group = None;
        }
    }
    pub(super) fn outline(&mut self, ui: &mut Ui, g: &Library, st: &Studio, scene: Scene) {
        let root = self.parent().map(str::to_string);
        let path = self.path.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        let p = Palette::from_ui(ui);
        let mut stack = if let Some(key) = &root {
            g.tree
                .children(key)
                .iter()
                .rev()
                .map(|k| vec![k.clone()])
                .collect::<Vec<_>>()
        } else {
            let map = g.tree.board(st, scene, None);
            let mut v = map.keys().map(|k| vec![k.clone()]).collect::<Vec<_>>();
            v.sort_by(|a, b| {
                map[&b[0]]
                    .y
                    .total_cmp(&map[&a[0]].y)
                    .then(map[&b[0]].x.total_cmp(&map[&a[0]].x))
            });
            v
        };
        if stack.is_empty() {
            ui.weak("这里还没有卡片。切到卡片列表添加。");
        }
        egui::ScrollArea::vertical()
            .id_salt(("structure-list", &path))
            .show(ui, |ui| {
                while let Some(route) = stack.pop() {
                    let id = route.last().unwrap();
                    let Some(card) = g.find(id) else { continue };
                    let children = g.tree.children(id);
                    let key = ui.make_persistent_id(("show-kids", &path, &route));
                    let mut expanded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
                    ui.push_id(&route, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.;
                            ui.add_space((route.len() - 1).min(5) as f32 * 11.);
                            if children.is_empty() {
                                ui.add_space(19.);
                            } else if ui
                                .add_sized(
                                    [19., 26.],
                                    Button::new(if expanded { "▾" } else { "▸" }).frame(false),
                                )
                                .clicked()
                            {
                                expanded = !expanded;
                                ui.data_mut(|d| d.insert_temp(key, expanded));
                            }
                            let hit = ui.add(
                                Button::new(text(&card.title, 13.5).color(if expanded {
                                    p.flow
                                } else {
                                    p.ink
                                }))
                                .truncate()
                                .frame(false),
                            );

                            if hit.clicked() {
                                self.action = Some(if children.is_empty() {
                                    Go::Open(id.clone())
                                } else {
                                    Go::Follow(route.clone())
                                });
                            }
                            hit.context_menu(|ui| card_menu(ui, card, &mut self.action));
                            hit.on_hover_text(format!(
                                "{} · {} 张子卡\n右键查看记录",
                                card.label,
                                children.len()
                            ));
                        })
                    });
                    if expanded {
                        for child in children.iter().rev() {
                            let mut r = route.clone();
                            r.push(child.clone());
                            stack.push(r);
                        }
                    }
                }
            });
    }
}
