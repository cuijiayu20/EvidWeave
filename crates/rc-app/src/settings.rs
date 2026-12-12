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
    // Keep machine-specific checkout paths outside shared projects and backups.
    pub source_roots: std::collections::BTreeMap<PathBuf, PathBuf>,
    // Local project selection per space; never stored in a shared project.
    pub recent_projects: std::collections::BTreeMap<PathBuf, String>,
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
#[cfg(not(target_os = "macos"))]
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
}
