#![cfg_attr(
    all(target_os = "windows", not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

mod navigation;
mod backup;
mod board;
mod canvas;
mod compare;
mod clipboard;
mod cli_panel;
#[cfg(any(windows,target_os="macos"))]
mod cli_setup;
mod dialogs;
mod history;
#[cfg(target_os = "macos")]
mod macos_menu;
#[cfg(target_os = "macos")]
mod macos_sidebar;
mod math;
mod settings;
mod shell;
mod splash;
mod theme;
mod views;

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
enum StartPage {
    Work(shell::Page),
    Splash,
    Onboarding,
}

#[derive(Default)]
struct Options {
    space: Option<PathBuf>,
    demo: bool,
    focus: Option<String>,
    comparisons: Vec<String>,
    compare_experiments: Vec<String>,
    cli_open: bool,
    page: Option<StartPage>,
    tab: usize,
    appearance: Option<settings::Appearance>,
    screenshot: Option<PathBuf>,
}
fn options() -> Result<Options, String> {
    parse_options(std::env::args_os().skip(1))
}

fn parse_options(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<Options, String> {
    let mut result = Options::default();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--space") => {
                result.space = Some(args.next().ok_or("--space 需要空间目录")?.into())
            }
            Some("--screenshot") => {
                result.screenshot =
                    Some(args.next().ok_or("--screenshot 需要 PNG 文件路径")?.into())
            }
            Some("--compare-experiment") => {
                result.compare_experiments.push(args.next().and_then(|s|s.into_string().ok()).ok_or("请提供实验 ID")?);
                result.page.get_or_insert(StartPage::Work(shell::Page::Overview));
            }
            Some("--focus" | "--comparison") => {
                let id = args.next().and_then(|s| s.into_string().ok()).ok_or("请提供记录 ID")?;
                if arg == "--focus" { result.focus = Some(id); } else { result.comparisons.push(id); }
                result.page.get_or_insert(StartPage::Work(shell::Page::Overview));
            }
            Some("--page") => {
                result.page = Some(match args.next().as_deref().and_then(|s| s.to_str()) {
                    Some("today") => StartPage::Work(shell::Page::Today),
                    Some("board") => StartPage::Work(shell::Page::Board),
                    Some("version_path") => {result.tab=1; StartPage::Work(shell::Page::Statistics)}
                    Some("statistics") => StartPage::Work(shell::Page::Statistics),
                    Some("overview") => StartPage::Work(shell::Page::Overview),
                    Some(p @ ("workbench" | "matrix" | "conditions" | "decisions" | "traces")) => {
                        result.tab=match p { "matrix"=>11, "conditions"=>12, "decisions"=>13, "traces"=>14, _=>10 };
                        StartPage::Work(shell::Page::Overview)
                    }
                    Some("experiments_list") => {result.tab=15; StartPage::Work(shell::Page::Overview)}
                    Some("notebook") => {result.tab=5; StartPage::Work(shell::Page::Overview)}
                    Some("subcards") => {result.tab=9; StartPage::Work(shell::Page::Overview)}
                    Some("experiment_canvas") => {result.tab=6; StartPage::Work(shell::Page::Overview)}
                    Some("comparison_canvas") => {result.tab=7; StartPage::Work(shell::Page::Overview)}
                    Some("mixed_canvas") => {result.tab=8; StartPage::Work(shell::Page::Overview)}
                    Some("progress") => {result.tab=4; StartPage::Work(shell::Page::Overview)}
                    Some("experiment_tree") => {result.tab=2; StartPage::Work(shell::Page::Overview)}
                    Some("components") => {result.tab=3; StartPage::Work(shell::Page::Overview)}
                    Some("version_tree") => {result.tab=1; StartPage::Work(shell::Page::Overview)}
                    Some("organize_maps") => {result.tab=1; StartPage::Work(shell::Page::MethodMaps)}
                    Some("guide") => StartPage::Work(shell::Page::Guide),
                    Some("cli-settings") => {result.tab=1; StartPage::Work(shell::Page::Settings)}
                    Some("manual") => {result.tab=2;StartPage::Work(shell::Page::Board)}
                    Some("settings") => StartPage::Work(shell::Page::Settings),
                    Some("backup") => StartPage::Work(shell::Page::Backup),
                    Some("space_domain") => StartPage::Work(shell::Page::SpaceDomain),
                    Some("inbox") => StartPage::Work(shell::Page::Inbox),
                    Some("compare") => StartPage::Work(shell::Page::Compare),
                    Some("domain") => StartPage::Work(shell::Page::Domain),
                    Some("ideal") => StartPage::Work(shell::Page::Ideal),
                    Some("metro" | "reasoning") => StartPage::Work(shell::Page::Metro),
                    Some("methods") => {result.tab=1; StartPage::Work(shell::Page::Metro)}
                    Some("method_maps") => StartPage::Work(shell::Page::MethodMaps),
                    Some("baselines") => StartPage::Work(shell::Page::Baselines),
                    Some("phenomena") => StartPage::Work(shell::Page::Phenomena),
                    Some("observations") => {result.tab=1; StartPage::Work(shell::Page::Phenomena)}
                    Some("error_images") => {result.tab=3; StartPage::Work(shell::Page::Phenomena)}
                    Some("retests") => {result.tab=2; StartPage::Work(shell::Page::Phenomena)}
                    Some("predictions") => {result.tab=1; StartPage::Work(shell::Page::Research)}
                    Some("solutions") => {result.tab=2; StartPage::Work(shell::Page::Research)}
                    Some("comparisons") => {result.tab=1; StartPage::Work(shell::Page::Experiments)}
                    Some("run_context") => {result.tab=2; StartPage::Work(shell::Page::Experiments)}
                    Some("evolution") => {result.tab=1; StartPage::Work(shell::Page::Claims)}
                    Some("research") => StartPage::Work(shell::Page::Research),
                    Some("experiments") => StartPage::Work(shell::Page::Experiments),
                    Some("claims") => StartPage::Work(shell::Page::Claims),
                    Some("runs_compare") => StartPage::Work(shell::Page::RunsCompare),
                    Some("cli") => {result.cli_open = true; StartPage::Work(shell::Page::Submissions)}
                    Some("submissions") => StartPage::Work(shell::Page::Submissions),
                    Some("outputs") => StartPage::Work(shell::Page::Outputs),
                    Some("onboarding") => StartPage::Onboarding,
                    Some("splash") => StartPage::Splash,
                    _ => {
                        return Err(
                            "--page 需要 overview|workbench|matrix|conditions|decisions|traces|notebook|subcards|experiment_canvas|comparison_canvas|mixed_canvas|version_tree|experiment_tree|components|organize_maps|statistics|version_path|guide|onboarding|settings|backup|today|board|space_domain|inbox|compare|domain|ideal|reasoning|metro|methods|method_maps|baselines|phenomena|observations|error_images|retests|research|predictions|solutions|experiments|comparisons|run_context|claims|evolution|runs_compare|cli|submissions|outputs|splash"
                                .into(),
                        )
                    }
                });
            }
            Some("--appearance") => {
                result.appearance = Some(match args.next().as_deref().and_then(|s| s.to_str()) {
                    Some("light") => settings::Appearance::Light,
                    Some("dark") => settings::Appearance::Dark,
                    _ => return Err("--appearance 需要 light 或 dark".into()),
                });
            }
            Some("--demo") => result.demo = true,
            Some("-h" | "--help") => {
                println!("rc-app [--space <目录>] [--demo] [--page overview|workbench|matrix|conditions|decisions|traces|statistics|guide|onboarding|settings|backup|cli|board|compare|domain|ideal|…] [--focus <版本、实验、运行、评测或方法流程 ID>] [--comparison <比较 ID>] [--compare-experiment <实验 ID>] [--appearance light|dark] [--screenshot <PNG>]");
                std::process::exit(0);
            }
            Some(a) if a.starts_with("-psn_") => {}
            _ => return Err(format!("未知参数 {}", arg.to_string_lossy())),
        }
    }
    Ok(result)
}
#[cfg(target_os = "windows")]
fn attach_parent_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "windows")]
    if std::env::args_os().skip(1).any(|a| a == "-h" || a == "--help") {
        attach_parent_console();
    }
    #[cfg(windows)]
    if let [arg, dir] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        if arg == "--move-installed-cli" {
            cli_setup::move_installed_cli(dir.into())?;
            return Ok(());
        }
    }
    #[cfg(windows)]
    if std::env::args_os().len() == 2 {
        if let Some(arg) = std::env::args_os().nth(1).and_then(|s| s.into_string().ok()) {
            if matches!(arg.as_str(), "--remove-installed-cli" | "--refresh-installed-cli" | "--adopt-installed-cli") {
                cli_setup::maintenance(&arg)?;
                return Ok(());
            }
        }
    }
    let opts = match options() {
        Ok(opts) => opts,
        Err(err) => {
            #[cfg(target_os = "windows")]
            attach_parent_console();
            return Err(err.into());
        }
    };
    #[cfg(target_os = "macos")]
    if opts.page.is_none() && opts.screenshot.is_none() && !opts.demo {
        cli_setup::refresh_on_upgrade();
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon.png"))?;
    let viewport = egui::ViewportBuilder::default()
        .with_icon(icon)
        .with_title("研脉")
        .with_inner_size([1360.0, 850.0])
        .with_min_inner_size([920.0, 610.0]);
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_transparent(true);
    let native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "EvidWeave",
        native,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(shell::App::new(&cc.egui_ctx, opts)?))
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn dock_artwork_is_the_png_embedded_in_the_application_bundle_icon() {
        let png = include_bytes!("../assets/app-icon.png");
        let icns = include_bytes!("../assets/ResearchCanvas.icns");
        assert!(icns.windows(png.len()).any(|chunk| chunk == png));
        let icon = eframe::icon_data::from_png_bytes(png).unwrap();
        assert_eq!((icon.width, icon.height), (1024, 1024));
        let ico = include_bytes!("../assets/EvidWeave.ico");
        assert!(ico.len() > 22 && &ico[..4] == b"\0\0\x01\0");
        let count = u16::from_le_bytes([ico[4], ico[5]]);
        assert!(count >= 4, "Windows ICO 应包含多分辨率图标，当前仅 {count}");
    }

    #[test]
    fn selects_requested_page_and_appearance() {
        let args = ["--page", "splash", "--appearance", "dark", "--demo"];
        let opts = parse_options(args.into_iter().map(Into::into)).unwrap();
        assert_eq!(opts.page, Some(StartPage::Splash));
        assert!(opts.appearance == Some(settings::Appearance::Dark) && opts.demo);
        for args in [["--page", "unknown"], ["--appearance", "unknown"]] {
            assert!(parse_options(args.into_iter().map(Into::into)).is_err());
        }
    }
}
