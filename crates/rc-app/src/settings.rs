use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
impl Appearance {
    pub fn preference(self) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub space: Option<PathBuf>,
    pub appearance: Appearance,
    pub launched: bool,
    /// Separate from the splash so existing installations can try the tour once.
    pub onboarding_seen: bool,
    pub spotlight_seen: bool,
    pub continue_project_tour: bool,
    // Keep machine-specific checkout paths outside shared projects and backups.
    pub source_roots: std::collections::BTreeMap<PathBuf, PathBuf>,
    // Local project selection per space; never stored in a shared project.
    pub recent_projects: std::collections::BTreeMap<PathBuf, String>,
    // ID and question tab per local project. Titles and data stay in the project.
    pub resume: std::collections::BTreeMap<PathBuf, (String, usize)>,
    // Remember user's secondary sidebar width and collapse preference per view kind.
    pub sidebar_width: Option<f32>,
    pub sidebar_list_open: Option<bool>,
    pub sidebar_detail_open: Option<bool>,
    // Pinned sub-canvas card IDs per local project (closing a tab only unpins it).
    pub pinned_canvases: std::collections::BTreeMap<PathBuf, Vec<String>>,
}
pub fn user_home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(profile));
        }
        if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
            let mut combined = drive;
            combined.push(path);
            if !combined.is_empty() {
                return Some(PathBuf::from(combined));
            }
        }
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("RC_APP_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            #[cfg(target_os = "windows")]
            {
                let base = std::env::var_os("LOCALAPPDATA")
                    .or_else(|| std::env::var_os("APPDATA"))
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| user_home_dir().map(|h| h.join("AppData").join("Local")))
                    .unwrap_or_else(std::env::temp_dir);
                base.join("EvidWeave")
            }
            #[cfg(not(target_os = "windows"))]
            {
                let home = user_home_dir().unwrap_or_else(std::env::temp_dir);
                home.join(if cfg!(target_os = "macos") {
                    "Library/Application Support/Research Canvas"
                } else {
                    ".local/share/research-canvas"
                })
            }
        })
}

#[cfg(target_os = "windows")]
pub(crate) fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法在访达中显示文件。{e}"))
    }
    #[cfg(target_os = "windows")]
    {
        let clean = strip_verbatim_prefix(&path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(clean.as_os_str());
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法在文件资源管理器中显示文件。{e}"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let target = path.parent().unwrap_or(path);
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法在文件管理器中显示文件。{e}"))
    }
}
impl Preferences {
    pub fn source_root<'a>(&'a self, project: &'a Path) -> &'a Path {
        self.source_roots
            .get(project)
            .map(PathBuf::as_path)
            .unwrap_or(project)
    }

    pub fn set_source_root(
        &mut self,
        project: &Path,
        selected: Option<PathBuf>,
    ) -> Result<(), String> {
        let Some(path) = selected else {
            self.source_roots.remove(project);
            return Ok(());
        };
        if !path.is_absolute() || !path.is_dir() {
            return Err("请选择本机已存在的源码目录".into());
        }
        let root = path.canonicalize().map_err(|e| e.to_string())?;
        if project.canonicalize().ok().as_ref() == Some(&root) {
            self.source_roots.remove(project);
        } else {
            self.source_roots.insert(project.to_path_buf(), root);
        }
        Ok(())
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        match fs::read(dir.join("preferences.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let temp = dir.join(format!("preferences.{}.tmp", std::process::id()));
        fs::write(
            &temp,
            serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
        )
        .and_then(|()| fs::rename(&temp, dir.join("preferences.json")))
        .map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "macos")]
pub fn pick_file(message: &str) -> Option<PathBuf> {
    let panel = objc2_app_kit::NSOpenPanel::openPanel(objc2::MainThreadMarker::new()?);
    panel.setMessage(Some(&objc2_foundation::NSString::from_str(message)));
    panel.setCanChooseDirectories(false);
    panel.setCanChooseFiles(true);
    panel.setAllowsMultipleSelection(false);
    (panel.runModal() == objc2_app_kit::NSModalResponseOK)
        .then(|| panel.URL()?.to_file_path())
        .flatten()
}

#[cfg(target_os = "windows")]
fn win_open_dialog(title: &str, pick_folders: bool) -> Option<PathBuf> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
        FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let guard = if hr == S_OK || hr == S_FALSE {
            ComGuard(true)
        } else if hr == RPC_E_CHANGED_MODE {
            ComGuard(false)
        } else {
            return None;
        };
        let _keep = &guard;

        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let mut options = dialog.GetOptions().ok()?;
        options |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
        if pick_folders {
            options |= FOS_PICKFOLDERS;
        } else {
            options |= FOS_FILEMUSTEXIST;
        }
        dialog.SetOptions(options).ok()?;
        let wide_title = HSTRING::from(title);
        let _ = dialog.SetTitle(PCWSTR(wide_title.as_ptr()));
        dialog.Show(None).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let selected = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        selected.map(PathBuf::from)
    }
}

#[cfg(target_os = "windows")]
pub fn pick_file(message: &str) -> Option<PathBuf> {
    win_open_dialog(message, false)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn pick_file(_message: &str) -> Option<PathBuf> { None }

#[cfg(target_os = "macos")]
pub fn pick_folder() -> Option<PathBuf> {
    let panel = objc2_app_kit::NSOpenPanel::openPanel(objc2::MainThreadMarker::new()?);
    panel.setMessage(Some(&objc2_foundation::NSString::from_str("选择文件夹")));
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    panel.setCanChooseFiles(false);
    (panel.runModal() == objc2_app_kit::NSModalResponseOK)
        .then(|| panel.URL()?.to_file_path())
        .flatten()
}

#[cfg(target_os = "windows")]
pub fn pick_folder() -> Option<PathBuf> {
    win_open_dialog("选择文件夹", true)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn pick_folder() -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
pub fn reduce_motion() -> bool {
    static REDUCE_MOTION: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCE_MOTION.get_or_init(|| {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    })
}

#[cfg(target_os = "windows")]
pub fn reduce_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    static REDUCE_MOTION: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCE_MOTION.get_or_init(|| {
        let mut enabled: i32 = 1;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&mut enabled as *mut i32).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        ok.is_ok() && enabled == 0
    })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn reduce_motion() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkout_follows_local_project_directory_only() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("项目");
        let copy = dir.path().join("同名项目的副本");
        let src = dir.path().join("模型代码");
        for p in [&first, &copy, &src] {
            fs::create_dir(p).unwrap();
        }
        fs::write(
            dir.path().join("preferences.json"),
            r#"{"appearance":"Dark","launched":true}"#,
        )
        .unwrap();
        let mut pref = Preferences::load(dir.path()).unwrap();
        assert_eq!(pref.source_root(&first), first);
        pref.set_source_root(&first, Some(src.clone())).unwrap();
        pref.save(dir.path()).unwrap();
        let mut restored = Preferences::load(dir.path()).unwrap();
        assert!(restored.appearance == Appearance::Dark);
        assert_eq!(restored.source_root(&first), src.canonicalize().unwrap());
        assert_eq!(restored.source_root(&copy), copy);
        assert!(restored
            .set_source_root(&first, Some(src.join("不存在")))
            .is_err());
        assert_eq!(restored.source_root(&first), src.canonicalize().unwrap());
        restored.set_source_root(&first, None).unwrap();
        assert_eq!(restored.source_root(&first), first);
        assert_eq!(fs::read_dir(&first).unwrap().count(), 0);
    }

    #[test]
    fn data_dir_and_home_resolve_on_current_platform() {
        assert!(user_home_dir().is_some());
        let dir = data_dir();
        assert!(dir.is_absolute());
        #[cfg(target_os = "windows")]
        {
            assert_eq!(
                strip_verbatim_prefix(Path::new(r"\\?\C:\Users\demo\backup.tar.gz")),
                PathBuf::from(r"C:\Users\demo\backup.tar.gz")
            );
            assert_eq!(
                strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\a.tar.gz")),
                PathBuf::from(r"\\server\share\a.tar.gz")
            );
            let _ = reduce_motion();
        }
    }
}
