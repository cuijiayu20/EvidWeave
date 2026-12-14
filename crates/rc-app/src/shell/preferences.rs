//! Preferences are an overlay. The canvas, tree selection and navigation stack stay live.
use super::rail::{self, Icon};
use super::*;
use egui::{Align, Context, Rect, Sense, Stroke, StrokeKind, TextEdit};
use theme::{text, Palette};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    General,
    Project,
    Commands,
    Local,
    Server,
}
impl Tab {
    const ALL: [Self; 5] = [
        Self::General,
        Self::Project,
        Self::Commands,
        Self::Local,
        Self::Server,
    ];
    fn info(self) -> (&'static str, Icon, &'static str) {
        match self {
            Self::General=>("通用",Icon::Settings,"外观 主题 浅色模式 深色模式 暗色模式 颜色 跟随系统 启动动画 空间位置 空间路径 空间目录 关于研脉 版本 appearance theme"),
            Self::Project=>("项目与源码",Icon::Folder,"当前项目 项目目录 源码目录 源码根目录 代码 文件夹 源码位置 项目路径 源码路径 仓库 source root"),
            Self::Commands=>("命令行与 AI",Icon::Book,"安装 卸载 启用 关闭 path 环境变量 项目命令 ai助手 技能 查询命令 复制路径 终端 rc-cli codex claude skill evidweave-cli"),
            Self::Local=>("备份与导出",Icon::Inbox,"本地备份 空间备份 备份恢复 从备份恢复 还原文件 导出数据 评测明细 实验数据 导出表格 错误明细 csv excel wps tar.gz"),
            Self::Server=>("WebDAV",Icon::Branch,"服务器备份 远程备份 从服务器恢复 上传 下载 账号 密码 网址 服务器地址 云备份 云端 nas https webdav"),
        }
    }
    fn matches(self, q: &str) -> bool {
        if q.is_empty() {
            return true;
        }
        let (label, _, aliases) = self.info();
        let terms = format!("{label} {aliases}").to_lowercase();
        let compact = terms.replace(' ', "");
        q.split_whitespace()
            .all(|word| terms.contains(word) || compact.contains(word))
    }
}

#[derive(Default)]
pub(super) struct Window {
    pub(super) visible: bool,
    tab: Tab,
    query: String,
    focus_search: bool,
    error: String,
    #[cfg(any(windows,target_os="macos"))]
    cli: crate::cli_setup::Panel,
}
impl Window {
    pub(super) fn select_project(&mut self) {self.tab=Tab::Project;}
    pub(super) fn select_commands(&mut self) {
        self.tab=Tab::Commands;
    }
    pub(super) fn open(&mut self, page: Page) {
        #[cfg(any(windows,target_os="macos"))]
        { self.cli = Default::default(); }
        self.visible = true;
        self.query.clear();
        self.error.clear();
        self.focus_search = true;
        if page == Page::Backup {
            self.tab = Tab::Local;
        }
    }
    pub(super) fn handle_keys(&mut self, ui: &Ui) {
        if !self.visible {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_search = true;
        }
        if !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            if self.query.is_empty() {
                self.visible = false;
            } else {
                self.query.clear();
                self.focus_search = true;
            }
            ui.ctx().request_repaint();
        }
    }
    fn nav(&mut self, ui: &mut Ui, compact: bool) -> bool {
        let p = Palette::from_ui(ui);
        let id = ui.make_persistent_id("preferences-search");
        let clear = !self.query.is_empty();
        ui.horizontal(|ui| {
            let w = ui.available_width() - if clear { 34. } else { 0. };
            let edit = ui.add_sized(
                [w, 30.],
                TextEdit::singleline(&mut self.query)
                    .id(id)
                    .hint_text("搜索设置"),
            );
            if self.focus_search {
                edit.request_focus();
                self.focus_search = false;
            }
            if clear
                && ui
                    .add(Button::new("×").frame(false))
                    .on_hover_text("清空搜索")
                    .clicked()
            {
                self.query.clear();
                edit.request_focus();
            }
        });
        let q = self.query.trim().to_lowercase();
        let tabs: Vec<_> = Tab::ALL.into_iter().filter(|t| t.matches(&q)).collect();
        if let Some(&first) = tabs.first() {
            if !tabs.contains(&self.tab) {
                self.tab = first;
            }
        } else {
            return false;
        }
        ui.add_space(8.);
        if compact {
            egui::ComboBox::from_id_salt("category")
                .width(ui.available_width())
                .selected_text(self.tab.info().0)
                .show_ui(ui, |ui| {
                    for t in tabs {
                        ui.selectable_value(&mut self.tab, t, t.info().0);
                    }
                });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("preference-sections")
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.;
                    for t in tabs {
                        if q.is_empty() && matches!(t, Tab::Project | Tab::Local) {
                            ui.add_space(14.);
                            ui.horizontal(|ui| {
                                ui.add_space(8.);
                                ui.label(
                                    text(
                                        if t == Tab::Project {
                                            "当前项目"
                                        } else {
                                            "空间数据"
                                        },
                                        12.,
                                    )
                                    .color(p.muted),
                                );
                            });
                            ui.add_space(3.);
                        }
                        let (label, icon, _) = t.info();
                        if rail::row(ui, icon, label, t == self.tab).clicked() {
                            self.tab = t;
                        }
                    }
                });
        }
        true
    }
}

fn display_path(path: &Path) -> String {
    #[cfg(windows)]
    let path = settings::strip_verbatim_prefix(path);
    path.display().to_string()
}

fn folder(ui: &mut Ui, title: &str, path: &Path) {
    ui.label(text(title, 15.).strong());
    let p = Palette::from_ui(ui);
    ui.add(
        egui::Label::new(text(display_path(path), 14.).color(p.muted))
            .wrap()
            .selectable(true),
    );
}

fn divider(ui: &mut Ui) {
    ui.add_space(12.);
    ui.separator();
    ui.add_space(12.);
}

// Each miniature uses the same sidebar and page colours as the actual theme.
fn theme_choice(ui: &mut Ui, mode: Appearance, label: &str, current: Appearance, w: f32) -> bool {
    let p = Palette::from_ui(ui);
    let (r, response) = ui.allocate_exact_size(vec2(w, 100.), Sense::click());
    let preview = Rect::from_min_size(r.min, vec2(w, 72.)).shrink(2.);
    for dark in [false, true] {
        let mut clip = preview;
        match mode {
            Appearance::System if dark => clip.min.x = preview.center().x,
            Appearance::System => clip.max.x = preview.center().x,
            Appearance::Light if dark => continue,
            Appearance::Dark if !dark => continue,
            _ => {}
        }
        let paint = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        let colors = Palette::new(dark);
        paint.rect_filled(preview, 7, colors.bg);
        let side = w * 0.29;
        let content = Rect::from_min_max(preview.min + vec2(side, 4.), preview.max - vec2(4., 4.));
        paint.rect_filled(content, 5, colors.panel);
        for n in 0..3 {
            let dot = preview.min + vec2(8. + 5. * n as f32, 9.);
            paint.circle_filled(dot, 1.6, colors.subtle);
        }
        for (n, ratio) in [0.56, 0.78, 0.66, 0.82].iter().enumerate() {
            let pos = content.min + vec2(8., 10. + n as f32 * 11.);
            let color = if n == 0 { colors.ink } else { colors.line };
            paint.rect_filled(
                Rect::from_min_size(pos, vec2((content.width() - 12.) * ratio, 4.)),
                2,
                color,
            );
        }
        paint.rect_filled(
            Rect::from_min_size(preview.min + vec2(5., 20.), vec2(side - 10., 8.)),
            3,
            colors.flow,
        );
    }
    let active = mode == current;
    let border = if active {
        p.flow
    } else if response.hovered() {
        p.border_strong
    } else {
        p.line
    };
    ui.painter().rect_stroke(
        preview.expand(1.),
        8,
        Stroke::new(if active { 2. } else { 1. }, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        r.center_bottom() - vec2(0., 11.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(14.),
        if active { p.flow } else { p.ink },
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl App {
    pub(super) fn preferences_window(&mut self, ctx: &Context) {
        if !self.preferences.visible {
            return;
        }
        let p = Palette::new(ctx.global_style().visuals.dark_mode);
        let outer = ctx.content_rect().size();
        let size = vec2(
            (outer.x - 40.).clamp(265., 865.),
            (outer.y - 74.).clamp(240., 598.),
        );
        let compact = size.x < 626.;
        let mut close = false;
        let modal = theme::modal(ctx, egui::Id::unique("preferences-window"))
            .frame(theme::dialog_frame(ctx).inner_margin(0).fill(p.panel))
            .show(ctx, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                let frame = ui.max_rect();
                let (nav, body) = if compact {
                    let h = 88.;
                    (
                        Rect::from_min_size(frame.min, vec2(size.x, h)),
                        Rect::from_min_max(frame.min + vec2(0., h), frame.max),
                    )
                } else {
                    let w = 198.;
                    (
                        Rect::from_min_size(frame.min, vec2(w, size.y)),
                        Rect::from_min_max(frame.min + vec2(w, 0.), frame.max),
                    )
                };
                ui.painter().rect_filled(
                    nav,
                    egui::CornerRadius {
                        nw: 12,
                        sw: if compact { 0 } else { 12 },
                        ne: if compact { 12 } else { 0 },
                        se: 0,
                    },
                    p.bg,
                );
                let mut left = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("nav")
                        .max_rect(nav.shrink(if compact { 9. } else { 14. })),
                );
                if !compact {
                    left.add_space(8.);
                    left.label(text("设置", 20.).strong());
                    left.add_space(12.);
                }
                let found = self.preferences.nav(&mut left, compact);
                let pad = if compact { 12. } else { 24. };
                let mut pane = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("settings-content")
                        .max_rect(body.shrink2(vec2(pad, 16.))),
                );
                let ui = &mut pane;
                ui.horizontal(|ui| {
                    ui.label(
                        text(
                            if found {
                                self.preferences.tab.info().0
                            } else {
                                "搜索设置"
                            },
                            21.,
                        )
                        .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui
                            .add_sized(
                                [28., 28.],
                                Button::new(text("×", 21.).color(p.muted)).frame(false),
                            )
                            .on_hover_text("关闭设置  Esc")
                            .clicked();
                    });
                });
                ui.add_space(8.);
                ui.separator();
                ui.add_space(10.);
                if !found {
                    ui.weak("没有匹配的设置");
                    if ui.link("清空搜索").clicked() {
                        self.preferences.query.clear();
                        self.preferences.focus_search = true;
                    }
                    return;
                }
                let tab = self.preferences.tab;
                egui::ScrollArea::vertical()
                    .id_salt(("preferences", tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 6.).max(100.));
                        ui.spacing_mut().item_spacing.y = 7.;
                        if !self.preferences.error.is_empty() {
                            ui.colored_label(p.bad, &self.preferences.error);
                        }
                        match self.preference_content(ui, tab) {
                            Ok(done) => close |= done,
                            Err(e) => self.preferences.error = e,
                        }
                    });
            });
        if self.tour.is_none() && (close || modal.should_close()) {
            self.preferences.visible = false;
            ctx.request_repaint();
        }
    }

    fn preference_content(&mut self, ui: &mut Ui, tab: Tab) -> Result<bool> {
        match tab {
            Tab::General => {
                ui.label(text("外观", 15.).strong());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    let w = ((ui.available_width() - 20.) / 3.).min(148.);
                    for (mode, label) in [
                        (Appearance::System, "跟随系统"),
                        (Appearance::Light, "浅色"),
                        (Appearance::Dark, "深色"),
                    ] {
                        let current = self.prefs.appearance;
                        if theme_choice(ui, mode, label, current, w) && current != mode {
                            self.prefs.appearance = mode;
                            match self.save_prefs() {
                                Ok(()) => {
                                    ui.ctx().set_theme(mode.preference());
                                    self.preferences.error.clear();
                                }
                                Err(e) => {
                                    self.prefs.appearance = current;
                                    self.preferences.error = e;
                                }
                            }
                        }
                    }
                });
                ui.weak("启动动画跟随系统的「减少动态效果」，重启研脉后生效。");
                divider(ui);
                if let Some(space) = &self.space_db.space {
                    ui.label(text("当前空间", 15.).strong());
                    ui.label(format!(
                        "{}  ·  {} 个项目",
                        space.name,
                        space.projects.len()
                    ));
                }
                let path = display_path(self.space.root());
                ui.add(
                    egui::Label::new(text(&path, 14.).color(Palette::from_ui(ui).muted))
                        .wrap()
                        .selectable(true),
                );
                if ui.link("复制路径").clicked() {
                    self.clipboard.copy(ui.ctx(), path, "空间路径");
                }
                self.clipboard.show_feedback(ui);
                divider(ui);
                ui.weak(format!("研脉   {}", env!("CARGO_PKG_VERSION")));
            }
            Tab::Project | Tab::Commands => {
                #[cfg(any(windows,target_os="macos"))]
                if tab==Tab::Commands {
                    let card=ui.scope(|ui|self.preferences.cli.show(ui,&mut self.clipboard));
                    onboarding::mark(ui,onboarding::Spot::Cli,card.response.rect);
                    if let Some(root)=std::env::current_exe().ok().and_then(|p|p.parent().map(Path::to_owned)) {
                        #[cfg(windows)]
                        let path=root.join("resources/python");
                        #[cfg(target_os="macos")]
                        let path=root.parent().unwrap_or(&root).join("Resources/python");
                        if path.join("rc/recorder.py").is_file(){
                            ui.horizontal_wrapped(|ui|{
                                ui.label("Python 运行记录器");
                                if ui.link("复制模块目录").on_hover_text(display_path(&path)).clicked(){
                                    self.clipboard.copy(ui.ctx(),display_path(&path),"记录器模块目录");
                                }
                                if ui.link("打开文件位置").clicked(){if let Err(e)=settings::reveal_in_file_manager(&path.join("rc/recorder.py")){self.preferences.error=e;}}
                            });
                        }
                    }
                    divider(ui);
                }
                let Some((store, db)) = &self.project else {
                    self.clipboard.show_feedback(ui);
                    ui.weak("选择要打开的项目");
                    if self.titles.is_empty() {
                        ui.weak("当前空间还没有项目。");
                    }
                    for (id, name) in &self.titles {
                        if ui.link(name).clicked() {
                            let id = id.clone();
                            self.run(Action::Project(id))?;
                            break;
                        }
                    }
                    return Ok(false);
                };
                let project = store.root();
                let src = self.prefs.source_root(project);
                let name = db.project.as_ref().map_or("未命名", |p| p.name.as_str());
                folder(ui, name, project);
                if ui.link("复制项目路径").clicked() {
                    self.clipboard
                        .copy(ui.ctx(), display_path(project), "项目路径");
                }
                divider(ui);
                if tab == Tab::Project {
                    folder(ui, "源码根目录", src);
                    if !src.is_dir() {
                        ui.colored_label(Palette::from_ui(ui).warn, "找不到源码目录，请重新选择。");
                    }
                    ui.weak("用于定位组件对应的源码。只影响本机的当前项目，不移动文件。");
                    let custom = src != project;
                    let choice = ui
                        .horizontal_wrapped(|ui| {
                            if ui.button("选择文件夹…").clicked() {
                                return settings::pick_folder().map(Some);
                            }
                            if custom && ui.link("使用项目目录").clicked() {
                                return Some(None);
                            }
                            None
                        })
                        .inner;
                    if let Some(new) = choice {
                        let prev = self.prefs.source_roots.get(project).cloned();
                        self.prefs.set_source_root(project, new)?;
                        if let Err(e) = self.save_prefs() {
                            match prev {
                                Some(path) => {
                                    self.prefs.source_roots.insert(project.to_owned(), path);
                                }
                                None => {
                                    self.prefs.source_roots.remove(project);
                                }
                            }
                            return Err(e);
                        }
                        self.preferences.error.clear();
                    }
                } else {
                    let command = crate::cli_panel::inspect_command(
                        &display_path(project),
                        &display_path(src),
                    );
                    ui.label(text("查询项目", 15.).strong());
                    ui.add(
                        egui::Label::new(text(&command, 14.).monospace())
                            .wrap()
                            .selectable(true),
                    );
                    if ui.button("复制查询命令").clicked() {
                        self.clipboard.copy(ui.ctx(), command, "查询命令");
                    }
                    divider(ui);
                    ui.label(text("AI 助手", 15.).strong());
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace("$evidweave-cli");
                        if ui.link("复制技能名").clicked() {
                            self.clipboard
                                .copy(ui.ctx(), "$evidweave-cli".into(), "技能名");
                        }
                    });
                    ui.weak("把技能名和项目路径发给助手，再说明要查找或记录的内容。");
                    ui.weak("运行 rc-cli ai --help 查看卡片和总览命令。");
                }
                self.clipboard.show_feedback(ui);
            }
            Tab::Local | Tab::Server => {
                // Persist any text still in the editor debounce interval before exporting.
                if self.flush_articles(None).is_err() {
                    ui.colored_label(
                        Palette::from_ui(ui).warn,
                        "有草稿未保存。备份和导出只包含已保存的内容。",
                    );
                }
                if let Some(path) = self.backup.controls(
                    ui,
                    self.space.root(),
                    self.space_db.space.as_ref(),
                    tab == Tab::Server,
                ) {
                    self.activate_space(Store::new(path))?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
