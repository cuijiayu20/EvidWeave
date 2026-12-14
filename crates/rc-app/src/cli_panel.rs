//! A small project hand-off. Nothing is executed or sent by opening this dialog.
use crate::{
    clipboard::Clipboard,
    theme::{self, Palette},
};
use egui::{Align, Button, Context, Frame, Label, Layout, RichText, ScrollArea};
use std::path::Path;

fn shell_quote(value: &str) -> String {
    if cfg!(windows) {
        // PowerShell single-quoted literals preserve `$`, spaces, and backslashes verbatim.
        format!("'{}'", value.replace('\'', "''"))
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

pub(crate) fn inspect_command(path: &str, src: &str) -> String {
    let mut cmd = format!("rc-cli inspect {}", shell_quote(path));
    if path != src {
        cmd.push_str(&format!(" --source-root {}", shell_quote(src)));
    }
    format!("{cmd} --json")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CopyTask {
    ReadOnlyCheck,
    OrganizeProposal,
    ExternalCardDef,
}

impl CopyTask {
    pub(crate) const ALL: [Self; 3] = [
        Self::ReadOnlyCheck,
        Self::OrganizeProposal,
        Self::ExternalCardDef,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ReadOnlyCheck => "只读核对（代码/参数/证据）",
            Self::OrganizeProposal => "整理并生成变更计划",
            Self::ExternalCardDef => "生成外部功能卡定义草案",
        }
    }
    fn prompt_line(self) -> &'static str {
        match self {
            Self::ReadOnlyCheck => {
                "请用 $evidweave-cli 只读核对所选记录相对父版本的代码、参数与评测，列出证据来源，缺失项标「未提供」。"
            }
            Self::OrganizeProposal => {
                "请用 $evidweave-cli 读取所选记录及关联证据，先生成 plan.json 预览差异，经我确认后再应用。"
            }
            Self::ExternalCardDef => {
                "请基于所选记录，按研脉外部功能卡约定起草可复用的定义（inputs/parameters/views/implementation_ref）与外部计算脚本方案，先只给草案不落盘。"
            }
        }
    }
}

pub(crate) struct ItemContext<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub id: &'a str,
    pub version_scope: Option<&'a str>,
}

pub(crate) fn codex_context_prompt(
    root: &Path,
    src: &Path,
    items: &[ItemContext<'_>],
    task: CopyTask,
) -> String {
    let root_str = root.to_string_lossy();
    let src_str = src.to_string_lossy();
    let mut out = format!("$evidweave-cli\n项目目录: {}", shell_quote(&root_str));
    if root_str != src_str {
        out.push_str(&format!("\n源码目录: {}", shell_quote(&src_str)));
    }
    if !items.is_empty() {
        out.push_str("\n所选记录:");
        for item in items {
            let clean_title = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
            out.push_str(&format!("\n- [{}] 「{}」 (id: {})", item.kind, clean_title, item.id));
            if let Some(ver) = item.version_scope.filter(|v| !v.trim().is_empty()) {
                out.push_str(&format!(" · 版本范围: {ver}"));
            }
        }
    }
    out.push('\n');
    out.push_str(task.prompt_line());
    out
}

pub(crate) fn sync_runs_command(remote_source: &str, project_root: &Path) -> String {
    let dest = project_root.join("runs");
    let dest_str = dest.to_string_lossy();
    let src = remote_source.trim();
    if cfg!(windows) {
        format!(
            "# 将远端完整运行目录同步到当前项目 runs/，完成后在研脉点击「导入运行」自动去重识别\nscp -r {} {}",
            shell_quote(src),
            shell_quote(&dest_str)
        )
    } else {
        format!(
            "# 将远端完整运行目录同步到当前项目 runs/，完成后在研脉点击「导入运行」自动去重识别\nrsync -avz --partial --include='*/' --include='rc_run.json' --include='curves.jsonl' --include='*.png' --include='*.json' {} {}",
            shell_quote(src),
            shell_quote(&dest_str)
        )
    }
}

pub(crate) fn codex_project_prompt(root: &Path, src: &Path) -> String {
    let root_str = root.to_string_lossy();
    let src_str = src.to_string_lossy();
    let mut out = format!("$evidweave-cli\n项目目录: {}", shell_quote(&root_str));
    if root_str != src_str {
        out.push_str(&format!("\n源码目录: {}", shell_quote(&src_str)));
    }
    out.push_str(&format!(
        "\n请先运行 {} 查看项目结构，再按我的说明读取并整理研究记录。",
        inspect_command(&root_str, &src_str)
    ));
    out
}

pub fn show(ctx: &Context, root: &Path, src: &Path, clipboard: &mut Clipboard) -> bool {
    let mut close = false;
    let modal = theme::modal(ctx, egui::Id::unique("project-commands")).show(ctx, |ui| {
        theme::dialog_body(ui, 474.);
        let p = Palette::from_ui(ui);
        theme::dialog_heading(ui, "项目命令", "把当前项目交给助手，或在终端中查看项目概览。");
        ScrollArea::vertical().max_height(theme::dialog_height(ctx, 192.)).show(ui, |ui|{
            ui.strong("项目目录");
            let path = root.to_string_lossy();
            Frame::new().fill(p.bg).corner_radius(9).inner_margin(12).show(ui, |ui| {
                ui.set_width((ui.available_width()-1.).max(100.));
                ui.add(Label::new(path.as_ref()).wrap().selectable(true));
                if src != root {
                    ui.weak(format!("源码根目录 · {}",src.display()));
                }
                ui.horizontal_wrapped(|ui|{
                    if ui.button("复制项目指令").clicked(){
                        clipboard.copy(ctx, codex_project_prompt(root, src), "项目指令");
                    }
                    if ui.button("复制路径").clicked(){
                        clipboard.copy(ctx, path.to_string(), "项目路径");
                    }
                    if ui.button("复制查询命令").on_hover_text(inspect_command(&path, &src.to_string_lossy())).clicked(){
                        clipboard.copy(ctx, inspect_command(&path, &src.to_string_lossy()), "查询命令");
                    }
                });
            });
            ui.add_space(5.);
            ui.strong("在 Codex 中使用");
            ui.horizontal_wrapped(|ui|{
                ui.label(RichText::new("$evidweave-cli").color(p.flow).strong());
                if ui.small_button("复制技能名").clicked(){
                    clipboard.copy(ctx, "$evidweave-cli".into(), "技能名");
                }
            });
            ui.label("在对话里输入技能名和项目路径，再说明想查的证据或要记录的内容。只想看建议时，可以要求先生成待审提议。");
            ui.weak("命令行帮助可在终端运行 rc-cli guide。");
            clipboard.show_feedback(ui);
        });
        ui.add_space(2.);
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = ui.add(Button::new(RichText::new("完成").strong().color(p.flow)).fill(p.flow_bg)).clicked();
        });
    });
    !close && !modal.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_command_treats_the_path_as_one_literal_argument() {
        assert_eq!(
            inspect_command("/项目", "/源码 目录"),
            "rc-cli inspect '/项目' --source-root '/源码 目录' --json"
        );
        let path = "/项目/Lee's study $1";
        #[cfg(windows)]
        assert_eq!(
            inspect_command(path, path),
            "rc-cli inspect '/项目/Lee''s study $1' --json"
        );
        #[cfg(not(windows))]
        assert_eq!(
            inspect_command(path, path),
            "rc-cli inspect '/项目/Lee'\\''s study $1' --json"
        );
    }

    #[test]
    fn codex_project_prompt_includes_skill_and_paths() {
        let prompt = codex_project_prompt(Path::new("/项目/研究A"), Path::new("/项目/源码"));
        assert!(prompt.contains("$evidweave-cli"));
        assert!(prompt.contains("/项目/研究A"));
        assert!(prompt.contains("/项目/源码"));
        assert!(prompt.contains("rc-cli inspect"));
    }

    #[test]
    fn project_commands_fit_both_themes_and_close_on_escape() {
        for (theme, width) in [(egui::Theme::Dark, 388.), (egui::Theme::Light, 920.)] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            let mut clipboard = Clipboard::default();
            let mut open = true;
            for escape in [false, false, true] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 505.),
                    )),
                    ..Default::default()
                };
                if escape {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(input, |_ui| {
                    if open {
                        open = show(
                            &ctx,
                            Path::new("/示例/研究项目"),
                            Path::new("/模块"),
                            &mut clipboard,
                        );
                    }
                });
                output.textures_delta.clear();
                assert_eq!(open, !escape);
            }
        }
    }
}
