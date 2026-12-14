//! Per-user, offline CLI installation. Keep the bundled source separate from
//! the executable exposed on PATH. No project or model data is involved.
#[cfg(any(target_os = "macos", test))]
mod profiles;
#[cfg(windows)]
mod windows;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, String>;

trait SearchPath {
    fn contains(&self, dir: &str) -> Result<bool>;
    fn change(&self, dir: &str, on: bool) -> Result<()>;
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Receipt {
    version: String,
    hash: String,
    added_path: bool,
}
struct Install<P> {
    source: PathBuf,
    bin: PathBuf,
    path: P,
}
#[derive(Clone, Copy, PartialEq)]
enum State {
    Off,
    On,
    Repair,
    Manual,
}
const COMMAND: &str = if cfg!(windows) {
    "rc-cli.exe"
} else {
    "rc-cli"
};

#[cfg_attr(test, allow(dead_code))]
pub(crate) fn is_enabled() -> bool {
    user_install()
        .and_then(|install| install.state())
        .is_ok_and(|state| matches!(state, State::On | State::Manual))
}

fn user_install() -> Result<Install<impl SearchPath>> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = exe.parent().ok_or("找不到研脉的安装目录。")?;
    #[cfg(windows)]
    {
        let offline = root.join("resources/rc-cli.bin");
        let (source, bin) = if offline.is_file() {
            (offline, root.to_path_buf())
        } else {
            (
                root.join(COMMAND),
                crate::settings::data_dir().join("cli/bin"),
            )
        };
        Ok(Install {
            source,
            bin,
            path: windows::UserPath,
        })
    }
    #[cfg(not(windows))]
    {
        let home = crate::settings::user_home_dir().ok_or("无法获取用户主目录。")?;
        let profiles = if std::env::var_os("SHELL").is_some_and(|s| Path::new(&s).ends_with("bash"))
        {
            let login = [".bash_profile", ".bash_login", ".profile"]
                .into_iter()
                .map(|f| home.join(f))
                .find(|p| p.exists())
                .unwrap_or_else(|| home.join(".bash_profile"));
            vec![login, home.join(".bashrc")]
        } else {
            let config = std::env::var_os("ZDOTDIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.clone());
            vec![config.join(".zprofile"), config.join(".zshrc")]
        };
        Ok(Install {
            source: root.join(COMMAND),
            bin: home.join("Library/Application Support/EvidWeave/cli/bin"),
            path: profiles::Profiles(profiles),
        })
    }
}

fn regular(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Ok(_) => Err(format!("{} 不是普通文件，未改动。", path.display())),
        Err(e) => Err(e.to_string()),
    }
}

fn atomic(path: &Path, bytes: &[u8], executable: bool) -> Result<()> {
    let write = || -> std::io::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        tmp.write_all(bytes)?;
        if executable {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                tmp.as_file()
                    .set_permissions(fs::Permissions::from_mode(0o755))?;
            }
        }
        tmp.persist(path)?;
        Ok(())
    };
    write().map_err(|e| {
        format!(
            "无法更新 {}，请关闭正在运行的 rc-cli 后重试。{e}",
            path.display()
        )
    })
}

impl<P: SearchPath> Install<P> {
    fn dest(&self) -> PathBuf {
        self.bin.join(COMMAND)
    }
    fn marker(&self) -> PathBuf {
        self.bin.join(".evidweave-cli.json")
    }
    fn dir(&self) -> Result<&str> {
        self.bin
            .to_str()
            .ok_or_else(|| "安装目录不是有效文本。".to_string())
    }

    fn receipt(&self) -> Result<Option<Receipt>> {
        if !regular(&self.marker())? {
            return Ok(None);
        }
        let data = fs::read(self.marker()).map_err(|e| e.to_string())?;
        serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| "安装记录已损坏，请先核对 CLI 目录。".into())
    }
    fn state(&self) -> Result<State> {
        let exists = regular(&self.dest())?;
        let Some(saved) = self.receipt()? else {
            return Ok(if exists { State::Manual } else { State::Off });
        };
        if exists
            && saved.version == env!("CARGO_PKG_VERSION")
            && self.path.contains(self.dir()?)?
        {
            Ok(State::On)
        } else {
            Ok(State::Repair)
        }
    }
    fn previous(&self, receipt: Option<&Receipt>) -> Result<Option<Vec<u8>>> {
        if !regular(&self.dest())? {
            return Ok(None);
        }
        let data = fs::read(self.dest()).map_err(|e| e.to_string())?;
        if let Some(r) = receipt {
            if blake3::hash(&data).to_hex().as_str() != r.hash {
                return Err("rc-cli 已被其他程序替换，为避免误删，请先移走该文件。".into());
            }
        }
        Ok(Some(data))
    }
    fn install(&self, adopt: bool) -> Result<()> {
        let dir = self.dir()?;
        let prior = self.receipt()?;
        let original = self.previous(prior.as_ref())?;
        if original.is_some() && prior.is_none() && !adopt {
            return Err("此处已有手动安装的 CLI，未覆盖。".into());
        }
        let on_path = self.path.contains(dir)?;
        let data =
            fs::read(&self.source).map_err(|e| format!("找不到配套的 CLI，请重新安装研脉。{e}"))?;
        let info = Receipt {
            version: env!("CARGO_PKG_VERSION").into(),
            hash: blake3::hash(&data).to_hex().to_string(),
            added_path: adopt || !on_path || prior.is_some_and(|r| r.added_path),
        };
        let bytes = serde_json::to_vec(&info).map_err(|e| e.to_string())?;
        fs::create_dir_all(&self.bin).map_err(|e| e.to_string())?;
        atomic(&self.dest(), &data, true)?;
        let result = (|| {
            if !on_path {
                self.path.change(dir, true)?;
            }
            if let Err(e) = atomic(&self.marker(), &bytes, false) {
                if !on_path {
                    let _ = self.path.change(dir, false);
                }
                return Err(e);
            }
            Ok(())
        })();
        if result.is_err() {
            match original {
                Some(old) => atomic(&self.dest(), &old, true)?,
                None => fs::remove_file(self.dest()).map_err(|e| e.to_string())?,
            }
        }
        result
    }
    fn uninstall(&self) -> Result<()> {
        let Some(info) = self.receipt()? else {
            return Ok(());
        };
        let data = self.previous(Some(&info))?;
        if data.is_some() {
            fs::remove_file(self.dest()).map_err(|e| format!("请先关闭正在运行的 rc-cli。{e}"))?;
        }
        if info.added_path {
            if let Err(e) = self.path.change(self.dir()?, false) {
                if let Some(bytes) = data {
                    atomic(&self.dest(), &bytes, true)?;
                }
                return Err(e);
            }
        }
        fs::remove_file(self.marker()).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir(&self.bin); // Only succeeds for an empty, dedicated bin directory.
        Ok(())
    }
    // The installer calls this only after unpacking the new app. Leave the old
    // managed CLI usable if the destination is occupied or PATH cannot be updated.
    #[cfg(any(windows, test))]
    fn move_from(&self, old: &Install<impl SearchPath>) -> Result<()> {
        if old.receipt()?.is_none() {
            return Ok(());
        }
        if self.state()? != State::Off {
            return Err("新目录已有 CLI，请选择其他目录。".into());
        }
        self.install(false)?;
        if let Err(err) = old.uninstall() {
            self.uninstall().map_err(|rollback| format!("{err}；回滚失败：{rollback}"))?;
            return Err(err);
        }
        Ok(())
    }
    fn refresh(&self) -> Result<()> {
        if self
            .receipt()?
            .is_some_and(|r| r.version != env!("CARGO_PKG_VERSION"))
        {
            self.install(false)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
pub(crate) fn move_installed_cli(old_dir: PathBuf) -> Result<()> {
    let new = user_install()?;
    let source = old_dir.join("resources/rc-cli.bin");
    if !new.source.ends_with("resources/rc-cli.bin") || !source.is_file() {
        return Err("仅安装版支持迁移命令行工具。".into());
    }
    new.move_from(&Install {
        source,
        bin: old_dir,
        path: windows::UserPath,
    })
}

#[cfg(windows)]
pub(crate) fn maintenance(arg: &str) -> Result<()> {
    let cli = user_install()?;
    if !cli.source.ends_with("resources/rc-cli.bin") {
        return Err("仅安装版支持此操作。".into());
    }
    match arg {
        "--remove-installed-cli" => cli.uninstall(),
        "--refresh-installed-cli" => cli.refresh(),
        // Only an explicit migration may take ownership of a manual installation.
        "--adopt-installed-cli" if cli.state()? == State::Manual => cli.install(true),
        _ => Err("没有可接管的手动安装。".into()),
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn refresh_on_upgrade() {
    // Never opt in at launch. If an update fails, settings offers Repair.
    let _ = user_install().and_then(|cli| cli.refresh());
}

#[derive(Default)]
pub(crate) struct Panel {
    cached: Option<Result<State>>,
    feedback: Option<Result<()>>,
    confirm: bool,
}
impl Panel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, clipboard: &mut crate::clipboard::Clipboard) {
        use crate::theme::{self, text, Palette};
        use egui::{vec2, Align, Layout};
        let p = Palette::from_ui(ui);
        let cli = match user_install() {
            Ok(c) => c,
            Err(msg) => {
                ui.colored_label(p.bad, msg);
                return;
            }
        };
        let state = match self.cached.get_or_insert_with(|| cli.state()) {
            Ok(s) => *s,
            Err(msg) => {
                ui.colored_label(p.bad, msg.as_str());
                if ui.link("重新检查").clicked() {
                    self.cached = None;
                }
                return;
            }
        };
        let on = state == State::On;
        let mut change = None;
        theme::card_frame(&p).inner_margin(15).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(text("命令行工具", 16.).strong());
                ui.monospace("rc-cli");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state == State::Repair {
                        if ui.button("修复").clicked() {
                            change = Some(true);
                        }
                        if ui.link("卸载").clicked() {
                            change = Some(false);
                        }
                    } else {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(44., 24.), egui::Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::Switch,
                                true,
                                on,
                                "启用命令行工具",
                            )
                        });
                        let value = ui.ctx().animate_bool_with_time(response.id, on, 0.14);
                        ui.painter().rect_filled(
                            rect,
                            12,
                            if on { p.flow } else { p.border_strong },
                        );
                        ui.painter().circle_filled(
                            rect.left_center() + vec2(12. + 20. * value, 0.),
                            9.,
                            egui::Color32::WHITE,
                        );
                        if response.has_focus() {
                            ui.painter().rect_stroke(
                                rect.expand(3.),
                                14,
                                egui::Stroke::new(1.5, p.flow),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if response
                            .on_hover_text(if on {
                                "卸载 CLI 并移除研脉添加的 PATH"
                            } else {
                                "安装 CLI 并添加到 PATH"
                            })
                            .clicked()
                        {
                            if state==State::Manual {self.confirm=true;} else {change = Some(!on);}
                        }
                    }
                    ui.label(
                        text(
                            match state {
                                State::On => "已开启",
                                State::Off => "已关闭",
                                State::Manual => "已有旧版",
                                State::Repair => "需要修复",
                            },
                            13.,
                        )
                        .color(if on { p.ok } else { p.muted }),
                    );
                });
            });
            if state == State::Manual {
                ui.label(
                    "检测到手动安装的 rc-cli。打开开关可接管旧版，关闭时会卸载并移除该目录的 PATH 项。",
                );
                if self.confirm {
                    ui.horizontal(|ui| {
                        if ui.button("确认接管并安装").clicked() {
                            change = Some(true);
                        }
                        if ui.button("取消").clicked() {
                            self.confirm = false;
                        }
                    });
                }
            } else if on {
                ui.label("关闭时将卸载 CLI，并移除研脉添加的 PATH 项。");
                ui.horizontal_wrapped(|ui| {
                    ui.monospace("rc-cli --version");
                    if ui.link("复制验证命令").clicked() {
                        clipboard.copy(ui.ctx(), "rc-cli --version".to_string(), "验证命令");
                    }
                    if ui.link("复制程序路径").clicked() {
                        clipboard.copy(ui.ctx(), cli.dest().display().to_string(), "CLI 路径");
                    }
                });
            } else {
                ui.label("开启后自动安装 CLI 并加入当前用户的 PATH，可在终端和 Codex 中使用。");
            }
            if let Some(info) = &self.feedback {
                match info {
                    Ok(()) => {
                        ui.colored_label(
                            p.ok,
                            if on {
                                "已安装。请重新打开终端或 Codex。"
                            } else {
                                "已卸载。请重新打开终端或 Codex。"
                            },
                        );
                    }
                    Err(e) => {
                        ui.colored_label(p.bad, e);
                    }
                }
            }
        });
        if let Some(enable) = change {
            self.feedback = Some(if enable {
                cli.install(state == State::Manual && self.confirm)
            } else {
                cli.uninstall()
            });
            self.cached = None;
            self.confirm = false;
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_update_remove_isolated() {
        let tmp = tempfile::tempdir().unwrap();
        #[derive(Default)]
        struct IsolatedPath(std::cell::RefCell<Option<String>>);
        impl SearchPath for IsolatedPath {
            fn contains(&self, dir: &str) -> Result<bool> {
                Ok(self.0.borrow().as_deref() == Some(dir))
            }
            fn change(&self, dir: &str, on: bool) -> Result<()> {
                *self.0.borrow_mut() = on.then(|| dir.to_string());
                Ok(())
            }
        }
        let cli = Install {
            source: tmp.path().join("offline.bin"),
            bin: tmp.path().join("用户 工具"),
            path: IsolatedPath::default(),
        };
        fs::write(&cli.source, b"cli payload").unwrap();
        assert!(cli.state().unwrap() == State::Off);
        cli.install(false).unwrap();
        assert!(cli.state().unwrap() == State::On);
        let mut marker = cli.receipt().unwrap().unwrap();
        marker.version = "previous".into();
        fs::write(cli.marker(), serde_json::to_vec(&marker).unwrap()).unwrap();
        fs::write(&cli.source, b"new version").unwrap();
        cli.refresh().unwrap();
        assert_eq!(fs::read(cli.dest()).unwrap(), b"new version");
        cli.uninstall().unwrap();
        assert!(!cli.dest().exists() && !cli.marker().exists());
        assert!(!cli.path.contains(cli.dir().unwrap()).unwrap());
        cli.refresh().unwrap();
        assert!(cli.state().unwrap() == State::Off);
        fs::create_dir_all(&cli.bin).unwrap();
        fs::write(cli.dest(), "unrelated").unwrap();
        assert!(cli.install(false).is_err());
        cli.uninstall().unwrap();
        assert_eq!(fs::read(cli.dest()).unwrap(), b"unrelated");

        let other = Install {
            source: tmp.path().join("next.bin"),
            bin: tmp.path().join("迁移 新目录"),
            path: IsolatedPath::default(),
        };
        fs::write(&other.source, b"next version").unwrap();
        other.move_from(&cli).unwrap();
        assert!(other.state().unwrap() == State::Off);
        other.install(false).unwrap();
        // Never adopt the manual installation in the destination.
        assert!(cli.move_from(&other).is_err());
        assert!(other.state().unwrap() == State::On);
        fs::remove_file(cli.dest()).unwrap();
        fs::write(other.dest(), b"manually changed").unwrap();
        assert!(cli.move_from(&other).is_err());
        assert!(cli.state().unwrap() == State::Off);
        assert!(!cli.path.contains(cli.dir().unwrap()).unwrap());
        fs::write(other.dest(), b"next version").unwrap();
        cli.move_from(&other).unwrap();
        assert!(cli.state().unwrap() == State::On);
        assert_eq!(fs::read(cli.dest()).unwrap(), b"new version");
        assert!(!other.marker().exists() && !other.dest().exists());
        assert!(!other.path.contains(other.dir().unwrap()).unwrap());
    }
}
