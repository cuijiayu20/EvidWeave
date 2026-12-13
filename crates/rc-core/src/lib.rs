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

/// 将毫秒时间戳格式化为人类可读的本地时间（UTC+8，无外部 chrono 依赖）。
pub fn format_timestamp_ms(ms: i64) -> String {
    if ms <= 0 {
        return "未记录时间".into();
    }
    let secs = ms / 1000 + 8 * 3600;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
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
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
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
    use std::path::PathBuf;

    /// 每次调用给一个新的空临时目录。
    pub fn tmpdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rc-test-{}-{}", name, crate::new_id(crate::Kind::Space)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
