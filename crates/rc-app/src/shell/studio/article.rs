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
    pub(super) fn focus_empty_note(&mut self) {
        self.begin_editing();
        if matches!(self.doc.blocks.as_slice(), [Content::Paragraph(t)] if t.is_empty()) {
            self.focus_body = Some((0, 0));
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
fn summary_table(
    ui: &mut Ui,
    rows: &[Vec<String>],
    keys: &[Option<&str>],
    action: &mut Option<Go>,
) {
    let Some(header) = rows.first().filter(|r| !r.is_empty()) else {
        return;
    };
    let p = Palette::from_ui(ui);
    let n = header.len();
    let viewport = ui.available_width();
    egui::ScrollArea::horizontal()
        .id_salt("report-values")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let wide_first = header[0]=="版本、轮次与切片";
            let w = viewport.max(if wide_first { 160.+(n-1) as f32*76. } else if keys.is_empty() {
                n as f32 * 86.
            } else {
                348.
            });
            let numeric = ((w - 120.) / 3.).clamp(73., 132.);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (i, row) in rows.iter().enumerate() {
                let key = keys.get(i).copied().flatten();
                let bg = if i == 0 {
                    p.flow_bg
                } else if i % 2 == 1 {
                    p.panel
                } else {
                    p.bg
                };
                Frame::NONE.fill(bg).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for (col, value) in row.iter().enumerate() {
                            let cell = if wide_first {
                                let first=(w*0.35).max(160.);
                                if col==0 {first} else {(w-first)/(n-1).max(1) as f32}
                            } else if keys.is_empty() {
                                w / n as f32
                            } else if col == 0 {
                                w - numeric * 3.
                            } else {
                                numeric
                            };
                            let compact = if !keys.is_empty() && col == 3 {
                                value.replace(" 个百分点", " pp")
                            } else {
                                value.clone()
                            };
                            ui.allocate_ui_with_layout(
                                vec2(cell, 24.),
                                egui::Layout::top_down(Align::Min),
                                |ui| {
                                    ui.add_space(4.);
                                    ui.horizontal_top(|ui| {
                                        ui.add_space(4.);
                                        ui.set_max_width((cell - 9.).max(18.));
                                        let size = if w < 490. { 12. } else { 14. };
                                        if let Some(k) = key.filter(|_| col == 0 || col == 3) {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        text(&compact, size).color(p.flow),
                                                    )
                                                    .frame(false)
                                                    .wrap(),
                                                )
                                                .on_hover_text(format!("{value} · 查看两侧评测"))
                                                .clicked()
                                            {
                                                *action = Some(Go::Related(k.to_owned(), None));
                                            }
                                        } else {
                                            let t = text(&compact, size);
                                            ui.add(
                                                egui::Label::new(if i == 0 {
                                                    t.strong()
                                                } else {
                                                    t
                                                })
                                                .wrap(),
                                            );
                                        }
                                    });
                                    ui.add_space(4.);
                                },
                            );
                        }
                    });
                });
            }
        });
}
fn report_body(
    ui: &mut Ui,
    db: &Db,
    rows: &[api::ReportLine],
    article: bool,
    action: &mut Option<Go>,
    store: &Store,
    preview: &mut Option<(String, Result<crate::views::image_anomaly::Preview>)>,
) {
    use api::ReportLine::*;
    let p = Palette::from_ui(ui);
    for (i, row) in rows.iter().enumerate() {
        ui.push_id(i, |ui| match row {
            Heading(s) => {
                ui.add_space(10.);
                ui.label(text(s, 17.).strong());
            }
            Text(s) => {
                crate::math::show_rich_math_text(ui, s, 15.);
            }
            Result(s) => {
                ui.add(egui::Label::new(text(s, 15.).strong().color(if article {p.ink}else{p.flow})).wrap());
            }
            Delta(kind,detail) => crate::views::version_detail::highlight(ui,kind,detail),
            Metrics(rows) => {
                let headings = vec![
                    "指标 / 对照".into(),
                    "参照".into(),
                    "实测".into(),
                    "差值".into(),
                ];
                let mut cells = vec![headings];
                let mut links = vec![None];
                for (key, label, left, right, delta) in rows {
                    cells.push(vec![
                        label.clone(),
                        left.clone(),
                        right.clone(),
                        delta.clone(),
                    ]);
                    links.push(Some(key.as_str()));
                }
                if article {links.fill(None);}
                summary_table(ui, &cells, &links, action);
            }
            Table(rows) => summary_table(ui, rows, &[], action),
            Warning(s) => {
                ui.colored_label(p.warn, s);
            }
            Framework(_, name) | Record(_,name) | Method(_,_,name) if article => {
                ui.add(egui::Label::new(text(name,15.).strong()).wrap());
            }
            Framework(id, name) => {
                ui.add_space(5.);
                if ui
                    .add(
                        egui::Button::new(text(name, 15.).strong().color(p.flow))
                            .wrap()
                            .frame(false),
                    )
                    .on_hover_text("查看此版本的框架")
                    .clicked()
                {
                    if let Some(jump) = crate::views::project_tree::architecture(db, id) {
                        *action = Some(Go::Jump(jump));
                    }
                }
            }
            Record(key, label) => {
                if ui.link(label).clicked() {
                    *action = Some(Go::Related(key.clone(), None));
                }
            }
            Method(version, map, label) => {
                if ui.link(label).clicked() {
                    *action = Some(Go::Jump(Jump::VersionMap {
                        version: version.clone(),
                        map: map.clone(),
                    }));
                }
            }
            Image(path) => {
                if preview.as_ref().is_none_or(|(key, _)| key != path) {
                    *preview = Some((
                        path.clone(),
                        crate::views::image_anomaly::Preview::from_sample(store, path),
                    ));
                }
                if let Some((_, image)) = preview {
                    match image {
                        Ok(pic) => pic.paint(ui, None, 420.),
                        Err(msg) => {
                            ui.colored_label(p.warn, msg.as_str());
                        }
                    }
                }
            }
            Details(label, more) => {
                ui.collapsing(label, |ui| {
                    report_body(ui, db, more, article, action, store, preview)
                });
            }
        });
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
                    let scopes = st.comparison_versions.get(id);
                    for (id, name) in ids.iter().zip(&table.names) {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            if ui.link(name).clicked() && g.find(id).is_some() {
                                *action = Some(Go::Related(
                                    id.clone(),
                                    scopes.and_then(|s| s.get(id)).cloned(),
                                ));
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
        placement: Option<&str>,
    ) -> bool {
        let Some(c) = g.find(id) else {
            self.reader = self.stack.pop();
            return false;
        };
        let mut insert = false;
        let p = Palette::from_ui(ui);
        let in_layer = self.parent().is_some();
        let version = self.sheet_version.as_deref();
        let destination = || {
            use rc_core::card_library::Location;
            if let Some(jump) = g
                .framework_version(db, id, version)
                .and_then(|key| crate::views::project_tree::architecture(db, &key))
            {
                return Go::Jump(jump);
            }
            if c.experiment {
                if let Some(v) = version.filter(|v| {
                    rc_core::card_library::relations::versions(db, id)
                        .iter()
                        .any(|k| k.as_str() == *v)
                }) {
                    return Go::Jump(Jump::VersionExperiment {
                        version: v.to_string(),
                        experiment: id.into(),
                    });
                }
                return Go::Jump(Jump::ExperimentResults(id.into()));
            }
            if let Some(Location::Eval { run }) = g.graph.locations.get(id) {
                return Go::Jump(Jump::RunEval {
                    run_id: run.clone(),
                    eval_id: Some(id.into()),
                });
            }
            if db.runs.contains_key(id) {
                return Go::Jump(Jump::RunEval {
                    run_id: id.into(),
                    eval_id: None,
                });
            }
            if db.comparisons.contains_key(id) {
                return Go::Jump(Jump::Comparison(id.into()));
            }
            let scoped = g.scope_version(db, id, version);
            if let Some(Location::Step { map, node }) = g.graph.locations.get(id) {
                return Go::Jump(if let Some(v) = scoped {
                    Jump::VersionStep {
                        version: v,
                        map: map.clone(),
                        node: node.clone(),
                    }
                } else {
                    Jump::MethodNode {
                        map_id: map.clone(),
                        node_id: node.clone(),
                    }
                });
            }
            if db.method_maps.contains_key(id) {
                return Go::Jump(if let Some(v) = scoped {
                    Jump::VersionMap {
                        version: v,
                        map: id.into(),
                    }
                } else {
                    Jump::MethodNode {
                        map_id: id.into(),
                        node_id: String::new(),
                    }
                });
            }
            if let Some(v) = scoped.filter(|_| {
                db.versions.contains_key(id)
                    || matches!(g.graph.locations.get(id), Some(Location::Component { .. }))
            }) {
                if let Some(base) = db.versions.get(&v).and_then(|v| v.baseline_id.clone()) {
                    return Go::Jump(Jump::BaselineComponent {
                        baseline_id: base,
                        version_id: v.clone(),
                        lineage_id: (id != v).then(|| id.to_owned()),
                    });
                }
            }
            Go::Dive(id.to_owned())
        };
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
                    if if self.docked {
                        self.sheet_stack.is_empty()
                    } else {
                        self.stack.is_empty()
                    } {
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
            if !c.experiment {crate::views::graph_canvas::relations_menu(ui, |ui| {
                ui.set_width(321.);
                if let Some((other, v)) = crate::views::graph_canvas::record_rows(
                    ui,
                    db,
                    g,
                    &[id.to_owned()],
                    version,
                    &mut self.links_filter,
                ) {
                    self.action = Some(Go::Related(other, v));
                }
            });}
            if let Some(label) = placement {
                if link(ui, label) {
                    insert = true;
                    save = true;
                }
            }
            let children = g.tree.children(id);
            let open = if children.is_empty() {
                "添加子卡".to_owned()
            } else {
                format!("进入子卡 · {}", children.len())
            };
            if !c.experiment && !self.docked && link(ui, &open) {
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
                if c.experiment && version.is_none() && button(ui, "指标明细") {
                    self.action = Some(destination());
                }
                if !self.docked && !c.experiment && !c.function {
                    if let Some(jump) = crate::views::tree_focus::destination(db, id) {
                        if button(ui, "来源记录") {
                            self.action = Some(Go::Jump(jump));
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
                        if !c.experiment && self.docked && (!self.sheet_wide || d.title.is_none()) {
                            if ui
                                .add(
                                    Button::new(text(&c.title, 23.).strong())
                                        .frame(false)
                                        .wrap(),
                                )
                                .on_hover_text("打开对应画布或原始记录")
                                .clicked()
                            {
                                self.action = Some(destination());
                            }
                            if db.baselines.contains_key(id) || db.versions.contains_key(id) {
                                if let Some(key) = g.framework_version(db, id, version) {
                                    if ui
                                        .link(format!(
                                            "查看框架 · {}",
                                            crate::views::tree_names::version_caption(db, &key)
                                        ))
                                        .clicked()
                                    {
                                        self.action = Some(destination());
                                    }
                                }
                            }
                            if c.experiment {
                                if let Some(ver) = version.and_then(|v| g.find(v)) {
                                    ui.weak(format!("来自版本 · {}", ver.title));
                                }
                            }
                        } else if let Some(title) = d.title.as_mut() {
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
                        let report = g.result_article(db, id, version);
                        report_body(ui, db, &report, c.experiment, &mut self.action, store, &mut self.sample);
                        if let Some(eid) = g
                            .graph
                            .issue_cards
                            .get(id)
                            .map(String::as_str)
                            .filter(|_| !c.experiment)
                        {
                            if link(ui, "记录失败样例") {
                                self.action =
                                    Some(Go::Sample(eid.into(), version.map(str::to_owned)));
                            }
                        }
                        if let Some(inputs) = st.functions.get(id).filter(|_| !st.is_sample_set(id))
                        {
                            compare_table(ui, db, g, st, id, inputs, &mut self.action);
                        }
                        let traced = c.experiment || db.versions.contains_key(id);
                        if traced {
                            ui.collapsing("补充代码溯源", |ui| {
                                for key in api::TRACE_FIELDS {
                                    let slot = d.doc.properties.iter().position(|(k, _)| k == key);
                                    let mut value = slot
                                        .map(|i| d.doc.properties[i].1.clone())
                                        .unwrap_or_default();
                                    ui.weak(key);
                                    let edit = egui::TextEdit::multiline(&mut value)
                                        .id_salt(("trace", id, key))
                                        .desired_rows(1)
                                        .hint_text("可补充，保留原始记录")
                                        .desired_width(f32::INFINITY);
                                    if ui.add(edit).changed() {
                                        match slot {
                                            Some(i) => d.doc.properties[i].1 = value,
                                            None => d.doc.properties.push((key.into(), value)),
                                        }
                                    }
                                }
                            });
                        }
                        let attrs = g.attributes(db, id);
                        let mut properties = |ui: &mut Ui| {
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
                                if d.doc.properties.iter().any(|(k, v)| k == key && v == value) {
                                    continue;
                                }
                                field(key, value);
                            }
                            if db.experiments.contains_key(id) {
                                field("进度", &c.status);
                            }
                            let mut remove = None;
                            for (i, (key, value)) in d.doc.properties.iter_mut().enumerate() {
                                if traced && api::TRACE_FIELDS.contains(&key.as_str()) {
                                    continue;
                                }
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
                        };
                        if report.is_empty() {
                            properties(ui);
                        } else {
                            ui.add_space(10.);
                            ui.collapsing("卡片属性", |ui| properties(ui));
                        }
                        if let Some(flow) = g.graph.computations.get(id) {
                            playback::show(ui, id, flow);
                        }
                        if let Some(path) = g.pictures.get(id) {
                            picture(ui, store, path, &mut self.images);
                        }
                        if report.is_empty()
                            && !c.function
                            && !c.body.is_empty()
                            && !attrs.iter().any(|(_, v)| v == &c.body)
                            && g.graph.nodes.get(id).is_some_and(|n| !n.body.is_empty())
                        {
                            crate::math::show_rich_math_text(ui, &c.body, 15.);
                        }
                        ui.add_space(8.);
                        ui.separator();
                        ui.add_space(12.);
                        if !report.is_empty() && !c.experiment {
                            ui.label(
                                text(
                                    if db.anomalies.contains_key(id) {
                                        "样例记录"
                                    } else {
                                        "补充记录"
                                    },
                                    17.,
                                )
                                .strong(),
                            );
                        }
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

        insert
    }
}

pub(super) struct SampleDraft {
    experiment: Id,
    version: Option<Id>,
    number: String,
    article: Draft,
}

impl Desk {
    pub(super) fn begin_sample(&mut self, st: &Studio, experiment: Id, version: Option<Id>) {
        let mut article = Draft::start(st, "");
        article.focus_empty_note();
        self.sample_draft = Some(SampleDraft {
            experiment,
            version,
            number: String::new(),
            article,
        });
    }
    pub(super) fn sample_editor(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        g: &Library,
        history: &mut crate::history::History,
    ) {
        let Some(d) = &mut self.sample_draft else {
            return;
        };
        let mut accept = false;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("sample-article")).show(ui.ctx(), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 90.).clamp(275., 650.));
            ui.horizontal_wrapped(|ui| {
                ui.heading("失败样例");
                egui::ComboBox::from_id_salt("sample-owner")
                    .selected_text(
                        db.experiments
                            .get(&d.experiment)
                            .map_or("选择实验", |e| e.title.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        for e in db.experiments.values() {
                            if ui
                                .selectable_value(&mut d.experiment, e.id.clone(), &e.title)
                                .changed()
                            {
                                d.version = None;
                            }
                        }
                    });
                let versions = rc_core::card_library::relations::versions(db, &d.experiment);
                if !versions.is_empty() {
                    egui::ComboBox::from_id_salt("sample-version")
                        .selected_text(
                            d.version
                                .as_deref()
                                .and_then(|v| g.find(v))
                                .map_or("整项实验", |c| c.title.as_str()),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut d.version, None, "整项实验");
                            for v in versions {
                                if let Some(c) = g.find(v) {
                                    ui.selectable_value(&mut d.version, Some(v.clone()), &c.title);
                                }
                            }
                        });
                }
            });
            editline(ui, &mut d.number, "样本编号 · 图片留空时自动编号");
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() * 0.55)
                .show(ui, |ui| {
                    ui.set_min_height(170.);
                    contents(
                        ui,
                        store,
                        g,
                        "sample-draft",
                        &mut d.article,
                        &mut self.images,
                        &mut None,
                    );
                });
            if !d.article.error.is_empty() {
                ui.colored_label(Palette::from_ui(ui).bad, &d.article.error);
            }
            ui.horizontal(|ui| {
                accept = ui
                    .add_enabled(!d.experiment.is_empty(), Button::new("保存样例"))
                    .clicked();
                cancel = ui.button("取消").clicked();
            });
        });
        if accept {
            let result = rc_core::issues::sample_article(
                db,
                store,
                &d.experiment,
                d.version.as_deref(),
                &d.number,
                d.article.snapshot(),
            )
            .and_then(|(id, cmd)| history.submit(store, db, cmd).map(|_| id));
            match result {
                Ok(id) => {
                    self.sample_draft = None;
                    self.individual_samples = true;
                    self.collection_query.clear();
                    crate::views::graph_canvas::request(
                        ui,
                        crate::views::graph_canvas::Inspect::Read(id),
                    );
                    ui.ctx().request_repaint();
                }
                Err(msg) => d.article.error = msg,
            }
        } else if cancel {
            self.sample_draft = None;
        }
    }
}
