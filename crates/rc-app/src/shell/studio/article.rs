use super::*;
pub(super) struct Draft {
    pub original: Document,
    pub doc: Document,
    pub title: Option<String>,
    due: Option<f64>,
    error: String,
    focus_key: Option<usize>,
    focus_body: Option<(usize, usize)>,
}
impl Draft {
    pub(super) fn begin_editing(&mut self) {
        if !matches!(self.doc.blocks.last(), Some(Content::Paragraph(_))) {
            self.doc.blocks.push(Content::Paragraph(String::new()));
        }
    }
    pub(super) fn start(st: &Studio, id: &str) -> Self {
        let mut d = Self::load(st, id);
        d.begin_editing();
        d
    }
    fn load(st: &Studio, id: &str) -> Self {
        let doc = st.documents.get(id).cloned().unwrap_or_default();
        Self {
            original: doc.clone(),
            doc,
            title: st.names.get(id).cloned(),
            due: None,
            error: String::new(),
            focus_key: None,
            focus_body: None,
        }
    }
    fn snapshot(&self) -> Document {
        let mut doc = self.doc.clone();
        if matches!(doc.blocks.last(),Some(Content::Paragraph(s)) if s.is_empty()) {
            doc.blocks.pop();
        }
        doc.properties
            .retain(|(k, v)| !k.trim().is_empty() || !v.is_empty());
        for (k, _) in &mut doc.properties {
            *k = k.trim().into();
        }
        doc
    }
}
impl App {
    pub(in crate::shell) fn save_articles(&mut self, ui: &Ui) {
        let now = ui.input(|i| i.time);
        let closing = ui.input(|i| i.viewport().close_requested());
        if let Err(err) = self.flush_articles((!closing).then_some(now)) {
            if closing {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            if closing
                || !self.desk.drafts.iter().any(|(k, d)| {
                    !d.error.is_empty()
                        && (self.sheet.as_ref().is_some_and(|(_, id)| k == id)
                            || self.desk.reader.as_ref() == Some(k))
                })
            {
                self.error = Some(err);
            }
        }
    }
    pub(in crate::shell) fn flush_articles(&mut self, now: Option<f64>) -> Result<()> {
        let Some((store, db)) = &mut self.project else {
            return Ok(());
        };
        let reader = self
            .sheet
            .as_ref()
            .map(|(_, k)| k)
            .or(self.desk.reader.as_ref());
        for (id, d) in &mut self.desk.drafts {
            let Some(due) = d.due else {
                if now.is_none() && !d.error.is_empty() {
                    return Err(d.error.clone());
                }
                continue;
            };
            if now.is_some_and(|t| t < due) && reader == Some(id) {
                continue;
            }
            d.due = None;
            let Some(st) = db.project.as_ref().map(|p| &p.studio) else {
                continue;
            };
            let doc = d.snapshot();
            let title = d.title.as_ref().map(|t| t.trim().to_string());
            if doc == d.original && title.as_ref() == st.names.get(id) {
                d.error.clear();
                continue;
            }
            let graph = Library::new(db, &self.space_db, st);
            let op = Edit::Write {
                id: id.clone(),
                original: d.original.clone(),
                doc: doc.clone(),
                title,
            };
            if let Err(err) = st
                .apply(db, &graph, Scene::Mixed, None, op)
                .and_then(|cmd| self.history.submit(store, db, cmd))
            {
                d.error = err.clone();
                return Err(err);
            }
            d.original = doc;
            d.error.clear();
        }
        Ok(())
    }
}
fn editline(ui: &mut Ui, value: &mut String, hint: &str) {
    ui.add(
        egui::TextEdit::singleline(value)
            .frame(Frame::NONE)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
}
fn draw_table(ui: &mut Ui, t: &mut Vec<Vec<String>>, edit: bool) {
    let p = Palette::from_ui(ui);
    if t.is_empty() || t[0].is_empty() {
        return;
    }
    egui::ScrollArea::horizontal()
        .id_salt(ui.scope_id().with("table_cells"))
        .show(ui, |ui| {
            let w = ((ui.available_width() - 4.) / t[0].len() as f32).max(122.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (i, r) in t.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    for v in r {
                        Frame::NONE
                            .fill(if i == 0 { p.bg } else { p.panel })
                            .stroke(Stroke::new(0.5, p.line))
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width(w - 17.);
                                if edit {
                                    editline(ui, v, if i == 0 { "列名" } else { "数值或文字" });
                                } else {
                                    ui.label(if i == 0 {
                                        text(&*v, 14.).strong()
                                    } else {
                                        text(&*v, 14.)
                                    });
                                }
                            });
                    }
                });
            }
        });
}
fn picture(
    ui: &mut Ui,
    store: &Store,
    path: &str,
    images: &mut BTreeMap<String, egui::TextureHandle>,
) -> egui::Response {
    if !images.contains_key(path) {
        let tex = api::image_path(store.root(), path)
            .ok()
            .and_then(|f| image::open(f).ok())
            .map(|img| {
                let img = img.thumbnail(1550, 1200).to_rgba8();
                ui.ctx().load_texture(
                    path,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        &img,
                    ),
                    Default::default(),
                )
            });
        if let Some(tex) = tex {
            images.insert(path.to_owned(), tex);
        }
    }
    if let Some(tex) = images.get(path) {
        ui.add(
            egui::Image::new(tex)
                .max_width(ui.available_width())
                .max_height(420.)
                .maintain_aspect_ratio(true)
                .sense(Sense::click()),
        )
    } else {
        ui.weak("图片不可用")
    }
}
mod editor;
use editor::contents;
fn compare_table(
    ui: &mut Ui,
    db: &Db,
    g: &Library,
    st: &Studio,
    id: &str,
    ids: &[Id],
    action: &mut Option<Go>,
) {
    let table = api::report(db, g, st, id);
    if st.tool(id) == api::Tool::Trend && table.series.len() > 1 {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.), Sense::hover());
        library::curve(
            ui.painter(),
            r.shrink(14.),
            &table.series,
            Palette::from_ui(ui).flow,
        );
    }
    ui.label(text(&table.note, 14.).color(Palette::from_ui(ui).flow));
    ui.add_space(6.);
    if ids.is_empty() {
        return;
    }
    egui::ScrollArea::horizontal()
        .id_salt("comparison-table")
        .show(ui, |ui| {
            let w = ((ui.available_width() - 170.) / ids.len() as f32).clamp(196., 380.);
            egui::Grid::new("dimensions")
                .striped(true)
                .spacing(vec2(16., 14.))
                .show(ui, |ui| {
                    ui.strong(st.tool(id).label());
                    for (id, name) in ids.iter().zip(&table.names) {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            if ui.link(name).clicked() && g.find(id).is_some() {
                                *action = Some(Go::Open(id.clone()));
                            }
                        });
                    }
                    ui.end_row();
                    for (name, values) in table.rows {
                        ui.vertical(|ui| {
                            ui.set_width(145.);
                            ui.label(text(name, 14.).strong());
                        });
                        for v in values {
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                ui.label(if v.is_empty() { "—" } else { &v });
                            });
                        }
                        ui.end_row();
                    }
                });
        });
}
impl Desk {
    pub(super) fn article(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        store: &Store,
        g: &Library,
        st: &Studio,
        id: &str,
    ) {
        let Some(c) = g.find(id) else {
            self.reader = self.stack.pop();
            return;
        };
        let p = Palette::from_ui(ui);
        let in_layer = self.parent().is_some();
        let home = if self.docked {
            "关闭"
        } else if in_layer {
            "返回画布"
        } else if self.reason_origin {
            "推理画布"
        } else {
            self.mode.name()
        };
        let d = self
            .drafts
            .entry(id.to_owned())
            .or_insert_with(|| Draft::load(st, id));
        if d.due.is_none()
            && d.error.is_empty()
            && (st.documents.get(id).cloned().unwrap_or_default() != d.original
                || d.title.as_deref().map(str::trim) != st.names.get(id).map(String::as_str))
        {
            *d = Draft::load(st, id);
        }
        d.begin_editing();
        let before = d.doc.clone();
        let old_title = d.title.clone();
        let mut close = false;
        let mut save = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        ui.horizontal_wrapped(|ui| {
            if self.docked && button(ui, if self.sheet_wide { "靠右" } else { "放大" }) {
                self.sheet_wide = !self.sheet_wide;
            }
            if link(
                ui,
                &format!(
                    "←  {}",
                    if self.stack.is_empty() {
                        home
                    } else {
                        "上一张卡"
                    }
                ),
            ) {
                close = true;
            }
            ui.weak(&c.label);
            if !self.docked && link(ui, "靠右") {
                self.action = Some(Go::Dock(id.into()));
            }
            library::records(
                ui,
                db,
                g,
                &[id.to_owned()],
                false,
                &mut self.action,
                &mut self.links_filter,
            );
            let children = g.tree.children(id);
            let open = if children.is_empty() {
                "添加子卡".to_owned()
            } else {
                format!("进入子卡 · {}", children.len())
            };
            if !self.docked && link(ui, &open) {
                self.action = Some(Go::Dive(id.into()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !d.error.is_empty() {
                    save |= link(ui, "重新保存");
                    if link(ui, "放弃草稿") {
                        *d = Draft::start(st, id);
                        return;
                    }
                } else if d.due.is_some() {
                    ui.weak("保存中…");
                }
                if db.versions.contains_key(id) && button(ui, "本版实测") {
                    self.action = Some(Go::Jump(Jump::VersionExperiments(id.into())));
                }
                if c.experiment && button(ui, "实验数据") {
                    self.action = Some(Go::Book(id.into()));
                }
                if !c.experiment && !c.function {
                    if let Some(jump) = crate::views::tree_focus::destination(db, id) {
                        if button(ui, "来源记录") {
                            self.action = Some(Go::Jump(jump));
                        }
                    }
                }
                if c.function && st.tool(id) == api::Tool::Compare {
                    if let Some(ids) = st.functions.get(id).filter(|ids| {
                        ids.len() == 2 && ids.iter().all(|i| db.experiments.contains_key(i))
                    }) {
                        if button(ui, "选择具体指标") {
                            self.action = Some(Go::Jump(Jump::CompareExperiments(ids.clone())));
                        }
                    }
                }
            });
        });
        if !ui.ctx().text_edit_focused()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|m| m.top_modal_layer().is_none())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            close = true;
        }
        if close {
            self.action = Some(Go::Back);
        }
        if !d.error.is_empty() {
            ui.colored_label(p.bad, &d.error);
        }
        ui.add_space(10.);
        let w = (ui.available_width() - 37.).clamp(195., if c.function { 1020. } else { 830. });
        egui::ScrollArea::vertical()
            .id_salt(("document", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(((ui.available_width() - w) * 0.5 - 8.).max(0.));
                    ui.vertical(|ui| {
                        ui.set_width(w.min(ui.available_width()));
                        ui.add_space(16.);
                        if let Some(title) = d.title.as_mut() {
                            ui.add(
                                egui::TextEdit::singleline(title)
                                    .frame(Frame::NONE)
                                    .font(FontId::proportional(25.))
                                    .desired_width(f32::INFINITY),
                            );
                        } else {
                            ui.label(text(&c.title, 26.).strong());
                        }
                        ui.add_space(10.);
                        let attrs = g.attributes(db, id);
                        let key_width = (ui.available_width() * 0.30).min(134.);
                        let mut field = |name: &str, value: &str| {
                            if value.trim().is_empty() {
                                return;
                            }
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(key_width, 20.),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.weak(name);
                                    },
                                );
                                ui.label(value);
                            });
                        };
                        if !attrs.iter().any(|(_, v)| v == &c.meta) && !c.meta.is_empty() {
                            field("信息", &c.meta);
                        }
                        for (key, value) in &attrs {
                            field(key, value);
                        }
                        if let Some(e) = db.experiments.get(id) {
                            field("目的", &e.purpose);
                            field("进度", &c.status);
                        }
                        let mut remove = None;
                        for (i, (key, value)) in d.doc.properties.iter_mut().enumerate() {
                            ui.push_id((id, "property", i), |ui| {
                                ui.horizontal_top(|ui| {
                                    let r = ui.add(
                                        egui::TextEdit::singleline(key)
                                            .frame(Frame::NONE)
                                            .text_color(p.muted)
                                            .hint_text("属性名")
                                            .desired_width(key_width),
                                    );
                                    if d.focus_key == Some(i) {
                                        r.request_focus();
                                        d.focus_key = None;
                                    }
                                    r.context_menu(|ui| {
                                        if ui.button("删除属性").clicked() {
                                            remove = Some(i);
                                            ui.close();
                                        }
                                    });
                                    ui.add(
                                        egui::TextEdit::multiline(value)
                                            .frame(Frame::NONE)
                                            .desired_rows(1)
                                            .hint_text("属性值")
                                            .desired_width(f32::INFINITY),
                                    );
                                });
                            });
                        }
                        if let Some(i) = remove {
                            d.doc.properties.remove(i);
                        }
                        if link(ui, "＋ 添加属性") {
                            d.focus_key = Some(d.doc.properties.len());
                            d.doc.properties.push(Default::default());
                            ui.ctx().request_repaint();
                        }
                        if let Some(flow) = g.graph.computations.get(id) {
                            playback::show(ui, id, flow);
                        }
                        if let Some(path) = g.pictures.get(id) {
                            picture(ui, store, path, &mut self.images);
                        }
                        if let Some(inputs) = st.functions.get(id) {
                            compare_table(ui, db, g, st, id, inputs, &mut self.action);
                        }
                        if let Some(e) = db.experiments.get(id) {
                            if !e.result.is_empty() || !e.design.is_empty() {
                                ui.collapsing("实验结果与设计", |ui| {
                                    for (heading, blocks) in
                                        [("实验结果", &e.result), ("实验设计", &e.design)]
                                    {
                                        if !blocks.is_empty() {
                                            ui.label(text(heading, 17.).strong());
                                            for b in blocks {
                                                crate::math::show_rich_math_text(ui, &b.text, 15.);
                                            }
                                        }
                                    }
                                    if link(ui, "修改实验记录") {
                                        self.action = Some(Go::Jump(Jump::EditTree(
                                            TreeEdit::Record(id.into()),
                                        )));
                                    }
                                });
                            }
                        } else if !c.function
                            && !c.body.is_empty()
                            && !attrs.iter().any(|(_, v)| v == &c.body)
                            && g.graph.nodes.get(id).is_some_and(|n| !n.body.is_empty())
                        {
                            ui.collapsing("来源说明", |ui| {
                                ui.label(&c.body);
                            });
                        }
                        ui.add_space(8.);
                        ui.separator();
                        ui.add_space(12.);
                        contents(ui, store, g, id, d, &mut self.images, &mut self.action);
                        if save || d.doc != before || old_title != d.title {
                            let instant = save
                                || close
                                || self.action.is_some()
                                || d.doc.blocks.len() != before.blocks.len();
                            d.due = Some(ui.input(|i| i.time) + if instant { 0. } else { 0.55 });
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(
                                    if instant { 0 } else { 560 },
                                ));
                        }
                        ui.add_space(92.);
                    });
                });
            });
    }
}
