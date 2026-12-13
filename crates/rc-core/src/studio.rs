//! Project-scoped workspaces. A placement never owns a research record.
//! Card annotations and function inputs live once, independent of placements.
use crate::{
    card_library::{relations, CardLibrary},
    history::{Change, Command},
    Db, Id, Kind, Store, StoreError,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
pub mod dashboard;
mod explorer;
pub mod flow;
mod functions;
mod layers;
pub use functions::{report, Tool};
pub mod plan;
pub use layers::{Hierarchy, Layer};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Studio {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dashboard: Option<dashboard::Dashboard>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub computations: BTreeMap<Id, flow::Flow>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<Id, Layer>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lab: BTreeMap<Id, Point>,
    pub mixed: BTreeMap<Id, Point>,
    pub compare: BTreeMap<Id, Point>,
    // Project attachments outlive their individual uses in notes.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<String, String>,
    pub documents: BTreeMap<Id, Document>,
    pub functions: BTreeMap<Id, Vec<Id>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<Id, Tool>,
    pub names: BTreeMap<Id, String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Document {
    pub properties: Vec<(String, String)>,
    pub blocks: Vec<Content>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    Paragraph(String),
    Heading(String),
    Formula(String),
    Table(Vec<Vec<String>>),
    Picture(String),
    Mention(Id),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Lab,
    Mixed,
    Compare,
}
pub enum Edit {
    ExampleFlow(Id),
    Dashboard(Option<dashboard::Dashboard>),
    Note(Id, String),
    Computation(Id, flow::Flow),
    Group {
        id: Id,
        title: String,
        children: Vec<Id>,
        from_lab: bool,
    },
    Spread(Id),
    ResetLayer,
    New {
        id: Id,
        title: String,
        tool: Option<Tool>,
        inputs: Vec<Id>,
        at: Point,
    },
    Pair(Vec<Id>),
    Place(Id, Point),
    MoveSet {
        cards: Vec<Id>,
        delta: Point,
    },
    Remove(Id),
    Connect {
        src: Id,
        dst: Id,
        add: bool,
    },
    Write {
        id: Id,
        original: Document,
        doc: Document,
        title: Option<String>,
    },
}
pub fn fresh() -> Id {
    format!("note_{}", crate::new_id(Kind::Card))
}
impl Studio {
    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn board(&self, scene: Scene) -> &BTreeMap<Id, Point> {
        match scene {
            Scene::Lab => &self.lab,
            Scene::Mixed => &self.mixed,
            Scene::Compare => &self.compare,
        }
    }
    fn board_mut(&mut self, scene: Scene) -> &mut BTreeMap<Id, Point> {
        match scene {
            Scene::Lab => &mut self.lab,
            Scene::Mixed => &mut self.mixed,
            Scene::Compare => &mut self.compare,
        }
    }
    pub fn assets(&self) -> impl Iterator<Item = &String> {
        self.documents
            .values()
            .flat_map(picture_paths)
            .chain(self.pictures.keys().filter(|p| safe_name(p)))
            .collect::<BTreeSet<_>>()
            .into_iter()
    }
    pub fn apply(
        &self,
        db: &Db,
        library: &Library,
        scene: Scene,
        parent: Option<&str>,
        edit: Edit,
    ) -> Result<Command, String> {
        let graph = &library.graph;
        let tree = &library.tree;
        let map = tree.board(self, scene, parent);
        let mut next = self.clone();
        if scene == Scene::Mixed
            && !self.compare.is_empty()
            && !matches!(
                &edit,
                Edit::Dashboard(_) | Edit::Note(..) | Edit::Computation(..) | Edit::Write { .. }
            )
        {
            next.mixed = tree.board(self, Scene::Mixed, None).clone();
            next.compare.clear();
        }
        let known = |id: &str| self.names.contains_key(id) || graph.nodes.contains_key(id);
        let point = |p: Point| p.x.is_finite() && p.y.is_finite();
        if parent.is_some_and(|id| !known(id)) {
            return Err("上层卡片已不存在".into());
        }
        let label = match edit {
            Edit::ExampleFlow(id) => {
                if !id.starts_with("note_") || known(&id) || parent.is_some() {
                    return Err("需要新的计算图卡片".into());
                }
                let flow: flow::Flow = serde_json::from_str(include_str!("studio/example.json"))
                    .map_err(|e| e.to_string())?;
                flow.compile()?;
                let board = tree.board(self, Scene::Mixed, None);
                next.names
                    .insert(id.clone(), "示例 · 线性层与平方损失".into());
                next.computations.insert(id.clone(), flow);
                next.mixed.insert(id, layers::next_point(board, self, 0));
                "创建求导示例卡"
            }
            Edit::Dashboard(config) => {
                if let Some(d) = &config {
                    d.validate(library)?;
                }
                next.dashboard = config;
                "更新项目总览"
            }
            Edit::Note(id, title) => {
                if !id.starts_with("note_") || known(&id) || title.trim().is_empty() {
                    return Err("新卡片需要未使用的 note_ 标识和标题".into());
                }
                next.names.insert(id, title.trim().into());
                "创建卡片"
            }
            Edit::Computation(id, flow) => {
                if !self.names.contains_key(&id) || self.functions.contains_key(&id) {
                    return Err("请把计算图写在独立的自定义卡片上，结构快照只读".into());
                }
                flow.compile()?;
                if flow.targets.iter().any(|k| k == &id || !known(k))
                    || flow.targets.iter().collect::<BTreeSet<_>>().len() != flow.targets.len()
                {
                    return Err("计算图只能关联其他已存在的卡片，不能重复".into());
                }
                next.computations.insert(id, flow);
                "更新计算图卡片"
            }
            Edit::Group {
                id,
                title,
                children,
                from_lab,
            } => {
                if !id.starts_with("note_") || known(&id) || title.trim().is_empty() {
                    return Err("请填写组合卡标题".into());
                }
                if children.len() < 2
                    || children.iter().collect::<BTreeSet<_>>().len() != children.len()
                    || children.iter().any(|k| {
                        !known(k)
                            || if from_lab {
                                parent.is_some()
                                    || scene != Scene::Mixed
                                    || !db.experiments.contains_key(k)
                            } else {
                                !map.contains_key(k)
                            }
                    })
                {
                    return Err("请选择至少两张不同的卡片".into());
                }
                let at = if from_lab {
                    layers::next_point(map, self, 0)
                } else {
                    Point {
                        x: children
                            .iter()
                            .map(|k| map[k].x)
                            .fold(f32::INFINITY, f32::min),
                        y: children
                            .iter()
                            .map(|k| map[k].y)
                            .fold(f32::INFINITY, f32::min),
                    }
                };
                next.names.insert(id.clone(), title.trim().into());
                for (i, child) in children.into_iter().enumerate() {
                    if !from_lab {
                        next.detach(scene, parent, &child, tree);
                    }
                    next.layers
                        .entry(id.clone())
                        .or_default()
                        .members
                        .insert(child, layers::grid(i, true));
                }
                next.place(scene, parent, id, at, tree)?;
                "组成卡片"
            }
            Edit::Spread(id) => {
                if !map.contains_key(&id)
                    || !self.names.contains_key(&id)
                    || self.functions.contains_key(&id)
                {
                    return Err("请选择一张组合卡".into());
                }
                let items = tree.children(&id);
                if items.is_empty() {
                    return Err("这张卡没有子卡".into());
                }
                next.detach(scene, parent, &id, tree);
                let mut occupied = map.clone();
                occupied.remove(&id);
                for child in items {
                    if !occupied.contains_key(child) {
                        let at = layers::next_point(&occupied, self, 0);
                        next.place(scene, parent, child.clone(), at, tree)?;
                        occupied.insert(child.clone(), at);
                    }
                }
                "将子卡展开到本层"
            }
            Edit::ResetLayer => {
                let key = parent.ok_or("请先进入一张卡片")?;
                if let Some(layer) = next.layers.get_mut(key) {
                    layer.hidden.clear();
                    layer.offsets.clear();
                }
                "恢复默认子卡"
            }
            Edit::New {
                id,
                title,
                tool,
                inputs,
                at,
            } => {
                if !id.starts_with("note_") || known(&id) || title.trim().is_empty() || !point(at) {
                    return Err("请填写卡片标题".into());
                }
                if inputs
                    .iter()
                    .any(|i| !known(i) || self.functions.contains_key(i) || !map.contains_key(i))
                    || inputs.iter().collect::<BTreeSet<_>>().len() != inputs.len()
                {
                    return Err("请选择画布上不同的内容卡".into());
                }
                next.names.insert(id.clone(), title.trim().into());
                if let Some(kind) = tool {
                    next.kinds.insert(id.clone(), kind);
                    next.functions.insert(id.clone(), inputs);
                } else if !inputs.is_empty() {
                    return Err("只有功能卡可以连接输入".into());
                }
                next.place(scene, parent, id, at, tree)?;
                "添加卡片"
            }
            Edit::Pair(inputs) => {
                if inputs.is_empty()
                    || inputs
                        .iter()
                        .any(|i| !known(i) || self.functions.contains_key(i))
                    || inputs.iter().collect::<BTreeSet<_>>().len() != inputs.len()
                {
                    return Err("请先选择内容卡".into());
                }
                let mut occupied = map.clone();
                for id in &inputs {
                    if !occupied.contains_key(id) {
                        let at = layers::next_point(&occupied, self, 0);
                        next.place(scene, parent, id.clone(), at, tree)?;
                        occupied.insert(id.clone(), at);
                    }
                }
                let key = fresh();
                let at = self.beside(&occupied, &inputs);
                next.names.insert(key.clone(), "结果比较".into());
                next.kinds.insert(key.clone(), Tool::Compare);
                next.functions.insert(key.clone(), inputs);
                next.place(scene, parent, key, at, tree)?;
                "创建比较卡"
            }
            Edit::MoveSet { cards, delta } => {
                if cards.is_empty() || !point(delta) {
                    return Err("请选择本层要移动的卡片".into());
                }
                for id in cards {
                    let p = map.get(&id).ok_or("卡片已经移出本层")?;
                    let at = Point {
                        x: p.x + delta.x,
                        y: p.y + delta.y,
                    };
                    if !point(at) {
                        return Err("移动范围过大".into());
                    }
                    next.place(scene, parent, id, at, tree)?;
                }
                "移动所选卡片"
            }
            Edit::Place(id, p) => {
                if !known(&id) || !point(p) {
                    return Err("找不到这张卡片".into());
                }
                next.place(scene, parent, id, p, tree)?;
                "摆放卡片"
            }
            Edit::Remove(id) => {
                // Removing an instance never erases the document, citations or comparison recipe.
                next.detach(scene, parent, &id, tree);
                "从画布移除"
            }
            Edit::Connect { src, dst, add } => {
                if src == dst
                    || self.functions.contains_key(&src)
                    || (add && tree.would_cycle(&dst, &src))
                {
                    return Err("请把内容卡连接到功能卡，且不能循环包含".into());
                }
                if add {
                    let target = map.get(&dst).ok_or("请将功能卡放到画布上")?;
                    if !known(&src) {
                        return Err("找不到输入卡片".into());
                    }
                    // A library drop places the input and wires it in one undoable operation.
                    if !map.contains_key(&src) {
                        let mut at = Point {
                            x: target.x - 375.,
                            y: (target.y - 84.).max(24.),
                        };
                        for _ in 0..=map.len() {
                            let occupied = map
                                .iter()
                                .filter(|(_, pt)| {
                                    pt.x < at.x + 310.
                                        && pt.x + 358. > at.x
                                        && pt.y < at.y + 180.
                                        && pt.y + 228. > at.y
                                })
                                .map(|(id, pt)| {
                                    pt.y + if self.functions.contains_key(id) {
                                        234.
                                    } else {
                                        198.
                                    }
                                })
                                .filter(|&y| y > at.y)
                                .max_by(f32::total_cmp);
                            if let Some(next_y) = occupied {
                                at.y = next_y;
                            } else {
                                break;
                            }
                        }
                        next.place(scene, parent, src.clone(), at, tree)?;
                    }
                }
                let list = next.functions.get_mut(&dst).ok_or("请选择功能卡")?;
                if add {
                    if !list.contains(&src) {
                        list.push(src);
                    }
                } else {
                    list.retain(|i| i != &src);
                }
                "修改功能卡输入"
            }
            Edit::Write {
                id,
                original,
                mut doc,
                title,
            } => {
                if !known(&id) || self.documents.get(&id).cloned().unwrap_or_default() != original {
                    return Err("卡片已更新，草稿仍保留".into());
                }
                if let Some(t) = title {
                    if !self.names.contains_key(&id) || t.trim().is_empty() {
                        return Err("请填写标题".into());
                    }
                    next.names.insert(id.clone(), t.trim().into());
                }
                let mut keys = BTreeSet::new();
                for (k, _) in &mut doc.properties {
                    *k = k.trim().into();
                    if k.is_empty() || !keys.insert(k.to_lowercase()) {
                        return Err("属性名称不能为空或重复".into());
                    }
                }
                for b in &doc.blocks {
                    match b {
                        Content::Mention(to)
                            if to == &id || (!known(to) && !original.blocks.contains(b)) =>
                        {
                            return Err("引用卡片已移除，或指向自身".into())
                        }
                        Content::Table(t)
                            if t.is_empty()
                                || t[0].is_empty()
                                || t.iter().any(|r| r.len() != t[0].len()) =>
                        {
                            return Err("表格列数不一致".into())
                        }
                        Content::Picture(path) if !safe_name(path) => {
                            return Err("图片路径无效".into())
                        }
                        _ => {}
                    }
                }
                for path in picture_paths(&original).chain(picture_paths(&doc)) {
                    let n = next.pictures.len() + 1;
                    next.pictures.entry(path.clone()).or_insert_with(|| {
                        let owner = library.find(&id).map_or("笔记", |c| c.title.as_str());
                        format!("{owner} · 图 {n}")
                    });
                }
                next.documents.insert(id, doc);
                "保存卡片文章"
            }
        };
        Ok(Command::new(
            db,
            label,
            vec![Change::Studio {
                before: self.clone(),
                after: next,
            }],
        ))
    }
}

pub(crate) fn persist(
    store: &Store,
    db: &mut Db,
    from: &Studio,
    to: &Studio,
) -> Result<(), StoreError> {
    let project = db
        .project
        .as_mut()
        .ok_or_else(|| StoreError::Invalid("请先打开项目".into()))?;
    let path = store.root().join(crate::store::PROJECT_FILE);
    let mut json: serde_json::Value = crate::store::read_json(&path)?;
    let current: crate::Project =
        serde_json::from_value(json.clone()).map_err(|e| StoreError::Invalid(e.to_string()))?;
    if current.id != project.id || &current.studio != from || &project.studio != from {
        return Err(StoreError::Invalid(
            "另一处已修改画布，请重新打开项目再操作".into(),
        ));
    }
    if to.empty() {
        json.as_object_mut().unwrap().remove("studio");
    } else {
        json["studio"] =
            serde_json::to_value(to).map_err(|e| StoreError::Invalid(e.to_string()))?;
    }
    crate::store::write_atomic(
        &path,
        &serde_json::to_vec_pretty(&json).map_err(|e| StoreError::Invalid(e.to_string()))?,
    )?;
    project.studio = to.clone();
    Ok(())
}

fn picture_paths(doc: &Document) -> impl Iterator<Item = &String> {
    doc.blocks.iter().filter_map(|b| match b {
        Content::Picture(path) if safe_name(path) => Some(path),
        _ => None,
    })
}
fn picture_id(path: &str) -> Id {
    format!("picture_{}", blake3::hash(path.as_bytes()).to_hex())
}
fn safe_name(p: &str) -> bool {
    let Some(name) = p.strip_prefix("evidence/studio/") else {
        return false;
    };
    let Some((hash, ext)) = name.split_once('.') else {
        return false;
    };
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(ext, "jpg" | "png")
}
pub fn image_path(root: &Path, p: &str) -> Result<PathBuf, String> {
    if !safe_name(p) {
        return Err("无效图片".into());
    }
    let full = root.join(p);
    if !full
        .canonicalize()
        .is_ok_and(|f| Some(f) == root.canonicalize().ok().map(|dir| dir.join(p)))
    {
        return Err("图片丢失或路径无效".into());
    }
    Ok(full)
}
pub fn import_image(root: &Path, bytes: &[u8]) -> Result<String, String> {
    let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[255, 216, 255]) {
        "jpg"
    } else {
        return Err("请选择 PNG 或 JPEG".into());
    };
    let p = format!("evidence/studio/{}.{ext}", blake3::hash(bytes).to_hex());
    let mut dir = root.to_path_buf();
    for name in ["evidence", "studio"] {
        dir.push(name);
        if dir.is_symlink() {
            return Err("附件目录不能是符号链接".into());
        }
        if !dir.exists() {
            std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        }
    }
    let file = root.join(&p);
    if file.is_symlink() {
        return Err("附件路径无效".into());
    }
    if !file.exists() {
        crate::store::write_atomic(&file, bytes).map_err(|e| e.to_string())?;
    }
    image_path(root, &p)?;
    Ok(p)
}

// A view model, never a second copy on disk. All semantic edges come from the library.
// "引用" and "比较输入" are navigation edges, not scientific claims.
pub struct Face {
    pub id: Id,
    pub label: String,
    pub title: String,
    pub body: String,
    pub meta: String,
    pub experiment: bool,
    pub function: bool,
    pub status: String,
}
pub struct Library {
    positions: BTreeMap<Id, usize>,
    pub tree: Hierarchy,
    pub graph: CardLibrary,
    pub pictures: BTreeMap<Id, String>,
    pub cards: Vec<Face>,
    pub links: BTreeMap<(Id, Id), String>,
}
impl Library {
    pub fn find(&self, id: &str) -> Option<&Face> {
        self.positions.get(id).and_then(|i| self.cards.get(*i))
    }
    pub fn related(&self, id: &str) -> Vec<(&Face, &str)> {
        self.links
            .iter()
            .filter_map(|((a, b), s)| {
                let other = if a == id {
                    b
                } else if b == id {
                    a
                } else {
                    return None;
                };
                Some((self.find(other)?, s.as_str()))
            })
            .collect()
    }
    pub fn new(db: &Db, space: &Db, st: &Studio) -> Self {
        let mut graph = CardLibrary::build_in(db, space);
        let mut pictures = BTreeMap::new();
        for (i, path) in st.assets().enumerate() {
            let key = picture_id(path);
            let title = st
                .pictures
                .get(path)
                .cloned()
                .unwrap_or_else(|| format!("图片资料 {}", i + 1));
            graph.add(
                &key,
                Kind::Material,
                "图片资料",
                &title,
                "",
                if path.ends_with(".png") {
                    "PNG"
                } else {
                    "JPEG"
                },
            );
            pictures.insert(key, path.clone());
        }
        let mut links: BTreeMap<_, _> = graph
            .edges
            .iter()
            .map(|(pair, l)| (pair.clone(), l.join(" · ")))
            .collect();
        let mut units: BTreeMap<&Id, BTreeSet<&str>> = BTreeMap::new();
        for c in db.comparisons.values() {
            for id in c.eval_ids() {
                units.entry(id).or_default().insert(&c.unit);
            }
        }
        let mut cards = Vec::new();
        for id in graph.ordered() {
            let n = &graph.nodes[id];
            let exp = db.experiments.get(id);
            let mut title = n.title.clone();
            let mut meta = n.meta.clone();
            let mut status = String::new();
            let mut body = n.body.clone();
            if let Some(crate::card_library::Location::Eval { run }) = graph.locations.get(id) {
                if let Some(r) = db.runs.get(run) {
                    let name = crate::card_library::version_name(db, &r.version_id);
                    body = format!("{name} · {body}");
                    if let Some(ev) = r.evals.iter().find(|e| &e.eval_id == id) {
                        let unit = units
                            .get(id)
                            .filter(|s| s.len() == 1)
                            .and_then(|s| s.first().copied())
                            .unwrap_or("");
                        if matches!(unit, "percent" | "fraction") {
                            title = format!("{}   {}", ev.metric, display(ev.value, unit));
                        }
                    }
                }
            }
            if let Some(c) = db.comparisons.get(id) {
                let a = c.analyze(db);
                if let (Some(l), Some(r), Some(delta)) = (a.left_mean, a.right_mean, a.delta) {
                    let metric = c
                        .right
                        .first()
                        .and_then(|eval| db.find_eval(eval))
                        .map(|(_, v)| v.metric.as_str())
                        .unwrap_or("");
                    meta = format!("{metric}    {delta:+.4} {}", a.delta_unit);
                    body = format!(
                        "{}  →  {}    {}",
                        display(l, &c.unit),
                        display(r, &c.unit),
                        body
                    );
                } else {
                    meta = "口径待核对".into();
                }
            }
            if let Some(e) = exp {
                let count = crate::derive::experiment_measurements(db, id)
                    .map(|r| r.evals.len())
                    .sum::<usize>();
                status = crate::derive::experiment_status(db, id).label().into();
                meta = format!("{} · {} 条评测", e.purpose_kind.label(), count);
                if body.is_empty() {
                    body = e.purpose.clone();
                }
            }
            cards.push(Face {
                id: id.clone(),
                label: n.label.into(),
                title,
                body,
                meta,
                experiment: exp.is_some(),
                function: false,
                status,
            });
        }
        for (id, name) in &st.names {
            let function = st.functions.contains_key(id);
            cards.push(Face {
                id: id.clone(),
                label: if function {
                    st.tool(id).label()
                } else {
                    "笔记"
                }
                .into(),
                title: name.clone(),
                body: String::new(),
                meta: String::new(),
                experiment: false,
                function,
                status: String::new(),
            });
        }
        for (id, d) in &st.documents {
            if let Some(card) = cards.iter_mut().find(|c| c.id == *id) {
                if card.body.is_empty() {
                    card.body = d
                        .blocks
                        .iter()
                        .find_map(|b| match b {
                            Content::Paragraph(s) | Content::Heading(s) if !s.is_empty() => {
                                Some(s.clone())
                            }
                            _ => None,
                        })
                        .unwrap_or_default();
                }
            }
            for block in &d.blocks {
                if let Content::Picture(path) = block {
                    let key = picture_id(path);
                    if key != *id && pictures.contains_key(&key) {
                        links
                            .entry((id.clone(), key))
                            .or_insert_with(|| "引用图片".into());
                    }
                }
                if let Content::Mention(other) = block {
                    links
                        .entry((id.clone(), other.clone()))
                        .or_insert_with(|| "引用".into());
                }
            }
        }
        for (id, inputs) in &st.functions {
            for i in inputs {
                links.insert(
                    (i.clone(), id.clone()),
                    format!("{}输入", st.tool(id).label()),
                );
            }
        }
        for (id, flow) in &st.computations {
            graph.computations.insert(id.clone(), flow.clone());
            for target in &flow.targets {
                links
                    .entry((id.clone(), target.clone()))
                    .and_modify(|s| s.push_str(" · 计算图"))
                    .or_insert_with(|| "计算图".into());
            }
        }
        let tree = Hierarchy::build(db, &graph, st);
        for card in &mut cards {
            if st.names.contains_key(&card.id)
                && !card.function
                && !tree.children(&card.id).is_empty()
            {
                card.label = "组合".into();
                if card.body.trim().is_empty() {
                    let mut parts = tree.children(&card.id).iter().filter_map(|id| {
                        st.names
                            .get(id)
                            .or_else(|| graph.nodes.get(id).map(|n| &n.title))
                    });
                    card.body = parts
                        .by_ref()
                        .take(3)
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    if parts.next().is_some() {
                        card.body.push_str("…");
                    }
                }
            }
            if st.names.contains_key(&card.id) && !card.function {
                if let Some((_, value)) = st.documents.get(&card.id).and_then(|doc| {
                    doc.properties
                        .iter()
                        .find(|(k, v)| k == "卡片类型" && !v.trim().is_empty())
                }) {
                    card.label = format!(
                        "自定 · {}",
                        value.trim().chars().take(10).collect::<String>()
                    );
                }
            }
        }
        for c in &mut cards {
            if let Some(flow) = graph.computations.get(&c.id) {
                c.label = "计算图".into();
                c.meta = format!(
                    "{} 个节点 · {}",
                    flow.nodes.len(),
                    if flow.nodes.iter().any(|n| n.op != flow::Op::Structural) {
                        "标量求导"
                    } else {
                        "结构演示"
                    }
                );
            }
        }
        Self {
            positions: cards
                .iter()
                .enumerate()
                .map(|(i, c)| (c.id.clone(), i))
                .collect(),
            tree,
            graph,
            pictures,
            cards,
            links,
        }
    }
}
fn display(value: f64, unit: &str) -> String {
    match unit {
        "fraction" => format!("{:.4}%", 100. * value),
        "percent" => format!("{value:.4}%"),
        _ => format!("{value:.5}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string(),
    }
}
#[derive(Default, Serialize)]
pub struct Table {
    pub series: Vec<f64>,
    pub names: Vec<String>,
    pub rows: Vec<(String, Vec<String>)>,
    pub note: String,
    pub aligned: usize,
}
pub fn comparison(db: &Db, library: &Library, st: &Studio, inputs: &[Id]) -> Table {
    let mut rows: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut names = Vec::new();
    let mut insert = |key: String, i: usize, value: String| {
        let row = rows
            .entry(key)
            .or_insert_with(|| vec![String::new(); inputs.len()]);
        row[i] = value;
    };
    for (i, id) in inputs.iter().enumerate() {
        let Some(card) = library.find(id) else {
            names.push("卡片已移除".into());
            continue;
        };
        names.push(card.title.clone());
        insert("类型".into(), i, card.label.clone());
        if !card.status.is_empty() {
            insert("状态".into(), i, card.status.clone());
        }
        if !card.meta.is_empty() {
            insert("属性".into(), i, card.meta.clone());
        }
        if !card.body.is_empty() {
            insert("内容".into(), i, card.body.clone());
        }
        if let Some(d) = st.documents.get(id) {
            for (k, v) in &d.properties {
                insert(format!("属性 · {k}"), i, v.clone());
            }
        }
    }
    let mut note = if inputs.len() < 2 {
        "连接至少两张卡片".to_string()
    } else {
        "并排核对内容和属性".to_owned()
    };
    let mut results = vec![];
    let mut series = Vec::new();
    let version = |ids: &[Id]| {
        ids.iter()
            .filter_map(|id| db.find_eval(id))
            .map(|(run, _)| crate::card_library::version_name(db, &run.version_id))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(" / ")
    };
    if inputs.len() >= 2
        && inputs
            .iter()
            .all(|id| db.experiments.contains_key(id) || db.comparisons.contains_key(id))
    {
        // Use the same reference evaluations across inputs. Never guess between different ablations.
        let options = inputs
            .iter()
            .map(|id| {
                if let Some(c) = db.comparisons.get(id) {
                    vec![c]
                } else {
                    relations::metrics(db, id, None)
                }
            })
            .collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        for base in &options[0] {
            let Some((_, ev)) = base.right.first().and_then(|v| db.find_eval(v)) else {
                continue;
            };
            let Some(a) = base.analyze(db).right_mean else {
                continue;
            };
            if base.unit.is_empty() {
                continue;
            }
            let reference = base.left.iter().collect::<BTreeSet<_>>();
            if !seen.insert((reference.clone(), base.unit.as_str())) {
                continue;
            }
            let mut used = BTreeSet::new();
            let mut points = Vec::new();
            let mut values = Vec::new();
            for choices in &options {
                let mut candidates = BTreeMap::new();
                for c in choices {
                    if c.unit != base.unit || c.left.iter().collect::<BTreeSet<_>>() != reference {
                        continue;
                    }
                    if let Some(v) = c.analyze(db).right_mean {
                        candidates.insert(c.right.iter().collect::<BTreeSet<_>>(), (c, v));
                    }
                }
                if candidates.len() != 1 {
                    break;
                }
                let (c, v) = candidates.into_values().next().unwrap();
                if c.right.iter().any(|m| !used.insert(m)) {
                    break;
                }
                points.push(v);
                let model = version(&c.right);
                if values.is_empty() {
                    values.push(format!("{}\n{}", display(a, &base.unit), model));
                } else {
                    let delta = if matches!(base.unit.as_str(), "fraction" | "percent") {
                        format!(
                            "{:+.4} 个百分点",
                            (v - a) * if base.unit == "fraction" { 100. } else { 1. }
                        )
                    } else {
                        format!("{:+.4} {}", v - a, base.unit)
                    };
                    values.push(format!("{}  ({delta})\n{model}", display(v, &base.unit)));
                }
            }
            if values.len() == inputs.len() {
                let slice = db
                    .slices
                    .get(&ev.slice_id)
                    .map(|s| s.name.as_str())
                    .unwrap_or("");
                let title = [slice, ev.metric.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                if series.is_empty() {
                    series = points;
                }
                results.push((title, values));
            }
        }
        note = if results.is_empty() {
            "没有能唯一配对的同口径结果，已并排展示记录".into()
        } else {
            "共同参照 · 括号内为相对第一张卡的差值".into()
        };
    }
    let aligned = results.len();
    results.extend(rows);
    Table {
        series,
        aligned,
        names,
        rows: results,
        note,
    }
}

#[derive(Serialize)]
pub struct Overview {
    pub experiments: usize,
    pub observations: usize,
    pub questions: usize,
    pub models: usize,
    pub measured: usize,
    pub comparisons: usize,
    pub todo: usize,
    pub recent: Vec<Id>,
    pub notes: Vec<Id>,
}
pub fn overview(db: &Db) -> Overview {
    let mut list = crate::notebook::index(db, "");
    let measured = list.iter().filter(|e| e.measured).count();
    list.sort_by_key(|e| std::cmp::Reverse((e.updated, db.experiments[&e.id].seq)));
    let mut notes = db.observations.values().collect::<Vec<_>>();
    notes.sort_by_key(|o| std::cmp::Reverse((o.created_at, &o.id)));
    Overview {
        experiments: list.len(),
        observations: notes.len(),
        questions: db.questions.len(),
        models: db
            .baselines
            .keys()
            .filter(|id| !crate::card_library::tools::is_tool_model(db, id))
            .count(),
        measured,
        comparisons: db.comparisons.len(),
        todo: list.len() - measured,
        recent: list.into_iter().map(|e| e.id).take(48).collect(),
        notes: notes.iter().take(48).map(|o| o.id.clone()).collect(),
    }
}
