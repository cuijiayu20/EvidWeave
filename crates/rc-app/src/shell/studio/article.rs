use super::*;
#[derive(Clone)]
pub(super) struct ExternalConflict {
    pub disk_doc: Document,
    pub disk_title: Option<String>,
}
pub(super) struct Draft {
    pub original: Document,
    pub doc: Document,
    pub title: Option<String>,
    pub(super) due: Option<f64>,
    error: String,
    focus_key: Option<usize>,
    focus_body: Option<(usize, usize)>,
    pub(super) conflict: Option<ExternalConflict>,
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
    pub(super) fn load(st: &Studio, id: &str) -> Self {
        let doc = st.documents.get(id).cloned().unwrap_or_default();
        Self {
            original: doc.clone(),
            doc,
            title: st.names.get(id).cloned(),
            due: None,
            error: String::new(),
            focus_key: None,
            focus_body: None,
            conflict: None,
        }
    }
    pub(super) fn has_unsaved_edits(&self, st: &Studio, id: &str) -> bool {
        let local_doc = self.snapshot();
        let local_title = self.title.as_deref().map(str::trim);
        let disk_title = st.names.get(id).map(|s| s.trim());
        self.due.is_some() || local_doc != self.original || local_title != disk_title
    }
    pub(super) fn append_block(&mut self, block: Content, now: f64) {
        if matches!(self.doc.blocks.last(), Some(Content::Paragraph(s)) if s.is_empty()) {
            self.doc.blocks.pop();
        }
        self.doc.blocks.push(block);
        self.doc.blocks.push(Content::Paragraph(String::new()));
        if self.conflict.is_none() {
            self.due = Some(now);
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
            if d.conflict.is_some() {
                if now.is_none() {
                    let st = &db.project.as_ref().ok_or("当前项目已关闭")?.studio;
                    let graph = Library::new(db, &self.space_db, st);
                    if let Some(card) = graph.find(id) {
                        return Err(format!("「{}」的本地草稿与外部修改冲突。请打开这张卡，选择保留本地草稿或采用外部版本后再离开。", card.title));
                    }
                    // The source was removed externally. Preserve the draft without
                    // resurrecting deleted records or leaving the user stuck on exit.
                    let dir = store.root().join(".rc").join("drafts");
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let data = serde_json::to_vec_pretty(&serde_json::json!({
                        "id": id, "title": d.title, "doc": d.snapshot()
                    })).map_err(|e| e.to_string())?;
                    let path = dir.join(format!("{}.json", blake3::hash(&data)));
                    std::fs::write(&path, data).map_err(|e| e.to_string())?;
                    d.conflict = None;
                    return Err(format!("原卡已被移除，本地草稿已另存到 {}。可再次关闭。", path.display()));
                }
                continue;
            }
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
pub(super) fn format_markdown(g: &Library, st: &Studio, draft: Option<&Draft>, id: &str) -> String {
    let mut out = String::new();
    let title = draft
        .and_then(|d| d.title.as_deref())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| g.find(id).map(|c| c.title.as_str()))
        .unwrap_or(id);
    out.push_str(&format!("# {title}\n\n"));
    let doc = draft
        .map(Draft::snapshot)
        .or_else(|| st.documents.get(id).cloned())
        .unwrap_or_default();
    if !doc.properties.is_empty() {
        for (k, v) in &doc.properties {
            if !k.trim().is_empty() || !v.trim().is_empty() {
                out.push_str(&format!("- **{k}**: {v}\n"));
            }
        }
        out.push('\n');
    }
    for blk in &doc.blocks {
        match blk {
            Content::Heading(s) => out.push_str(&format!("## {s}\n\n")),
            Content::Paragraph(s) if !s.trim().is_empty() => out.push_str(&format!("{s}\n\n")),
            Content::Formula(s) => out.push_str(&format!("$$\n{s}\n$$\n\n")),
            Content::Table(rows) if !rows.is_empty() => {
                for (ri, r) in rows.iter().enumerate() {
                    out.push('|');
                    for cell in r {
                        out.push(' ');
                        out.push_str(&cell.replace('|', "\\|"));
                        out.push_str(" |");
                    }
                    out.push('\n');
                    if ri == 0 {
                        out.push('|');
                        for _ in r {
                            out.push_str(" --- |");
                        }
                        out.push('\n');
                    }
                }
                out.push('\n');
            }
            Content::Picture(path) => out.push_str(&format!("![]({path})\n\n")),
            Content::Mention(to) => {
                let target = g.find(to).map(|c| c.title.as_str()).unwrap_or(to);
                out.push_str(&format!("[[{target}]]\n\n"));
            }
            _ => {}
        }
    }
    out.trim_end().to_owned()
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
    if !edit {
        crate::views::table::show(ui, t, &|_, _| false, 14.);
        return;
    }
    let col_count = t[0].len();
    let default_w = ((ui.available_width() - 8.) / col_count as f32).max(122.);
    let widths_id = ui.scope_id().with("table_col_widths");
    let mut widths: Vec<f32> = ui
        .data(|d| d.get_temp::<Vec<f32>>(widths_id))
        .filter(|w| w.len() == col_count)
        .unwrap_or_else(|| vec![default_w; col_count]);
    egui::ScrollArea::horizontal()
        .id_salt(ui.scope_id().with("table_cells"))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (i, r) in t.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    for (ci, v) in r.iter_mut().enumerate() {
                        let cw = widths.get(ci).copied().unwrap_or(default_w).max(68.);
                        let cell_resp = Frame::NONE
                            .fill(if i == 0 { p.bg } else { p.panel })
                            .stroke(Stroke::new(0.5, p.line))
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width((cw - 17.).max(48.));
                                editline(ui, v, if i == 0 { "列名" } else { "数值或文字" });
                            });
                        if i == 0 {
                            let edge = Rect::from_min_max(
                                pos2(cell_resp.response.rect.right() - 3., cell_resp.response.rect.top()),
                                pos2(cell_resp.response.rect.right() + 3., cell_resp.response.rect.bottom()),
                            );
                            let drag = ui.interact(
                                edge,
                                widths_id.with(("col-resize", ci)),
                                Sense::drag(),
                            );
                            if drag.hovered() || drag.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                ui.painter().line_segment(
                                    [
                                        pos2(cell_resp.response.rect.right(), cell_resp.response.rect.top() + 2.),
                                        pos2(cell_resp.response.rect.right(), cell_resp.response.rect.bottom() - 2.),
                                    ],
                                    Stroke::new(2., p.flow),
                                );
                            }
                            if drag.dragged() {
                                if let Some(w) = widths.get_mut(ci) {
                                    *w = (*w + drag.drag_delta().x).clamp(68., 520.);
                                }
                            }
                        }
                    }
                });
            }
        });
    ui.data_mut(|d| d.insert_temp(widths_id, widths));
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
    if rows.first().is_none_or(|r| r.is_empty()) {
        return;
    }
    let cells: Vec<Vec<String>> = rows.iter().enumerate().map(|(i, r)| r.iter().enumerate().map(|(c, v)| {
        if i > 0 && c == 3 && !keys.is_empty() { v.replace(" 个百分点", " pp") } else { v.clone() }
    }).collect()).collect();
    let size = if ui.available_width() < 490. { 12.5 } else { 14. };
    let link = |i: usize, c: usize| (c == 0 || c == 3) && keys.get(i).copied().flatten().is_some();
    if let Some((i, _)) = crate::views::table::show(ui, &cells, &link, size) {
        if let Some(k) = keys.get(i).copied().flatten() {
            *action = Some(Go::Related(k.to_owned(), None));
        }
    }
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
        if d.conflict.is_none()
            && !d.has_unsaved_edits(st, id)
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
        if !self.docked && self.split_reserved_width > 0. {
            let avail = (ui.available_width() - self.split_reserved_width).max(260.);
            ui.set_max_width(avail);
        }
        if !self.docked && !self.reader_tabs.is_empty() {
            let tabs = self.reader_tabs.clone();
            egui::ScrollArea::horizontal()
                .id_salt("reader-tabs-strip")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        for tab_id in tabs {
                            let active = tab_id == id;
                            let title = g
                                .find(&tab_id)
                                .map(|c| c.title.as_str())
                                .unwrap_or(tab_id.as_str());
                            let short: String = if title.chars().count() > 18 {
                                format!("{}…", title.chars().take(17).collect::<String>())
                            } else {
                                title.to_owned()
                            };
                            Frame::NONE
                                .fill(if active { p.flow_bg } else { p.bg })
                                .stroke(Stroke::new(
                                    1.,
                                    if active { p.flow } else { p.line },
                                ))
                                .corner_radius(6)
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        let label = if active {
                                            text(&short, 12.5).strong().color(p.flow)
                                        } else {
                                            text(&short, 12.5).color(p.ink)
                                        };
                                        let resp = ui
                                            .add(Button::new(label).frame(false))
                                            .on_hover_text(format!(
                                                "{title}\n单击切换 · 右键在右栏对照打开"
                                            ));
                                        if resp.clicked() && !active {
                                            self.action = Some(Go::SwitchTab(tab_id.clone()));
                                        }
                                        resp.context_menu(|ui| {
                                            if ui.button("在右栏对照打开").clicked() {
                                                self.action = Some(Go::SplitRight(tab_id.clone()));
                                                ui.close();
                                            }
                                            if ui.button("关闭此标签").clicked() {
                                                self.action = Some(Go::CloseTab(tab_id.clone()));
                                                ui.close();
                                            }
                                        });
                                        if ui
                                            .add(
                                                Button::new(text("×", 12.).color(p.muted))
                                                    .frame(false),
                                            )
                                            .on_hover_text("关闭标签")
                                            .clicked()
                                        {
                                            self.action = Some(Go::CloseTab(tab_id.clone()));
                                        }
                                    });
                                });
                        }
                    });
                });
            ui.add_space(4.);
        }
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
            ui.menu_button(text("复制上下文 ▾", 13.5).color(p.flow), |ui| {
                ui.set_min_width(188.);
                for task in crate::cli_panel::CopyTask::ALL {
                    if ui.button(task.label()).clicked() {
                        self.action = Some(Go::CopyContext(vec![id.to_owned()], task));
                        ui.close();
                    }
                }
            });
            if link(ui, "复制全文") {
                self.action = Some(Go::CopyMarkdown(id.into()));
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
        let mut adopt_external = false;
        let mut keep_local = false;
        if let Some(ext) = d.conflict.clone() {
            ui.add_space(6.);
            Frame::NONE
                .fill(p.warn_bg)
                .stroke(Stroke::new(1., p.warn))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            text("外部已修改此卡片，已自动保留你的未保存草稿", 13.5)
                                .strong()
                                .color(p.ink),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("采用外部版本").clicked() {
                                adopt_external = true;
                            }
                            if theme::primary_button(ui, "保留本地草稿并保存").clicked() {
                                keep_local = true;
                            }
                        });
                    });
                    ui.collapsing("对照外部磁盘版本", |ui| {
                        if let Some(title) = &ext.disk_title {
                            if !title.is_empty() {
                                ui.label(text(format!("标题：{title}"), 13.).strong());
                            }
                        }
                        if ext.disk_doc.blocks.is_empty() && ext.disk_doc.properties.is_empty() {
                            ui.weak("（外部版本正文为空）");
                        } else {
                            for (k, v) in &ext.disk_doc.properties {
                                ui.weak(format!("{k}: {v}"));
                            }
                            for blk in &ext.disk_doc.blocks {
                                match blk {
                                    Content::Heading(s) => {
                                        ui.label(text(s, 14.).strong());
                                    }
                                    Content::Paragraph(s) if !s.trim().is_empty() => {
                                        ui.label(text(s, 13.));
                                    }
                                    Content::Formula(s) => {
                                        ui.monospace(s);
                                    }
                                    Content::Table(rows) => {
                                        ui.weak(format!("[表格 · {} 行]", rows.len()));
                                    }
                                    Content::Picture(path) => {
                                        ui.weak(format!("[图片 · {path}]"));
                                    }
                                    Content::Mention(to) => {
                                        ui.weak(format!("[引用 · {to}]"));
                                    }
                                    Content::Paragraph(_) => {}
                                }
                            }
                        }
                    });
                });
        }
        if adopt_external {
            *d = Draft::start(st, id);
            return false;
        }
        if keep_local {
            if let Some(ext) = d.conflict.take() {
                d.original = ext.disk_doc;
                save = true;
            }
        }
        ui.add_space(10.);
        let w = (ui.available_width() - 37.).clamp(195., if c.function { 1020. } else { 830. });
        egui::ScrollArea::vertical()
            .id_salt(("document", self.docked, id))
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
                        let is_external = st.external_instances.contains_key(id);
                        let report = if is_external {
                            Vec::new()
                        } else {
                            g.result_article(db, id, version)
                        };
                        if !is_external {
                            report_body(ui, db, &report, c.experiment, &mut self.action, store, &mut self.sample);
                        }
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
                        if is_external {
                            external_function_panel(ui, db, store, g, st, id, &mut self.action);
                        } else if let Some(inputs) =
                            st.functions.get(id).filter(|_| !st.is_sample_set(id))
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
                        if d.conflict.is_none()
                            && (save || d.doc != before || old_title != d.title)
                        {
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

fn external_function_panel(
    ui: &mut Ui,
    db: &Db,
    store: &Store,
    g: &Library,
    st: &Studio,
    id: &str,
    action: &mut Option<Go>,
) {
    use api::external;
    let Some(inst) = st.external_instances.get(id) else {
        return;
    };
    let p = Palette::from_ui(ui);
    let def = inst.definition(st);
    let inputs = st.functions.get(id).map(Vec::as_slice).unwrap_or(&[]);
    let current_digest = external::compute_input_digest(db, st, id);
    let stale = inst.is_stale(&current_digest);

    Frame::NONE
        .fill(p.bg)
        .stroke(Stroke::new(1., p.line))
        .corner_radius(10)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 24.).max(180.));
            ui.horizontal_wrapped(|ui| {
                let def_name = def.map(|d| d.name.as_str()).unwrap_or(&inst.definition_id);
                ui.strong(format!("{def_name} · v{}", inst.definition_version));
                if let Some(d) = def {
                    ui.weak(&d.implementation_ref);
                } else {
                    ui.colored_label(
                        p.warn,
                        "当前项目未注册该定义/脚本，仍保留已确认结果快照",
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (lbl, col) = match (&inst.result, stale) {
                        (None, _) => ("待计算", p.muted),
                        (Some(_), true) => ("待重算", p.warn),
                        (Some(_), false) => ("已确认", p.ok),
                    };
                    ui.label(text(lbl, 12.5).strong().color(col));
                });
            });

            if let Some(d) = st.external_defs.get(&inst.definition_id) {
                if d.version != inst.definition_version {
                    ui.add_space(4.);
                    Frame::NONE
                        .fill(p.warn_bg)
                        .stroke(Stroke::new(1., p.warn))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!(
                                    "检测到新定义版本 v{}（当前实例为 v{}，不会静默升级）",
                                    d.version, inst.definition_version
                                ));
                                if ui.small_button(format!("升级到 v{}", d.version)).clicked() {
                                    *action = Some(Go::UpgradeExternal(
                                        id.to_owned(),
                                        d.version.clone(),
                                    ));
                                }
                            });
                        });
                }
            }

            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!("输入记录（{}）：", inputs.len()));
                if inputs.is_empty() {
                    ui.weak("尚未连入卡片（在画布上拖圆点连入本卡）");
                }
                for inp in inputs {
                    let title = g.find(inp).map(|c| c.title.as_str()).unwrap_or(inp);
                    if link(ui, title) {
                        *action = Some(Go::Open(inp.clone()));
                    }
                }
            });
            if let Some(d) = def {
                if let Some(missing) = external::missing_input_hint(d, inputs.len()) {
                    ui.colored_label(p.warn, missing);
                }
            }

            // 可编辑参数区
            let param_keys: Vec<(String, String)> = if let Some(d) = def {
                d.parameters
                    .iter()
                    .map(|sp| (sp.key.clone(), sp.label.clone()))
                    .collect()
            } else {
                inst.parameters
                    .keys()
                    .map(|k| (k.clone(), k.clone()))
                    .collect()
            };
            if !param_keys.is_empty() {
                ui.add_space(4.);
                let draft_id = ui.make_persistent_id((
                    "ext-params-draft", db.project.as_ref().map(|p| &p.id), id,
                    &inst.definition_version, &inst.parameters
                ));
                let mut edits: BTreeMap<String, String> = ui
                    .data(|d| d.get_temp::<BTreeMap<String, String>>(draft_id))
                    .unwrap_or_else(|| {
                        param_keys
                            .iter()
                            .map(|(k, _)| {
                                let v = inst
                                    .parameters
                                    .get(k)
                                    .map(serde_json::Value::to_string)
                                    .unwrap_or_default();
                                (k.clone(), v)
                            })
                            .collect()
                    });
                ui.collapsing("参数配置", |ui| {
                    for (k, lbl) in &param_keys {
                        let entry = edits.entry(k.clone()).or_default();
                        ui.horizontal(|ui| {
                            ui.weak(format!("{lbl} ({k})"));
                            ui.add(
                                egui::TextEdit::singleline(entry)
                                    .desired_width(220.)
                                    .hint_text("输入数字、JSON 或文字"),
                            );
                        });
                    }
                    if ui.small_button("保存参数（需重新计算生效）").clicked() {
                        let parsed: BTreeMap<String, serde_json::Value> = edits
                            .iter()
                            .map(|(k, raw)| {
                                let val = serde_json::from_str::<serde_json::Value>(raw.trim())
                                    .unwrap_or_else(|_| serde_json::Value::String(raw.clone()));
                                (k.clone(), val)
                            })
                            .collect();
                        *action = Some(Go::SetExternalParams(id.to_owned(), parsed));
                    }
                });
                ui.data_mut(|d| d.insert_temp(draft_id, edits));
            }

            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(
                    ui,
                    if stale {
                        "复制重算任务给外部 AI"
                    } else {
                        "复制计算任务给外部 AI"
                    },
                )
                .on_hover_text("生成含当前输入指纹（input_digest）的任务 JSON 与提示词，仅复制不自动执行")
                .clicked()
                {
                    *action = Some(Go::CopyExternalTask(id.to_owned()));
                }
                if ui
                    .button("在审阅箱导入结果")
                    .on_hover_text("打开统一审阅箱粘贴或拖入外部脚本返回的结果 JSON")
                    .clicked()
                {
                    *action = Some(Go::OpenInboxPaste);
                }
                ui.weak(format!("当前输入指纹 {}", &current_digest[..12]));
            });
        });

    ui.add_space(10.);
    if let Some(res) = &inst.result {
        if stale {
            Frame::NONE
                .fill(p.warn_bg)
                .stroke(Stroke::new(1., p.warn))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.label(
                        text(
                            format!(
                                "输入或参数已变化（旧结果指纹 {} → 当前 {}）。下方保留上次已确认结果快照，请复制重算任务更新。",
                                &res.input_digest.chars().take(12).collect::<String>(),
                                &current_digest[..12]
                            ),
                            12.5,
                        )
                        .color(p.ink),
                    );
                });
            ui.add_space(6.);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(text("派生计算结果 · 非正式判定", 13.).strong().color(p.flow));
            ui.weak(format!(
                "状态：{} · 脚本：{} · 指纹：{}",
                res.status.label(),
                res.script_version,
                res.input_digest.chars().take(12).collect::<String>()
            ));
        });
        if !res.summary.trim().is_empty() {
            ui.add_space(4.);
            crate::math::show_rich_math_text(ui, &res.summary, 15.);
        }
        if let Some(reason) = &res.missing_reason {
            if !reason.trim().is_empty() {
                ui.colored_label(p.warn, format!("缺失说明：{reason}"));
            }
        }
        if let Some(src) = crate::views::external_result::show(ui, store, g, res) {
            *action = Some(Go::Open(src));
        }
        ui.add_space(6.);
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
