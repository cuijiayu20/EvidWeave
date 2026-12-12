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
        method_maps::MethodMapsState,
        metro::MetroState,
        outputs::OutputsState,
        research::ResearchState,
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
use crate::navigation::{self, PROJECT_GROUPS, WORKSPACE_PAGES};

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
    backup: BackupPage,
    compare: CompareState,
    compare_tab: CompareTab,
    canvas: CanvasState,
    today: TodayState,
    inbox: InboxState,
    space_domain: SpaceDomainState,
    method_maps: MethodMapsState,
    baselines: BaselinesState,
    research: ResearchState,
    trail: Vec<(Page, CompareTab, crate::views::research::ResearchLocation)> ,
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
            backup: BackupPage::default(),
            compare: CompareState::default(),
            compare_tab: CompareTab::ThreePane,
            canvas: CanvasState::default(),
            today: TodayState::default(),
            inbox: InboxState::default(),
            space_domain: SpaceDomainState::default(),
            method_maps: MethodMapsState::default(),
            baselines: BaselinesState::default(),
            research: ResearchState::default(),
            trail: Vec::new(),
            metro: MetroState::default(),
            runs_compare: RunsCompareState::default(),
            submissions: SubmissionsState::default(),
            outputs: OutputsState::default(),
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
            match page {
                Page::Research=>app.research.idea_tab=opts.tab,
                Page::Claims=>app.research.claim_tab=opts.tab,
                Page::Experiments=>app.research.exp_tab=opts.tab,
                Page::Phenomena=>app.research.phen_tab=opts.tab,
                _=>{}
            }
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
        self.trail.clear();
        let (db, issues) = space_db(&s)?;
        self.titles = names(&s, &db);
        self.prefs.space = Some(s.root().to_owned());
        self.space = s;
        self.history = History::default();
        self.space_db = db;
        self.project = None;
        self.page = Page::Board;
        self.board = BoardState::default();
        self.space_domain = SpaceDomainState::default();
        self.inbox = InboxState::default();
        self.palette = None;
        self.error = issue_text(&issues);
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
        self.trail.clear();
        self.history = History::default();
        let (store, db) = p;
        let root = store.root().canonicalize().unwrap_or_else(|_| store.root().to_owned());
        self.project = Some((Store::new(root), db));
        self.page = Page::Guide;
        self.compare = CompareState::default();
        self.compare_tab = CompareTab::ThreePane;
        self.canvas = CanvasState::default();
        self.method_maps = MethodMapsState::default();
        self.baselines = BaselinesState::default();
        self.research = ResearchState::default();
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
                self.set_project((s, db));
                self.error = issue_text(&issues);
            }
            Action::Page(page) => {
                if !page.is_space_page() && self.project.is_none() {
                    return Err("请先打开一个项目".into());
                }
                if self.page!=page { self.trail.clear(); }
                self.page = page;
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
    fn apply_jump(&mut self, target: JumpTarget) {
        if self.trail.len() >= 64 { self.trail.remove(0); }
        self.trail.push((self.page, self.compare_tab, self.research.location()));
        match target {
            JumpTarget::MethodNode { map_id, node_id } => {
                self.method_maps.focus(&map_id, &node_id);
                self.page = Page::MethodMaps;
            }
            JumpTarget::BaselineComponent {
                baseline_id,
                version_id,
                lineage_id,
            } => {
                self.baselines
                    .focus(&baseline_id, &version_id, lineage_id.as_deref());
                self.page = Page::Baselines;
            }
            JumpTarget::CapabilityDiagnostics(cap_id) => {
                self.metro.focus_capability(&cap_id);
                self.compare_tab = CompareTab::Diagnostics;
                self.page = Page::Compare;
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
            JumpTarget::Comparison(id) => {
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
            if self.ready_frames < 4 {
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
        }
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "macos")]
        {
            // 预留原生红绿灯和标题栏的拖动区域。
            let (_, titlebar) = ui.allocate_exact_size(
                vec2(ui.available_width(), 28.0), egui::Sense::drag(),
            );
            if titlebar.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
        }
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(33.0, 35.0), egui::Sense::hover());
            theme::logo(ui.painter(), r.center(), 31.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.strong("研脉");
                ui.small("科研工作台");
            });
        });
        ui.add_space(14.0);
        let space_name = self
            .space_db
            .space
            .as_ref()
            .map(|s| s.name.as_str())
            .unwrap_or("空间");
        ui.menu_button(
            theme::text(format!("{space_name}  ▾"), theme::TITLE).strong(),
            |ui| {
                for kind in [
                    DialogKind::OpenSpace,
                    DialogKind::NewSpace,
                    DialogKind::Migrate,
                ] {
                    if ui.button(kind.title()).clicked() {
                        ui.close();
                        self.dispatch(Action::Dialog(kind));
                    }
                }
            },
        );
        let nav_height = (ui.available_height() - 62.0).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("sidebar-nav")
            .max_height(nav_height)
            .show(ui, |ui| {
                theme::section(ui, "工作空间");
                for &page in WORKSPACE_PAGES {
                    if matches!(page, Page::Settings | Page::Backup) { continue; }
                    if nav(ui, page.name(), self.page == page) {
                        self.page = page;
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                theme::section(ui, "项目");
                let selected = self
                    .project
                    .as_ref()
                    .and_then(|(_, db)| db.project.as_ref())
                    .map(|p| p.id.clone());
                let mut open = None;
                for (id, title) in &self.titles {
                    if nav(ui, title, selected.as_ref() == Some(id)) {
                        open = Some(id.clone());
                    }
                }
                if let Some(id) = open {
                    self.dispatch(Action::Project(id));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("新建项目").clicked() {
                        self.dispatch(Action::Dialog(DialogKind::NewProject));
                    }
                    if ui.small_button("关联已有项目").clicked() {
                        self.dispatch(Action::Dialog(DialogKind::Register));
                    }
                });
                if self.project.is_some() {
                    ui.separator();
                    if nav(ui, Page::Guide.name(), self.page == Page::Guide) {
                        self.page = Page::Guide;
                    }
                    for group in PROJECT_GROUPS {
                        theme::section(ui, group.name);
                        for &page in group.pages {
                            if nav(ui, page.name(), self.page == page) {
                                self.page = page;
                            }
                        }
                    }
                }
            });
        ui.with_layout(Layout::bottom_up(egui::Align::Min), |ui| {
            if nav(ui, "设置", matches!(self.page, Page::Settings | Page::Backup)) {
                self.dispatch(Action::Page(Page::Settings));
            }
            if ui.button("搜索页面或记录　⌘K").clicked() {
                self.open_palette();
            }
        });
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

    fn show_settings(&mut self, ui: &mut Ui) -> Result<()> {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.page, Page::Settings, "通用");
            ui.selectable_value(&mut self.page, Page::Backup, "备份与恢复");
        });
        ui.add_space(10.);
        if self.page == Page::Backup {
            if let Some(restored) = self.backup.show(ui, self.space.root()) {
                self.activate_space(Store::new(restored))?;
            }
            return Ok(());
        }
        let mut changed = false;
        let mut project_choice = None;
        let palette = theme::Palette::from_ui(ui);
        let section = || Frame::new().fill(palette.panel).corner_radius(12)
            .stroke(egui::Stroke::new(1., palette.line)).inner_margin(16);
        egui::ScrollArea::vertical().id_salt("general_settings").show(ui, |ui| -> Result<()> {
            ui.set_max_width(ui.available_width().min(700.));
            section().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong("外观");
                    ui.add_space(12.);
                    for (mode, label) in [(Appearance::System,"跟随系统"), (Appearance::Light,"浅色"), (Appearance::Dark,"深色")] {
                        if ui.selectable_value(&mut self.prefs.appearance, mode, label).changed() {
                            ui.ctx().set_theme(mode.preference());
                            changed = true;
                        }
                    }
                });
                ui.weak("动画跟随系统的「减少动态效果」设置。更改系统选项后重新打开研脉即可生效。");
            });
            ui.add_space(8.);
            section().show(ui, |ui| -> Result<()> {
                ui.set_width(ui.available_width());
                ui.strong("项目源码位置");
                if let Some((store, db)) = &self.project {
                    let project = store.root();
                    let src = self.prefs.source_root(project);
                    let custom = src != project;
                    ui.label(format!("当前项目 · {}", db.project.as_ref().map(|p|p.name.as_str()).unwrap_or("未命名")));
                    ui.weak(format!("项目目录  {}", project.display()));
                    ui.add_space(4.);
                    ui.label(if custom { "源码根目录" } else { "源码根目录 · 默认使用项目目录" });
                    ui.add(egui::Label::new(theme::text(src.display().to_string(),theme::BODY).color(palette.flow)).wrap().selectable(true));
                    if !src.is_dir() { ui.colored_label(palette.warn, "找不到源码目录。请选择移动后的位置。"); }
                    ui.weak("例如模块指向 src/encoder.py 的第 42 行，研脉会从此目录查找该文件。切换目录不会移动源码或改写历史版本。");
                    ui.add_space(5.);
                    ui.horizontal_wrapped(|ui| -> Result<()> {
                        if ui.button("选择源码目录…").clicked() {
                            if let Some(path) = settings::pick_folder() {
                                self.prefs.set_source_root(project, Some(path))?;
                                changed = true;
                            }
                        }
                        if ui.add_enabled(custom, Button::new("使用项目目录")).clicked() {
                            self.prefs.set_source_root(project, None)?;
                            changed = true;
                        }
                        Ok(())
                    }).inner?;
                } else {
                    ui.weak("先打开需要设置源码位置的项目。每个项目可以选择不同的本机目录。");
                    for (id,name) in &self.titles {
                        if ui.link(name).clicked() { project_choice=Some(id.clone()); }
                    }
                }
                Ok(())
            }).inner?;
            ui.add_space(8.);
            section().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("命令行与助手");
                let mut visible = !self.prefs.hide_project_commands;
                if ui.checkbox(&mut visible, "在项目页右上角显示「项目命令」").changed() {
                    self.prefs.hide_project_commands = !visible;
                    changed = true;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(self.project.is_some(), Button::new("查看项目命令")).clicked(){self.cli_open=true;}
                    ui.weak(format!("研脉 {}  ·  rc-cli  ·  $evidweave-cli", env!("CARGO_PKG_VERSION")));
                });
            });
            Ok(())
        }).inner?;
        if let Some(id) = project_choice {
            self.run(Action::Project(id))?;
            self.page = Page::Settings;
        }
        if changed { self.save_prefs()?; }
        Ok(())
    }

    fn content(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if let Some((prev,_,_))=self.trail.last() {
                if ui.small_button(format!("← 返回{}",prev.name())).clicked() {
                    if let Some((page,cmp,pos))=self.trail.pop() {
                        self.page=page;
                        self.compare_tab=cmp;
                        self.research.restore(pos);
                    }
                }
            }
            let title = if self.page == Page::Backup { "设置" } else { self.page.name() };
            ui.heading(theme::text(title, theme::HEADING));
            if self.page == Page::Compare && self.project.is_some() {
                ui.add_space(12.0);
                for (tab, label) in [
                    (CompareTab::ThreePane, "三栏对照"),
                    (CompareTab::CoverageMatrix, "各路线的能力覆盖"),
                    (CompareTab::Diagnostics, "查看能力达成情况"),
                ] {
                    if ui.selectable_label(self.compare_tab == tab, label).clicked() {
                        self.compare_tab = tab;
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if matches!(self.page, Page::Board | Page::Today)
                    && ui.button("打开长文本推理示例").clicked()
                {
                    self.dispatch(Action::Demo);
                }
                if !self.prefs.hide_project_commands && !self.page.is_space_page() && self.project.is_some()
                    && ui.small_button("项目命令").on_hover_text("查看项目路径、命令行用法和助手技能").clicked()
                {
                    self.cli_open = true;
                }
                if !self.page.is_space_page() || self.page == Page::Today {
                    if let Some(project) = self.project.as_ref().and_then(|p| p.1.project.as_ref())
                    {
                        ui.weak(&project.name);
                    }
                }
            });
        });
        ui.weak(self.page.help());
        if let Some(destination) = navigation::related_work(ui, self.page) {
            self.page = destination;
            ui.ctx().request_repaint();
            return;
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        if !self.cli_open { self.clipboard.show_feedback(ui); }
        let mut jump: Option<JumpTarget> = None;
        let result = match self.page {
            Page::Guide => {
                if let Some(next) = navigation::guide(ui) { self.page = next; }
                Ok(())
            }
            Page::Settings | Page::Backup => self.show_settings(ui),
            Page::Today => {
                let proj_db = self.project.as_ref().map(|(_, db)| db);
                jump = self.today.show(ui, &self.space_db, proj_db);
                Ok(())
            }
            Page::Board => {
                if self.titles.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("这个空间还没有项目。");
                        if ui.button("新建第一个项目").clicked() {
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
                        jump = self.metro.show_metro(ui, db, &self.space_db);
                        Ok(())
                    }
                    Page::MethodMaps => {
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
                    Page::RunsCompare => {
                        jump = self.runs_compare.show(ui, store, db);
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
                    key: Key::Z,
                    pressed: true,
                    modifiers,
                    ..
                } = e
                {
                    if modifiers.matches_logically(Modifiers::COMMAND) {
                        return Some(modifiers.shift);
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
    });
    let mut actions = menu;
    actions.extend(keyboard);
    actions
}

fn nav(ui: &mut Ui, label: &str, on: bool) -> bool {
    ui.add(
        Button::selectable(on, label)
            .truncate()
            .min_size(vec2(ui.available_width(), 28.0)),
    )
    .clicked()
}
impl eframe::App for App {
    #[cfg(target_os = "macos")]
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let modal_open = ui.memory(|mem| mem.top_modal_layer().is_some());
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
        let side = ui.visuals().faint_bg_color;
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
            .resizable(true)
            .default_size(204.0)
            .min_size(166.0)
            .max_size(300.0)
            .frame(Frame::NONE.fill(side).inner_margin(12))
            .show(ui, |ui| self.sidebar(ui));
        #[cfg(target_os = "macos")]
        if let Some(native) = &mut self.native_sidebar {
            native.sync(_sidebar.response.rect.width(), viewport_width, ui.visuals().dark_mode);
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
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(ui.visuals().panel_fill).inner_margin(14))
            .show(ui, |ui| self.content(ui));
        self.show_dialog(ui.ctx());
        self.show_palette(ui.ctx());
        if self.cli_open {
            self.cli_open = self.project.as_ref().is_some_and(|(store, _)|
                crate::cli_panel::show(ui.ctx(), store.root(), self.prefs.source_root(store.root()), &mut self.clipboard));
        }
        self.capture(ui);
    }
}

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
}
