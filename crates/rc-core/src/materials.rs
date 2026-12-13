//! M3 · 材料管理（设计.md §8）：
//! - ZIP 解压为只读快照并记录 blake3 hash，原样保留目录结构；
//! - 文件夹仅记链接路径，刷新时增量扫描增删改文件，并标出所有受影响的 `SourceRef` 字段。

use crate::model::{FieldStatus, Id, Kind, Material, MaterialKind, SourceRef};
use crate::store::{io_err, Db, Store, StoreError};
use crate::submission::FileBatch;
use crate::{new_id, now_ms};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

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

struct ZipEntry {
    rel: PathBuf,
    is_dir: bool,
    method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(off..off + 2)?.try_into().ok()?))
}
fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}
fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(off..off + 8)?.try_into().ok()?))
}

fn parse_zip_entries(file: &mut File) -> Result<Vec<ZipEntry>, StoreError> {
    let invalid = |msg: &str| StoreError::Invalid(msg.into());
    let file_len = file
        .metadata()
        .map_err(|e| StoreError::Invalid(format!("无法读取 ZIP 大小：{e}")))?
        .len();
    if file_len < 22 {
        return Err(invalid("ZIP 清单无效或含符号链接"));
    }
    let tail_len = file_len.min(65_557) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| StoreError::Invalid(format!("无法定位 ZIP 目录：{e}")))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| StoreError::Invalid(format!("无法读取 ZIP 目录：{e}")))?;

    let mut eocd_pos = None;
    let mut i = tail.len() - 22;
    loop {
        if read_u32_le(&tail, i) == Some(0x0605_4b50) {
            let comment_len = read_u16_le(&tail, i + 20).unwrap_or(u16::MAX) as usize;
            if i + 22 + comment_len == tail.len() {
                eocd_pos = Some(i);
                break;
            }
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let eocd_rel = eocd_pos.ok_or_else(|| invalid("ZIP 清单无效或含符号链接"))?;
    let eocd_abs = tail_start + eocd_rel as u64;
    let mut entry_count = u64::from(read_u16_le(&tail, eocd_rel + 10).unwrap());
    let mut cd_size = u64::from(read_u32_le(&tail, eocd_rel + 12).unwrap());
    let mut cd_offset = u64::from(read_u32_le(&tail, eocd_rel + 16).unwrap());

    if entry_count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        if eocd_abs < 20 {
            return Err(invalid("ZIP64 目录无效"));
        }
        let mut loc = [0u8; 20];
        file.seek(SeekFrom::Start(eocd_abs - 20))
            .and_then(|_| file.read_exact(&mut loc))
            .map_err(|_| invalid("ZIP64 目录无效"))?;
        if read_u32_le(&loc, 0) != Some(0x0706_4b50) {
            return Err(invalid("ZIP64 目录无效"));
        }
        let z64_off = read_u64_le(&loc, 8).unwrap();
        let mut z64 = [0u8; 56];
        file.seek(SeekFrom::Start(z64_off))
            .and_then(|_| file.read_exact(&mut z64))
            .map_err(|_| invalid("ZIP64 目录无效"))?;
        if read_u32_le(&z64, 0) != Some(0x0606_4b50) {
            return Err(invalid("ZIP64 目录无效"));
        }
        entry_count = read_u64_le(&z64, 32).unwrap();
        cd_size = read_u64_le(&z64, 40).unwrap();
        cd_offset = read_u64_le(&z64, 48).unwrap();
    }

    if entry_count > 100_000 || cd_size > 64 * 1024 * 1024 || cd_offset.saturating_add(cd_size) > file_len {
        return Err(invalid("ZIP 清单无效或超出大小限制"));
    }
    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| StoreError::Invalid(format!("无法读取 ZIP 中央目录：{e}")))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)
        .map_err(|e| StoreError::Invalid(format!("无法读取 ZIP 中央目录：{e}")))?;

    let mut entries = Vec::with_capacity(entry_count as usize);
    let mut off = 0usize;
    let mut total_uncompressed = 0u64;
    for _ in 0..entry_count {
        if off + 46 > cd.len() || read_u32_le(&cd, off) != Some(0x0201_4b50) {
            return Err(invalid("ZIP 清单无效或含符号链接"));
        }
        let version_made = read_u16_le(&cd, off + 4).unwrap();
        let flags = read_u16_le(&cd, off + 8).unwrap();
        let method = read_u16_le(&cd, off + 10).unwrap();
        let crc32 = read_u32_le(&cd, off + 16).unwrap();
        let mut comp_size = u64::from(read_u32_le(&cd, off + 20).unwrap());
        let mut uncomp_size = u64::from(read_u32_le(&cd, off + 24).unwrap());
        let name_len = read_u16_le(&cd, off + 28).unwrap() as usize;
        let extra_len = read_u16_le(&cd, off + 30).unwrap() as usize;
        let comment_len = read_u16_le(&cd, off + 32).unwrap() as usize;
        let ext_attrs = read_u32_le(&cd, off + 38).unwrap();
        let mut local_offset = u64::from(read_u32_le(&cd, off + 42).unwrap());

        if flags & 0x0001 != 0 {
            return Err(invalid("不支持加密的 ZIP 文件"));
        }
        let name_end = off + 46 + name_len;
        let extra_end = name_end + extra_len;
        let next_off = extra_end + comment_len;
        if next_off > cd.len() {
            return Err(invalid("ZIP 清单无效或含符号链接"));
        }
        let name = std::str::from_utf8(&cd[off + 46..name_end])
            .map_err(|_| invalid("ZIP 文件名须使用 UTF-8 编码"))?;

        // Unix 文件类型检查：拒绝符号链接与特殊设备文件
        if (version_made >> 8) == 3 {
            let mode_type = (ext_attrs >> 16) & 0o170000;
            if mode_type == 0o120000 || (mode_type != 0 && mode_type != 0o100000 && mode_type != 0o040000) {
                return Err(invalid("ZIP 清单无效或含符号链接"));
            }
        }

        // 解析 ZIP64 扩展字段
        if uncomp_size == 0xFFFF_FFFF || comp_size == 0xFFFF_FFFF || local_offset == 0xFFFF_FFFF {
            let extra = &cd[name_end..extra_end];
            let mut p = 0usize;
            while p + 4 <= extra.len() {
                let tag = read_u16_le(extra, p).unwrap();
                let sz = read_u16_le(extra, p + 2).unwrap() as usize;
                let data = extra.get(p + 4..p + 4 + sz).ok_or_else(|| invalid("ZIP64 扩展无效"))?;
                if tag == 0x0001 {
                    let mut q = 0usize;
                    if uncomp_size == 0xFFFF_FFFF {
                        uncomp_size = read_u64_le(data, q).ok_or_else(|| invalid("ZIP64 扩展无效"))?;
                        q += 8;
                    }
                    if comp_size == 0xFFFF_FFFF {
                        comp_size = read_u64_le(data, q).ok_or_else(|| invalid("ZIP64 扩展无效"))?;
                        q += 8;
                    }
                    if local_offset == 0xFFFF_FFFF {
                        local_offset = read_u64_le(data, q).ok_or_else(|| invalid("ZIP64 扩展无效"))?;
                    }
                    break;
                }
                p += 4 + sz;
            }
        }

        if name.contains('\\')
            || name.contains('\0')
            || Path::new(name)
                .components()
                .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(invalid("ZIP 清单含无效相对路径"));
        }
        let rel: PathBuf = Path::new(name)
            .components()
            .filter_map(|c| match c {
                Component::Normal(seg) => Some(seg),
                _ => None,
            })
            .collect();
        let is_dir = name.ends_with('/')
            || ((version_made >> 8) == 3 && ((ext_attrs >> 16) & 0o170000) == 0o040000)
            || ((version_made >> 8) == 0 && (ext_attrs & 0x10) != 0);
        if !is_dir && !matches!(method, 0 | 8) {
            return Err(StoreError::Invalid(format!("ZIP 含不支持的压缩方式：{method}")));
        }
        total_uncompressed = total_uncompressed
            .checked_add(uncomp_size)
            .ok_or_else(|| invalid("ZIP 解压大小溢出"))?;
        if total_uncompressed > 8u64 * 1024 * 1024 * 1024 {
            return Err(invalid("ZIP 解压总大小超过限制（8 GiB）"));
        }
        entries.push(ZipEntry {
            rel,
            is_dir,
            method,
            crc32,
            compressed_size: comp_size,
            uncompressed_size: uncomp_size,
            local_offset,
        });
        off = next_off;
    }
    Ok(entries)
}

fn extract_zip_entries(file: &mut File, entries: &[ZipEntry], dest: &Path) -> Result<(), StoreError> {
    let invalid = |msg: &str| StoreError::Invalid(msg.into());
    for entry in entries {
        if entry.rel.as_os_str().is_empty() {
            continue;
        }
        let target = dest.join(&entry.rel);
        if entry.is_dir {
            fs::create_dir_all(&target).map_err(|e| io_err(&target, e))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
        }
        file.seek(SeekFrom::Start(entry.local_offset))
            .map_err(|e| StoreError::Invalid(format!("ZIP 本地文件头定位失败：{e}")))?;
        let mut lfh = [0u8; 30];
        file.read_exact(&mut lfh)
            .map_err(|_| invalid("ZIP 本地文件头损坏"))?;
        if read_u32_le(&lfh, 0) != Some(0x0403_4b50) {
            return Err(invalid("ZIP 本地文件头损坏"));
        }
        let local_name_len = u64::from(read_u16_le(&lfh, 26).unwrap());
        let local_extra_len = u64::from(read_u16_le(&lfh, 28).unwrap());
        file.seek(SeekFrom::Current((local_name_len + local_extra_len) as i64))
            .map_err(|_| invalid("ZIP 数据区定位失败"))?;

        let mut out = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&target)
            .map_err(|e| io_err(&target, e))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut written = 0u64;
        let mut buf = [0u8; 32 * 1024];

        let limited = file.take(entry.compressed_size);
        let mut reader: Box<dyn Read> = match entry.method {
            0 => Box::new(limited),
            8 => Box::new(flate2::read::DeflateDecoder::new(limited)),
            _ => return Err(invalid("ZIP 含不支持的压缩方式")),
        };
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| StoreError::Invalid(format!("ZIP 解压失败：{e}")))?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > entry.uncompressed_size {
                return Err(invalid("ZIP 条目解压长度超出清单声明"));
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(|e| io_err(&target, e))?;
        }
        if written != entry.uncompressed_size || hasher.finalize() != entry.crc32 {
            return Err(invalid("ZIP 内容校验失败（CRC32 或长度不匹配）"));
        }
    }
    Ok(())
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
    let mut zip_file = File::open(&zip).map_err(|e| io_err(&zip, e))?;
    let entries = parse_zip_entries(&mut zip_file)?;

    let mut batch = FileBatch::open(store)?;
    let mat_id = new_id(Kind::Material);
    let dest = snapshots_dir(store, &mat_id);
    let rel = dest.strip_prefix(store.root()).unwrap();
    batch.resolve(rel)?;
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    fs::create_dir(&dest).map_err(|e| io_err(&dest, e))?;
    let imported = (|| {
        extract_zip_entries(&mut zip_file, &entries, &dest)?;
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
            crate::remove_dir_all_force(&dest).map_err(|cleanup| io_err(&dest, cleanup))?;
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
        crate::testutil::write_zip_from_dir(&zip_src, &zip_file).unwrap();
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

    #[test]
    fn zip_import_rejects_symlinks_traversal_backslashes_and_crc_mismatch() {
        let dir = tmpdir("m3-zip-security");
        let (space, _) = Store::init_space(dir.join("space"), "空间").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();

        let symlink_zip = dir.join("symlink.zip");
        crate::testutil::write_zip_entries(&symlink_zip, &[("link.txt", b"target", 0o120777 << 16)])
            .unwrap();
        assert!(import_zip_material(&store, &mut db, &symlink_zip).is_err());

        for (name, entry) in [
            ("traversal.zip", "../escape.txt"),
            ("backslash.zip", r"sub\escape.txt"),
            ("absolute.zip", "/etc/passwd"),
        ] {
            let p = dir.join(name);
            crate::testutil::write_zip_entries(&p, &[(entry, b"bad", 0o100644 << 16)]).unwrap();
            assert!(import_zip_material(&store, &mut db, &p).is_err(), "{name}");
        }

        let bad_crc = dir.join("bad_crc.zip");
        crate::testutil::write_zip_entries(&bad_crc, &[("ok.txt", b"hello world", 0o100644 << 16)])
            .unwrap();
        let mut bytes = fs::read(&bad_crc).unwrap();
        // Flip one byte in stored file payload right after local file header (30 + 6 = 36).
        bytes[36] ^= 0xff;
        fs::write(&bad_crc, &bytes).unwrap();
        assert!(import_zip_material(&store, &mut db, &bad_crc).is_err());
        assert!(db.materials.is_empty());
    }
}
