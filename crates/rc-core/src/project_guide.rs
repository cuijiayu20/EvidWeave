//! Install the guide once. A researcher's own notes must survive reopening.
use crate::store::{io_err, StoreError};
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::Path;

pub(crate) fn ensure_project_guide(root: &Path) -> Result<(), StoreError> {
    let path = root.join("WORKSPACE.md");
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::AlreadyExists && path.is_file() => return Ok(()),
        Err(err) => return Err(io_err(&path, err)),
    };
    file.write_all(include_bytes!("project-guide.md"))
        .map_err(|err| io_err(&path, err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_guide_survives_reuse() {
        let root = crate::testutil::tmpdir("project-guide");
        crate::Store::init_project(&root, "示例").unwrap();
        let path = root.join("WORKSPACE.md");
        let guide = std::fs::read_to_string(&path).unwrap();
        assert!(guide.contains("submissions/") && guide.contains("$evidweave-cli"));
        std::fs::write(&path, "研究者自己的项目约定").unwrap();
        ensure_project_guide(&root).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "研究者自己的项目约定"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
