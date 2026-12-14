//! Event-driven project store watcher using `notify` (Windows ReadDirectoryChangesW / macOS FSEvents)
//! plus ground-truth entity diffing for safe, conflict-aware external refreshes.
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use rc_core::Db;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChangeKind {
    Created,
    Updated,
    Removed,
}

impl ChangeKind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Created => "新增",
            Self::Updated => "修改",
            Self::Removed => "删除",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExternalChange {
    pub id: String,
    pub kind_label: &'static str,
    pub title: String,
    pub change: ChangeKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ExternalDiff {
    pub items: Vec<ExternalChange>,
    pub studio_changed: bool,
    pub links_changed: bool,
}

impl ExternalDiff {
    pub(super) fn has_changes(&self) -> bool {
        !self.items.is_empty() || self.studio_changed || self.links_changed
    }

    pub(super) fn count(&self) -> usize {
        if !self.items.is_empty() {
            self.items.len()
        } else {
            usize::from(self.studio_changed) + usize::from(self.links_changed)
        }
    }

    pub(super) fn merge(&mut self, next: Self) {
        self.studio_changed |= next.studio_changed;
        self.links_changed |= next.links_changed;
        for incoming in next.items {
            if let Some(existing) = self.items.iter_mut().find(|c| c.id == incoming.id) {
                existing.title = incoming.title;
                existing.kind_label = incoming.kind_label;
                existing.change = incoming.change;
            } else {
                self.items.push(incoming);
            }
        }
        self.items.sort_by_key(|c| match c.change {
            ChangeKind::Created => 0u8,
            ChangeKind::Updated => 1u8,
            ChangeKind::Removed => 2u8,
        });
    }
}

/// Returns `true` only for committed project-store paths (`project.json`, `entities/`, `links/`,
/// `submissions/`). Strictly ignores `runs/`, `.rc/`, hidden dotfiles, and `.tmp` / `.lock` files.
pub(super) fn is_relevant_project_path(root: &Path, path: &Path) -> bool {
    let rel = match path.strip_prefix(root) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let mut comps = rel.components();
    let Some(Component::Normal(first)) = comps.next() else {
        return false;
    };
    let first_str = first.to_string_lossy();
    if first_str.starts_with('.') || first_str == "runs" {
        return false;
    }
    let allowed_root = matches!(
        first_str.as_ref(),
        "project.json" | "entities" | "links" | "submissions"
    );
    if !allowed_root {
        return false;
    }
    for fname in comps.filter_map(|p| p.as_os_str().to_str()) {
        if fname.starts_with('.')
            || fname.ends_with(".tmp")
            || fname.ends_with(".lock")
            || fname.ends_with(".part")
            || fname.ends_with('~')
        {
            return false;
        }
    }
    true
}

fn diff_table<T: PartialEq>(
    before: &BTreeMap<String, T>,
    after: &BTreeMap<String, T>,
    kind_label: &'static str,
    title_of: impl Fn(&str, &T) -> String,
    out: &mut Vec<ExternalChange>,
) {
    for (id, value) in after {
        let change = match before.get(id) {
            None => Some(ChangeKind::Created),
            Some(prev) => (prev != value).then_some(ChangeKind::Updated),
        };
        if let Some(change) = change {
            let title = title_of(id, value);
            out.push(ExternalChange {
                id: id.clone(),
                kind_label,
                title: if title.trim().is_empty() {
                    id.clone()
                } else {
                    title
                },
                change,
            });
        }
    }
    for (id, prev) in before {
        if !after.contains_key(id) {
            let title = title_of(id, prev);
            out.push(ExternalChange {
                id: id.clone(),
                kind_label,
                title: if title.trim().is_empty() {
                    id.clone()
                } else {
                    title
                },
                change: ChangeKind::Removed,
            });
        }
    }
}

/// Computes ground-truth differences between in-memory `before` and reloaded `after`.
/// Returns an empty diff when in-memory state already matches disk (e.g. after a local save).
pub(super) fn diff_external_changes(before: &Db, after: &Db) -> ExternalDiff {
    let mut items = Vec::new();
    diff_table(
        &before.experiments,
        &after.experiments,
        "实验",
        |_, e| e.title.clone(),
        &mut items,
    );
    diff_table(
        &before.versions,
        &after.versions,
        "版本",
        |id, v| v.label.clone().unwrap_or_else(|| id.to_owned()),
        &mut items,
    );
    diff_table(
        &before.baselines,
        &after.baselines,
        "模型",
        |_, b| b.name.clone(),
        &mut items,
    );
    diff_table(
        &before.questions,
        &after.questions,
        "问题",
        |_, q| q.title.clone(),
        &mut items,
    );
    diff_table(
        &before.hypotheses,
        &after.hypotheses,
        "假设",
        |_, h| h.statement.clone(),
        &mut items,
    );
    diff_table(
        &before.phenomena,
        &after.phenomena,
        "现象",
        |_, p| p.title.clone(),
        &mut items,
    );
    diff_table(
        &before.observations,
        &after.observations,
        "观察",
        |_, o| o.summary().to_owned(),
        &mut items,
    );
    diff_table(
        &before.anomalies,
        &after.anomalies,
        "异常",
        |id, a| {
            if a.sample_key.is_empty() {
                id.to_owned()
            } else {
                a.sample_key.clone()
            }
        },
        &mut items,
    );
    diff_table(
        &before.claims,
        &after.claims,
        "结论",
        |_, c| c.statement.clone(),
        &mut items,
    );
    diff_table(
        &before.cards,
        &after.cards,
        "卡片",
        |_, c| c.title.clone(),
        &mut items,
    );
    diff_table(
        &before.runs,
        &after.runs,
        "运行",
        |id, r| {
            if r.version_id.is_empty() {
                id.to_owned()
            } else {
                format!("{} ({id})", r.version_id)
            }
        },
        &mut items,
    );
    diff_table(
        &before.comparisons,
        &after.comparisons,
        "比较",
        |_, c| c.title.clone(),
        &mut items,
    );
    diff_table(
        &before.verdicts,
        &after.verdicts,
        "判定",
        |id, _| id.to_owned(),
        &mut items,
    );
    diff_table(
        &before.method_maps,
        &after.method_maps,
        "方法图",
        |_, m| m.title.clone(),
        &mut items,
    );
    diff_table(
        &before.decisions,
        &after.decisions,
        "决策",
        |_, d| d.chose.clone(),
        &mut items,
    );
    diff_table(
        &before.materials,
        &after.materials,
        "材料",
        |_, m| m.path.clone(),
        &mut items,
    );

    macro_rules! remaining {
        ($($field:ident => $label:literal),*) => {
            $(diff_table(&before.$field, &after.$field, $label, |id, _| id.to_owned(), &mut items);)*
        };
    }
    remaining!(models => "模型", edges => "连线", graphs => "计算图", gaps => "差距",
        patterns => "错误模式", inbox => "收件箱", snapshots => "结构快照", lineages => "组件",
        traces => "轨迹", papers => "论文", domain_revs => "领域版本", solutions => "方案",
        criteria => "判据", datasets => "数据集", slices => "切片", predictions => "预测",
        revisions => "修订", run_contexts => "运行环境");

    let mut studio_changed = false;
    if let (Some(bp), Some(ap)) = (&before.project, &after.project) {
        let bs = &bp.studio;
        let as_ = &ap.studio;
        studio_changed = bp != ap
            || before.gap_doc != after.gap_doc
            || before.contribution_doc != after.contribution_doc;
        for (id, name) in &as_.names {
            if items.iter().any(|c| c.id == *id) {
                continue;
            }
            let change = if !bs.names.contains_key(id) {
                Some(ChangeKind::Created)
            } else if bs.names.get(id) != Some(name)
                || bs.documents.get(id) != as_.documents.get(id)
                || bs.external_instances.get(id) != as_.external_instances.get(id)
                || bs.functions.get(id) != as_.functions.get(id)
                || bs.computations.get(id) != as_.computations.get(id)
            {
                Some(ChangeKind::Updated)
            } else {
                None
            };
            if let Some(change) = change {
                items.push(ExternalChange {
                    id: id.clone(),
                    kind_label: if as_.functions.contains_key(id) {
                        "功能卡"
                    } else {
                        "笔记"
                    },
                    title: name.clone(),
                    change,
                });
            }
        }
        for (id, name) in &bs.names {
            if !as_.names.contains_key(id) && !items.iter().any(|c| c.id == *id) {
                items.push(ExternalChange {
                    id: id.clone(),
                    kind_label: if bs.functions.contains_key(id) {
                        "功能卡"
                    } else {
                        "笔记"
                    },
                    title: name.clone(),
                    change: ChangeKind::Removed,
                });
            }
        }
        for (id, doc) in &as_.documents {
            if items.iter().any(|c| c.id == *id) {
                continue;
            }
            if bs.documents.get(id) != Some(doc) {
                let title = after
                    .experiments
                    .get(id)
                    .map(|e| e.title.clone())
                    .or_else(|| after.versions.get(id).and_then(|v| v.label.clone()))
                    .or_else(|| after.cards.get(id).map(|c| c.title.clone()))
                    .unwrap_or_else(|| id.clone());
                items.push(ExternalChange {
                    id: id.clone(),
                    kind_label: "文档",
                    title,
                    change: ChangeKind::Updated,
                });
            }
        }
    }

    let links_changed = before.links != after.links;

    // Order: Created first, then Updated, then Removed.
    items.sort_by_key(|c| match c.change {
        ChangeKind::Created => 0u8,
        ChangeKind::Updated => 1u8,
        ChangeKind::Removed => 2u8,
    });

    ExternalDiff {
        items,
        studio_changed,
        links_changed,
    }
}

// Only listen to committed record directories. A new project may not have
// created submissions/ yet. The first change at the root must arm it too.
const SUBDIRS: [&str; 3] = ["entities", "links", "submissions"];
const DEBOUNCE: Duration = Duration::from_millis(320);

pub(super) struct ProjectWatcher {
    root: PathBuf,
    watcher: RecommendedWatcher,
    watching: [bool; 3],
    pending: Arc<Mutex<Option<Instant>>>,
    ctx: egui::Context,
}

impl ProjectWatcher {
    pub(super) fn start(root: PathBuf, ctx: egui::Context) -> Option<Self> {
        let filter = root.clone();
        let pending = Arc::new(Mutex::new(None));
        let notify_at = Arc::clone(&pending);
        let repaint = ctx.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(ev) = res {
                if ev.kind.is_access()
                    || (!ev.need_rescan()
                        && !ev
                            .paths
                            .iter()
                            .any(|p| is_relevant_project_path(&filter, p)))
                {
                    return;
                }
            }
            // One deadline per burst, no worker thread or idle polling.
            if let Ok(mut deadline) = notify_at.lock() {
                let first = deadline.is_none();
                *deadline = Some(Instant::now() + DEBOUNCE);
                drop(deadline);
                if first {
                    repaint.request_repaint_after(DEBOUNCE);
                }
            }
        })
        .ok()?;
        watcher.watch(&root, RecursiveMode::NonRecursive).ok()?;
        let mut this = Self {
            root,
            watcher,
            watching: [false; 3],
            pending,
            ctx,
        };
        this.watch_subdirs();
        Some(this)
    }

    fn watch_subdirs(&mut self) {
        for (name, watched) in SUBDIRS.iter().zip(&mut self.watching) {
            let path = self.root.join(name);
            match (*watched, path.is_dir()) {
                (false, true) => {
                    *watched = self.watcher.watch(&path, RecursiveMode::Recursive).is_ok()
                }
                (true, false) => {
                    let _ = self.watcher.unwatch(&path);
                    *watched = false;
                }
                _ => {}
            }
        }
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn take_changed(&mut self) -> bool {
        let Ok(mut pending) = self.pending.lock() else {
            return false;
        };
        let Some(deadline) = *pending else {
            return false;
        };
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            drop(pending);
            self.ctx.request_repaint_after(wait);
            return false;
        }
        *pending = None;
        drop(pending);
        self.watch_subdirs();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Store};

    #[test]
    fn path_filter_excludes_runs_rc_locks_and_tmp_files() {
        let root = Path::new("/proj");
        assert!(is_relevant_project_path(root, &root.join("project.json")));
        assert!(is_relevant_project_path(
            root,
            &root.join("entities/experiments/exp_1.json")
        ));
        assert!(is_relevant_project_path(
            root,
            &root.join("links/links.jsonl")
        ));
        assert!(is_relevant_project_path(
            root,
            &root.join("submissions/sub_1.json")
        ));
        // Excluded paths
        assert!(!is_relevant_project_path(
            root,
            &root.join("runs/run_001/curves.jsonl")
        ));
        assert!(!is_relevant_project_path(
            root,
            &root.join(".rc/project-write.lock")
        ));
        assert!(!is_relevant_project_path(
            root,
            &root.join("entities/experiments/exp_1.json.tmp")
        ));
        assert!(!is_relevant_project_path(
            root,
            &root.join("submissions/.hidden.json")
        ));
    }

    #[test]
    fn late_submission_directory_can_be_armed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut w = ProjectWatcher::start(root.to_owned(), egui::Context::default()).unwrap();
        assert!(!w.watching[2]);
        std::fs::create_dir(root.join("submissions")).unwrap();
        w.watch_subdirs();
        assert!(w.watching[2]);
        assert!(!is_relevant_project_path(
            root,
            &root.join("entities/.tmp/a.json")
        ));
    }

    #[test]
    fn semantic_diff_detects_add_update_delete_and_ignores_identical_state() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "diff").unwrap();
        let (_, before) = workspace::create_demo(&space).unwrap();
        assert!(!diff_external_changes(&before, &before).has_changes());

        let mut after = before.clone();
        // Add 1
        let mut added = before.experiments["exp_verify"].clone();
        added.id = "exp_new".into();
        added.seq = 99;
        added.title = "外部新增实验".into();
        after.put(added);
        // Modify 1
        after.experiments.get_mut("exp_verify").unwrap().title = "外部修改标题".into();
        // Delete 1
        after.experiments.remove("exp_distinguish");

        let diff = diff_external_changes(&before, &after);
        assert!(diff.has_changes());
        assert_eq!(diff.items.len(), 3);
        assert!(diff
            .items
            .iter()
            .any(|c| c.id == "exp_new" && c.change == ChangeKind::Created));
        assert!(diff
            .items
            .iter()
            .any(|c| c.id == "exp_verify" && c.change == ChangeKind::Updated));
        assert!(diff
            .items
            .iter()
            .any(|c| c.id == "exp_distinguish" && c.change == ChangeKind::Removed));
    }
}
