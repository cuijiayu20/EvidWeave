//! Edit version ancestry, planned experiments and the preferred design in one undo step.
use super::{
    experiment_scope::experiment_name,
    tree_names::{map_title, version_short, version_title},
};
use crate::history::{Change, Command};
use egui::{ComboBox, Ui};
use rc_core::{Db, Id, Link, ModelVersion, Role};
use std::collections::BTreeSet;

#[derive(Default, Clone, PartialEq)]
struct Relations {
    parent: Option<Id>,
    diagram: Option<Id>,
    planned: BTreeSet<Id>,
}

impl Relations {
    fn read(db: &Db, version: &ModelVersion) -> Self {
        Self {
            parent: version.parent_id.clone(),
            diagram: version.method_map_id.clone(),
            planned: db.links.sources(&version.id, Role::Plans).cloned().collect(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Editor {
    id: Id,
    original: Relations,
    draft: Relations,
    error: Option<String>,
}

fn parent_lock(db: &Db, v: &ModelVersion) -> Option<&'static str> {
    let Some(model) = v.baseline_id.as_ref().and_then(|b| db.baselines.get(b)) else {
        return Some("此版本缺少所属模型，暂时无法调整来源。");
    };
    if model.root_version_id.as_ref() == Some(&v.id) || (model.root_version_id.is_none() && v.parent_id.is_none()) {
        return Some("这是模型本身。");
    }
    if db.runs.values().any(|r| r.version_id == v.id) {
        return Some("已有运行引用此版本，保留当时的派生关系。要尝试其他起点，请从对应版本新建改进版。");
    }
    None
}

fn valid_parent(db: &Db, child: &ModelVersion, parent: &str) -> bool {
    let Some(owner) = child.baseline_id.as_ref().and_then(|id| db.baselines.get(id)) else {
        return false;
    };
    let mut next = parent;
    let mut seen = BTreeSet::new();
    while let Some(v) = db.versions.get(next) {
        if v.id == child.id || v.baseline_id != child.baseline_id || !seen.insert(&v.id) {
            return false;
        }
        match v.parent_id.as_deref() {
            Some(id) => next = id,
            None => return owner.root_version_id.as_ref().is_none_or(|root| root == &v.id),
        }
    }
    false
}

fn has_run(db: &Db, experiment: &str, version: &str) -> bool {
    db.links.runs_of(experiment).any(|(r, _)| db.runs.get(r).is_some_and(|r| r.version_id == version))
}

impl Editor {
    fn start(db: &Db, v: &ModelVersion) -> Self {
        let original = Relations::read(db, v);
        Self { id: v.id.clone(), draft: original.clone(), original, error: None }
    }

    fn command(&self, db: &Db) -> Result<Command, &'static str> {
        let v = db.versions.get(&self.id).ok_or("版本已移除，请重新选择。")?;
        if Relations::read(db, v) != self.original {
            return Err("编辑期间关系已改变，请重新打开后核对。");
        }
        let mut changes = vec![];
        let mut updated = v.clone();
        if self.draft.parent != self.original.parent {
            if let Some(reason) = parent_lock(db, v) {
                return Err(reason);
            }
            if !self.draft.parent.as_deref().is_some_and(|id| valid_parent(db, v, id)) {
                return Err("请从同一模型选择有效的上一版，不能指向自己或自己的后续版本。");
            }
            updated.parent_id = self.draft.parent.clone();
        }
        if self.draft.diagram != self.original.diagram {
            if self.draft.diagram.as_ref().is_some_and(|id| !db.method_maps.contains_key(id)) {
                return Err("所选方法流程已移除，请重新选择。");
            }
            updated.method_map_id = self.draft.diagram.clone();
            if let Some(old) = self.original.diagram.as_ref().and_then(|id| db.method_maps.get(id)) {
                let mut preview = db.clone();
                preview.put(updated.clone());
                if !rc_core::map_rules::has_parent(&preview, old) {
                    return Err("这是原图唯一的归属。请先让另一版本关联原图，再更换默认图。");
                }
            }
        }
        if updated != *v {
            changes.push(Change::put(db, updated));
        }
        if self.draft.planned != self.original.planned {
            let mut after = db.links.clone();
            for id in self.original.planned.difference(&self.draft.planned) {
                after.remove(id, Role::Plans, &v.id);
            }
            for id in self.draft.planned.difference(&self.original.planned) {
                if !db.experiments.contains_key(id) || has_run(db, id, &v.id) {
                    return Err("实验已移除或已有这版的运行，请重新打开后核对。");
                }
                after.insert_checked(Link::new(id.clone(), Role::Plans, v.id.clone()), db.layer())
                    .map_err(|_| "无法保存该实验的计划，请核对所属项目。")?;
            }
            changes.push(Change::Links { before: db.links.clone(), after });
        }
        if changes.is_empty() {
            return Err("请先调整关系。");
        }
        Ok(Command::new(db, "修改版本关系", changes))
    }
}

pub(crate) fn edit(
    ui: &mut Ui,
    db: &Db,
    version_id: &str,
    selection: &mut Editor,
) {
    let Some(version) = db.versions.get(version_id) else {
        ui.weak("这个版本已移除。");
        return;
    };
    if selection.id != version.id {
        *selection = Editor::start(db, version);
    }
    let d = &mut selection.draft;
    ui.strong(version_title(db, version_id));
    ui.separator();
    let width = ui.available_width().min(440.);
    if !super::tree_names::is_model_root(db, version_id) {
    ui.strong("改进来源");
    let current = d.parent.as_deref().map(|id| version_short(db, id));
    if let Some(reason) = parent_lock(db, version) {
        if let Some(name) = current { ui.label(name); }
        ui.weak(reason);
    } else {
        ComboBox::from_id_salt(("parent", version_id)).width(width).truncate()
            .selected_text(current.unwrap_or_else(|| "选择上一版".into()))
            .show_ui(ui, |ui| {
                for v in db.versions.values().filter(|v| valid_parent(db, version, &v.id)) {
                    ui.selectable_value(&mut d.parent, Some(v.id.clone()), version_short(db, &v.id));
                }
            });
        if d.parent != selection.original.parent {
            ui.weak("本版和后续分支将一起移动。只调整派生关系，保留原来的结构、参数和运行。");
        }
    }
    ui.separator();
    }
    ui.strong("默认打开的方法流程");
    let title = d.diagram.as_ref().and_then(|id| db.method_maps.get(id))
        .map(|m| map_title(db, m)).unwrap_or_else(|| "不指定默认图".into());
    ComboBox::from_id_salt(("diagram", version_id)).width(width).truncate()
        .selected_text(title).show_ui(ui, |ui| {
            ui.selectable_value(&mut d.diagram, None, "不指定默认图");
            for m in db.method_maps.values() {
                let usage = if m.version_id.as_deref() == Some(version_id) {
                    "本版的图"
                } else if m.mappings.iter().any(|r| r.version_id == version_id) {
                    "已对应本版组件或步骤"
                } else if rc_core::map_rules::has_parent(db, m) {
                    "可共用"
                } else {
                    "待归属"
                };
                ui.selectable_value(&mut d.diagram, Some(m.id.clone()),
                    format!("{} · {usage}", map_title(db, m)));
            }
        });
    ui.weak("更换默认图不会移走原图，也不会改变已有的模块对应关系。");
    ui.separator();
    ui.strong("计划使用本版的实验");
    let mut experiments = db.experiments.values().collect::<Vec<_>>();
    experiments.sort_by_key(|e| e.seq);
    if experiments.is_empty() {
        ui.weak("项目中还没有实验。");
    } else {
        ui.weak("勾选表示计划使用，取消勾选只移除计划。");
        for e in &experiments {
            if has_run(db, &e.id, version_id) && !selection.original.planned.contains(&e.id) {
                continue;
            }
            let mut on = d.planned.contains(&e.id);
            if ui.checkbox(&mut on, experiment_name(db, &e.id)).changed() {
                if on { d.planned.insert(e.id.clone()); } else { d.planned.remove(&e.id); }
            }
        }
        let mut actual = experiments.iter().filter(|e| has_run(db, &e.id, version_id)).peekable();
        if actual.peek().is_some() {
            ui.strong("已有本版运行的实验");
            for e in actual { ui.label(experiment_name(db, &e.id)); }
            ui.weak("要调整实际运行，请打开对应实验的「修改关系」。");
        }
    }
}

pub(crate) fn save(ui: &mut Ui, db: &Db, selection: &mut Editor) -> Option<Command> {
    if let Some(error) = &selection.error { super::warn_box(ui, error); }
    if ui.add_enabled(selection.original != selection.draft, egui::Button::new("保存关系")).clicked() {
        match selection.command(db) {
            Ok(cmd) => return Some(cmd),
            Err(reason) => selection.error = Some(reason.into()),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;

    #[test]
    fn version46_relations_change_and_undo_without_moving_real_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(tmp.path(), "修改关系").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut v = db.versions["mv_a1"].clone();
        v.id = "mv_draft".into();
        v.method_map_id = None;
        store.save(&v).unwrap();
        db.put(v.clone());
        let before = db.clone();
        let mut editor = Editor::start(&db, &v);
        editor.draft.parent = Some("mv_a2".into());
        editor.draft.diagram = Some("mm_retrieval_flow".into());
        editor.draft.planned.insert("exp_verify".into());
        let mut history = History::default();
        let cmd = editor.command(&db).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        let loaded = store.load().unwrap().0;
        let saved = &loaded.versions[&v.id];
        assert_eq!(Relations::read(&loaded, saved).parent, editor.draft.parent);
        assert_eq!(saved.method_map_id, editor.draft.diagram);
        assert_eq!(saved.fingerprint, v.fingerprint);
        assert_eq!(saved.snapshot_id, v.snapshot_id);
        assert_eq!(loaded.runs, before.runs);
        assert!(loaded.links.find("exp_verify", Role::Plans, &v.id).is_some());
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(db.versions, before.versions);
        assert!(db.links == before.links);
        for id in ["mv_draft", "mv_b0", "mv_unknown"] {
            editor.draft.parent = Some(id.into());
            assert!(editor.command(&db).is_err());
        }
        assert!(!valid_parent(&db, &db.versions["mv_a2"], "mv_a2_abl"));
        for id in ["mv_a0", "mv_a1"] {
            let mut locked = Editor::start(&db, &db.versions[id]);
            locked.draft.parent = Some("mv_a2".into());
            assert!(locked.command(&db).is_err());
        }
        let mut loose = db.method_maps["mm_retrieval_flow"].clone();
        loose.id = "mm_only".into();
        loose.version_id = None;
        loose.baseline_id = None;
        loose.mappings.clear();
        loose.solution_ids.clear();
        loose.paper_ids.clear();
        v.method_map_id = Some(loose.id.clone());
        db.put(loose);
        db.put(v.clone());
        let mut last = Editor::start(&db, &v);
        last.draft.diagram = None;
        assert!(last.command(&db).is_err());
    }
}
