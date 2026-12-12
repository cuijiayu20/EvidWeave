//! Readable labels for both project trees. Never rename a stored record while reading it.
pub(crate) use rc_core::map_rules::{check_map_title, has_parent};
use rc_core::{Db, MethodMap, ModelVersion};
use std::collections::{BTreeMap, BTreeSet};

fn clean(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Use the research action in navigation. The original symbol remains in source details.
pub(crate) fn component_name(raw: &str) -> String {
    let text = clean(raw);
    let symbol = text.trim_end_matches("()");
    let name = match symbol {
        "infer" | "predict" | "inference" => "生成预测结果",
        "make_models" | "build_model" | "load_model" => "准备模型",
        "flatten" => "展平特征",
        "decode" => "解码预测结果",
        "original_xyxy" => "还原原图中的检测框",
        "forward" => "前向计算",
        "preprocess" => "处理输入",
        "postprocess" => "整理输出",
        "evaluate" => "评测结果",
        "train" => "训练模型",
        "encode" => "提取特征",
        _ if text.ends_with("()") || text.ends_with(".py") || text.starts_with("lin_") => "实现步骤",
        _ if text.is_empty() => "待命名组件",
        _ if text.chars().all(char::is_numeric) => return format!("组件 {text}"),
        _ => return text,
    };
    name.to_owned()
}

pub(crate) fn version_short(db: &Db, id: &str) -> String {
    version_caption(db, id)
}

fn numbered(db: &Db, map: &MethodMap, base: &str, template: bool) -> String {
    let mut total = 0;
    let mut ordinal = 1;
    for m in db.method_maps.values() {
        let matches = if template {
            is_template(&m.title)
        } else {
            clean(&m.title) == base
        };
        if matches {
            total += 1;
            if (m.created_at, &m.id) < (map.created_at, &map.id) {
                ordinal += 1;
            }
        }
    }
    if total > 1 || template { format!("{base} · {ordinal:02}") } else { base.to_owned() }
}

fn is_template(title: &str) -> bool {
    let name = title.trim();
    let stem = name.split_once(" · ").filter(|(_, suffix)| suffix.chars().all(char::is_numeric))
        .map_or(name, |(stem, _)| stem);
    !name.chars().any(char::is_alphabetic) || matches!(stem, "新检索流程图" | "新流程图"
        | "新架构图" | "新架构与流程图" | "未命名" | "新建方法图" | "新方法图"
        | "架构图草稿" | "流程图草稿" | "架构＋流程草稿" | "方法流程草稿")
}

pub(crate) fn map_title(db: &Db, map: &MethodMap) -> String {
    if is_template(&map.title) {
        return numbered(db, map, "方法流程草稿", true);
    }
    numbered(db, map, &clean(&map.title), false)
}

pub(crate) fn baseline_title(db: &Db, id: &str) -> String {
    let Some(b) = db.baselines.get(id) else { return "缺少模型记录".into() };
    let raw = clean(&b.name);
    let base = if raw.is_empty() {
        "未命名模型".into()
    } else if raw.chars().all(char::is_numeric) {
        format!("模型 {raw}")
    } else { raw.clone() };
    let mut same: Vec<_> = db.baselines.values().filter(|x| clean(&x.name) == raw).collect();
    if same.len() < 2 { return base; }
    same.sort_by_key(|x| (x.created_at, &x.id));
    let index = same.iter().position(|x| x.id == id).unwrap_or_default() + 1;
    format!("{base} · {index:02}")
}

fn label_body<'a>(model: &str, label: &'a str) -> &'a str {
    let label = label.trim();
    if label == model { return ""; }
    if let Some(rest) = label.strip_prefix(model).filter(|rest| rest.starts_with(' ')) {
        return rest.trim_start_matches([' ', '·', '+']);
    }
    if let Some((part, rest)) = label.split_once(" · ") {
        if model.split_whitespace().last() == Some(part) { return rest.trim(); }
    }
    label
}

fn split_number(label: &str) -> Option<(u64, &str)> {
    let body = label.strip_prefix(['v', 'V'])?;
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let (head, rest) = body.split_at(digits);
    let n = head.parse::<u32>().ok()?;
    Some((u64::from(n), rest.trim_start_matches([' ', '·', '-', '：', ':'])))
}

fn initial(db: &Db, version: &ModelVersion) -> bool {
    let Some(model) = version.baseline_id.as_ref().and_then(|id| db.baselines.get(id)) else {
        return false;
    };
    model.root_version_id.as_ref().map_or(version.parent_id.is_none(), |id| *id == version.id)
}

pub(crate) fn is_model_root(db: &Db, id: &str) -> bool {
    db.versions.get(id).is_some_and(|v| initial(db, v))
}

fn description(label: &str) -> &str {
    let detail = split_number(label).map_or(label, |(_, rest)| rest);
    match detail {
        "基线" | "原模型" | "初始版本" | "基线初版" | "（基线）" | "新派生版本"
        | "新版本" | "未命名版本" | "界面派生版本" => "",
        _ => detail,
    }
}

/// Keep the original model's short description separate from its name.
pub(crate) fn model_note(db: &Db, id: &str) -> String {
    let root = db.versions.get(id).filter(|v| initial(db, v)).or_else(|| {
        let model = db.baselines.get(id)?;
        model.root_version_id.as_ref().and_then(|root| db.versions.get(root))
            .or_else(|| db.versions.values()
                .filter(|v| v.baseline_id.as_deref() == Some(id) && initial(db, v))
                .min_by_key(|v| (v.created_at, &v.id)))
    });
    let Some(v) = root else { return String::new() };
    let Some(model) = v.baseline_id.as_ref().and_then(|bid| db.baselines.get(bid)) else {
        return String::new();
    };
    let label = label_body(&model.name, v.label.as_deref().unwrap_or_default());
    let detail = description(label);
    let detail = detail.strip_prefix("基线 · ").or_else(|| detail.strip_prefix("原模型 · ")).unwrap_or(detail);
    if detail.chars().all(char::is_numeric) { String::new() } else { clean(detail) }
}

// The stored root is the model. Keep explicit numbers on derived versions,
// including gaps, and assign missing labels in parent-first creation order.
pub(super) fn numbers<'a>(db: &'a Db, model: &str) -> BTreeMap<&'a str, u64> {
    let name = db.baselines.get(model).map_or("", |b| b.name.as_str());
    let mut versions: Vec<_> = db.versions.values()
        .filter(|v| v.baseline_id.as_deref() == Some(model) && !initial(db, v))
        .collect();
    versions.sort_by_key(|v| (v.created_at, &v.id));
    let mut reserved = BTreeSet::new();
    let mut explicit = BTreeMap::new();
    for v in &versions {
        let body = label_body(name, v.label.as_deref().unwrap_or_default());
        if let Some((n, _)) = split_number(body) {
            if n > 0 && reserved.insert(n) {
                explicit.insert(v.id.as_str(), n);
            }
        }
    }
    let mut pending = BTreeSet::new();
    let mut children = BTreeMap::<&str, Vec<usize>>::new();
    for (i, v) in versions.iter().enumerate() {
        if let Some(p) = v.parent_id.as_deref().and_then(|id| db.versions.get(id))
            .filter(|p| p.baseline_id == v.baseline_id && !initial(db, p)) {
            children.entry(&p.id).or_default().push(i);
        } else {
            pending.insert(i);
        }
    }
    let mut assigned = BTreeMap::new();
    let mut next = 1;
    // Fall back to the oldest unseen entry if a legacy parent chain cycles.
    let mut remaining = 0..versions.len();
    while let Some(i) = pending.pop_first().or_else(|| {
        remaining.find(|&i| !assigned.contains_key(versions[i].id.as_str()))
    }) {
        let id = versions[i].id.as_str();
        if assigned.contains_key(id) { continue; }
        let n = explicit.get(id).copied().unwrap_or_else(|| {
            while reserved.contains(&next) { next += 1; }
            next
        });
        assigned.insert(id, n);
        next = next.max(n + 1);
        if let Some(branch) = children.remove(id) {
            pending.extend(branch);
        }
    }
    assigned
}

pub(super) fn next_version(db: &Db, model: &str) -> String {
    let n = numbers(db, model).values().max().copied().unwrap_or_default() + 1;
    format!("v{n}")
}

pub(super) fn version_label_for_save(
    db: &Db, model: &str, editing: Option<&str>, input: &str,
) -> Result<String, &'static str> {
    if editing.is_some_and(|id| is_model_root(db, id)) {
        if split_number(input.trim()).is_some() {
            return Err("原模型没有版本号，请填写模型说明。");
        }
        return Ok(clean(input));
    }
    let number = match editing {
        Some(id) => format!("v{}", numbers(db, model).get(id).ok_or("请选择当前模型的版本。")?),
        None => next_version(db, model),
    };
    let name = db.baselines.get(model).map_or("", |b| b.name.as_str());
    let body = label_body(name, input.trim());
    let detail = match split_number(body) {
        Some((n, rest)) if format!("v{n}") == number => rest,
        Some(_) => return Err("版本号由系统自动分配，请只填写改动名称。"),
        None => body,
    };
    Ok(if detail.is_empty() { number } else { format!("{number} · {detail}") })
}

pub(crate) fn version_caption(db: &Db, id: &str) -> String {
    let Some(v) = db.versions.get(id) else { return "版本记录缺失".into() };
    let model = v.baseline_id.as_ref().and_then(|bid| db.baselines.get(bid));
    let name = model.map_or("", |m| m.name.as_str());
    let label = label_body(name, v.label.as_deref().unwrap_or_default());
    if initial(db, v) { return "原模型".to_owned(); }
    let Some(n) = model.and_then(|m| numbers(db, &m.id).get(id).copied()) else {
        return if label.is_empty() { "待归属".to_owned() } else { format!("待归属 · {}", clean(label)) };
    };
    let head = format!("v{n}");
    let detail = description(label);
    if let Some(k) = detail.trim_start_matches('（').strip_prefix("top_k=")
        .and_then(|s| s.split([' ', '）']).next()?.parse::<u32>().ok()) {
        return format!("{head} · 检索前 {k} 个候选");
    }
    if detail.is_empty() { head } else { format!("{head} · {}", clean(detail)) }
}

pub(crate) fn version_title(db: &Db, id: &str) -> String {
    if is_model_root(db, id) || super::evaluation_tools::is_tool(db, id) {
        if let Some(model) = rc_core::derive::baseline_of_version(db, id) {
            return baseline_title(db, &model.id);
        }
    }
    let caption = version_caption(db, id);
    if let Some(model) = rc_core::derive::baseline_of_version(db, id) {
        format!("{} · {caption}", baseline_title(db, &model.id))
    } else {
        caption
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn home45_legacy_labels_are_distinct_and_do_not_rewrite_data() {
        let root = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(root.path(), "树").unwrap();
        let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut a = db.method_maps.values().next().unwrap().clone();
        a.title = "新检索流程图".into();
        a.id = "mm_earlier".into();
        a.created_at = 1;
        let mut b = a.clone();
        b.id = "mm_later".into();
        b.created_at = 2;
        db.put(b.clone());
        db.put(a.clone());
        assert_eq!(map_title(&db, &a), "方法流程草稿 · 01");
        assert_eq!(map_title(&db, &b), "方法流程草稿 · 02");
        assert_eq!(db.method_maps[&b.id].title,"新检索流程图");
        for id in ["mv_a1", "mv_a2"] {
            db.versions.get_mut(id).unwrap().label = Some("新派生版本".into());
        }
        assert_ne!(version_title(&db,"mv_a1"),version_title(&db,"mv_a2"));
        assert!(!version_title(&db,"mv_a1").contains("新派生版本"));
    }

    #[test]
    fn version49_model_root_owns_the_description_but_never_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(dir.path(), "树").unwrap();
        let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        assert_eq!(model_note(&db, "mv_a0"), "");
        db.baselines.get_mut("bl_dense").unwrap().name = "模型 · D".into();
        db.versions.get_mut("mv_a0").unwrap().label = Some("D · 第 4 轮".into());
        db.baselines.get_mut("bl_hybrid").unwrap().root_version_id = None;
        db.versions.get_mut("mv_b0").unwrap().label = Some("v1".into());
        db.versions.get_mut("mv_b1").unwrap().label = Some("v4".into());
        db.versions.get_mut("mv_a1").unwrap().label = Some("v1 · q".into());
        let before = db.versions.clone();
        assert!(is_model_root(&db, "mv_a0"));
        assert!(is_model_root(&db, "mv_b0"));
        assert!(!is_model_root(&db, "mv_a1"));
        assert_eq!(model_note(&db, "mv_a0"), "第 4 轮");
        assert_eq!(model_note(&db, "bl_dense"), "第 4 轮");
        assert_eq!(version_title(&db, "mv_a0"), "模型 · D");
        assert_eq!(version_caption(&db, "mv_a0"), "原模型");
        assert!(!numbers(&db, "bl_dense").contains_key("mv_a0"));
        assert_eq!(version_short(&db, "mv_a1"), "v1 · q");
        assert_eq!(version_short(&db, "mv_b1"), "v4");
        assert_eq!(next_version(&db, "bl_hybrid"), "v5");
        assert_eq!(version_label_for_save(&db, "bl_hybrid", None, "重排").unwrap(), "v5 · 重排");
        assert_eq!(db.versions, before);
    }

    #[test]
    fn version49_first_derivation_starts_at_one_and_legacy_derivations_follow() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(dir.path(), "树").unwrap();
        let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        db.versions.remove("mv_b1");
        assert_eq!(next_version(&db, "bl_hybrid"), "v1");
        for id in ["mv_a1", "mv_a2", "mv_a2_abl"] {
            db.versions.get_mut(id).unwrap().label = Some("新派生版本".into());
        }
        assert_eq!(version_short(&db, "mv_a1"), "v1");
        assert_eq!(version_short(&db, "mv_a2"), "v2");
        assert_eq!(version_short(&db, "mv_a2_abl"), "v3");
        assert_eq!(next_version(&db, "bl_dense"), "v4");
    }
}
