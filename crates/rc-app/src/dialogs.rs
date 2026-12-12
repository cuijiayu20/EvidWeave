use crate::{
    settings, theme,
    shell::{Action, App, Page},
};
use egui::{Context, Key, RichText, TextEdit};
use rc_core::{workspace, ModelKind, Store};
use std::path::{Component, Path, PathBuf};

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
            Self::NewSpace => "把相关项目放在同一空间，共享领域知识和文献。",
            Self::OpenSpace => "选择包含 space.json 的空间文件夹。",
            Self::NewProject => "在当前空间里记录研究问题、观察和实验，随时可以补充关联。",
            Self::Register => "选择包含 project.json 的项目文件夹。项目会保留在原位置。",
            Self::Migrate => "选择旧工作区所在的文件夹，将项目导入默认空间。",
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
    fn apply(&self, app: &mut App) -> Result<(), String> {
        let name = self.name.trim();
        let path = self.path.trim();
        if self.kind.needs_name() && name.is_empty() {
            return Err("请填写名称".into());
        }
        let dest = if path.is_empty() {
            if !self.kind.needs_name() {
                return Err("请选择目录或填写绝对路径".into());
            }
            let mut c = Path::new(name).components();
            if !matches!(c.next(), Some(Component::Normal(_))) || c.next().is_some() {
                return Err("名称包含路径，请另行选择保存目录".into());
            }
            if self.kind == DialogKind::NewSpace {
                settings::data_dir().join("Spaces").join(name)
            } else {
                app.space.root().join("projects").join(name)
            }
        } else {
            let p = if let Some(rest) = path.strip_prefix("~/") {
                PathBuf::from(std::env::var_os("HOME").ok_or("找不到用户目录")?).join(rest)
            } else {
                PathBuf::from(path)
            };
            if !p.is_absolute() {
                return Err("请填写绝对路径".into());
            }
            p
        };
        match self.kind {
            DialogKind::OpenSpace => app.activate_space(Store::new(dest)),
            DialogKind::NewSpace => app.new_space(&dest, name),
            DialogKind::NewProject => {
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
                let default = settings::data_dir().join("Spaces/默认空间");
                let s = if default.join("space.json").is_file() {
                    Store::new(&default)
                } else {
                    Store::init_space(&default, "默认空间")
                        .map_err(|e| e.to_string())?
                        .0
                };
                let r = workspace::migrate_workspace(&s, &dest).map_err(|e| e.to_string())?;
                app.activate_space(s)?;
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
                    }
                    ui.strong(match d.kind {
                        DialogKind::NewSpace | DialogKind::NewProject => "保存位置（选填）",
                        DialogKind::OpenSpace => "空间文件夹",
                        DialogKind::Register => "项目文件夹",
                        DialogKind::Migrate => "旧工作区目录",
                    });
                    ui.horizontal(|ui| {
                        let placeholder = if d.kind.needs_name() {
                            "留空使用默认位置"
                        } else {
                            "选择文件夹或粘贴路径"
                        };
                        let reserve = if cfg!(target_os = "macos") { 93. } else { 20. };
                        let r = ui.add(
                            TextEdit::singleline(&mut d.path)
                                .hint_text(placeholder)
                                .margin(egui::Margin::symmetric(10, 8))
                                .desired_width((ui.available_width() - reserve).max(55.)),
                        );
                        if d.first && !d.kind.needs_name() {
                            r.request_focus();
                        }
                        #[cfg(target_os = "macos")]
                        if ui.button("选择…").clicked() {
                            if let Some(path) = settings::pick_folder() {
                                d.path = path.display().to_string();
                                d.problem = None;
                            }
                        }
                    });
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
            items.push((Page::Guide.name().into(), Action::Page(Page::Guide)));
            for group in crate::navigation::PROJECT_GROUPS {
                for &page in group.pages {
                    items.push((format!("{}  ·  {}", group.name, page.name()), Action::Page(page)));
                }
            }
            items.extend(db.method_maps.values().map(|m| {
                (
                    format!("方法与流程  ·  {}  {}", m.title, m.id),
                    Action::Jump(crate::views::JumpTarget::MethodNode {
                        map_id: m.id.clone(),
                        node_id: m.nodes.first().map(|n| n.id.clone()).unwrap_or_default(),
                    }),
                )
            }));
            items.extend(db.baselines.values().map(|b| {
                (
                    format!("基线实现  ·  {}  {}", b.name, b.id),
                    Action::Jump(crate::views::JumpTarget::BaselineComponent {
                        baseline_id: b.id.clone(),
                        version_id: b.root_version_id.clone().unwrap_or_default(),
                        lineage_id: None,
                    }),
                )
            }));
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
