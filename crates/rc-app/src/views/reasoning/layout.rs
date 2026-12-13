//! Per-project presentation only. Content, evidence and links always come from Db.
use super::*;
use rc_core::Pos;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Board {
    pub placed: BTreeMap<Id, Pos>,
    pub hidden: BTreeSet<Id>,
    #[serde(default)]
    order: Vec<Id>,
    #[serde(default)]
    pub stacked: BTreeSet<Kind>,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Layouts {
    #[serde(skip)]
    file: Option<PathBuf>,
    boards: BTreeMap<Id, Board>,
    #[serde(default)]
    pub folded: BTreeSet<Kind>,
    #[serde(skip)]
    dirty: bool,
}

impl Layouts {
    pub fn fold(&mut self, k: Kind, closed: bool) {
        if closed {
            self.folded.insert(k);
        } else {
            self.folded.remove(&k);
        }
        self.dirty = true;
    }

    pub fn save(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        self.dirty = false;
        let Some(file) = &self.file else {
            return Ok(());
        };
        let write = || -> std::io::Result<()> {
            let parent = file.parent().unwrap();
            fs::create_dir_all(parent)?;
            let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
            tmp.write_all(&serde_json::to_vec(&self)?)?;
            tmp.persist(file)?;
            Ok(())
        };
        write().map_err(|e| format!("未能在本机保存画布布局，研究记录未受影响。{e}"))
    }
}

pub(crate) const PORTABLE_LAYOUT: &str = "presentation/reasoning.json";
fn local_path(dir: &Path, project: &Path, id: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut key = std::collections::hash_map::DefaultHasher::new();
    (project, id).hash(&mut key);
    dir.join("reasoning")
        .join(format!("{:016x}.json", key.finish()))
}

// Restored projects carry an immutable starting layout. Local edits are
// independent, including when the same backup is restored a second time.
pub(crate) fn layout_source(
    dir: &Path,
    project: &Path,
    id: &str,
) -> std::io::Result<Option<PathBuf>> {
    for file in [local_path(dir, project, id), project.join(PORTABLE_LAYOUT)] {
        if file.try_exists()? {
            if !file.symlink_metadata()?.is_file()
                || file.parent().unwrap().symlink_metadata()?.is_symlink()
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "推理画布布局文件无效",
                ));
            }
            return Ok(Some(file));
        }
    }
    Ok(None)
}

pub(crate) fn validate_layout(file: &Path) -> std::io::Result<()> {
    serde_json::from_reader::<_, Layouts>(std::io::BufReader::new(fs::File::open(file)?))?;
    Ok(())
}

impl Canvas {
    pub(crate) fn original_layout(
        &self,
        library: &rc_core::studio::Library,
    ) -> BTreeMap<Id, rc_core::studio::Point> {
        let Some(board) = self.layouts.boards.get("") else {
            return BTreeMap::new();
        };
        board
            .placed
            .iter()
            .filter(|(id, _)| !board.hidden.contains(*id) && library.find(id).is_some())
            .map(|(id, p)| {
                (
                    id.clone(),
                    rc_core::studio::Point {
                        x: p.x * 1.45,
                        y: p.y * 1.55,
                    },
                )
            })
            .collect()
    }
    pub fn load_layouts(&mut self, dir: &Path, project: &Path, id: &str) -> Result<(), String> {
        let path = local_path(dir, project, id);
        let source =
            layout_source(dir, project, id).map_err(|e| format!("无法读取画布布局。{e}"))?;
        let mut state: Layouts = match source.map(fs::read).transpose() {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("无法读取画布布局，保留原文件。{e}"))?,
            Ok(None) => Layouts::default(),
            Err(e) => return Err(format!("无法读取画布布局。{e}")),
        };
        state.file = Some(path);
        self.layouts = state;
        Ok(())
    }

    pub(super) fn board(&self) -> Option<&Board> {
        self.layouts.boards.get(&self.center)
    }

    fn change(&mut self) -> &mut Board {
        self.layouts.dirty = true;
        self.layouts.boards.entry(self.center.clone()).or_default()
    }

    pub(super) fn members(&self, graph: &Graph) -> BTreeSet<Id> {
        let mut members = graph
            .neighbours
            .get(&self.center)
            .cloned()
            .unwrap_or_default();
        members.retain(|id| self.in_scope(graph, id));
        if let Some(b) = self.board() {
            members.retain(|i| !b.hidden.contains(i));
            members.extend(
                b.placed
                    .keys()
                    .filter(|i| graph.nodes.contains_key(*i))
                    .cloned(),
            );
        }
        if graph.nodes.contains_key(&self.center) {
            members.insert(self.center.clone());
        }
        members
    }

    pub(super) fn select(&mut self, id: &str) {
        self.selected = id.to_owned();
        self.picked = !id.is_empty();
    }

    pub(super) fn deselect(&mut self) {
        self.picked = false;
        self.selected = self.center.clone();
    }

    pub(super) fn remove(&mut self, graph: &Graph) {
        let id = self.selected.clone();
        if !self.picked || id == self.center {
            return;
        }
        let linked = graph
            .neighbours
            .get(&self.center)
            .is_some_and(|set| set.contains(&id));
        let board = self.change();
        board.placed.remove(&id);
        board.order.retain(|key| key != &id);
        if linked {
            board.hidden.insert(id);
        }
        self.deselect();
        self.camera.request_fit();
    }

    pub(super) fn place(&mut self, id: &str, pos: Pos) {
        let board = self.change();
        board.hidden.remove(id);
        if !board.placed.contains_key(id) {
            board.order.push(id.into());
        }
        board.placed.insert(id.into(), pos);
        self.select(id);
    }

    pub(super) fn comparison(&self, graph: &Graph) -> Option<Vec<Id>> {
        // Never silently select two from a larger or paginated result set.
        let board = self.board()?;
        let mut ids: Vec<_> = self
            .members(graph)
            .into_iter()
            .filter(|id| graph.nodes[id].kind == Kind::Experiment)
            .take(3)
            .collect();
        // Only offer comparison for cards the researcher placed, plus the
        // chosen center. Do not collect implicit neighbours across pages.
        if ids
            .iter()
            .any(|id| id != &self.center && !board.placed.contains_key(id))
        {
            return None;
        }
        if ids.len() != 2 {
            return None;
        }
        if !self.center.is_empty() && ids.contains(&self.center) {
            ids.sort_by_key(|id| id != &self.center);
            return Some(ids);
        }
        // Layouts created before ordering was stored use reading order.
        ids.sort_by(|a, b| {
            let rank = |id: &Id| {
                board
                    .order
                    .iter()
                    .position(|i| i == id)
                    .map(|i| i + 1)
                    .unwrap_or(0)
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| board.placed[a].x.total_cmp(&board.placed[b].x))
                .then_with(|| board.placed[a].y.total_cmp(&board.placed[b].y))
        });
        Some(ids)
    }

    pub(super) fn stackable(&self, graph: &Graph) -> BTreeSet<Kind> {
        let mut seen = BTreeSet::new();
        self.members(graph)
            .into_iter()
            .filter(|id| id != &self.center)
            .map(|id| graph.nodes[&id].kind)
            .filter(|&k| !seen.insert(k))
            .collect()
    }

    pub(super) fn fold_cards(&mut self, kinds: BTreeSet<Kind>) {
        self.change().stacked = kinds;
        self.deselect();
        self.camera.request_fit();
    }

    pub(super) fn unfold_kind(&mut self, kind: Kind) {
        if self.board().is_some_and(|b| b.stacked.contains(&kind)) {
            self.change().stacked.remove(&kind);
            self.camera.request_fit();
        }
    }

    pub(super) fn arrange(&mut self, graph: &Graph) {
        let mut ids = self.members(graph);
        ids.remove(&self.center);
        let linked = graph.neighbours.get(&self.center);
        let mut next = BTreeMap::new();
        let free = self.center.is_empty();
        let mut order: Vec<_> = graph
            .ordered()
            .into_iter()
            .filter(|id| {
                ids.contains(*id)
                    && !(self.in_scope(graph, id) && linked.is_some_and(|set| set.contains(*id)))
            })
            .collect();
        // Put the common reasoning sequence in reading order, then group by type.
        let sequence = [
            Kind::Gap,
            Kind::Question,
            Kind::Hypothesis,
            Kind::Prediction,
            Kind::Experiment,
            Kind::Observation,
            Kind::Phenomenon,
            Kind::Verdict,
            Kind::Claim,
        ];
        order.sort_by_key(|id| {
            sequence
                .iter()
                .position(|k| *k == graph.nodes[*id].kind)
                .unwrap_or(sequence.len())
        });
        let columns = ((order.len() as f32 * 0.9).sqrt().ceil() as usize).max(1);
        for (i, id) in order.into_iter().enumerate() {
            let x = (i % columns) as f32 * 350. - if free { 0. } else { 350. };
            let y = (i / columns) as f32 * 170. + if free { 0. } else { 380. };
            next.insert(id.clone(), Pos::new(x, y));
        }
        self.change().placed = next;
        self.change().stacked.clear();
        self.camera.request_fit();
    }
}
