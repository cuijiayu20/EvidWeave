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
}
pub fn data_dir() -> PathBuf {
    std::env::var_os("RC_APP_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            home.join(if cfg!(target_os = "macos") {
                "Library/Application Support/Research Canvas"
            } else {
                ".local/share/research-canvas"
            })
        })
}
impl Preferences {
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
#[cfg(not(target_os = "macos"))]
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

#[cfg(not(target_os = "macos"))]
pub fn reduce_motion() -> bool {
    false
}
