//! 版本指纹（D3）：commit + diff + 规范化参数 → blake3。
//!
//! 规范化：对象键排序（serde_json 默认 Map 就是 BTreeMap）、整数值的浮点数
//! 写成整数、去掉 seed 类键（只改 seed 不算新版本）。

use serde_json::{Map, Value};

/// 不参与指纹的参数键。
pub const SEED_KEYS: &[&str] = &["seed", "random_seed", "rng_seed"];

/// 规范化参数：去 seed 键、数值统一写法，递归处理。
pub fn canonical_params(params: &Value) -> Value {
    canon(params, true)
}

fn canon(v: &Value, top: bool) -> Value {
    match v {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                if top && SEED_KEYS.contains(&k.as_str()) {
                    continue;
                }
                out.insert(k.clone(), canon(v, false));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| canon(x, false)).collect()),
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if n.is_f64() && f.fract() == 0.0 && f.abs() < 9.0e15 {
                    return Value::from(f as i64);
                }
            }
            v.clone()
        }
        _ => v.clone(),
    }
}

/// 计算指纹，返回 16 位 hex。dirty 但没有 diff_hash 时也照算，但版本会被标为不可复现。
pub fn fingerprint(commit: &str, diff_hash: Option<&str>, params: &Value) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"rc-fp-v1\0");
    h.update(commit.trim().as_bytes());
    h.update(b"\0");
    h.update(diff_hash.unwrap_or("").as_bytes());
    h.update(b"\0");
    h.update(canonical_params(params).to_string().as_bytes());
    h.finalize().to_hex()[..16].to_string()
}

/// 文件内容 hash（材料快照、产物）。
pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex()[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seed_does_not_change_fingerprint() {
        let a = fingerprint("abc", None, &json!({"lr": 0.001, "seed": 1}));
        let b = fingerprint("abc", None, &json!({"seed": 7, "lr": 0.001}));
        assert_eq!(a, b);
    }

    #[test]
    fn param_and_diff_change_fingerprint() {
        let base = fingerprint("abc", None, &json!({"lr": 0.001}));
        assert_ne!(base, fingerprint("abc", None, &json!({"lr": 0.002})));
        assert_ne!(base, fingerprint("abc", Some("d1"), &json!({"lr": 0.001})));
        assert_ne!(base, fingerprint("abd", None, &json!({"lr": 0.001})));
    }

    #[test]
    fn number_forms_are_unified() {
        assert_eq!(
            fingerprint("c", None, &json!({"layers": 12.0})),
            fingerprint("c", None, &json!({"layers": 12}))
        );
        // 嵌套里的 seed 不删：它可能是数据切分参数，不是训练随机种子。
        assert_ne!(
            fingerprint("c", None, &json!({"data": {"seed": 1}})),
            fingerprint("c", None, &json!({"data": {"seed": 2}}))
        );
    }
}
