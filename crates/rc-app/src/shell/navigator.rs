//! Persistent project navigator. Only IDs and UI selections belong here.
//! Edits always operate on the complete project, never a filtered clone.
use super::*;
use crate::views::{experiment_scope::experiment_name, tree_names::version_title};
use egui::{Align, Stroke};

#[derive(Clone, Default)]
pub(super) struct Choices {
    pub version: Option<String>,
    pub experiment: Option<String>,
    pub map: Option<String>,
    pub metric: Option<String>,
    pub framework: Option<crate::views::framework::Browser>,
}

pub(super) struct Location {
    pub tree: crate::views::project_tree::TreeLocation,
    pub page: Page,
    pub tab: CompareTab,
    pub research: crate::views::research::ResearchLocation,
    pub focus: Option<Focus>,
    pub choices: Choices,
}

fn choose<'a>(
    ui: &mut Ui,
    label: &str,
    choices: &'a [String],
    selected: &mut Option<String>,
    preferred: Option<&str>,
    title: impl Fn(&str) -> String,
) -> Option<&'a str> {
    if choices.is_empty() {
        *selected = None;
        return None;
    }
    if selected.as_ref().is_none_or(|id| !choices.contains(id)) {
        *selected = preferred
            .and_then(|id| choices.iter().find(|v| v.as_str() == id))
            .or_else(|| choices.first())
            .cloned();
    }
    if choices.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.small(format!("{label} · {}", choices.len()));
            let w = ui.available_width().min(475.);
            egui::ComboBox::from_id_salt(("related_switcher", label))
                .width(w)
                .truncate()
                .selected_text(selected.as_deref().map(&title).unwrap_or_default())
                .show_ui(ui, |ui| {
                    ui.set_max_width(w);
                    for id in choices {
                        ui.selectable_value(selected, Some(id.clone()), title(id));
                    }
                });
        });
    }
    choices
        .iter()
        .find(|v| Some(*v) == selected.as_ref())
        .map(String::as_str)
}

impl App {
    pub(super) fn open_recent_project(&mut self) {
        let mut ids: Vec<_> = self
            .space_db
            .space
            .iter()
            .flat_map(|space| &space.projects)
            .map(|p| p.id.clone())
            .collect();
        let last = self.prefs.recent_projects.get(self.space.root());
        ids.sort_by_key(|id| Some(id) != last);
        let mut missed = None;
        for id in ids {
            match self.run(Action::Project(id)) {
                Ok(()) => {
                    if let Some(message) = missed {
                        self.error = Some(message);
                    }
                    return;
                }
                Err(e) => {
                    missed.get_or_insert(format!("上次项目暂时无法打开。{e}"));
                }
            }
        }
        if missed.is_some() {
            self.error = missed;
        }
    }

    fn project_entries(&self, ui: &mut Ui) -> Option<Action> {
        let current = self.project.as_ref().and_then(|(_, db)| db.project.as_ref());
        let mut action = None;
        ui.set_max_width(340.);
        for (id, name) in &self.titles {
            let selected = current.is_some_and(|p| p.id == *id);
            if ui.selectable_label(selected, name).clicked() {
                action = Some(if selected { Action::Page(Page::Overview) }
                    else { Action::Project(id.clone()) });
            }
        }
        ui.separator();
        if ui.button("新建项目").clicked() {
            action = Some(Action::Dialog(DialogKind::NewProject));
        }
        if self.project.is_some() {
            for (title, page) in [
                (Page::MethodMaps.name(), Page::MethodMaps),
                (Page::Baselines.name(), Page::Baselines),
                ("导入与审阅", Page::Submissions),
                ("导出成果", Page::Outputs),
            ] {
                if ui.button(title).clicked() { action = Some(Action::Page(page)); }
            }
        }
        ui.separator();
        ui.menu_button("管理空间", |ui| {
            if let Some(space) = &self.space_db.space {
                ui.weak(format!("当前空间 · {}", space.name));
                ui.separator();
            }
            for &page in WORKSPACE_PAGES {
                if !matches!(page, Page::Settings | Page::Backup) && ui.button(page.name()).clicked() {
                    action = Some(Action::Page(page));
                }
            }
            ui.separator();
            for kind in [DialogKind::NewSpace, DialogKind::OpenSpace, DialogKind::Register, DialogKind::Migrate] {
                if ui.button(kind.title()).clicked() { action = Some(Action::Dialog(kind)); }
            }
        });
        if action.is_some() {
            ui.close();
        }
        action
    }

    fn project_picker(&mut self, ui: &mut Ui) {
        let name = self.project.as_ref().and_then(|(_, db)| db.project.as_ref())
            .map(|p| p.name.as_str()).unwrap_or("选择项目");
        let mut action = None;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(29., 29.), egui::Sense::hover());
            theme::logo(ui.painter(), r.center(), 28.);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                ui.small("当前项目");
                egui::ComboBox::from_id_salt("project_picker")
                    .width(ui.available_width() - 1.)
                    .truncate()
                    .selected_text(theme::text(name, theme::TITLE).strong())
                    .show_ui(ui, |ui| action = self.project_entries(ui));
            });
        });
        if let Some(action) = action { self.dispatch(action); }
    }

    fn quick_navigation(&mut self, ui: &mut Ui) {
        let mut page = None;
        let mut methods = false;
        theme::segmented_bar(ui, |ui| {
            for (target, label) in [(Page::Overview, "总览"), (Page::Statistics, "统计")] {
                if theme::compact_segment(ui, self.page == target, label)
                    .on_hover_text(target.name())
                    .clicked()
                {
                    page = Some(target);
                }
            }
        });
        ui.menu_button("研究推理 ▾", |ui| {
            for target in [Page::Metro, Page::Compare, Page::Domain, Page::Ideal] {
                if ui.selectable_label(self.page == target, target.name()).clicked() {
                    page = Some(target);
                    ui.close();
                }
            }
            if ui.button("方法框架").on_hover_text("按整体框架浏览，双击查看各版流程图").clicked() {
                page=Some(Page::Metro);
                methods=true;
                ui.close();
            }
            ui.separator();
            if self.project.is_some() && ui.button("实验错误").clicked() {
                self.errors = Some(crate::views::errors::Browser::new(""));
                ui.close();
            }
            if ui.button("错误图像").clicked() {
                self.research.phen_tab = 3;
                self.research.selected_phenomenon = None;
                page = Some(Page::Phenomena);
                ui.close();
            }
            ui.menu_button("记录与编辑", |ui| {
                for target in [Page::Phenomena,Page::Research,Page::Experiments,Page::Claims] {
                    if ui.button(target.name()).clicked() {
                        if target == Page::Phenomena { self.research.phen_tab = 0; }
                        page = Some(target);
                        ui.close();
                    }
                }
            });
            if ui.button(Page::Guide.name()).clicked() {
                page = Some(Page::Guide);
                ui.close();
            }
        });

        if let Some(page) = page {
            if page == Page::Statistics { self.statistics.path = false; }

            self.dispatch(Action::Page(page));
            if methods {
                if let Some((_,db))=&self.project {self.reasoning.methods(db,&self.space_db);}
            }
        }
    }

    pub(super) fn tree_home(&mut self, ui: &mut Ui) {
        let mut action = None;
        let mut organize = false;
        let p = theme::Palette::from_ui(ui);
        theme::toolbar_card(&p)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
                    theme::logo(ui.painter(), r.center(), 28.);
                    ui.menu_button("项目 ▾", |ui| {
                        action = self.project_entries(ui);
                        if let Some((_, db)) = &self.project {
                            ui.separator();
                            let orphan_count = db
                                .method_maps
                                .values()
                                .filter(|m| !crate::views::tree_names::has_parent(db, m))
                                .count();
                            if orphan_count > 0
                                && ui
                                    .button(format!("整理归属（{orphan_count} 张图）"))
                                    .clicked()
                            {
                                organize = true;
                                ui.close();
                            }
                        }
                    });
                    if !self.trail.is_empty() && theme::chip_button(ui, "← 返回").clicked() {
                        self.return_to_previous();
                    }
                    self.quick_navigation(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("设置").clicked() {
                            action = Some(Action::Page(Page::Settings));
                        }
                        if ui.button("搜索  ⌘K").clicked() {
                            self.open_palette();
                        }
                        let (_, drag) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(0.), 30.),
                            egui::Sense::drag(),
                        );
                        if drag.drag_started() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                    });
                });
            });
        if organize {
            if let Some((_, db)) = &self.project { self.method_maps.organize(db); }
            action = Some(Action::Page(Page::MethodMaps));
        }
        if let Some(action) = action { self.dispatch(action); }
        if !self.on_tree_home() {
            ui.ctx().request_repaint();
            return;
        }
        ui.add_space(10.);
        if let Some((store, db)) = &self.project {
            if let Some(target) = self.tree.home(ui, db,Some(self.prefs.source_root(store.root()))) {
                self.jump_from_tree(target);
                ui.ctx().request_repaint();
                return;
            }
        }
        if self.tree.progress.open {
            use crate::views::project_tree::progress::Next;
            let Some((store, db)) = &mut self.project else {
                return;
            };
            match self.tree.progress.show(
                ui,
                store,
                db,
                &self.space,
                &mut self.space_db,
                &mut self.history,
            ) {
                Some(Next::Open(target)) => self.jump_from_tree(target),
                Some(Next::Matrix) => {
                    self.remember_location();
                    self.research.phen_tab = 2;
                    self.research.evidence.clear_matrix_filter();
                    self.page = Page::Phenomena;
                }
                Some(Next::Trend) => {
                    self.remember_location();
                    self.statistics.path = true;
                    self.page = Page::Statistics;
                }
                Some(Next::Conditions) => {
                    self.remember_location();
                    self.research.exp_tab = 2;
                    self.page = Page::Experiments;
                }
                None => {}
            }
        }
    }

    fn mini_tree(&mut self, ui: &mut Ui) {
        if self.page == Page::Overview {
            return;
        }
        let Some((_, db)) = &self.project else {
            return;
        };
        let p = theme::Palette::from_ui(ui);
        let mut pending = None;
        let model = self.current_is_model();
        let extra = if self.focus.is_some() && !tree_focus::local(self.page) { 185. } else { 157. };
        let h = (ui.available_height() - extra).max(135.);
        theme::sub_card_frame(&p)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ui
                        .button(if self.tree_collapsed {
                            "▸ 项目树"
                        } else {
                            "▾ 项目树"
                        })
                        .clicked()
                    {
                        self.tree_collapsed = !self.tree_collapsed;
                    }
                    if self.focus.is_some() && theme::chip_button(ui, "查看全部").clicked() {
                        pending = Some(Go::Clear);
                    }
                });
                if !self.tree_collapsed {
                    ui.add_space(4.);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_height(h);
                            if let Some(target) =
                                self.tree.mini(ui, db, self.focus.as_ref().map(|f| {
                                    if self.tree.version_view(db) { f.version().unwrap_or_else(|| f.id()) }
                                    else { f.id() }
                                }), self.page == Page::Experiments && self.focus.as_ref().and_then(Focus::version).is_some())
                            {
                                pending = Some(Go::Jump(target));
                            }
                        },
                    );
                }
                if let Some(focus) = &self.focus {
                    if !tree_focus::local(self.page) || self.tree_collapsed {
                        let (kind, name) = focus.label(db);
                        ui.add(egui::Label::new(format!("{kind} · {name}")).truncate()).on_hover_text(name);
                    }
                }
                // Keep the active destinations outside the scrolling tree.
                ui.add_space(5.);
                Frame::new()
                    .fill(p.track)
                    .stroke(Stroke::new(1., p.line))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(3, 2))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            let drawing = if self.page == Page::Baselines
                                || self.focus.as_ref().and_then(Focus::version).is_some_and(|id| {
                                    matches!(
                                        crate::views::project_tree::architecture(db, id),
                                        Some(JumpTarget::BaselineComponent { .. })
                                    )
                                })
                            {
                                Page::Baselines
                            } else {
                                Page::MethodMaps
                            };
                            let scoped=self.focus.as_ref().and_then(Focus::version).is_some();
                            for (page, label) in [
                                (Page::VersionDetails, if model { "模型" } else { "版本" }),
                                (drawing, drawing.name()),
                                (Page::Experiments, "实验"),
                                (Page::RunsCompare, "结果"),
                            ] {
                                if scoped && page==Page::RunsCompare {continue;}
                                let active = self.page == page || (scoped && self.page==Page::RunsCompare && page==Page::Experiments);
                                if theme::compact_segment(ui, active, label).clicked() {
                                    pending = Some(Go::Page(page));
                                }
                            }
                        });
                    });
            });
        if let Some(go) = pending {
            match go {
                Go::Jump(target) => self.jump_from_tree(target),
                Go::Clear => self.clear_focus(),
                Go::Page(page) => {
                    if matches!(page,Page::Experiments|Page::RunsCompare) {
                        if let Some(id) = self.focus.as_ref().and_then(Focus::version) {
                            self.jump_from_tree(JumpTarget::VersionExperiments(id.into()));
                            ui.ctx().request_repaint();
                            return;
                        }
                    }
                    if page == Page::VersionDetails {
                        if self.focus.is_none() {
                            self.tree.show_versions();
                            self.dispatch(Action::Page(Page::Overview));
                            return;
                        }
                        if self.focus.as_ref().and_then(Focus::version).is_some() {
                            self.tree.show_versions();
                        }
                    }
                    let page = if page == Page::MethodMaps {
                        if self.page == Page::Baselines { Page::Baselines }
                        else if let Some(vid) = self.focus.as_ref().and_then(Focus::version) {
                            match crate::views::project_tree::architecture(&self.project.as_ref().unwrap().1, vid) {
                                Some(JumpTarget::BaselineComponent { .. }) => Page::Baselines,
                                _ => Page::MethodMaps,
                            }
                        } else { page }
                    } else { page };
                    self.dispatch(Action::Page(page));
                }
            }
            ui.ctx().request_repaint();
        }
    }
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "macos")]
        {
            let (_, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 26.), egui::Sense::drag());
            if r.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
        }
        self.project_picker(ui);
        ui.add_space(7.);
        if self.project.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                self.quick_navigation(ui);
            });
            ui.add_space(6.);
            if self.page == Page::Metro {
                if let Some((_,db)) = &self.project { self.reasoning.sidebar(ui,db,&self.space_db); }
            } else if self.page==Page::MethodMaps && self.choices.framework.is_some() && matches!(self.focus,Some(Focus::Map{..})) {
                if let (Some((_,db)),Some(browser),Some(Focus::Map{id,..}))=(&self.project,&mut self.choices.framework,&self.focus){
                    let selected=self.method_maps.selected_node.as_ref().or(self.method_maps.current_parent.as_ref());
                    if let Some((map,node))=browser.sidebar(ui,db,&self.space_db,id,selected){
                        self.method_maps.focus(&map,&node);
                        self.focus=Some(Focus::Map{id:map,node});
                    }
                }
            } else {
                self.mini_tree(ui);
            }
            ui.add_space(5.);
        }
        // The project picker is the only space switcher. Keep the remaining
        // height for the tree rather than duplicating every destination below.
        if self.project.is_none() {
            for page in [Page::Board, Page::SpaceDomain, Page::Inbox] {
                if nav(ui, page.name(), self.page == page) { self.dispatch(Action::Page(page)); }
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if nav(
                ui,
                "设置",
                matches!(self.page, Page::Settings | Page::Backup),
            ) {
                self.dispatch(Action::Page(Page::Settings));
            }
            ui.add_space(4.);
            if ui
                .add(
                    Button::new("搜索页面或记录　⌘K")
                        .corner_radius(7)
                        .truncate()
                        .min_size(vec2(ui.available_width(), 29.0)),
                )
                .clicked()
            {
                self.open_palette();
            }
        });
    }

    pub(super) fn clear_focus(&mut self) {
        if self.page == Page::VersionDetails {
            self.tree.show_versions();
            self.dispatch(Action::Page(Page::Overview));
            return;
        }
        self.remember_location();
        self.focus = None;
        self.choices = Choices::default();
    }

    pub(super) fn show_focus(&mut self, ui: &mut Ui) -> bool {
        let Some(focus) = &self.focus else {
            self.baselines.restrict_to(None, None);
            self.method_maps.restrict_to(None, None);
            self.runs_compare.restrict_to(None, None, None);
            self.research.restrict_to(None, None);
            return true;
        };
        if !tree_focus::local(self.page) {
            return true;
        }
        let Some((_, db)) = &self.project else {
            return false;
        };
        if self.page == Page::MethodMaps {
            if let (Some(browser),Focus::Map{id,node})=(&mut self.choices.framework,focus) {
                if let Some(action)=browser.show(ui,db,&self.space_db,id) {
                    let JumpTarget::MethodNode {map_id:map,node_id:step}=action else {
                        self.apply_jump(action);
                        return false;
                    };
                    self.method_maps.restrict_to(Some(&map),Some(&step));
                    self.method_maps.focus(&map,&step);
                    self.focus=Some(Focus::Map{id:map,node:step});
                } else {
                    self.method_maps.restrict_to(Some(id),Some(node));
                }
                return true;
            }
        }
        // Looking at a drawing does not need a full card-library query on each frame.
        let links = match (self.page,focus) {
            (Page::Baselines,Focus::Version{..}) | (Page::Experiments,Focus::Version{lineage:None,..})
            | (Page::VersionDetails,Focus::Version{..}) => Relations::default(),
            _=>Relations::for_focus(db,focus),
        };
        if matches!(self.page, Page::VersionDetails | Page::Baselines | Page::MethodMaps)
            && focus.version().is_none() && (self.page == Page::VersionDetails || matches!(focus, Focus::Experiment(_) | Focus::Run { .. }))
        {
            let ids = links.version_ids();
            if self.choices.version.as_ref().is_none_or(|id| !ids.contains(id)) {
                self.choices.version = ids.first().cloned();
                self.choices.map = None;
            }
            let previous=self.choices.version.clone();
            choose(ui,"参与版本",&ids,&mut self.choices.version,None,|id|version_title(db,id));
            if self.choices.version!=previous{self.choices.map=None;}
        }
        if self.page == Page::VersionDetails { return true; }
        let canvas_version = match focus {
            Focus::Version { id, .. } if self.page==Page::Baselines => Some(id.as_str()),
            Focus::Version { id, lineage: None } => Some(id.as_str()),
            Focus::Experiment(_) | Focus::Run { .. } => self.choices.version.as_deref(),
            _ => None,
        };
        let canvas = matches!(self.page, Page::MethodMaps | Page::Baselines);
        if canvas && canvas_version.is_some() {
            let id = canvas_version.unwrap();
            let mut catalog=None;
            let mut next = None;
            ui.horizontal_wrapped(|ui| {
                if focus.version().is_some() || links.version_ids().len() <= 1 {
                    ui.strong(version_title(db, id));
                }
                theme::segmented_bar(ui, |ui| {
                    for page in [Page::MethodMaps, Page::Baselines] {
                        if theme::segment(ui, self.page == page, page.name()).clicked() {
                            next = Some(page);
                        }
                    }
                });
                if focus.version().is_some() && ui.button("实验").on_hover_text("只看当前版本的实验与实测值").clicked() {
                    next=Some(Page::Experiments);
                }
                if db.snapshot_of_version(id).is_some_and(|s|!s.components.is_empty())
                    && !crate::views::evaluation_tools::is_tool(db,id) && ui.button("组件目录").clicked(){
                    let part=if self.page==Page::Baselines && self.baselines.selected_version.as_deref()==Some(id){
                        self.baselines.selected_lineage.clone()
                    }else{None};
                    catalog=Some((id.to_owned(),part));
                }
            });
            if let Some((vid,part))=catalog {
                self.remember_location();
                self.tree.locate_component(vid,part);
                self.focus=None;
                self.choices=Choices::default();
                self.page=Page::Overview;
                ui.ctx().request_repaint();
                return false;
            }
            if let Some(page) = next {
                if page == Page::Experiments { self.jump_from_tree(JumpTarget::VersionExperiments(id.into())); }
                else { self.dispatch(Action::Page(page)); }
                return false;
            }
        } else if !matches!(focus,Focus::Experiment(_) | Focus::Run{..} | Focus::Version{lineage:None,..}) {
            let (kind,name)=focus.label(db);
            ui.add(egui::Label::new(format!("{kind} · {name}")).truncate()).on_hover_text(name);
        }
        ui.add_space(5.);
        match self.page {
            Page::Baselines => {
                let ids = links.version_ids();
                let version = match focus {
                    Focus::Experiment(_) | Focus::Run { .. } => canvas_version,
                    Focus::Baseline(id) if ids.is_empty() => {
                        if self.baselines.selected_baseline.as_ref() != Some(id) {
                            self.baselines.focus(id, "", None);
                        }
                        Some("")
                    }
                    Focus::Version { id, .. } => Some(id.as_str()),
                    _ => choose(
                        ui,
                        "关联版本",
                        &ids,
                        &mut self.choices.version,
                        links.version(focus),
                        |id| version_title(db, id),
                    ),
                };
                let Some(version) = version else {
                    ui.weak("没有关联的模型版本。");
                    return false;
                };
                let lineage = if let Focus::Version { lineage, .. } = focus {
                    lineage.as_deref()
                } else {
                    None
                };
                self.baselines.restrict_to(Some(version), lineage);
            }
            Page::MethodMaps => {
                let mut maps = links.map_ids();
                if let Some(vid) = canvas_version {
                    maps.retain(|mid| db.method_maps.get(mid).is_some_and(|m|
                        rc_core::card_library::relations::mapped(db,m,vid)));
                }
                let current = choose(
                    ui,
                    "方法流程",
                    &maps,
                    &mut self.choices.map,
                    canvas_version.and_then(|id| db.versions.get(id)).and_then(|v| v.method_map_id.as_deref())
                        .or_else(|| links.preferred_map(db, focus)),
                    |id| {
                        db.method_maps
                            .get(id)
                            .map(|m| crate::views::tree_names::map_title(db, m))
                            .unwrap_or_default()
                    },
                );
                let Some(map) = current else {
                    ui.weak("当前记录还没有方法流程。");
                    return false;
                };
                let node = if let Focus::Map { id, node } = focus {
                    (id == map).then_some(node.as_str())
                } else {
                    None
                };
                self.method_maps.restrict_to(Some(map), node);
            }
            Page::Experiments if matches!(focus, Focus::Version { lineage: None, .. }) => {
                use crate::views::{cards, project_tree::Edit};
                let id = focus.version().unwrap();
                let ids = cards::experiments(db, id);
                if self.choices.experiment.as_ref().is_none_or(|e| !ids.contains(e)) {
                    self.choices.experiment = ids.first().cloned();
                    self.choices.metric = None;
                }
                let mut create = false;
                ui.horizontal_wrapped(|ui| {
                    ui.strong(version_title(db, id));
                    if let [eid] = ids.as_slice() {
                        ui.separator();
                        ui.label(experiment_name(db,eid));
                    } else if !ids.is_empty() {
                        ui.separator();
                        ui.weak(format!("实验 · {}", ids.len()));
                        let width = ui.available_width().min(372.).max(210.);
                        egui::ComboBox::from_id_salt(("version_experiment", id))
                            .width(width).truncate()
                            .selected_text(experiment_name(db, self.choices.experiment.as_deref().unwrap()))
                            .show_ui(ui, |ui| {
                                ui.set_width(420.);
                                for eid in &ids {
                                    let usage = cards::participation(db,id,eid).unwrap_or_default();
                                    let name = format!("{}    ·    {usage}",experiment_name(db,eid));
                                    if ui.selectable_value(&mut self.choices.experiment, Some(eid.clone()), name).changed() {
                                        self.choices.metric = None;
                                    }
                                }
                            });
                    }
                    if ids.is_empty() && ui.button("＋ 新建实验").clicked() { create = true; }
                });
                if create { self.tree.start_edit(Edit::Experiment(Some(id.to_owned()))); }
                let Some(eid) = self.choices.experiment.as_deref() else {
                    self.research.restrict_to(None, None);
                    ui.add_space(16.);
                    ui.weak("当前版本还没有实验。可以新建一项，或关联已有实验。");
                    if ui.button("关联已有实验").clicked() { self.tree.start_edit(Edit::Relations(id.into())); }
                    return false;
                };
                self.research.restrict_to(Some(eid), None);
            }
            Page::Experiments => {
                let run = if let Focus::Run { id, .. } = focus {
                    Some(id.as_str())
                } else {
                    None
                };
                let ids = links.experiment_ids();
                let exp = choose(
                    ui,
                    "关联实验",
                    &ids,
                    &mut self.choices.experiment,
                    links.experiment(focus),
                    |id| experiment_name(db, id),
                );
                if exp.is_none() && run.is_none() {
                    if let Some(id) = focus.version() {
                        use crate::views::project_tree::Edit;
                        ui.weak(format!("{} 暂无实验", version_title(db, id)));
                        ui.horizontal(|ui| {
                            if ui.button("＋ 新建实验").clicked() {
                                self.tree.start_edit(Edit::Experiment(Some(id.into())));
                            }
                            if ui.button("关联已有实验").clicked() {
                                self.tree.start_edit(Edit::Relations(id.into()));
                            }
                        });
                    } else { ui.weak("还没有关联实验。"); }
                    return false;
                }
                self.research.restrict_to(exp, run);
            }
            Page::RunsCompare => match focus {
                Focus::Version { id, lineage: None } => {
                    let active=self.choices.experiment.as_deref().filter(|e|
                        crate::views::cards::participation(db,id,e).is_some());
                    if let Some(eid)=active {
                        self.runs_compare.restrict_participation(db,id,eid);
                        if ui.small_button("查看本版全部结果").clicked(){
                            self.choices.experiment=None;
                            self.runs_compare.restrict_version(id);
                        }
                    } else { self.runs_compare.restrict_version(id); }
                },
                Focus::Experiment(id) => self.runs_compare.restrict_to(Some(id), None, None),
                Focus::Run {
                    id,
                    eval,
                    experiment,
                } => {
                    self.runs_compare
                        .restrict_to(experiment.as_deref(), Some(id), eval.as_deref())
                }
                _ => self.runs_compare.restrict_related(
                    &links.experiment_ids(),
                    &links.run_ids(),
                    &links.comparison_ids(),
                    links.evaluation_ids().as_deref(),
                ),
            },
            _ => {}
        }
        true
    }
}
