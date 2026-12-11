//! M3 · 材料管理（设计.md §8）：
//! - ZIP 解压为只读快照并记录 blake3 hash，原样保留目录结构；
//! - 文件夹仅记链接路径，刷新时增量扫描增删改文件，并标出所有受影响的 `SourceRef` 字段。

use crate::model::{FieldStatus, Id, Kind, Material, MaterialKind, SourceRef};
use crate::store::{io_err, Db, Store, StoreError};
use crate::submission::FileBatch;
use crate::{new_id, now_ms};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialManifest {
    pub material_id: Id,
    pub snapshot_hash: String,
    pub scanned_at: i64,
    /// 相对路径 -> 文件 blake3 短哈希
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AffectedField {
    pub entity_kind: String,
    pub entity_id: Id,
    pub entity_title: String,
    pub field_key: String,
    pub source_path: String,
    pub old_hash: String,
    pub new_hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshReport {
    pub material_id: Id,
    pub old_hash: String,
    pub new_hash: String,
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
    pub affected_fields: Vec<AffectedField>,
}

impl RefreshReport {
    pub fn has_changes(&self) -> bool {
        !self.added.is_empty() || !self.modified.is_empty() || !self.removed.is_empty()
    }
}

fn manifest_path(store: &Store, mat_id: &str) -> PathBuf {
    store
        .root()
        .join("materials")
        .join("manifests")
        .join(format!("{mat_id}.manifest.json"))
}

fn snapshots_dir(store: &Store, mat_id: &str) -> PathBuf {
    store
        .root()
        .join("materials")
        .join("snapshots")
        .join(mat_id)
}

/// 递归扫描目录中所有文件，生成相对路径 -> blake3 哈希映射与整体哈希。
pub fn scan_directory(dir: &Path) -> Result<(String, BTreeMap<String, String>), StoreError> {
    if !dir.exists() {
        return Err(StoreError::Invalid(format!(
            "材料目录不存在：{}",
            dir.display()
        )));
    }
    let mut files = BTreeMap::new();
    collect_files(dir, dir, &mut files)?;
    let mut overall = blake3::Hasher::new();
    for (rel, fh) in &files {
        overall.update(rel.as_bytes());
        overall.update(b"\0");
        overall.update(fh.as_bytes());
        overall.update(b"\n");
    }
    let hex = overall.finalize().to_hex();
    Ok((hex[..16].to_string(), files))
}

fn collect_files(
    root: &Path,
    current: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), StoreError> {
    for entry in fs::read_dir(current).map_err(|e| io_err(current, e))? {
        let entry = entry.map_err(|e| io_err(current, e))?;
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') || name == "__MACOSX" {
            continue;
        }
        let ty = entry.file_type().map_err(|e| io_err(&path, e))?;
        if ty.is_dir() {
            collect_files(root, &path, out)?;
        } else if ty.is_file() {
            let mut file = fs::File::open(&path).map_err(|e| io_err(&path, e))?;
            let mut hash = blake3::Hasher::new();
            std::io::copy(&mut file, &mut hash).map_err(|e| io_err(&path, e))?;
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .ok_or_else(|| StoreError::Invalid("材料含无法用 JSON 记录的文件名".into()))?;
            out.insert(
                rel.replace(std::path::MAIN_SEPARATOR, "/"),
                hash.finalize().to_hex()[..16].to_string(),
            );
        }
    }
    Ok(())
}

fn stage_material(
    batch: &mut FileBatch,
    store: &Store,
    mat: &Material,
    files: BTreeMap<String, String>,
) -> Result<(), StoreError> {
    let manifest = MaterialManifest {
        material_id: mat.id.clone(),
        snapshot_hash: mat.snapshot_hash.clone(),
        scanned_at: now_ms(),
        files,
    };
    batch.set(
        manifest_path(store, &mat.id),
        Some(serde_json::to_vec_pretty(&manifest)?),
    )?;
    batch.set(
        store.entity_path(Kind::Material, &mat.id),
        Some(serde_json::to_vec_pretty(mat)?),
    )
}

pub fn load_manifest(store: &Store, mat_id: &str) -> Option<MaterialManifest> {
    let path = manifest_path(store, mat_id);
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// 将外部 ZIP 材料解压为只读快照，记下 blake3 哈希，原样保留目录结构，不改原 ZIP。
pub fn import_zip_material(
    store: &Store,
    db: &mut Db,
    zip_path: &Path,
) -> Result<Material, StoreError> {
    if !zip_path.is_file() {
        return Err(StoreError::Invalid(format!(
            "ZIP 文件不存在：{}",
            zip_path.display()
        )));
    }
    let zip = zip_path.canonicalize().map_err(|e| io_err(zip_path, e))?;
    // 先检查清单，只接受普通目录、文件。解压和只读权限更改均限定在新建快照中。
    let list = Command::new("unzip")
        .args(["-Z", "-l"])
        .arg(&zip)
        .output()
        .map_err(|e| io_err(&zip, e))?;
    if !list.status.success()
        || String::from_utf8_lossy(&list.stdout)
            .lines()
            .any(|line| line.starts_with('l'))
    {
        return Err(StoreError::Invalid("ZIP 清单无效或含符号链接".into()));
    }
    let entries = Command::new("unzip")
        .arg("-Z1")
        .arg(&zip)
        .output()
        .map_err(|e| io_err(&zip, e))?;
    if !entries.status.success()
        || String::from_utf8_lossy(&entries.stdout).lines().any(|s| {
            s.contains('\\')
                || Path::new(s).components().any(|c| {
                    !matches!(
                        c,
                        std::path::Component::Normal(_) | std::path::Component::CurDir
                    )
                })
        })
    {
        return Err(StoreError::Invalid("ZIP 清单含无效相对路径".into()));
    }
    let mut batch = FileBatch::open(store)?;
    let mat_id = new_id(Kind::Material);
    let dest = snapshots_dir(store, &mat_id);
    let rel = dest.strip_prefix(store.root()).unwrap();
    batch.resolve(rel)?;
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    fs::create_dir(&dest).map_err(|e| io_err(&dest, e))?;
    let imported = (|| {
        let status = Command::new("unzip")
            .arg("-q")
            .arg(&zip)
            .arg("-d")
            .arg(&dest)
            .status()
            .map_err(|e| io_err(&zip, e))?;
        if !status.success() {
            return Err(StoreError::Invalid(format!(
                "ZIP 解压失败：{}",
                zip.display()
            )));
        }
        let (hash, files) = scan_directory(&dest)?;
        set_files_readonly(&dest)?;
        let mat = Material {
            id: mat_id,
            kind: MaterialKind::Zip,
            path: rel
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
            snapshot_hash: hash,
        };
        stage_material(&mut batch, store, &mat, files)?;
        batch.commit()?;
        Ok(mat)
    })();
    match imported {
        Ok(mat) => {
            db.put(mat.clone());
            Ok(mat)
        }
        Err(e) => {
            fs::remove_dir_all(&dest).map_err(|cleanup| io_err(&dest, cleanup))?;
            Err(e)
        }
    }
}

fn set_files_readonly(dir: &Path) -> Result<(), StoreError> {
    for entry in fs::read_dir(dir).map_err(|e| io_err(dir, e))? {
        let entry = entry.map_err(|e| io_err(dir, e))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| io_err(&path, e))?;
        if meta.is_dir() {
            set_files_readonly(&path)?;
        } else if meta.is_file() {
            let mut perms = meta.permissions();
            perms.set_readonly(true);
            fs::set_permissions(&path, perms).map_err(|e| io_err(&path, e))?;
        } else {
            return Err(StoreError::Invalid("快照含非普通文件".into()));
        }
    }
    Ok(())
}

/// 关联外部文件夹作为材料（仅记链接路径，不修改用户原目录），记录首次文件清单与 hash。
pub fn link_folder_material(
    store: &Store,
    db: &mut Db,
    folder_path: &Path,
) -> Result<Material, StoreError> {
    if !folder_path.is_dir() {
        return Err(StoreError::Invalid(format!(
            "材料文件夹不存在：{}",
            folder_path.display()
        )));
    }
    let abs = folder_path
        .canonicalize()
        .unwrap_or_else(|_| folder_path.to_path_buf());
    let (hash, files) = scan_directory(&abs)?;
    let mat_id = new_id(Kind::Material);
    let mat = Material {
        id: mat_id.clone(),
        kind: MaterialKind::Folder,
        path: abs.to_string_lossy().into_owned(),
        snapshot_hash: hash.clone(),
    };
    let mut batch = FileBatch::open(store)?;
    stage_material(&mut batch, store, &mat, files)?;
    batch.commit()?;
    db.put(mat.clone());
    Ok(mat)
}

/// 增量刷新已关联材料：
/// - ZIP 为只读快照，不改原档，仅核验哈希与受影响字段；
/// - 文件夹按路径增量扫描增、改、删文件，更新 `Material.snapshot_hash` 和 manifest；
/// - 扫描所有引用该 `material_id` 的 `SourceRef`，发现快照哈希变化时标出受影响字段（并将卡片字段标记 `FieldStatus::Conflict` 或待复核以便界面高亮）。
pub fn refresh_material(
    store: &Store,
    db: &mut Db,
    mat_id: &str,
) -> Result<RefreshReport, StoreError> {
    let mut batch = FileBatch::open(store)?;
    let mut next = crate::submission::fresh_db_under_lock(store)?;
    let mut mat = next
        .materials
        .get(mat_id)
        .cloned()
        .ok_or_else(|| StoreError::Invalid(format!("找不到材料 {mat_id}")))?;
    let old_hash = mat.snapshot_hash.clone();
    let path = manifest_path(store, mat_id);
    let old_manifest: MaterialManifest = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => MaterialManifest {
            material_id: mat_id.to_owned(),
            snapshot_hash: old_hash.clone(),
            ..Default::default()
        },
        Err(e) => return Err(io_err(&path, e)),
    };
    if old_manifest.material_id != mat_id || old_manifest.snapshot_hash != old_hash {
        return Err(StoreError::Invalid(
            "材料清单与实体不一致，请核对存档".into(),
        ));
    }

    let target_dir = if mat.kind == MaterialKind::Zip {
        let p = PathBuf::from(&mat.path);
        if p.is_absolute() {
            p
        } else {
            store.root().join(p)
        }
    } else {
        PathBuf::from(&mat.path)
    };

    let (new_hash, new_files) = scan_directory(&target_dir)?;

    let mut added = Vec::new();
    let mut modified = Vec::new();
    let mut removed = Vec::new();

    for (rel, nh) in &new_files {
        match old_manifest.files.get(rel) {
            None => added.push(rel.clone()),
            Some(oh) if oh != nh => modified.push(rel.clone()),
            _ => {}
        }
    }
    for rel in old_manifest.files.keys() {
        if !new_files.contains_key(rel) {
            removed.push(rel.clone());
        }
    }

    if new_hash != old_hash || !added.is_empty() || !modified.is_empty() || !removed.is_empty() {
        if mat.kind == MaterialKind::Zip && new_hash != old_hash {
            return Err(StoreError::Invalid(
                "只读 ZIP 快照内容发生变化，已保留原指纹和清单".into(),
            ));
        }
        mat.snapshot_hash = new_hash.clone();
        stage_material(&mut batch, store, &mat, new_files)?;
        next.put(mat.clone());
    }
    let affected_fields = stage_affected(&mut batch, store, &mut next, mat_id, &new_hash)?;
    batch.commit()?;
    *db = next;

    Ok(RefreshReport {
        material_id: mat.id,
        old_hash,
        new_hash,
        added,
        modified,
        removed,
        affected_fields,
    })
}

/// 扫描 Db 中所有引用 `mat_id` 的 `SourceRef`，若 `snapshot_hash != current_hash` 则列出受影响项，
/// 并将已确认的卡片字段降级为 `FieldStatus::Unverified`（提示「来源已变更，需复核」）。
pub fn mark_affected_sources(
    store: &Store,
    db: &mut Db,
    mat_id: &str,
    current_hash: &str,
) -> Result<Vec<AffectedField>, StoreError> {
    let mut batch = FileBatch::open(store)?;
    let mut next = crate::submission::fresh_db_under_lock(store)?;
    let affected = stage_affected(&mut batch, store, &mut next, mat_id, current_hash)?;
    batch.commit()?;
    *db = next;
    Ok(affected)
}

fn stage_affected(
    batch: &mut FileBatch,
    store: &Store,
    db: &mut Db,
    mat_id: &str,
    current_hash: &str,
) -> Result<Vec<AffectedField>, StoreError> {
    let affected = stale_sources(db, mat_id, current_hash);
    let mut changes = BTreeMap::<String, Vec<String>>::new();
    for field in &affected {
        if field.entity_kind == "卡片字段" {
            changes
                .entry(field.entity_id.clone())
                .or_default()
                .push(field.field_key.clone());
        }
    }
    for (id, fields) in changes {
        let card = db.cards.get_mut(&id).unwrap();
        let path = store.entity_path(Kind::Card, &id);
        let mut raw: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).map_err(|e| io_err(&path, e))?)?;
        let mut changed = false;
        for key in fields {
            let field = card.fields.get_mut(&key).unwrap();
            if field.status == FieldStatus::Confirmed {
                field.status = FieldStatus::Unverified;
                raw["fields"][&key]["status"] = serde_json::to_value(&field.status)?;
                changed = true;
            }
        }
        if changed {
            batch.set(path, Some(serde_json::to_vec_pretty(&raw)?))?;
        }
    }
    Ok(affected)
}

fn stale_sources(db: &Db, mat_id: &str, current_hash: &str) -> Vec<AffectedField> {
    let mut affected = Vec::new();

    let is_stale = |s: &SourceRef| s.material_id == mat_id && s.snapshot_hash != current_hash;

    for card in db.cards.values() {
        for (k, sourced) in &card.fields {
            if let Some(src) = &sourced.source {
                if is_stale(src) {
                    affected.push(AffectedField {
                        entity_kind: "卡片字段".into(),
                        entity_id: card.id.clone(),
                        entity_title: card.title.clone(),
                        field_key: k.clone(),
                        source_path: src.path.clone(),
                        old_hash: src.snapshot_hash.clone(),
                        new_hash: current_hash.to_owned(),
                    });
                }
            }
        }
    }

    for paper in db.papers.values() {
        if let Some(src) = &paper.source {
            if is_stale(src) {
                affected.push(AffectedField {
                    entity_kind: "文献卡".into(),
                    entity_id: paper.id.clone(),
                    entity_title: paper.title.clone(),
                    field_key: "source".into(),
                    source_path: src.path.clone(),
                    old_hash: src.snapshot_hash.clone(),
                    new_hash: current_hash.to_owned(),
                });
            }
        }
    }

    for phen in db.phenomena.values() {
        if let Some(src) = &phen.source_ref {
            if is_stale(src) {
                affected.push(AffectedField {
                    entity_kind: "现象".into(),
                    entity_id: phen.id.clone(),
                    entity_title: phen.title.clone(),
                    field_key: "source_ref".into(),
                    source_path: src.path.clone(),
                    old_hash: src.snapshot_hash.clone(),
                    new_hash: current_hash.to_owned(),
                });
            }
        }
    }

    for mm in db.method_maps.values() {
        for n in &mm.nodes {
            if let Some(src) = &n.source_ref {
                if is_stale(src) {
                    affected.push(AffectedField {
                        entity_kind: "方法节点".into(),
                        entity_id: mm.id.clone(),
                        entity_title: format!("{} / {}", mm.title, n.title),
                        field_key: n.id.clone(),
                        source_path: src.path.clone(),
                        old_hash: src.snapshot_hash.clone(),
                        new_hash: current_hash.to_owned(),
                    });
                }
            }
        }
    }

    affected
}

/// 只读检查某份材料当前在 Db 中的全部过期引用。
pub fn stale_sources_for_material(db: &Db, mat: &Material) -> Vec<AffectedField> {
    stale_sources(db, &mat.id, &mat.snapshot_hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, workspace, Sourced};

    #[test]
    fn zip_readonly_snapshot_and_folder_refresh_flags_affected_fields() {
        let dir = tmpdir("m3-materials");
        let (space, _) = Store::init_space(dir.join("space"), "空间").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();

        // 1. 构造真实 ZIP 文件并导入为只读快照
        let zip_src = dir.join("zip_src");
        fs::create_dir_all(zip_src.join("sub")).unwrap();
        fs::write(zip_src.join("sub/paper.txt"), "hello paper v1").unwrap();
        let zip_file = dir.join("paper_pack.zip");
        let ok = Command::new("zip")
            .arg("-q")
            .arg("-r")
            .arg(&zip_file)
            .arg(".")
            .current_dir(&zip_src)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let zmat = import_zip_material(&store, &mut db, &zip_file).unwrap();
        assert_eq!(zmat.kind, MaterialKind::Zip);
        let extracted = store.root().join(&zmat.path).join("sub/paper.txt");
        assert!(extracted.is_file());
        assert!(fs::metadata(&extracted).unwrap().permissions().readonly());

        // 2. 关联本地文件夹并绑定卡片字段的 SourceRef
        let folder = dir.join("notes_dir");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("metrics.md"), "window = 512").unwrap();
        let fmat = link_folder_material(&store, &mut db, &folder).unwrap();

        let mut card = db.cards["card_d1"].clone();
        card.fields.insert(
            "chunk_size".into(),
            Sourced {
                value: serde_json::json!(512),
                source: Some(SourceRef {
                    material_id: fmat.id.clone(),
                    snapshot_hash: fmat.snapshot_hash.clone(),
                    path: "metrics.md".into(),
                    locator: Some("L1".into()),
                }),
                status: FieldStatus::Confirmed,
                candidates: vec![],
            },
        );
        store.save(&card).unwrap();
        db.put(card);

        // 修改文件夹内容后增量刷新
        fs::write(folder.join("metrics.md"), "window = 1024").unwrap();
        fs::write(folder.join("extra.md"), "added file").unwrap();
        let rep = refresh_material(&store, &mut db, &fmat.id).unwrap();
        assert_eq!(rep.added, vec!["extra.md"]);
        assert_eq!(rep.modified, vec!["metrics.md"]);
        assert_eq!(rep.affected_fields.len(), 1);
        assert_eq!(rep.affected_fields[0].entity_id, "card_d1");
        assert_eq!(rep.affected_fields[0].field_key, "chunk_size");
        assert_eq!(
            db.cards["card_d1"].fields["chunk_size"].status,
            FieldStatus::Unverified
        );
    }
}
