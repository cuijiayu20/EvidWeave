//! Workspace controls and drawing. The core owns all changes and relationships.
use super::rail::{row, Icon};
use super::*;
use crate::views::{
    project_tree::{desk::cell, Edit as TreeEdit, View},
    JumpTarget as Jump,
};
use egui::{pos2, Align, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use rc_core::{
    studio::{self as api, Content, Document, Edit, Face, Library, Point, Scene, Studio},
    Id,
};
use theme::{text, Palette};
mod article;
mod canvas;
mod dashboard;
mod depth;
mod explorer;
mod library;
mod playback;
mod sheet;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Hash)]
pub(super) enum Mode {
    #[default]
    Home,
    Lab,
    // Older launch shortcut. Opens the tools list on the mixed canvas.
    Compare,
    Mixed,
    Book,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Home => "项目总览",
            Self::Lab => "实验画布",
            Self::Compare | Self::Mixed => "综合画布",
            Self::Book => "实验笔记",
        }
    }
    fn scene(self) -> Option<Scene> {
        match self {
            Self::Lab => Some(Scene::Lab),
            Self::Compare | Self::Mixed => Some(Scene::Mixed),
            _ => None,
        }
    }
}
#[derive(Default)]
pub(super) struct Desk {
    pub mode: Mode,
    pub(super) return_to: Option<Mode>,
    pub reader: Option<Id>,
    stack: Vec<Id>,
    selection: Vec<Id>,
    filter: String,
    category: String,
    action: Option<Go>,
    pan: [Vec2; 3],
    zoom: [f32; 3],
    path: Vec<depth::LayerVisit>,
    group: Option<depth::GroupDraft>,
    pending_title: Option<(Id, f64)>,
    outline_open: bool,
    docked: bool,
    sheet_wide: bool,
    sheet_stack: Vec<Id>,
    origin_page: Option<Page>,
    quick: Option<explorer::Quick>,
    fit: bool,
    focus_set: Vec<Id>,
    functions_open: bool,
    links_filter: String,
    rail_closed: bool,
    pub(super) reason_origin: bool,
    marquee: Option<egui::Pos2>,
    moving: Option<(Id, Point)>,
    wire: Option<Id>,
    drafts: BTreeMap<Id, article::Draft>,
    images: BTreeMap<String, egui::TextureHandle>,
    notice: Option<(String, f64)>,
    pub(super) focus_search: bool,
    reveal: Option<Id>,
}
enum Go {
    Dive(Id),
    Up(usize),
    Root,
    Sidebar,
    Follow(Vec<Id>),
    Browse(Id),
    EditRecord(Id),
    Dock(Id),
    Group,
    Mode(Mode),
    Open(Id),
    Back,
    Book(Id),
    Tree(View),
    Page(Page),
    Jump(Jump),
    Edit(Scene, Edit),
    NewNote,
    NoteAt(Point),
    NewFunction(api::Tool, Option<Point>),
    Pair(Vec<Id>),
}
struct Drag(Id);
fn link(ui: &mut Ui, label: &str) -> bool {
    ui.add(egui::Button::new(text(label, 14.).color(Palette::from_ui(ui).flow)).frame(false))
        .clicked()
}
fn button(ui: &mut Ui, label: &str) -> bool {
    ui.add(egui::Button::new(text(label, 14.)).frame(false))
        .clicked()
}
fn line(ui: &Ui, r: Rect, s: &str, size: f32, ink: Color32, lines: usize) {
    if r.width() <= 1. || !ui.is_rect_visible(r) {
        return;
    }
    let mut job = egui::text::LayoutJob::simple(
        s.split_whitespace().collect::<Vec<_>>().join(" "),
        FontId::proportional(size),
        ink,
        r.width(),
    );
    job.wrap.max_rows = lines;
    job.wrap.break_anywhere = true;
    let g = ui.painter().layout_job(job);
    ui.painter()
        .with_clip_rect(r.intersect(ui.clip_rect()))
        .galley(r.min, g, ink);
}
fn panel(ui: &Ui) -> Frame {
    theme::card_frame(&Palette::from_ui(ui))
        .inner_margin(16)
        .corner_radius(12)
}
fn toggle(sel: &mut Vec<Id>, id: &Id, multiple: bool) {
    let seen = sel.contains(id);
    if !multiple {
        sel.clear();
    }
    if seen {
        sel.retain(|i| i != id)
    } else {
        sel.push(id.clone());
    }
}
fn card_menu(ui: &mut Ui, c: &Face, action: &mut Option<Go>) {
    ui.set_min_width(142.);
    if ui.button("进入子卡片").clicked() {
        *action = Some(Go::Dive(c.id.clone()));
        ui.close();
    }
    if ui.button("查看记录").clicked() {
        *action = Some(Go::Open(c.id.clone()));
        ui.close();
    }
    if ui.button("写笔记").clicked() {
        *action = Some(Go::EditRecord(c.id.clone()));
        ui.close();
    }
    if c.experiment {
        if ui.button("查看实验结果").clicked() {
            *action = Some(Go::Book(c.id.clone()));
            ui.close();
        }
        if ui.button("编辑实验记录").clicked() {
            *action = Some(Go::Jump(Jump::EditTree(TreeEdit::Record(c.id.clone()))));
            ui.close();
        }
        if ui.button("关联版本和运行").clicked() {
            *action = Some(Go::Jump(Jump::EditExperimentLinks(c.id.clone())));
            ui.close();
        }
    }
    if ui.button("复制标题").clicked() {
        ui.ctx().copy_text(c.title.clone());
        ui.close();
    }
}

impl App {
    pub(super) fn tracking_shortcuts(&self, ui: &mut Ui) -> Option<View> {
        let mut dest = None;
        ui.spacing_mut().item_spacing.y = 1.;
        for (label, view, icon) in [
            ("版本树", View::Versions, Icon::Branch),
            ("问题树", View::Questions, Icon::Question),
            ("实验树", View::Experiments, Icon::Lab),
            ("组件目录", View::Components, Icon::Grid),
        ] {
            if row(ui, icon, label, false).clicked() {
                dest = Some(view);
            }
        }
        ui.add_space(5.);
        ui.separator();
        ui.add_space(5.);
        dest
    }
    pub(super) fn browse_tree_card(&mut self, id: Id) {
        if self.desk.scene().is_none() {
            self.desk.change(Mode::Mixed);
        }
        self.desk.reader = None;
        self.desk.stack.clear();
        self.desk.action = Some(Go::Browse(id));
        self.go_section(None);
    }
    pub(super) fn compare_on_board(&mut self, ids: Vec<Id>) {
        if ids.is_empty() {
            return;
        }
        if self.desk.scene().is_none() {
            self.desk.change(Mode::Mixed);
        }
        self.desk.reader = None;
        self.desk.stack.clear();
        self.desk.action = Some(Go::Pair(ids));
        self.go_section(None);
    }
    pub(super) fn initial_canvas(&mut self, mode: Mode) {
        self.desk.change(mode);
    }
    pub(super) fn in_studio(&self) -> bool {
        self.in_notebook() && self.desk.mode != Mode::Book
    }
    pub(super) fn studio_mode(&mut self, m: Mode) {
        self.desk.change(m);
        self.go_section(None);
    }
    pub(super) fn studio_side(&mut self, ui: &mut Ui) {
        let p = Palette::from_ui(ui);
        if self.desk.reader.is_none() && self.desk.scene().is_some() {
            if let Some((_, db)) = &self.project {
                let st = &db.project.as_ref().unwrap().studio;
                let g = Library::new(db, &self.space_db, st);
                self.desk.catalog(ui, &g, st);
            }
            return;
        }
        ui.spacing_mut().item_spacing.y = 2.;
        let mut choice = None;
        for (mode, icon) in [
            (Mode::Home, Icon::Pulse),
            (Mode::Lab, Icon::Lab),
            (Mode::Mixed, Icon::Grid),
        ] {
            if row(ui, icon, mode.name(), self.desk.mode == mode).clicked() {
                choice = Some(Go::Mode(mode));
            }
        }
        if row(ui, Icon::Canvas, "推理画布", false).clicked() {
            choice = Some(Go::Page(Page::Metro));
        }
        ui.add_space(12.);
        ui.separator();
        ui.add_space(9.);
        ui.label(text("研究追踪", 12.).strong().color(p.muted));
        if let Some(view) = self.tracking_shortcuts(ui) {
            choice = Some(Go::Tree(view));
        }
        let hit = row(ui, Icon::More, "更多工具", false);
        egui::Popup::menu(&hit).show(|ui| self.tools(ui));
        if let Some(a) = choice {
            self.desk.action = Some(a);
        }
        if ui.available_height() > 56. {
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| self.rail_footer(ui));
        }
    }
    pub(super) fn refresh_cards(&mut self, ui: &Ui) {
        if let Err(e) = self.flush_articles(None) {
            self.error = Some(e);
            return;
        }
        let Some((store, db)) = &mut self.project else {
            return;
        };
        let Some(project) = db.project.as_mut() else {
            return;
        };
        let result = fs::read(store.root().join(rc_core::store::PROJECT_FILE))
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Project>(&b).map_err(|e| e.to_string()));
        match result {
            Ok(fresh) if fresh.id == project.id => {
                if fresh.studio != project.studio {
                    project.studio = fresh.studio;
                    self.desk.notify(ui, "已更新卡片和总览");
                    ui.ctx().request_repaint();
                }
            }
            Ok(_) => self.error = Some("项目已切换，请重新打开".into()),
            Err(e) => self.error = Some(format!("刷新卡片失败 · {e}")),
        }
    }
    pub(super) fn studio_page(&mut self, ui: &mut Ui) {
        let Some((store, db)) = &mut self.project else {
            return;
        };
        let Some(project) = &db.project else { return };
        let st = &project.studio;
        let graph = Library::new(db, &self.space_db, st);
        let desk = &mut self.desk;
        desk.rail_closed = self.rail_hidden;
        if let Some(i) = desk.path.iter().position(|v| graph.find(&v.id).is_none()) {
            desk.up(i);
        }
        if desk.reader.is_none() {
            desk.keys(ui);
            if let Some(scene) = desk.scene() {
                let visible = graph.tree.board(st, scene, desk.parent());
                desk.selection.retain(|id| visible.contains_key(id));
            }
        }
        if let Some(id) = desk.reader.clone() {
            desk.article(ui, db, store, &graph, st, &id);
        } else if desk.parent().is_some() {
            desk.header(ui, db, &graph, st);
            desk.board(ui, db, &graph, st);
        } else {
            ui.horizontal(|ui| {
                if self.rail_hidden && button(ui, "侧栏") {
                    self.rail_hidden = false;
                }
                let current = desk.mode;
                let title = ui.add(
                    Button::new(
                        text(
                            format!(
                                "{}  ▾",
                                if current == Mode::Home {
                                    st.dashboard
                                        .as_ref()
                                        .map_or(current.name(), |d| d.title.as_str())
                                } else {
                                    current.name()
                                }
                            ),
                            22.,
                        )
                        .strong(),
                    )
                    .frame(false)
                    .truncate(),
                );
                egui::Popup::menu(&title).show(|ui| desk.switcher(ui));
                if current == Mode::Home {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(ui, "＋ 新建实验").clicked() {
                            desk.action =
                                Some(Go::Jump(Jump::EditTree(TreeEdit::Experiment(None))));
                        }
                        if button(ui, "统计分析") {
                            desk.action = Some(Go::Page(Page::Statistics));
                        }
                    });
                } else {
                    desk.canvas_bar(ui, db, &graph, st);
                }
            });
            ui.add_space(14.);
            match desk.mode {
                Mode::Home => desk.home(ui, db, &graph, st),
                Mode::Lab | Mode::Mixed | Mode::Compare => desk.board(ui, db, &graph, st),
                Mode::Book => {}
            }
        }
        if let Some((msg, until)) = &desk.notice {
            if ui.input(|i| i.time) < *until {
                egui::Area::new(egui::Id::unique("studio-status"))
                    .anchor(Align2::CENTER_BOTTOM, vec2(0., -34.))
                    .order(egui::Order::Tooltip)
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        panel(ui).show(ui, |ui| {
                            ui.label(msg);
                        });
                    });
            }
        }
        if desk.reader.is_none() && desk.scene().is_some() {
            desk.quick_picker(ui, &graph, st);
        }
        desk.group_modal(ui, &graph);
        if desk.action.is_some()
            || ui.input(|i| {
                i.pointer.any_pressed() && !i.pointer.any_released()
                    || i.pointer.is_decidedly_dragging()
            })
        {
            desk.pending_title = None;
        } else if let Some((id, when)) = &desk.pending_title {
            if ui.input(|i| i.time) >= *when {
                desk.action = Some(Go::Open(id.clone()));
                desk.pending_title = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        (when - ui.input(|i| i.time)).max(0.001),
                    ));
            }
        }
        let Some(action) = desk.action.take() else {
            return;
        };
        ui.ctx().request_repaint();
        let mut edit = None;
        match action {
            Go::Dock(id) => {
                desk.reader = None;
                desk.stack.clear();
                desk.sheet_wide = false;
                crate::views::graph_canvas::request(
                    ui,
                    crate::views::graph_canvas::Inspect::Read(id),
                );
            }
            Go::Mode(m) => {
                if m == desk.mode && desk.scene().is_some() {
                    desk.up(0);
                    desk.reader = None;
                    desk.stack.clear();
                } else {
                    desk.change(m);
                }
            }
            Go::Browse(id) => {
                if graph.find(&id).is_none() {
                    return;
                }
                if graph.tree.children(&id).is_empty() || desk.parent() == Some(id.as_str()) {
                    desk.reader = Some(id);
                } else {
                    // Browsing siblings is not a containment operation.
                    if !desk
                        .parent()
                        .is_some_and(|p| graph.tree.children(p).contains(&id))
                    {
                        desk.up(0);
                        desk.reader = None;
                        desk.stack.clear();
                    }
                    desk.descend(id);
                }
            }
            Go::Sidebar => self.rail_hidden = false,
            Go::Group => desk.start_group(),
            Go::Dive(id) => {
                self.sheet = None;
                if graph.find(&id).is_some() {
                    desk.descend(id);
                }
            }
            Go::Follow(route) => {
                for id in route {
                    desk.descend(id);
                }
            }
            Go::Root | Go::Up(0) if desk.origin_page.is_some() => {
                let page = desk.origin_page.take().unwrap();
                desk.up(0);
                desk.reader = None;
                self.page = page;
                return;
            }
            Go::Root | Go::Up(0)
                if desk.reason_origin
                    && (matches!(action, Go::Root)
                        || desk.path.first().is_none_or(|v| !v.from_record())) =>
            {
                desk.change(Mode::Home);
                self.dispatch(Action::Page(Page::Metro));
                return;
            }
            Go::Root => {
                desk.up(0);
                desk.stack.clear();
                desk.reader = None;
            }
            Go::Up(n) => desk.up(n),
            Go::Tree(view) => {
                self.go_section(Some(view));
                return;
            }
            Go::Page(p) => {
                if p == Page::Phenomena {
                    self.research.phen_tab = 1;
                }
                if p == Page::Statistics {
                    self.statistics.path = false;
                }
                self.dispatch(Action::Page(p));
                return;
            }
            Go::Book(id) => {
                self.book.select(id);
                desk.return_to = Some(desk.mode);
                desk.mode = Mode::Book;
                return;
            }
            Go::Jump(j) => {
                self.jump_from_tree(j);
                return;
            }
            Go::EditRecord(id) => {
                if let Some(prev) = desk.reader.take().filter(|prev| prev != &id) {
                    desk.stack.push(prev);
                }
                let draft = desk
                    .drafts
                    .entry(id.clone())
                    .or_insert_with(|| article::Draft::start(st, &id));
                draft.begin_editing();
                desk.reader = Some(id);
                desk.wire = None;
            }
            Go::Open(id) => {
                self.sheet = None;
                if let Some(prev) = desk.reader.take() {
                    if prev != id {
                        desk.stack.push(prev);
                    }
                }
                desk.reader = Some(id);
                desk.wire = None;
            }
            Go::Back => {
                desk.reader = desk.stack.pop();
                if desk.reason_origin && desk.parent().is_none() && desk.reader.is_none() {
                    desk.change(Mode::Home);
                    self.dispatch(Action::Page(Page::Metro));
                    return;
                }
            }
            Go::Pair(ids) => {
                if desk.scene().is_none() {
                    desk.change(Mode::Mixed);
                }
                edit = Some((desk.scene().unwrap_or(Scene::Mixed), Edit::Pair(ids)));
            }
            Go::Edit(s, Edit::Place(id, _)) if desk.scene().is_none() => {
                let at = graph
                    .tree
                    .board(st, s, None)
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| desk.free(st, &graph, s, false));
                desk.change(Mode::Mixed);
                edit = Some((s, Edit::Place(id, at)));
            }
            Go::Edit(s, op) => edit = Some((s, op)),
            Go::NewNote | Go::NoteAt(_) | Go::NewFunction(..) => {
                let (tool, drop) = match action {
                    Go::NewFunction(tool, drop) => (Some(tool), drop),
                    Go::NoteAt(pt) => (None, Some(pt)),
                    _ => (None, None),
                };
                let compare = tool.is_some();
                let scene = desk.scene().unwrap_or(Scene::Mixed);

                let inputs = if compare {
                    desk.selection
                        .iter()
                        .filter(|id| {
                            !st.functions.contains_key(*id)
                                && graph.tree.board(st, scene, desk.parent()).contains_key(*id)
                        })
                        .cloned()
                        .collect()
                } else {
                    vec![]
                };
                let at = drop.unwrap_or_else(|| {
                    if compare && !inputs.is_empty() {
                        st.beside(graph.tree.board(st, scene, desk.parent()), &inputs)
                    } else {
                        desk.free(st, &graph, scene, compare)
                    }
                });
                let title = if let Some(kind) = tool {
                    let n = st.functions.keys().filter(|k| st.tool(k) == kind).count();
                    if n == 0 {
                        kind.label().into()
                    } else {
                        format!("{} · {}", kind.label(), n + 1)
                    }
                } else {
                    "新笔记".into()
                };
                edit = Some((
                    scene,
                    Edit::New {
                        id: api::fresh(),
                        title,
                        tool,
                        inputs,
                        at,
                    },
                ));
            }
        }
        if let Some((scene, op)) = edit {
            let new = match &op {
                Edit::New { id, tool: None, .. } | Edit::ExampleFlow(id) => Some(id.clone()),
                _ => None,
            };
            let pair = matches!(op, Edit::Pair(_));
            let focus_tool = match &op {
                Edit::New {
                    tool: Some(_),
                    id,
                    inputs,
                    ..
                } => Some((id.clone(), inputs.clone())),
                Edit::Connect {
                    src,
                    dst,
                    add: true,
                } => Some((dst.clone(), vec![src.clone()])),
                _ => None,
            };
            let grouped = if let Edit::Group { id, from_lab, .. } = &op {
                Some((id.clone(), *from_lab))
            } else {
                None
            };
            let spread = matches!(op, Edit::Spread(_));
            let placed = match &op {
                Edit::Place(id, _) | Edit::New { id, .. } => Some(id.clone()),
                _ => None,
            };
            let old_keys = st.functions.keys().cloned().collect::<Vec<_>>();
            let result = st
                .apply(db, &graph, scene, desk.parent(), op)
                .and_then(|cmd| self.history.submit(store, db, cmd));
            match result {
                Err(msg) => self.error = Some(msg),
                Ok(()) => {
                    if let Some(id) = new {
                        let st = &db.project.as_ref().unwrap().studio;
                        desk.drafts
                            .insert(id.clone(), article::Draft::start(st, &id));
                        desk.reader = Some(id);
                    }
                    if pair {
                        let st = &db.project.as_ref().unwrap().studio;
                        if let Some(id) = st.functions.keys().find(|k| !old_keys.contains(k)) {
                            desk.focus_tool(id.clone(), st.functions[id].clone());
                        }
                    } else if let Some((id, inputs)) = focus_tool {
                        desk.focus_tool(id, inputs);
                    } else if let Some(id) = placed {
                        desk.reveal = Some(id);
                    }
                    if let Some((key, from_lab)) = grouped {
                        if from_lab {
                            desk.change(Mode::Mixed);
                        }
                        desk.selection = vec![key.clone()];
                        desk.reveal = Some(key);
                        desk.notify(ui, "已组成卡片 · 双击进入，点标题写记录");
                    }
                    if spread {
                        desk.notify(ui, "子卡已展开，组合卡保留在卡片库");
                    }
                }
            }
        }
    }
}
impl Desk {
    pub(super) fn has_catalog(&self) -> bool {
        self.reader.is_none() && self.scene().is_some()
    }
    pub(super) fn is_inside(&self) -> bool {
        !self.path.is_empty()
    }
    pub(super) fn change(&mut self, m: Mode) {
        self.path.clear();
        self.outline_open = false;
        self.functions_open = m == Mode::Compare;
        self.quick = None;
        self.focus_set.clear();
        self.fit = false;
        self.pending_title = None;
        self.group = None;
        self.marquee = None;
        self.reason_origin = false;
        self.origin_page = None;
        self.mode = if m == Mode::Compare { Mode::Mixed } else { m };
        self.return_to = None;
        self.reader = None;
        self.stack.clear();
        self.filter.clear();
        self.category.clear();
        self.selection.clear();
        self.moving = None;
        self.wire = None;
        self.reveal = None;
    }
    fn notify(&mut self, ui: &Ui, msg: &str) {
        self.notice = Some((msg.into(), ui.input(|i| i.time) + 1.4));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(1500));
    }
    fn switcher(&mut self, ui: &mut Ui) {
        if ui.button("刷新卡片与总览").clicked() {
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::unique("refresh-cards"), true));
            ui.ctx().request_repaint();
            ui.close();
        }
        if self.mode == Mode::Home {
            if ui.button("新建计算图示例").clicked() {
                self.action = Some(Go::Edit(Scene::Mixed, Edit::ExampleFlow(api::fresh())));
                ui.close();
            }
            ui.separator();
        }
        ui.set_min_width(158.);
        for m in [Mode::Lab, Mode::Mixed, Mode::Home] {
            if ui.selectable_label(self.mode == m, m.name()).clicked() {
                self.action = Some(Go::Mode(m));
                ui.close();
            }
        }
        ui.separator();
        if ui.button("推理画布").clicked() {
            self.action = Some(Go::Page(Page::Metro));
            ui.close();
        }
        if ui.button("统计分析").clicked() {
            self.action = Some(Go::Page(Page::Statistics));
            ui.close();
        }
        if ui.button("版本树").clicked() {
            self.action = Some(Go::Tree(View::Versions));
            ui.close();
        }
        if ui.button("问题树").clicked() {
            self.action = Some(Go::Tree(View::Questions));
            ui.close();
        }
        for (name, view) in [
            ("实验树", View::Experiments),
            ("组件目录", View::Components),
        ] {
            if ui.button(name).clicked() {
                self.action = Some(Go::Tree(view));
                ui.close();
            }
        }
    }
    fn tile(&mut self, ui: &mut Ui, c: &Face, compact: bool, count: usize) {
        let p = Palette::from_ui(ui);
        let w = ui.available_width();
        let (r, hit) =
            ui.allocate_exact_size(vec2(w, if compact { 148. } else { 194. }), Sense::click());
        let active = self.selection.contains(&c.id);
        ui.painter().rect(
            r,
            12,
            p.panel,
            Stroke::new(
                if active { 1.8 } else { 1. },
                if active || hit.hovered() {
                    p.flow
                } else {
                    p.line
                },
            ),
            egui::StrokeKind::Inside,
        );
        let top = r.left_top() + vec2(15., 12.);
        let area = |y: f32, h: f32| Rect::from_min_size(top + vec2(0., y), vec2(w - 30., h));
        let mut top_line = area(0., 18.);
        if count > 0 {
            top_line.max.x -= 76.;
            ui.painter().text(
                r.right_top() + vec2(if active { -28. } else { -14. }, 11.),
                Align2::RIGHT_TOP,
                format!("{count} 张子卡 →"),
                FontId::proportional(12.5),
                p.muted,
            );
        }
        cell(ui, top_line, &c.meta, 12.5, p.flow);
        line(ui, area(25., 44.), &c.title, 16., p.ink, 2);
        line(
            ui,
            area(70., 58.),
            if c.body.is_empty() {
                "暂无结果摘要"
            } else {
                &c.body
            },
            13.5,
            p.muted,
            3,
        );
        if !compact {
            cell(ui, area(147., 21.), &c.status, 13., p.ok);
        }
        if active {
            ui.painter()
                .circle_filled(r.right_top() + vec2(-16., 17.), 5., p.flow);
        }
        let title_hit = hit
            .interact_pointer_pos()
            .is_some_and(|pt| area(22., 45.).contains(pt));
        let count_hit = count > 0
            && hit
                .interact_pointer_pos()
                .is_some_and(|m| m.x >= r.right() - 100. && m.y < r.top() + 32.);
        if hit.double_clicked()
            || hit.clicked() && count_hit && !ui.input(|i| i.modifiers.shift || i.modifiers.command)
        {
            self.action = Some(Go::Dive(c.id.clone()));
        } else if hit.clicked() {
            if (compact || title_hit) && !ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                self.defer_title(ui, &c.id);
            } else {
                toggle(&mut self.selection, &c.id, true);
            }
        }
        hit.context_menu(|ui| {
            card_menu(ui, c, &mut self.action);
            if self.selection.len() >= 2
                && self.selection.contains(&c.id)
                && ui.button("比较所选卡片").clicked()
            {
                self.action = Some(Go::Pair(self.selection.clone()));
                ui.close();
            }
            if self.selection.len() >= 2
                && self.selection.contains(&c.id)
                && ui.button("组成卡片").clicked()
            {
                self.action = Some(Go::Group);
                ui.close();
            }
            if ui.button("放入工作画布").clicked() {
                self.action = Some(Go::Edit(
                    Scene::Mixed,
                    Edit::Place(c.id.clone(), Point::default()),
                ));
                ui.close();
            }
        });
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{}\n点标题看记录 · 双击进子卡", c.title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layer_title_opens_document_double_click_descends_and_returns() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = App::new(
            &ctx,
            Options {
                space: Some(dir.path().to_owned()),
                demo: true,
                page: Some(crate::StartPage::Work(Page::Overview)),
                ..Default::default()
            },
        )
        .unwrap();
        let key = "exp_verify".to_string();
        a.desk.change(Mode::Mixed);
        a.project
            .as_mut()
            .unwrap()
            .1
            .project
            .as_mut()
            .unwrap()
            .studio
            .mixed
            .insert(key.clone(), Point { x: 30., y: 35. });
        let mut time = 0.;
        let mut frame = |a: &mut App, events, elapsed| {
            time += elapsed;
            let out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 820.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| a.studio_page(ui));
                },
            );
            out
        };
        let out = frame(&mut a, vec![], 0.02);
        let title = &a.project.as_ref().unwrap().1.experiments[&key].title;
        let pos = out
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(t) = &shape.shape else {
                    return None;
                };
                (t.galley.text().starts_with(title)).then_some(t.pos + vec2(12., 8.))
            })
            .expect("experiment title");
        let click = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        for _ in 0..2 {
            frame(&mut a, click(true), 0.03);
            frame(&mut a, click(false), 0.03);
        }
        frame(&mut a, vec![], 0.5);
        assert_eq!(a.desk.parent(), Some(key.as_str()));
        assert!(a.desk.reader.is_none());
        a.desk.pan[2] = vec2(14., 52.);
        a.desk.descend("exp_distinguish".into());
        a.desk.up(1);
        assert_eq!(a.desk.pan[2], vec2(14., 52.));
        a.desk.up(0);
        frame(&mut a, vec![], 0.5);
        frame(&mut a, click(true), 0.05);
        frame(&mut a, click(false), 0.05);
        frame(&mut a, vec![], 0.5);
        assert_eq!(a.desk.reader.as_ref(), Some(&key));
        assert!(a.desk.parent().is_none());
        a.desk.descend(key.clone());
        a.desk.up(0);
        assert_eq!(a.desk.reader.as_ref(), Some(&key));
    }
    #[test]
    fn shelf_drag_and_relation_scope_with_tree_shortcuts() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = App::new(
            &ctx,
            Options {
                space: Some(dir.path().to_owned()),
                demo: true,
                page: Some(crate::StartPage::Work(Page::Overview)),
                ..Default::default()
            },
        )
        .unwrap();
        a.studio_mode(Mode::Compare);
        let mut time = 0.;
        let mut frame = |a: &mut App, events| {
            time += 0.08;
            let out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1310., 1010.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    Panel::left("sidebar")
                        .default_size(278.)
                        .show(ui, |ui| a.sidebar(ui));
                    egui::CentralPanel::default().show(ui, |ui| a.studio_page(ui));
                },
            );
            out.shapes
                .into_iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(t) = shape.shape else {
                        return None;
                    };
                    Some((t.galley.text().to_owned(), t.pos + vec2(9., 7.)))
                })
                .collect::<std::collections::BTreeMap<String, egui::Pos2>>()
        };
        let event = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        frame(&mut a, vec![]);
        let texts = frame(&mut a, vec![]);
        for label in [
            "实验树",
            "版本树",
            "问题树",
            "组件目录",
            "实验进度",
            "关联记录 ▾",
        ] {
            assert!(texts.contains_key(label), "{label} {:?}", texts.keys());
        }
        let pos = texts["实验进度"];
        let end = pos2(633., 317.);
        frame(&mut a, event(pos, true));
        frame(&mut a, vec![egui::Event::PointerMoved(pos + vec2(25., 0.))]);
        frame(&mut a, vec![egui::Event::PointerMoved(end)]);
        frame(&mut a, event(end, false));
        let st = &a
            .project
            .as_ref()
            .unwrap()
            .1
            .project
            .as_ref()
            .unwrap()
            .studio;
        let (id, tool) = st.kinds.iter().next().expect("drag created function");
        assert_eq!(*tool, api::Tool::Progress);
        assert!(st.compare.contains_key(id));
        let key = id.clone();
        let title = st.names[id].clone();
        frame(&mut a, vec![]);
        let loc = pos2(630., 410.);
        frame(&mut a, event(loc, true));
        frame(&mut a, event(loc, false));
        assert_eq!(a.desk.selection, vec![key]);
        let menu = texts["关联记录 ▾"];
        frame(&mut a, event(menu, true));
        frame(&mut a, event(menu, false));
        let selected = frame(&mut a, vec![]);
        assert!(selected.contains_key(&title) && selected.contains_key("暂无直接关联"));
        assert!(!selected.keys().any(|s| s.starts_with("整个画布")));
        for _ in 0..2 {
            let blank = pos2(941., 750.);
            frame(&mut a, event(blank, true));
            frame(&mut a, event(blank, false));
        }
        assert!(a.desk.selection.is_empty());
        frame(&mut a, event(menu, true));
        frame(&mut a, event(menu, false));
        let scoped = frame(&mut a, vec![]);
        assert!(
            scoped.contains_key("整个画布 · 1 张卡"),
            "{:?}",
            scoped.keys()
        );
    }
    #[test]
    fn studio_drag_connect_and_double_click() {
        let dir = tempfile::tempdir().unwrap();
        let (space, space_db) = Store::init_space(dir.path().join("canvas"), "test").unwrap();
        let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut st = Studio::default();
        let e = "exp_verify".to_string();
        let f = api::fresh();
        st.compare.insert(e.clone(), Point { x: 30., y: 40. });
        st.compare.insert(f.clone(), Point { x: 410., y: 40. });
        st.names.insert(f.clone(), "比较".into());
        st.functions.insert(f.clone(), Vec::new());
        let g = Library::new(&db, &space_db, &st);
        assert!(g.find(&e).is_some());
        let mut desk = Desk::default();
        desk.mode = Mode::Compare;
        let ctx = egui::Context::default();
        let frame = |desk: &mut Desk, events| {
            let mut origin = egui::Pos2::ZERO;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 700.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        origin = ui.cursor().min;
                        desk.board(ui, &db, &g, &st);
                    });
                },
            );
            origin
        };
        let pt = frame(&mut desk, vec![]);
        let source = pt + vec2(325., 125.);
        let target = pt + vec2(480., 112.);
        let event = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                },
            ]
        };
        frame(&mut desk, event(source, true));
        frame(&mut desk, vec![egui::Event::PointerMoved(target)]);
        frame(&mut desk, event(target, false));
        assert!(
            matches!(desk.action.take(),Some(Go::Edit(Scene::Compare,Edit::Connect{src,dst,add:true})) if src==e && dst==f)
        );
        let center = pt + vec2(130., 96.);
        frame(&mut desk, event(center, true));
        frame(&mut desk, vec![egui::Event::PointerMoved(target)]);
        frame(&mut desk, event(target, false));
        assert!(
            matches!(desk.action.take(),Some(Go::Edit(Scene::Compare,Edit::Connect{src,dst,add:true})) if src==e && dst==f)
        );
        assert!(desk.moving.is_none());
        for _ in 0..2 {
            frame(&mut desk, event(target, true));
            frame(&mut desk, event(target, false));
        }
        assert!(matches!(desk.action,Some(Go::Dive(id)) if id==f));
    }
}
