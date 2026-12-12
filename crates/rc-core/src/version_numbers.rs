//! Display numbers are local to a model. Parent identities and source evidence never depend on labels.
use crate::{Db, ModelVersion};
use std::collections::{BTreeMap, BTreeSet};

pub fn label_body<'a>(model: &str, label: &'a str) -> &'a str {
    let label = label.trim();
    if label == model {
        return "";
    }
    if let Some(rest) = label
        .strip_prefix(model)
        .filter(|rest| rest.starts_with(' '))
    {
        return rest.trim_start_matches([' ', '·', '+']);
    }
    if let Some((part, rest)) = label.split_once(" · ") {
        if model.split_whitespace().last() == Some(part) {
            return rest.trim();
        }
    }
    label
}

/// Treat v1.10 as the tenth revision of v1. Never use a decimal or creation rank.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct Number(u64, u64);
impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)?;
        if self.1 > 0 {
            write!(f, ".{}", self.1)?;
        }
        Ok(())
    }
}

pub fn split_number(label: &str) -> Option<(Number, &str)> {
    let body = label.strip_prefix(['v', 'V'])?;
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let (head, mut rest) = body.split_at(digits);
    let n = head.parse::<u32>().ok()?;
    let mut minor = 0_u32;
    if let Some(tail) = rest.strip_prefix('.') {
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            minor = tail[..digits].parse().ok()?;
            rest = &tail[digits..];
        }
    }
    Some((
        Number(n.into(), minor.into()),
        rest.trim_start_matches([' ', '·', '-', '：', ':']),
    ))
}

pub fn initial(db: &Db, version: &ModelVersion) -> bool {
    let Some(model) = version
        .baseline_id
        .as_ref()
        .and_then(|id| db.baselines.get(id))
    else {
        return false;
    };
    model
        .root_version_id
        .as_ref()
        .map_or(version.parent_id.is_none(), |id| *id == version.id)
}

pub fn is_model_root(db: &Db, id: &str) -> bool {
    db.versions.get(id).is_some_and(|v| initial(db, v))
}

// The stored root is the model. Keep explicit numbers on derived versions,
// including gaps, and assign missing labels in parent-first creation order.
pub fn numbers<'a>(db: &'a Db, model: &str) -> BTreeMap<&'a str, Number> {
    let name = db.baselines.get(model).map_or("", |b| b.name.as_str());
    let mut versions: Vec<_> = db
        .versions
        .values()
        .filter(|v| v.baseline_id.as_deref() == Some(model) && !initial(db, v))
        .collect();
    versions.sort_by_key(|v| (v.created_at, &v.id));
    let mut reserved = BTreeSet::new();
    let mut explicit = BTreeMap::new();
    for v in &versions {
        let body = label_body(name, v.label.as_deref().unwrap_or_default());
        if let Some((n, _)) = split_number(body) {
            if n.0 > 0 && reserved.insert(n) {
                explicit.insert(v.id.as_str(), n);
            }
        }
    }
    let mut pending = BTreeSet::new();
    let mut children = BTreeMap::<&str, Vec<usize>>::new();
    for (i, v) in versions.iter().enumerate() {
        if let Some(p) = v
            .parent_id
            .as_deref()
            .and_then(|id| db.versions.get(id))
            .filter(|p| p.baseline_id == v.baseline_id && !initial(db, p))
        {
            children.entry(&p.id).or_default().push(i);
        } else {
            pending.insert(i);
        }
    }
    let mut assigned = BTreeMap::new();
    let mut next = 1;
    // Fall back to the oldest unseen entry if a legacy parent chain cycles.
    let mut remaining = 0..versions.len();
    while let Some(i) = pending
        .pop_first()
        .or_else(|| remaining.find(|&i| !assigned.contains_key(versions[i].id.as_str())))
    {
        let id = versions[i].id.as_str();
        if assigned.contains_key(id) {
            continue;
        }
        let n = explicit.get(id).copied().unwrap_or_else(|| {
            while reserved.contains(&Number(next, 0)) {
                next += 1;
            }
            Number(next, 0)
        });
        assigned.insert(id, n);
        if n.1 == 0 {
            next = next.max(n.0 + 1);
        }
        if let Some(branch) = children.remove(id) {
            pending.extend(branch);
        }
    }
    assigned
}

pub fn next_version(db: &Db, model: &str) -> String {
    let n = numbers(db, model)
        .values()
        .map(|n| n.0)
        .max()
        .unwrap_or_default()
        + 1;
    format!("v{n}")
}

pub fn next_change(db: &Db, model: &str, parent: &str, tuning: bool) -> String {
    if tuning {
        let assigned = numbers(db, model);
        if let Some(base) = assigned.get(parent) {
            let minor = assigned
                .values()
                .filter(|n| n.0 == base.0)
                .map(|n| n.1)
                .max()
                .unwrap_or(0)
                + 1;
            return format!("v{}.{}", base.0, minor);
        }
    }
    next_version(db, model)
}

pub fn change_label(
    db: &Db,
    model: &str,
    parent: &str,
    tuning: bool,
    input: &str,
) -> Result<String, &'static str> {
    format_label(db, model, next_change(db, model, parent, tuning), input)
}

pub fn format_label(
    db: &Db,
    model: &str,
    number: String,
    input: &str,
) -> Result<String, &'static str> {
    let name = db.baselines.get(model).map_or("", |b| b.name.as_str());
    let body = label_body(name, input.trim());
    let detail = match split_number(body) {
        Some((n, rest)) if format!("v{n}") == number => rest,
        Some(_) => return Err("版本号由系统自动分配，请只填写改动名称。"),
        None => body,
    };
    Ok(if detail.is_empty() {
        number
    } else {
        format!("{number} · {detail}")
    })
}
