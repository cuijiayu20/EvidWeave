//! rc-core：研究平台的纯逻辑层（设计.md §4、§9.4）。
//!
//! 不依赖界面。实体、links、推导规则、存储、指纹都能在没有窗口时测试，
//! rc-cli 和 rc-app 共用这一层。

pub mod derive;
pub mod export;
pub mod fingerprint;
pub mod links;
pub mod materials;
pub mod model;
pub mod prompts;
pub mod store;
pub mod submission;
pub mod validate;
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
