mod preferences;
mod navigator;
mod notebook;
mod studio;
mod rail;
mod records;
mod onboarding;
mod menubar;
mod manual;
use navigator::{Choices, Location};
use crate::{
    board::BoardState,
    backup::BackupPage,
    canvas::CanvasState,
    compare::CompareState,
    dialogs::{Dialog, DialogKind},
    history::History,
    settings::{self, Appearance, Preferences},
    splash::Splash,
    theme,
    views::{
        baselines::BaselinesState,
        comparison_windows::ComparisonWindows,
        cross_analysis::Statistics,
        tree_focus::{self, Focus, FocusUi, Go, Relations, RelationsUi},
        method_maps::MethodMapsState,
        metro::MetroState,
        outputs::OutputsState,
        research::ResearchState,
        project_tree::ProjectTree,
        runs_compare::RunsCompareState,
        submissions::SubmissionsState,
        today::{InboxState, SpaceDomainState, TodayState},
        JumpTarget,
    },
    Options,
};
use egui::{vec2, Button, Frame, Key, Layout, Modifiers, Panel, Ui};
use rc_core::{workspace, Db, Issue, Layer, ModelKind, Project, Store};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;
pub use crate::navigation::Page;
use crate::navigation::{self, WORKSPACE_PAGES};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompareTab {
    #[default]
    ThreePane,
    CoverageMatrix,
    Diagnostics,
}

#[derive(Clone)]
pub enum Action {
    Page(Page),
    Project(String),
    Dialog(DialogKind),
    Demo,
    Card(String),
    Gap(String),
    Paragraph(String),
    Question(String),
    NewQuestion,
    OrganizeMaps,
    NewCard(ModelKind),
    NewGap,
    Jump(JumpTarget),
}

pub struct App {
    #[cfg(target_os = "macos")]
    menu: Option<crate::macos_menu::Menu>,
    history: History,
    #[cfg(target_os = "macos")]
    native_sidebar: Option<crate::macos_sidebar::Sidebar>,
    pub space: Store,
    pub space_db: Db,
    pub titles: BTreeMap<String, String>,
    pub project: Option<(Store, Db)>,
    pub page: Page,
    pub board: BoardState,
    tree: ProjectTree,
    book: notebook::Notebook,
    desk:studio::Desk,
    sheet:Option<(Page,String)>,
    focus: Option<Focus>,
    choices: Choices,
    tree_collapsed: bool,
    rail_hidden: bool,
    nav_folded: bool,
    nav_height: Option<f32>,
    nav: menubar::Navigation,
    manual: manual::Manual,
    comparisons: ComparisonWindows,
    cards: crate::views::cards::Workspace,
    statistics: Statistics,
    backup: BackupPage,
    preferences: preferences::Window,
    compare: CompareState,
    compare_tab: CompareTab,
    canvas: CanvasState,
    today: TodayState,
    inbox: InboxState,
    space_domain: SpaceDomainState,
    method_maps: MethodMapsState,
    errors: Option<crate::views::errors::Browser>,
    baselines: BaselinesState,
    research: ResearchState,
    trail: Vec<Location>,
    reasoning: crate::views::reasoning::Canvas,
    metro: MetroState,
    runs_compare: RunsCompareState,
    submissions: SubmissionsState,
    outputs: OutputsState,
    pub dialog: Option<Dialog>,
    pub palette: Option<String>,
    pub focus_search: bool,
    pub cursor: usize,
    screenshot: Option<PathBuf>,
    ready_frames: u8,
    clipboard: crate::clipboard::Clipboard,
    cli_open: bool,
    prefs: Preferences,
    pref_dir: Option<PathBuf>,
    splash_preview: bool,
    splash: Splash,
    tour: Option<onboarding::Tour>,
    pub error: Option<String>,
}
fn load(store: &Store) -> Result<(Db, Vec<Issue>)> {
    store.load().map_err(|e| e.to_string())
}
fn space_db(store: &Store) -> Result<(Db, Vec<Issue>)> {
    let (db, issues) = load(store)?;
    if db.space.is_none() {
        return Err("请选择包含 space.json 的空间目录".into());
    }
    Ok((db, issues))
}
fn names(store: &Store, db: &Db) -> BTreeMap<String, String> {
    db.space
        .iter()
        .flat_map(|s| s.projects.iter())
        .map(|p| {
            let title = fs::read(store.root().join(&p.path).join("project.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Project>(&b).ok())
                .filter(|project| project.id == p.id)
                .map(|p| p.name)
                .unwrap_or_else(|| format!("无法读取 · {}", p.path));
            (p.id.clone(), title)
        })
        .collect()
}
fn issue_text(issues: &[Issue]) -> Option<String> {
    if issues.is_empty() {
        return None;
    }
    Some(
        issues
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
fn create_space(path: &Path, name: &str) -> Result<Store> {
    if path.exists()
        && fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("新空间需要一个空目录。已有空间请用“打开空间”。".into());
    }
    Store::init_space(path, name)
        .map(|v| v.0)
        .map_err(|e| e.to_string())
}
impl App {
    pub(crate) fn new(ctx: &egui::Context, opts: Options) -> Result<Self> {
        let dir = settings::data_dir();
        let mut pref = Preferences::load(&dir)?;
        let transient =
            opts.page.is_some() || opts.screenshot.is_some() || opts.appearance.is_some();
        if let Some(mode) = opts.appearance {
            pref.appearance = mode;
        }
        let show_tour = opts.page == Some(crate::StartPage::Onboarding)
            || (!transient && !opts.demo && opts.space.is_none() && !pref.spotlight_seen);
        let splash_page = opts.page == Some(crate::StartPage::Splash);
        let splash_preview = splash_page && opts.screenshot.is_some();
        let default_path = dir.join("Spaces/默认空间");
        let path = opts
            .space
            .or_else(|| pref.space.clone().filter(|p| p.is_dir()))
            .unwrap_or(default_path);
        let store = if path.join("space.json").is_file() {
            Store::new(&path)
        } else {
            create_space(
                &path,
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("默认空间"),
            )?
        };
        let (db, issues) = space_db(&store)?;
        let titles = names(&store, &db);
        ctx.set_theme(pref.appearance.preference());
        let mut app = Self {
            #[cfg(target_os = "macos")]
            menu: None,
            #[cfg(target_os = "macos")]
            native_sidebar: None,
            screenshot: opts.screenshot,
            ready_frames: 0,
            clipboard: crate::clipboard::Clipboard::default(),
            cli_open: false,
            history: History::default(),
            space: store,
            space_db: db,
            titles,
            project: None,
            page: Page::Board,
            board: BoardState::default(),
            tree: ProjectTree::default(),
            book: notebook::Notebook::default(),
            desk:Default::default(),
            sheet:None,
            focus: None,
            choices: Choices::default(),
            tree_collapsed: false,
            rail_hidden: false,
            nav_folded: false,
            nav_height: None,
            nav: Default::default(),
            manual: Default::default(),
            comparisons: ComparisonWindows::default(),
            cards: Default::default(),
            statistics: Statistics::default(),
            backup: BackupPage::default(),
            preferences: Default::default(),
            compare: CompareState::default(),
            compare_tab: CompareTab::ThreePane,
            canvas: CanvasState::default(),
            today: TodayState::default(),
            inbox: InboxState::default(),
            space_domain: SpaceDomainState::default(),
            method_maps: MethodMapsState::default(),
            errors: None,
            baselines: BaselinesState::default(),
            research: ResearchState::default(),
            trail: Vec::new(),
            reasoning: Default::default(),
            metro: MetroState::default(),
            runs_compare: RunsCompareState::default(),
            submissions: SubmissionsState::default(),
            outputs: OutputsState::default(),
            tour: show_tour.then(onboarding::Tour::default),
            splash: Splash::new(pref.launched && !splash_page, settings::reduce_motion()),
            splash_preview,
            prefs: pref,
            pref_dir: (!transient).then_some(dir),
            dialog: None,
            palette: None,
            focus_search: false,
            cursor: 0,
            error: issue_text(&issues),
        };
        app.prefs.launched = true;
        app.prefs.space = Some(path);
        app.save_prefs()?;
        if opts.demo {
            app.run(Action::Demo)?;
        } else if opts.page.is_none() || opts.page==Some(crate::StartPage::Onboarding) {
            app.open_recent_project();
        }
        if let Some(crate::StartPage::Work(page)) = opts.page {
            if !page.is_space_page() && app.project.is_none() {
                let id = app
                    .space_db
                    .space
                    .as_ref()
                    .and_then(|s| s.projects.first())
                    .ok_or("此页面需要空间里至少有一个项目")?
                    .id
                    .clone();
                app.run(Action::Project(id))?;
            } else if matches!(page, Page::Today | Page::Settings) && app.project.is_none() {
                if let Some(first) = app
                    .space_db
                    .space
                    .as_ref()
                    .and_then(|s| s.projects.first())
                    .map(|p| p.id.clone())
                {
                    let _ = app.run(Action::Project(first));
                }
            }
            app.run(Action::Page(page))?;
            app.cli_open = opts.cli_open;
            if page==Page::Board && opts.tab==2 {app.manual.open(0);}
            if page == Page::Settings && opts.tab == 1 {
                app.preferences.select_commands();
            }
            match page {
                Page::Metro if opts.tab == 1 => {
                    if let Some((_,db))=&app.project {app.reasoning.methods(db,&app.space_db);}
                }
                Page::Overview if (10..=14).contains(&opts.tab) => {
                    app.initial_canvas(studio::Mode::Study);
                    app.desk.study.tab=opts.tab-10;
                }
                Page::Overview if opts.tab == 1 => app.tree.show_versions(),
                Page::Overview if opts.tab == 2 => app.tree.show_experiments(),
                Page::Overview if opts.tab == 3 => app.tree.show_components(None),
                Page::Overview if opts.tab == 4 => app.tree.analysis=true,
                Page::Overview if opts.tab == 15 => app.desk.mode=studio::Mode::Results,
                Page::Overview if opts.tab == 5 => app.desk.mode=studio::Mode::Book,
                Page::Overview if opts.tab == 6 => app.initial_canvas(studio::Mode::Lab),
                Page::Overview if opts.tab == 7 => app.initial_canvas(studio::Mode::Compare),
                Page::Overview if opts.tab == 8 => app.desk.mode=studio::Mode::Mixed,
                Page::MethodMaps if opts.tab == 1 => {
                    if let Some((_,db)) = &app.project { app.method_maps.organize(db); }
                }
                Page::Statistics=>app.statistics.path=opts.tab==1,
                Page::Research=>app.research.idea_tab=opts.tab,
                Page::Claims=>app.research.claim_tab=opts.tab,
                Page::Experiments=>app.research.exp_tab=opts.tab,
                Page::Phenomena=>app.research.phen_tab=opts.tab,
                _=>{}
            }
        }
        if let Some(id) = opts.focus {
            let expand=opts.tab==2 && app.page==Page::Overview
                && app.project.as_ref().is_some_and(|(_,db)|db.experiments.contains_key(&id));
            if (10..=14).contains(&opts.tab) && app.project.as_ref().is_some_and(|(_,db)|db.questions.contains_key(&id)) {
                app.desk.study.selected=id;
            } else if app.in_studio()&&app.project.as_ref().is_some_and(|(_,db)|db.contains(&id)||db.project.as_ref().is_some_and(|p|p.studio.names.contains_key(&id))){
                if opts.tab==9{app.desk.descend(id);}else{app.desk.reader=Some(id);}
            }else if app.in_notebook() && app.project.as_ref().is_some_and(|(_,db)|db.experiments.contains_key(&id)){
                app.book.select(id);
            }else if app.page==Page::Overview && opts.tab==1 && app.project.as_ref().is_some_and(|(_,db)|db.versions.contains_key(&id)){
                app.book.version=Some(id);
            }else if opts.tab==3 && app.page==Page::Overview{
                if !app.project.as_ref().is_some_and(|(_,db)|db.snapshot_of_version(&id).is_some_and(|s|!s.components.is_empty())
                    && !crate::views::evaluation_tools::is_tool(db,&id)){return Err("该版本没有可查看的组件".into());}
                app.tree.show_components(Some(id));
            } else if app.page==Page::Metro && opts.tab==1 {
                let (_,db)=app.project.as_ref().ok_or("请先打开项目")?;
                let groups=rc_core::card_library::frameworks(db,&app.space_db);
                let (key,_)=groups.iter().find(|(_,group)|group.maps.contains(&id)).ok_or("请指定当前项目的一张流程图")?;
                app.reasoning.focus(key);
                app.apply_jump(JumpTarget::MethodFramework{framework:key.clone(),map:id,query:String::new()});
            } else if app.page == Page::Metro {
                let (_, db) = app.project.as_ref().ok_or("请先打开项目")?;
                if !db.contains(&id) { return Err(format!("没有找到目标记录 {id}")); }
                app.reasoning.focus(&id);
            }else if expand {
                app.tree.reveal_experiment(&id);
            } else {
            let target = app.project.as_ref().and_then(|(_,db)| {
                if app.page==Page::Experiments && db.versions.contains_key(&id) {
                    Some(JumpTarget::VersionExperiments(id.clone()))
                } else if app.page==Page::Experiments && db.experiments.contains_key(&id) {
                    Some(JumpTarget::ExperimentResults(id.clone()))
                } else if app.page==Page::Baselines && db.versions.contains_key(&id){
                    Some(JumpTarget::BaselineComponent{
                        baseline_id:db.versions[&id].baseline_id.clone().unwrap_or_default(),
                        version_id:id.clone(),lineage_id:None,
                    })
                } else if app.page == Page::MethodMaps && db.versions.contains_key(&id) {
                    crate::views::project_tree::architecture(db, &id)
                } else if db.baselines.contains_key(&id) && !crate::views::evaluation_tools::is_tool_model(db, &id) {
                    Some(JumpTarget::ModelTree(id.clone()))
                } else { tree_focus::destination(db, &id) }
            })
                .ok_or_else(|| format!("没有找到目标记录 {id}"))?;
            if app.project.as_ref().is_some_and(|(_,db)|db.versions.contains_key(&id)) { app.tree.show_versions(); }
            app.page = Page::Overview;
            app.apply_jump(target);
            }
        }
        if !opts.compare_experiments.is_empty() {
            app.apply_jump(JumpTarget::CompareExperiments(opts.compare_experiments));
        }
        if !opts.comparisons.is_empty() {
            app.apply_jump(JumpTarget::CompareWindows(opts.comparisons));
        }
        Ok(app)
    }
    fn save_prefs(&self) -> Result<()> {
        if let Some(dir) = &self.pref_dir {
            self.prefs.save(dir)?;
        }
        Ok(())
    }
    pub fn activate_space(&mut self, s: Store) -> Result<()> {
        self.flush_articles(None)?;
        self.desk=Default::default();
        self.sheet=None;
        self.nav=Default::default();
        self.trail.clear();
        let (db, issues) = space_db(&s)?;
        self.titles = names(&s, &db);
        self.prefs.space = Some(s.root().to_owned());
        self.space = s;
        self.history = History::default();
        self.space_db = db;
        self.project = None;
        self.focus = None;
        self.comparisons = ComparisonWindows::default();
        self.cards = Default::default();
        self.page = Page::Board;
        self.board = BoardState::default();
        self.space_domain = SpaceDomainState::default();
        self.inbox = InboxState::default();
        self.palette = None;
        self.error = issue_text(&issues);
        self.open_recent_project();
        self.save_prefs()
    }
    pub fn refresh_space(&mut self) -> Result<()> {
        let (db, issues) = space_db(&self.space)?;
        self.titles = names(&self.space, &db);
        self.history = History::default();
        self.space_db = db;
        if !issues.is_empty() {
            self.error = issue_text(&issues);
        }
        Ok(())
    }
    pub fn new_space(&mut self, path: &Path, name: &str) -> Result<()> {
        self.activate_space(create_space(path, name)?)
    }
    pub fn set_project(&mut self, p: (Store, Db)) {
        if let Err(e)=self.flush_articles(None) { self.error=Some(e); return; }
        self.nav=Default::default();
        self.trail.clear();
        self.history = History::default();
        let (store, db) = p;
        let root = store.root().canonicalize().unwrap_or_else(|_| store.root().to_owned());
        if let Some(project) = &db.project {
            self.prefs.recent_projects.insert(self.space.root().to_owned(),project.id.clone());
            if let Err(message) = self.save_prefs() { self.error = Some(message); }
        }
        self.choices = Choices::default();
        self.tree_collapsed = false;
        self.book.switch(&root);
        self.desk=Default::default();
        self.desk.resume=self.prefs.resume.get(&root).cloned();
        self.sheet=None;
        self.project = Some((Store::new(root), db));
        if self.prefs.continue_project_tour && self.pref_dir.is_some() && self.tour.is_none() {
            self.prefs.continue_project_tour=false;
            self.begin_tour();
        }
        self.page = Page::Overview;
        self.tree = ProjectTree::default();
        self.tree.progress.open = true;
        self.statistics = Statistics::default();
        self.focus = None;
        self.comparisons = ComparisonWindows::default();
        self.cards = Default::default();
        self.compare = CompareState::default();
        self.compare_tab = CompareTab::ThreePane;
        self.canvas = CanvasState::default();
        self.method_maps = MethodMapsState::default();
        self.errors = None;
        self.baselines = BaselinesState::default();
        self.research = ResearchState::default();
        self.reasoning = Default::default();
        if let Some((store, db)) = &self.project {
            if let Some(project) = db.project.as_ref() {
                if let Err(message) = self.reasoning.load_layouts(&settings::data_dir(), store.root(), &project.id) {
                    self.error = Some(message);
                }
            }
        }
        self.metro = MetroState::default();
        self.runs_compare = RunsCompareState::default();
        self.submissions = SubmissionsState::default();
        self.cli_open = false;
        self.outputs = OutputsState::default();
    }
    pub fn run(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Project(id) => {
                let p = self
                    .space_db
                    .space
                    .as_ref()
                    .and_then(|s| s.projects.iter().find(|p| p.id == id))
                    .ok_or("项目已从空间移除")?;
                let s = Store::new(self.space.root().join(&p.path));
                let (db, issues) = load(&s)?;
                if db.project.as_ref().is_none_or(|p| p.id != id) {
                    return Err("项目路径和项目 ID 不匹配".into());
                }
                self.error = issue_text(&issues);
                self.set_project((s, db));
            }
            Action::Page(page @ (Page::Settings | Page::Backup)) => {
                self.palette = None;
                self.preferences.open(page);
            }
            Action::Page(page) => {
                if !page.is_space_page() && self.project.is_none() {
                    return Err("请先打开一个项目".into());
                }
                if page == Page::Metro && self.page != page {
                    let origin = self.sheet.as_ref().map(|(_,id)|id.as_str())
                        .or_else(|| if self.in_studio() {self.desk.active_card()}
                            else if self.in_notebook(){self.book.selected.as_deref()}
                            else {None})
                        .or_else(||match (&self.page,&self.focus) {
                            (Page::RunsCompare,Some(Focus::Experiment(e)))=>self.cards.results.selected_id(e),
                            (Page::Experiments,Some(Focus::Version{..}))=>self.choices.experiment.as_deref().and_then(|e|self.cards.results.selected_id(e)),
                            _=>None,
                        }).or_else(||self.focus.as_ref().map(Focus::id));
                    if let Some(id)=origin.map(str::to_owned) { self.reasoning.focus(&id); }
                    self.sheet=None;
                    self.remember_location();
                    self.focus = None;
                    self.choices = Choices::default();
                } else if page == Page::Overview {
                    self.focus = None;
                    self.choices=Choices::default();
                    self.trail.clear();
                } else if self.page != page {
                    if self.focus.is_some() || self.page == Page::Metro {
                        self.remember_location();
                    } else {
                        self.trail.clear();
                    }
                }
                self.page = page;
            }
            Action::OrganizeMaps => {
                if let Some((_,db))=&self.project {self.method_maps.organize(db);}
                self.run(Action::Page(Page::MethodMaps))?;
            }
            Action::Dialog(kind) => self.dialog = Some(Dialog::new(kind)),
            Action::Demo => {
                let p = workspace::create_demo(&self.space).map_err(|e| e.to_string())?;
                self.refresh_space()?;
                self.set_project(p);
                if let Some((_, db)) = &self.project {
                    if let Some(id) = db.gaps.keys().next() {
                        self.compare.focus_gap(db, id);
                    }
                }
            }
            Action::NewCard(kind) => {
                if let Some((_, db)) = &self.project {
                    self.page = if kind == ModelKind::Domain {
                        Page::Domain
                    } else {
                        Page::Ideal
                    };
                    self.canvas.start_create(db, kind);
                }
            }
            Action::NewGap => {
                if let Some((store, db)) = &mut self.project {
                    self.page = Page::Compare;
                    self.compare_tab = CompareTab::ThreePane;
                    self.compare.start_gap(store, db)?;
                }
            }
            Action::Card(id) => {
                if let Some((_, db)) = &self.project {
                    if let Some(card) = db.cards.get(&id) {
                        self.page = if db
                            .model_of_kind(ModelKind::Ideal)
                            .is_some_and(|m| m.id == card.model_id)
                        {
                            Page::Ideal
                        } else {
                            Page::Domain
                        };
                        self.canvas.reveal(db, &id);
                    }
                }
            }
            Action::Paragraph(id) => {
                if let Some((_, db)) = &self.project {
                    self.compare.focus_paragraph(db, &id);
                    self.compare_tab = CompareTab::ThreePane;
                    self.page = Page::Compare;
                }
            }
            Action::Gap(id) => {
                if let Some((_, db)) = &self.project {
                    self.compare.focus_gap(db, &id);
                    self.compare_tab = CompareTab::ThreePane;
                    self.page = Page::Compare;
                }
            }
            Action::NewQuestion => {
                self.board.start_question();
                self.page = Page::Board;
            }
            Action::Question(id) => {
                self.board.focus_question(&id);
                self.page = Page::Board;
            }
            Action::Jump(target) => {
                self.apply_jump(target);
            }
        }
        Ok(())
    }
    fn remember_location(&mut self) {
        if self.trail.len() >= 64 { self.trail.remove(0); }
        self.trail.push(Location {
            page:self.page, tab:self.compare_tab, research:self.research.location(),
            focus:self.focus.clone(), choices:self.choices.clone(), tree:self.tree.location(),
        });
    }
    fn return_to_previous(&mut self) {
        if let Some(previous) = self.trail.pop() {
            self.focus = previous.focus;
            self.tree.restore(previous.tree);
            if let Some(id) = self.focus.as_ref().and_then(Focus::experiment) {
                self.tree.context = Some(id.to_owned());
            }
            self.choices = previous.choices;
            self.page = previous.page;
            self.compare_tab = previous.tab;
            self.research.restore(previous.research);
        }
    }

    fn open_comparisons(&mut self, ids: &[String], from_tree:bool) {
        let Some((_,db)) = &self.project else { return };
        let origin = if from_tree { self.tree.context.as_deref() } else {
            match self.page {
                Page::RunsCompare => self.focus.as_ref().and_then(Focus::experiment)
                    .or_else(|| self.runs_compare.active_experiment()),
                Page::Experiments if self.focus.as_ref().and_then(Focus::version).is_some() => self.choices.experiment.as_deref(),
                Page::Experiments => self.research.selected_experiment.as_deref(),
                _ => None,
            }
        };
        self.cards.open_metrics(db, origin, ids);
    }

    fn jump_from_tree(&mut self, target: JumpTarget) {
        if let JumpTarget::Question(id)=&target {
            if self.project.as_ref().is_some_and(|(_,db)|db.questions.contains_key(id)) {
                self.studio_mode(studio::Mode::Study);
                self.desk.study.select(id);
                return;
            }
        }
        if self.page==Page::Overview && !self.in_notebook() {
            let card=match &target {
                JumpTarget::LibraryCard(id)|JumpTarget::Question(id)|JumpTarget::Hypothesis(id)
                |JumpTarget::Phenomenon(id)|JumpTarget::Observation(id)|JumpTarget::Claim(id)
                |JumpTarget::Solution(id)|JumpTarget::Gap(id)|JumpTarget::ModelTree(id)
                =>Some(id.clone()),
                _=>None
            };
            if let Some(id)=card.filter(|id|self.project.as_ref().is_some_and(|(_,db)|db.contains(id))){
                self.browse_tree_card(id);
                return;
            }
        }
        self.follow(target,true);
    }
    fn apply_jump(&mut self, target: JumpTarget) {
        self.follow(target,self.page==Page::Overview);
    }
    fn follow(&mut self,target:JumpTarget,from_tree:bool){
        match &target {
            JumpTarget::ExperimentErrors(eid) => {
                self.errors = Some(crate::views::errors::Browser::new(eid));
                return;
            }
            JumpTarget::EditTree(edit) => {
                self.tree.start_edit(edit.clone());
                return;
            }
            JumpTarget::LibraryCard(id) => {
                self.remember_location();
                self.clear_focus();
                self.reasoning.focus(id);
                self.page = Page::Metro;
                return;
            }
            JumpTarget::VersionErrors {version, experiment} => {
                self.errors = Some(crate::views::errors::Browser::for_version(experiment,version));
                return;
            }
            JumpTarget::VersionStep {version,map,node} => {
                self.follow(JumpTarget::VersionMap {version:version.clone(),map:map.clone()},from_tree);
                self.method_maps.restrict_to(Some(map),None);
                self.method_maps.focus(map,node);
                return;
            }
            JumpTarget::VersionExperiment {version, experiment} => {
                if self.project.as_ref().is_none_or(|(_,db)| !db.experiments.contains_key(experiment)
                    || crate::views::cards::participation(db,version,experiment).is_none()) {return;}
                self.follow(JumpTarget::VersionExperiments(version.clone()),from_tree);
                self.choices.experiment = Some(experiment.clone());
                return;
            }
            JumpTarget::VersionExperiments(id) => {
                if self.project.as_ref().is_none_or(|(_,db)|!db.versions.contains_key(id)) {return;}
                let changed = self.focus.as_ref().and_then(Focus::version) != Some(id);
                if changed || self.page != Page::Experiments { self.remember_location(); }
                if changed {
                    // Preserve a shared experiment only if the new version participates.
                    let experiment = self.choices.experiment.take().filter(|e| self.page == Page::Experiments
                        && self.project.as_ref().is_some_and(|(_,db)| crate::views::cards::participation(db,id,e).is_some()));
                    self.choices = Choices { experiment, ..Default::default() };
                }
                self.choices.metric = None;
                self.cards.results = Default::default();
                if !self.project.as_ref().is_some_and(|(_,db)| self.tree.version_view(db)) { self.tree.show_versions(); }
                self.focus = Some(Focus::Version { id: id.clone(), lineage: None });
                self.tree_collapsed = false;
                self.page = Page::Experiments;
                return;
            }
            JumpTarget::ModelTree(id) => {
                let root = self.project.as_ref().and_then(|(_, db)| {
                    db.baselines.get(id)?.root_version_id.as_ref()
                        .filter(|key| db.versions.get(*key).is_some_and(|v| v.baseline_id.as_ref() == Some(id)))
                        .cloned().or_else(|| db.versions.values()
                            .find(|v| v.baseline_id.as_ref() == Some(id) && v.parent_id.is_none())
                            .map(|v| v.id.clone()))
                });
                if let Some(root) = root {
                    if self.page != Page::VersionDetails || self.focus.as_ref().and_then(Focus::version) != Some(&root) {
                        self.remember_location();
                    }
                    self.tree.show_model(id);
                    self.tree_collapsed = false;
                    self.focus = Some(Focus::Version { id: root, lineage: None });
                    self.choices = Choices::default();
                    self.page = Page::VersionDetails;
                } else {
                    self.tree.show_model(id);
                    self.dispatch(Action::Page(Page::Overview));
                }
                return;
            }
            JumpTarget::VersionMap { version, map } => {
                self.remember_location();
                let experiment = if from_tree { self.tree.context.clone() }
                    else { self.focus.as_ref().and_then(Focus::experiment).map(str::to_owned)
                        .or_else(|| self.choices.experiment.clone()) };
                self.tree.context = experiment.clone();
                self.focus = Some(Focus::Version { id: version.clone(), lineage: None });
                self.choices = Choices { map: Some(map.clone()), experiment, ..Default::default() };
                self.method_maps.focus(map, "");
                self.page = Page::MethodMaps;
                return;
            }
            JumpTarget::ExperimentMetric{experiment, metric} => {
                self.follow(JumpTarget::ExperimentResults(experiment.clone()), true);
                self.choices.metric=Some(metric.clone());
                return;
            }
            JumpTarget::CompareExperiments(ids) => {
                let scope=self.focus.as_ref().and_then(Focus::version).zip(self.choices.experiment.as_ref())
                    .filter(|(_,e)|ids.contains(e)).map(|(v,e)|(e.clone(),v.to_owned()));
                self.compare_on_board(ids.clone());
                self.desk.compare_scope=scope;
                return;
            }
            JumpTarget::CompareWindows(ids) => {
                if ids.len()>1{self.compare_on_board(ids.clone());}else{self.open_comparisons(ids,from_tree);}
                return;
            }
            JumpTarget::Comparison(id) if from_tree || matches!(self.page, Page::Statistics | Page::RunsCompare)
                || (self.page == Page::Experiments && self.focus.is_some()) => {
                self.open_comparisons(std::slice::from_ref(id),from_tree);
                return;
            }
            _ => {}
        }
        self.remember_location();
        if let JumpTarget::ExperimentResults(id) | JumpTarget::Experiment(id)
            | JumpTarget::EditExperimentLinks(id) = &target {
            self.tree.context = Some(id.clone());
            if from_tree && !self.tree.research_view() { self.tree.show_experiments(); }
        }
        let origin = if from_tree {self.tree.context.clone()} else {
            match self.page {
                Page::Experiments | Page::RunsCompare if self.focus.as_ref().and_then(Focus::version).is_some()
                    => self.choices.experiment.clone(),
                Page::Experiments=>self.research.selected_experiment.clone(),
                Page::RunsCompare=>self.runs_compare.active_experiment().map(str::to_owned),
                _=>self.focus.as_ref().and_then(Focus::experiment).map(str::to_owned),
            }
        };
        if matches!(target, JumpTarget::NewComparison(None)) {
            self.focus=None;
            self.choices=Choices::default();
        } else if from_tree || self.page==Page::Statistics || self.focus.is_some(){
            if let Some((_,db))=&self.project{
                if let Some(focus)=Focus::from_jump(db,&target,origin.as_deref()){
                    self.focus=Some(focus);
                    self.choices=Choices::default();
                }
            }
        }
        if let JumpTarget::BaselineComponent { version_id, .. } = &target {
            if !version_id.is_empty() { self.choices.experiment = origin.clone(); }
        }
        if matches!(target,JumpTarget::Comparison(_)|JumpTarget::RunEval{..}|JumpTarget::RunContext(_)) {
            if let Some(id)=origin { self.research.selected_experiment=Some(id); }
        }
        match target {
            JumpTarget::ExperimentErrors(_) | JumpTarget::CompareWindows(_) | JumpTarget::CompareExperiments(_) | JumpTarget::ExperimentMetric{..}
            | JumpTarget::EditTree(_) | JumpTarget::ModelTree(_) | JumpTarget::VersionMap { .. } | JumpTarget::VersionExperiments(_)
            | JumpTarget::VersionExperiment{..} | JumpTarget::VersionStep{..} | JumpTarget::VersionErrors{..}
            | JumpTarget::LibraryCard(_) => unreachable!(),
            JumpTarget::VersionDetails(id) => {
                self.focus = Some(Focus::Version { id, lineage: None });
                self.choices = Choices::default();
                self.page = Page::VersionDetails;
            }
            JumpTarget::MethodFramework {framework,map,query} => {
                self.focus=Some(Focus::Map{id:map.clone(),node:String::new()});
                self.choices=Choices{framework:Some(crate::views::framework::Browser::new(framework,query)),..Default::default()};
                self.method_maps.focus(&map,"");
                self.page=Page::MethodMaps;
            }
            JumpTarget::MethodNode { map_id, node_id } => {
                self.method_maps.focus(&map_id, &node_id);
                self.page = Page::MethodMaps;
            }
            JumpTarget::BaselineComponent {
                baseline_id,
                version_id,
                lineage_id,
            } => {
                if from_tree && version_id.is_empty() && self.project.as_ref()
                    .is_some_and(|(_, db)| self.statistics.open_model(db, &baseline_id)) {
                    self.page = Page::Statistics;
                } else {
                    self.baselines.focus(&baseline_id, &version_id, lineage_id.as_deref());
                    self.page = Page::Baselines;
                }
            }
            JumpTarget::CapabilityDiagnostics(cap_id) => {
                self.metro.focus_capability(&cap_id);
                self.compare_tab = CompareTab::Diagnostics;
                self.page = Page::Compare;
            }
            JumpTarget::ErrorImage(id) => {
                self.research.focus_error_image(&id);
                self.page = Page::Phenomena;
            }
            JumpTarget::Observation(id) => {
                self.research.phen_tab=1;
                self.research.evidence.focus(&id);
                self.page=Page::Phenomena;
            }
            JumpTarget::Prediction(id) => {
                self.research.idea_tab=1;
                self.research.evidence.focus_prediction(&id);
                self.page=Page::Research;
            }
            JumpTarget::ExperimentResults(id) => {
                self.book.select(id.clone());
                self.focus=Some(Focus::Experiment(id.clone()));
                self.choices=Choices::default();
                self.cards.results=Default::default();
                self.runs_compare.focus_experiment(&id);
                self.page = Page::RunsCompare;
            }
            JumpTarget::EditExperimentLinks(id) => {
                self.research.open_relations(&id);
                self.page=Page::Experiments;
            }
            JumpTarget::NewComparison(experiment) => {
                self.research.exp_tab = 1;
                self.research.comparisons.open_draft_for(experiment);
                self.page = Page::Experiments;
            }
            JumpTarget::Comparison(id) => {
                if let Some((_,db)) = &self.project {
                    if let Some(c) = db.comparisons.get(&id) {
                        let ids = c.experiment_ids(db);
                        if ids.len()==1 { self.research.selected_experiment=ids.first().cloned(); }
                        else if self.research.selected_experiment.as_ref().is_some_and(|e| !ids.contains(e)) {
                            self.research.selected_experiment=None;
                        }
                    }
                }
                self.research.exp_tab=1;
                self.research.comparisons.focus(&id);
                self.page=Page::Experiments;
            }
            JumpTarget::RunContext(id) => {
                self.research.exp_tab=2;
                self.research.context.focus(&id);
                self.page=Page::Experiments;
            }
            JumpTarget::Revision(id) => {
                self.research.claim_tab=1;
                self.research.evolution.focus(&id);
                self.page=Page::Claims;
            }
            JumpTarget::Phenomenon(id) => {
                self.research.focus_phenomenon(&id);
                self.page = Page::Phenomena;
            }
            JumpTarget::Hypothesis(id) => {
                self.research.focus_hypothesis(&id);
                self.page = Page::Research;
            }
            JumpTarget::Question(id) => {
                self.research.focus_question(&id);
                self.page = Page::Research;
            }
            JumpTarget::Solution(id) => {
                self.research.focus_solution(&id);
                self.page = Page::Research;
            }
            JumpTarget::Experiment(id) => {
                self.research.focus_experiment(&id);
                self.page = Page::Experiments;
            }
            JumpTarget::RunEval { run_id, eval_id } => {
                if let Some((_, db)) = &self.project {
                    if !db.runs.contains_key(&run_id) {
                        self.error = Some("找不到这次运行，请检查项目的证据引用。".into());
                    } else if matches!(self.focus, Some(Focus::Run { .. })) {
                        self.page = Page::RunsCompare;
                    } else if self.research.focus_run_eval(db, &run_id, eval_id.as_deref()) {
                        self.page = Page::Experiments;
                    } else {
                        self.runs_compare.focus_run(&run_id);
                        self.page = Page::RunsCompare;
                    }
                }
            }
            JumpTarget::Verdict(id) => {
                if let Some((_, db)) = &self.project {
                    if let Some(verdict) = db.verdicts.get(&id) {
                        self.research.focus_experiment(&verdict.experiment_id);
                        self.research.focus_verdict(&id);
                        self.page = Page::Experiments;
                    } else {
                        self.error = Some("找不到这条实验判定。".into());
                    }
                }
            }
            JumpTarget::Claim(id) => {
                self.research.focus_claim(&id);
                self.page = Page::Claims;
            }
            JumpTarget::DomainCard(id) => {
                let bare = id.rsplit('/').next().unwrap_or(&id);
                if self.space_db.cards.contains_key(bare) {
                    self.space_domain.focus_card(bare);
                    self.page = Page::SpaceDomain;
                } else if self.project.as_ref().is_some_and(|(_, db)| db.cards.contains_key(bare)) {
                    self.dispatch(Action::Card(bare.to_owned()));
                } else {
                    self.error = Some("当前项目与空间中均找不到这张卡片。".into());
                }
            }
            JumpTarget::Paper(id) => {
                self.space_domain.focus_paper(&id);
                self.page = Page::SpaceDomain;
            }
            JumpTarget::Gap(id) => {
                if let Some((_, db)) = &self.project {
                    self.compare.focus_gap(db, &id);
                    self.compare_tab = CompareTab::ThreePane;
                    self.page = Page::Compare;
                }
            }
        }
    }
    pub fn dispatch(&mut self, action: Action) {
        if let Err(e) = self.run(action) {
            self.error = Some(e);
        }
    }
    fn capture(&mut self, ui: &Ui) {
        if self.screenshot.is_some() {
            self.ready_frames += 1;
            if self.ready_frames < (if self.book.version.is_some() || self.manual.visible || self.preferences.visible {22}else{4}) {
                ui.ctx().request_repaint();
            } else if let Some(path) = self.screenshot.take() {
                let ctx = ui.ctx().clone();
                ui.ctx().request_screenshot(move |img| {
                    let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                    if let Err(e) = image::save_buffer_with_format(
                        &path,
                        &bytes,
                        img.width() as u32,
                        img.height() as u32,
                        image::ColorType::Rgba8,
                        image::ImageFormat::Png,
                    ) {
                        eprintln!("截图保存失败 {}: {e}", path.display());
                        std::process::exit(1);
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
        } else if self.ready_frames>0 && self.ready_frames<32 {
            // Allow the GPU to return its asynchronous readback on a static canvas.
            self.ready_frames+=1;
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(32));
        }
    }
    pub fn open_palette(&mut self) {
        self.palette = Some(String::new());
        self.focus_search = true;
        self.cursor = 0;
    }
    fn replay(&mut self, redo: bool) {
        let Some(layer) = self.history.layer(redo) else {
            return;
        };
        let result = match layer {
            Layer::Space => self.history.step(redo, &self.space, &mut self.space_db),
            Layer::Project => {
                let Some((store, db)) = &mut self.project else {
                    return;
                };
                let result = self.history.step_with_space(redo, store, db, Some((&self.space, &mut self.space_db)));
                self.canvas.after_replay(db);
                self.compare.after_replay(db);
                self.research.after_replay();
                result
            }
        };
        self.board.after_replay();
        if let Err(e) = result {
            self.error = Some(e);
        }
    }

    fn current_is_model(&self) -> bool {
        self.focus.as_ref().and_then(Focus::version).is_some_and(|id|
            self.project.as_ref().is_some_and(|(_, db)| crate::views::tree_names::is_model_root(db, id)))
    }

    fn on_tree_home(&self) -> bool {
        self.page == Page::Overview && self.project.is_some()
    }

    fn content(&mut self, ui: &mut Ui) {
        self.nav_path(ui);
        if self.in_studio(){self.studio_page(ui);}else if self.in_notebook() {
            self.book_page(ui);
        } else {
            self.page_content(ui);
        }
        if self.on_tree_home() && self.book.version.is_some() {
            self.version_peek(ui);
        }
        if let (Some(view), Some((store, db))) = (&mut self.errors, &mut self.project) {
            let (closed, action) = view.show(ui.ctx(), store, db, &mut |db, cmd| self.history.submit(store, db, cmd));
            if closed || action.is_some() { self.errors = None; }
            if let Some(target) = action { self.apply_jump(target); }
        }
    }

    fn page_content(&mut self, ui: &mut Ui) {
        if self.on_tree_home() {
            self.tree_home(ui);
            return;
        }
        let mut related_action = None;
        let mut focus_aborted = false;
        let mut related_destination = None;

        Frame::NONE.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let title = match self.page {
                        Page::Statistics if self.statistics.path => "模型版本线",
                        Page::VersionDetails if self.current_is_model() => "模型详情",
                        Page::Experiments
                            if matches!(self.focus, Some(Focus::Version { lineage: None, .. })) =>
                        {
                            "本版结果"
                        }
                        page => page.name(),
                    };
                    ui.heading(theme::text(title, 25.).strong()).on_hover_text(self.page.help());
                    if self.page == Page::Compare && self.project.is_some() {
                        ui.add_space(10.0);
                        theme::segmented_bar(ui, |ui| {
                            for (tab, label) in [
                                (CompareTab::ThreePane, "三栏对照"),
                                (CompareTab::CoverageMatrix, "各路线的能力覆盖"),
                                (CompareTab::Diagnostics, "查看能力达成情况"),
                            ] {
                                if theme::segment(ui, self.compare_tab == tab, label).clicked() {
                                    self.compare_tab = tab;
                                }
                            }
                        });
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.focus.is_none() && self.page != Page::Metro && !navigation::related_pages(self.page).is_empty() {
                            ui.menu_button("相关页面", |ui| {
                                related_destination = navigation::related_work(ui, self.page);
                                if related_destination.is_some(){ui.close();}
                            });
                        }
                        if let Some((_, db)) = &self.project {
                            if matches!(
                                self.page,
                                Page::Metro
                                    | Page::Domain
                                    | Page::Ideal
                                    | Page::Baselines
                                    | Page::MethodMaps
                            ) || (self.page == Page::Compare
                                && self.compare_tab == CompareTab::ThreePane)
                                || (self.focus.is_some() && tree_focus::local(self.page))
                            {
                                if !matches!(self.page,Page::Baselines|Page::MethodMaps|Page::Metro) {
                                crate::views::graph_canvas::relations_menu(ui, |ui| {
                                    related_action = self.records_menu(ui, db);
                                    if related_action.is_some() {
                                        ui.close();
                                    }
                                })
                                .response
                                .on_hover_text("选中卡片只看该卡的关联，点画布空白处查看全部"); }
                            }
                        }
                        if self.page == Page::Board && !self.titles.is_empty() {
                            if theme::primary_button(ui, "＋ 新建项目").clicked() {
                                self.dispatch(Action::Dialog(DialogKind::NewProject));
                            }
                            if ui.button("添加已有项目").clicked() {
                                self.dispatch(Action::Dialog(DialogKind::Register));
                            }
                        } else if matches!(self.page, Page::Board | Page::Today)
                            && theme::primary_button(ui, "打开长文本推理示例").clicked()
                        {
                            self.dispatch(Action::Demo);
                        }
                        if self.page == Page::Today {
                            if let Some(project) =
                                self.project.as_ref().and_then(|p| p.1.project.as_ref())
                            {
                                ui.weak(&project.name);
                            }
                        }
                    });
                });
                if related_action.is_some() {
                    return;
                }
                if !self.show_focus(ui) {
                    focus_aborted = true;
                    return;
                }
            });

        if let Some(go) = related_action {
            match go {
                Go::Clear => self.clear_focus(),
                Go::Page(p) => self.dispatch(Action::Page(p)),
                Go::Jump(j) => self.apply_jump(j),
            }
            ui.ctx().request_repaint();
            return;
        }
        if focus_aborted {
            return;
        }
        if let Some(destination) = related_destination {
            if let Some(Focus::Version{id,lineage:None}) = &self.focus {
                if matches!(destination, Page::Experiments | Page::RunsCompare) {
                    self.apply_jump(JumpTarget::VersionExperiments(id.clone()));
                    ui.ctx().request_repaint();
                    return;
                }
            }
            if self.page == Page::Experiments
                && destination == Page::RunsCompare
                && self.research.exp_tab == 0
            {
                if let Some(id) = self.research.selected_experiment.clone() {
                    self.apply_jump(JumpTarget::ExperimentResults(id));
                } else {
                    self.dispatch(Action::Page(destination));
                }
            } else if self.page == Page::RunsCompare && destination == Page::Experiments {
                if let Some(id) = self.runs_compare.active_experiment().map(str::to_owned) {
                    self.apply_jump(JumpTarget::Experiment(id));
                } else {
                    self.dispatch(Action::Page(destination));
                }
            } else {
                self.dispatch(Action::Page(destination));
            }
            ui.ctx().request_repaint();
            return;
        }
        ui.add_space(10.0);
        if !self.cli_open && !self.preferences.visible { self.clipboard.show_feedback(ui); }
        let mut jump: Option<JumpTarget> = None;
        let result = match self.page {
            Page::Guide => {
                if let Some(next) = navigation::guide(ui) { self.page = next; }
                Ok(())
            }
            Page::Settings | Page::Backup => unreachable!("settings open over the active page"),
            Page::Today => {
                let proj_db = self.project.as_ref().map(|(_, db)| db);
                jump = self.today.show(ui, &self.space_db, proj_db);
                Ok(())
            }
            Page::Board => {
                if self.titles.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("这个空间还没有项目。");
                        let first=ui.button("新建第一个项目");
                        onboarding::mark(ui,onboarding::Spot::New,first.rect);
                        if first.clicked() {
                            self.dispatch(Action::Dialog(DialogKind::NewProject));
                        }
                        if ui.button("打开已有项目文件夹").clicked() {
                            self.dispatch(Action::Dialog(DialogKind::Register));
                        }
                    });
                    ui.add_space(6.0);
                }
                match self
                    .board
                    .show(ui, &self.space, &mut self.space_db, &mut |db, c| {
                        self.history.submit(&self.space, db, c)
                    }) {
                    Ok(Some(id)) => self.run(Action::Project(id)),
                    Ok(None) => Ok(()),
                    Err(e) => Err(e),
                }
            }
            Page::SpaceDomain => {
                let space_store = &self.space;
                let history = &mut self.history;
                let space_db = &mut self.space_db;
                let proj = self.project.as_mut().map(|(s, db)| (&*s, db));
                let mut space_submit = |db: &mut Db, c| history.submit(space_store, db, c);
                match self
                    .space_domain
                    .show(ui, space_store, &mut space_submit, space_db, proj)
                {
                    Ok(j) => {
                        jump = j;
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            Page::Inbox => {
                let converted = self.inbox.show(
                    ui,
                    &mut |db, c| self.history.submit(&self.space, db, c),
                    &mut self.space_db,
                    self.project.as_ref().map(|(_, db)| db),
                );
                converted.and_then(|pending| {
                    if let Some((command, target)) = pending {
                        let (store, db) = self.project.as_mut().ok_or("请先打开项目")?;
                        self.history.submit_with_space(store, db, command, Some((&self.space, &mut self.space_db)))?;
                        jump = Some(target);
                    }
                    Ok(())
                })
            }
            page => match self.project.as_mut() {
                Some((store, db)) => match page {
                    Page::Statistics => {
                        jump = self.statistics.show(ui,db);
                        if self.statistics.path && matches!(self.focus, Some(Focus::Baseline(_))) {
                            if let Some(model) = self.statistics.selected_model(db) {
                                self.focus = Some(Focus::Baseline(model.clone()));
                            }
                        }
                        Ok(())
                    }
                    Page::Overview => Ok(()), // Drawn by tree_home on the next frame.
                    Page::VersionDetails => {
                        if let Some(id) = self.focus.as_ref().and_then(Focus::version).or(self.choices.version.as_deref()) {
                            jump = crate::views::version_detail::show(ui, db, id);
                        } else {
                            ui.weak("请在项目树中选择一个版本。");
                        }
                        Ok(())
                    }
                    Page::Compare => match self.compare_tab {
                        CompareTab::ThreePane => {
                            self.compare
                                .show(ui, &mut |db, c| self.history.submit(store, db, c), db)
                        }
                        CompareTab::CoverageMatrix => {
                            jump = self.metro.show_coverage_matrix(ui, db, &self.space_db);
                            Ok(())
                        }
                        CompareTab::Diagnostics => {
                            jump = self.metro.show_diagnostics(ui, db, &self.space_db);
                            Ok(())
                        }
                    },
                    Page::Domain | Page::Ideal => {
                        let kind = if page == Page::Ideal {
                            ModelKind::Ideal
                        } else {
                            ModelKind::Domain
                        };
                        self.canvas.show(
                            ui,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            kind,
                            &[],
                            false,
                            Some(&self.space_db),
                        )
                    }
                    Page::Metro => {
                        jump = self.reasoning.relations_view(ui, db, &self.space_db);
                        Ok(())
                    },
                    Page::MethodMaps => {
                        self.method_maps.active_version=self.focus.as_ref().and_then(Focus::version).map(str::to_owned);
                        self.method_maps.framework_mode=self.choices.framework.is_some() && matches!(self.focus,Some(Focus::Map{..}));
                        self.method_maps.set_project_root(self.prefs.source_root(store.root()).to_path_buf());
                        match self.method_maps.show(
                            ui,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            &self.space_db,
                        ) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Baselines => {
                        self.baselines.set_project_root(self.prefs.source_root(store.root()).to_path_buf());
                        match self.baselines.show(
                            ui,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            &self.space_db,
                        ) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Phenomena => {
                        // A hypothesis may challenge a shared card. Submit both layers
                        // as one undoable operation, cloning the space only on a write.
                        let mut updated = None;
                        let result = self.research.show_phenomena(
                            ui,
                            store,
                            &mut |db, c| {
                                let space = updated.get_or_insert_with(|| self.space_db.clone());
                                self.history.submit_with_space(store, db, c, Some((&self.space, space)))
                            },
                            db,
                            &self.space_db,
                        );
                        if let Some(space) = updated { self.space_db = space; }
                        match result {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Research => {
                        match self.research.show_research(
                            ui,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            &self.space_db,
                        ) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Experiments if matches!(self.focus, Some(Focus::Version { lineage: None, .. })) => {
                        if let (Some(vid), Some(eid)) = (self.focus.as_ref().and_then(Focus::version), self.choices.experiment.as_deref()) {
                            jump = self.cards.results.show(ui, store, db, self.prefs.source_root(store.root()), Some(vid), eid, &mut self.choices.metric, &self.space_db);
                        }
                        Ok(())
                    }
                    Page::Experiments => {
                        match self.research.show_experiments(
                            ui,
                            store,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            &self.space_db,
                        ) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Claims => {
                        match self.research.show_claims(
                            ui,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            &self.space_db,
                        ) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::RunsCompare if matches!(self.focus,Some(Focus::Experiment(_))) => {
                        let eid=self.focus.as_ref().and_then(Focus::experiment).unwrap();
                        jump=self.cards.results.show(ui,store,db,self.prefs.source_root(store.root()),None,eid,&mut self.choices.metric,&self.space_db);
                        Ok(())
                    }
                    Page::RunsCompare => {
                        jump = self.runs_compare.show(ui, store, db, self.prefs.source_root(store.root()));
                        Ok(())
                    }
                    Page::Submissions => {
                        match self.submissions.show(ui, store, db, &self.space_db, &mut self.clipboard) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Outputs => {
                        match self.outputs.show(
                            ui,
                            store,
                            &mut |db, c| self.history.submit(store, db, c),
                            db,
                            &self.space_db,
                            &self.space,
                            &mut self.clipboard,
                        ) {
                            Ok(j) => {
                                jump = j;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                    Page::Today | Page::Board | Page::SpaceDomain | Page::Inbox | Page::Guide | Page::Settings | Page::Backup => unreachable!(),
                },
                None => Ok(()),
            },
        };
        if let Some(target) = jump {
            self.apply_jump(target);
        }
        if let Err(e) = result {
            self.error = Some(e);
        }

    }
}
// AppKit 可能先取走快捷键；同帧的两条输入路径合并为一次。
fn history_actions(
    ui: &Ui,
    enabled: bool,
    board: &BoardState,
    compare: &CompareState,
    menu: Vec<bool>,
) -> Vec<bool> {
    let mut keyboard: Vec<_> = ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|e| {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = e
                {
                    if *key == Key::Z && modifiers.matches_logically(Modifiers::COMMAND) {
                        return Some(modifiers.shift);
                    }
                    #[cfg(not(target_os = "macos"))]
                    if *key == Key::Y
                        && modifiers.matches_logically(Modifiers::COMMAND)
                        && !modifiers.shift
                    {
                        return Some(true);
                    }
                }
                None
            })
            .collect()
    });
    let text = ui.ctx().text_edit_focused();
    for &redo in &menu {
        if let Some(index) = keyboard.iter().position(|&key| key == redo) {
            keyboard.remove(index);
        } else if text {
            // 菜单占用了按键时补给当前文本框，仍由 TextEdit 自己的 undoer 处理。
            let modifiers = if redo {
                Modifiers::COMMAND | Modifiers::SHIFT
            } else {
                Modifiers::COMMAND
            };
            ui.input_mut(|input| {
                input.events.push(egui::Event::Key {
                    key: Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                })
            });
        }
    }
    // 问题和锚点使用普通窗口。即使焦点在复选框上，也要保留尚未提交的草稿。
    if text || !enabled || board.editor_open() || compare.editor_open() {
        return Vec::new();
    }
    ui.input_mut(|input| {
        input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        input.consume_key(Modifiers::COMMAND, Key::Z);
        #[cfg(not(target_os = "macos"))]
        input.consume_key(Modifiers::COMMAND, Key::Y);
    });
    let mut actions = menu;
    actions.extend(keyboard);
    actions
}

impl eframe::App for App {
    #[cfg(target_os = "macos")]
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let guiding=self.tour.is_some();
        let modal_open = guiding || self.manual.visible || ui.memory(|mem| mem.top_modal_layer().is_some());
        #[cfg(target_os = "macos")]
        let native_history;
        #[cfg(target_os = "macos")]
        {
            let mut actions = Vec::new();
            if self.menu.is_none() {
                self.menu = crate::macos_menu::Menu::install(ui.ctx());
            }
            if let Some(menu) = &self.menu {
                for command in menu.drain() {
                    if guiding || self.manual.visible {continue;}
                    match command {
                        crate::macos_menu::MenuCommand::Undo => actions.push(false),
                        crate::macos_menu::MenuCommand::Redo => actions.push(true),
                        crate::macos_menu::MenuCommand::Search => {
                            if !modal_open && self.dialog.is_none() {
                                self.open_palette();
                            }
                        }
                        crate::macos_menu::MenuCommand::Run(action) => {
                            if !modal_open && self.dialog.is_none() {
                                self.palette = None;
                                self.dispatch(action);
                            }
                        }
                    }
                }
            }
            native_history = actions;
        }
        #[cfg(not(target_os = "macos"))]
        let native_history = Vec::new();
        if self.splash_preview {
            Splash::paint(ui, 0.5, false);
            self.capture(ui);
            return;
        }
        if self.splash.show(ui) {
            return;
        }
        if !modal_open && self.dialog.is_none() && self.palette.is_none()
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma)) {
            self.dispatch(Action::Page(Page::Settings));
        }
        let modal_open = modal_open || self.preferences.visible;
        if !guiding {self.preferences.handle_keys(ui);}
        if guiding { self.prepare_tour(ui); }
        if !modal_open && self.dialog.is_none() && self.palette.is_none() &&
            ui.input_mut(|i|i.consume_key(Modifiers::NONE,Key::F1)) {
            self.manual.open(0);
        }
        let refresh=ui.data_mut(|d|d.remove_temp::<bool>(egui::Id::unique("refresh-cards"))).unwrap_or(false);
        if refresh || ui.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::WindowFocused(true)))) {
            self.refresh_cards(ui);
        }
        let enabled = !modal_open && self.dialog.is_none() && self.palette.is_none();
        for redo in history_actions(ui, enabled, &self.board, &self.compare, native_history) {
            self.replay(redo);
        }
        if (!modal_open || self.palette.is_some())
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K))
        {
            if self.palette.is_some() {
                self.palette = None;
            } else {
                self.open_palette();
            }
        }
        if !modal_open && self.dialog.is_none() && self.palette.is_none() {
            #[cfg(not(target_os = "macos"))]
            if !ui.ctx().text_edit_focused()
                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O))
            {
                self.dispatch(Action::Dialog(DialogKind::OpenSpace));
            }
            self.book_keys(ui);
            if !ui.ctx().text_edit_focused() && ui.input_mut(|i|i.consume_key(Modifiers::COMMAND, Key::B)){
                self.rail_hidden=!self.rail_hidden;
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::OpenBracket)) {self.travel(false);}
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::CloseBracket)) {self.travel(true);}
            for (k, p) in [
                (Key::Num1, Page::Board),
                (Key::Num2, Page::Compare),
                (Key::Num3, Page::Domain),
                (Key::Num4, Page::Ideal),
            ] {
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, k)) {
                    self.dispatch(Action::Page(p));
                }
            }
        }
        self.remember_research();
        self.top_menu(ui);
        if self.rail_hidden {
            #[cfg(target_os = "macos")]
            if let Some(native)=&mut self.native_sidebar {
                native.sync(0.,ui.max_rect().width(),ui.visuals().dark_mode);
            }
        } else {
            let side=if ui.visuals().dark_mode { egui::Color32::from_rgb(19,26,38) } else {egui::Color32::from_rgb(239,243,248)};
            #[cfg(target_os = "macos")]
            let side = {
                if self.native_sidebar.is_none() {
                    self.native_sidebar = crate::macos_sidebar::Sidebar::install(_frame);
                }
                // 导出的引擎截图只含 Metal 图层，用当前主题衬底保证文字可读。
                if self.native_sidebar.is_some() && self.screenshot.is_none() && self.ready_frames == 0 {
                    egui::Color32::TRANSPARENT
                } else {
                    side
                }
            };
            #[cfg(target_os = "macos")]
            let viewport_width = ui.max_rect().width();
            let _sidebar = Panel::left("sidebar")
                .show_separator_line(false)
                .resizable(true)
                .default_size(278.0)
                .min_size(215.0)
                .max_size(395.0)
                .frame(Frame::NONE.fill(side).inner_margin(14))
                .show(ui, |ui| self.sidebar(ui));
            #[cfg(target_os = "macos")]
            if let Some(native) = &mut self.native_sidebar {
                native.sync(_sidebar.response.rect.width(), viewport_width, ui.visuals().dark_mode);
            }
        }
        if let Some(err) = &self.error {
            let msg = err.clone();
            Panel::bottom("issue")
                .frame(
                    Frame::NONE
                        .fill(theme::Palette::from_ui(ui).warn_bg)
                        .inner_margin(8),
                )
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let colors = theme::Palette::from_ui(ui);
                        let icon_bounds = egui::Rect::from_min_size(
                            ui.cursor().min,
                            vec2(theme::BODY, theme::BODY),
                        );
                        ui.colored_label(
                            colors
                                .focus(ui.painter(), icon_bounds, theme::Focus::Status)
                                .warn,
                            "⚠",
                        );
                        ui.label(theme::text(&msg, theme::BODY).color(colors.ink));
                        if ui.small_button("关闭提示").clicked() {
                            self.error = None;
                        }
                    });
                });
        }
        let margin = egui::Margin::symmetric(22, 14);
        let colors = theme::Palette::from_ui(ui);
        let surface = if self.in_notebook() && (!self.in_studio()||self.desk.reader.is_some()) { colors.panel } else { colors.bg };
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(surface).inner_margin(margin))
            .show(ui, |ui| self.content(ui));
        self.node_sheet(ui);
        self.save_articles(ui);
        if let Some((store, db)) = &self.project {
            let root = self.prefs.source_root(store.root());
            let action = self.comparisons.show(ui.ctx(), store, db, root)
                .or_else(||self.cards.show_popup(ui.ctx(), store, db, root, &mut self.comparisons));
            if let Some((origin, target)) = action {
                // The originating experiment can differ from the current main view.
                match target {
                    JumpTarget::CompareWindows(ids) => self.compare_on_board(ids),
                    JumpTarget::Comparison(id) => self.cards.open_metrics(db, origin.as_deref(), &[id]),
                    other => {
                        self.tree.context = origin;
                        self.jump_from_tree(other);
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
            }
        }
        if let Some((store, db)) = &mut self.project {
            self.tree.show_editor(ui.ctx(), db, store, &mut self.history);
        }
        if let Some((id,deep))=self.reasoning.card_request.take(){
            if deep {
                self.desk.change(studio::Mode::Home);
                self.desk.reason_origin=true;
                self.go_section(None);
                self.desk.descend(id);
            } else {
                crate::views::graph_canvas::request(ui,crate::views::graph_canvas::Inspect::Read(id));
            }
        }
        if let Some(eid)=self.tree.created_experiment.take(){
            if self.in_studio(){crate::views::graph_canvas::request(ui,crate::views::graph_canvas::Inspect::Edit(eid));}else if self.in_notebook() {
                self.book.filter.clear();
                self.book.select(eid);
            } else if let (Some(v),Some((_,db))) = (self.focus.as_ref().and_then(Focus::version), &self.project) {
                if crate::views::cards::participation(db,v,&eid).is_some() {
                    self.jump_from_tree(JumpTarget::VersionExperiments(v.into()));
                    self.choices.experiment=Some(eid);
                } else { self.jump_from_tree(JumpTarget::Experiment(eid)); }
            } else if self.page!=Page::Overview { self.jump_from_tree(JumpTarget::Experiment(eid)); }
        }
        self.show_dialog(ui.ctx());
        self.show_palette(ui.ctx());
        self.preferences_window(ui.ctx());
        self.manual_window(ui.ctx());
        if guiding {self.show_tour(ui);}
        if self.cli_open {
            self.cli_open = self.project.as_ref().is_some_and(|(store, _)|
                crate::cli_panel::show(ui.ctx(), store.root(), self.prefs.source_root(store.root()), &mut self.clipboard));
        }
        self.capture(ui);
    }
}

#[cfg(test)]
mod tree_focus_tests;

#[cfg(test)]
mod history_input_tests {
    use super::*;
    use egui::{Context, Event, RawInput, TextEdit};

    fn shortcut(redo: bool) -> Event {
        Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: if redo {
                Modifiers::COMMAND | Modifiers::SHIFT
            } else {
                Modifiers::COMMAND
            },
        }
    }

    #[test]
    fn native_and_keyboard_shortcuts_only_replay_once_and_respect_modals() {
        let ctx = Context::default();
        for (enabled, events, menu, expected) in [
            (true, vec![shortcut(false)], vec![false], vec![false]),
            (true, vec![shortcut(true)], vec![], vec![true]),
            (
                true,
                vec![shortcut(false), shortcut(true)],
                vec![],
                vec![false, true],
            ),
            (false, vec![shortcut(false)], vec![false], vec![]),
        ] {
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    actions = history_actions(
                        ui,
                        enabled,
                        &BoardState::default(),
                        &CompareState::default(),
                        menu.clone(),
                    );
                },
            );
            output.textures_delta.clear();
            assert_eq!(actions, expected);
        }
    }

    #[test]
    fn anchor_checkbox_draft_survives_menu_and_keyboard_undo_and_redo() {
        use egui::{PointerButton, Pos2, Rect, Shape};
        let root = rc_core::testutil::tmpdir("editor-undo");
        let (space, _) = Store::init_space(&root, "测试空间").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let original = db.gaps.values().next().unwrap().clone();
        let target = db.cards["card_i2"].clone();
        assert!(!original.ideal_cards.contains(&target.id));
        let ctx = Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let board = BoardState::default();
        let mut compare = CompareState::default();
        let mut history = History::default();
        let mut frame = |events, menu: Vec<bool>| {
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    actions = history_actions(ui, true, &board, &compare, menu.clone());
                    compare
                        .show(ui, &mut |db, cmd| history.submit(&store, db, cmd), &mut db)
                        .unwrap();
                },
            );
            output.textures_delta.clear();
            let labels: BTreeMap<_, _> = output
                .shapes
                .iter()
                .filter_map(|painted| {
                    let Shape::Text(t) = &painted.shape else {
                        return None;
                    };
                    Some((
                        t.galley.text().to_owned(),
                        t.visual_bounding_rect().center(),
                    ))
                })
                .collect();
            (labels, actions)
        };
        let mut labels = frame(vec![], vec![]).0;
        for label in ["修改锚点", target.title.as_str(), "保存"] {
            let pos = labels[label];
            // 普通 Window 的复选框改变草稿后，菜单和按键都不得触发全局历史。
            if label == "保存" {
                assert!(!ctx.text_edit_focused());
                let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id));
                assert!(focused.is_some_and(|response| response.rect.contains(labels[&target.title])));
                for redo in [false, true] {
                    assert!(frame(vec![shortcut(redo)], vec![]).1.is_empty());
                    assert!(frame(vec![], vec![redo]).1.is_empty());
                }
            }
            for pressed in [true, false] {
                frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    vec![],
                );
            }
            if label == target.title {
                // egui 鼠标点击只切换值；把键盘焦点也移到刚点击的真实复选框。
                let checkbox = ctx.interaction_snapshot(|i| i.clicked).expect("已点击锚点复选框");
                ctx.memory_mut(|m| m.request_focus(checkbox));
            }
            labels = frame(vec![], vec![]).0;
        }
        assert_eq!(frame(vec![shortcut(false)], vec![]).1, [false]);
        assert!(store.load().unwrap().0.gaps[&original.id]
            .ideal_cards
            .contains(&target.id));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn board_question_window_blocks_global_history_without_text_focus() {
        let root = rc_core::testutil::tmpdir("board-editor-undo");
        let (store, mut db) = Store::init_space(&root, "测试空间").unwrap();
        let id = rc_core::new_id(rc_core::Kind::Question);
        db.put(rc_core::Question {
            id: id.clone(),
            seq: 1,
            kind: rc_core::QuestionKind::Exploratory,
            title: "待编辑问题".into(),
            parent_id: None,
            body: vec![],
            closed: false,
            created_at: 0,
        });
        let ctx = Context::default();
        let mut board = BoardState::default();
        board.focus_question(&id);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            board
                .show(ui, &store, &mut db, &mut |_, _| unreachable!())
                .unwrap();
            assert!(board.editor_open());
            assert!(!ctx.text_edit_focused());
            assert!(history_actions(
                ui,
                true,
                &board,
                &CompareState::default(),
                vec![false, true]
            )
            .is_empty());
        });
        output.textures_delta.clear();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn focused_text_receives_undo_and_redo_from_menu_and_keyboard() {
        let ctx = Context::default();
        let root = rc_core::testutil::tmpdir("text-editor-undo");
        let (store, mut db) = Store::init_project(&root, "测试项目").unwrap();
        let mut compare = CompareState::default();
        compare.start_gap(&store, &mut db).unwrap();
        let mut value = "原文".to_string();
        let mut frame = |time, events, menu: Vec<bool>, focus| {
            let mut output = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let actions =
                        history_actions(ui, true, &BoardState::default(), &compare, menu.clone());
                    assert!(actions.is_empty());
                    let response = ui.add(TextEdit::singleline(&mut value));
                    if focus {
                        response.request_focus();
                    }
                },
            );
            output.textures_delta.clear();
            value.clone()
        };
        frame(0., vec![], vec![], true);
        frame(1., vec![], vec![], true);
        let edited = frame(2., vec![Event::Text("补充".into())], vec![], true);
        assert!(edited.contains("补充"));
        frame(3., vec![], vec![], true);
        assert_eq!(frame(4., vec![], vec![false], true), "原文");
        assert_eq!(frame(5., vec![shortcut(true)], vec![true], true), edited);
        assert_eq!(frame(6., vec![shortcut(false)], vec![], true), "原文");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn windows_ctrl_y_triggers_redo_when_no_text_is_focused() {
        let ctx = Context::default();
        let mut got = Vec::new();
        let mut output = ctx.run_ui(
            RawInput {
                events: vec![Event::Key {
                    key: Key::Y,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ui| {
                got = history_actions(
                    ui,
                    true,
                    &BoardState::default(),
                    &CompareState::default(),
                    vec![],
                );
            },
        );
        output.textures_delta.clear();
        assert_eq!(got, vec![true]);
    }
}
