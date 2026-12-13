//! Containment is distinct from citations, scientific edges and comparison inputs.
//! Native children are recomputed from typed ownership. A manual layout only
//! stores offsets, hidden native entries and user-created memberships.
use super::*;
type Board = BTreeMap<Id, Point>;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub members: Board,
    pub offsets: Board,
    pub hidden: BTreeSet<Id>,
}
#[derive(Default)]
pub struct Hierarchy {
    order: BTreeMap<Id, Vec<Id>>,
    boards: BTreeMap<Id, Board>,
    // Include hidden children for cycle checks, so restoring them is always safe.
    all: BTreeMap<Id, Vec<Id>>,
    native: BTreeMap<Id, BTreeSet<Id>>,
    parents: BTreeMap<Id, Vec<Id>>,
    empty: Board,
    merged: Option<Board>,
}
pub(super) fn grid(i: usize, wide: bool) -> Point {
    Point {
        x: 24. + (i % 2) as f32 * if wide { 384. } else { 328. },
        y: 24. + (i / 2) as f32 * if wide { 236. } else { 194. },
    }
}
pub(super) fn next_point(map: &Board, st: &Studio, start: usize) -> Point {
    let wide = map.keys().any(|k| st.functions.contains_key(k));
    (start..)
        .map(|i| grid(i, wide))
        .find(|p| {
            map.iter().all(|(id, q)| {
                let (w, h) = if st.functions.contains_key(id) {
                    (363., 226.)
                } else {
                    (311., 184.)
                };
                p.x >= q.x + w
                    || p.y >= q.y + h
                    || q.x >= p.x + if wide { 363. } else { 311. }
                    || q.y >= p.y + if wide { 226. } else { 184. }
            })
        })
        .unwrap()
}
impl Hierarchy {
    pub fn board<'a>(&'a self, st: &'a Studio, scene: Scene, parent: Option<&str>) -> &'a Board {
        match parent {
            Some(p) => self.boards.get(p).unwrap_or(&self.empty),
            None if scene == Scene::Mixed => self.merged.as_ref().unwrap_or(&st.mixed),
            None => st.board(scene),
        }
    }
    pub fn children(&self, id: &str) -> &[Id] {
        self.order.get(id).map(Vec::as_slice).unwrap_or_default()
    }
    pub fn parents(&self, id: &str) -> &[Id] {
        self.parents.get(id).map(Vec::as_slice).unwrap_or_default()
    }
    fn is_native(&self, parent: &str, id: &str) -> bool {
        self.native.get(parent).is_some_and(|v| v.contains(id))
    }
    pub fn would_cycle(&self, parent: &str, id: &str) -> bool {
        if parent == id {
            return true;
        }
        if !self.all.contains_key(id) {
            return false;
        }
        let mut pending = vec![id];
        let mut visited = BTreeSet::new();
        while let Some(cur) = pending.pop() {
            if cur == parent {
                return true;
            }
            if visited.insert(cur) {
                if let Some(children) = self.all.get(cur) {
                    pending.extend(children.iter().map(String::as_str));
                }
            }
        }
        false
    }
    pub(super) fn build(db: &Db, graph: &CardLibrary, st: &Studio) -> Self {
        use crate::card_library::Location;
        let mut result = Self::default();
        // Read older two-board projects without writing on open. Keep the primary
        // position of a shared object and move only the old comparison cluster.
        if !st.compare.is_empty() {
            let mut root = st.mixed.clone();
            let extra = st
                .compare
                .iter()
                .filter(|(id, _)| !st.mixed.contains_key(*id));
            let bottom = st.mixed.values().map(|p| p.y + 248.).reduce(f32::max);
            let top = extra.clone().map(|(_, p)| p.y).reduce(f32::min);
            let dy = bottom.zip(top).map_or(0., |(a, b)| (a - b).max(0.));
            for (id, at) in extra {
                root.insert(
                    id.clone(),
                    Point {
                        x: at.x,
                        y: at.y + dy,
                    },
                );
            }
            result.merged = Some(root);
        }
        let known = |id: &str| graph.nodes.contains_key(id) || st.names.contains_key(id);
        let mut add = |parent: &str, id: &str| {
            if known(parent)
                && known(id)
                && !result.would_cycle(parent, id)
                && result
                    .native
                    .entry(parent.into())
                    .or_default()
                    .insert(id.into())
            {
                result.all.entry(parent.into()).or_default().push(id.into());
            }
        };
        for (id, sources) in &st.sources {
            for child in sources {
                add(id, child);
            }
        }
        for c in db.comparisons.values() {
            for e in c.experiment_ids(db) {
                add(&e, &c.id);
            }
            for eval in c.eval_ids() {
                add(&c.id, eval);
            }
        }
        for a in db.anomalies.values() {
            for owner in a.owners(db) {
                add(owner, &a.id);
            }
        }
        for (id, experiment) in &graph.issue_cards {
            add(experiment, id);
            for anomaly in db
                .anomalies
                .values()
                .filter(|a| a.owners(db).into_iter().any(|e| e == experiment))
            {
                add(id, &anomaly.id);
            }
        }
        for o in db.observations.values() {
            for e in &o.experiment_ids {
                add(e, &o.id);
            }
        }
        for v in db.verdicts.values() {
            add(&v.experiment_id, &v.id);
        }
        for e in db.experiments.keys() {
            for (run, _) in db.links.runs_of(e) {
                add(e, run);
            }
        }
        for c in db.run_contexts.values() {
            add(&c.run_id, &c.id);
        }
        for (id, loc) in &graph.locations {
            match loc {
                Location::Eval { run } => add(run, id),
                Location::Step { map, node } => {
                    if let Some(m) = db.method_maps.get(map) {
                        if let Some(n) = m.nodes.iter().find(|v| v.id == *node) {
                            if let Some(parent) = &n.parent_id {
                                if let Some((pid,_))=graph.locations.iter().find(|(_,l)|matches!(l,Location::Step{map:key,node:k} if key==map && k==parent)){add(pid,id);}
                            } else {
                                add(map, id);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for (id, f) in &graph.frameworks {
            for map in &f.maps {
                add(id, map);
            }
        }
        for s in db.slices.values() {
            add(&s.dataset_id, &s.id);
        }
        for q in db.questions.values() {
            if let Some(p) = &q.parent_id {
                add(p, &q.id);
            }
        }
        for c in db.cards.values() {
            if let Some(p) = &c.parent_id {
                add(p, &c.id);
            }
        }
        for h in db.predictions.values() {
            add(&h.hypothesis_id, &h.id);
        }
        for v in db.versions.values() {
            if let Some(b) = &v.baseline_id {
                add(b, &v.id);
            }
            if let Some(s) = db.snapshot_of_version(&v.id) {
                for c in &s.components {
                    if c.parent_lineage_id.is_none() {
                        add(&v.id, &c.lineage_id);
                    }
                }
            }
        }
        // A shared module only inherits submodules present in every snapshot using it.
        // A difference between versions must not be propagated to another version.
        for (id, loc) in &graph.locations {
            if let Location::Component { versions } = loc {
                let mut sets = versions
                    .iter()
                    .filter_map(|v| db.snapshot_of_version(v))
                    .map(|s| {
                        s.components
                            .iter()
                            .filter(|c| c.parent_lineage_id.as_ref() == Some(id))
                            .map(|c| &c.lineage_id)
                            .collect::<BTreeSet<_>>()
                    });
                if let Some(mut same) = sets.next() {
                    for set in sets {
                        same.retain(|k| set.contains(k));
                    }
                    for child in same {
                        add(id, child);
                    }
                }
            }
        }
        for (id, inputs) in &st.functions {
            for input in inputs {
                add(id, input);
            }
        }
        for (id, layer) in &st.layers {
            if !known(id) {
                continue;
            }
            for child in layer.members.keys() {
                if known(child) && !result.is_native(id, child) && !result.would_cycle(id, child) {
                    result
                        .all
                        .entry(id.clone())
                        .or_default()
                        .push(child.clone());
                }
            }
        }
        for (id, children) in &result.all {
            let mut map = Board::new();
            let layer = st.layers.get(id);
            let wide = children.iter().any(|i| st.functions.contains_key(i));
            let mut missing = Vec::new();
            for child in children {
                if layer.is_some_and(|l| l.hidden.contains(child)) {
                    continue;
                }
                if let Some(pt) = layer
                    .and_then(|l| l.members.get(child).or_else(|| l.offsets.get(child)))
                    .filter(|p| p.x.is_finite() && p.y.is_finite())
                {
                    map.insert(child.clone(), *pt);
                } else {
                    missing.push(child);
                }
                result
                    .parents
                    .entry(child.clone())
                    .or_default()
                    .push(id.clone());
            }
            let default_grid = map.is_empty();
            for (i, child) in missing.into_iter().enumerate() {
                let at = if default_grid {
                    grid(i, wide)
                } else {
                    next_point(&map, st, i)
                };
                map.insert(child.clone(), at);
            }
            let mut order = map.keys().cloned().collect::<Vec<_>>();
            order.sort_by(|a, b| {
                map[a]
                    .y
                    .total_cmp(&map[b].y)
                    .then(map[a].x.total_cmp(&map[b].x))
            });
            result.order.insert(id.clone(), order);
            result.boards.insert(id.clone(), map);
        }
        result
    }
}
impl Studio {
    pub(super) fn place(
        &mut self,
        scene: Scene,
        parent: Option<&str>,
        id: Id,
        p: Point,
        tree: &Hierarchy,
    ) -> Result<(), String> {
        if let Some(key) = parent {
            if tree.would_cycle(key, &id) {
                return Err("这张卡是当前卡片或它的上层，不能放入。可以在正文中引用它。".into());
            }
            let layer = self.layers.entry(key.into()).or_default();
            layer.hidden.remove(&id);
            if tree.is_native(key, &id) {
                layer.offsets.insert(id, p);
            } else {
                layer.members.insert(id, p);
            }
        } else {
            self.board_mut(scene).insert(id, p);
        }
        Ok(())
    }
    pub(super) fn detach(
        &mut self,
        scene: Scene,
        parent: Option<&str>,
        id: &str,
        tree: &Hierarchy,
    ) {
        if let Some(key) = parent {
            let layer = self.layers.entry(key.into()).or_default();
            layer.members.remove(id);
            layer.offsets.remove(id);
            if tree.is_native(key, id) {
                layer.hidden.insert(id.into());
            }
        } else {
            self.board_mut(scene).remove(id);
            // Older projects merge the comparison board into the mixed root.
            if scene == Scene::Mixed {
                self.compare.remove(id);
            }
        }
    }
}

impl crate::MethodMap {
    /// Preserve both node ids, evidence mappings and every original edge.
    pub fn group_steps(&mut self, first: &str, second: &str, title: &str) -> Result<Id, String> {
        use crate::{MethodNode, MethodNodeKind, Pos, ProvenanceOrigin};
        let a = self
            .nodes
            .iter()
            .position(|n| n.id == first)
            .ok_or("起点已不存在")?;
        let b = self
            .nodes
            .iter()
            .position(|n| n.id == second)
            .ok_or("目标已不存在")?;
        if a == b || self.nodes[a].parent_id != self.nodes[b].parent_id || title.trim().is_empty() {
            return Err("请选择同一层的两个步骤并填写组合名称".into());
        }
        let id = format!("mn_{}", crate::now_ms());
        if self.nodes.iter().any(|n| n.id == id) {
            return Err("节点编号冲突，请重试".into());
        }
        let parent_id = self.nodes[b].parent_id.clone();
        let pos = self.nodes[b].pos;
        let order = if self.nodes[a].pos.x < self.nodes[b].pos.x {
            [a, b]
        } else {
            [b, a]
        };
        for (i, k) in order.into_iter().enumerate() {
            self.nodes[k].parent_id = Some(id.clone());
            self.nodes[k].pos = Pos::new(40. + i as f32 * 235., 60.);
        }
        self.nodes.push(MethodNode {
            id: id.clone(),
            parent_id,
            title: title.trim().into(),
            kind: MethodNodeKind::Module,
            summary: String::new(),
            origin: ProvenanceOrigin::Inferred,
            source_ref: None,
            code_ref: None,
            exit_condition: None,
            pos,
        });
        Ok(id)
    }

    pub fn visible_edges(&self, parent: Option<&str>) -> Vec<crate::MethodEdge> {
        let parents: BTreeMap<_, _> = self
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.parent_id.as_deref()))
            .collect();
        let visible = |id: &str| -> Option<Id> {
            let mut node = *parents.get_key_value(id)?.0;
            for _ in 0..parents.len() {
                let p = *parents.get(node)?;
                if p == parent {
                    return Some(node.into());
                }
                node = p?;
            }
            None
        };
        self.edges
            .iter()
            .filter_map(|e| {
                let from = visible(&e.from)?;
                let to = visible(&e.to)?;
                if from == to && e.from != e.to {
                    return None;
                }
                Some(crate::MethodEdge {
                    from,
                    to,
                    ..e.clone()
                })
            })
            .collect()
    }
}
