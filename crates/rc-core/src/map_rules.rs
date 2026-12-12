//! Creation and edit rules. Loading old projects must remain lossless.
use crate::{Db, MethodMap};

/// Only existing objects count. Versions can also point back to the map.
pub fn has_parent(db: &Db, map: &MethodMap) -> bool {
    map.version_id.as_ref().is_some_and(|v| db.versions.contains_key(v))
        || db.versions.values().any(|v| v.method_map_id.as_ref() == Some(&map.id))
        || map.baseline_id.as_ref().is_some_and(|b| db.baselines.contains_key(b))
        || map.mappings.iter().any(|m| db.versions.contains_key(&m.version_id))
        || map.solution_ids.iter().any(|id| db.solutions.contains_key(id))
        || map.paper_ids.iter().any(|id| db.papers.contains_key(id))
}

fn compact(title: &str) -> String {
    title.split_whitespace().collect()
}

/// Check a new name, excluding the map being renamed from the duplicate search.
pub fn check_map_title(db: &Db, title: &str, except_id: Option<&str>) -> Result<(), String> {
    let name = compact(title);
    let base = name.trim_end_matches(char::is_numeric);
    if !name.chars().any(char::is_alphabetic)
        || matches!(
            base,
            "未命名" | "未命名图" | "未命名架构图" | "未命名流程图" | "未命名方法图"
                | "架构图" | "流程图" | "方法图" | "架构与流程图"
                | "新图" | "新建图" | "新架构图" | "新方法图" | "新流程图"
                | "新检索流程图" | "新架构与流程图" | "新建架构图" | "新建流程图" | "新建方法图"
        )
    {
        return Err("请写明图中描述的对象和过程，例如「稠密检索器的候选重排流程」。".into());
    }
    if db.method_maps.values().any(|m| {
        Some(m.id.as_str()) != except_id && compact(&m.title) == name
    }) {
        return Err("项目中已有同名图，请在名称中注明模块、用途或版本。".into());
    }
    Ok(())
}
