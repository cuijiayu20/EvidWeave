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
mod article;
mod origins;
mod changes;
pub use changes::{run_changes, version_changes};
pub use article::ReportLine;
pub mod dashboard;
mod explorer;
pub use explorer::experiment_view;
pub mod external;
pub mod flow;
mod functions;
mod layers;
pub use functions::{report, Tool};
pub mod plan;
pub use layers::{Hierarchy, Layer};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Studio {
    // Explicit user links never change evidence, version membership or containment.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub connections: BTreeMap<Id, BTreeSet<Id>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub connection_labels: BTreeMap<Id, BTreeMap<Id, String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub snapshot_notes: BTreeMap<Id, BTreeMap<Id, String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub reasoning: BTreeMap<Id, Point>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reasoning_initialized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dashboard: Option<dashboard::Dashboard>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub computations: BTreeMap<Id, flow::Flow>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<Id, Layer>,
    /// Cards selected by the researcher when formulating a phenomenon or hypothesis.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sources: BTreeMap<Id, Vec<Id>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lab: BTreeMap<Id, Point>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub comparison_versions: BTreeMap<Id, BTreeMap<Id, Id>>,
    pub mixed: BTreeMap<Id, Point>,
    pub compare: BTreeMap<Id, Point>,
    // Project attachments outlive their individual uses in notes.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<String, String>,
    pub documents: BTreeMap<Id, Document>,
    pub functions: BTreeMap<Id, Vec<Id>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<Id, Tool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_defs: BTreeMap<String, external::ExternalDefinition>,
    // Instances stay on the reviewed implementation until explicitly upgraded.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub external_versions: BTreeMap<String, BTreeMap<String, external::ExternalDefinition>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_instances: BTreeMap<Id, external::ExternalInstance>,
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
    Reasoning,
    Lab,
    Mixed,
    Compare,
}
pub enum Edit {
    PlaceConnected {
        src: Id,
        dst: Id,
        at: Point,
    },
    ImportReasoning(BTreeMap<Id, Point>),
    Label {
        src: Id,
        dst: Id,
        label: String,
    },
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
    Synthesize {
        kind: Kind,
        category: String,
        title: String,
        children: Vec<Id>,
        archive: bool,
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
    Pair(Vec<Id>, BTreeMap<Id, Id>),
    Place(Id, Point),
    RemoveSet(Vec<Id>),
    MoveSet {
        cards: Vec<Id>,
        delta: Point,
    },
    Remove(Id),
    /// Take the card off this canvas together with the lines drawn on it.
    Discard(Id),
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
    ImportExternalDef(external::ExternalDefinition),
    NewExternal {
        id: Id,
        title: String,
        definition_id: String,
        inputs: Vec<Id>,
        params: BTreeMap<String, serde_json::Value>,
        at: Point,
    },
    SetExternalParams {
        id: Id,
        params: BTreeMap<String, serde_json::Value>,
    },
    UpgradeExternal {
        id: Id,
        to_version: String,
    },
    ApplyExternalResult {
        id: Id,
        result: external::ExternalResult,
    },
}
impl Edit {
    pub fn synthesize(category:String,title:String,children:Vec<Id>,archive:bool) -> Self {
        let kind=match category.trim() {
            "现象" => Kind::Phenomenon,
            "假设" => Kind::Hypothesis,
            "失败样例汇总" | "错误汇总" | "错误" | "失败样例" => Kind::Anomaly,
            _ => Kind::Card,
        };
        Self::Synthesize {kind,category,title,children,archive}
    }
}
pub fn fresh() -> Id {
    format!("note_{}", crate::new_id(Kind::Card))
}
impl Studio {
    pub fn is_sample_set(&self, id:&str) -> bool {
        self.is_builtin(id, Tool::Issues)
    }
    fn source_keys<'a>(&'a self,id:&'a str)->BTreeSet<&'a str> {
        let mut seen = BTreeSet::new();
        let mut pending = vec![id];
        while let Some(key) = pending.pop() {
            if !seen.insert(key) { continue; }
            if let Some(inputs) = self.sources.get(key).or_else(||self.functions.get(key)) {
                pending.extend(inputs.iter().map(String::as_str));
            }
        }
        seen
    }
    fn source_experiments(&self, db:&Db, id:&str) -> BTreeSet<Id> {
        let mut experiments=BTreeSet::new();
        for key in self.source_keys(id) {
            if db.experiments.contains_key(key) {experiments.insert(key.to_owned());}
            if let Some(a)=db.anomalies.get(key) {experiments.extend(a.owners(db).into_iter().cloned());}
            if let Some(o)=db.observations.get(key) {experiments.extend(o.experiment_ids.iter().cloned());}
            if let Some(c)=db.comparisons.get(key) {experiments.extend(c.experiment_ids(db));}
            if let Some(v)=db.verdicts.get(key) {experiments.insert(v.experiment_id.clone());}
            if let Some(run)=db.runs.get(key).or_else(||db.find_eval(key).map(|(run,_)|run)) {
                let mut owners=db.links.sources(&run.id,crate::Role::Uses);
                if let (Some(e),None)=(owners.next(),owners.next()) {experiments.insert(e.clone());}
            }
        }
        experiments
    }
    pub fn samples<'a>(&self, db:&'a Db,id:&str)->Vec<&'a crate::Anomaly> {
        let seen=self.source_keys(id);
        let mut rows: Vec<_> = db.anomalies.values()
            .filter(|a| seen.contains(a.id.as_str()) || (!a.run_id.is_empty() && seen.contains(a.run_id.as_str()))
                 || a.owners(db).iter().any(|e|seen.contains(e.as_str()))).collect();
        rows.sort_by_key(|a| std::cmp::Reverse(a.issue.as_ref().map_or(0, |i|i.created_at)));
        rows
    }
    pub(crate) fn references(&self, key: &str) -> bool {
        self.documents.contains_key(key) || self.layers.contains_key(key)
            || self.lab.contains_key(key) || self.mixed.contains_key(key) || self.compare.contains_key(key)
            || self.reasoning.contains_key(key) || self.connections.contains_key(key)
            || self.connections.values().any(|s|s.contains(key))
            || self.layers.values().any(|l|l.members.contains_key(key) || l.offsets.contains_key(key))
            || self.functions.values().chain(self.sources.values()).any(|ids|ids.iter().any(|k|k==key))
            || self.external_instances.contains_key(key)
            || self.documents.values().any(|d|d.blocks.iter().any(|v|matches!(v,Content::Mention(k) if k==key)))
    }

    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn connection_label(&self, src: &str, dst: &str) -> Option<&str> {
        self.connection_labels
            .get(src)?
            .get(dst)
            .map(String::as_str)
    }
    pub(crate) fn set_label(&mut self, src: &str, dst: &str, label: &str) {
        if !label.is_empty() {
            self.connection_labels
                .entry(src.into())
                .or_default()
                .insert(dst.into(), label.into());
        } else if let Some(entries) = self.connection_labels.get_mut(src) {
            entries.remove(dst);
            if entries.is_empty() {
                self.connection_labels.remove(src);
            }
        }
    }
    pub fn annotate_component(
        db: &Db,
        version: &str,
        edge: Option<&str>,
        src: &str,
        dst: &str,
        text: &str,
    ) -> Result<Command, String> {
        let before = &db.project.as_ref().ok_or("请先打开项目")?.studio;
        let snapshot = db
            .snapshot_of_version(version)
            .ok_or("找不到当前版本的架构")?;
        let mut after = before.clone();
        let label = text.trim();
        if label.chars().count() > 120 || label.chars().any(char::is_control) {
            return Err("请用一行简述关系，最多 120 个字符".into());
        }
        if let Some(edge) = edge {
            if !snapshot
                .edges
                .iter()
                .any(|e| e.id == edge && e.from_lin == src && e.to_lin == dst)
            {
                return Err("该连线不在当前版本中".into());
            }
            let notes = after.snapshot_notes.entry(version.into()).or_default();
            if label.is_empty() {
                notes.remove(edge);
            } else {
                notes.insert(edge.into(), label.into());
            }
            if notes.is_empty() {
                after.snapshot_notes.remove(version);
            }
        } else {
            if db
                .links
                .find(src, crate::Role::RelatedComponent, dst)
                .is_none()
                || ![src, dst]
                    .iter()
                    .all(|k| snapshot.components.iter().any(|c| c.lineage_id == *k))
            {
                return Err("找不到对应的组件关联".into());
            }
            after.set_label(src, dst, label);
        }
        Ok(Command::new(
            db,
            "编辑组件连线文字",
            vec![Change::Studio {
                before: before.clone(),
                after,
            }],
        ))
    }
    pub fn board(&self, scene: Scene) -> &BTreeMap<Id, Point> {
        match scene {
            Scene::Lab => &self.lab,
            Scene::Reasoning => &self.reasoning,
            Scene::Mixed => &self.mixed,
            Scene::Compare => &self.compare,
        }
    }
    fn board_mut(&mut self, scene: Scene) -> &mut BTreeMap<Id, Point> {
        match scene {
            Scene::Lab => &mut self.lab,
            Scene::Reasoning => &mut self.reasoning,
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
        if scene == Scene::Reasoning && parent.is_none() {
            next.reasoning_initialized = true;
        }
        let mut changes = Vec::new();
        let label = match edit {
            Edit::Synthesize {kind, category, title, children, archive} => {
                if !matches!(kind, Kind::Hypothesis | Kind::Phenomenon | Kind::Anomaly | Kind::Card)
                    || title.trim().is_empty() || children.len() < 2 || children.iter().collect::<BTreeSet<_>>().len() != children.len()
                    || children.iter().any(|k| !known(k) || !map.contains_key(k)) {
                    return Err("请在当前画布框选至少两张不同的卡片".into());
                }
                let id = if kind == Kind::Card {
                    let id = fresh();
                    next.names.insert(id.clone(),title.trim().into());
                    if !category.trim().is_empty() {
                        next.documents.entry(id.clone()).or_default().properties.push(("卡片类型".into(),category.trim().into()));
                    }
                    id
                } else if kind == Kind::Anomaly {
                    let id = fresh();
                    next.names.insert(id.clone(),title.trim().into());
                    next.kinds.insert(id.clone(),Tool::Issues);
                    id
                } else {
                    let draft = crate::card_library::draft::CardDraft {
                        title, create: Some(kind), ..Default::default()
                    };
                    let (id, cmd) = draft.command(db, graph)?;
                    changes.extend(cmd.changes);
                    id
                };
                let mut at = map[&children[0]];
                if category.trim()=="关系" && kind==Kind::Card {
                    if !library.links.keys().any(|(a,b)|a!=b && children.contains(a) && children.contains(b)){
                        return Err("所选卡片之间没有连线，可选择普通组合".into());
                    }
                    for key in &children {
                        at.x=at.x.min(map[key].x);
                        at.y=at.y.min(map[key].y);
                    }
                    let layer=next.layers.entry(id.clone()).or_default();
                    for key in &children {
                        layer.offsets.insert(key.clone(),Point{x:map[key].x-at.x,y:map[key].y-at.y});
                    }
                }
                for key in &children {
                    next.detach(scene, parent, key, tree);
                }
                if kind == Kind::Anomaly {
                    next.functions.insert(id.clone(), children);
                } else {
                    next.sources.insert(id.clone(), children);
                }
                if !archive {
                    next.place(scene, parent, id, at, tree)?;
                }
                match kind { Kind::Hypothesis=>"归纳假设", Kind::Anomaly=>"汇总失败样例", Kind::Card=>"组成卡片", _=>"归纳现象" }
            }
            Edit::ImportReasoning(positions) => {
                if scene != Scene::Reasoning
                    || parent.is_some()
                    || self.reasoning_initialized
                    || !self.reasoning.is_empty()
                {
                    return Err("推理画布已有布局".into());
                }
                next.reasoning = positions
                    .into_iter()
                    .filter(|(k, p)| known(k) && point(*p))
                    .collect();
                "沿用推理画布布局"
            }
            Edit::Label { src, dst, label } => {
                if !map.contains_key(&src)
                    || !map.contains_key(&dst)
                    || !library.links.contains_key(&(src.clone(), dst.clone()))
                {
                    return Err("请在连线所在层修改关系文字".into());
                }
                let value = label.trim();
                if value.chars().count() > 120 || value.chars().any(char::is_control) {
                    return Err("关系名称限一行，最多 120 个字符".into());
                }
                next.set_label(&src, &dst, value);
                "修改连线文字"
            }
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
                next.sources.insert(id.clone(), children.clone());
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
                    || (!self.names.contains_key(&id) && !self.sources.contains_key(&id))
                    || (self.functions.contains_key(&id) && !self.is_sample_set(&id))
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
                let restore=library.find(&id).is_some_and(|f|f.label=="关系卡");
                let layout=tree.board(self,scene,Some(&id));
                let anchor=map[&id];
                for child in items {
                    if !occupied.contains_key(child) {
                        let at = layout.get(child).filter(|_|restore)
                            .map(|p|Point{x:anchor.x+p.x,y:anchor.y+p.y})
                            .unwrap_or_else(||layers::next_point(&occupied,self,0));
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
            Edit::Pair(inputs, versions) => {
                if versions
                    .iter()
                    .any(|(e, v)| !inputs.contains(e) || relations::membership(db, v, e).is_none())
                {
                    return Err("版本没有参与指定的实验".into());
                }
                if inputs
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
                if !versions.is_empty() {
                    next.comparison_versions.insert(key.clone(), versions);
                }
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
            Edit::PlaceConnected { src, dst, at } => {
                if !map.contains_key(&src)
                    || !known(&src)
                    || !known(&dst)
                    || src == dst
                    || self.functions.contains_key(&dst)
                    || !point(at)
                {
                    return Err("请选择另一张内容卡片".into());
                }
                if self
                    .connections
                    .get(&dst)
                    .is_some_and(|list| list.contains(&src))
                {
                    return Err("已有关联，请直接编辑原连线".into());
                }
                if !map.contains_key(&dst) {
                    next.place(scene, parent, dst.clone(), at, tree)?;
                }
                next.connections.entry(src).or_default().insert(dst);
                "放入并连接卡片"
            }
            Edit::Place(id, p) => {
                if !known(&id) || !point(p) {
                    return Err("找不到这张卡片".into());
                }
                next.place(scene, parent, id, p, tree)?;
                "摆放卡片"
            }
            Edit::RemoveSet(cards) => {
                if cards.is_empty() || cards.iter().any(|id| !map.contains_key(id)) {
                    return Err("请选择当前层的卡片".into());
                }
                for id in cards { next.detach(scene, parent, &id, tree); }
                "从本层移除所选卡片"
            }
            Edit::Remove(id) => {
                // Removing an instance never erases the document, citations or comparison recipe.
                next.detach(scene, parent, &id, tree);
                "归档到视图"
            }
            Edit::Discard(id) => {
                // The document and research records stay in the library.
                next.detach(scene, parent, &id, tree);
                next.connections.remove(&id);
                next.connections.values_mut().for_each(|t| { t.remove(&id); });
                next.connections.retain(|_, t| !t.is_empty());
                next.connection_labels.remove(&id);
                next.connection_labels.values_mut().for_each(|t| { t.remove(&id); });
                next.connection_labels.retain(|_, t| !t.is_empty());
                "从画布移除"
            }
            Edit::Connect { src, dst, add } if !self.functions.contains_key(&dst) => {
                if src == dst
                    || !known(&src)
                    || !known(&dst)
                    || !map.contains_key(&src)
                    || !map.contains_key(&dst)
                {
                    return Err("请选择同一层的两张不同卡片".into());
                }
                if add {
                    if self.connections.get(&dst).is_some_and(|s| s.contains(&src)) {
                        return Err("两张卡片已经相连".into());
                    }
                    next.connections.entry(src).or_default().insert(dst);
                } else if let Some(targets) = next.connections.get_mut(&src) {
                    targets.remove(&dst);
                    if targets.is_empty() {
                        next.connections.remove(&src);
                    }
                    next.set_label(&src, &dst, "");
                }
                "修改卡片连线"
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
                    if let Some(scopes) = next.comparison_versions.get_mut(&dst) {
                        scopes.remove(&src);
                        if scopes.is_empty() {
                            next.comparison_versions.remove(&dst);
                        }
                    }
                    next.set_label(&src, &dst, "");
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
            Edit::ImportExternalDef(def) => {
                def.validate()?;
                if let Some(known) = self.definition_at(&def.definition_id, &def.version) {
                    if known != &def {
                        return Err("该版本已注册。修改定义后请使用新的版本号".into());
                    }
                    return Err("该定义版本已存在，无需重复导入".into());
                }
                if let Some(previous) = next.external_defs.insert(def.definition_id.clone(), def) {
                    next.external_versions.entry(previous.definition_id.clone()).or_default()
                        .insert(previous.version.clone(), previous);
                }
                "导入外部功能卡定义"
            }
            Edit::NewExternal {
                id,
                title,
                definition_id,
                inputs,
                params,
                at,
            } => {
                if !id.starts_with("note_") || known(&id) || title.trim().is_empty() || !point(at) {
                    return Err("请填写有效的外部功能卡 ID 与标题".into());
                }
                let def = self
                    .external_defs
                    .get(&definition_id)
                    .ok_or_else(|| format!("未注册的外部功能卡定义 `{definition_id}`"))?;
                if inputs
                    .iter()
                    .any(|i| !known(i) || self.functions.contains_key(i) || !map.contains_key(i))
                    || inputs.iter().collect::<BTreeSet<_>>().len() != inputs.len()
                {
                    return Err("请选择画布上不同的内容卡作为输入".into());
                }
                let mut merged = def.default_params();
                for (k, v) in params {
                    merged.insert(k, v);
                }
                next.names.insert(id.clone(), title.trim().into());
                next.functions.insert(id.clone(), inputs);
                next.external_instances.insert(
                    id.clone(),
                    external::ExternalInstance {
                        definition_id,
                        definition_version: def.version.clone(),
                        parameters: merged,
                        result: None,
                    },
                );
                next.place(scene, parent, id, at, tree)?;
                "新建外部功能卡"
            }
            Edit::SetExternalParams { id, params } => {
                let Some(inst) = next.external_instances.get_mut(&id) else {
                    return Err("找不到目标外部功能卡实例".into());
                };
                inst.parameters = params;
                "修改外部功能卡参数"
            }
            Edit::UpgradeExternal { id, to_version } => {
                let Some(inst) = next.external_instances.get_mut(&id) else {
                    return Err("找不到目标外部功能卡实例".into());
                };
                let def = self
                    .external_defs
                    .get(&inst.definition_id)
                    .ok_or_else(|| "找不到该功能卡的最新定义".to_owned())?;
                if def.version != to_version {
                    return Err(format!(
                        "目标版本 v{to_version} 与当前已注册定义 v{} 不一致",
                        def.version
                    ));
                }
                inst.definition_version = def.version.clone();
                for (k, v) in def.default_params() {
                    inst.parameters.entry(k).or_insert(v);
                }
                "升级外部功能卡定义版本"
            }
            Edit::ApplyExternalResult { id, result } => {
                external::validate_result(db, self, &id, &result)?;
                let Some(inst) = next.external_instances.get_mut(&id) else {
                    return Err("找不到目标外部功能卡实例".into());
                };
                inst.result = Some(result);
                "采纳外部功能卡计算结果"
            }
        };
        changes.push(Change::Studio { before: self.clone(), after: next });
        Ok(Command::new(db, label, changes))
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
#[derive(Clone)]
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
/// Persistent slots, even when the source does not yet identify a commit.
/// Annotations are shared across placements. They never rewrite a run fingerprint.
pub const TRACE_FIELDS: [&str; 6] = ["代码仓库", "Git 提交号", "GitHub 编号", "改动说明", "配置与权重", "溯源依据"];
pub struct Library {
    origins: BTreeMap<Id,origins::Origin>,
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
        let ordinals = db
            .baselines
            .keys()
            .flat_map(|id| crate::version_numbers::numbers(db, id))
            .collect::<BTreeMap<_, _>>();
        let mut cards = Vec::new();
        for id in graph.ordered() {
            let n = &graph.nodes[id];
            let exp = db.experiments.get(id);
            let mut title = n.title.clone();
            if let Some(model) = crate::derive::baseline_of_version(db, id) {
                let body = crate::version_numbers::label_body(&model.name, &n.title);
                let detail = crate::version_numbers::split_number(body).map_or(body, |(_, s)| s);
                let number = if crate::version_numbers::is_model_root(db, id) {
                    "原模型".to_owned()
                } else {
                    ordinals
                        .get(id.as_str())
                        .map_or("未编号".into(), |n| format!("v{n}"))
                };
                title = format!("{} · {}", model.name, number);
                if !detail.is_empty() && detail != number {
                    title.push_str(&format!(" · {detail}"));
                }
            }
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
            if matches!(graph.locations.get(id), Some(crate::card_library::Location::Eval{..})) || db.comparisons.contains_key(id) {
                status=relations::result_source(db,id);
                body=format!("{status}\n{body}");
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
            if let Some(inst) = st.external_instances.get(id) {
                let def_name = inst.definition(st)
                    .map(|d| d.name.as_str())
                    .unwrap_or(inst.definition_id.as_str());
                let current_digest = external::compute_input_digest(db, st, id);
                let (status, body) = match &inst.result {
                    Some(res) => {
                        let status = if res.input_digest != current_digest {
                            format!("待重算 · v{}", inst.definition_version)
                        } else {
                            format!("已确认 · v{}", inst.definition_version)
                        };
                        (status, res.summary.clone())
                    }
                    None => (
                        format!("待计算 · v{}", inst.definition_version),
                        "连接输入卡后复制计算任务".into(),
                    ),
                };
                cards.push(Face {
                    id: id.clone(),
                    label: def_name.to_owned(),
                    title: name.clone(),
                    body,
                    meta: format!("外部功能卡 · {def_name}"),
                    experiment: false,
                    function: true,
                    status,
                });
                continue;
            }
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
            for eid in st.source_experiments(db, id) {
                links.entry((eid, id.clone())).or_insert_with(|| "来源实验".into());
            }
            if st.is_sample_set(id) {
                let samples = st.samples(db,id);
                if let Some(c) = cards.iter_mut().find(|c| c.id==*id) {
                    c.meta=format!("{} 张来源卡 · {} 条样例", inputs.len(),samples.len());
                    c.body=crate::issues::summary(&samples);
                }
                for a in samples {
                    links.entry((id.clone(),a.id.clone())).or_insert_with(||"收录样例".into());
                }
            }
            for i in inputs {
                links.insert(
                    (i.clone(), id.clone()),
                    format!("{}输入", st.external_instances.get(id)
                        .map(|inst| inst.definition(st).map_or(inst.definition_id.as_str(), |d| d.name.as_str()))
                        .unwrap_or_else(|| st.tool(id).label())),
                );
            }
        }
        let origins=origins::index(db,st,&mut links);
        for (id, flow) in &st.computations {
            graph.computations.insert(id.clone(), flow.clone());
            for target in &flow.targets {
                links
                    .entry((id.clone(), target.clone()))
                    .and_modify(|s| s.push_str(" · 计算图"))
                    .or_insert_with(|| "计算图".into());
            }
        }
        for (src, targets) in &st.connections {
            for dst in targets {
                let caption = st.connection_label(src, dst).unwrap_or("手动连线");
                links
                    .entry((src.clone(), dst.clone()))
                    .and_modify(|s| {
                        s.push_str(" · ");
                        s.push_str(caption);
                    })
                    .or_insert_with(|| caption.into());
            }
        }
        for ((src, dst), why) in &mut links {
            if !st.connections.get(src).is_some_and(|v| v.contains(dst)) {
                if let Some(text) = st.connection_label(src, dst) {
                    why.push_str(" · 备注：");
                    why.push_str(text);
                }
            }
        }
        for (id, sources) in &st.sources {
            for eid in st.source_experiments(db,id) {
                links.entry((eid,id.clone())).or_insert_with(||"来源实验".into());
            }
            for key in sources {
                links.insert((key.clone(), id.clone()), "归纳来源".into());
            }
        }
        for claim in db.claims.values() {
            for verdict in claim.verdict_ids.iter().filter_map(|v|db.verdicts.get(v)) {
                links.entry((verdict.experiment_id.clone(),claim.id.clone())).or_insert_with(||"判定引用".into());
            }
        }
        let tree = Hierarchy::build(db, &graph, st);
        for card in &mut cards {
            if let Some(sample) = db.anomalies.get(&card.id) {
                card.label = "失败样例".into();
                card.title = sample.headline();
                card.meta = format!("{} · {}",card.label,sample.issue_kind().label());
                card.status = sample.owners(db).iter().filter_map(|k|db.experiments.get(*k))
                    .map(|e|e.title.as_str()).collect::<Vec<_>>().join(" / ");
            }
            if graph.issue_cards.contains_key(&card.id) {
                card.label = "失败样例集".into();
            }
            if st.names.contains_key(&card.id)
                && !card.function
                && (!tree.children(&card.id).is_empty() || st.sources.contains_key(&card.id))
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
                    if value.trim()=="关系" && st.sources.contains_key(&card.id) {
                        card.label="关系卡".into();
                        let children=tree.children(&card.id);
                        let count=links.keys().filter(|(a,b)|children.contains(a)&&children.contains(b)).count();
                        card.meta=format!("{} 张子卡 · {count} 条关联",children.len());
                    } else {card.label=format!("自定 · {}",value.trim());}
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
            origins,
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
    compare_scoped(db, library, st, inputs, None)
}
fn compare_scoped(
    db: &Db,
    library: &Library,
    st: &Studio,
    inputs: &[Id],
    scopes: Option<&BTreeMap<Id, Id>>,
) -> Table {
    let scope = |id: &Id| scopes.and_then(|m| m.get(id)).map(String::as_str);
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
        if let Some(v) = scope(id) {
            names.push(format!(
                "{} · {}",
                card.title,
                crate::card_library::version_name(db, v)
            ));
            insert(
                "限定版本".into(),
                i,
                crate::card_library::version_name(db, v),
            );
            continue;
        }
        let result=card.status.starts_with("来源实验 · ") || card.status.starts_with("参照实验 · ");
        names.push(if result {format!("{}\n{}",card.status,card.title)}else{card.title.clone()});
        insert("类型".into(), i, card.label.clone());
        if !card.status.is_empty() {
            insert(if result {"实验归属"}else{"状态"}.into(), i, card.status.clone());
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
                    let v = scope(id);
                    relations::metrics(db, id, v)
                        .into_iter()
                        .filter(|c| {
                            v.is_none_or(|v| {
                                c.right
                                    .iter()
                                    .all(|eval| relations::owns_eval(db, v, id, eval))
                            })
                        })
                        .collect()
                }
            })
            .collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        for base in &options[0] {
            let Some((_, ev)) = base.right.first().and_then(|v| db.find_eval(v)) else {
                continue;
            };
            let analysis = base.analyze(db);
            let (Some(a), Some(_)) = (analysis.right_mean, analysis.delta) else {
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
                    let analysis = c.analyze(db);
                    if let (Some(v), Some(_)) = (analysis.right_mean, analysis.delta) {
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
    let mut aligned = results.len();
    if !inputs.is_empty()
        && inputs.iter().all(|k| {
            db.experiments.contains_key(k) || db.runs.contains_key(k) || db.find_eval(k).is_some()
        })
    {
        let mut buckets = BTreeMap::new();
        for (i, key) in inputs.iter().enumerate() {
            let values = if let Some((r, ev)) = db.find_eval(key) {
                vec![(r, ev)]
            } else {
                let runs = if let Some(r) = db.runs.get(key) {
                    vec![r]
                } else {
                    relations::comparison_runs(db, key, scope(key))
                };
                runs.into_iter()
                    .flat_map(|r| r.evals.iter().map(move |ev| (r, ev)))
                    .collect()
            };
            for (r, ev) in values {
                let unit = crate::notebook::raw_unit(db, ev).unwrap_or_default();
                let key = (
                    &ev.dataset_id,
                    &ev.dataset_version,
                    &ev.slice_id,
                    ev.slice_version,
                    &ev.metric,
                    &ev.protocol,
                    &ev.eval_script_version,
                    ev.sample_count,
                    unit,
                );
                let values = buckets
                    .entry(key)
                    .or_insert_with(|| vec![vec![]; inputs.len()]);
                values[i].push((r, ev));
            }
        }
        let mut separate = vec![];
        for ((dataset, dv, slice, sv, metric, protocol, script, n, unit), sets) in buckets {
            let slice = db
                .slices
                .get(slice)
                .filter(|s| s.version == sv)
                .map(|s| s.name.as_str())
                .unwrap_or("未命名切片");
            let dataset = db
                .datasets
                .get(dataset)
                .map(|d| d.name.as_str())
                .unwrap_or("数据集");
            let caption = format!(
                "{slice} · {metric}\n{dataset} v{dv} · 切片 v{sv} · {n} 样本\n{protocol} {script}"
            );
            let paired = sets.len() > 1
                && sets.iter().all(|s| s.len() == 1)
                && !protocol.is_empty()
                && !script.is_empty()
                && n > 0
                && !unit.is_empty()
                && sets
                    .iter()
                    .map(|s| &s[0].1.eval_id)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == sets.len();
            let row = sets
                .iter()
                .map(|set| {
                    set.iter()
                        .map(|(run, ev)| {
                            format!(
                                "{}\n{}",
                                display(ev.value, unit),
                                crate::card_library::version_name(db, &run.version_id)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .collect();
            if paired {
                if series.is_empty() {
                    series = sets.iter().map(|s| s[0].1.value).collect();
                }
                results.push((caption, row));
                aligned += 1;
            } else {
                separate.push((caption, row));
            }
        }
        if aligned == 0 && !separate.is_empty() {
            note = if inputs.len() < 2 {
                "拖入另一张卡连接到这里".into()
            } else {
                "按评测条件分列，未确认同口径的结果不计算差值".into()
            };
        } else if aligned > 0 && !note.starts_with("共同参照") {
            note = "按数据、切片、指标和评测条件对齐".into();
        }
        results.extend(separate);
    }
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
    pub progress: crate::workbench::Progress,
    pub comparisons: usize,
    pub todo: usize,
    pub recent: Vec<Id>,
    pub notes: Vec<Id>,
}
pub fn overview(db: &Db) -> Overview {
    let mut list = crate::notebook::index(db, "");
    let progress = crate::workbench::Progress::of(db);
    let measured = progress.complete;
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
        todo: progress.missing.len(),
        progress,
        recent: list.into_iter().map(|e| e.id).take(48).collect(),
        notes: notes.iter().take(48).map(|o| o.id.clone()).collect(),
    }
}
