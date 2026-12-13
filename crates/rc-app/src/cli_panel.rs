//! A small project hand-off. Nothing is executed or sent by opening this dialog.
use crate::{
    clipboard::Clipboard,
    theme::{self, Palette},
};
use egui::{Align, Button, Context, Frame, Label, Layout, RichText, ScrollArea};
use std::path::Path;

pub(crate) fn inspect_command(path: &str, src: &str) -> String {
    let quoted = |value: &str| {
        if cfg!(windows) {
            // PowerShell single-quoted literals preserve `$`, spaces, and backslashes verbatim.
            format!("'{}'", value.replace('\'', "''"))
        } else {
            format!("'{}'", value.replace('\'', "'\\''"))
        }
    };
    let mut cmd = format!("rc-cli inspect {}", quoted(path));
    if path != src {
        cmd.push_str(&format!(" --source-root {}", quoted(src)));
    }
    format!("{cmd} --json")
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
