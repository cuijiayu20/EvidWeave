//! Workspace controls and drawing. The core owns all changes and relationships.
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
mod daily;
mod workbench;
mod depth;
mod explorer;
mod library;
mod playback;
mod sheet;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Hash)]
pub(super) enum Mode {
    #[default]
    Home,
    Study,
    Results,
    Samples,
    Collections,
    Phenomena,
    Hypotheses,
    Methods,
    Lab,
    // Older launch shortcut. Opens the tools list on the mixed canvas.
    Compare,
    Mixed,
    Reasoning,
    Book,
}
impl Mode {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Home => "项目总览",
            Self::Study => "问题工作台",
            Self::Results => "实验记录",
            Self::Lab => "实验画布",
            Self::Compare | Self::Mixed => "工作画布",
            Self::Reasoning => "推理画布",
            Self::Book => "指标明细",
            Self::Samples => "异常样本",
            Self::Collections => "分类视图",
            Self::Phenomena => "现象视图",
            Self::Hypotheses => "假设视图",
            Self::Methods => "方法与架构",
        }
    }
    fn collection(self) -> bool {
        matches!(self,Self::Collections | Self::Samples | Self::Phenomena | Self::Hypotheses | Self::Methods)
    }
    fn scene(self) -> Option<Scene> {
        match self {
            Self::Lab => Some(Scene::Lab),
            Self::Reasoning => Some(Scene::Reasoning),
            Self::Compare | Self::Mixed => Some(Scene::Mixed),
            _ => None,
        }
    }
}
#[derive(Default)]
pub(super) struct Desk {
    pub mode: Mode,
    pub(super) study: workbench::State,
    pub(super) compare_scope: Option<(Id, Id)>,
    pub(super) view_model: Option<Id>,
    pub(super) view_version: Option<Id>,
    pub(super) view_query: String,
    pub(super) resume: Option<(Id, usize)>,
    pub(super) preview: Option<Id>,
    cards_mode: bool,
    compare_picks: Vec<Id>,
    only_pending: bool,
    pub(super) return_to: Option<Mode>,
    pub reader: Option<Id>,
    stack: Vec<Id>,
    selection: Vec<Id>,
    filter: String,
    category: String,
    action: Option<Go>,
    pan: [Vec2; 4],
    zoom: [f32; 4],
    research_editor: crate::views::reasoning::Canvas,
    legacy_offered: bool,
    palettes: std::collections::HashMap<Mode, (String, String, bool, bool)>,
    path: Vec<depth::LayerVisit>,
    group: Option<depth::GroupDraft>,
    pending_title: Option<(Id, f64)>,
    outline_open: bool,
    docked: bool,
    sheet_wide: bool,
    sheet_stack: Vec<(Id, Option<Id>)>,
    sheet_version: Option<Id>,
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
    sample: Option<(String, Result<crate::views::image_anomaly::Preview>)>,
    collection_query: String,
    collection_filter: String,
    individual_samples: bool,
    sample_draft: Option<article::SampleDraft>,
    notice: Option<(String, f64)>,
    pub(super) focus_search: bool,
    reveal: Option<Id>,
}
enum Go {
    CommitStudy(Box<rc_core::history::Command>, Option<Id>),
    Study(Id, usize),
    Review(Option<Id>,bool),
    ImportRuns,
    Sample(Id,Option<Id>),
    Dive(Id),
    Explore(Id),
    Up(usize),
    Root,
    Sidebar,
    Follow(Vec<Id>),
    Browse(Id),
    EditRecord(Id),
    Dock(Id),
    Group,
    Frameworks,
    Mode(Mode),
    Open(Id),
    Related(Id, Option<Id>),
    Back,
    Tree(View),
    Navigate(super::notebook::Destination),
    ViewFor(Id),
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
    if ui.button("查看报告").clicked() {
        *action = Some(Go::EditRecord(c.id.clone()));
        ui.close();
    }
    if c.experiment {
        if ui.button("记录失败样例").clicked() {
            *action = Some(Go::Sample(c.id.clone(),None));
            ui.close();
        }
        if ui.button("指标明细").clicked() {
            *action = Some(Go::Jump(Jump::ExperimentResults(c.id.clone())));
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
    pub(super) fn browse_tree_card(&mut self, id: Id) {
        if self.desk.scene().is_none() {
            self.desk.change(Mode::Mixed);
        }
        self.desk.reader = None;
        self.desk.stack.clear();
        self.desk.action = Some(Go::Browse(id));
        self.go_section(None);
    }
    fn enter_from_view(&mut self) {
        self.tree.select_section(None);
        self.focus = None;
        self.choices = Default::default();
        self.page = Page::Overview;
    }
    fn view_to_canvas(&mut self, scene: Scene, place: Option<Id>, compare: Option<Vec<Id>>) {
        self.sheet = None;
        self.remember_location();
        self.desk.change(match scene {
            Scene::Lab => Mode::Lab,
            Scene::Reasoning => Mode::Reasoning,
            _ => Mode::Mixed,
        });
        self.enter_from_view();
        if let Some(id) = place {
            if let Some((_, db)) = &self.project {
                let st = &db.project.as_ref().unwrap().studio;
                let g = Library::new(db, &self.space_db, st);
                let map = g.tree.board(st, scene, None);
                if !map.contains_key(&id) {
                    self.desk.action = Some(Go::Edit(
                        scene,
                        Edit::Place(id.clone(), self.desk.free(st, &g, scene, false)),
                    ));
                }
                self.desk.selection = vec![id.clone()];
                self.desk.reveal = Some(id);
            }
        } else if let Some(ids) = compare {
            self.desk.action = Some(Go::Pair(ids));
        }
    }
    pub(super) fn compare_on_board(&mut self, ids: Vec<Id>) {
        self.view_to_canvas(Scene::Lab, None, Some(ids));
    }
    pub(super) fn initial_canvas(&mut self, mode: Mode) {
        self.desk.change(mode);
    }
    pub(super) fn in_studio(&self) -> bool {
        self.in_notebook() && self.desk.mode != Mode::Book
    }
    pub(super) fn studio_mode(&mut self, m: Mode) {
        self.sheet = None;
        if self.desk.mode != m || self.desk.is_inside() || self.desk.reader.is_some() {
            self.desk.change(m);
        }
        self.go_section(None);
    }
    pub(super) fn studio_side(&mut self, ui: &mut Ui) {
        if let Some((_, db)) = &self.project {
            let st = &db.project.as_ref().unwrap().studio;
            let g = Library::new(db, &self.space_db, st);
            self.desk.catalog(ui, db, &g, st);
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
        // CLI synthesis can commit new research entities and canvas changes together.
        // Never combine the new layout with an earlier set of source records.
        match load(store) {
            Ok((fresh, issues)) if fresh.project.as_ref().is_some_and(|p| p.id == project.id) => {
                if !issues.is_empty() {
                    self.error = issue_text(&issues);
                    return;
                }
                if fresh.project.as_ref().unwrap().studio != project.studio {
                    self.history = History::default();
                }
                *db = fresh;
                self.desk.notify(ui, "已更新卡片和总览");
                ui.ctx().request_repaint();
            }
            Ok(_) => self.error = Some("项目已切换，请重新打开".into()),
            Err(e) => self.error = Some(format!("刷新卡片失败 · {e}")),
        }
    }
    pub(super) fn studio_page(&mut self, ui: &mut Ui) {
        let Some((store, db)) = &mut self.project else {
            return;
        };
        let desk = &mut self.desk;
        if desk.mode == Mode::Reasoning && !desk.legacy_offered && desk.parent().is_none() {
            desk.legacy_offered = true;
            if let Some(p) = db
                .project
                .as_ref()
                .filter(|p| !p.studio.reasoning_initialized && p.studio.reasoning.is_empty())
            {
                let graph = Library::new(db, &self.space_db, &p.studio);
                let previous = self.reasoning.original_layout(&graph);
                if !previous.is_empty() {
                    let result = p
                        .studio
                        .apply(
                            db,
                            &graph,
                            Scene::Reasoning,
                            None,
                            Edit::ImportReasoning(previous),
                        )
                        .and_then(|cmd| self.history.submit(store, db, cmd));
                    if let Err(e) = result {
                        self.error = Some(e);
                    } else {
                        desk.fit = true;
                    }
                }
            }
        }
        if desk.research_editor.has_draft() {
            let Some(p) = db.project.as_ref() else { return };
            let graph = Library::new(db, &self.space_db, &p.studio);
            let owned = graph
                .tree
                .board(
                    &p.studio,
                    desk.scene().unwrap_or(Scene::Reasoning),
                    desk.parent(),
                )
                .keys()
                .cloned()
                .collect();
            match desk
                .research_editor
                .edit_on_board(ui, &graph.graph, owned, db, &mut |db, cmd| {
                    self.history.submit(store, db, cmd)
                }) {
                Ok(Some(id)) => {
                    let st = &db.project.as_ref().unwrap().studio;
                    let g = Library::new(db, &self.space_db, st);
                    let scene = desk.scene().unwrap_or(Scene::Reasoning);
                    if g.tree.board(st, scene, desk.parent()).contains_key(&id) {
                        desk.reveal = Some(id);
                    } else if g.find(&id).is_some() {
                        desk.action = Some(Go::Edit(
                            scene,
                            Edit::Place(id, desk.free(st, &g, scene, false)),
                        ));
                    }
                }
                Err(e) => self.error = Some(e),
                _ => {}
            }
        }
        let Some(project) = &db.project else { return };
        let st = &project.studio;
        let graph = Library::new(db, &self.space_db, st);
        desk.rail_closed = self.rail_hidden;
        if let Some(i) = desk.path.iter().position(|v| graph.find(&v.id).is_none()) {
            desk.up(i);
        }
        if desk.reader.is_none() {
            if self.sheet.is_none() && desk.sample_draft.is_none() {
                desk.keys(ui);
            }
            if let Some(scene) = desk.scene() {
                let visible = graph.tree.board(st, scene, desk.parent());
                desk.selection.retain(|id| visible.contains_key(id));
            }
        }
        if let Some(id) = desk.reader.clone() {
            desk.article(ui, db, store, &graph, st, &id, None);
        } else if desk.parent().is_some() {
            desk.header(ui, db, &graph, st);
            desk.board(ui, db, &graph, st);
        } else {
            if desk.mode == Mode::Home {
                ui.horizontal(|ui| {
                    ui.heading(
                        st.dashboard
                            .as_ref()
                            .map_or("项目总览", |d| d.title.as_str()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(ui, "＋ 新建实验").clicked() {
                            desk.action =
                                Some(Go::Jump(Jump::EditTree(TreeEdit::Experiment(None))));
                        }
                        if button(ui, "统计分析") {
                            desk.action = Some(Go::Page(Page::Statistics));
                        }
                    });
                });
            } else if !matches!(desk.mode,Mode::Results|Mode::Study) && !desk.mode.collection() {
                ui.horizontal(|ui| desk.canvas_bar(ui, db, &graph, st));
            }
            ui.add_space(6.);
            match desk.mode {
                Mode::Home => desk.home(ui, db, &graph, st),
                    Mode::Study => desk.study.show(ui, db, self.prefs.source_root(store.root()), &mut desk.action),
                Mode::Results => desk.experiment_view(ui, db, &graph),
                Mode::Samples | Mode::Collections | Mode::Phenomena | Mode::Hypotheses | Mode::Methods => desk.collection(ui,db,&graph),
                Mode::Lab | Mode::Mixed | Mode::Compare | Mode::Reasoning => {
                    desk.board(ui, db, &graph, st)
                }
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
        if desk.sample_draft.is_some() {
            desk.action=None;
            desk.pending_title=None;
            desk.sample_editor(ui,store,db,&graph,&mut self.history);
            return;
        }
        if desk.action.is_some()
            || ui.input(|i| {
                i.pointer.any_pressed() && !i.pointer.any_released()
                    || i.pointer.is_decidedly_dragging()
            })
        {
            desk.pending_title = None;
        } else if let Some((id, when)) = &desk.pending_title {
            if ui.input(|i| i.time) >= *when {
                desk.action = Some(if desk.mode == Mode::Results && !desk.is_inside() {
                    Go::Related(id.clone(), desk.view_version.clone())
                } else {
                    Go::Open(id.clone())
                });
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
            Go::Study(id, tab) => {
                desk.change(Mode::Study);
                if desk.study.selected != id { desk.study.select(&id); }
                desk.study.tab = tab.min(4);
            }
            Go::Review(id, pending) => {
                desk.change(Mode::Results);
                desk.cards_mode=false;
                desk.only_pending=pending;
                desk.view_query.clear();
                desk.view_model=None;
                desk.view_version=None;
                desk.preview=id;
            }
            Go::ImportRuns => {
                match store.import_rc_runs(db) {
                    Ok(ids) => {
                        let warnings=ids.iter().filter(|id| db.runs.get(*id).is_some_and(|r| {
                            db.versions.get(&r.version_id).is_some_and(|v| r.recorded_code.as_ref().is_some_and(|code|code.warning(v).is_some()))
                        })).count();
                        let msg=if ids.is_empty() { "没有新增运行".into() } else {
                            format!("已导入 {} 条运行，{} 条需核对源码。请在实验中关联运行。",ids.len(),warnings)
                        };
                        desk.notify(ui,&msg);
                    }
                    Err(e)=>self.error=Some(e.to_string()),
                }
                return;
            }
            Go::CommitStudy(command,focus) => {
                match self.history.submit(store, db, *command) {
                    Ok(()) => {
                        desk.study.saved(focus);
                        desk.notify(ui,"已保存到当前项目");
                    }
                    Err(message) => self.error=Some(message)
                }
                return;
            }
            Go::Sample(key,v) => {
                let scope=v.or_else(||(desk.mode==Mode::Results).then(||desk.view_version.clone()).flatten());
                desk.begin_sample(st,key,scope);
                self.sheet=None;
            }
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
                self.sheet = None;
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
                    crate::views::graph_canvas::request(
                        ui,
                        crate::views::graph_canvas::Inspect::Read(id),
                    );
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
            Go::Frameworks => {
                self.reasoning.methods(db, &self.space_db);
                self.dispatch(Action::Page(Page::Metro));
                return;
            }
            Go::Dive(id) => {
                self.sheet = None;
                if graph.find(&id).is_some() {
                    desk.descend(id);
                }
            }
            Go::Follow(route) => {
                self.sheet = None;
                for id in route {
                    desk.descend(id);
                }
            }
            Go::Root | Go::Up(0) if desk.origin_page.is_some() => {
                let page = desk.origin_page.take().unwrap();
                desk.up(0);
                desk.reader = None;
                if self.trail.last().is_some_and(|v| v.page == page) {
                    self.return_to_previous();
                } else {
                    self.page = page;
                }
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
            Go::ViewFor(key) => {
                let ver = db.versions.get(&key);
                desk.view_model = ver
                    .and_then(|v| v.baseline_id.clone())
                    .or_else(|| db.baselines.contains_key(&key).then(|| key.clone()));
                desk.view_version = ver.map(|v| v.id.clone());
                desk.view_query.clear();
                self.studio_mode(Mode::Results);
                return;
            }
            Go::Navigate(dest) => {
                self.show_place(dest);
                return;
            }
            Go::Tree(view) => {
                self.go_section(Some(view));
                return;
            }
            Go::Explore(id) => {
                self.sheet = None;
                self.dispatch(Action::Page(Page::Metro));
                self.reasoning.focus(&id);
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
            Go::Jump(j) => {
                let j = match (j,desk.mode,desk.view_version.as_ref()) {
                    (Jump::ExperimentResults(experiment),Mode::Results,Some(v)) if !desk.is_inside() =>
                        Jump::VersionExperiment {version:v.clone(),experiment},
                    (j,_,_) => j,
                };
                self.jump_from_tree(j);
                return;
            }
            Go::EditRecord(id) | Go::Open(id) => {
                desk.wire = None;
                crate::views::graph_canvas::request(
                    ui,
                    crate::views::graph_canvas::Inspect::Read(id),
                );
            }
            Go::Related(id, version) => {
                crate::views::graph_canvas::request(
                    ui,
                    crate::views::graph_canvas::Inspect::Related(id, version),
                );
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
                let mut scopes = desk
                    .compare_scope
                    .take()
                    .into_iter()
                    .collect::<BTreeMap<_, _>>();
                if desk.mode == Mode::Results && !desk.is_inside() {
                    if let Some(version) = desk.view_version.clone() {
                        for id in &ids {
                            if db.experiments.contains_key(id) {
                                scopes.insert(id.clone(), version.clone());
                            }
                        }
                    }
                }
                if desk.scene().is_none() {
                    desk.change(Mode::Lab);
                }
                let scene = desk.scene().unwrap_or(Scene::Lab);
                let map = graph.tree.board(st, scene, desk.parent());
                if let Some((key, _)) = st.functions.iter().find(|(k, v)| {
                    map.contains_key(*k)
                        && st.tool(k) == api::Tool::Compare
                        && **v == ids
                        && ids.iter().all(|i| map.contains_key(i))
                        && st.comparison_versions.get(*k).cloned().unwrap_or_default() == scopes
                }) {
                    desk.focus_tool(key.clone(), ids);
                    return;
                }
                edit = Some((scene, Edit::Pair(ids, scopes)));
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
            let pair = matches!(op, Edit::Pair(..));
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
                } if st.functions.contains_key(dst) => Some((dst.clone(), vec![src.clone()])),
                _ => None,
            };
            let synthesis = match &op {
                Edit::Synthesize {kind, archive,..} => Some((*kind,*archive)),
                _ => None,
            };
            let grouped = if let Edit::Group { id, from_lab, .. } = &op {
                Some((id.clone(), *from_lab))
            } else {
                None
            };
            let archived_one = matches!(op, Edit::Remove(_));
            let removed = matches!(op, Edit::RemoveSet(_) | Edit::Remove(_) | Edit::Discard(_));
            let spread = matches!(op, Edit::Spread(_));
            let placed = match &op {
                Edit::PlaceConnected { dst: id, .. }
                | Edit::Place(id, _)
                | Edit::New { id, .. } => Some(id.clone()),
                _ => None,
            };
            let old_sources = st.sources.keys().chain(st.functions.keys()).cloned().collect::<std::collections::BTreeSet<_>>();
            let old_keys = st.functions.keys().cloned().collect::<Vec<_>>();
            let result = st
                .apply(db, &graph, scene, desk.parent(), op)
                .and_then(|cmd| self.history.submit(store, db, cmd));
            match result {
                Err(msg) => self.error = Some(msg),
                Ok(()) => {
                    if removed {
                        desk.selection.clear();
                        desk.pending_title = None;
                        desk.wire = None;
                        if archived_one && !desk.is_inside() { desk.notify(ui, "已归档到视图，关系已保留"); }
                    }
                    if let Some(id) = new {
                        let st = &db.project.as_ref().unwrap().studio;
                        desk.drafts
                            .insert(id.clone(), article::Draft::start(st, &id));
                        crate::views::graph_canvas::request(
                            ui,
                            crate::views::graph_canvas::Inspect::Edit(id),
                        );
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
                        desk.notify(ui, "已组成卡片 · 单击写笔记，双击进入子层");
                    }
                    if let Some((kind, archived)) = synthesis {
                        desk.selection.clear();
                        self.sheet = None;
                        if archived {
                            if kind==rc_core::Kind::Anomaly {desk.individual_samples=false;}
                            desk.collection_filter.clear();
                            desk.notify(ui, match kind {
                                rc_core::Kind::Hypothesis => "已归档到假设视图",
                                rc_core::Kind::Anomaly => "已归档到异常样本",
                                rc_core::Kind::Card => "已归档到分类视图",
                                _ => "已归档到现象视图",
                            });
                        } else {
                            let updated = &db.project.as_ref().unwrap().studio;
                            if let Some(id) = updated.sources.keys().chain(updated.functions.keys()).find(|k| !old_sources.contains(*k)) {
                                desk.selection.push(id.clone());
                                desk.reveal = Some(id.clone());
                            }
                        }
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
        self.up(0);
        self.palettes.insert(
            self.mode,
            (
                std::mem::take(&mut self.filter),
                std::mem::take(&mut self.category),
                self.functions_open,
                self.outline_open,
            ),
        );
        self.collection_query.clear();
        self.research_editor = Default::default();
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
        if let Some((q, kind, tools, outline)) = self.palettes.remove(&self.mode) {
            self.filter = q;
            self.category = kind;
            if m != Mode::Compare {
                self.functions_open = tools;
                self.outline_open = outline;
            }
        }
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
    pub(super) fn active_card(&self) -> Option<&str> {
        self.reader
            .as_deref()
            .or_else(|| match self.selection.as_slice() {
                [id] => Some(id.as_str()),
                _ => self.parent(),
            })
    }
    pub(super) fn navigation(&mut self, ui: &mut Ui, db: &Db, space: &Db) {
        let name = if matches!(
            self.origin_page,
            Some(Page::RunsCompare | Page::Experiments)
        ) {
            "实验记录"
        } else if self.reason_origin {
            "关联探索"
        } else {
            self.mode.name()
        };
        let nested=!self.path.is_empty() || self.reader.is_some();
        if nested {
            if ui.add(Button::new(text(name,14.).color(Palette::from_ui(ui).muted)).frame(false)).on_hover_text("回到这一视图的最上层").clicked(){
                self.action=Some(Go::Root);
            }
            let menu=ui.add(Button::new("⌄").frame(false));
            egui::Popup::menu(&menu).show(|ui|self.switcher(ui));
        } else {
            let menu=ui.add(Button::new(text(format!("{name}  ▾"),14.)).frame(false));
            egui::Popup::menu(&menu).show(|ui|self.switcher(ui));
        }
        if nested {
            let g = Library::new(db, space, &db.project.as_ref().unwrap().studio);
            self.crumbs(ui, &g);
        } else if self.mode == Mode::Results {
            if let Some(m) = self
                .view_model
                .as_deref()
                .and_then(|id| db.baselines.get(id))
            {
                ui.weak("/");
                if ui.add_sized(vec2(theme::crumb_width(ui, &m.name, 14., (ui.available_width()-150.).max(48.)*0.45),26.),Button::new(text(&m.name,14.).color(Palette::from_ui(ui).muted)).truncate().frame(false)).on_hover_text(&m.name).clicked() {
                    self.view_version = None;
                }
            }
            if let Some(id) = self.view_version.as_deref() {
                ui.weak("/");
                let title = crate::views::tree_names::version_caption(db, id);
                if ui.add_sized(vec2(theme::crumb_width(ui, &title, 14., (ui.available_width()-115.).max(46.)),26.),Button::new(text(&title,14.)).truncate().frame(false)).on_hover_text(&title).clicked() {
                    self.action = Some(Go::Open(id.to_owned()));
                }
            }
        }
    }
    fn switcher(&mut self, ui: &mut Ui) {
        use super::notebook::{destinations, Destination};
        if let Some(place) = destinations(
            ui,
            if self.mode == Mode::Results {
                Destination::Results
            } else {
                Destination::Mode(self.mode)
            },
        ) {
            self.action = Some(Go::Navigate(place));
        }
        if self.mode == Mode::Home && ui.button("新建计算图示例").clicked() {
            self.action = Some(Go::Edit(Scene::Mixed, Edit::ExampleFlow(api::fresh())));
            ui.close();
        }
    }
    fn collection(&mut self, ui: &mut Ui, db: &Db, g: &Library) {
        let mode = self.mode;
        let st = &db.project.as_ref().unwrap().studio;
        if mode == Mode::Methods {
            ui.horizontal(|ui| {
                if link(ui,"方法框架"){self.action=Some(Go::Frameworks);}
                if link(ui,"编辑方法流程"){self.action=Some(Go::Page(Page::MethodMaps));}
                if link(ui,"模型与版本"){self.action=Some(Go::Page(Page::Baselines));}
            });
        }
        if mode == Mode::Samples {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.individual_samples,false,format!("汇总卡 · {}",st.functions.keys().filter(|k|st.is_sample_set(k)).count()));
                ui.selectable_value(&mut self.individual_samples,true,format!("单条样例 · {}",db.anomalies.len()));
            });
        }
        ui.horizontal_wrapped(|ui| {
            if mode == Mode::Collections {
                let labels = g.categories();
                if !labels.contains_key(self.collection_filter.as_str()) {
                    self.collection_filter.clear();
                }
                let all = format!("全部类别 · {}", g.cards.len());
                let active = labels.get(self.collection_filter.as_str())
                    .map(|n|format!("{} · {n}", self.collection_filter)).unwrap_or_else(||all.clone());
                egui::ComboBox::from_id_salt("collection-type")
                    .selected_text(active).width(190.).show_ui(ui,|ui| {
                        ui.selectable_value(&mut self.collection_filter, String::new(), all);
                        for (label, n) in labels {
                            ui.selectable_value(&mut self.collection_filter, label.to_owned(), format!("{label} · {n}"));
                        }
                    });
            }
            ui.add(egui::TextEdit::singleline(&mut self.collection_query)
                .hint_text(if mode == Mode::Samples {"搜索编号、实验或错误内容"} else {"搜索卡片"})
                .desired_width(230.));
            if mode == Mode::Samples && ui.button("记录失败样例").clicked() {
                self.individual_samples = true;
                self.action = Some(Go::Sample(String::new(),None));
            }
        });
        let q = self.collection_query.trim().to_lowercase();
        let items = g.cards.iter().filter(|card| match mode {
            Mode::Samples => if self.individual_samples {db.anomalies.contains_key(&card.id)} else {st.is_sample_set(&card.id)},
            Mode::Collections => self.collection_filter.is_empty() || self.collection_filter == card.label,
            Mode::Hypotheses => db.hypotheses.contains_key(&card.id),
            Mode::Phenomena => db.phenomena.contains_key(&card.id),
            Mode::Methods => db.versions.contains_key(&card.id),
            _ => false,
        }).filter(|c| q.is_empty() || format!("{} {} {} {} {}",c.label,c.title,c.body,c.meta,c.status).to_lowercase().contains(&q))
            .collect::<Vec<_>>();
        ui.add_space(8.);
        let scroll_id = egui::IdSalt::new(("collection",mode,&q,&self.collection_filter,self.individual_samples));
        egui::ScrollArea::vertical().id_salt(scroll_id).show(ui,|ui| {
            if items.is_empty() {
                ui.weak(if !q.is_empty() {"没有匹配的记录"} else {match mode {
                    Mode::Samples if self.individual_samples =>"在实验卡上右键选择「记录失败样例」。",
                    Mode::Samples =>"在画布按住 Ctrl 拖动框选实验，选择「归纳 / 组卡」中的「失败样例汇总」。",
                    Mode::Methods=>"在版本树添加模型版本。",
                    _=>"在实验画布按住 Ctrl 拖动框选卡片，点击「归纳 / 组卡」。",
                }});
            }
            if mode == Mode::Methods {
                for (model, versions) in Library::version_groups(db,&items) {
                    let title = model.as_ref().map_or("未分配模型",|k| db.baselines[k].name.as_str());
                    ui.push_id(&model,|ui|{
                        egui::CollapsingHeader::new(title).default_open(true).show(ui,|ui| {
                            for card in versions {
                                ui.push_id(&card.id,|ui| {
                                    ui.horizontal_wrapped(|ui|{
                                        if ui.link(crate::views::tree_names::version_caption(db,&card.id)).clicked() {
                                            self.action = crate::views::project_tree::architecture(db,&card.id).map(Go::Jump);
                                        }
                                        if button(ui,"版本报告") {self.action=Some(Go::Open(card.id.clone()));}
                                    });
                                    ui.horizontal_wrapped(|ui|{
                                        let mut mapped = false;
                                        for m in db.method_maps.values().filter(|m|rc_core::card_library::relations::mapped(db,m,&card.id)){
                                            mapped = true;
                                            if ui.link(format!("流程 · {}",m.title)).clicked(){
                                                self.action=Some(Go::Jump(Jump::VersionMap{version:card.id.clone(),map:m.id.clone()}));
                                            }
                                        }
                                        if !mapped {ui.weak("待关联方法流程");}
                                        if db.snapshot_of_version(&card.id).is_some() && ui.link("实现架构").clicked() {
                                            self.action=Some(Go::Jump(Jump::BaselineComponent{baseline_id:model.clone().unwrap_or_default(),version_id:card.id.clone(),lineage_id:None}));
                                        }
                                    });
                                    ui.separator();
                                });
                            }
                        });
                    });
                }
                return;
            }
            let count = ((ui.available_width()/310.) as usize).clamp(1,4);
            for chunk in items.chunks(count) {
                ui.columns(count,|cols|{
                    for (col,card) in cols.iter_mut().zip(chunk) {
                        self.tile(col,db,g,card,false);
                    }
                });
                ui.add_space(8.);
            }
        });
    }

    fn experiment_view(&mut self, ui: &mut Ui, db: &Db, g: &Library) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("实验记录");
            ui.add_space(8.);
            ui.selectable_value(&mut self.cards_mode, false, "列表");
            ui.selectable_value(&mut self.cards_mode, true, "卡片");
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                if theme::primary_button(ui,"＋ 新建实验").clicked(){self.action=Some(Go::Jump(Jump::EditTree(TreeEdit::Experiment(None))));}
                if ui.button("导入运行").on_hover_text("扫描当前项目 runs 目录与已登记的外部运行目录").clicked(){ self.action=Some(Go::ImportRuns); }
            });
        });
        ui.add_space(6.);
        let before = (
            self.view_model.clone(),
            self.view_version.clone(),
            self.view_query.clone(),
        );
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("experiment-model")
                .width(200.)
                .truncate()
                .selected_text(
                    self.view_model
                        .as_ref()
                        .and_then(|id| db.baselines.get(id))
                        .map_or("全部模型", |b| b.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view_model, None, "全部模型");
                    for m in db.baselines.values() {
                        ui.selectable_value(&mut self.view_model, Some(m.id.clone()), &m.name);
                    }
                });
            if self.view_model != before.0 {
                self.view_version = None;
            }
            let versions = g
                .cards
                .iter()
                .filter(|c| {
                    db.versions.get(&c.id).is_some_and(|v| {
                        self.view_model.is_none() || v.baseline_id == self.view_model
                    })
                })
                .collect::<Vec<_>>();
            egui::ComboBox::from_id_salt("experiment-version")
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .width(236.)
                .truncate()
                .selected_text(self.view_version.as_ref().map_or("全部版本".into(), |id| {
                    crate::views::tree_names::version_title(db, id)
                }))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut self.view_version, None, "全部版本")
                        .clicked()
                    {
                        ui.close();
                    }
                    for (model, rows) in Library::version_groups(db, &versions) {
                        let mut list = |ui: &mut Ui| {
                            for row in &rows {
                                let caption =
                                    crate::views::tree_names::version_caption(db, &row.id);
                                if ui
                                    .selectable_value(
                                        &mut self.view_version,
                                        Some(row.id.clone()),
                                        caption,
                                    )
                                    .clicked()
                                {
                                    ui.close();
                                }
                            }
                        };
                        if self.view_model.is_some() {
                            list(ui);
                        } else {
                            let label = model
                                .as_deref()
                                .map(|m| crate::views::tree_names::baseline_title(db, m))
                                .unwrap_or("未归属模型".into());
                            egui::CollapsingHeader::new(label)
                                .id_salt(("version-select", model))
                                .show(ui, &mut list);
                        }
                    }
                });
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.view_query)
                    .desired_width(164.)
                    .hint_text("搜索实验或指标"),
            );
            if self.focus_search {
                search.request_focus();
                self.focus_search = false;
            }
        });
        if before
            != (
                self.view_model.clone(),
                self.view_version.clone(),
                self.view_query.clone(),
            )
        {
            self.selection.clear();
            if self.view_model != before.0 || self.view_version != before.1 {self.compare_picks.clear();}
            self.preview=None;
            self.pending_title = None;
            crate::views::graph_canvas::request(ui, crate::views::graph_canvas::Inspect::Close);
        }
        let mut items = api::experiment_view(
            db,
            self.view_model.as_deref(),
            self.view_version.as_deref(),
            &self.view_query,
        );
        self.selection.retain(|k| items.iter().any(|(id, _)| k == id));
        if !self.cards_mode {
            self.review_list(ui, db, g, &mut items);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("{} 个实验", items.len()));
            if ui.add_enabled(self.selection.len()>1,Button::new(format!("比较所选 ({})",self.selection.len()))).clicked(){
                self.action=Some(Go::Pair(self.selection.clone()));
            }
            ui.weak("按住 Shift 或 Ctrl 多选");
            if items.is_empty() { ui.weak("没有符合条件的实验"); }
        });
        let version = self.view_version.clone();
        egui::ScrollArea::vertical()
            .id_salt((
                "experiment-view",
                self.view_model.clone(),
                version,
                &self.view_query.clone(),
            ))
            .show(ui, |ui| {
                let count = ((ui.available_width() / 315.) as usize).clamp(1, 4);
                for line in items.chunks(count) {
                    ui.columns(count, |cols| {
                        for (col, (id, versions)) in cols.iter_mut().zip(line) {
                            let Some(mut card) = g.find(id).cloned() else {
                                continue;
                            };
                            let labels = versions
                                .iter()
                                .map(|v| crate::views::tree_names::version_caption(db, v))
                                .collect::<Vec<_>>();
                            card.meta = if labels.is_empty() {
                                "实验 · 尚未关联版本".into()
                            } else {
                                labels.join("  /  ")
                            };
                            if self.view_model.is_some() || self.view_version.is_some() {
                                card.body = db.experiments[id].purpose.clone();
                                let runs = versions
                                    .iter()
                                    .flat_map(|v| {
                                        rc_core::card_library::relations::runs(db, id, Some(v))
                                    })
                                    .collect::<Vec<_>>();
                                let n: usize = runs.iter().map(|r| r.evals.len()).sum();
                                card.status = format!("{} 个版本 · {} 条评测", versions.len(), n);
                                if let Some(ev) = runs.iter().flat_map(|r| &r.evals).next() {
                                    card.body = format!(
                                        "{}    {}",
                                        crate::views::cards::condition(db, ev),
                                        crate::views::cards::raw_value(db, ev)
                                    );
                                }
                            }
                            self.tile(col, db, g, &card, false);
                        }
                    });
                    ui.add_space(8.);
                }
            });
    }
    fn tile(&mut self, ui: &mut Ui, db: &Db, g: &Library, c: &Face, compact: bool) {
        let count = g.tree.children(&c.id).len();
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
                ""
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
        if hit.double_clicked() {
            self.pending_title = None;
            self.action = Some(if db.versions.contains_key(&c.id) {
                crate::views::project_tree::architecture(db,&c.id).map(Go::Jump).unwrap_or_else(||Go::Open(c.id.clone()))
            } else {Go::Dive(c.id.clone())});
        } else if hit.clicked() {
            let multi = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            if multi {
                toggle(&mut self.selection, &c.id, true);
            } else {
                self.selection = vec![c.id.clone()];
                self.defer_title(ui, &c.id);
            }
        }
        hit.context_menu(|ui| {
            if ui
                .button("复制到实验画布")
                .on_hover_text("共用同一张卡片和笔记")
                .clicked()
            {
                crate::views::graph_canvas::request(
                    ui,
                    crate::views::graph_canvas::Inspect::Place(c.id.clone(), Scene::Lab),
                );
                ui.close();
            }
            if c.experiment && ui.button("用比较卡比较").clicked() {
                self.action = Some(Go::Pair(vec![c.id.clone()]));
                ui.close();
            }
            card_menu(ui, c, &mut self.action);
            let scope = if self.mode == Mode::Results && !self.is_inside() {
                self.view_version.as_deref()
            } else {
                None
            };
            if scope.is_some() && matches!(&self.action, Some(Go::EditRecord(id)) if id == &c.id) {
                self.action = Some(Go::Related(c.id.clone(), self.view_version.clone()));
            }
            library::scoped_records(
                ui,
                db,
                g,
                std::slice::from_ref(&c.id),
                false,
                &mut self.action,
                &mut self.links_filter,
                scope,
            );
            if self.selection.len() >= 2
                && self.selection.contains(&c.id)
                && ui.button("比较所选卡片").clicked()
            {
                self.action = Some(Go::Pair(self.selection.clone()));
                ui.close();
            }
            if self.selection.len() >= 2
                && self.selection.contains(&c.id)
                && self.scene().is_some()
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
            .on_hover_text(format!("{}\n单击写笔记 · 双击进入子层", c.title));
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
        assert!(matches!(ctx.data(|d|d.get_temp::<crate::views::graph_canvas::Inspect>(egui::Id::unique("graph-article"))), Some(crate::views::graph_canvas::Inspect::Read(k)) if k==key));
        assert!(a.desk.parent().is_none());
        a.desk.descend(key.clone());
        a.desk.up(0);
        assert!(a.desk.reader.is_none());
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
        a.studio_mode(Mode::Lab);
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
        let initial = frame(&mut a, vec![]);
        let tab = initial["功能卡"];
        frame(&mut a, event(tab,true));
        frame(&mut a, event(tab,false));
        let texts = frame(&mut a, vec![]);
        for label in ["版本树", "问题工作台", "实验进度", "全部视图"] {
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
        assert!(st.lab.contains_key(id));
        let key = id.clone();
        let title = st.names[id].clone();
        let drawn = frame(&mut a, vec![]);
        let loc = drawn["0 张输入卡"];
        frame(&mut a, event(loc, true));
        frame(&mut a, event(loc, false));
        assert_eq!(a.desk.selection, vec![key]);
        let db=&a.project.as_ref().unwrap().1;
        let st=&db.project.as_ref().unwrap().studio;
        let g=Library::new(db,&a.space_db,st);
        assert_eq!(g.find(&a.desk.selection[0]).unwrap().title,title);
        assert!(g.linked(db,&a.desk.selection).is_empty());
        let blank = pos2(941.,750.);
        frame(&mut a,event(blank,true));
        frame(&mut a,event(blank,false));
        assert!(a.desk.selection.is_empty());

        // The canvas shares the lower sidebar with the catalog. Return to
        // the full-height rail before interacting with the lower menu.
        let home = frame(&mut a, vec![])["项目总览"];
        frame(&mut a, event(home, true));
        frame(&mut a, event(home, false));
        assert_eq!(a.desk.mode, Mode::Home);
        frame(&mut a, vec![]);
        let menu = frame(&mut a, vec![])["全部视图"];
        frame(&mut a, event(menu, true));
        frame(&mut a, event(menu, false));
        frame(&mut a, vec![]);
        let expanded = frame(&mut a, vec![]);
        for label in ["实验树", "问题树", "组件目录", "分类视图", "假设视图", "现象视图"] {
            assert!(expanded.contains_key(label), "全部视图缺少「{label}」");
        }
        let target = expanded["假设视图"];
        frame(&mut a, event(target, true));
        frame(&mut a, event(target, false));
        assert_eq!(a.desk.mode, Mode::Hypotheses);
    }
    #[test]
    fn ctrl_marquee_moves_and_removes_only_the_intersecting_cards() {
        let dir = tempfile::tempdir().unwrap();
        let (space, space_db)=Store::init_space(dir.path().join("select"),"test").unwrap();
        let (_,db)=rc_core::workspace::create_demo(&space).unwrap();
        let mut st=Studio::default();
        for (id,x,y) in [("note_a",40.,40.),("note_b",400.,40.),("note_c",40.,350.)] {
            st.names.insert(id.into(),id.into());
            st.lab.insert(id.into(), Point{x,y});
        }
        let g=Library::new(&db,&space_db,&st);
        let mut d=Desk::default();
        d.mode=Mode::Lab;
        let ctx=egui::Context::default();
        let frame=|d:&mut Desk,modifiers,mut events:Vec<egui::Event>|{
            events.insert(0,egui::Event::ModifiersChanged(modifiers));
            let _=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,vec2(1000.,700.))),..Default::default()},|ui|{
                egui::CentralPanel::default().show(ui,|ui|{d.keys(ui);d.board(ui,&db,&g,&st);});
            });
        };
        let drag=|d:&mut Desk,mods,p,q|{
            let press=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:mods};
            frame(d,mods,vec![egui::Event::PointerMoved(p),press(p,true)]);
            frame(d,mods,vec![egui::Event::PointerMoved(q)]);
            frame(d,mods,vec![press(q,false)]);
        };
        frame(&mut d,Modifiers::NONE,vec![]);
        drag(&mut d,Modifiers::CTRL,egui::pos2(25.,25.),egui::pos2(780.,275.));
        assert_eq!(d.selection,["note_a","note_b"]);
        drag(&mut d,Modifiers::NONE,egui::pos2(120.,125.),egui::pos2(134.,148.));
        assert!(matches!(d.action.take(),Some(Go::Edit(Scene::Lab,Edit::MoveSet{cards,..})) if cards==["note_a","note_b"]));
        frame(&mut d,Modifiers::NONE,vec![egui::Event::Key{key:Key::Delete,physical_key:None,pressed:true,repeat:false,modifiers:Modifiers::NONE}]);
        assert!(matches!(d.action.take(),Some(Go::Edit(Scene::Lab,Edit::RemoveSet(cards))) if cards==["note_a","note_b"]));
    }
    #[test]
    fn studio_drag_connect_and_double_click() {
        let dir = tempfile::tempdir().unwrap();
        let (space, space_db) = Store::init_space(dir.path().join("canvas"), "test").unwrap();
        let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut st = Studio::default();
        let e = "exp_verify".to_string();
        let f = api::fresh();
        st.lab.insert(e.clone(), Point { x: 30., y: 40. });
        st.lab.insert(f.clone(), Point { x: 410., y: 40. });
        st.names.insert(f.clone(), "比较".into());
        st.functions.insert(f.clone(), Vec::new());
        let g = Library::new(&db, &space_db, &st);
        assert!(g.find(&e).is_some());
        let mut desk = Desk::default();
        desk.mode = Mode::Lab;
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
            matches!(desk.action.take(),Some(Go::Edit(Scene::Lab,Edit::Connect{src,dst,add:true})) if src==e && dst==f)
        );
        let center = pt + vec2(130., 96.);
        frame(&mut desk, event(center, true));
        frame(&mut desk, vec![egui::Event::PointerMoved(target)]);
        frame(&mut desk, event(target, false));
        assert!(
            matches!(desk.action.take(),Some(Go::Edit(Scene::Lab,Edit::Connect{src,dst,add:true})) if src==e && dst==f)
        );
        assert!(desk.moving.is_none());
        for _ in 0..2 {
            frame(&mut desk, event(target, true));
            frame(&mut desk, event(target, false));
        }
        assert!(matches!(desk.action,Some(Go::Dive(id)) if id==f));
    }
}
