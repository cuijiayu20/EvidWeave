//! Space membership and first-run content. Project contents live independently of the space.
use crate::store::{io_err, PROJECT_FILE, SPACE_FILE};
use crate::{new_id, Db, Kind, ProjectRef, Space, Store, StoreError};
use std::fs;
use std::path::Path;

mod demo;
mod legacy;

pub use demo::create_demo;
pub use legacy::migrate_workspace;

fn invalid(message: impl Into<String>) -> StoreError {
    StoreError::Invalid(message.into())
}

pub fn create_project(space: &Store, path: &Path, name: &str) -> Result<(Store, Db), StoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(invalid("请填写项目名称"));
    }
    require_space(space)?;
    let project = build_project(path, name, |_| Ok(()))?;
    register_project(space, path)?;
    Ok(project)
}

fn require_space(store: &Store) -> Result<(), StoreError> {
    if store.root().join(SPACE_FILE).is_file() && !store.root().join(PROJECT_FILE).exists() {
        Ok(())
    } else {
        Err(invalid(format!("{} 不是空间目录", store.root().display())))
    }
}

/// Build a new project next to its destination. Publish the complete directory in one
/// rename when possible. An existing research folder keeps all its original contents.
fn build_project(
    path: &Path,
    name: &str,
    populate: impl FnOnce(&mut Db) -> Result<(), StoreError>,
) -> Result<(Store, Db), StoreError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if path.file_name().is_none() {
        return Err(invalid("请指定项目文件夹"));
    }
    if path.join(PROJECT_FILE).exists()
        || path.join(SPACE_FILE).exists()
        || path.join("workspace.json").exists()
    {
        return Err(StoreError::Exists(path.to_owned()));
    }
    fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    let staging = parent.join(format!(".rc-create-{}", new_id(Kind::Project)));
    fs::create_dir(&staging).map_err(|e| io_err(&staging, e))?;
    let result = (|| {
        let (draft, mut db) = Store::init_project(&staging, name)?;
        populate(&mut db)?;
        draft.save_all(&db)?;
        if path.exists() {
            publish_into_folder(&staging, path, name)?;
            crate::project_guide::ensure_project_guide(path)?;
            let store = Store::new(path);
            let (published, _) = store.load()?;
            return Ok((store, published));
        }
        fs::rename(&staging, path).map_err(|e| io_err(path, e))?;
        Ok((Store::new(path), db))
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

// Research projects are often placed inside a pre-existing Git repository. Move only
// our three reserved entries, recording unfinished publication until the manifest lands.
fn publish_into_folder(staging: &Path, dest: &Path, name: &str) -> Result<(), StoreError> {
    let lock_path = dest.join(".rc-initialize.lock");
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|e| io_err(&lock_path, e))?;
    lock.lock().map_err(|e| io_err(&lock_path, e))?;
    if [PROJECT_FILE, SPACE_FILE, "workspace.json"]
        .iter()
        .any(|p| dest.join(p).exists())
    {
        return Err(StoreError::Exists(dest.to_owned()));
    }
    let pending = dest.join(".rc-pending-project");
    if pending.is_symlink() {
        return Err(StoreError::Exists(pending));
    }
    if pending.exists() {
        // Resume a publication interrupted after moving entities/ or links/.
        let bytes = fs::read(pending.join(PROJECT_FILE)).map_err(|e| io_err(&pending, e))?;
        let p: crate::Project =
            serde_json::from_slice(&bytes).map_err(|_| invalid("未完成的项目清单无法读取"))?;
        if p.name != name || !pending.join(".m1-new-project").is_file() {
            return Err(invalid("所选目录有另一项未完成的初始化"));
        }
    } else {
        for entry in ["entities", "links"] {
            if dest.join(entry).symlink_metadata().is_ok() {
                return Err(invalid(format!(
                    "{} 已存在，请选择其他项目目录",
                    dest.join(entry).display()
                )));
            }
        }
        fs::write(staging.join(".m1-new-project"), b"1").map_err(|e| io_err(staging, e))?;
        fs::rename(staging, &pending).map_err(|e| io_err(&pending, e))?;
    }
    for entry in ["entities", "links", PROJECT_FILE] {
        let source = pending.join(entry);
        let target = dest.join(entry);
        if source.exists() {
            if target.symlink_metadata().is_ok() {
                return Err(StoreError::Exists(target));
            }
            fs::rename(&source, &target).map_err(|e| io_err(&target, e))?;
        } else if !target.exists() {
            return Err(invalid(format!("初始化数据缺失：{}", target.display())));
        }
    }
    let _ = fs::remove_file(pending.join(".m1-new-project"));
    let _ = fs::remove_dir(&pending);
    Ok(())
}

fn member(
    space_dir: &Path,
    project_path: &Path,
    project_id: &str,
) -> Result<ProjectRef, StoreError> {
    let path = match project_path.strip_prefix(space_dir) {
        Ok(relative) => relative
            .to_str()
            .ok_or_else(|| invalid("项目路径无法用 UTF-8 表示"))?
            .replace('\\', "/"),
        Err(_) => project_path
            .to_str()
            .ok_or_else(|| invalid("项目路径无法用 UTF-8 表示"))?
            .to_string(),
    };
    Ok(ProjectRef {
        id: project_id.to_string(),
        path,
    })
}

fn add_member(s: &mut Space, r: ProjectRef) -> Result<(), StoreError> {
    if let Some(previous) = s.projects.iter().find(|p| p.id == r.id || p.path == r.path) {
        if previous != &r {
            return Err(invalid(format!(
                "项目 ID 或路径已经登记在另一处：{}",
                previous.path
            )));
        }
    } else {
        s.projects.push(r);
    }
    Ok(())
}

fn register_many(space: &Store, refs: &[ProjectRef]) -> Result<(), StoreError> {
    update_space(space, |s| {
        for r in refs {
            add_member(s, r.clone())?;
        }
        Ok(())
    })?;
    Ok(())
}

/// Merge a board drag into the latest space manifest. Registering a project from the
/// CLI while the board is open must not disappear on the next drag.
pub fn set_board_position(space: &Store, id: &str, pos: crate::Pos) -> Result<Space, StoreError> {
    update_space(space, |s| {
        s.board_layout.insert(id.to_owned(), pos);
        Ok(())
    })
}

/// 在成员登记锁内只更新本次移动涉及的位置，保留其他进程登记的项目和布局。
pub fn apply_board_layout(store: &Store, from: &Space, to: &Space) -> Result<Space, StoreError> {
    update_space(store, |current| {
        if current.id != from.id || from.id != to.id {
            return Err(StoreError::Invalid("空间标识已变更".into()));
        }
        let ids: std::collections::BTreeSet<_> = from
            .board_layout
            .keys()
            .chain(to.board_layout.keys())
            .collect();
        for id in ids {
            let before = from.board_layout.get(id);
            let after = to.board_layout.get(id);
            if before == after {
                continue;
            }
            if current.board_layout.get(id) != before {
                return Err(StoreError::Invalid(format!("布局已被其他操作修改：{id}")));
            }
            if let Some(pos) = after {
                current.board_layout.insert(id.clone(), *pos);
            } else {
                current.board_layout.remove(id);
            }
        }
        Ok(())
    })
}

fn update_space(
    space: &Store,
    edit: impl FnOnce(&mut Space) -> Result<(), StoreError>,
) -> Result<Space, StoreError> {
    require_space(space)?;
    let lock_path = space.root().join(".rc-members.lock");
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|e| io_err(&lock_path, e))?;
    lock.lock().map_err(|e| io_err(&lock_path, e))?;
    let p = space.root().join(SPACE_FILE);
    let mut s = crate::store::read_json(&p)?;
    edit(&mut s)?;
    space.save_space(&s)?;
    Ok(s)
}

fn project_ref(space: &Store, path: &Path) -> Result<ProjectRef, StoreError> {
    let project_path = path.canonicalize().map_err(|e| io_err(path, e))?;
    let root = space
        .root()
        .canonicalize()
        .map_err(|e| io_err(space.root(), e))?;
    let (db, _) = Store::new(&project_path).load()?;
    let project = db.project.ok_or_else(|| invalid("所选目录不是项目"))?;
    member(&root, &project_path, &project.id)
}

pub fn register_project(space: &Store, path: &Path) -> Result<ProjectRef, StoreError> {
    let r = project_ref(space, path)?;
    register_many(space, std::slice::from_ref(&r))?;
    Ok(r)
}

/// 预检所有旧模式及目标 ID。只改本次迁移涉及的文件，把待替换原件纳入同一批备份。
pub fn upgrade_project_v1_to_v2(store: &Store) -> Result<usize, StoreError> {
    let mut batch = crate::submission::FileBatch::open(store)?;
    let (mut db, issues) = store.load_under_lock()?;
    if let Some(err) = issues.iter().find(|i| i.level == crate::Level::Error) {
        return Err(invalid(format!("迁移预检未通过：{err}")));
    }
    let project = db.project.as_ref().ok_or_else(|| invalid("所选目录不是项目"))?;
    if project.schema_version == crate::SCHEMA_VERSION && db.patterns.is_empty() { return Ok(0); }
    let before = db.clone();
    let backup = store.root().join(".rc/history").join(format!("v1-backup-{}", new_id(Kind::Project)));
    let mut modified = Vec::new();
    let patterns = std::mem::take(&mut db.patterns);
    let mut replacements = std::collections::BTreeMap::new();
    for ep in patterns.values() {
        let id = format!("phen_{}", ep.id.trim_start_matches("ep_"));
        if db.phenomena.contains_key(&id) || store.entity_path(Kind::Phenomenon, &id).exists() {
            return Err(invalid(format!("现象 {id} 已存在，未迁移旧记录 {}，请核对归属", ep.id)));
        }
        let phen = crate::Phenomenon {
            id: id.clone(), title: ep.name.clone(), statement: if ep.description.is_empty() {ep.name.clone()} else {ep.description.clone()},
            level:crate::PhenomenonLevel::Own, novelty:crate::NoveltyKind::Unknown, novelty_basis:"从 M1 错误模式迁移".into(),
            conditions:String::new(), boundary:String::new(), source_quote:None, source_block_id:None, source_ref:None, created_at:crate::now_ms(),
        };
        batch.set(store.entity_path(Kind::Phenomenon,&id),Some(serde_json::to_vec_pretty(&phen)?))?;
        db.put(phen);
        replacements.insert(ep.id.clone(),id);
        modified.push((store.entity_path(Kind::ErrorPattern,&ep.id),None));
    }
    let mut links = crate::LinkSet::default();
    for old in db.links.iter() {
        let mut link = old.clone();
        if let Some(id) = replacements.get(&link.from) { link.from = id.clone(); }
        if let Some(id) = replacements.get(&link.to) { link.to = id.clone(); }
        if !links.insert(link).map_err(|e| invalid(e.to_string()))? {
            return Err(invalid("迁移后关系重合，请核对来源"));
        }
    }
    db.links = links;
    crate::submission::check_changes(&before, &db)?;
    if db.links != before.links {
        modified.push((store.root().join(crate::store::LINKS_FILE),Some(db.links.to_jsonl().into_bytes())));
    }
    let manifest = store.root().join(PROJECT_FILE);
    let mut raw: serde_json::Value=serde_json::from_slice(&fs::read(&manifest).map_err(|e|io_err(&manifest,e))?)?;
    raw["schema_version"]=crate::SCHEMA_VERSION.into();
    modified.push((manifest,Some(serde_json::to_vec_pretty(&raw)?)));
    for (path,after) in modified {
        let original=fs::read(&path).map_err(|e|io_err(&path,e))?;
        let relative=path.strip_prefix(store.root()).map_err(|_|invalid("迁移路径不属于项目"))?;
        batch.set(backup.join(relative),Some(original))?;
        batch.set(path,after)?;
    }
    batch.commit()?;
    Ok(patterns.len())
}

/// 升级后仍挂在旧卡片上的计算图（设计.md §5）：原件保留，由研究者认领到基线版本的组件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyGraphClaim {
    pub graph_id: String,
    pub card_id: String,
    /// 原文件里还留着旧 `grad_trace`，认领时需另建 Trace。
    pub has_grad_trace: bool,
}

pub fn legacy_graph_claims(store: &Store, db: &Db) -> Vec<LegacyGraphClaim> {
    db.graphs
        .values()
        .map(|g| {
            let has_grad_trace = fs::read(store.entity_path(Kind::ComputeGraph, &g.id))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .is_some_and(|v| v.get("grad_trace").is_some_and(|t| !t.is_null()));
            LegacyGraphClaim { graph_id: g.id.clone(), card_id: g.card_id.clone(), has_grad_trace }
        })
        .collect()
}

fn has_local_source(field: &crate::Sourced) -> bool {
    field.source.is_some() || field.candidates.iter().any(has_local_source)
}

/// 将项目内「项目补充」领域卡无损提升至空间共享领域模型：保持原卡 ID 不变，
/// 原项目内指向它的跨界边原子上移到空间 `links/links.jsonl`。
pub fn promote_supplement_card(
    space: &Store,
    project_store: &Store,
    card_id: &str,
) -> Result<(), StoreError> {
    require_space(space)?;
    let (mut sdb, space_issues) = space.load()?;
    let (mut pdb, project_issues) = project_store.load()?;
    if space_issues
        .iter()
        .chain(&project_issues)
        .any(|i| i.level == crate::Level::Error)
    {
        return Err(invalid(
            "空间或项目有文件无法读取。请先恢复这些文件，再共享卡片。",
        ));
    }
    let proj_id = &pdb
        .project
        .as_ref()
        .ok_or_else(|| invalid("不是项目目录"))?
        .id;
    if !sdb
        .space
        .as_ref()
        .is_some_and(|s| s.projects.iter().any(|p| &p.id == proj_id))
    {
        return Err(invalid("请先将该项目加入当前空间。"));
    }
    let mut card = pdb
        .cards
        .get(card_id)
        .cloned()
        .ok_or_else(|| invalid("找不到所选卡片"))?;
    if card.parent_id.is_none()
        || pdb
            .model_of_kind(crate::ModelKind::Domain)
            .is_none_or(|m| m.id != card.model_id)
    {
        return Err(invalid("请选择领域画布中的普通卡片。"));
    }
    if !pdb.children(card_id).is_empty() {
        return Err(invalid("这张卡还有子卡片。请先将子卡移出，再共享到空间。"));
    }
    if pdb
        .edges
        .values()
        .any(|e| e.from.card == card_id || e.to.card == card_id)
    {
        return Err(invalid(
            "这张卡仍有画布连线。请先在「管理连线」中处理，再共享到空间。",
        ));
    }
    if card.compute_graph_id.is_some() || pdb.graphs.values().any(|g| g.card_id == card_id) {
        return Err(invalid("这张卡保存着项目计算图。请在项目中保留它。"));
    }
    if card.slice_id.is_some()
        || card.criterion_target.is_some()
        || card.fields.values().any(has_local_source)
    {
        return Err(invalid(
            "这张卡依赖项目切片、判据或材料出处。请在项目中保留它。",
        ));
    }
    if card.body.iter().any(|b| {
        pdb.phenomena
            .values()
            .any(|p| p.source_block_id.as_deref() == Some(&b.id))
            || pdb
                .criteria
                .values()
                .any(|c| c.source_block_id.as_deref() == Some(&b.id))
    }) {
        return Err(invalid(
            "这张卡的正文是项目研究记录的来源。请在项目中保留它。",
        ));
    }
    // Check every link before writing either store.
    for link in pdb.links.remove_touching(card_id) {
        let mut moved = link;
        if moved.from != card_id {
            moved.from = format!("{proj_id}/{}", moved.from);
        }
        if moved.to != card_id {
            moved.to = format!("{proj_id}/{}", moved.to);
        }
        sdb.links
            .insert_checked(moved.clone(), crate::Layer::Space)
            .map_err(|_| {
                invalid(format!(
                    "「{}」关联只适用于当前项目。请先处理这条关联，再共享卡片。",
                    moved.role.label()
                ))
            })?;
        if sdb.links.find(&moved.from, moved.role, &moved.to) != Some(&moved) {
            return Err(invalid("空间中已有一条内容不同的同类关联，请先核对。"));
        }
    }
    let model = space.ensure_space_domain(&mut sdb)?;
    card.parent_id = Some(sdb.models[&model].root_card_id.clone());
    card.model_id = model;
    card.supplement = false;
    if sdb.cards.get(card_id).is_some_and(|c| c != &card) {
        return Err(invalid(
            "空间内已有内容不同的同名编号卡片，请先核对这两张卡。",
        ));
    }
    // Save the complete destination first. A retry can reuse an identical copy.
    space.save(&card)?;
    space.pin_domain_revision(&mut sdb, &card)?;
    space.save_links(&sdb.links)?;
    // 更新 Gap 保留摘录
    for gap in pdb.gaps.values_mut() {
        if gap.domain_cards.iter().any(|id| id == card_id)
            && !gap.domain_pins.iter().any(|p| p.card_id == card_id)
        {
            gap.domain_pins.push(card.to_pin());
            project_store.save(gap)?;
        }
    }
    project_store.save_links(&pdb.links)?;
    project_store.delete(Kind::Card, card_id)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        testutil::tmpdir, validate, Block, BlockKind, Card, CardRole, ErrorPattern, Hypothesis,
        HypothesisKind, HypothesisOrigin, Level, Link, MethodEdge, MethodMap, MethodMapKind,
        MethodNode, MethodNodeKind, ModelKind, PhenomenonLevel, Pos, ProvenanceOrigin, Role,
        VerdictKind,
    };

    #[test]
    fn internal_and_external_members_survive_additions_and_retries() {
        let dir = tmpdir("members");
        let space = Store::init_space(dir.join("space"), "默认空间").unwrap().0;
        let internal = space.root().join("projects/内部");
        let external = dir.join("外部");
        create_project(&space, &internal, "内部").unwrap();
        let (ext, _) = Store::init_project(&external, "外部").unwrap();
        let internal_ref = register_project(&space, &internal).unwrap();
        assert_eq!(internal_ref.path, "projects/内部");
        let external_ref = register_project(&space, ext.root()).unwrap();
        assert!(Path::new(&external_ref.path).is_absolute());
        let moved =
            set_board_position(&space, &internal_ref.id, crate::Pos::new(72., 81.)).unwrap();
        assert_eq!(moved.projects.len(), 2);
        assert_eq!(moved.board_layout[&internal_ref.id].x, 72.);
        assert_eq!(space.load().unwrap().0.space.unwrap().projects.len(), 2);
        assert!(create_project(&space, &internal, "重名").is_err());
        assert!(fs::read_dir(&external).unwrap().next().is_some());
    }

    #[test]
    fn create_project_in_existing_research_folder_preserves_original_files() {
        let dir = tmpdir("existing-research");
        let space = Store::init_space(dir.join("s"), "默认空间").unwrap().0;
        let dest = dir.join("repo");
        fs::create_dir_all(dest.join("src")).unwrap();
        fs::write(dest.join("src/main.rs"), "fn main() {}").unwrap();
        let (_, db) = create_project(&space, &dest, "模型").unwrap();
        assert!(validate::validate(&db).is_empty());
        assert_eq!(
            fs::read_to_string(dest.join("src/main.rs")).unwrap(),
            "fn main() {}"
        );
        let conflict = dir.join("existing-entities");
        fs::create_dir_all(conflict.join("entities")).unwrap();
        fs::write(conflict.join("entities/my-data"), "existing").unwrap();
        assert!(create_project(&space, &conflict, "模型").is_err());
        assert!(!conflict.join(PROJECT_FILE).exists());
    }
    #[test]
    fn demo_reopens_with_valid_anchors_and_graphs() {
        let dir = tmpdir("demo");
        let space = Store::init_space(&dir, "默认空间").unwrap().0;
        let (project, db) = create_demo(&space).unwrap();
        let (again, reopened) = create_demo(&space).unwrap();
        assert_eq!(again.root(), project.root());
        assert_eq!(db.cards, reopened.cards);
        assert!(validate::validate(&reopened).is_empty());
        assert_eq!(reopened.edges.len(), 4);
        assert_eq!(reopened.gaps["gap_boundaries"].ideal_cards, ["card_i1"]);
        assert_eq!(space.load().unwrap().0.space.unwrap().projects.len(), 1);
    }

    #[test]
    fn imports_two_legacy_projects_preserving_source_and_edits_on_retry() {
        let dir = tmpdir("legacy-multi");
        let src = dir.join("旧工作区");
        fs::create_dir(&src).unwrap();
        let old = serde_json::json!({
            "title":"科研工作区","cards":{
                "p":{"kind":"project","title":"A"},
                "p2":{"kind":"project","title":"B"},
                "m":{"kind":"model","parentId":"p","title":"理想模型"},
                "x":{"kind":"component","parentId":"m","title":"聚合","x":12,"y":30},
                "y":{"kind":"component","parentId":"m","title":"编码"},
                "b":{"kind":"component","parentId":"p2","title":"其他"}
            },"edges":{"L":{"source":"x","target":"y"}},"experiments":{"historical":{"notes":"untouched"}}
        }).to_string();
        fs::write(src.join("workspace.json"), &old).unwrap();
        let (space, _) = Store::init_space(dir.join("默认空间"), "默认空间").unwrap();
        let first = migrate_workspace(&space, &src).unwrap();
        let p = Store::new(space.root().join(first.path));
        let (existing, _) = p.load().unwrap();
        assert!(validate::validate(&existing).is_empty());
        assert_eq!(existing.edges.len(), 1);
        let ideal = existing.model_of_kind(ModelKind::Ideal).unwrap();
        let mut card = existing
            .cards
            .values()
            .find(|c| c.title == "聚合")
            .unwrap()
            .clone();
        assert_eq!(card.model_id, ideal.id);
        assert_eq!(
            existing.cards[card.parent_id.as_ref().unwrap()].title,
            "理想模型"
        );
        card.title = "编辑后".into();
        p.save(&card).unwrap();
        migrate_workspace(&space, &src).unwrap();
        assert_eq!(p.load().unwrap().0.cards[&card.id].title, "编辑后");
        assert_eq!(space.load().unwrap().0.space.unwrap().projects.len(), 2);
        assert_eq!(fs::read_to_string(src.join("workspace.json")).unwrap(), old);
        assert_eq!(fs::read_dir(&src).unwrap().count(), 1);
        assert!(Store::init_space(&src, "覆盖").is_err());
    }

    #[test]
    fn rejects_unknown_snapshot_without_registering_empty_project() {
        let dir = tmpdir("bad-snapshot");
        let source = dir.join("old");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("workspace.json"), r#"{"unexpected":true}"#).unwrap();
        let space = Store::init_space(dir.join("space"), "默认空间").unwrap().0;
        assert!(migrate_workspace(&space, &source).is_err());
        assert!(space.load().unwrap().0.space.unwrap().projects.is_empty());
        assert!(!space.root().join("projects").exists());
    }

    fn copy_dir_recursive(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let from = entry.path();
            let to = dst.join(entry.file_name());
            if from.is_dir() {
                copy_dir_recursive(&from, &to);
            } else {
                fs::copy(&from, &to).unwrap();
            }
        }
    }

    #[test]
    fn method_map_works_without_baselines_and_flags_unspecified_loop_exit() {
        let dir = tmpdir("m2a-mm-zero-bl");
        let (store, mut db) = Store::init_project(&dir, "无基线起草").unwrap();
        assert!(db.baselines.is_empty());
        let mm = MethodMap {
            id: "mm_draft".into(),
            title: "检索回路草案".into(),
            kind: MethodMapKind::Flowchart,
            baseline_id: None,
            version_id: None,
            paper_ids: vec![],
            solution_ids: vec![],
            nodes: vec![
                MethodNode {
                    id: "mn_1".into(),
                    parent_id: None,
                    title: "初检".into(),
                    kind: MethodNodeKind::Step,
                    summary: String::new(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: None,
                    exit_condition: None,
                    pos: Pos::new(20., 40.),
                },
                MethodNode {
                    id: "mn_2".into(),
                    parent_id: None,
                    title: "置信度够吗？".into(),
                    kind: MethodNodeKind::Decision,
                    summary: String::new(),
                    origin: ProvenanceOrigin::Unspecified,
                    source_ref: None,
                    code_ref: None,
                    exit_condition: None,
                    pos: Pos::new(220., 40.),
                },
            ],
            edges: vec![
                MethodEdge {
                    id: "me_1".into(),
                    from: "mn_1".into(),
                    to: "mn_2".into(),
                    label: None,
                    condition: None,
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_loop".into(),
                    from: "mn_2".into(),
                    to: "mn_1".into(),
                    label: Some("不足则重检".into()),
                    condition: Some("score < tau".into()),
                    is_loop: true,
                    exit_condition: None,
                    origin: ProvenanceOrigin::Unspecified,
                },
            ],
            mappings: vec![],
            created_at: 1,
            updated_at: 1,
        };
        store.save(&mm).unwrap();
        db.put(mm);
        let (reopened, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert!(validate::validate(&reopened).is_empty());
        assert_eq!(reopened.method_maps["mm_draft"].unspecified_loop_exits().len(), 1);
    }

    #[test]
    fn editing_lineage_meta_never_mutates_readonly_snapshot_bytes() {
        let dir = tmpdir("m2a-immutable-snap");
        let (space, _) = Store::init_space(&dir, "测试空间").unwrap();
        let (store, mut db) = create_demo(&space).unwrap();
        let snap_path = store.root().join("entities/snapshots/snap_a0.json");
        let before_bytes = fs::read(&snap_path).unwrap();
        let before_hash = db.snapshots["snap_a0"].hash.clone();

        // 拖拽布局并修改备注，只写 LineageMeta，不触碰 StructureSnapshot
        let mut lm = db.lineages["lin_a_ret"].clone();
        lm.pos = Pos::new(310., 188.);
        lm.note = "拖动画布并修改备注后的注记".into();
        store.save(&lm).unwrap();
        db.put(lm);

        let after_bytes = fs::read(&snap_path).unwrap();
        assert_eq!(before_bytes, after_bytes, "历史快照文件字节不得改变");
        let (reopened, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(reopened.snapshots["snap_a0"].hash, before_hash);
        assert_eq!(reopened.lineages["lin_a_ret"].pos, Pos::new(310., 188.));
        assert_eq!(reopened.lineages["lin_a_ret"].note, "拖动画布并修改备注后的注记");
    }

    #[test]
    fn standalone_project_outside_space_reads_pinned_domain_excerpts_cleanly() {
        let dir = tmpdir("m2b-standalone");
        let (space, _) = Store::init_space(dir.join("space"), "原空间").unwrap();
        let (proj_store, _) = create_demo(&space).unwrap();

        // 将项目文件夹完整拷出空间，脱离 space.json 独立打开
        let standalone_dir = dir.join("standalone-project");
        copy_dir_recursive(proj_store.root(), &standalone_dir);
        let standalone = Store::new(&standalone_dir);
        let (db, issues) = standalone.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        let errs: Vec<_> = validate::validate(&db)
            .into_iter()
            .filter(|i| i.level == Level::Error)
            .collect();
        assert!(errs.is_empty(), "脱离空间独立校验应无 Error: {errs:?}");

        // 从结论反查判定，仍能读到当时引用的空间领域卡摘录
        let clm = &db.claims["clm_1"];
        assert!(!clm.verdict_ids.is_empty());
        let vd = &db.verdicts["vd_h1"];
        assert!(!vd.domain_pins.is_empty(), "判定应保留内嵌领域卡摘录");
        assert!(vd.domain_pins[0].excerpt.contains("块") || !vd.domain_pins[0].title.is_empty());
    }

    #[test]
    fn upgrade_v1_to_v2_is_idempotent_and_migrates_error_pattern() {
        let dir = tmpdir("m2b-upgrade");
        let (store, mut db) = Store::init_project(&dir, "旧版M1项目").unwrap();
        let mut proj = db.project.clone().unwrap();
        proj.schema_version = 1;
        store.save_project(&proj).unwrap();

        let ep = ErrorPattern {
            id: "ep_old_1".into(),
            name: "跨段丢失".into(),
            description: "旧版错误模式".into(),
        };
        store.save(&ep).unwrap();
        let ep_path=store.entity_path(Kind::ErrorPattern,&ep.id);
        let original=fs::read(&ep_path).unwrap();
        db.put(ep);

        let first = upgrade_project_v1_to_v2(&store).unwrap();
        assert!(first >= 1, "首次升级应迁移至少 1 条记录");
        let (upgraded, issues) = store.load().unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(upgraded.project.as_ref().unwrap().schema_version, crate::SCHEMA_VERSION);
        assert!(upgraded.phenomena.values().any(|p| p.title == "跨段丢失" && p.level == PhenomenonLevel::Own));
        let backup=fs::read_dir(store.root().join(".rc/history")).unwrap().map(|e|e.unwrap().path()).find(|p|p.is_dir()&&p.file_name().unwrap().to_string_lossy().starts_with("v1-backup-")).unwrap();
        assert_eq!(fs::read(backup.join(ep_path.strip_prefix(store.root()).unwrap())).unwrap(),original);

        // 重复执行必须幂等，不重复生成现象
        let phen_count = upgraded.phenomena.len();
        let second = upgrade_project_v1_to_v2(&store).unwrap();
        assert_eq!(second, 0, "二次升级应幂等返回 0");
        let (again, _) = store.load().unwrap();
        assert_eq!(again.phenomena.len(), phen_count);
    }

    #[test]
    fn upgrade_keeps_legacy_card_graphs_byte_for_byte_and_reports_them() {
        let dir = tmpdir("m2b-upgrade-graph");
        let (store, db) = Store::init_project(&dir, "旧图项目").unwrap();
        let mut proj = db.project.clone().unwrap();
        proj.schema_version = 1;
        store.save_project(&proj).unwrap();
        let card_id = db.cards.keys().next().unwrap().clone();
        let path = store.entity_path(Kind::ComputeGraph, "cg_old");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let raw = serde_json::to_vec_pretty(&serde_json::json!({
            "id": "cg_old", "card_id": card_id, "nodes": [], "edges": [], "grad_trace": {"loss": 0.5}
        }))
        .unwrap();
        fs::write(&path, &raw).unwrap();

        upgrade_project_v1_to_v2(&store).unwrap();
        assert_eq!(fs::read(&path).unwrap(), raw);
        let (upgraded, _) = store.load().unwrap();
        assert_eq!(
            legacy_graph_claims(&store, &upgraded),
            vec![LegacyGraphClaim { graph_id: "cg_old".into(), card_id, has_grad_trace: true }]
        );
        assert!(validate::validate(&upgraded)
            .iter()
            .any(|i| i.at == "cg_old" && i.message.starts_with("需认领")));
    }

    #[test]
    fn upgrading_a_pattern_id_collision_preserves_both_original_records() {
        let dir=tmpdir("m3-upgrade-collision");
        let space=Store::init_space(&dir,"空间").unwrap().0;
        let (store,db)=create_demo(&space).unwrap();
        let existing=db.phenomena.values().next().unwrap();
        let id=format!("ep_{}",existing.id.strip_prefix("phen_").unwrap());
        let old=ErrorPattern{id:id.clone(),name:"旧材料独立现象".into(),description:"原始证据".into()};
        store.save(&old).unwrap();
        let manifest=store.root().join(PROJECT_FILE);
        let paths=[manifest,store.entity_path(Kind::ErrorPattern,&id),store.entity_path(Kind::Phenomenon,&existing.id)];
        let before=paths.each_ref().map(|p|fs::read(p).unwrap());
        assert!(upgrade_project_v1_to_v2(&store).is_err());
        let after=paths.each_ref().map(|p|fs::read(p).unwrap());
        assert_eq!(before,after);
    }

    #[test]
    fn promote_supplement_card_preserves_id_and_moves_cross_links() {
        let dir = tmpdir("m2b-promote");
        let (space, _) = Store::init_space(dir.join("space"), "空间").unwrap();
        let (proj_store, mut proj_db) = create_project(&space, &dir.join("space/projects/p1"), "P1").unwrap();
        let dm = proj_db.model_of_kind(ModelKind::Domain).unwrap().clone();
        let card = Card {
            id: "card_supp_keep".into(),
            model_id: dm.id.clone(),
            parent_id: Some(dm.root_card_id.clone()),
            title: "项目补充假设".into(),
            component_type: None,
            ports: vec![],
            fields: Default::default(),
            body: vec![Block {
                id: "blk_s1".into(),
                kind: BlockKind::Paragraph,
                text: "仅局部注意窗口成立".into(),
            }],
            compute_graph_id: None,
            pos: Pos::new(0., 0.),
            role: Some(CardRole::Assumption),
            rev: 1,
            origin: None,
            supplement: true,
            criterion_target: None,
            slice_id: None,
        };
        proj_store.save(&card).unwrap();
        proj_db.put(card);
        let h = Hypothesis {
            id: "h_p1".into(),
            seq: 1,
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Own,
            statement: "挑战补充假设".into(),
            predictions: vec![],
            created_at: 1,
        };
        proj_store.save(&h).unwrap();
        proj_db.put(h);
        proj_db.links.insert(Link::new("h_p1", Role::Challenges, "card_supp_keep")).unwrap();
        proj_store.save_links(&proj_db.links).unwrap();

        let mut child = proj_db.cards["card_supp_keep"].clone();
        child.id = "card_child_to_keep".into();
        child.parent_id = Some("card_supp_keep".into());
        proj_store.save(&child).unwrap();
        let refused = promote_supplement_card(&space, &proj_store, "card_supp_keep").unwrap_err();
        assert!(refused.to_string().contains("子卡片"));
        let (still_local, _) = proj_store.load().unwrap();
        assert_eq!(still_local.cards[&child.id], child);
        assert!(still_local.cards.contains_key("card_supp_keep"));
        assert_eq!(still_local.links, proj_db.links);
        assert!(!space.load().unwrap().0.cards.contains_key("card_supp_keep"));
        proj_store.delete(Kind::Card, &child.id).unwrap();

        promote_supplement_card(&space, &proj_store, "card_supp_keep").unwrap();

        let (sdb, s_issues) = space.load().unwrap();
        let (pdb, p_issues) = proj_store.load().unwrap();
        assert!(s_issues.is_empty() && p_issues.is_empty());
        assert!(sdb.cards.contains_key("card_supp_keep"), "升格后必须保留原 card_id");
        assert!(!pdb.cards.contains_key("card_supp_keep"), "项目内补充卡应移至空间");
        assert!(
            sdb.links.iter().any(|l| l.role == Role::Challenges && l.to == "card_supp_keep"),
            "跨层 Challenges 边应迁至空间 links.jsonl"
        );
    }

    #[test]
    fn python_rc_run_imports_into_project_with_eval_id() {
        let dir = tmpdir("m2b-import-rc");
        let (space, _) = Store::init_space(dir.join("space"), "空间").unwrap();
        let (store, mut db) = create_demo(&space).unwrap();
        let runs_dir = dir.join("external_runs/run_ext_001");
        fs::create_dir_all(&runs_dir).unwrap();
        let rc_json = serde_json::json!({
            "run_id": "run_ext_001",
            "version_id": "mv_a2",
            "seed": 77,
            "params": {"window": 512},
            "metrics": {"cross_f1": 0.79, "latency_ms": 195.0},
            "evals": [{
                "eval_id": "eval_ext_001",
                "dataset_id": "ds_longqa",
                "dataset_version": "1.0",
                "slice_id": "sl_cross_boundary",
                "slice_version": 1,
                "metric": "cross_f1",
                "protocol": "exact_f1",
                "value": 0.79,
                "sample_count": 120,
                "eval_script_version": "v1",
                "created_at": 1700000000000i64
            }],
            "finished": true,
            "started_at": 1700000000000i64,
            "provenance": {"author": "human", "source": "python/rc"}
        });
        fs::write(
            runs_dir.join("rc_run.json"),
            serde_json::to_string_pretty(&rc_json).unwrap(),
        )
        .unwrap();

        let mut proj = db.project.clone().unwrap();
        proj.run_roots.push(dir.join("external_runs").to_string_lossy().into_owned());
        store.save_project(&proj).unwrap();
        db.project = Some(proj);

        let imported = store.import_rc_runs(&mut db).unwrap();
        assert_eq!(imported, vec!["run_ext_001"]);
        assert!(db.find_eval("eval_ext_001").is_some());
        // 二次导入幂等
        let again = store.import_rc_runs(&mut db).unwrap();
        assert!(again.is_empty());
    }

    #[test]
    fn demo_end_to_end_m2c_metro_matrix_diagnostics_and_reverse_trace() {
        let dir = tmpdir("m2c-e2e");
        let (space, _) = Store::init_space(&dir, "演示空间").unwrap();
        let (proj_store, _) = create_demo(&space).unwrap();

        // 模拟关闭后重新打开空间与项目
        let (space_db, s_issues) = space.load().unwrap();
        let (db, p_issues) = proj_store.load().unwrap();
        assert!(s_issues.is_empty() && p_issues.is_empty());
        assert!(validate::validate(&space_db).is_empty());
        assert!(validate::validate(&db).is_empty());

        // M2a: 方法与流程存在未说明退出条件回路，且有映射到基线组件
        let mm = &db.method_maps["mm_retrieval_flow"];
        assert_eq!(mm.unspecified_loop_exits().len(), 1);
        assert!(!mm.mappings.is_empty());

        // M2b: H1 只在 DenseRAG 上有判定，HybridBM25 仅在计划中（尚未运行验证）
        let cov = crate::derive::hypothesis_baseline_coverage(&db, "h_cause_boundary");
        let dense = cov.iter().find(|c| c.baseline_id == "bl_dense").unwrap();
        let hybrid = cov.iter().find(|c| c.baseline_id == "bl_hybrid").unwrap();
        assert_eq!(
            dense.status,
            crate::derive::BaselineCoverageStatus::Judged(VerdictKind::Supports)
        );
        assert_eq!(
            hybrid.status,
            crate::derive::BaselineCoverageStatus::Planned
        );
        assert!(hybrid.status.label(&hybrid.baseline_name).contains("未运行"));

        // M2c: 七站地铁图、五项诊断、覆盖矩阵全部从落盘数据真实推导
        let board = crate::derive::metro_board(&db, Some(&space_db));
        assert!(!board.capabilities_gaps.is_empty());
        assert!(!board.phenomena.is_empty());
        assert!(!board.causes.is_empty());
        assert!(!board.scientific_questions.is_empty());
        assert!(!board.solutions.is_empty());
        assert!(!board.verifications.is_empty());
        assert!(!board.claims.is_empty());
        assert!(
            board.capabilities_gaps.iter().any(|s| s.warnings.iter().any(|w| w.contains("约束越界"))),
            "能力站应标出延迟约束越界警示"
        );
        assert!(
            board.scientific_questions.iter().any(|s| s.warnings.iter().any(|w| w.contains("未排除竞争解释"))),
            "科学问题站应标出同现象下未排除的竞争解释 H3"
        );

        let diag = crate::derive::capability_diagnostics(&db, Some(&space_db), "card_i1").unwrap();
        assert!(diag.constraint_checks.iter().any(|c| c.violated));
        // 消融变体 mv_a2_abl 不得混入完整实现主指标
        assert!(diag.gap_matches.iter().all(|m| m.version_id != "mv_a2_abl"));

        let matrix = crate::derive::capability_route_matrix(&db, Some(&space_db));
        assert!(!matrix.capabilities.is_empty() && !matrix.routes.is_empty());
        assert!(matrix.cells.values().any(|c| !c.constraint_warnings.is_empty()));

        // 结论反查至 Verdict → eval_id → Run → Version → Baseline + DomainCardPin
        let clm = &db.claims["clm_1"];
        let runs = crate::derive::claim_evidence_runs(&db, clm);
        assert!(!runs.is_empty());
        for vid in &clm.verdict_ids {
            let v = &db.verdicts[vid];
            assert!(!v.evidence.is_empty());
            for ev in &v.evidence {
                let (run, eval_rec) = db.find_eval(ev).expect("判定应精确回查到 eval_id");
                let ver = &db.versions[&run.version_id];
                assert!(ver.baseline_id.is_some());
                assert!(eval_rec.value > 0.0);
            }
        }
    }
}
