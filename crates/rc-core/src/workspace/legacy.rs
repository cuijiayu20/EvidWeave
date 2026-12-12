//! Import the M1 graph from a Windows workspace snapshot. The original folder remains a
//! material reference, including experiments and other objects outside this milestone.
use super::*;
use crate::{
    Block, BlockKind, Card, Edge, EdgeStyle, Gap, Level, Material, MaterialKind, ModelKind, Port,
    PortDir, PortRef, Pos, Sourced,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn text<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()))
}

fn records<'a>(
    value: Option<&'a Value>,
    label: &str,
) -> Result<BTreeMap<String, &'a Value>, StoreError> {
    let mut result = BTreeMap::new();
    match value {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for (id, v) in map {
                if !v.is_object() {
                    return Err(invalid(format!("{label}/{id} 必须是对象")));
                }
                result.insert(id.clone(), v);
            }
        }
        Some(Value::Array(rows)) => {
            for row in rows {
                let id = text(row, &["id"]).ok_or_else(|| invalid(format!("{label} 中缺少 ID")))?;
                if result.insert(id.to_string(), row).is_some() {
                    return Err(invalid(format!("{label} 有重复 ID {id}")));
                }
            }
        }
        _ => return Err(invalid(format!("{label} 必须是数组或对象"))),
    }
    Ok(result)
}

fn short_hash(value: &str) -> String {
    blake3::hash(value.as_bytes()).to_hex()[..20].to_owned()
}
fn card_id(key: &str) -> String {
    format!("card_{}", short_hash(key))
}

struct Snapshot<'a> {
    raw: &'a Value,
    cards: BTreeMap<String, &'a Value>,
    parents: BTreeMap<String, String>,
    project_keys: Vec<String>,
}
impl<'a> Snapshot<'a> {
    fn parse(raw: &'a Value) -> Result<Self, StoreError> {
        if raw.get("cards").is_none() {
            return Err(invalid("无法识别旧版快照：缺少 cards 集合"));
        }
        let cards = records(raw.get("cards"), "cards")?;
        let mut parents = BTreeMap::new();
        for (id, node) in &cards {
            if let Some(parent) = text(node, &["parent", "parent_id", "parentId"]) {
                parents.insert(id.clone(), parent.into());
            }
        }
        for (id, node) in &cards {
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                for child in children.iter().filter_map(Value::as_str) {
                    parents.entry(child.into()).or_insert_with(|| id.clone());
                }
            }
        }
        let mut project_keys = cards
            .iter()
            .filter(|(_, v)| text(v, &["kind", "type"]) == Some("project"))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        if project_keys.is_empty() {
            project_keys.push(String::new());
        }
        let mut result = Self {
            raw,
            cards,
            parents,
            project_keys,
        };
        let mut has_unassigned = false;
        for (id, card) in &result.cards {
            let chain = result.chain(id)?;
            if result.owner(&chain).is_none()
                && !matches!(text(card, &["kind", "type"]), Some("workspace" | "space"))
            {
                has_unassigned = true;
            }
        }
        if has_unassigned {
            // Empty key denotes unassigned cards in old multi-project workspaces.
            result.project_keys.push(String::new());
        }
        Ok(result)
    }

    fn chain<'b>(&'b self, id: &'b str) -> Result<Vec<&'b str>, StoreError> {
        let mut seen = BTreeSet::new();
        let mut chain = Vec::new();
        let mut node = Some(id);
        while let Some(key) = node {
            if !seen.insert(key) {
                return Err(invalid(format!("旧快照中卡片 {id} 的父链成环")));
            }
            chain.push(key);
            node = self.parents.get(key).map(String::as_str);
        }
        Ok(chain)
    }

    fn owner<'b>(&'b self, chain: &[&'b str]) -> Option<&'b str> {
        for id in chain {
            if self.project_keys.iter().any(|p| p == id) {
                return Some(id);
            }
            if let Some(owner) = self
                .cards
                .get(*id)
                .and_then(|v| text(v, &["project_id", "projectId", "project"]))
            {
                if self.project_keys.iter().any(|p| p == owner) {
                    return Some(owner);
                }
            }
        }
        if self.project_keys.len() == 1 {
            Some(&self.project_keys[0])
        } else {
            self.project_keys
                .iter()
                .find(|id| id.is_empty())
                .map(String::as_str)
        }
    }

    fn kind(&self, chain: &[&str]) -> ModelKind {
        for id in chain {
            if let Some(node) = self.cards.get(*id) {
                let role = text(
                    node,
                    &["model_role", "modelRole", "model_kind", "modelKind", "role"],
                )
                .unwrap_or("");
                let title = text(node, &["title", "name"]).unwrap_or("");
                if role.eq_ignore_ascii_case("ideal")
                    || (text(node, &["kind", "type"]) == Some("model")
                        && (title.contains("理想") || title.to_ascii_lowercase().contains("ideal")))
                {
                    return ModelKind::Ideal;
                }
            }
        }
        ModelKind::Domain
    }

    fn convert(&self, db: &mut Db, key: &str) -> Result<(), StoreError> {
        let mut imported = BTreeMap::new();
        let mut cursor = BTreeMap::new();
        for (id, node) in &self.cards {
            let chain = self.chain(id)?;
            if self.owner(&chain) != Some(key)
                || matches!(
                    text(node, &["kind", "type"]),
                    Some("project" | "space" | "workspace")
                )
            {
                continue;
            }
            let model = db.model_of_kind(self.kind(&chain)).unwrap().clone();
            let ordinal = cursor.entry(model.id.clone()).or_insert(0);
            let layout = node
                .get("pos")
                .or_else(|| node.get("position"))
                .unwrap_or(node);
            let x = layout.get("x").and_then(Value::as_f64).unwrap_or(24.0);
            let y = layout
                .get("y")
                .and_then(Value::as_f64)
                .unwrap_or(24. + 110. * (*ordinal as f64));
            *ordinal += 1;
            let mut fields = BTreeMap::new();
            if let Some(raw) = node
                .get("fields")
                .or_else(|| node.get("params"))
                .and_then(Value::as_object)
            {
                for (k, v) in raw {
                    fields.insert(
                        k.clone(),
                        serde_json::from_value::<Sourced>(v.clone())
                            .unwrap_or_else(|_| Sourced::unverified(v.clone())),
                    );
                }
            }
            let mut body = Vec::new();
            if let Some(body_text) = text(node, &["body", "notes", "description", "text", "note"]) {
                body.push(Block {
                    id: format!("blk_{}", short_hash(id)),
                    kind: BlockKind::Paragraph,
                    text: body_text.into(),
                });
            } else if let Some(blocks) = node.get("body").and_then(Value::as_array) {
                for (i, v) in blocks.iter().enumerate() {
                    if let Some(s) = v.as_str().or_else(|| text(v, &["text"])) {
                        body.push(Block {
                            id: format!("blk_{}_{i}", short_hash(id)),
                            kind: BlockKind::Paragraph,
                            text: s.into(),
                        });
                    }
                }
            }
            let parent = chain
                .iter()
                .skip(1)
                .find(|k| {
                    self.cards
                        .get(**k)
                        .is_some_and(|n| text(n, &["kind", "type"]) != Some("project"))
                })
                .map(|p| card_id(p))
                .unwrap_or(model.root_card_id);
            let new = Card {
                id: card_id(id),
                model_id: model.id,
                parent_id: Some(parent),
                title: text(node, &["title", "name"]).unwrap_or(id).into(),
                component_type: text(node, &["component_type", "componentType"]).map(str::to_owned),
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
                fields,
                body,
                compute_graph_id: None,
                pos: Pos::new(x as f32, y as f32),
                role: None,
                rev: 1,
                origin: None,
                supplement: false,
                criterion_target: None,
                slice_id: None,
            };
            imported.insert(id.as_str(), new.id.clone());
            db.put(new);
        }
        // A legacy model with an explicit role may be nested under a neutral enclosing
        // card. Model boundaries always start at the corresponding new model root.
        let ids = db.cards.keys().cloned().collect::<Vec<_>>();
        for id in ids {
            let c = &db.cards[&id];
            if let Some(p) = &c.parent_id {
                if db
                    .cards
                    .get(p)
                    .is_none_or(|parent| parent.model_id != c.model_id)
                {
                    let root = db.models[&c.model_id].root_card_id.clone();
                    db.cards.get_mut(&id).unwrap().parent_id = Some(root);
                }
            }
        }
        for (id, e) in records(self.raw.get("edges"), "edges")? {
            let endpoint = |side: &str, alt: &str| {
                let v = e.get(side).or_else(|| e.get(alt))?;
                v.as_str()
                    .or_else(|| text(v, &["card", "cardId", "card_id", "id"]))
                    .and_then(|k| imported.get(k))
            };
            let (Some(from), Some(to)) = (endpoint("from", "source"), endpoint("to", "target"))
            else {
                continue;
            };
            let model = &db.cards[from].model_id;
            if &db.cards[to].model_id == model {
                db.put(Edge {
                    id: format!("edge_{}", short_hash(&id)),
                    model_id: model.clone(),
                    from: PortRef {
                        card: from.clone(),
                        port: "out".into(),
                    },
                    to: PortRef {
                        card: to.clone(),
                        port: "in".into(),
                    },
                    style: if text(e, &["style", "kind", "type"]) == Some("relation") {
                        EdgeStyle::Relation
                    } else {
                        EdgeStyle::Dataflow
                    },
                    label: text(e, &["label", "title"]).map(str::to_owned),
                });
            }
        }
        let project = self.cards.get(key).copied().unwrap_or(self.raw);
        if let Some(notes) = text(
            project,
            &[
                "gapNotes",
                "gap_notes",
                "gapDoc",
                "gap_doc",
                "gapObservation",
            ],
        ) {
            db.gap_doc.body.push(Block {
                id: "blk_legacy_gap".into(),
                kind: BlockKind::Paragraph,
                text: notes.into(),
            });
            db.put(Gap {
                id: "gap_legacy".into(),
                block_id: "blk_legacy_gap".into(),
                title: "差距观察".into(),
                domain_cards: vec![],
                ideal_cards: vec![],
                domain_pins: vec![],
            });
        }
        let issues = crate::validate::validate(db);
        if let Some(i) = issues.iter().find(|i| i.level == Level::Error) {
            return Err(invalid(i.to_string()));
        }
        Ok(())
    }
}

/// Registers a modern project by reference, or imports each project from a legacy
/// workspace.json into a distinct native project under the space. Never writes to the
/// legacy directory. All space references are committed together.
pub fn migrate_workspace(space: &Store, old: &Path) -> Result<ProjectRef, StoreError> {
    require_space(space)?;
    if old.join(PROJECT_FILE).is_file() {
        return register_project(space, old);
    }
    let file = if old.is_dir() {
        old.join("workspace.json")
    } else {
        old.to_path_buf()
    };
    let file = file.canonicalize().map_err(|e| io_err(&file, e))?;
    let source = file.parent().ok_or_else(|| invalid("无效的旧工作区路径"))?;
    let dest = space
        .root()
        .canonicalize()
        .map_err(|e| io_err(space.root(), e))?;
    if dest.starts_with(source) {
        return Err(invalid("请选择旧工作区目录以外的目标空间"));
    }
    let bytes = fs::read(&file).map_err(|e| io_err(&file, e))?;
    let raw: Value = serde_json::from_slice(
        bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes),
    )
    .map_err(|e| StoreError::Json {
        path: file.clone(),
        source: e,
    })?;
    let snapshot = Snapshot::parse(&raw)?;
    let digest = blake3::hash(&bytes).to_hex().to_string();
    let projects = space.root().join("projects");
    if projects.is_symlink() {
        return Err(invalid("当前空间的 projects 文件夹是符号链接，不能在此导入。"));
    }
    let mut refs = Vec::new();
    for key in &snapshot.project_keys {
        let tag = short_hash(&format!("{}\0{key}", file.display()));
        let path = projects.join(format!("legacy-{tag}"));
        if path.is_symlink() {
            return Err(invalid(format!("导入位置不能是符号链接：{}", path.display())));
        }
        let project_id = format!("proj_{tag}");
        if path.exists() {
            let (existing, _) = Store::new(&path).load()?;
            if existing.project.as_ref().is_none_or(|p| p.id != project_id)
                || existing
                    .materials
                    .get("mat_legacy")
                    .is_none_or(|m| m.snapshot_hash != digest)
            {
                return Err(invalid(format!(
                    "{} 已占用或源快照已变动，请选择另一空间以保留两个版本",
                    path.display()
                )));
            }
        } else {
            let name = snapshot
                .cards
                .get(key)
                .and_then(|v| text(v, &["title", "name"]))
                .or_else(|| {
                    (key.is_empty() && snapshot.project_keys.len() > 1).then_some("未归属卡片")
                })
                .or_else(|| text(&raw, &["title", "name"]))
                .or_else(|| source.file_name()?.to_str())
                .unwrap_or("迁入项目");
            build_project(&path, name, |db| {
                db.project.as_mut().unwrap().id = project_id.clone();
                snapshot.convert(db, key)?;
                db.put(Material {
                    id: "mat_legacy".into(),
                    kind: MaterialKind::Folder,
                    path: source.display().to_string(),
                    snapshot_hash: digest.clone(),
                });
                Ok(())
            })?;
        }
        refs.push(project_ref(space, &path)?);
    }
    register_many(space, &refs)?;
    Ok(refs.remove(0))
}
