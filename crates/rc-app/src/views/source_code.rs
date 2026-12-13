//! A project source root shared by method nodes, implementation mappings and snapshots.
use crate::theme;
use egui::{RichText, Ui};
use rc_core::{CodeRef, Db, ImplMapping, ImplTarget};
use std::path::{Component, Path, PathBuf};

const OUTSIDE: &str = "路径超出当前源码根目录。请在「设置」中选择对应的源码目录。";

/// Permit references to files not checked out yet, but never preview targets outside the root.
fn resolve(root: Option<&Path>, file: &str) -> Result<(String, PathBuf), &'static str> {
    let root = root
        .filter(|r| r.is_absolute())
        .ok_or("请在「设置」中指定源码根目录。")?;
    let supplied = Path::new(file.trim());
    if supplied
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("请从源码根目录开始填写，路径不能包含上级目录 ..");
    }
    let real = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    let rel = if supplied.is_absolute() {
        supplied
            .strip_prefix(root)
            .or_else(|_| supplied.strip_prefix(&real))
            .map_err(|_| OUTSIDE)?
    } else {
        supplied
    };
    let clean: PathBuf = rel
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();
    if clean.as_os_str().is_empty() || clean.is_absolute() || clean.has_root() {
        return Err("请填写源码文件的相对路径。");
    }
    let path = real.join(&clean);
    let mut resolved = path.clone();
    for ancestor in path.ancestors().take_while(|p| *p != real) {
        match ancestor.symlink_metadata() {
            Ok(_) => {
                let canonical = ancestor.canonicalize().map_err(|_| "请检查文件或链接。")?;
                if !canonical.starts_with(&real) {
                    return Err(OUTSIDE);
                }
                if ancestor == path {
                    if !canonical.is_file() {
                        return Err("请选择一个源码文件。");
                    }
                    resolved = canonical;
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("无法访问源码文件，请检查路径。"),
        }
    }
    Ok((clean.to_string_lossy().replace('\\', "/"), resolved))
}
pub(super) fn relative(root: Option<&Path>, file: &str) -> Result<String, &'static str> {
    resolve(root, file).map(|(s, _)| s)
}
pub(super) fn root_label(ui: &mut Ui, root: Option<&Path>) {
    if let Some(root) = root {
        ui.small(format!("源码根目录 · {}", root.display()))
            .on_hover_text("可在「设置」中更改当前项目的源码根目录");
    } else {
        ui.weak("请在「设置」中指定源码根目录");
    }
}
#[derive(Default)]
pub(super) struct Draft {
    file: String,
    line: String,
    symbol: String,
}
impl Draft {
    pub fn from_ref(reference: Option<&CodeRef>) -> Self {
        reference
            .map(|r| Self {
                file: r.file.clone(),
                line: r.line.to_string(),
                symbol: r.symbol.clone(),
            })
            .unwrap_or_default()
    }
    pub fn fields(&mut self, ui: &mut Ui, root: Option<&Path>) {
        root_label(ui, root);
        ui.label("相对路径");
        ui.add(
            egui::TextEdit::singleline(&mut self.file)
                .desired_width(f32::INFINITY)
                .hint_text("例如 src/model.py"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("行号");
            ui.add(
                egui::TextEdit::singleline(&mut self.line)
                    .desired_width(44.)
                    .hint_text("1"),
            )
            .on_hover_text("从第 1 行开始，留空默认为第 1 行");
            ui.label("符号");
            ui.add(
                egui::TextEdit::singleline(&mut self.symbol)
                    .desired_width((ui.available_width() - 4.).max(52.))
                    .hint_text("类或函数名"),
            );
        });
    }
    pub fn parse(
        &self,
        root: Option<&Path>,
        old: Option<&CodeRef>,
        repo: &str,
        commit: &str,
    ) -> Result<Option<CodeRef>, &'static str> {
        if self.file.trim().is_empty() {
            return if old.is_none()
                && (!self.line.trim().is_empty() || !self.symbol.trim().is_empty())
            {
                Err("请填写对应的源码文件。")
            } else {
                Ok(None)
            };
        }
        // Editing a note alone must not replace an old absolute path.
        if let Some(old) = old {
            if self.file == old.file
                && self.line == old.line.to_string()
                && self.symbol == old.symbol
            {
                return Ok(Some(old.clone()));
            }
        }
        let file = relative(root, &self.file)?;
        let line = if self.line.trim().is_empty() {
            1
        } else {
            self.line
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("行号从 1 开始，请填写正整数。")?
        };
        Ok(Some(CodeRef {
            file,
            line,
            repo: repo.into(),
            symbol: self.symbol.trim().into(),
            commit: commit.into(),
        }))
    }
}

fn snippet(path: &Path, line: u32) -> Result<String, &'static str> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "未找到本地文件，请核对根目录与相对路径。")?;
    let mut source = String::new();
    let max = 4 * 1024 * 1024;
    file.take(max + 1)
        .read_to_string(&mut source)
        .map_err(|_| "无法读取该文件的文本。")?;
    if source.len() > max as usize {
        return Err("文件超过 4 MB，请在源码编辑器中查看。");
    }
    let mut out = String::new();
    let mut found = false;
    for (i, s) in source
        .lines()
        .enumerate()
        .skip(line.saturating_sub(6) as usize)
        .take(11)
    {
        let current = i + 1 == line as usize;
        found |= current;
        let marker = if current { ">" } else { " " };
        let text: String = s.chars().take(300).collect();
        out.push_str(&format!("{marker}{:>4} | {text}\n", i + 1));
    }
    if !found {
        return Err("当前文件不包含记录的行号，请核对代码版本。");
    }
    Ok(out)
}
pub(super) fn show(ui: &mut Ui, root: Option<&Path>, cr: &CodeRef) {
    let location = resolve(root, &cr.file);
    let label = match &location {
        Ok((relative, _)) => format!("相对路径 · {relative}"),
        Err(_) => format!("原记录路径 · {}", cr.file),
    };
    ui.add(egui::Label::new(label).wrap().selectable(true));
    let symbol = if cr.symbol.is_empty() {
        "未指定符号"
    } else {
        &cr.symbol
    };
    ui.small(format!("第 {} 行 · {symbol}", cr.line));
    ui.push_id((&cr.file, cr.line, &cr.symbol), |ui| {
        ui.collapsing("源码根目录与版本", |ui| {
            root_label(ui, root);
            if !cr.commit.is_empty() {
                ui.small(format!("代码版本 · {}", cr.commit));
            }
        });
    });
    match location {
        Ok((_, p)) if p.is_file() => {
            ui.push_id((&cr.file, cr.line), |ui| {
                ui.collapsing("预览本地文件", |ui| {
                    ui.small("预览的是本地源码，可能与记录的版本不同。");
                    match snippet(&p, cr.line) {
                        Ok(code) => {
                            egui::ScrollArea::horizontal().show(ui, |ui| {
                                let content = RichText::new(code).monospace().size(theme::CAPTION);
                                ui.add(egui::Label::new(content).extend().selectable(true));
                            });
                        }
                        Err(msg) => {
                            ui.weak(msg);
                        }
                    }
                });
            });
        }
        Ok(_) => {
            ui.weak("本地未找到文件，路径记录已保留。");
        }
        Err(msg) => {
            ui.weak(msg);
        }
    }
}
pub(super) fn mapping(ui: &mut Ui, root: Option<&Path>, db: &Db, m: &ImplMapping) {
    ui.push_id(&m.id, |ui| match &m.target {
        ImplTarget::Code { code_ref } => show(ui, root, code_ref),
        ImplTarget::Script { path, detail } => {
            match relative(root, path) {
                Ok(file) => {
                    ui.label(format!("脚本相对路径 · {file}"));
                }
                Err(message) => {
                    ui.label(format!("原脚本路径 · {path}"));
                    ui.weak(message);
                }
            }
            root_label(ui, root);
            if !detail.is_empty() {
                ui.small(detail);
            }
        }
        ImplTarget::Component { lineage_id } => {
            if let Some(c) = db
                .snapshot_of_version(&m.version_id)
                .and_then(|s| s.components.iter().find(|c| c.lineage_id == *lineage_id))
            {
                ui.label(format!("组件 · {}", c.title));
                if let Some(cr) = &c.code_ref {
                    show(ui, root, cr);
                }
            } else {
                ui.weak(m.target.label());
            }
        }
        _ => {
            ui.small(m.target.label());
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_locations_round_trip_and_preview_exact_lines() {
        let dir = tempfile::tempdir().unwrap();
        let root = Some(dir.path());
        let path = dir.path().join("src/检索 模块.py");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "a\nb\nc\n").unwrap();
        let mut d = Draft {
            file: path.to_str().unwrap().into(),
            line: "2".into(),
            symbol: "encode".into(),
        };
        let cr = d.parse(root, None, "test", "abc").unwrap().unwrap();
        assert_eq!(cr.file, "src/检索 模块.py");
        assert_eq!(cr.symbol, "encode");
        let (_, path) = resolve(root, &cr.file).unwrap();
        assert!(snippet(&path, cr.line).unwrap().contains(">   2 | b"));
        assert!(snippet(&path, 10).is_err());
        d.line = "0".into();
        assert!(d.parse(root, None, "test", "abc").is_err());
        assert_eq!(
            relative(root, "./src/planned.py").unwrap(),
            "src/planned.py"
        );
        assert!(relative(None, "src/missing.py").is_err());
    }
    #[test]
    fn preview_stays_in_root_even_for_legacy_and_linked_paths() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        let root = Some(repo.as_path());
        let outside = dir.path().join("other.rs");
        std::fs::write(&outside, "test").unwrap();
        assert!(resolve(root, "../other.rs").is_err());
        assert!(resolve(root, outside.to_str().unwrap()).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, repo.join("link.rs")).unwrap();
            assert!(resolve(root, "link.rs").is_err());
        }
        let old = CodeRef {
            file: outside.to_string_lossy().into_owned(),
            line: 1,
            repo: "local".into(),
            symbol: "".into(),
            commit: "old".into(),
        };
        assert_eq!(
            Draft::from_ref(Some(&old))
                .parse(root, Some(&old), "local", "new")
                .unwrap()
                .as_ref(),
            Some(&old)
        );
    }
}
