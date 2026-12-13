use crate::{
    settings, theme,
    shell::{Action, App, Page},
};
use egui::{Context, Key, RichText, TextEdit};
use rc_core::{workspace, ModelKind, Store};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
pub enum DialogKind {
    OpenSpace,
    NewSpace,
    NewProject,
    Register,
    Migrate,
}
impl DialogKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::NewSpace => "新建空间",
            Self::OpenSpace => "打开空间",
            Self::NewProject => "新建项目",
            Self::Register => "关联已有项目",
            Self::Migrate => "迁移旧工作区",
        }
    }
    fn help(self) -> &'static str {
        match self {
            Self::NewSpace => "填写名称即可自动保存。也可以选择父文件夹，空间中的项目会一起保存在这里。",
            Self::OpenSpace => "选择已有的研究空间。",
            Self::NewProject => "填写名称后，项目会自动保存在当前空间下。",
            Self::Register => "选择已有项目的文件夹。原有资料会留在原处。",
            Self::Migrate => "将旧工作区的项目导入当前空间，原文件保留在原位置。",
        }
    }
    fn needs_name(self) -> bool {
        matches!(self, Self::NewProject | Self::NewSpace)
    }
}
pub struct Dialog {
    kind: DialogKind,
    name: String,
    path: String,
    problem: Option<String>,
    first: bool,
}
impl Dialog {
    pub fn new(kind: DialogKind) -> Self {
        Self {
            kind,
            name: String::new(),
            path: String::new(),
            problem: None,
            first: true,
        }
    }
    fn selected_path(&self) -> Result<PathBuf, String> {
        let path = self.path.trim();
        if path.is_empty() {
            return Err("请选择文件夹或填写绝对路径".into());
        }
        let p = if path == "~" {
            settings::user_home_dir().ok_or("找不到用户目录")?
        } else if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
            settings::user_home_dir().ok_or("找不到用户目录")?.join(rest)
        } else {
            PathBuf::from(path)
        };
        if !p.is_absolute() {
            return Err("请填写绝对路径".into());
        }
        Ok(p)
    }

    // Use one resolver for both the location preview and the actual write.
    fn destination(&self, space: &Path) -> Result<PathBuf, String> {
        if !self.kind.needs_name() {
            return self.selected_path();
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("请填写名称".into());
        }
        let windows_reserved = cfg!(windows) && {
            let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
            matches!(
                stem.as_str(),
                "CON"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
            )
        };
        if matches!(name, "." | "..")
            || name.contains(['/', '\\'])
            || (cfg!(windows)
                && (windows_reserved
                    || name.contains(['<', '>', ':', '"', '|', '?', '*'])
                    || name.ends_with(['.', ' '])))
            || name.chars().any(char::is_control)
            || Path::new(name).file_name() != Some(std::ffi::OsStr::new(name))
        {
            return Err("名称只能是一个文件夹名，不能包含路径或非法字符。".into());
        }
        if self.kind == DialogKind::NewProject {
            if !self.path.trim().is_empty() {
                return Err("新项目保存在当前空间下，请只填写项目名称。".into());
            }
            return Ok(space.join("projects").join(name));
        }
        if self.path.trim().is_empty() {
            return Ok(settings::data_dir().join("Spaces").join(name));
        }
        let parent = self.selected_path()?;
        if parent.file_name() == Some(std::ffi::OsStr::new(name)) && parent.is_dir() {
            // The user picked an existing folder named after the space.
            // App::new_space checks that this folder is empty.
            Ok(parent)
        } else {
            Ok(parent.join(name))
        }
    }

    fn apply(&self, app: &mut App) -> Result<(), String> {
        let name = self.name.trim();
        let dest = self.destination(app.space.root())?;
        match self.kind {
            DialogKind::OpenSpace => app.activate_space(Store::new(dest)),
            DialogKind::NewSpace => {
                if dest.is_symlink() {
                    return Err("空间目录不能是符号链接，请更换保存位置。".into());
                }
                app.new_space(&dest, name)
            }
            DialogKind::NewProject => {
                let parent = app.space.root().join("projects");
                if parent.is_symlink() {
                    return Err("项目目录指向了其他位置，无法在此新建项目。".into());
                }
                match dest.symlink_metadata() {
                    Ok(_) => return Err("已有同名文件或文件夹。请更换项目名称，或关联已有项目。".into()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("无法检查项目保存位置。{e}")),
                }
                let p = workspace::create_project(&app.space, &dest, name)
                    .map_err(|e| e.to_string())?;
                app.refresh_space()?;
                app.set_project(p);
                Ok(())
            }
            DialogKind::Register => {
                let r =
                    workspace::register_project(&app.space, &dest).map_err(|e| e.to_string())?;
                app.refresh_space()?;
                app.run(Action::Project(r.id))
            }
            DialogKind::Migrate => {
                let r = workspace::migrate_workspace(&app.space, &dest).map_err(|e| e.to_string())?;
                app.refresh_space()?;
                app.run(Action::Project(r.id))
            }
        }
    }
}
impl App {
    pub fn show_dialog(&mut self, ctx: &Context) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;
        let modal = theme::modal(ctx, egui::Id::unique("workspace-edit")).show(ctx, |ui| {
            theme::dialog_body(ui, 450.);
            theme::dialog_heading(ui, d.kind.title(), d.kind.help());
            egui::ScrollArea::vertical()
                .max_height(theme::dialog_height(ctx, 224.))
                .show(ui, |ui| {
                    if d.kind.needs_name() {
                        let (field, example) = if d.kind == DialogKind::NewSpace {
                            ("空间名称", "例如，视觉研究")
                        } else {
                            ("项目名称", "例如，长文本推理")
                        };
                        ui.strong(field);
                        let r = ui.add(
                            TextEdit::singleline(&mut d.name)
                                .hint_text(example)
                                .margin(egui::Margin::symmetric(10, 8))
                                .desired_width(f32::INFINITY),
                        );
                        if d.first {
                            r.request_focus();
                        }
                        if r.changed() {
                            d.problem = None;
                        }
                    }
                    if d.kind != DialogKind::NewProject {
                        ui.strong(match d.kind {
                            DialogKind::NewSpace => "保存空间的位置（可选）",
                            DialogKind::OpenSpace => "空间文件夹",
                            DialogKind::Register => "项目文件夹",
                            DialogKind::Migrate => "旧工作区目录",
                            DialogKind::NewProject => unreachable!(),
                        });
                        ui.horizontal(|ui| {
                            let placeholder = if d.kind == DialogKind::NewSpace {
                                "留空使用默认位置"
                            } else {
                                "选择文件夹或粘贴路径"
                            };
                            let reserve = if cfg!(any(target_os = "macos", target_os = "windows")) {
                                93.
                            } else {
                                20.
                            };
                            let r = ui.add(
                                TextEdit::singleline(&mut d.path)
                                    .hint_text(placeholder)
                                    .margin(egui::Margin::symmetric(10, 8))
                                    .desired_width((ui.available_width() - reserve).max(55.)),
                            );
                            if d.first && !d.kind.needs_name() {
                                r.request_focus();
                            }
                            if r.changed() {
                                d.problem = None;
                            }
                            #[cfg(any(target_os = "macos", target_os = "windows"))]
                            if ui.button("选择…").clicked() {
                                if let Some(path) = settings::pick_folder() {
                                    d.path = path.display().to_string();
                                    d.problem = None;
                                }
                            }
                        });
                    }
                    if d.kind == DialogKind::NewSpace {
                        if !d.name.trim().is_empty() {
                            match d.destination(self.space.root()) {
                                Ok(path) => { ui.collapsing("查看保存位置", |ui| {
                                    ui.add(egui::Label::new(path.display().to_string()).wrap());
                                }); }
                                Err(e) if d.problem.is_none() => { ui.colored_label(ui.visuals().error_fg_color, e); }
                                Err(_) => {}
                            }
                        }
                    } else if matches!(d.kind, DialogKind::NewProject | DialogKind::Migrate) {
                        if let Some(space) = &self.space_db.space {
                            ui.weak(format!("项目将保存在「{}」中。", space.name));
                        }
                    }
                    if let Some(e) = &d.problem {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                });
            if let Some(confirm) = theme::dialog_actions(ui, d.kind.title(), true, false) {
                submit = confirm;
                cancel = !confirm;
            }
        });
        d.first = false;
        if submit {
            match d.apply(self) {
                Ok(()) => return,
                Err(e) => d.problem = Some(e),
            }
        }
        if !cancel && !modal.should_close() {
            self.dialog = Some(d);
        }
    }
    fn commands(&self) -> Vec<(String, Action)> {
        let mut items: Vec<_> = crate::navigation::WORKSPACE_PAGES.iter()
            .map(|&p| (p.name().to_owned(), Action::Page(p)))
            .collect();
        for kind in [
            DialogKind::NewProject,
            DialogKind::Register,
            DialogKind::OpenSpace,
            DialogKind::NewSpace,
            DialogKind::Migrate,
        ] {
            items.push((kind.title().into(), Action::Dialog(kind)));
        }
        items.push(("打开长文本推理示例".into(), Action::Demo));
        items.push(("新建跨项目问题".into(), Action::NewQuestion));
        items.extend(
            self.titles
                .iter()
                .map(|(id, t)| (format!("项目  ·  {t}"), Action::Project(id.clone()))),
        );
        items.extend(self.space_db.questions.values().map(|q| {
            (
                format!("空间问题  ·  {}", q.title),
                Action::Question(q.id.clone()),
            )
        }));
        if let Some((_, db)) = &self.project {
            items.push((Page::Overview.name().into(), Action::Page(Page::Overview)));
            items.push((Page::Statistics.name().into(), Action::Page(Page::Statistics)));
            items.push((Page::Guide.name().into(), Action::Page(Page::Guide)));
            for group in crate::navigation::PROJECT_GROUPS {
                for &page in group.pages {
                    items.push((format!("{}  ·  {}", group.name, page.name()), Action::Page(page)));
                }
            }
            items.extend(db.method_maps.values().map(|m| {
                (
                    format!("方法流程  ·  {}", crate::views::tree_names::map_title(db, m)),
                    Action::Jump(crate::views::JumpTarget::MethodNode {
                        map_id: m.id.clone(),
                        node_id: m.nodes.first().map(|n| n.id.clone()).unwrap_or_default(),
                    }),
                )
            }));
            items.extend(db.baselines.values()
                .filter(|b| !crate::views::evaluation_tools::is_tool_model(db, &b.id))
                .map(|b| (
                    format!("版本树  ·  {}", crate::views::tree_names::baseline_title(db, &b.id)),
                    Action::Jump(crate::views::JumpTarget::ModelTree(b.id.clone())),
                )));
            items.extend(db.versions.values()
                .filter(|v| !crate::views::evaluation_tools::is_tool(db, &v.id))
                .filter_map(|v| Some((
                    format!("版本  ·  {}", crate::views::tree_names::version_title(db, &v.id)),
                    Action::Jump(crate::views::project_tree::architecture(db, &v.id)?),
                ))));
            items.extend(db.phenomena.values().map(|p| {
                (
                    format!("现象  ·  {}  {}", p.title, p.id),
                    Action::Jump(crate::views::JumpTarget::Phenomenon(p.id.clone())),
                )
            }));
            items.extend(db.experiments.values().map(|e| {
                (
                    format!("实验  ·  E{} {}  {}", e.seq, e.title, e.id),
                    Action::Jump(crate::views::JumpTarget::Experiment(e.id.clone())),
                )
            }));
            items.extend(db.claims.values().map(|c| {
                (
                    format!("结论  ·  C{} {}  {}", c.seq, c.statement, c.id),
                    Action::Jump(crate::views::JumpTarget::Claim(c.id.clone())),
                )
            }));
            items.push(("新建差距观察".into(), Action::NewGap));
            items.push((
                "新建领域模型卡片".into(),
                Action::NewCard(ModelKind::Domain),
            ));
            items.push(("新建理想模型卡片".into(), Action::NewCard(ModelKind::Ideal)));
            items.extend(
                db.cards
                    .values()
                    .filter(|c| c.parent_id.is_some())
                    .map(|c| {
                        (
                            format!(
                                "{}卡片  ·  {}  {}",
                                if db
                                    .model_of_kind(ModelKind::Ideal)
                                    .is_some_and(|m| m.id == c.model_id)
                                {
                                    "理想"
                                } else {
                                    "领域"
                                },
                                c.title,
                                c.id
                            ),
                            Action::Card(c.id.clone()),
                        )
                    }),
            );
            items.extend(db.gap_doc.body.iter().enumerate().map(|(index, block)| {
                let text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
                (
                    format!("差距正文 · 第 {} 段  {}", index + 1, text),
                    Action::Paragraph(block.id.clone()),
                )
            }));
            items.extend(db.gaps.values().map(|g| {
                (
                    format!("差距  ·  {}  {}", g.title, g.id),
                    Action::Gap(g.id.clone()),
                )
            }));
        }
        items
    }
    pub fn show_palette(&mut self, ctx: &Context) {
        let Some(mut query) = self.palette.take() else {
            return;
        };
        let all = self.commands();
        let mut action = None;
        let modal = theme::modal(ctx, egui::Id::unique("command-palette")).show(ctx, |ui| {
            theme::dialog_body(ui, 548.);
            let colors = theme::Palette::from_ui(ui);
            theme::dialog_heading(ui, "搜索页面或记录", "");
            let input = ui.add(
                TextEdit::singleline(&mut query)
                    .hint_text("输入项目、卡片、正文或命令的关键词")
                    .margin(egui::Margin::symmetric(12, 10))
                    .desired_width(f32::INFINITY),
            );
            if self.focus_search {
                input.request_focus();
                self.focus_search = false;
            }
            if input.changed() {
                self.cursor = 0;
            }
            let tokens: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
            let filtered: Vec<_> = all
                .iter()
                .filter(|(name, _)| tokens.iter().all(|q| name.to_lowercase().contains(q)))
                .collect();
            if filtered.is_empty() {
                ui.add_space(8.);
                ui.label(
                    theme::text("没有匹配项，请换个关键词。", theme::BODY).color(colors.muted),
                );
                ui.add_space(8.);
                return;
            }
            self.cursor = self.cursor.min(filtered.len() - 1);
            let down = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
            let up = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp));
            if down {
                self.cursor = (self.cursor + 1) % filtered.len();
            }
            if up {
                self.cursor = (self.cursor + filtered.len() - 1) % filtered.len();
            }
            egui::ScrollArea::vertical()
                .max_height(theme::dialog_height(ctx, 210.).min(358.))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    for (i, (text, cmd)) in filtered.iter().copied().enumerate() {
                        let r = ui
                            .add(
                                egui::Button::selectable(
                                    i == self.cursor,
                                    RichText::new(text).color(if i == self.cursor {
                                        colors.flow
                                    } else {
                                        colors.ink
                                    }),
                                )
                                .min_size(egui::vec2(ui.available_width(), 33.))
                                .truncate(),
                            )
                            .on_hover_text(text);
                        if (input.changed() || up || down || input.gained_focus())
                            && i == self.cursor
                        {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            action = Some(cmd.clone());
                        }
                    }
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!("{} 项", filtered.len()));
                ui.add_space(6.);
                ui.weak("↑ ↓ 选择     回车打开     Esc 关闭");
            });
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                action = Some(filtered[self.cursor].1.clone());
            }
        });
        if let Some(cmd) = action {
            self.dispatch(cmd);
        } else if !modal.should_close() {
            self.palette = Some(query);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn app_at(space: &Path) -> App {
        App::new(
            &Context::default(),
            crate::Options {
                space: Some(space.to_owned()),
                appearance: Some(settings::Appearance::Light),
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn space45_space_preview_and_project_creation_use_the_same_destination() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut app = app_at(&root.join("初始空间"));
        let mut space = Dialog::new(DialogKind::NewSpace);
        space.name = "视觉研究".into();
        assert_eq!(
            space.destination(app.space.root()).unwrap(),
            settings::data_dir().join("Spaces/视觉研究")
        );
        space.path = root.display().to_string();
        let path = root.join("视觉研究");
        assert_eq!(space.destination(app.space.root()).unwrap(), path);
        fs::create_dir(&path).unwrap();
        space.path = path.display().to_string();
        space.apply(&mut app).unwrap();
        assert!(path.join("space.json").is_file());
        assert!(!path.join("视觉研究").exists());

        let mut project = Dialog::new(DialogKind::NewProject);
        for name in ["", ".", "..", "../外部", "嵌套/项目", "末尾/", r"..\其他"] {
            project.name = name.into();
            assert!(project.destination(&path).is_err(), "{name}");
        }
        project.name = "雨天检测".into();
        project.path = root.display().to_string();
        assert!(project.apply(&mut app).is_err());
        project.path.clear();
        let dest = path.join("projects/雨天检测");
        assert_eq!(project.destination(&path).unwrap(), dest);
        project.apply(&mut app).unwrap();
        let before = fs::read(dest.join("project.json")).unwrap();
        assert!(project.apply(&mut app).is_err());
        assert_eq!(fs::read(dest.join("project.json")).unwrap(), before);
        project.name = "预留目录".into();
        let occupied = path.join("projects/预留目录");
        fs::create_dir(&occupied).unwrap();
        assert!(project.apply(&mut app).is_err());
        assert!(fs::read_dir(occupied).unwrap().next().is_none());
    }

    #[test]
    fn space45_register_keeps_external_location_and_migration_stays_in_current_space() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let current = root.join("自选空间");
        let mut app = app_at(&current);
        let external = root.join("外部项目");
        Store::init_project(&external, "外部项目").unwrap();
        let mut register = Dialog::new(DialogKind::Register);
        register.path = external.display().to_string();
        register.apply(&mut app).unwrap();
        assert_eq!(app.project.as_ref().unwrap().0.root(), external.canonicalize().unwrap());
        assert!(!current.join("projects/外部项目").exists());

        let legacy = root.join("旧工作区");
        fs::create_dir(&legacy).unwrap();
        let raw = r#"{"cards":{"p":{"kind":"project","title":"原项目"},"x":{"kind":"component","parentId":"p","title":"编码"}}}"#;
        fs::write(legacy.join("workspace.json"), raw).unwrap();
        let mut migrate = Dialog::new(DialogKind::Migrate);
        migrate.path = legacy.display().to_string();
        migrate.apply(&mut app).unwrap();
        assert_eq!(app.space.root(), current);
        let dest = app.project.as_ref().unwrap().0.root().to_owned();
        assert!(dest.starts_with(current.canonicalize().unwrap().join("projects")));
        migrate.apply(&mut app).unwrap();
        assert_eq!(app.project.as_ref().unwrap().0.root(), dest);
        assert_eq!(fs::read_to_string(legacy.join("workspace.json")).unwrap(), raw);
    }

    #[cfg(unix)]
    #[test]
    fn space45_project_rejects_folder_and_dangling_symlinks() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let space = dir.path().join("空间");
        let mut app = app_at(&space);
        let mut project = Dialog::new(DialogKind::NewProject);
        project.name = "检索".into();
        let outside = dir.path().join("外部");
        fs::create_dir(&outside).unwrap();
        let projects = space.join("projects");
        symlink(&outside, &projects).unwrap();
        assert!(project.apply(&mut app).is_err());
        assert!(fs::read_dir(&outside).unwrap().next().is_none());
        fs::remove_file(&projects).unwrap();
        fs::create_dir(&projects).unwrap();
        symlink(outside.join("尚不存在"), projects.join("检索")).unwrap();
        assert!(project.apply(&mut app).is_err());
        assert!(projects.join("检索").is_symlink());
    }

    #[test]
    fn tilde_expansion_and_windows_folder_name_validation() {
        let mut open = Dialog::new(DialogKind::OpenSpace);
        open.path = "~/EvidWeaveDemo".into();
        let expanded = open.selected_path().unwrap();
        assert!(expanded.is_absolute());
        assert!(expanded.ends_with("EvidWeaveDemo"));

        let mut open_win = Dialog::new(DialogKind::OpenSpace);
        open_win.path = r"~\EvidWeaveDemo".into();
        let expanded_win = open_win.selected_path().unwrap();
        assert!(expanded_win.is_absolute());
        assert!(expanded_win.ends_with("EvidWeaveDemo"));

        #[cfg(windows)]
        {
            let mut bad = Dialog::new(DialogKind::NewProject);
            for invalid in ["a:b", "a?b", "a*b", "bad.", "CON", "nul.txt"] {
                bad.name = invalid.into();
                assert!(bad.destination(Path::new(r"C:\space")).is_err(), "{invalid}");
            }
        }
    }
}
