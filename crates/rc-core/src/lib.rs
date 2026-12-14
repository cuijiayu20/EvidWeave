//! rc-core：研究平台的纯逻辑层（设计.md §4、§9.4）。
//!
//! 不依赖界面。实体、links、推导规则、存储、指纹都能在没有窗口时测试，
//! rc-cli 和 rc-app 共用这一层。

pub mod card_library;
pub mod history;
pub mod derive;
pub mod comparison;
pub mod evidence;
pub mod evolution;
pub use comparison::Comparison;
pub use evidence::{Observation, Prediction, RunContext};
pub use evolution::Revision;
pub mod export;
pub mod fingerprint;
pub mod issues;
pub mod research;
pub mod workbench;
pub mod links;
pub mod map_rules;
pub mod materials;
pub mod model;
pub mod notebook;
mod project_guide;
pub mod store;
pub mod studio;
pub mod submission;
pub mod validate;
pub mod version_numbers;
pub mod workspace;

pub use links::{ImplRole, Layer, Link, LinkError, LinkSet, PredictionState, Role, RunRole};
pub use model::*;
pub use store::{Db, Issue, Level, Store, StoreError, Tabled};

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 磁盘格式版本。改了实体结构就加一，并在 store 里写迁移。
pub const SCHEMA_VERSION: u32 = 2;

/// 毫秒时间戳。
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn civil_datetime_from_secs(secs: i64) -> (i64, u64, u64, i64, i64, i64) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m, d, hour, minute, second)
}

/// 将毫秒时间戳格式化为人类可读的本地时间（UTC+8，无外部 chrono 依赖）。
pub fn format_timestamp_ms(ms: i64) -> String {
    if ms <= 0 {
        return "未记录时间".into();
    }
    let (year, m, d, hour, minute, _) = civil_datetime_from_secs(ms / 1000 + 8 * 3600);
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
}

/// 将毫秒时间戳格式化为跨平台 UTC 文件名时间戳（例如 `2026-12-13_11-30-05Z`）。
pub fn format_utc_filename_stamp(ms: i64) -> String {
    let (year, m, d, hour, minute, second) = civil_datetime_from_secs(ms / 1000);
    format!("{year:04}-{m:02}-{d:02}_{hour:02}-{minute:02}-{second:02}Z")
}

/// 跨平台删除目录树：在 Windows 上先清除只读文件属性，避免因只读快照导致删除失败。
pub fn remove_dir_all_force(path: &std::path::Path) -> std::io::Result<()> {
    fn clear_readonly(dir: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.permissions().readonly() {
                let mut perms = meta.permissions();
                perms.set_readonly(false);
                let _ = std::fs::set_permissions(&p, perms);
            }
            if meta.is_dir() && !meta.is_symlink() {
                clear_readonly(&p);
            }
        }
    }
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.permissions().readonly() {
            let mut perms = meta.permissions();
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
        if meta.is_dir() && !meta.is_symlink() {
            clear_readonly(path);
        }
    }
    std::fs::remove_dir_all(path)
}

/// 生成新 ID：`<前缀>_<10 位 hex>`。时间、进程号和计数器混合后取 blake3，
/// 同一进程内不会重复，多进程同时写也基本不会撞。
pub fn new_id(kind: Kind) -> Id {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut h = blake3::Hasher::new();
    h.update(&nanos.to_le_bytes());
    h.update(&std::process::id().to_le_bytes());
    h.update(&n.to_le_bytes());
    let hex = h.finalize().to_hex();
    format!("{}_{}", kind.prefix(), &hex[..10])
}

#[cfg(any(test, feature = "test-utils"))]
pub mod testutil {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    /// 每次调用给一个新的空临时目录。
    pub fn tmpdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rc-test-{}-{}", name, crate::new_id(crate::Kind::Space)));
        let _ = crate::remove_dir_all_force(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 跨平台纯 Rust 创建标准 ZIP 文件（供测试使用，不依赖外部 `zip` 命令）。
    pub fn write_zip_entries(zip_path: &Path, entries: &[(&str, &[u8], u32)]) -> std::io::Result<()> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for &(name, data, external_attrs) in entries {
            let name_bytes = name.as_bytes();
            let crc = crc32fast::hash(data);
            let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(data)?;
            let compressed = enc.finish()?;
            let (method, body) = if compressed.len() < data.len() {
                (8u16, compressed)
            } else {
                (0u16, data.to_vec())
            };
            let local_offset = out.len() as u32;
            // Local file header
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // mod time
            out.extend_from_slice(&0u16.to_le_bytes()); // mod date
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&body);

            // Central directory header
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&((3u16 << 8) | 20u16).to_le_bytes()); // Unix + 2.0
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(body.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra len
            central.extend_from_slice(&0u16.to_le_bytes()); // comment len
            central.extend_from_slice(&0u16.to_le_bytes()); // disk number
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            central.extend_from_slice(&external_attrs.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);
        // End of central directory
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(zip_path, out)
    }

    /// 递归打包目录为标准 ZIP 文件（供测试使用）。
    pub fn write_zip_from_dir(src_dir: &Path, zip_path: &Path) -> std::io::Result<()> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> std::io::Result<()> {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let p = entry.path();
                if entry.file_type()?.is_dir() {
                    walk(root, &p, out)?;
                } else if entry.file_type()?.is_file() {
                    let rel = p
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.push((rel, std::fs::read(&p)?));
                }
            }
            Ok(())
        }
        let mut owned = Vec::new();
        walk(src_dir, src_dir, &mut owned)?;
        owned.sort_by(|a, b| a.0.cmp(&b.0));
        let refs: Vec<(&str, &[u8], u32)> = owned
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice(), 0o100644u32 << 16))
            .collect();
        write_zip_entries(zip_path, &refs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_id_has_prefix_and_is_unique() {
        let a = new_id(Kind::Card);
        let b = new_id(Kind::Card);
        assert!(a.starts_with("card_"));
        assert_ne!(a, b);
        assert_eq!(Kind::of_id(&a), Some(Kind::Card));
    }
}
