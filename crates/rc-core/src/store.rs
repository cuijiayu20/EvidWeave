//! 存储（设计.md V5.2 §5）：一个实体一个 JSON 文件，加载后放进内存索引 `Db`。
//!
//! 项目文件夹：
//! ```text
//! project.json
//! entities/<kind.dir()>/<id>.json
//! entities/docs/gap.json
//! entities/docs/contribution.json
//! links/links.jsonl
//! ```
//! 空间文件夹：根文件是 `space.json`，实体直接放在 `domain/`、`papers/`、`materials/`、`questions/`、`inbox/` 这类目录下，
//! 空间层 links 同样在 `links/links.jsonl`。
//! 所有写入先写 `.tmp` 再改名，崩溃时不会留下半个文件。

use crate::fingerprint;
use crate::links::{Layer, LinkSet};
use crate::model::*;
use crate::{new_id, now_ms, SCHEMA_VERSION};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const PROJECT_FILE: &str = "project.json";
pub const SPACE_FILE: &str = "space.json";
/// 以下都是相对项目（或空间）根目录的路径。
pub const GAPDOC_FILE: &str = "entities/docs/gap.json";
pub const CONTRIBUTION_FILE: &str = "entities/docs/contribution.json";
pub const LINKS_FILE: &str = "links/links.jsonl";
/// 项目层实体的根目录；空间层实体直接放在根目录下。
pub const ENTITIES_DIR: &str = "entities";

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("{0}")]
    Invalid(String),
    #[error("{}: {source}", .path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{}: {source}", .path.display())]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{} 不是项目也不是空间文件夹（缺 project.json / space.json）", .0.display())]
    NotAWorkspace(PathBuf),
    #[error("{} 里已经有项目或空间了", .0.display())]
    Exists(PathBuf),
    #[error("磁盘格式版本 {found} 比本程序支持的 {supported} 新，请升级")]
    TooNew { found: u32, supported: u32 },
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        StoreError::Invalid(format!("JSON 处理失败：{e}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Warn,
    Error,
}

/// 加载或校验时发现的问题。不中断加载，交给界面和 `rc-cli validate` 展示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub level: Level,
    /// 文件路径或实体 ID。
    pub at: String,
    pub message: String,
}

impl Issue {
    pub fn error(at: impl Into<String>, message: impl Into<String>) -> Self {
        Issue {
            level: Level::Error,
            at: at.into(),
            message: message.into(),
        }
    }
    pub fn warn(at: impl Into<String>, message: impl Into<String>) -> Self {
        Issue {
            level: Level::Warn,
            at: at.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let tag = match self.level {
            Level::Warn => "警告",
            Level::Error => "错误",
        };
        write!(f, "[{tag}] {}: {}", self.at, self.message)
    }
}

/// 能放进 `Db` 某张表的实体。
pub trait Tabled: Entity {
    fn table(db: &Db) -> &BTreeMap<Id, Self>;
    fn table_mut(db: &mut Db) -> &mut BTreeMap<Id, Self>;
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

macro_rules! db {
    ($($f:ident: $t:ty),* $(,)?) => {
        /// 一个项目（或空间）的全部内容。BTreeMap 让遍历顺序稳定。
        #[derive(Debug, Clone, Default)]
        pub struct Db {
            pub project: Option<Project>,
            pub space: Option<Space>,
            pub gap_doc: GapDoc,
            pub contribution_doc: ContributionDoc,
            pub links: LinkSet,
            $(pub $f: BTreeMap<Id, $t>,)*
        }

        $(impl Tabled for $t {
            fn table(db: &Db) -> &BTreeMap<Id, Self> { &db.$f }
            fn table_mut(db: &mut Db) -> &mut BTreeMap<Id, Self> { &mut db.$f }
        })*

        impl Db {
            /// 本层里是否有这个 ID（限定 ID 一律返回 false；`lin_` 支持跨历史快照索引）。
            pub fn contains(&self, id: &str) -> bool {
                let Some(kind) = Kind::of_id(id) else { return false };
                if is_qualified(id) {
                    return false;
                }
                match kind {
                    Kind::Project => self.project.as_ref().is_some_and(|p| p.id == id),
                    Kind::Space => self.space.as_ref().is_some_and(|s| s.id == id),
                    Kind::Lineage => self.lineages.contains_key(id) || self.resolve_lineage(id).is_some(),
                    $(k if k == <$t as Entity>::KIND => self.$f.contains_key(id),)*
                    _ => false,
                }
            }

            /// 各表条目数，按 Kind 排列。
            pub fn counts(&self) -> Vec<(Kind, usize)> {
                vec![$((<$t as Entity>::KIND, self.$f.len()),)*]
            }
        }

        impl Store {
            fn load_tables(&self, db: &mut Db, issues: &mut Vec<Issue>) {
                $(self.load_table::<$t>(&mut db.$f, issues);)*
            }

            /// 把内存里的全部内容写盘。不会删除磁盘上多出来的文件，删除走 [`Store::delete`]。
            pub fn save_all(&self, db: &Db) -> Result<(), StoreError> {
                if let Some(p) = &db.project {
                    self.save_project(p)?;
                    self.save_gap_doc(&db.gap_doc)?;
                    if db.contribution_doc.answers.iter().any(|a| !a.text.is_empty() || !a.claim_ids.is_empty() || !a.verdict_ids.is_empty()) {
                        self.save_contribution_doc(&db.contribution_doc)?;
                    }
                }
                if let Some(s) = &db.space {
                    self.save_space(s)?;
                }
                $(for e in db.$f.values() { self.save(e)?; })*
                self.save_links(&db.links)
            }
        }
    };
}

db! {
    models: Model,
    cards: Card,
    edges: Edge,
    graphs: ComputeGraph,
    gaps: Gap,
    versions: ModelVersion,
    runs: Run,
    experiments: Experiment,
    verdicts: Verdict,
    claims: Claim,
    questions: Question,
    hypotheses: Hypothesis,
    anomalies: Anomaly,
    patterns: ErrorPattern,
    decisions: Decision,
    inbox: InboxItem,
    materials: Material,
    method_maps: MethodMap,
    baselines: Baseline,
    snapshots: StructureSnapshot,
    lineages: LineageMeta,
    traces: Trace,
    papers: Paper,
    domain_revs: DomainRevision,
    phenomena: Phenomenon,
    solutions: Solution,
    criteria: Criterion,
    datasets: Dataset,
    slices: Slice,
    comparisons: crate::Comparison,
    observations: crate::Observation,
    predictions: crate::Prediction,
    revisions: crate::Revision,
    run_contexts: crate::RunContext,
}

impl Db {
    pub fn layer(&self) -> Layer {
        if self.space.is_some() {
            Layer::Space
        } else {
            Layer::Project
        }
    }

    pub fn get<T: Tabled>(&self, id: &str) -> Option<&T> {
        T::table(self).get(id)
    }

    pub fn all<'a, T: Tabled + 'a>(&'a self) -> impl Iterator<Item = &'a T> {
        T::table(self).values()
    }

    /// 插入或覆盖，返回旧值（撤销用）。
    pub fn put<T: Tabled>(&mut self, e: T) -> Option<T> {
        T::table_mut(self).insert(e.id().to_string(), e)
    }

    pub fn take<T: Tabled>(&mut self, id: &str) -> Option<T> {
        T::table_mut(self).remove(id)
    }

    pub fn model_of_kind(&self, kind: ModelKind) -> Option<&Model> {
        let wanted = self.project.as_ref().map(|p| match kind {
            ModelKind::Domain => &p.domain_model_id,
            ModelKind::Ideal => &p.ideal_model_id,
        });
        match wanted {
            Some(id) => self.models.get(id),
            None => self.models.values().find(|m| m.kind == kind),
        }
    }

    /// 跨历史快照解析 `lin_` 组件（即使最新版本已删除该组件，仍可从历史快照找回）。
    pub fn resolve_lineage<'a>(
        &'a self,
        lineage_id: &str,
    ) -> Option<(&'a StructureSnapshot, &'a BaselineComponent)> {
        let mut snaps: Vec<&StructureSnapshot> = self.snapshots.values().collect();
        snaps.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        for snap in snaps {
            if let Some(comp) = snap.components.iter().find(|c| c.lineage_id == lineage_id) {
                return Some((snap, comp));
            }
        }
        None
    }

    /// 按 `eval_id` 反查所属 Run 和切片评测记录。
    pub fn find_eval<'a>(&'a self, eval_id: &str) -> Option<(&'a Run, &'a EvalRecord)> {
        let mut matches = self.runs.values().flat_map(|run| {
            run.evals.iter().filter(move |ev| ev.eval_id == eval_id).map(move |ev| (run, ev))
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    /// 查找版本的只读结构快照。
    pub fn snapshot_of_version(&self, version_id: &str) -> Option<&StructureSnapshot> {
        let v = self.versions.get(version_id)?;
        let sid = v.snapshot_id.as_deref()?;
        self.snapshots.get(sid)
    }

    /// 某张卡的直接子卡，按标题排序（画布布局另存在 pos 里）。
    pub fn children(&self, card_id: &str) -> Vec<&Card> {
        let mut v: Vec<&Card> = self
            .cards
            .values()
            .filter(|c| c.parent_id.as_deref() == Some(card_id))
            .collect();
        v.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));
        v
    }

    /// 两张卡之间（同一父卡下）的连线。
    pub fn edges_in(&self, model_id: &str) -> impl Iterator<Item = &Edge> {
        let model_id = model_id.to_string();
        self.edges.values().filter(move |e| e.model_id == model_id)
    }

    /// 有编号的实体（E-3、H-2、S-1 这类）的下一个编号。
    pub fn next_seq(&self, kind: Kind) -> u32 {
        let max = match kind {
            Kind::Experiment => self.experiments.values().map(|e| e.seq).max(),
            Kind::Claim => self.claims.values().map(|e| e.seq).max(),
            Kind::Question => self.questions.values().map(|e| e.seq).max(),
            Kind::Hypothesis => self.hypotheses.values().map(|e| e.seq).max(),
            Kind::Solution => self.solutions.values().map(|e| e.seq).max(),
            _ => None,
        };
        max.unwrap_or(0) + 1
    }
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Store { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn layer(&self) -> Option<Layer> {
        if self.root.join(PROJECT_FILE).is_file() {
            Some(Layer::Project)
        } else if self.root.join(SPACE_FILE).is_file() {
            Some(Layer::Space)
        } else {
            None
        }
    }

    /// 实体目录的上一级：项目是 `entities/`，空间是根目录本身（§5）。
    fn entities_root(&self) -> PathBuf {
        if self.root.join(SPACE_FILE).is_file() && !self.root.join(PROJECT_FILE).exists() {
            self.root.clone()
        } else {
            self.root.join(ENTITIES_DIR)
        }
    }

    pub fn entity_path(&self, kind: Kind, id: &str) -> PathBuf {
        self.entities_root()
            .join(kind.dir())
            .join(format!("{id}.json"))
    }

    pub fn save<T: Entity>(&self, e: &T) -> Result<(), StoreError> {
        write_json(&self.entity_path(T::KIND, e.id()), e)
    }

    pub fn delete(&self, kind: Kind, id: &str) -> Result<(), StoreError> {
        let p = self.entity_path(kind, id);
        match fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_err(&p, e)),
        }
    }

    pub fn save_links(&self, links: &LinkSet) -> Result<(), StoreError> {
        write_atomic(&self.root.join(LINKS_FILE), links.to_jsonl().as_bytes())
    }

    pub fn save_project(&self, p: &Project) -> Result<(), StoreError> {
        write_json(&self.root.join(PROJECT_FILE), p)
    }

    pub fn save_space(&self, s: &Space) -> Result<(), StoreError> {
        write_json(&self.root.join(SPACE_FILE), s)
    }

    pub fn save_gap_doc(&self, g: &GapDoc) -> Result<(), StoreError> {
        write_json(&self.root.join(GAPDOC_FILE), g)
    }

    pub fn save_contribution_doc(&self, c: &ContributionDoc) -> Result<(), StoreError> {
        write_json(&self.root.join(CONTRIBUTION_FILE), c)
    }

    /// 复用相同内容哈希的只读结构快照；不同结构才写入新快照。
    pub fn save_snapshot_dedup(
        &self,
        db: &mut Db,
        mut snap: StructureSnapshot,
    ) -> Result<Id, StoreError> {
        snap.hash = snap.compute_hash();
        if let Some(existing) = db
            .snapshots
            .values()
            .find(|s| s.baseline_id == snap.baseline_id && s.hash == snap.hash)
        {
            return Ok(existing.id.clone());
        }
        let id = snap.id.clone();
        self.save(&snap)?;
        db.put(snap);
        Ok(id)
    }

    /// 空间共享领域卡按引用留版：同一 `(card_id, rev)` 只保存一份只读修订。
    pub fn pin_domain_revision(
        &self,
        space_db: &mut Db,
        card: &Card,
    ) -> Result<DomainRevision, StoreError> {
        if let Some(existing) = space_db
            .domain_revs
            .values()
            .find(|r| r.card_id == card.id && r.rev == card.rev)
            .cloned()
        {
            return Ok(existing);
        }
        let rev = DomainRevision {
            id: format!("drev_{}_r{}", card.id.trim_start_matches("card_"), card.rev),
            card_id: card.id.clone(),
            rev: card.rev,
            title: card.title.clone(),
            role: card.role,
            body: card.body.clone(),
            fields: card.fields.clone(),
            origin: card.origin,
            created_at: now_ms(),
        };
        self.save(&rev)?;
        space_db.put(rev.clone());
        Ok(rev)
    }

    /// 确保空间有共享领域模型。
    pub fn ensure_space_domain(&self, space_db: &mut Db) -> Result<Id, StoreError> {
        if let Some(id) = space_db
            .space
            .as_ref()
            .and_then(|s| s.domain_model_id.clone())
        {
            if space_db.models.contains_key(&id) {
                return Ok(id);
            }
        }
        let model_id = add_model(space_db, ModelKind::Domain, "共享领域模型");
        if let Some(s) = &mut space_db.space {
            s.domain_model_id = Some(model_id.clone());
        }
        self.save_all(space_db)?;
        Ok(model_id)
    }

    /// 登记外部记录器目录。项目自带的 runs/ 总会被扫描，无需单独登记。
    pub fn add_run_root(&self, db: &mut Db, path: &Path) -> Result<(), StoreError> {
        let root = self.root.join(path).canonicalize().map_err(|e| io_err(path, e))?;
        if !root.is_dir() {
            return Err(StoreError::Invalid(format!("运行目录不存在：{}", root.display())));
        }
        let mut project = db.project.clone().ok_or_else(|| StoreError::Invalid("请选择项目".into()))?;
        if project.run_roots.iter().any(|p| self.root.join(p).canonicalize().ok().as_ref() == Some(&root)) {
            return Ok(());
        }
        let stored = root.strip_prefix(self.root.canonicalize().map_err(|e| io_err(&self.root,e))?).unwrap_or(&root);
        project.run_roots.push(stored.to_string_lossy().into_owned());
        self.save_project(&project)?;
        db.project = Some(project);
        Ok(())
    }

    /// 先核对整批记录与引用，再落盘。未完成 Run 可继续补充；已有评测只增不改。
    pub fn import_rc_runs(&self, db: &mut Db) -> Result<Vec<Id>, StoreError> {
        let project = db.project.as_ref().ok_or_else(|| StoreError::Invalid("请选择项目".into()))?;
        let mut files = BTreeSet::new();
        let default_root = self.root.join("runs");
        if default_root.try_exists().map_err(|e| io_err(&default_root, e))? {
            collect_rc_run_files(&default_root, &mut files)?;
        }
        for path in &project.run_roots {
            let root = self.root.join(path);
            if root != default_root {
                collect_rc_run_files(&root, &mut files)?;
            }
        }
        let mut proposed = db.clone();
        let mut sources = BTreeMap::new();
        let mut changed = Vec::new();
        for path in files {
            let record: RcRunFile = read_json(&path)?;
            let id = record.run_id.clone();
            if let Some(previous) = sources.insert(id.clone(), path.clone()) {
                return Err(StoreError::Invalid(format!("运行 ID {id} 重复：{} 和 {}", previous.display(), path.display())));
            }
            let run = record.into_run(&mut proposed)
                .map_err(|msg| StoreError::Invalid(format!("{}：{msg}", path.display())))?;
            if db.runs.get(&id) != Some(&run) {
                proposed.put(run);
                changed.push(id);
            }
        }
        let problems: Vec<_> = crate::validate::validate(&proposed).into_iter()
            .filter(|i| i.level == Level::Error && (sources.contains_key(&i.at)
                || (proposed.versions.contains_key(&i.at) && !db.versions.contains_key(&i.at))))
            .map(|i| i.to_string()).collect();
        if !problems.is_empty() {
            return Err(StoreError::Invalid(problems.join("\n")));
        }
        for id in &changed {
            let path = self.entity_path(Kind::Run, id);
            if path.try_exists().map_err(|e| io_err(&path,e))? {
                let disk: Run = read_json(&path)?;
                if db.runs.get(id) != Some(&disk) {
                    return Err(StoreError::Invalid(format!("运行 {id} 在磁盘上已改变，请重新打开项目后再导入")));
                }
            }
        }
        for (id, version) in &proposed.versions {
            if !db.versions.contains_key(id) {
                self.save(version)?;
                db.put(version.clone());
            }
        }
        for id in &changed {
            let run = &proposed.runs[id];
            self.save(run)?;
            db.put(run.clone());
        }
        Ok(changed)
    }

    /// 读整个文件夹。单个坏文件只记 Issue，不让整体失败。
    pub fn load(&self) -> Result<(Db, Vec<Issue>), StoreError> {
        crate::submission::load_consistent(self)
    }

    /// Internal read when a transaction already holds the project lock, or the caller
    /// checks whether a new lock appeared before returning the result.
    pub(crate) fn load_under_lock(&self) -> Result<(Db, Vec<Issue>), StoreError> {
        let mut db = Db::default();
        let mut issues = vec![];
        match self.layer() {
            Some(Layer::Project) => {
                let p: Project = read_json(&self.root.join(PROJECT_FILE))?;
                if p.schema_version > SCHEMA_VERSION {
                    return Err(StoreError::TooNew {
                        found: p.schema_version,
                        supported: SCHEMA_VERSION,
                    });
                }
                db.project = Some(p);
                let gp = self.root.join(GAPDOC_FILE);
                if gp.is_file() {
                    db.gap_doc = read_json(&gp)?;
                }
                let cp = self.root.join(CONTRIBUTION_FILE);
                if cp.is_file() {
                    db.contribution_doc = read_json(&cp)?;
                }
            }
            Some(Layer::Space) => db.space = Some(read_json(&self.root.join(SPACE_FILE))?),
            None => return Err(StoreError::NotAWorkspace(self.root.clone())),
        }
        self.load_tables(&mut db, &mut issues);
        let lp = self.root.join(LINKS_FILE);
        if lp.is_file() {
            let text = fs::read_to_string(&lp).map_err(|e| io_err(&lp, e))?;
            let (set, errs) = LinkSet::parse_jsonl(&text);
            db.links = set;
            for (line, msg) in errs {
                issues.push(Issue::error(format!("{LINKS_FILE}:{line}"), msg));
            }
        }
        Ok((db, issues))
    }

    fn load_table<T: Entity>(&self, table: &mut BTreeMap<Id, T>, issues: &mut Vec<Issue>) {
        let dir = self.entities_root().join(T::KIND.dir());
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return,
            Err(e) => { issues.push(Issue::error(dir.display().to_string(),e.to_string())); return; }
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(e) if e.path().extension() == Some(OsStr::new("json")) => paths.push(e.path()),
                Err(e) => issues.push(Issue::error(dir.display().to_string(),e.to_string())),
                _ => {}
            }
        }
        paths.sort();
        for p in paths {
            let rel = p
                .strip_prefix(&self.root)
                .unwrap_or(&p)
                .display()
                .to_string();
            let parsed = fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<T>(&b).map_err(|e| e.to_string()));
            match parsed {
                Ok(e) => {
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    if stem != e.id() {
                        issues.push(Issue::error(
                            rel,
                            format!("文件名和 id 不一致：{}", e.id()),
                        ));
                        continue;
                    }
                    if Kind::of_id(e.id()) != Some(T::KIND) {
                        issues.push(Issue::error(
                            rel,
                            format!("id 前缀应为 {}_", T::KIND.prefix()),
                        ));
                        continue;
                    }
                    table.insert(e.id().to_string(), e);
                }
                Err(msg) => issues.push(Issue::error(rel, msg)),
            }
        }
    }

    /// 新建项目：两个模型，各带一张根卡。
    pub fn init_project(root: impl Into<PathBuf>, name: &str) -> Result<(Store, Db), StoreError> {
        let store = Store::new(root);
        if store.layer().is_some() || store.root.join("workspace.json").exists() {
            return Err(StoreError::Exists(store.root.clone()));
        }
        let mut db = Db::default();
        let domain = add_model(&mut db, ModelKind::Domain, "领域模型");
        let ideal = add_model(&mut db, ModelKind::Ideal, "理想模型");
        db.project = Some(Project {
            studio:Default::default(),
            id: new_id(Kind::Project),
            name: name.to_string(),
            domain_model_id: domain,
            ideal_model_id: ideal,
            run_roots: vec![],
            schema_version: SCHEMA_VERSION,
        });
        store.save_all(&db)?;
        crate::project_guide::ensure_project_guide(store.root())?;
        Ok((store, db))
    }

    pub fn init_space(root: impl Into<PathBuf>, name: &str) -> Result<(Store, Db), StoreError> {
        let store = Store::new(root);
        if store.layer().is_some() || store.root.join("workspace.json").exists() {
            return Err(StoreError::Exists(store.root.clone()));
        }
        let db = Db {
            space: Some(Space {
                id: new_id(Kind::Space),
                name: name.to_string(),
                projects: vec![],
                board_layout: BTreeMap::new(),
                domain_model_id: None,
            }),
            ..Db::default()
        };
        store.save_all(&db)?;
        Ok((store, db))
    }
}

#[derive(Debug, Deserialize)]
struct RcRunFile {
    run_id: Id,
    #[serde(default)]
    version_id: Option<Id>,
    #[serde(default)]
    baseline_id: Option<Id>,
    #[serde(default)]
    commit: String,
    #[serde(default)]
    dirty: bool,
    #[serde(default)]
    diff_hash: Option<String>,
    #[serde(default)]
    source_files: Vec<String>,
    #[serde(default)]
    seed: i64,
    #[serde(default)]
    params: serde_json::Value,
    #[serde(default)]
    metrics: BTreeMap<String, f64>,
    #[serde(default)]
    curves_ref: Option<String>,
    #[serde(default)]
    artifacts: Vec<Artifact>,
    #[serde(default)]
    finished: bool,
    #[serde(default)]
    started_at: i64,
    #[serde(default)]
    evals: Vec<EvalRecord>,
    #[serde(default)]
    parent_run_id: Option<Id>,
    #[serde(default)]
    rerun_scope: Option<String>,
}

impl RcRunFile {
    fn into_run(self, db: &mut Db) -> Result<Run, String> {
        let safe_id = |id: &str, prefix: &str| id.strip_prefix(prefix).is_some_and(|suffix|
            !suffix.is_empty() && suffix.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'));
        if !safe_id(&self.run_id, "run_") {
            return Err(format!("无效的运行 ID：{}", self.run_id));
        }
        let mut incoming_ids = BTreeSet::new();
        for ev in &self.evals {
            if ev.eval_id.trim().is_empty() || !incoming_ids.insert(&ev.eval_id) {
                return Err(format!("无效或重复的 eval_id：{}", ev.eval_id));
            }
            if db.runs.values().any(|r| r.id != self.run_id && r.evals.iter().any(|e| e.eval_id == ev.eval_id)) {
                return Err(format!("评测 {} 已属于其他运行", ev.eval_id));
            }
        }

        let fingerprint = fingerprint::fingerprint(&self.commit, self.diff_hash.as_deref(), &self.params);
        let snapshot = RecordedCode {
            commit: self.commit.clone(), dirty: self.dirty,
            diff_hash: self.diff_hash.clone(), files: self.source_files,
        };
        let known = snapshot.identifiable();
        let existing = db.runs.get(&self.run_id);
        let recorded_code = (!snapshot.commit.is_empty() || snapshot.dirty || !snapshot.files.is_empty())
            .then_some(snapshot);
        let version_id = if let Some(id) = self.version_id {
            let version = db.versions.get(&id).ok_or_else(|| format!("版本 {id} 不存在"))?;
            if self.baseline_id.is_some() && self.baseline_id != version.baseline_id {
                return Err(format!("指定基线与版本 {id} 所属基线不一致"));
            }
            id
        } else if let Some(previous) = existing {
            // Re-reading the same run must remain idempotent, even for old or incomplete snapshots.
            let version = db.versions.get(&previous.version_id).ok_or("原运行版本已移除")?;
            if version.fingerprint != fingerprint || version.baseline_id != self.baseline_id {
                return Err(format!("运行 {} 的代码或参数已变化，请创建新运行", self.run_id));
            }
            previous.version_id.clone()
        } else if let Some(v) = db.versions.values().find(|v| known && v.reproducible()
            && v.dirty == self.dirty && v.fingerprint == fingerprint && v.baseline_id == self.baseline_id) {
            v.id.clone()
        } else {
            let id = new_id(Kind::Version);
            db.put(ModelVersion { id: id.clone(), parent_id: None,
                label: Some(if known {
                    let suffix = self.diff_hash.as_ref().map(|s| format!(" + {}",s.chars().take(7).collect::<String>())).unwrap_or_default();
                    format!("rc-{}{suffix}", self.commit.chars().take(7).collect::<String>())
                } else { format!("待核对 · {}", self.run_id.chars().take(12).collect::<String>()) }),
                commit: self.commit, params: self.params.clone(), diff_hash: self.diff_hash, dirty: self.dirty,
                fingerprint, note: "由 rc 运行记录器自动建版".into(), created_at: self.started_at,
                baseline_id: self.baseline_id, snapshot_id: None, method_map_id: None, changes_summary: vec![], borrows_from: vec![], planned_changes: vec![] });
            id
        };
        let mut incoming = Run { recorded_code, id: self.run_id, version_id, seed: self.seed, params: self.params,
            metrics: self.metrics, curves_ref: self.curves_ref, artifacts: self.artifacts, provenance: Provenance::Rc,
            finished: self.finished, started_at: self.started_at, evals: self.evals,
            parent_run_id: self.parent_run_id, rerun_scope: self.rerun_scope };
        let Some(old) = db.runs.get(&incoming.id) else { return Ok(incoming) };
        // A completed legacy run has no independent snapshot. Do not rewrite its history.
        if old.recorded_code.is_none() && old.finished { incoming.recorded_code = None; }
        if old.recorded_code.is_some() && old.recorded_code != incoming.recorded_code {
            return Err(format!("运行 {} 的源码快照已变化，请创建新运行",incoming.id));
        }
        if old.provenance != Provenance::Rc || old.started_at != incoming.started_at ||
            old.version_id != incoming.version_id || old.seed != incoming.seed ||
            old.params != incoming.params || old.parent_run_id != incoming.parent_run_id || old.rerun_scope != incoming.rerun_scope {
            return Err(format!("运行 {} 与已有记录身份冲突", incoming.id));
        }
        let mut evals = old.evals.clone();
        for ev in incoming.evals {
            match old.evals.iter().find(|item| item.eval_id == ev.eval_id) {
                Some(item) if item != &ev => return Err(format!("评测 {} 已登记，不能覆盖；请使用新的 eval_id", ev.eval_id)),
                None => evals.push(ev),
                _ => {}
            }
        }
        incoming.evals = evals;
        for (key,value) in &old.metrics {
            incoming.metrics.entry(key.clone()).or_insert(*value);
        }
        if incoming.curves_ref.is_none() { incoming.curves_ref.clone_from(&old.curves_ref); }
        for artifact in &old.artifacts {
            if !incoming.artifacts.iter().any(|a| a.path == artifact.path) {
                incoming.artifacts.push(artifact.clone());
            }
        }
        if old.finished && old != &incoming {
            return Err(format!("已完成的运行 {} 与当前文件不一致，请为新运行分配独立 ID", old.id));
        }
        Ok(incoming)
    }
}

fn collect_rc_run_files(dir: &Path, out: &mut BTreeSet<PathBuf>) -> Result<(), StoreError> {
    for entry in fs::read_dir(dir).map_err(|e| io_err(dir, e))? {
        let entry = entry.map_err(|e| io_err(dir, e))?;
        let path = entry.path();
        let ty = entry.file_type().map_err(|e| io_err(&path, e))?;
        if ty.is_dir() {
            collect_rc_run_files(&path, out)?;
        } else if ty.is_file() && path.file_name() == Some(OsStr::new("rc_run.json")) {
            out.insert(path.canonicalize().map_err(|e| io_err(&path, e))?);
        }
    }
    Ok(())
}

fn add_model(db: &mut Db, kind: ModelKind, title: &str) -> Id {
    let model_id = new_id(Kind::Model);
    let card_id = new_id(Kind::Card);
    db.put(Card {
        id: card_id.clone(),
        model_id: model_id.clone(),
        parent_id: None,
        title: title.to_string(),
        component_type: None,
        ports: vec![],
        fields: BTreeMap::new(),
        body: vec![],
        compute_graph_id: None,
        pos: Pos::default(),
        role: None,
        rev: 1,
        origin: None,
        supplement: false,
        criterion_target: None,
        slice_id: None,
    });
    db.put(Model {
        id: model_id.clone(),
        kind,
        root_card_id: card_id,
    });
    model_id
}

pub(crate) fn io_err(path: &Path, source: io::Error) -> StoreError {
    StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| io_err(dir, e))?;
    }
    let tmp = path.with_extension(format!("{}.tmp", new_id(Kind::Space)));
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        return Err(io_err(path, error));
    }
    Ok(())
}

fn write_json<T: Serialize + ?Sized>(path: &Path, v: &T) -> Result<(), StoreError> {
    let mut s = serde_json::to_string_pretty(v).map_err(|e| StoreError::Json {
        path: path.to_path_buf(),
        source: e,
    })?;
    s.push('\n');
    write_atomic(path, s.as_bytes())
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, StoreError> {
    let bytes = fs::read(path).map_err(|e| io_err(path, e))?;
    serde_json::from_slice(&bytes).map_err(|e| StoreError::Json {
        path: path.to_path_buf(),
        source: e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{Link, Role};
    use crate::testutil::tmpdir;

    #[test]
    fn import_running_job_preserves_evidence_and_completes_on_retry() {
        let (space,_) = Store::init_space(tmpdir("running-job"),"space").unwrap();
        let (store, mut db) = crate::workspace::create_demo(&space).unwrap();
        let path = store.root().join("runs/job/rc_run.json");
        let mut json = serde_json::json!({"run_id":"run_fresh","version_id":"mv_a0","started_at":1,"finished":false});
        write_json(&path,&json).unwrap();
        assert_eq!(store.import_rc_runs(&mut db).unwrap(),["run_fresh"]);
        let mut eval = db.runs["run_a0"].evals[0].clone();
        eval.eval_id="eval_increment".into();
        json["evals"]=serde_json::json!([eval]);
        write_json(&path,&json).unwrap();
        store.import_rc_runs(&mut db).unwrap();
        let mut human = db.verdicts.values().next().unwrap().clone();
        human.id="vd_existing".into();
        human.evidence=vec![eval.eval_id.clone()];
        store.save(&human).unwrap();
        db.put(human.clone());
        let mut wrong = json.clone();
        wrong["evals"][0]["value"]=serde_json::json!(74);
        write_json(&path,&wrong).unwrap();
        assert!(store.import_rc_runs(&mut db).unwrap_err().to_string().contains("不能覆盖"));
        assert_eq!(db.find_eval(&eval.eval_id).unwrap().1,&eval);
        json["finished"]=serde_json::json!(true);
        json["artifacts"]=serde_json::json!([{"path":"a.txt","hash":"123"}]);
        json["metrics"]=serde_json::json!({"score":0.42});
        write_json(&path,&json).unwrap();
        assert_eq!(store.import_rc_runs(&mut db).unwrap(),["run_fresh"]);
        assert!(store.import_rc_runs(&mut db).unwrap().is_empty());
        let (db,issues) = store.load().unwrap();
        assert!(issues.is_empty());
        assert_eq!(db.verdicts[&human.id],human);
        assert_eq!(db.find_eval(&eval.eval_id).unwrap().1,&eval);
        assert!(db.runs["run_fresh"].finished);
        assert_eq!(db.runs["run_fresh"].artifacts.len(),1);
        assert_eq!(db.runs["run_fresh"].metrics["score"],0.42);
    }

    #[test]
    fn source_identity_respects_incomplete_patches_and_explicit_versions() {
        let (space,_) = Store::init_space(tmpdir("code-audit"),"space").unwrap();
        let (store,mut db) = crate::workspace::create_demo(&space).unwrap();
        for (name,hash) in [("one","abc"),("two","def"),("repeat","abc"),
            ("old","e4a6a0577479b2b4"),("old2","e4a6a0577479b2b4"),("explicit","abc")] {
            let mut data = serde_json::json!({"run_id":format!("run_{name}"),"baseline_id":"bl_dense",
                "commit":"beef123","dirty":true,"diff_hash":hash,"source_files":["new.py"],
                "params":{"top_k":77},"started_at":1,"finished":true});
            if name=="explicit" { data["version_id"]="mv_a0".into(); }
            write_json(&store.root().join(format!("runs/{name}/rc_run.json")),&data).unwrap();
        }
        assert_eq!(store.import_rc_runs(&mut db).unwrap().len(),6);
        assert!(store.import_rc_runs(&mut db).unwrap().is_empty());
        assert_ne!(db.runs["run_one"].version_id,db.runs["run_two"].version_id);
        assert_eq!(db.runs["run_one"].version_id,db.runs["run_repeat"].version_id);
        assert_ne!(db.runs["run_old"].version_id,db.runs["run_old2"].version_id);
        let (db,_) = store.load().unwrap();
        let issues = crate::validate::validate(&db);
        let actual=db.runs["run_explicit"].recorded_code.as_ref().unwrap();
        assert_eq!(actual.files,["new.py"]);
        assert_eq!(actual.commit,"beef123");
        assert!(actual.warning(&db.versions["mv_a0"]).is_some());
        assert!(issues.iter().any(|i| i.at=="run_explicit"));
    }

    #[test]
    fn import_rejects_bad_files_and_repeated_ids_before_writing() {
        let (space,_) = Store::init_space(tmpdir("bad-rc-job"),"space").unwrap();
        let (store, mut db) = crate::workspace::create_demo(&space).unwrap();
        let external = tmpdir("external-jobs");
        store.add_run_root(&mut db,&external).unwrap();
        let first = external.join("1/rc_run.json");
        let second = external.join("2/rc_run.json");
        let valid = serde_json::json!({"run_id":"run_fresh","version_id":"mv_a0","started_at":12});
        write_json(&first,&valid).unwrap();
        fs::create_dir_all(second.parent().unwrap()).unwrap();
        fs::write(&second,"{oops").unwrap();
        assert!(store.import_rc_runs(&mut db).unwrap_err().to_string().contains("rc_run.json"));
        write_json(&second,&valid).unwrap();
        assert!(store.import_rc_runs(&mut db).unwrap_err().to_string().contains("重复"));
        assert!(!store.entity_path(Kind::Run, "run_fresh").exists());
        fs::remove_file(&second).unwrap();
        let mut duplicate=valid;
        duplicate["evals"]=serde_json::json!([db.runs["run_a0"].evals[0]]);
        write_json(&first,&duplicate).unwrap();
        assert!(store.import_rc_runs(&mut db).unwrap_err().to_string().contains("已属于其他运行"));
        let run=db.runs.get_mut("run_a0").unwrap();
        let ev=run.evals[0].clone();run.evals.push(ev.clone());
        assert!(db.find_eval(&ev.eval_id).is_none());
    }

    #[test]
    fn init_save_load_roundtrip() {
        let dir = tmpdir("roundtrip");
        let (store, mut db) = Store::init_project(&dir, "长文本推理").unwrap();
        assert_eq!(store.layer(), Some(Layer::Project));
        let dm = db.model_of_kind(ModelKind::Domain).unwrap().clone();
        let mut card = db.get::<Card>(&dm.root_card_id).unwrap().clone();
        card.id = new_id(Kind::Card);
        card.parent_id = Some(dm.root_card_id.clone());
        card.title = "注意力".into();
        card.fields.insert("heads".into(), Sourced::confirmed(8));
        store.save(&card).unwrap();
        let h = Hypothesis {
            id: new_id(Kind::Hypothesis),
            seq: db.next_seq(Kind::Hypothesis),
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Own,
            statement: "位置编码外推不足".into(),
            predictions: vec![],
            created_at: 1,
        };
        store.save(&h).unwrap();
        db.links
            .insert(Link::new(h.id.clone(), Role::Concerns, card.id.clone()))
            .unwrap();
        store.save_links(&db.links).unwrap();
        db.put(card.clone());
        db.put(h);

        let (back, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(back.cards, db.cards);
        assert_eq!(back.hypotheses, db.hypotheses);
        assert_eq!(back.links.to_jsonl(), db.links.to_jsonl());
        assert_eq!(back.children(&dm.root_card_id).len(), 1);
        assert!(back.contains(&card.id));
        assert!(!back.contains("card_nope"));
        assert!(Store::init_project(&dir, "again").is_err());
    }

    #[test]
    fn bad_files_become_issues() {
        let dir = tmpdir("bad");
        let (store, _) = Store::init_project(&dir, "p").unwrap();
        let cards = dir.join(ENTITIES_DIR).join(Kind::Card.dir());
        fs::write(cards.join("card_broken.json"), "{not json").unwrap();
        let (db, _) = store.load().unwrap();
        let some = db.cards.values().next().unwrap().clone();
        fs::write(
            cards.join("card_other.json"),
            serde_json::to_string(&some).unwrap(),
        )
        .unwrap();
        fs::write(dir.join(LINKS_FILE), "garbage\n").unwrap();
        let (db2, issues) = store.load().unwrap();
        assert_eq!(db2.cards.len(), db.cards.len());
        assert_eq!(issues.len(), 3, "{issues:?}");
    }

    #[test]
    fn delete_is_idempotent() {
        let dir = tmpdir("del");
        let (store, db) = Store::init_project(&dir, "p").unwrap();
        let id = db.cards.keys().next().unwrap().clone();
        store.delete(Kind::Card, &id).unwrap();
        store.delete(Kind::Card, &id).unwrap();
        assert!(!store.entity_path(Kind::Card, &id).exists());
    }

    #[test]
    fn layout_matches_design() {
        let dir = tmpdir("layout-p");
        Store::init_project(&dir, "p").unwrap();
        assert!(dir.join("entities/docs/gap.json").is_file());
        assert!(dir.join("links/links.jsonl").is_file());
        assert!(dir.join("entities/cards").is_dir());

        let dir = tmpdir("layout-s");
        let (store, mut db) = Store::init_space(&dir, "s").unwrap();
        let q = Question {
            id: new_id(Kind::Question),
            seq: 1,
            parent_id: None,
            kind: QuestionKind::Exploratory,
            title: "跨项目".into(),
            body: vec![],
            closed: false,
            created_at: 0,
        };
        store.save(&q).unwrap();
        assert!(dir.join("questions").join(format!("{}.json", q.id)).is_file());
        assert!(!dir.join(ENTITIES_DIR).exists());
        db.put(q);
        let (back, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(back.questions, db.questions);
        assert_eq!(back.layer(), Layer::Space);
    }

    #[test]
    fn not_a_workspace() {
        let dir = tmpdir("empty");
        assert!(matches!(
            Store::new(&dir).load(),
            Err(StoreError::NotAWorkspace(_))
        ));
    }
}
