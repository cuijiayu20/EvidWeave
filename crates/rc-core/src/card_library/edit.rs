//! Relation mutations shared by the desktop and command-line clients.
//! UI drafts contain IDs only. A command does not write until History accepts it.
use crate::{
    history::{Change, Command},
    Db, Id, Link, ModelVersion, Role,
};
use std::collections::BTreeSet;

#[derive(Default, Clone, PartialEq)]
pub struct VersionRelations {
    pub parent: Option<Id>,
    pub diagram: Option<Id>,
    pub planned: BTreeSet<Id>,
}

impl VersionRelations {
    pub fn read(db: &Db, version: &ModelVersion) -> Self {
        Self {
            parent: version.parent_id.clone(),
            diagram: version.method_map_id.clone(),
            planned: db
                .links
                .sources(&version.id, Role::Plans)
                .cloned()
                .collect(),
        }
    }
}

pub fn parent_lock(db: &Db, v: &ModelVersion) -> Option<&'static str> {
    let Some(model) = v.baseline_id.as_ref().and_then(|b| db.baselines.get(b)) else {
        return Some("此版本缺少所属模型，暂时无法调整来源。");
    };
    if model.root_version_id.as_ref() == Some(&v.id)
        || (model.root_version_id.is_none() && v.parent_id.is_none())
    {
        return Some("这是模型本身。");
    }
    if db.runs.values().any(|r| r.version_id == v.id) {
        return Some(
            "已有运行引用此版本，保留当时的派生关系。要尝试其他起点，请从对应版本新建改进版。",
        );
    }
    None
}

pub fn valid_parent(db: &Db, child: &ModelVersion, parent: &str) -> bool {
    let Some(owner) = child
        .baseline_id
        .as_ref()
        .and_then(|id| db.baselines.get(id))
    else {
        return false;
    };
    let mut next = parent;
    let mut seen = BTreeSet::new();
    while let Some(v) = db.versions.get(next) {
        if v.id == child.id || v.baseline_id != child.baseline_id || !seen.insert(&v.id) {
            return false;
        }
        match v.parent_id.as_deref() {
            Some(id) => next = id,
            None => {
                return owner
                    .root_version_id
                    .as_ref()
                    .is_none_or(|root| root == &v.id)
            }
        }
    }
    false
}

pub fn has_run(db: &Db, experiment: &str, version: &str) -> bool {
    super::relations::membership(db, version, experiment).is_some_and(|m| !m.roles.is_empty())
}

pub fn edit_version(
    db: &Db,
    id: &str,
    original: &VersionRelations,
    draft: &VersionRelations,
) -> Result<Command, &'static str> {
    let v = db.versions.get(id).ok_or("版本已移除，请重新选择。")?;
    if VersionRelations::read(db, v) != *original {
        return Err("编辑期间关系已改变，请重新打开后核对。");
    }
    let mut changes = vec![];
    let mut updated = v.clone();
    if draft.parent != original.parent {
        if let Some(reason) = parent_lock(db, v) {
            return Err(reason);
        }
        if !draft
            .parent
            .as_deref()
            .is_some_and(|id| valid_parent(db, v, id))
        {
            return Err("请从同一模型选择有效的上一版，不能指向自己或自己的后续版本。");
        }
        updated.parent_id = draft.parent.clone();
    }
    if draft.diagram != original.diagram {
        if draft
            .diagram
            .as_ref()
            .is_some_and(|id| !db.method_maps.contains_key(id))
        {
            return Err("所选方法流程已移除，请重新选择。");
        }
        updated.method_map_id = draft.diagram.clone();
        if let Some(old) = original
            .diagram
            .as_ref()
            .and_then(|id| db.method_maps.get(id))
        {
            let mut preview = db.clone();
            preview.put(updated.clone());
            if !crate::map_rules::has_parent(&preview, old) {
                return Err("这是原图唯一的归属。请先让另一版本关联原图，再更换默认图。");
            }
        }
    }
    if updated != *v {
        changes.push(Change::put(db, updated));
    }
    if draft.planned != original.planned {
        let mut after = db.links.clone();
        for id in original.planned.difference(&draft.planned) {
            after.remove(id, Role::Plans, &v.id);
        }
        for id in draft.planned.difference(&original.planned) {
            if !db.experiments.contains_key(id) || has_run(db, id, &v.id) {
                return Err("实验已移除或已有这版的运行，请重新打开后核对。");
            }
            after
                .insert_checked(Link::new(id.clone(), Role::Plans, v.id.clone()), db.layer())
                .map_err(|_| "无法保存该实验的计划，请核对所属项目。")?;
        }
        changes.push(Change::Links {
            before: db.links.clone(),
            after,
        });
    }
    if changes.is_empty() {
        return Err("请先调整关系。");
    }
    Ok(Command::new(db, "修改版本关系", changes))
}

pub fn locked(db: &Db, eid: &str, role: Role, to: &str) -> Option<&'static str> {
    if role == Role::Predicts
        || db
            .links
            .find(eid, role, to)
            .is_some_and(|l| l.choice.is_some())
    {
        return Some("历史预言和决策取舍只读，请追加新的记录");
    }
    if role == Role::Tests
        && db
            .verdicts
            .values()
            .any(|v| v.experiment_id == eid && v.hypothesis_id == to)
    {
        return Some("已有判定依赖这项假设，不能解除");
    }
    if role == Role::Uses {
        let cites = |id: &str| id == to || db.find_eval(id).is_some_and(|(run, _)| run.id == to);
        if db
            .comparisons
            .values()
            .any(|c| c.experiment_id.as_deref() == Some(eid) && c.eval_ids().any(|id| cites(id)))
        {
            return Some("本实验的比较依赖这次运行，不能解除");
        }
        if db.verdicts.values().any(|v| {
            v.experiment_id == eid
                && v.evidence.iter().any(|id| {
                    cites(id)
                        || db
                            .comparisons
                            .get(id)
                            .is_some_and(|c| c.eval_ids().any(|ev| cites(ev)))
                })
        }) {
            return Some("已有判定依赖这次运行，不能解除");
        }
    }
    None
}

pub(crate) fn validate_new(db: &Db, link: &Link) -> Result<(), String> {
    if link.role == Role::Predicts {
        return Err(crate::LinkError::LegacyPrediction.to_string());
    }
    link.check_shape(db.layer()).map_err(|e| e.to_string())?;
    for id in [&link.from, &link.to] {
        if !crate::is_qualified(id) && !db.contains(id) {
            return Err(format!("无法关联不存在的记录 {id}"));
        }
    }
    crate::research::check_link(db, link)
}
pub fn link_command(db: &Db, link: Link, adding: bool) -> Result<Option<Command>, String> {
    let mut after = db.links.clone();
    if adding {
        validate_new(db, &link)?;
        if !after
            .insert_checked(link.clone(), db.layer())
            .map_err(|e| e.to_string())?
        {
            return Ok(None);
        }
    } else {
        if let Some(reason) = locked(db, &link.from, link.role, &link.to) {
            return Err(reason.into());
        }
        if after.remove(&link.from, link.role, &link.to).is_none() {
            return Ok(None);
        }
    }
    let label = if adding {
        "添加卡片关联"
    } else {
        "解除卡片关联"
    };
    let mut changes = vec![Change::Links {
        before: db.links.clone(),
        after,
    }];
    if !adding && link.role == crate::Role::RelatedComponent {
        if let Some(before) = db.project.as_ref().map(|p| &p.studio).filter(|s| {
            s.connection_label(&link.from, &link.to).is_some()
                && !s
                    .connections
                    .get(&link.from)
                    .is_some_and(|v| v.contains(&link.to))
        }) {
            let mut after = before.clone();
            after.set_label(&link.from, &link.to, "");
            changes.push(Change::Studio {
                before: before.clone(),
                after,
            });
        }
    }
    Ok(Some(Command::new(db, label, changes)))
}

/// Keep the card and all its initial relations in one undoable command.
/// Validation runs before saving, even when a later target is invalid.
pub fn create_card<T: crate::Tabled + Into<crate::history::AnyEntity>>(
    db: &Db,
    card: T,
    links: impl IntoIterator<Item = Link>,
) -> Result<(Command, usize), String> {
    if db.contains(card.id()) {
        return Err("卡片已存在，请重新打开。".into());
    }
    let mut after = db.links.clone();
    for l in links {
        if l.from != card.id() && l.to != card.id() {
            return Err("新关联必须包含这张卡片。".into());
        }
        after
            .insert_checked(l, db.layer())
            .map_err(|e| e.to_string())?;
    }
    let added = after.len() - db.links.len();
    let mut changes = vec![Change::put(db, card)];
    if added > 0 {
        changes.push(Change::Links {
            before: db.links.clone(),
            after,
        });
    }
    Ok((Command::new(db, "创建卡片与关联", changes), added))
}

pub fn delete_card(
    db: &Db,
    space: Option<&Db>,
    kind: crate::Kind,
    id: &str,
) -> Result<(Command, usize), String> {
    use crate::{history::AnyEntity, map_rules::has_parent, Kind};
    crate::evidence::check_id(id, kind)?;
    if kind == Kind::Version && db.runs.values().any(|run| run.version_id == id) {
        return Err(
            "已有运行引用该版本，不能删除。需要调整时请用 derive-version 派生新版本。".into(),
        );
    }
    let refs = crate::evidence::references(db, id);
    if !refs.is_empty() {
        return Err(format!("该记录仍被引用，请先检查 {}", refs.join("、")));
    }
    if db
        .links
        .iter()
        .any(|l| (l.to == id || l.from == id) && (l.choice.is_some() || l.role == Role::Predicts))
    {
        return Err("原记录包含历史预测或决策取舍，请保留原卡并追加修订".into());
    }
    if let (Some(project), Some(owner)) = (&db.project, space) {
        let target = format!("{}/{}", project.id, id);
        if owner
            .links
            .iter()
            .any(|l| l.to == target || l.from == target)
        {
            return Err("这张卡片仍有关联的空间记录，请先核对空间中的引用".into());
        }
    }
    let removal = AnyEntity::removal(db, kind, id).ok_or("找不到可删除的卡片。")?;
    let mut next = db.clone();
    AnyEntity::forget(kind, id, &mut next);
    let removed = next.links.remove_touching(id).len();
    for map in db.method_maps.values().filter(|map| map.id != id) {
        if has_parent(db, map) && !has_parent(&next, map) {
            return Err(format!(
                "请先为「{}」补充其他归属，再解除当前关联。",
                map.title
            ));
        }
    }
    let mut changes = vec![removal];
    if removed > 0 {
        changes.push(Change::Links {
            before: db.links.clone(),
            after: next.links,
        });
    }
    Ok((Command::new(db, "删除卡片与关联", changes), removed))
}
