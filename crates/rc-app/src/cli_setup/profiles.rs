//! macOS user profiles. Remove only the complete block that we wrote.
use super::{Result, SearchPath};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub(super) struct Profiles(pub Vec<PathBuf>);
const START: &str = "# >>> EvidWeave rc-cli >>>";
fn block(dir: &str) -> Result<String> {
    if dir.contains([':', '\r', '\n']) {
        return Err("安装目录不能包含冒号或换行。".into());
    }
    let q = dir.replace('\'', "'\\''");
    Ok(format!("\n{START}\ncase \":$PATH:\" in\n  *':{q}:'*) ;;\n  *) export PATH='{q}':\"$PATH\" ;;\nesac\n# <<< EvidWeave rc-cli <<<\n"))
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() => fs::read_to_string(path)
            .map(Some)
            .map_err(|e| format!("无法读取 {}。{e}", path.display())),
        _ => Err(format!("{} 不是可直接编辑的普通文件。", path.display())),
    }
}
fn save(path: &Path, contents: Option<&str>) -> Result<()> {
    let write = || -> std::io::Result<()> {
        if let Some(value) = contents {
            let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            if let Ok(meta) = fs::metadata(path) {
                file.as_file().set_permissions(meta.permissions())?;
            }
            file.write_all(value.as_bytes())?;
            file.persist(path)?;
        } else if path.try_exists()? {
            fs::remove_file(path)?;
        }
        Ok(())
    };
    write().map_err(|e| format!("无法更新 {}。{e}", path.display()))
}
impl SearchPath for Profiles {
    fn contains(&self, dir: &str) -> Result<bool> {
        let mark = block(dir)?;
        for p in &self.0 {
            if !read(p)?.unwrap_or_default().contains(&mark) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn change(&self, dir: &str, on: bool) -> Result<()> {
        let mark = block(dir)?;
        let mut updates = Vec::new();
        for p in &self.0 {
            let before = read(p)?;
            let text = before.as_deref().unwrap_or("");
            if text.contains(START) && !text.contains(&mark) {
                return Err(format!(
                    "{} 中研脉的 PATH 片段曾被手动编辑，请先核对。",
                    p.display()
                ));
            }
            if on == text.contains(&mark) {
                continue;
            }
            let after = if on {
                format!("{text}{mark}")
            } else {
                text.replace(&mark, "")
            };
            updates.push((p, before, after));
        }
        for (i, (path, before, after)) in updates.iter().enumerate() {
            let result = read(path).and_then(|now| {
                if &now != before {
                    return Err(format!("{} 已变化，请重试。", path.display()));
                }
                save(path, Some(after))
            });
            if let Err(msg) = result {
                for (p, old, _) in updates[..i].iter().rev() {
                    let _ = save(p, old.as_deref());
                }
                return Err(msg);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join(".zprofile");
        let rc = dir.path().join(".zshrc");
        let files = Profiles(vec![profile.clone(), rc.clone()]);
        let original = "export PATH=\"$HOME/bin:$PATH\"\n# 自定义环境";
        fs::write(&rc, original).unwrap();
        let bin = "/Users/O'Neil/Library/Application Support/EvidWeave/bin";
        files.change(bin, true).unwrap();
        files.change(bin, true).unwrap();
        assert!(files.contains(bin).unwrap());
        assert_eq!(fs::read_to_string(&rc).unwrap().matches(START).count(), 1);
        #[cfg(target_os = "macos")]
        {
            let output = std::process::Command::new("/bin/zsh")
                .args([
                    "-f",
                    "-c",
                    "source \"$1\" && source \"$2\" && print -r -- \"$PATH\"",
                    "zsh",
                ])
                .arg(&profile)
                .arg(&rc)
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(
                String::from_utf8_lossy(&output.stdout)
                    .split(':')
                    .filter(|s| *s == bin)
                    .count(),
                1
            );
        }
        files.change(bin, false).unwrap();
        assert_eq!(fs::read_to_string(rc).unwrap(), original);
        assert_eq!(fs::read_to_string(profile).unwrap(), "");
    }
}
