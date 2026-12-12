//! Edit version ancestry, planned experiments and the preferred design in one undo step.
use super::{
    experiment_scope::experiment_name,
    tree_names::{map_title, version_short, version_title},
};
use crate::history::Command;
use egui::{ComboBox, Ui};
use rc_core::{Db,Id,ModelVersion};
use rc_core::card_library::edit::{VersionRelations as Relations,edit_version,parent_lock,valid_parent,has_run};
#[cfg(test)] use rc_core::Role;

#[derive(Default)]
pub(crate) struct Editor {
    id: Id,
    original: Relations,
    draft: Relations,
    error: Option<String>,
}

impl Editor {
    fn start(db: &Db, v: &ModelVersion) -> Self {
        let original = Relations::read(db, v);
        Self { id: v.id.clone(), draft: original.clone(), original, error: None }
    }

    fn command(&self, db: &Db) -> Result<Command, &'static str> {
        edit_version(db,&self.id,&self.original,&self.draft)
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
