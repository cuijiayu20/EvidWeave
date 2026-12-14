//! Read-only version highlights. Missing values are gaps in provenance, not deletions.
use crate::{Db, StructureSnapshot};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
type Rows = Vec<(String, String)>;

fn value(v: Option<&Value>) -> String {
    match v {
        None => "未记录".to_owned(),
        Some(Value::Null) => "未记录".into(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}
fn parameters(out: &mut Rows, key: &str, old: Option<&Value>, new: Option<&Value>) {
    if old == new {
        return;
    }
    let obj = |v: Option<&Value>| matches!(v, Some(Value::Object(_)));
    let absent = |v: Option<&Value>| matches!(v, None | Some(Value::Null));
    if (obj(old) && (obj(new) || absent(new))) || (obj(new) && absent(old)) {
        let a = old.and_then(Value::as_object);
        let b = new.and_then(Value::as_object);
        for name in a
            .into_iter()
            .chain(b)
            .flat_map(|m| m.keys())
            .collect::<BTreeSet<_>>()
        {
            let path = if key.is_empty() {
                name.clone()
            } else {
                format!("{key}.{name}")
            };
            parameters(
                out,
                &path,
                a.and_then(|m| m.get(name)),
                b.and_then(|m| m.get(name)),
            );
        }
        return;
    }
    let key = if key.is_empty() { "版本参数" } else { key };
    let tag = if absent(old) || absent(new) {
        "缺记录"
    } else if key.ends_with("本版说明") {
        "说明"
    } else {
        "参数"
    };
    out.push((
        tag.into(),
        format!("{key}　{} → {}", value(old), value(new)),
    ));
}

/// Compare declared and observed values without guessing unrecorded values.
pub fn run_changes(version: &crate::ModelVersion, run: &crate::Run) -> Rows {
    let mut rows = Vec::new();
    if let Some(code) = &run.recorded_code {
        if let Some(reason) = code.warning(version) {
            rows.push(("待核对".into(), format!("{reason} · {} → {}", version.commit, code.commit)));
        }
    }
    parameters(&mut rows, "", Some(&version.params), Some(&run.params));
    rows
}

fn component_map(s: &StructureSnapshot) -> BTreeMap<&str, &crate::BaselineComponent> {
    s.components
        .iter()
        .map(|c| (c.lineage_id.as_str(), c))
        .collect()
}
pub fn version_changes(db: &Db, id: &str) -> Rows {
    let mut rows = Vec::new();
    let Some(v) = db.versions.get(id) else {
        return rows;
    };
    let Some(parent) = &v.parent_id else {
        return rows;
    };
    let Some(base) = db.versions.get(parent) else {
        return vec![("待核对".into(), "找不到父版记录".into())];
    };
    let Some(diff) = crate::derive::version_diff(db, id, None) else {
        return rows;
    };
    let mut params = Vec::new();
    let mut notes = Vec::new();
    let mut wiring = Vec::new();
    if let (Some(bs), Some(ts)) = (db.snapshot_of_version(parent), db.snapshot_of_version(id)) {
        let a = component_map(bs);
        let b = component_map(ts);
        if !a.is_empty() && !b.is_empty() && !a.keys().any(|k| b.contains_key(k)) {
            rows.push((
                "待核对".into(),
                "两版快照没有可匹配的组件，无法确认增删。".into(),
            ));
        } else {
            for key in &diff.added_lineages {
                if let Some(c) = b.get(key.as_str()) {
                    rows.push(("新增".into(), c.title.clone()));
                }
            }
            for (key, _) in &diff.removed_lineages {
                if let Some(c) = a.get(key.as_str()) {
                    rows.push(("移除".into(), c.title.clone()));
                }
            }
            for (key, right) in &b {
                let Some(left) = a.get(key) else { continue };
                let name = &right.title;
                let mut edits = Vec::new();
                if left.title != right.title {
                    edits.push(format!("名称从「{}」改为「{name}」", left.title));
                }
                if left.component_type != right.component_type {
                    edits.push(format!(
                        "类型 {} → {}",
                        left.component_type.as_deref().unwrap_or("未记录"),
                        right.component_type.as_deref().unwrap_or("未记录")
                    ));
                }
                if left.parent_lineage_id != right.parent_lineage_id {
                    let from = left
                        .parent_lineage_id
                        .as_deref()
                        .and_then(|k| a.get(k))
                        .map_or("顶层", |c| c.title.as_str());
                    let to = right
                        .parent_lineage_id
                        .as_deref()
                        .and_then(|k| b.get(k))
                        .map_or("顶层", |c| c.title.as_str());
                    edits.push(format!("所属模块 {from} → {to}"));
                }
                if left.code_ref != right.code_ref {
                    let location = |r: &Option<crate::CodeRef>| {
                        r.as_ref()
                            .map(|v| {
                                format!(
                                    "{} @ {} · {}:{} {}",
                                    v.repo, v.commit, v.file, v.line, v.symbol
                                )
                            })
                            .unwrap_or_else(|| "未记录".to_string())
                    };
                    edits.push(format!(
                        "源码 {} → {}",
                        location(&left.code_ref),
                        location(&right.code_ref)
                    ));
                }
                if left.ports != right.ports {
                    let ports = |c: &crate::BaselineComponent| {
                        c.ports
                            .iter()
                            .map(|p| {
                                format!(
                                    "{}「{}」",
                                    if p.dir == crate::PortDir::In {
                                        "输入"
                                    } else {
                                        "输出"
                                    },
                                    p.name
                                )
                            })
                            .collect::<BTreeSet<_>>()
                    };
                    let before = ports(left);
                    let after = ports(right);
                    let mut parts = Vec::new();
                    for p in before.difference(&after) {
                        parts.push(format!("移除{p}"));
                    }
                    for p in after.difference(&before) {
                        parts.push(format!("新增{p}"));
                    }
                    if parts.is_empty() {
                        parts.push("端口标识、数量或顺序改变".into());
                    }
                    wiring.push(("接口".into(), format!("{name} · {}", parts.join("，"))));
                }
                for k in left
                    .params
                    .keys()
                    .chain(right.params.keys())
                    .collect::<BTreeSet<_>>()
                {
                    let old = left.params.get(k).map(|s| &s.value);
                    let new = right.params.get(k).map(|s| &s.value);
                    if old == new {
                        continue;
                    }
                    if k == "本版说明" {
                        notes.push((
                            "说明".into(),
                            format!("{name} · {} → {}", value(old), value(new)),
                        ));
                    } else {
                        parameters(&mut params, &format!("{name} · {k}"), old, new);
                    }
                }
                if !edits.is_empty() {
                    rows.push(("修改".into(), format!("{name} · {}", edits.join("，"))));
                }
            }
            if diff.edges_added + diff.edges_removed > 0 {
                rows.push((
                    "连线".into(),
                    format!(
                        "新增 {} 条，移除 {} 条",
                        diff.edges_added, diff.edges_removed
                    ),
                ));
            }
        }
    } else {
        rows.push((
            "待核对".into(),
            "缺少可比的结构快照，暂不能判断组件变化。".into(),
        ));
    }
    parameters(&mut params, "", Some(&base.params), Some(&v.params));
    // Named annotations supplement native values. Never overwrite the captured configuration.
    let extra = |version: &crate::ModelVersion| {
        let mut fields = serde_json::Map::new();
        if let Some(doc) = db
            .project
            .as_ref()
            .and_then(|p| p.studio.documents.get(&version.id))
        {
            for (key, val) in &doc.properties {
                if let Some(name) = key
                    .strip_prefix("参数 · ")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !val.trim().is_empty() && val.trim() != "未记录" {
                        fields.insert(name.to_owned(), Value::String(val.trim().to_owned()));
                    }
                }
            }
        }
        Value::Object(fields)
    };
    parameters(&mut params, "补录", Some(&extra(base)), Some(&extra(v)));
    rows.extend(params);
    rows.extend(wiring);
    rows.extend(notes);
    if rows.is_empty() {
        rows.push(("沿用".into(), "已记录的组件与参数未见变化。".into()));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_changed_nested_parameters_from_missing_values() {
        let mut rows = Vec::new();
        parameters(
            &mut rows,
            "融合层",
            Some(&serde_json::json!({"训练":{"学习率":0.005,"批量":16,"步长":2}})),
            Some(&serde_json::json!({"训练":{"学习率":0.001,"步长":2}})),
        );
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&("参数".into(), "融合层.训练.学习率　0.005 → 0.001".into())));
        assert!(rows.contains(&("缺记录".into(), "融合层.训练.批量　16 → 未记录".into())));
    }
}
