//! M3 · 增量提交与审阅收件箱（设计.md §6）：
//! - 读取 `submissions/*.json`（忽略 `.tmp`）；
//! - 依次做 schema 校验、权限校验（禁止 Verdict/Claim/Decision 及人工专属边）、引用校验、去重与冲突检测；
//! - 不合规提交移至 `submissions/rejected/` 并附详细错误报告；
//! - 合规提交生成逐项 diff 与冲突列表供研究者接受、裁决（保留现值/采用新值/标冲突）、拒绝；
//! - 合并前在 `.rc/history/` 写入整批回滚快照，支持整批撤回（`rollback_submission`）。

use crate::links::{Layer, Link};
use crate::model::*;
use crate::store::{io_err, write_atomic};
use crate::store::{Db, Store, StoreError};
use crate::{now_ms, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    pub schema_version: u32,
    pub submission_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_version: Option<String>,
    #[serde(default)]
    pub context: Value,
    pub operations: Vec<SubmissionOp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SubmissionOp {
    UpsertEntity {
        kind: Kind,
        entity: Value,
    },
    UpdateCardFields {
        card_id: Id,
        fields: BTreeMap<String, Sourced>,
    },
    AddLink {
        link: Link,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectionReport {
    pub submission_id: String,
    pub rejected_at: i64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldDiff {
    pub key: String,
    pub current: Option<Value>,
    pub incoming: Value,
    pub is_conflict: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpStatus {
    Create,
    Update,
    Conflict,
    NoopDuplicate,
}

impl OpStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Create => "新增",
            Self::Update => "更新",
            Self::Conflict => "字段冲突",
            Self::NoopDuplicate => "重复（已存在）",
        }
    }
}

#[derive(Debug, Clone)]
pub struct OpReview {
    pub index: usize,
    pub op: SubmissionOp,
    pub summary: String,
    pub target_id: String,
    pub status: OpStatus,
    pub field_diffs: Vec<FieldDiff>,
}

#[derive(Debug, Clone)]
pub struct SubmissionReview {
    pub file_name: String,
    pub content_hash: String,
    pub submission: Submission,
    pub ops: Vec<OpReview>,
    pub already_merged: bool,
}

impl SubmissionReview {
    pub fn conflict_count(&self) -> usize {
        self.ops
            .iter()
            .filter(|o| o.status == OpStatus::Conflict)
            .count()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpResolution {
    Accept,
    TakeIncoming,
    KeepCurrent,
    MarkConflict,
    Reject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityBackup {
    pub kind: Kind,
    pub id: Id,
    /// `None` 表示合并前不存在（撤回时删除）；`Some` 表示合并前 JSON 原文。
    pub before_json: Option<Value>,
    #[serde(default)]
    pub after_json: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackBundle {
    pub submission_id: String,
    pub content_hash: String,
    pub applied_at: i64,
    pub entities: Vec<EntityBackup>,
    pub links_before: Vec<Link>,
    #[serde(default)]
    pub links_added: Vec<Link>,
    #[serde(default)]
    pub format: u8,
    #[serde(default)]
    pub deferred: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanOutcome {
    pub pending: Vec<SubmissionReview>,
    pub duplicates_skipped: Vec<String>,
    pub newly_rejected: Vec<(String, RejectionReport)>,
}

fn invalid(message: impl Into<String>) -> StoreError {
    StoreError::Invalid(message.into())
}

fn safe_name(id: &str) -> bool {
    !id.trim().is_empty()
        && !id.starts_with('.')
        && !id.contains(['/', '\\', '\0'])
        && id.chars().all(|c| !c.is_control())
}

#[derive(Serialize, Deserialize)]
struct FileChange {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

/// 将本批涉及的原始字节预写到日志。异常退出后，下次进入提交、撤回或迁移时先恢复。
pub(crate) struct FileBatch {
    root: PathBuf,
    journal: PathBuf,
    _lock: fs::File,
    changes: Vec<FileChange>,
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err(path, e)),
    }
}

/// Read one project revision. Old read-only projects do not need a lock file until a
/// writer starts its first transaction. If that happens during a read, retry under lock.
pub(crate) fn load_consistent(store: &Store) -> Result<(Db, Vec<crate::Issue>), StoreError> {
    let lock_path = store.root().join(".rc/project-write.lock");
    let journal = store.root().join(".rc/pending-file-transaction.json");
    loop {
        match fs::File::open(&lock_path) {
            Ok(lock) => {
                lock.lock_shared().map_err(|e| io_err(&lock_path, e))?;
                if !journal.try_exists().map_err(|e| io_err(&journal, e))? {
                    return store.load_under_lock();
                }
                drop(lock);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let result = store.load_under_lock();
                if lock_path.try_exists().map_err(|e| io_err(&lock_path, e))? {
                    continue;
                }
                if !journal.try_exists().map_err(|e| io_err(&journal, e))? {
                    return result;
                }
            }
            Err(e) => return Err(io_err(&lock_path, e)),
        }
        // An interrupted writer left a pending undo log. Opening the batch restores it.
        drop(FileBatch::open(store)?);
    }
}

impl FileBatch {
    pub(crate) fn open(store: &Store) -> Result<Self, StoreError> {
        let root = store.root().to_owned();
        let rc = root.join(".rc");
        fs::create_dir_all(&rc).map_err(|e| io_err(&rc, e))?;
        let lock_path = rc.join("project-write.lock");
        for path in [&rc, &lock_path, &rc.join("pending-file-transaction.json")] {
            if fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) {
                return Err(invalid(format!(
                    "事务文件路径含符号链接：{}",
                    path.display()
                )));
            }
        }
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|e| io_err(&lock_path, e))?;
        lock.lock().map_err(|e| io_err(&lock_path, e))?;
        let journal = rc.join("pending-file-transaction.json");
        let mut result = Self {
            root,
            journal,
            _lock: lock,
            changes: Vec::new(),
        };
        if let Some(bytes) = read_optional(&result.journal)? {
            result.changes = serde_json::from_slice(&bytes)?;
            result.restore()?;
            result.changes.clear();
        }
        Ok(result)
    }
    pub(crate) fn resolve(&self, path: &Path) -> Result<PathBuf, StoreError> {
        if path.as_os_str().is_empty()
            || !path.components().all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(invalid("无效的项目文件路径"));
        }
        let full = self.root.join(path);
        // 项目内部的链接不能让归档、恢复或迁移写到项目目录以外。
        let mut part = self.root.clone();
        for component in path.components() {
            part.push(component.as_os_str());
            match fs::symlink_metadata(&part) {
                Ok(m) if m.is_symlink() => {
                    return Err(invalid(format!(
                        "项目写入路径含符号链接：{}",
                        part.display()
                    )))
                }
                Ok(_) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(io_err(&part, e)),
            }
        }
        Ok(full)
    }
    pub(crate) fn set(&mut self, path: PathBuf, after: Option<Vec<u8>>) -> Result<(), StoreError> {
        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| invalid("不是项目文件"))?
            .to_owned();
        let before = read_optional(&self.resolve(&relative)?)?;
        self.stage(relative, before, after)
    }
    fn set_checked(
        &mut self,
        path: PathBuf,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    ) -> Result<(), StoreError> {
        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| invalid("不是项目文件"))?
            .to_owned();
        if read_optional(&self.resolve(&relative)?)? != before {
            return Err(invalid("项目文件已更改，请刷新"));
        }
        self.stage(relative, before, after)
    }
    fn stage(
        &mut self,
        relative: PathBuf,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    ) -> Result<(), StoreError> {
        if self.changes.iter().any(|f| f.path == relative) {
            return Err(invalid("批次含重复文件路径"));
        }
        if before != after {
            self.changes.push(FileChange {
                path: relative,
                before,
                after,
            });
        }
        Ok(())
    }
    fn write(&self, change: &FileChange, forward: bool) -> Result<(), StoreError> {
        let path = self.resolve(&change.path)?;
        let (expected, next) = if forward {
            (&change.before, &change.after)
        } else {
            (&change.after, &change.before)
        };
        let actual = read_optional(&path)?;
        if actual == *next {
            return Ok(());
        }
        if actual != *expected {
            return Err(invalid(format!(
                "文件已更改，保留当前内容：{}",
                path.display()
            )));
        }
        match next {
            Some(bytes) => write_atomic(&path, bytes),
            None => fs::remove_file(&path).map_err(|e| io_err(&path, e)),
        }
    }
    fn restore(&self) -> Result<(), StoreError> {
        let mut failures = Vec::new();
        for change in self.changes.iter().rev() {
            if let Err(e) = self.write(change, false) {
                failures.push(e.to_string());
            }
        }
        if !failures.is_empty() {
            return Err(invalid(failures.join("；")));
        }
        fs::remove_file(&self.journal).map_err(|e| io_err(&self.journal, e))
    }
    pub(crate) fn commit(&mut self) -> Result<(), StoreError> {
        if self.changes.is_empty() {
            return Ok(());
        }
        for change in &self.changes {
            let path = self.resolve(&change.path)?;
            if read_optional(&path)? != change.before {
                return Err(invalid(format!("暂存后文件已变更：{}", path.display())));
            }
        }
        write_atomic(&self.journal, &serde_json::to_vec(&self.changes)?)?;
        let applied = self
            .changes
            .iter()
            .try_for_each(|c| self.write(c, true))
            .and_then(|_| fs::remove_file(&self.journal).map_err(|e| io_err(&self.journal, e)));
        if let Err(error) = applied {
            self.restore().map_err(|recovery| {
                invalid(format!("{error}；恢复未完成，保留事务日志：{recovery}"))
            })?;
            return Err(error);
        }
        self.changes.clear();
        Ok(())
    }
}

fn submissions_dir(store: &Store) -> PathBuf {
    store.root().join("submissions")
}
fn merged_dir(store: &Store) -> PathBuf {
    submissions_dir(store).join("merged")
}
fn rejected_dir(store: &Store) -> PathBuf {
    submissions_dir(store).join("rejected")
}
fn history_bundle_path(store: &Store, submission_id: &str) -> PathBuf {
    store
        .root()
        .join(".rc/history")
        .join(format!("sub_{submission_id}.json"))
}

fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// 列出已合并的提交记录（按时间倒序），供界面展示并触发整批撤回。
pub fn list_merged_bundles(store: &Store) -> Vec<RollbackBundle> {
    let dir = store.root().join(".rc/history");
    let Ok(rd) = fs::read_dir(&dir) else {
        return vec![];
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with("sub_") && name.ends_with(".json") {
            if let Ok(bytes) = fs::read(&p) {
                if let Ok(b) = serde_json::from_slice::<RollbackBundle>(&bytes) {
                    out.push(b);
                }
            }
        }
    }
    out.sort_by(|a, b| b.applied_at.cmp(&a.applied_at));
    out
}

/// 列出被拒绝的提交报告。
pub fn list_rejected_reports(store: &Store) -> Vec<RejectionReport> {
    let dir = rejected_dir(store);
    let Ok(rd) = fs::read_dir(&dir) else {
        return vec![];
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.ends_with(".report.json") {
            if let Ok(bytes) = fs::read(&p) {
                if let Ok(r) = serde_json::from_slice::<RejectionReport>(&bytes) {
                    out.push(r);
                }
            }
        }
    }
    out.sort_by(|a, b| b.rejected_at.cmp(&a.rejected_at));
    out
}

fn merged_index(store: &Store) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut ids = BTreeSet::new();
    let mut hashes = BTreeSet::new();
    for b in list_merged_bundles(store) {
        ids.insert(b.submission_id);
        hashes.insert(b.content_hash);
    }
    if let Ok(rd) = fs::read_dir(merged_dir(store)) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension() == Some(OsStr::new("json")) {
                if let Ok(bytes) = fs::read(&p) {
                    hashes.insert(hash_bytes(&bytes));
                    if let Ok(sub) = serde_json::from_slice::<Submission>(&bytes) {
                        ids.insert(sub.submission_id);
                    }
                }
            }
        }
    }
    (ids, hashes)
}

fn is_human_only_kind(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Verdict | Kind::Claim | Kind::Decision | Kind::Space | Kind::Project
    )
}

/// 扫描 `<project>/submissions/*.json`，执行校验、去重与冲突分析；
/// 不合规文件自动移入 `submissions/rejected/` 并生成报告。
pub fn scan_submissions(
    store: &Store,
    _db: &Db,
    space_db: Option<&Db>,
) -> Result<ScanOutcome, StoreError> {
    let dir = submissions_dir(store);
    let mut outcome = ScanOutcome::default();
    if !dir.is_dir() {
        return Ok(outcome);
    }
    let mut batch = FileBatch::open(store)?;
    let (disk_db, load_issues) = store.load_under_lock()?;
    ensure_readable(&load_issues)?;
    let db = &disk_db;
    let (merged_ids, merged_hashes) = merged_index(store);

    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| StoreError::Io {
            path: dir.clone(),
            source: e,
        })?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension() == Some(OsStr::new("json")))
        .collect();
    paths.sort();

    for path in paths {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown.json")
            .to_owned();
        let bytes = fs::read(&path).map_err(|e| StoreError::Io {
            path: path.clone(),
            source: e,
        })?;
        let content_hash = hash_bytes(&bytes);
        let sub: Submission = match serde_json::from_slice(&bytes) {
            Ok(s) => s,
            Err(e) => {
                let id = file_name.trim_end_matches(".json").to_owned();
                let rep = move_to_rejected(
                    &mut batch,
                    store,
                    &path,
                    &id,
                    vec![format!("JSON 解析失败：{e}")],
                )?;
                outcome.newly_rejected.push((file_name, rep));
                continue;
            }
        };

        // 已归档原文完全一致才清理重试文件。相同 ID 不同内容要保留并报告。
        if merged_hashes.contains(&content_hash) {
            // 清理重复落盘的待审副本（保留 merged/ 中的历史归档）
            fs::remove_file(&path).map_err(|e| io_err(&path, e))?;
            outcome.duplicates_skipped.push(sub.submission_id);
            continue;
        }

        // 校验 schema、权限、实体格式与引用
        let mut errors = validate_submission(&sub, db, space_db);
        if merged_ids.contains(&sub.submission_id) {
            errors.push("submission_id 已用于其他内容，原提交和新提议均保留".into());
        }
        if errors.is_empty() {
            let mut proposed = db.clone();
            let all = vec![OpResolution::TakeIncoming; sub.operations.len()];
            if let Err(e) = apply_in_memory(&sub, &all, &mut proposed)
                .and_then(|_| check_changes(db, &proposed))
            {
                errors.push(e.to_string());
            }
        }
        if !errors.is_empty() {
            let rep = move_to_rejected(&mut batch, store, &path, &sub.submission_id, errors)?;
            outcome.newly_rejected.push((file_name, rep));
            continue;
        }

        // 逐条计算 diff 与冲突
        let ops = build_op_reviews(&sub, db);
        outcome.pending.push(SubmissionReview {
            file_name,
            content_hash,
            submission: sub,
            ops,
            already_merged: false,
        });
    }

    Ok(outcome)
}

fn move_to_rejected(
    batch: &mut FileBatch,
    store: &Store,
    src_path: &PathBuf,
    submission_id: &str,
    errors: Vec<String>,
) -> Result<RejectionReport, StoreError> {
    let rej_dir = rejected_dir(store);
    fs::create_dir_all(&rej_dir).map_err(|e| StoreError::Io {
        path: rej_dir.clone(),
        source: e,
    })?;
    let stem = if safe_name(submission_id) {
        submission_id.to_owned()
    } else {
        "invalid-id".into()
    };
    let mut name = stem.clone();
    let mut suffix = 0;
    while rej_dir.join(format!("{name}.json")).exists()
        || rej_dir.join(format!("{name}.report.json")).exists()
    {
        suffix += 1;
        name = format!("{stem}-{suffix}");
    }
    let dest = rej_dir.join(format!("{name}.json"));
    let report = RejectionReport {
        submission_id: submission_id.to_owned(),
        rejected_at: now_ms(),
        errors,
    };
    let bytes = fs::read(src_path).map_err(|e| io_err(src_path, e))?;
    batch.set(dest, Some(bytes.clone()))?;
    batch.set(
        rej_dir.join(format!("{name}.report.json")),
        Some(serde_json::to_vec_pretty(&report)?),
    )?;
    batch.set_checked(src_path.clone(), Some(bytes), None)?;
    batch.commit()?;
    Ok(report)
}

fn entity_id_from_value(v: &Value) -> Option<String> {
    v.get("id").and_then(|x| x.as_str()).map(str::to_owned)
}

fn validate_submission(sub: &Submission, db: &Db, space_db: Option<&Db>) -> Vec<String> {
    let mut errs = Vec::new();
    if sub.schema_version > SCHEMA_VERSION {
        errs.push(format!(
            "schema_version={} 高于当前支持版本 {}",
            sub.schema_version, SCHEMA_VERSION
        ));
    }
    if !safe_name(&sub.submission_id) {
        errs.push("无效的 submission_id".into());
    }
    if sub.operations.is_empty() {
        errs.push("operations 为空，无可审阅内容".into());
    }

    let proposed_ids: BTreeSet<_> = sub
        .operations
        .iter()
        .filter_map(|op| match op {
            SubmissionOp::UpsertEntity { kind, entity } => {
                entity_id_from_value(entity).filter(|id| Kind::of_id(id) == Some(*kind))
            }
            _ => None,
        })
        .collect();
    let mut pending_ids: BTreeSet<String> = BTreeSet::new();
    for (idx, op) in sub.operations.iter().enumerate() {
        match op {
            SubmissionOp::UpsertEntity { kind, entity } => {
                if is_human_only_kind(*kind) {
                    errs.push(format!(
                        "op[{idx}] 禁止 Codex 提交 {:?}（判定、结论与决策只能由研究者写入）",
                        kind
                    ));
                    continue;
                }
                if *kind == Kind::ComputeGraph {
                    errs.push(format!(
                        "op[{idx}] 旧卡片计算图只读，不再接受新建或改写；静态算子图请写入新结构快照的 graphs，并在组件上填 static_graph_id"
                    ));
                    continue;
                }
                let Some(id) = entity_id_from_value(entity) else {
                    errs.push(format!("op[{idx}] 缺少实体 id"));
                    continue;
                };
                if !safe_name(&id) || Kind::of_id(&id) != Some(*kind) {
                    errs.push(format!(
                        "op[{idx}] 实体 id `{id}` 前缀与类型 {:?} 不符（应为 {}_）",
                        kind,
                        kind.prefix()
                    ));
                }
                if let Err(msg) =
                    check_entity_deserialization(*kind, &merged_entity(db, *kind, &id, entity))
                {
                    errs.push(format!("op[{idx}] 实体 `{id}` 格式校验失败：{msg}"));
                } else {
                    pending_ids.insert(id);
                }
            }
            SubmissionOp::UpdateCardFields { card_id, fields } => {
                if !db.cards.contains_key(card_id) && !pending_ids.contains(card_id) {
                    errs.push(format!("op[{idx}] 引用的卡片 `{card_id}` 不存在"));
                }
                if fields.is_empty() {
                    errs.push(format!("op[{idx}] fields 为空"));
                }
            }
            SubmissionOp::AddLink { link } => {
                let checked = link.clone().by(Author::Codex);
                if let Err(e) = checked.check_shape(Layer::Project) {
                    errs.push(format!("op[{idx}] 关系不合法或 Codex 无权建立：{e}"));
                }
                let exists = |id: &str| {
                    let bare = id.rsplit('/').next().unwrap_or(id);
                    db.contains(bare)
                        || db.resolve_lineage(bare).is_some()
                        || proposed_ids.contains(bare)
                        || space_db.is_some_and(|s| s.contains(bare))
                };
                if !exists(&link.from) {
                    errs.push(format!("op[{idx}] 关系起点 `{}` 不存在", link.from));
                }
                if !exists(&link.to) {
                    errs.push(format!("op[{idx}] 关系终点 `{}` 不存在", link.to));
                }
            }
        }
    }
    errs
}

fn check_entity_deserialization(kind: Kind, value: &Value) -> Result<(), String> {
    macro_rules! check {
        ($t:ty) => {
            serde_json::from_value::<$t>(value.clone())
                .map(|_| ())
                .map_err(|e| e.to_string())
        };
    }
    match kind {
        Kind::Card => check!(Card),
        Kind::Edge => check!(Edge),
        Kind::ComputeGraph => check!(ComputeGraph),
        Kind::Gap => check!(Gap),
        Kind::Version => check!(ModelVersion),
        Kind::Run => check!(Run),
        Kind::Experiment => check!(Experiment),
        Kind::Question => check!(Question),
        Kind::Hypothesis => check!(Hypothesis),
        Kind::Anomaly => check!(Anomaly),
        Kind::Phenomenon => check!(Phenomenon),
        Kind::Solution => check!(Solution),
        Kind::Criterion => check!(Criterion),
        Kind::Dataset => check!(Dataset),
        Kind::Slice => check!(Slice),
        Kind::MethodMap => check!(MethodMap),
        Kind::Baseline => check!(Baseline),
        Kind::Snapshot => check!(StructureSnapshot),
        Kind::Lineage => check!(LineageMeta),
        Kind::Trace => check!(Trace),
        Kind::Paper => check!(Paper),
        _ => Err(format!("不支持通过提交写入类型 {:?}", kind)),
    }
}

fn build_op_reviews(sub: &Submission, db: &Db) -> Vec<OpReview> {
    sub.operations
        .iter()
        .enumerate()
        .map(|(index, op)| match op {
            SubmissionOp::UpsertEntity { kind, entity } => {
                let id = entity_id_from_value(entity).unwrap_or_default();
                let title = entity
                    .get("title")
                    .or_else(|| entity.get("name"))
                    .or_else(|| entity.get("statement"))
                    .and_then(|v| v.as_str())
                    .unwrap_or(&id);
                let existing = get_entity_json(db, *kind, &id);
                let (status, field_diffs) = match existing {
                    None => (OpStatus::Create, vec![]),
                    Some(cur) if cur == *entity => (OpStatus::NoopDuplicate, vec![]),
                    Some(cur) => {
                        let diffs =
                            compute_json_diffs(&cur, &merged_entity(db, *kind, &id, entity));
                        let has_conflict = diffs.iter().any(|d| d.is_conflict);
                        if diffs.is_empty() {
                            return OpReview {
                                index,
                                op: op.clone(),
                                summary: format!("{:?} · {title}", kind),
                                target_id: id,
                                status: OpStatus::NoopDuplicate,
                                field_diffs: diffs,
                            };
                        }
                        (
                            if has_conflict {
                                OpStatus::Conflict
                            } else {
                                OpStatus::Update
                            },
                            diffs,
                        )
                    }
                };
                OpReview {
                    index,
                    op: op.clone(),
                    summary: format!("{:?} · {title}", kind),
                    target_id: id,
                    status,
                    field_diffs,
                }
            }
            SubmissionOp::UpdateCardFields { card_id, fields } => {
                let mut diffs = Vec::new();
                let mut has_conflict = false;
                let mut all_same = true;
                let cur_card = db.cards.get(card_id);
                for (k, inc) in fields {
                    let old = cur_card.and_then(|c| c.fields.get(k));
                    let is_same = old == Some(inc);
                    let metadata_only = old.is_some_and(|s| s.value == inc.value && !is_same);
                    let cur_val = old.map(|s| {
                        if metadata_only {
                            serde_json::json!(s)
                        } else {
                            s.value.clone()
                        }
                    });
                    if !is_same {
                        all_same = false;
                    }
                    let is_conflict = cur_val.is_some() && !is_same;
                    if is_conflict {
                        has_conflict = true;
                    }
                    diffs.push(FieldDiff {
                        key: k.clone(),
                        current: cur_val,
                        incoming: if metadata_only {
                            serde_json::json!(inc)
                        } else {
                            inc.value.clone()
                        },
                        is_conflict,
                    });
                }
                let status = if all_same {
                    OpStatus::NoopDuplicate
                } else if has_conflict {
                    OpStatus::Conflict
                } else {
                    OpStatus::Update
                };
                let title = cur_card.map(|c| c.title.as_str()).unwrap_or(card_id);
                OpReview {
                    index,
                    op: op.clone(),
                    summary: format!("更新卡片字段 · {title}"),
                    target_id: card_id.clone(),
                    status,
                    field_diffs: diffs,
                }
            }
            SubmissionOp::AddLink { link } => {
                let dup = db.links.find(&link.from, link.role, &link.to).is_some();
                OpReview {
                    index,
                    op: op.clone(),
                    summary: format!("关系 {} —{}→ {}", link.from, link.role.label(), link.to),
                    target_id: format!("{}->{}", link.from, link.to),
                    status: if dup {
                        OpStatus::NoopDuplicate
                    } else {
                        OpStatus::Create
                    },
                    field_diffs: vec![],
                }
            }
        })
        .collect()
}

fn compute_json_diffs(cur: &Value, inc: &Value) -> Vec<FieldDiff> {
    let mut diffs = Vec::new();
    if let (Some(co), Some(io)) = (cur.as_object(), inc.as_object()) {
        for (k, iv) in io {
            let cv = co.get(k);
            if cv != Some(iv) {
                let is_conflict =
                    cv.is_some_and(|v| !v.is_null() && v != &Value::String(String::new()));
                diffs.push(FieldDiff {
                    key: k.clone(),
                    current: cv.cloned(),
                    incoming: iv.clone(),
                    is_conflict,
                });
            }
        }
    }
    diffs
}

fn get_entity_json(db: &Db, kind: Kind, id: &str) -> Option<Value> {
    macro_rules! grab {
        ($table:ident) => {
            db.$table.get(id).and_then(|e| serde_json::to_value(e).ok())
        };
    }
    match kind {
        Kind::Card => grab!(cards),
        Kind::Edge => grab!(edges),
        Kind::ComputeGraph => grab!(graphs),
        Kind::Gap => grab!(gaps),
        Kind::Version => grab!(versions),
        Kind::Run => grab!(runs),
        Kind::Experiment => grab!(experiments),
        Kind::Question => grab!(questions),
        Kind::Hypothesis => grab!(hypotheses),
        Kind::Anomaly => grab!(anomalies),
        Kind::Phenomenon => grab!(phenomena),
        Kind::Solution => grab!(solutions),
        Kind::Criterion => grab!(criteria),
        Kind::Dataset => grab!(datasets),
        Kind::Slice => grab!(slices),
        Kind::MethodMap => grab!(method_maps),
        Kind::Baseline => grab!(baselines),
        Kind::Snapshot => grab!(snapshots),
        Kind::Lineage => grab!(lineages),
        Kind::Trace => grab!(traces),
        Kind::Paper => grab!(papers),
        _ => None,
    }
}

fn put_entity_json(db: &mut Db, kind: Kind, value: Value) -> Result<(), StoreError> {
    macro_rules! apply_one {
        ($t:ty) => {{
            let ent: $t = serde_json::from_value(value)?;
            db.put(ent);
        }};
    }
    match kind {
        Kind::Card => apply_one!(Card),
        Kind::Edge => apply_one!(Edge),
        Kind::ComputeGraph => apply_one!(ComputeGraph),
        Kind::Gap => apply_one!(Gap),
        Kind::Version => apply_one!(ModelVersion),
        Kind::Run => apply_one!(Run),
        Kind::Experiment => apply_one!(Experiment),
        Kind::Question => apply_one!(Question),
        Kind::Hypothesis => {
            let h: Hypothesis = serde_json::from_value(value)?;
            crate::evidence::check_legacy_predictions(db, &h).map_err(invalid)?;
            db.put(h);
        }
        Kind::Anomaly => apply_one!(Anomaly),
        Kind::Phenomenon => apply_one!(Phenomenon),
        Kind::Solution => apply_one!(Solution),
        Kind::Criterion => apply_one!(Criterion),
        Kind::Dataset => apply_one!(Dataset),
        Kind::Slice => apply_one!(Slice),
        Kind::MethodMap => apply_one!(MethodMap),
        Kind::Baseline => apply_one!(Baseline),
        Kind::Snapshot => apply_one!(StructureSnapshot),
        Kind::Lineage => apply_one!(LineageMeta),
        Kind::Trace => apply_one!(Trace),
        Kind::Paper => apply_one!(Paper),
        _ => {
            return Err(StoreError::Invalid(format!(
                "不支持写入实体类型 {:?}",
                kind
            )))
        }
    }
    Ok(())
}

fn remove_entity_by_kind(db: &mut Db, kind: Kind, id: &str) -> Result<(), StoreError> {
    match kind {
        Kind::Card => {
            db.take::<Card>(id);
        }
        Kind::Edge => {
            db.take::<Edge>(id);
        }
        Kind::ComputeGraph => {
            db.take::<ComputeGraph>(id);
        }
        Kind::Gap => {
            db.take::<Gap>(id);
        }
        Kind::Version => {
            db.take::<ModelVersion>(id);
        }
        Kind::Run => {
            db.take::<Run>(id);
        }
        Kind::Experiment => {
            db.take::<Experiment>(id);
        }
        Kind::Question => {
            db.take::<Question>(id);
        }
        Kind::Hypothesis => {
            db.take::<Hypothesis>(id);
        }
        Kind::Anomaly => {
            db.take::<Anomaly>(id);
        }
        Kind::Phenomenon => {
            db.take::<Phenomenon>(id);
        }
        Kind::Solution => {
            db.take::<Solution>(id);
        }
        Kind::Criterion => {
            db.take::<Criterion>(id);
        }
        Kind::Dataset => {
            db.take::<Dataset>(id);
        }
        Kind::Slice => {
            db.take::<Slice>(id);
        }
        Kind::MethodMap => {
            db.take::<MethodMap>(id);
        }
        Kind::Baseline => {
            db.take::<Baseline>(id);
        }
        Kind::Snapshot => {
            db.take::<StructureSnapshot>(id);
        }
        Kind::Lineage => {
            db.take::<LineageMeta>(id);
        }
        Kind::Trace => {
            db.take::<Trace>(id);
        }
        Kind::Paper => {
            db.take::<Paper>(id);
        }
        _ => {}
    }
    Ok(())
}

fn overlay(base: &mut Value, incoming: &Value) {
    if let (Some(current), Some(fields)) = (base.as_object_mut(), incoming.as_object()) {
        for (key, val) in fields {
            overlay(current.entry(key).or_insert(Value::Null), val);
        }
    } else {
        *base = incoming.clone();
    }
}

fn merged_entity(db: &Db, kind: Kind, id: &str, patch: &Value) -> Value {
    let mut merged = get_entity_json(db, kind, id).unwrap_or(Value::Null);
    overlay(&mut merged, patch);
    merged
}

fn ensure_readable(issues: &[crate::Issue]) -> Result<(), StoreError> {
    if let Some(i) = issues.iter().find(|i| i.level == crate::Level::Error) {
        return Err(invalid(i.to_string()));
    }
    Ok(())
}

pub(crate) fn check_changes(before: &Db, after: &Db) -> Result<(), StoreError> {
    let previous = crate::validate::validate(before);
    for i in crate::validate::validate(after) {
        if i.level == crate::Level::Error && !previous.contains(&i) {
            return Err(invalid(format!("引用校验失败：{i}")));
        }
    }
    Ok(())
}

fn apply_in_memory(
    sub: &Submission,
    decisions: &[OpResolution],
    db: &mut Db,
) -> Result<(), StoreError> {
    if decisions.len() != sub.operations.len() {
        return Err(invalid("每项操作都需要一个审阅决定"));
    }
    for (op, res) in sub.operations.iter().zip(decisions) {
        if matches!(res, OpResolution::Reject | OpResolution::KeepCurrent) {
            continue;
        }
        match op {
            SubmissionOp::UpsertEntity { kind, entity } => {
                if *res == OpResolution::MarkConflict {
                    continue;
                }
                let id = entity_id_from_value(entity).ok_or_else(|| invalid("缺少实体 ID"))?;
                if !safe_name(&id) || Kind::of_id(&id) != Some(*kind) || is_human_only_kind(*kind) || *kind == Kind::ComputeGraph {
                    return Err(invalid("实体 ID 或创建权限不正确"));
                }
                let mut merged = merged_entity(db, *kind, &id, entity);
                if *kind == Kind::Snapshot {
                    let mut new: StructureSnapshot = serde_json::from_value(merged.clone())?;
                    // 新快照的 hash 可以留空，由平台按规范内容计算。
                    if new.hash.is_empty() && !db.snapshots.contains_key(&id) {
                        new.hash = new.compute_hash();
                        merged = serde_json::to_value(&new)?;
                    }
                    if db.snapshots.get(&id).is_some_and(|old| *old != new) {
                        return Err(invalid(format!("历史结构快照 {id} 只读，请创建新快照")));
                    }
                    if new.hash != new.compute_hash() {
                        return Err(invalid(format!("结构快照 {id} 的内容指纹不符")));
                    }
                }
                if *kind == Kind::Run {
                    if let Some(old) = db.runs.get(&id) {
                        let new: Run = serde_json::from_value(merged.clone())?;
                        for old_eval in &old.evals {
                            if !new.evals.contains(old_eval) {
                                return Err(invalid(format!(
                                    "运行 {id} 中已登记的评测 {} 不可删除或改写；请使用新的 eval_id",
                                    old_eval.eval_id
                                )));
                            }
                        }
                    }
                }
                put_entity_json(db, *kind, merged)?;
            }
            SubmissionOp::UpdateCardFields { card_id, fields } => {
                let card = db
                    .cards
                    .get_mut(card_id)
                    .ok_or_else(|| invalid(format!("卡片 {card_id} 不存在")))?;
                for (k, incoming) in fields {
                    if *res == OpResolution::MarkConflict {
                        if let Some(current) = card.fields.get_mut(k) {
                            if current != incoming {
                                current.status = FieldStatus::Conflict;
                                if !current.candidates.contains(incoming) {
                                    current.candidates.push(incoming.clone());
                                }
                            }
                            continue;
                        }
                    }
                    let mut accepted = incoming.clone();
                    if *res != OpResolution::MarkConflict
                        && accepted.status == FieldStatus::Conflict
                    {
                        accepted.status = FieldStatus::Confirmed;
                    }
                    card.fields.insert(k.clone(), accepted);
                }
            }
            SubmissionOp::AddLink { link } => {
                if *res == OpResolution::MarkConflict {
                    continue;
                }
                let checked = link.clone().by(Author::Codex);
                crate::research::check_link(db, &checked).map_err(invalid)?;
                if let Some(old) = db.links.find(&checked.from, checked.role, &checked.to) {
                    if (
                        old.run_role,
                        old.impl_role,
                        &old.ablated_lineages,
                        old.target_rev,
                        old.prediction_state,
                    ) != (
                        checked.run_role,
                        checked.impl_role,
                        &checked.ablated_lineages,
                        checked.target_rev,
                        checked.prediction_state,
                    ) {
                        return Err(invalid("同一关系已有不同角色或约束，请核对"));
                    }
                }
                db.links
                    .insert_checked(checked, Layer::Project)
                    .map_err(|e| invalid(e.to_string()))?;
            }
        }
    }
    Ok(())
}

fn verified_source(
    store: &Store,
    review: &SubmissionReview,
) -> Result<(PathBuf, Vec<u8>), StoreError> {
    if !safe_name(&review.file_name) || !safe_name(&review.submission.submission_id) {
        return Err(invalid("无效的提交路径"));
    }
    let src = submissions_dir(store).join(&review.file_name);
    let bytes = fs::read(&src).map_err(|e| io_err(&src, e))?;
    if hash_bytes(&bytes) != review.content_hash
        || serde_json::from_slice::<Submission>(&bytes)? != review.submission
    {
        return Err(invalid("待审文件已经变更，请刷新收件箱"));
    }
    Ok((src, bytes))
}

pub(crate) fn fresh_db_under_lock(store: &Store) -> Result<Db, StoreError> {
    let (db, issues) = store.load_under_lock()?;
    ensure_readable(&issues)?;
    Ok(db)
}

/// 审阅决定先落在内存副本。选择子集后重新校验，所有数据、撤回快照和归档在同一批提交。
pub fn apply_submission(
    store: &Store,
    db: &mut Db,
    review: &SubmissionReview,
    resolutions: &[OpResolution],
) -> Result<RollbackBundle, StoreError> {
    let mut batch = FileBatch::open(store)?;
    let (source, original) = verified_source(store, review)?;
    let current = fresh_db_under_lock(store)?;
    let id = &review.submission.submission_id;
    if merged_index(store).0.contains(id) {
        return Err(invalid("该提交已经合并，请刷新收件箱"));
    }
    let ops = build_op_reviews(&review.submission, &current);
    if ops.len() != review.ops.len()
        || ops
            .iter()
            .zip(&review.ops)
            .any(|(a, b)| a.status != b.status || a.field_diffs != b.field_diffs)
    {
        return Err(invalid("项目数据已变更，请刷新后再审阅"));
    }
    let mut after = current.clone();
    apply_in_memory(&review.submission, resolutions, &mut after)?;
    check_changes(&current, &after)?;
    let mut touched = BTreeSet::new();
    let mut deferred = Vec::new();
    for (op, res) in review.submission.operations.iter().zip(resolutions) {
        match op {
            SubmissionOp::UpsertEntity { kind, entity } => {
                if *res == OpResolution::MarkConflict {
                    deferred.push(op.clone());
                }
                touched.insert((
                    *kind,
                    entity_id_from_value(entity).ok_or_else(|| invalid("缺少实体 ID"))?,
                ));
            }
            SubmissionOp::UpdateCardFields { card_id, .. } => {
                touched.insert((Kind::Card, card_id.clone()));
            }
            SubmissionOp::AddLink { .. } => {
                if *res == OpResolution::MarkConflict {
                    deferred.push(op.clone());
                }
            }
        }
    }
    let mut entities = Vec::new();
    for (kind, key) in touched {
        let typed_before = get_entity_json(&current, kind, &key);
        let typed_after = get_entity_json(&after, kind, &key);
        if typed_before == typed_after {
            continue;
        }
        let path = store.entity_path(kind, &key);
        let bytes = read_optional(&path)?;
        let raw: Option<Value> = bytes.as_deref().map(serde_json::from_slice).transpose()?;
        if let Some(value) = &raw {
            let mut reread = Db::default();
            put_entity_json(&mut reread, kind, value.clone())?;
            if get_entity_json(&reread, kind, &key) != typed_before {
                return Err(invalid("审阅后实体文件变更，请刷新"));
            }
        } else if typed_before.is_some() {
            return Err(invalid("审阅后实体文件已移除"));
        }
        let after_json = project_delta(typed_before.as_ref(), typed_after.as_ref(), raw.as_ref());
        batch.set_checked(
            path,
            bytes,
            after_json
                .as_ref()
                .map(serde_json::to_vec_pretty)
                .transpose()?,
        )?;
        entities.push(EntityBackup {
            kind,
            id: key,
            before_json: raw,
            after_json,
        });
    }
    let links_added = after
        .links
        .iter()
        .filter(|l| current.links.find(&l.from, l.role, &l.to).is_none())
        .cloned()
        .collect();
    let mut bundle = RollbackBundle {
        submission_id: id.clone(),
        content_hash: review.content_hash.clone(),
        applied_at: now_ms(),
        entities,
        links_before: Vec::new(),
        links_added,
        format: 2,
        deferred: None,
    };
    if !deferred.is_empty() {
        let mut next = review.submission.clone();
        next.submission_id = crate::new_id(Kind::Inbox);
        next.operations = deferred;
        let file = format!("{}.json", &next.submission_id);
        batch.set(
            submissions_dir(store).join(&file),
            Some(serde_json::to_vec_pretty(&next)?),
        )?;
        bundle.deferred = Some(file);
    }
    batch.set(
        history_bundle_path(store, id),
        Some(serde_json::to_vec_pretty(&bundle)?),
    )?;
    if current.links != after.links {
        batch.set(
            store.root().join(crate::store::LINKS_FILE),
            Some(after.links.to_jsonl().into_bytes()),
        )?;
    }
    batch.set(
        merged_dir(store).join(format!("{id}.json")),
        Some(original.clone()),
    )?;
    batch.set_checked(source, Some(original), None)?;
    batch.commit()?;
    *db = after;
    Ok(bundle)
}

pub fn reject_submission(
    store: &Store,
    review: &SubmissionReview,
    reason: &str,
) -> Result<RejectionReport, StoreError> {
    let mut batch = FileBatch::open(store)?;
    let (src, _) = verified_source(store, review)?;
    move_to_rejected(
        &mut batch,
        store,
        &src,
        &review.submission.submission_id,
        vec![reason.to_owned()],
    )
}

// 老文件可省略有默认值的字段，也可能带有当前版本未知的键。只把类型层实际变化投到原始对象。
fn project_delta(
    before: Option<&Value>,
    after: Option<&Value>,
    raw: Option<&Value>,
) -> Option<Value> {
    if before == after {
        return raw.cloned();
    }
    if let (Some(Value::Object(a)), Some(Value::Object(b))) = (before, after) {
        let mut result = raw.and_then(Value::as_object).cloned().unwrap_or_default();
        for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            match project_delta(a.get(key), b.get(key), result.get(key)) {
                Some(v) => {
                    result.insert(key.clone(), v);
                }
                None => {
                    result.remove(key);
                }
            }
        }
        return Some(Value::Object(result));
    }
    after.cloned()
}

/// 把 expected→desired 的实际差异应用于 current；无关字段的后续编辑原样保留。
fn reverse_delta(
    expected: Option<&Value>,
    desired: Option<&Value>,
    current: Option<&Value>,
) -> Result<Option<Value>, String> {
    if expected == desired {
        return Ok(current.cloned());
    }
    if current == expected || current == desired {
        return Ok(desired.cloned());
    }
    if let (Some(Value::Object(a)), Some(Value::Object(b)), Some(Value::Object(c))) =
        (expected, desired, current)
    {
        let mut result = c.clone();
        for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
            let value = reverse_delta(a.get(key), b.get(key), c.get(key))
                .map_err(|why| format!("{key}：{why}"))?;
            if let Some(v) = value {
                result.insert(key.clone(), v);
            } else {
                result.remove(key);
            }
        }
        return Ok(Some(Value::Object(result)));
    }
    Err("当前内容已被后续编辑修改，无法安全恢复".into())
}

pub fn rollback_submission(store: &Store, db: &mut Db, id: &str) -> Result<(), StoreError> {
    if !safe_name(id) {
        return Err(invalid("无效提交 ID"));
    }
    let mut batch = FileBatch::open(store)?;
    let hist = history_bundle_path(store, id);
    let bundle: RollbackBundle =
        serde_json::from_slice(&fs::read(&hist).map_err(|e| io_err(&hist, e))?)?;
    if bundle.submission_id != id || bundle.format != 2 {
        return Err(invalid(
            "旧历史缺少合并后的字段快照，保留现有数据，请人工比对原件",
        ));
    }
    let current = fresh_db_under_lock(store)?;
    let mut after = current.clone();
    for item in &bundle.entities {
        if !safe_name(&item.id) || Kind::of_id(&item.id) != Some(item.kind) {
            return Err(invalid("历史中含无效实体 ID"));
        }
        let path = store.entity_path(item.kind, &item.id);
        let bytes = read_optional(&path)?;
        let now = bytes.as_deref().map(serde_json::from_slice).transpose()?;
        let next = reverse_delta(
            item.after_json.as_ref(),
            item.before_json.as_ref(),
            now.as_ref(),
        )
        .map_err(|e| invalid(format!("{}：{e}", item.id)))?;
        if let Some(v) = &next {
            put_entity_json(&mut after, item.kind, v.clone())?;
        } else {
            remove_entity_by_kind(&mut after, item.kind, &item.id)?;
        }
        batch.set_checked(
            path,
            bytes,
            next.map(|v| serde_json::to_vec_pretty(&v)).transpose()?,
        )?;
    }
    for link in &bundle.links_added {
        if let Some(latest) = after.links.find(&link.from, link.role, &link.to) {
            if latest != link {
                return Err(invalid("关系已被后续操作修改，未撤回"));
            }
            after.links.remove(&link.from, link.role, &link.to);
        }
    }
    check_changes(&current, &after)?;
    if after.links != current.links {
        batch.set(
            store.root().join(crate::store::LINKS_FILE),
            Some(after.links.to_jsonl().into_bytes()),
        )?;
    }
    batch.set(hist, None)?;
    batch.set(merged_dir(store).join(format!("{id}.json")), None)?;
    batch.commit()?;
    *db = after;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::tmpdir, workspace, Sourced};
    use serde_json::json;

    fn demo(tag: &str) -> (Store, Db) {
        let (space, _) = Store::init_space(tmpdir(tag), "测试空间").unwrap();
        workspace::create_demo(&space).unwrap()
    }

    fn propose(store: &Store, db: &Db, id: &str, ops: Vec<SubmissionOp>) -> ScanOutcome {
        let sub = Submission {
            schema_version: SCHEMA_VERSION,
            submission_id: id.into(),
            template_id: None,
            template_version: None,
            context: Value::Null,
            operations: ops,
        };
        let dir = submissions_dir(store);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_vec_pretty(&sub).unwrap(),
        )
        .unwrap();
        scan_submissions(store, db, None).unwrap()
    }

    fn upsert(kind: Kind, entity: Value) -> SubmissionOp {
        SubmissionOp::UpsertEntity { kind, entity }
    }
    fn set_field(key: &str, value: i32) -> SubmissionOp {
        SubmissionOp::UpdateCardFields {
            card_id: "card_d1".into(),
            fields: BTreeMap::from([(key.into(), Sourced::confirmed(value))]),
        }
    }

    #[test]
    fn sparse_entity_edit_and_rollback_preserve_legacy_and_unknown_fields() {
        let (store, mut db) = demo("m3-sparse");
        let path = store.entity_path(Kind::Card, "card_d1");
        let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw["unrecognized_research_note"] = json!("保留原件");
        raw.as_object_mut().unwrap().remove("rev");
        fs::write(&path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();
        let op = upsert(Kind::Card, json!({"id":"card_d1","rev":2,"title":"新标题"}));
        let review = propose(&store, &db, "sparse", vec![op]).pending.remove(0);
        let keys: Vec<_> = review.ops[0]
            .field_diffs
            .iter()
            .map(|d| d.key.as_str())
            .collect();
        assert_eq!(keys, ["rev", "title"]);
        let before = db.cards["card_d1"].clone();
        apply_submission(&store, &mut db, &review, &[OpResolution::Accept]).unwrap();
        let mut expected = before;
        expected.rev = 2;
        expected.title = "新标题".into();
        assert_eq!(db.cards["card_d1"], expected);
        assert!(crate::validate::validate(&db).is_empty());
        let stored: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            stored["unrecognized_research_note"],
            raw["unrecognized_research_note"]
        );
        rollback_submission(&store, &mut db, "sparse").unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
            raw
        );
    }

    #[test]
    fn older_rollback_keeps_later_edits_and_refuses_conflicting_changes() {
        let (store, mut db) = demo("m3-rollback-later");
        for (id, key, n) in [
            ("first", "measure_a", 1),
            ("second", "measure_b", 2),
            ("third", "measure_b", 3),
        ] {
            let rev = propose(&store, &db, id, vec![set_field(key, n)])
                .pending
                .remove(0);
            apply_submission(&store, &mut db, &rev, &[OpResolution::TakeIncoming]).unwrap();
        }
        rollback_submission(&store, &mut db, "first").unwrap();
        assert!(!db.cards["card_d1"].fields.contains_key("measure_a"));
        assert_eq!(db.cards["card_d1"].fields["measure_b"].value, json!(3));
        assert!(rollback_submission(&store, &mut db, "second").is_err());
        assert_eq!(
            store.load().unwrap().0.cards["card_d1"].fields["measure_b"].value,
            json!(3)
        );
        assert!(history_bundle_path(&store, "second").exists());
        rollback_submission(&store, &mut db, "third").unwrap();
        rollback_submission(&store, &mut db, "second").unwrap();
        assert!(!db.cards["card_d1"].fields.contains_key("measure_b"));
    }

    #[test]
    fn failed_history_and_interrupted_batch_leave_original_files_available_for_retry() {
        let (store, mut db) = demo("m3-io-retry");
        let rev = propose(&store, &db, "test_io", vec![set_field("review", 42)])
            .pending
            .remove(0);
        let history = store.root().join(".rc/history");
        if history.is_dir() {
            fs::remove_dir(&history).unwrap();
        }
        fs::write(&history, "occupied").unwrap();
        let path = store.entity_path(Kind::Card, "card_d1");
        let original = fs::read(&path).unwrap();
        assert!(apply_submission(&store, &mut db, &rev, &[OpResolution::Accept]).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(submissions_dir(&store).join(&rev.file_name).exists());
        fs::remove_file(history).unwrap();
        // 中途退出发生在预写日志落盘、第一项写入、第二项尚未写入之后。
        {
            let mut batch = FileBatch::open(&store).unwrap();
            batch
                .set(path.clone(), Some(b"interrupted".to_vec()))
                .unwrap();
            batch
                .set(store.root().join("second-file"), Some(b"pending".to_vec()))
                .unwrap();
            write_atomic(&batch.journal, &serde_json::to_vec(&batch.changes).unwrap()).unwrap();
            batch.write(&batch.changes[0], true).unwrap();
        }
        store.load().expect("打开项目时应先恢复中断的批次");
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!store.root().join("second-file").exists());
        apply_submission(&store, &mut db, &rev, &[OpResolution::Accept]).unwrap();
        assert_eq!(db.cards["card_d1"].fields["review"].value, json!(42));
    }

    #[test]
    fn invalid_parent_or_partial_selection_is_refused_before_writing() {
        let (store, mut db) = demo("m3-child");
        let mut parent = serde_json::to_value(&db.cards["card_d1"]).unwrap();
        parent["id"] = json!("card_new_parent");
        let mut child = parent.clone();
        child["id"] = json!("card_new_child");
        child["parent_id"] = json!("card_new_parent");
        let scan = propose(
            &store,
            &db,
            "orphan",
            vec![upsert(Kind::Card, child.clone())],
        );
        assert!(scan.pending.is_empty());
        assert_eq!(scan.newly_rejected.len(), 1);
        let review = propose(
            &store,
            &db,
            "family",
            vec![upsert(Kind::Card, parent), upsert(Kind::Card, child)],
        )
        .pending
        .remove(0);
        assert!(apply_submission(
            &store,
            &mut db,
            &review,
            &[OpResolution::Reject, OpResolution::Accept]
        )
        .is_err());
        assert!(!store.entity_path(Kind::Card, "card_new_child").exists());
        assert!(!history_bundle_path(&store, "family").exists());
        apply_submission(
            &store,
            &mut db,
            &review,
            &[OpResolution::Accept, OpResolution::Accept],
        )
        .unwrap();
    }

    #[test]
    fn legacy_card_graphs_are_read_only_and_new_snapshots_get_their_hash() {
        let (store, mut db) = demo("m2a-graph-submit");
        let graph = json!({"id": "cg_new", "card_id": "card_d1", "nodes": [], "edges": []});
        let scan = propose(&store, &db, "legacy_graph", vec![upsert(Kind::ComputeGraph, graph)]);
        assert_eq!(scan.newly_rejected.len(), 1);
        assert!(scan.newly_rejected[0].1.errors[0].contains("旧卡片计算图只读"));
        assert!(!store.entity_path(Kind::ComputeGraph, "cg_new").exists());

        let path = store.entity_path(Kind::Snapshot, "snap_a0");
        let mut snapshot: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        snapshot["id"] = json!("snap_new");
        snapshot["hash"] = json!("");
        snapshot["components"][0]["params"]["new_window"] = json!(Sourced::confirmed(2048));
        let review = propose(&store, &db, "new_snapshot", vec![upsert(Kind::Snapshot, snapshot)])
            .pending
            .remove(0);
        apply_submission(&store, &mut db, &review, &[OpResolution::Accept]).unwrap();
        let saved = &db.snapshots["snap_new"];
        assert_eq!(saved.hash, saved.compute_hash());
    }

    #[test]
    fn frozen_snapshots_and_submission_id_collisions_preserve_originals() {
        let (store, mut db) = demo("m3-preserve");
        let path = store.entity_path(Kind::Snapshot, "snap_a0");
        let raw = fs::read(&path).unwrap();
        let mut snapshot: Value = serde_json::from_slice(&raw).unwrap();
        snapshot["components"][0]["params"]["new_window"] = json!(Sourced::confirmed(2048));
        assert_eq!(
            propose(
                &store,
                &db,
                "rewrite_snap",
                vec![upsert(Kind::Snapshot, snapshot)]
            )
            .newly_rejected
            .len(),
            1
        );
        assert_eq!(fs::read(path).unwrap(), raw);

        let review = propose(&store, &db, "same_id", vec![set_field("measure_a", 1)])
            .pending
            .remove(0);
        apply_submission(&store, &mut db, &review, &[OpResolution::Accept]).unwrap();
        let scan = propose(&store, &db, "same_id", vec![set_field("measure_b", 2)]);
        assert_eq!(scan.newly_rejected.len(), 1);
        assert!(scan.duplicates_skipped.is_empty());
        assert!(
            fs::read_to_string(rejected_dir(&store).join("same_id.json"))
                .unwrap()
                .contains("measure_b")
        );
        assert!(fs::read_to_string(merged_dir(&store).join("same_id.json"))
            .unwrap()
            .contains("measure_a"));
    }

    #[test]
    #[cfg(unix)]
    fn a_read_only_project_without_transaction_history_opens_without_creating_files() {
        use std::os::unix::fs::PermissionsExt;
        let path = tmpdir("legacy-read-only");
        let (store, _) = Store::init_project(&path, "只读项目").unwrap();
        assert!(!path.join(".rc").exists());
        let original = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o555)).unwrap();
        let result = store.load();
        fs::set_permissions(&path, original).unwrap();
        let (reopened, issues) = result.unwrap();
        assert!(issues.is_empty());
        assert_eq!(reopened.project.unwrap().name, "只读项目");
        assert!(!path.join(".rc").exists());
    }

    #[test]
    fn submissions_can_append_but_cannot_remove_or_rewrite_recorded_evaluations() {
        let (store, mut db) = demo("submission-run-evidence");
        let old = db.runs["run_a2"].clone();
        let path = store.entity_path(Kind::Run, &old.id);
        let original = fs::read(&path).unwrap();
        for (name, replacement) in [
            ("remove", vec![]),
            ("rewrite", {
                let mut changed = old.evals.clone();
                changed[0].value += 0.1;
                changed
            }),
        ] {
            let op = upsert(Kind::Run, json!({"id": old.id, "evals": replacement}));
            let review = propose(&store, &db, name, vec![op]);
            assert_eq!(review.newly_rejected.len(), 1);
            assert!(review.newly_rejected[0]
                .1
                .errors
                .iter()
                .any(|e| e.contains("不可删除或改写")));
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        let mut updated = old.evals.clone();
        let mut next = updated[0].clone();
        next.eval_id = "eval_appended_test".into();
        updated.push(next);
        let op = upsert(Kind::Run, json!({"id": old.id, "evals": updated}));
        let review = propose(&store, &db, "append", vec![op]).pending.remove(0);
        apply_submission(&store, &mut db, &review, &[OpResolution::TakeIncoming]).unwrap();
        assert_eq!(store.load().unwrap().0.runs[&old.id].evals, updated);
    }

    #[test]
    fn whole_entity_conflict_leaves_original_and_reviewable_proposal() {
        let (store, mut db) = demo("m3-mark-entity");
        let old = db.cards["card_d1"].clone();
        let op = upsert(Kind::Card, json!({"id":"card_d1","title":"提议标题"}));
        let review = propose(&store, &db, "conflict", vec![op.clone()])
            .pending
            .remove(0);
        let bundle =
            apply_submission(&store, &mut db, &review, &[OpResolution::MarkConflict]).unwrap();
        assert!(bundle.deferred.is_some());
        assert_eq!(db.cards["card_d1"], old);
        let pending = scan_submissions(&store, &db, None).unwrap().pending;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].submission.operations, [op]);
        apply_submission(&store, &mut db, &pending[0], &[OpResolution::TakeIncoming]).unwrap();
        assert_eq!(db.cards["card_d1"].title, "提议标题");
    }

    #[test]
    fn submission_rejects_verdict_and_broken_refs() {
        let dir = tmpdir("m3-sub-reject");
        let (space, _) = Store::init_space(&dir, "测试空间").unwrap();
        let (store, db) = workspace::create_demo(&space).unwrap();
        let sub_dir = store.root().join("submissions");
        fs::create_dir_all(&sub_dir).unwrap();

        let bad = Submission {
            schema_version: SCHEMA_VERSION,
            submission_id: "sub_bad_verdict".into(),
            template_id: Some("run_import".into()),
            template_version: Some("v5.2.1".into()),
            context: json!({}),
            operations: vec![
                SubmissionOp::UpsertEntity {
                    kind: Kind::Verdict,
                    entity: json!({"id": "vd_forged"}),
                },
                SubmissionOp::UpdateCardFields {
                    card_id: "card_missing_999".into(),
                    fields: BTreeMap::from([("k".into(), Sourced::unverified("v"))]),
                },
            ],
        };
        fs::write(
            sub_dir.join("sub_bad_verdict.json"),
            serde_json::to_vec_pretty(&bad).unwrap(),
        )
        .unwrap();

        let out = scan_submissions(&store, &db, None).unwrap();
        assert!(out.pending.is_empty());
        assert_eq!(out.newly_rejected.len(), 1);
        assert!(out.newly_rejected[0].1.errors.len() >= 2);
        assert!(store
            .root()
            .join("submissions/rejected/sub_bad_verdict.report.json")
            .is_file());
    }

    #[test]
    fn submission_conflict_dedup_retry_and_batch_rollback() {
        let dir = tmpdir("m3-sub-flow");
        let (space, _) = Store::init_space(&dir, "测试空间").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let (space_db, _) = space.load().unwrap();

        // 给 card_d1 放一个已有字段用于制造冲突
        let mut card = db.cards["card_d1"].clone();
        card.fields
            .insert("window_tokens".into(), Sourced::confirmed(512));
        store.save(&card).unwrap();
        db.put(card);

        let sub = Submission {
            schema_version: SCHEMA_VERSION,
            submission_id: "sub_conflict_1".into(),
            template_id: Some("material_extract".into()),
            template_version: Some("v5.2.1".into()),
            context: json!({"source": "audit"}),
            operations: vec![
                SubmissionOp::UpsertEntity {
                    kind: Kind::Slice,
                    entity: serde_json::to_value(Slice {
                        id: "sl_new_m3".into(),
                        name: "超长 64k 跨界切片".into(),
                        dataset_id: "ds_longqa".into(),
                        dataset_version: "1.0".into(),
                        version: 1,
                        rule: "len >= 65536".into(),
                        description: "M3 提交新增切片".into(),
                        previous_versions: vec![],
                    })
                    .unwrap(),
                },
                SubmissionOp::UpdateCardFields {
                    card_id: "card_d1".into(),
                    fields: BTreeMap::from([("window_tokens".into(), Sourced::unverified(1024))]),
                },
            ],
        };
        let payload = serde_json::to_vec_pretty(&sub).unwrap();
        let sub_dir = store.root().join("submissions");
        fs::create_dir_all(&sub_dir).unwrap();
        fs::write(sub_dir.join("sub_conflict_1.json"), &payload).unwrap();

        let scan = scan_submissions(&store, &db, Some(&space_db)).unwrap();
        assert_eq!(scan.pending.len(), 1);
        let rev = &scan.pending[0];
        assert_eq!(rev.conflict_count(), 1);
        assert_eq!(rev.ops[0].status, OpStatus::Create);
        assert_eq!(rev.ops[1].status, OpStatus::Conflict);

        // 裁决：新增切片接受，冲突采用提议值 1024
        apply_submission(
            &store,
            &mut db,
            rev,
            &[OpResolution::Accept, OpResolution::TakeIncoming],
        )
        .unwrap();
        assert!(db.slices.contains_key("sl_new_m3"));
        assert_eq!(
            db.cards["card_d1"].fields["window_tokens"].value,
            json!(1024)
        );

        // 重复投放相同提交（重试）：必须去重跳过，不重复创建
        fs::write(sub_dir.join("sub_conflict_1_retry.json"), &payload).unwrap();
        let retry = scan_submissions(&store, &db, Some(&space_db)).unwrap();
        assert!(retry.pending.is_empty());
        assert_eq!(retry.duplicates_skipped, vec!["sub_conflict_1"]);

        // 整批撤回：恢复到合并前状态
        rollback_submission(&store, &mut db, "sub_conflict_1").unwrap();
        assert!(!db.slices.contains_key("sl_new_m3"));
        assert_eq!(
            db.cards["card_d1"].fields["window_tokens"].value,
            json!(512)
        );
        let (reopened, _) = store.load().unwrap();
        assert!(!reopened.slices.contains_key("sl_new_m3"));
        assert_eq!(
            reopened.cards["card_d1"].fields["window_tokens"].value,
            json!(512)
        );
    }
}
