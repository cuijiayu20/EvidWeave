use crate::history::{AnyEntity, Change, Command, Submit};
use rc_core::{new_id, Card, Db, Edge, EdgeStyle, Kind, Port, PortDir, PortRef, Pos, Tabled};
use std::collections::BTreeSet;

pub(super) fn write<T: Tabled + Into<AnyEntity>>(
    submit: &mut Submit,
    db: &mut Db,
    item: T,
    label: &str,
) -> Result<(), String> {
    let command = Command::new(db, label, vec![Change::put(db, item)]);
    submit(db, command)
}

pub(super) fn card(parent: &Card, title: &str, pos: Pos) -> Card {
    Card {
        id: new_id(Kind::Card),
        model_id: parent.model_id.clone(),
        parent_id: Some(parent.id.clone()),
        title: title.to_owned(),
        component_type: None,
        ports: vec![
            Port {
                id: "in".into(),
                name: "输入".into(),
                dir: PortDir::In,
            },
            Port {
                id: "out".into(),
                name: "输出".into(),
                dir: PortDir::Out,
            },
        ],
        fields: Default::default(),
        body: Vec::new(),
        compute_graph_id: None,
        pos,
        role: None,
        rev: 1,
        origin: None,
        supplement: false,
        criterion_target: None,
        slice_id: None,
    }
}

/// The nearest visible ancestor of an endpoint; grouping must not hide edges crossing its boundary.
pub(super) fn displayed<'a>(db: &'a Db, id: &str, parent: &str) -> Option<&'a Card> {
    let mut current = db.cards.get(id)?;
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(&current.id) {
            return None;
        }
        let p = current.parent_id.as_deref()?;
        if p == parent {
            return Some(current);
        }
        current = db.cards.get(p)?;
    }
}

pub(super) fn chain<'a>(db: &'a Db, id: &str) -> Vec<&'a Card> {
    let mut path = Vec::new();
    let mut next = db.cards.get(id);
    let mut seen = BTreeSet::new();
    while let Some(card) = next {
        if !seen.insert(&card.id) {
            break;
        }
        path.push(card);
        next = card.parent_id.as_ref().and_then(|p| db.cards.get(p));
    }
    path.reverse();
    path
}

pub(super) fn group(
    submit: &mut Submit,
    db: &mut Db,
    parent: &Card,
    ids: &[String],
) -> Result<Card, String> {
    let unique: BTreeSet<_> = ids.iter().collect();
    let mut members = Vec::new();
    for id in unique {
        let c = db.cards.get(id).ok_or("所选卡片已不存在")?;
        if c.parent_id.as_ref() != Some(&parent.id) || c.model_id != parent.model_id {
            return Err("只能组合同一层的卡片".into());
        }
        members.push(c.clone());
    }
    if members.len() < 2 {
        return Err("请选择至少两张卡片".into());
    }
    let origin = Pos::new(
        members
            .iter()
            .map(|c| c.pos.x)
            .fold(f32::INFINITY, f32::min),
        members
            .iter()
            .map(|c| c.pos.y)
            .fold(f32::INFINITY, f32::min),
    );
    let container = card(parent, "新组合", origin);
    let mut changes = vec![Change::put(db, container.clone())];
    for mut child in members {
        child.parent_id = Some(container.id.clone());
        child.pos = Pos::new(child.pos.x - origin.x, child.pos.y - origin.y);
        changes.push(Change::put(db, child));
    }
    submit(db, Command::new(db, "组合卡片", changes))?;
    Ok(container)
}

pub(super) fn connect(
    submit: &mut Submit,
    db: &mut Db,
    from: PortRef,
    to: PortRef,
    style: EdgeStyle,
    label: String,
) -> Result<(), String> {
    let a = db.cards.get(&from.card).ok_or("起点卡片已不存在")?;
    let b = db.cards.get(&to.card).ok_or("终点卡片已不存在")?;
    if a.id == b.id || a.model_id != b.model_id {
        return Err("请选择同一模型中的两张不同卡片".into());
    }
    if !a
        .ports
        .iter()
        .any(|p| p.id == from.port && p.dir == PortDir::Out)
        || !b
            .ports
            .iter()
            .any(|p| p.id == to.port && p.dir == PortDir::In)
    {
        return Err("请选择有效的输出口和输入口".into());
    }
    let label = label.trim();
    if style == EdgeStyle::Relation && label.is_empty() {
        return Err("请给研究关系填写名称".into());
    }
    if db.edges.values().any(|e| {
        e.from == from
            && e.to == to
            && e.style == style
            && e.label.as_deref().unwrap_or("") == label
    }) {
        return Err("这条连线已经存在".into());
    }
    let edge = Edge {
        id: new_id(Kind::Edge),
        model_id: a.model_id.clone(),
        from,
        to,
        style,
        label: (!label.is_empty()).then(|| label.to_owned()),
    };
    write(submit, db, edge, "建立连线")
}

/// Arrange sibling cards in dependency order, keeping cycles together in the last column.
pub(super) fn arrange(submit: &mut Submit, db: &mut Db, parent: &Card) -> Result<(), String> {
    let nodes: Vec<String> = db
        .children(&parent.id)
        .into_iter()
        .map(|c| c.id.clone())
        .collect();
    let mut dependencies: std::collections::BTreeMap<String, BTreeSet<String>> = nodes
        .iter()
        .map(|id| (id.clone(), BTreeSet::new()))
        .collect();
    for e in db
        .edges_in(&parent.model_id)
        .filter(|e| e.style == EdgeStyle::Dataflow)
    {
        let (Some(a), Some(b)) = (
            displayed(db, &e.from.card, &parent.id),
            displayed(db, &e.to.card, &parent.id),
        ) else {
            continue;
        };
        if a.id != b.id {
            if let Some(previous) = dependencies.get_mut(&b.id) {
                previous.insert(a.id.clone());
            }
        }
    }
    let mut column = 0;
    let mut changes = Vec::new();
    while !dependencies.is_empty() {
        let mut row: Vec<_> = nodes
            .iter()
            .filter(|id| dependencies.get(*id).is_some_and(|pred| pred.is_empty()))
            .cloned()
            .collect();
        if row.is_empty() {
            row = nodes
                .iter()
                .filter(|id| dependencies.contains_key(*id))
                .cloned()
                .collect();
        }
        for (index, id) in row.iter().enumerate() {
            let mut c = db.cards.get(id).ok_or("卡片已不存在")?.clone();
            c.pos = Pos::new(column as f32 * 230., index as f32 * 120.);
            changes.push(Change::put(db, c));
            dependencies.remove(id);
            for previous in dependencies.values_mut() {
                previous.remove(id);
            }
        }
        column += 1;
    }
    submit(db, Command::new(db, "自动布局", changes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use rc_core::{new_id, ModelKind, Store};
    #[test]
    fn grouping_keeps_outer_connections_and_persisted_endpoints() {
        let dir = std::env::temp_dir().join(new_id(Kind::Space));
        let (store, mut db) = Store::init_project(&dir, "长文本推理").unwrap();
        let root = db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        let mut history = History::default();
        let mut submit = |db: &mut Db, command| history.submit(&store, db, command);
        let mut ids = Vec::new();
        for (n, name) in ["输入", "编码", "输出"].iter().enumerate() {
            let c = card(&root, name, Pos::new(200. * n as f32, 0.));
            ids.push(c.id.clone());
            write(&mut submit, &mut db, c, "写入卡片").unwrap();
        }
        let a = PortRef {
            card: ids[1].clone(),
            port: "out".into(),
        };
        let b = PortRef {
            card: ids[2].clone(),
            port: "in".into(),
        };
        connect(
            &mut submit,
            &mut db,
            a.clone(),
            b.clone(),
            EdgeStyle::Dataflow,
            String::new(),
        )
        .unwrap();
        let group = group(&mut submit, &mut db, &root, &ids[..2]).unwrap();
        let (loaded, issues) = store.load().unwrap();
        assert!(issues.is_empty());
        let edge = loaded.edges.values().next().unwrap();
        assert_eq!((&edge.from, &edge.to), (&a, &b));
        assert_eq!(
            displayed(&loaded, &edge.from.card, &root.id).unwrap().id,
            group.id
        );
        assert_eq!(
            displayed(&loaded, &edge.from.card, &group.id).unwrap().id,
            ids[1]
        );
        assert_eq!(loaded.children(&group.id).len(), 2);
        history.step(false, &store, &mut db).unwrap();
        let restored = store.load().unwrap().0;
        assert!(!restored.cards.contains_key(&group.id));
        assert!(!db.cards.contains_key(&group.id));
        for id in &ids[..2] {
            assert_eq!(db.cards[id].parent_id.as_ref(), Some(&root.id));
            assert_eq!(restored.cards[id], db.cards[id]);
        }
        history.step(true, &store, &mut db).unwrap();
        assert_eq!(store.load().unwrap().0.children(&group.id).len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
