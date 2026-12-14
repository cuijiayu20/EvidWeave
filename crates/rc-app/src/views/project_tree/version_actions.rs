//! Shortcuts are resolved from the chosen version, never the most recent run.
use super::{evaluation_tools, Branch, Db, Id, Jump, ProjectTree, Ui, View};
use crate::views::{tree_create::{self, Create}, tree_names, version_relations};
use crate::history::History;
use egui::{Button, ComboBox};
use rc_core::Store;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Model,
    Version(Id),
    Experiment(Option<Id>),
    FollowUp(Vec<(rc_core::Role, Id)>),
    Record(Id),
    Map(Id),
    Relations(Id),
}

pub(super) struct Editor {
    action: Edit,
    record: Option<super::record::Draft>,
    create: tree_create::Form,
    relations: version_relations::Editor,
    error: Option<String>,
}

pub(super) struct Actions {
    pub(super) version: Id,
    maps: Vec<(Id, String)>,
    pub(super) role: Option<String>,
    implementation: Option<Jump>,
    reused: bool,
    pub(super) change: String,
    pub(super) decisions: Vec<String>,
}

impl Actions {
    pub(super) fn new(db: &Db, id: &str, row: &Branch) -> Self {
        let version = &db.versions[id];
        let mut maps = row.children.iter().filter_map(|n| match &n.target {
            Some(Jump::MethodNode {map_id, ..}) => Some((map_id.clone(), n.title.clone())),
            _ => None,
        }).collect::<Vec<_>>();
        maps.sort_by_key(|(map, _)| version.method_map_id.as_ref() != Some(map));
        let structure = db.snapshot_of_version(id).is_some();
        let reused = structure && version.parent_id.as_ref().and_then(|id| db.versions.get(id))
            .is_some_and(|parent| parent.snapshot_id == version.snapshot_id);
        let implementation = structure.then(|| Jump::BaselineComponent {
            baseline_id: version.baseline_id.clone().unwrap_or_default(),
            version_id: id.into(),
            lineage_id: None,
        });
        let change=version.changes_summary.iter().find(|s|!s.trim().is_empty())
            .unwrap_or(&version.note).trim().to_owned();
        let decisions=rc_core::workbench::decisions_for(db,&[id.to_string()].into_iter().collect()).iter()
            .map(|d|format!("{}\n{}",d.chose,d.reason)).collect();
        Self { version: id.into(), maps, role: None, implementation, reused, change, decisions }
    }

    pub(super) fn has_map(&self, map: &str) -> bool {
        self.maps.iter().any(|(id, _)| id == map)
    }

    fn diagram(&self, map: &Id) -> Jump {
        Jump::VersionMap { version: self.version.clone(), map: map.clone() }
    }

    pub(super) fn menu(&self, ui: &mut Ui, dest: &mut Option<Jump>) {
        let vid = &self.version;
        if !self.decisions.is_empty() {
            ui.menu_button(format!("决策历史 · {}",self.decisions.len()),|ui|{
                ui.set_max_width(380.);
                for d in &self.decisions {ui.label(d);ui.separator();}
            });
        }
        if ui.button("查看详情").clicked(){*dest=Some(Jump::VersionDetails(vid.clone()));ui.close();}
        if ui.button("查看实验").clicked(){*dest=Some(Jump::VersionExperiments(vid.clone()));ui.close();}
        self.drawings(ui,dest);
        ui.separator();
        for (name, action) in [
            ("新建改进版", Edit::Version(vid.clone())),
            ("新建实验", Edit::Experiment(Some(vid.clone()))),
            ("修改关系", Edit::Relations(vid.clone())),
        ] {
            if ui.button(name).clicked() { *dest = Some(Jump::EditTree(action)); ui.close(); }
        }
    }

    fn drawings(&self, ui: &mut Ui, dest: &mut Option<Jump>) {
        let vid = &self.version;
        match self.maps.as_slice() {
            [] => {
                if ui.add(Button::new("＋方法流程")).on_hover_text("绘制方法流程").clicked() {
                    *dest = Some(Jump::EditTree(Edit::Map(vid.clone())));
                }
            }
            [(id, title)] => {
                if ui.add(Button::new("方法流程")).on_hover_text(title).clicked() {
                    *dest = Some(self.diagram(id));
                }
            }
            many => {
                ui.menu_button("方法流程 ▾", |ui| {
                    for (id, name) in many {
                        if ui.button(name).clicked() {
                            *dest = Some(self.diagram(id));
                            ui.close();
                        }
                    }
                });
            }
        }
        if ui.add_enabled(self.implementation.is_some(), Button::new("实现架构"))
            .on_disabled_hover_text("本版尚未登记具体结构")
            .on_hover_text(if self.reused { "沿用上一版结构，查看本版组件及源码" } else { "查看本版组件及源码" })
            .clicked() {
            *dest = self.implementation.clone();
        }
        if dest.is_some(){ui.close();}
    }
}

impl ProjectTree {
    pub(crate) fn start_edit(&mut self, action: Edit) {
        let create = match &action {
            Edit::FollowUp(sources) => tree_create::Form::from_sources(sources),
            _ => Default::default(),
        };
        self.editor = Some(Editor {
            action,
            record: None,
            create,
            relations: Default::default(),
            error: None,
        });
    }

    pub(crate) fn show_editor(&mut self, ctx: &egui::Context, db: &mut Db, store: &Store, history: &mut History) {
        let Some(dialog) = &mut self.editor else { return };
        let mut cancel = false;
        let mut pending = None;
        let mut created = None;
        let mut owner = None;
        let mut new_experiment=None;
        let key = egui::Id::unique(("version_tree_edit", std::mem::discriminant(&dialog.action)));
        let popup = crate::theme::modal(ctx, key).show(ctx, |ui| {
            crate::theme::dialog_body(ui, 458.);
            let title = match &dialog.action {
                Edit::Model => "新建模型",
                Edit::Version(_) => "新建改进版",
                Edit::Experiment(_) | Edit::FollowUp(_) => "新建实验",
                Edit::Record(_) => "编辑实验记录",
                Edit::Map(_) => "新建方法流程",
                Edit::Relations(_) => "修改关系",
            };
            ui.heading(title);
            ui.separator();
            // Start with the usable window height, even if the last form was shorter.
            // The viewport shrinks to fit short forms. Keep actions outside the scroll.
            let limit = crate::theme::dialog_height(ctx, 188.).min(570.);
            egui::ScrollArea::vertical()
                .min_scrolled_height(limit)
                .max_height(limit)
                .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let kind = match &dialog.action {
                    Edit::Record(id) => {
                        if let Some(e)=db.experiments.get(id){
                            dialog.record.get_or_insert_with(||super::record::Draft::new(e)).fields(ui);
                        }else{ui.weak("实验已移除");}
                        return;
                    }
                    Edit::Relations(id) => {
                        version_relations::edit(ui, db, id, &mut dialog.relations);
                        return;
                    }
                    Edit::Model => Create::Model,
                    Edit::Version(id) => Create::Version(id.clone()),
                    Edit::Experiment(id) => Create::Experiment(id.clone()),
                    Edit::FollowUp(_) => Create::Experiment(None),
                    Edit::Map(id) => Create::Map(id.clone()),
                };
                pending = tree_create::edit(ui, db, &kind, &mut dialog.create);
            });
            if let Some(message) = &dialog.error { crate::views::warn_box(ui, message); }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if matches!(dialog.action, Edit::Relations(_)) {
                    pending = version_relations::save(ui, db, &mut dialog.relations);
                }
                if let Some(d)=&dialog.record {
                    if ui.button("保存记录").clicked(){
                        match d.command(db){
                            Ok(cmd)=>pending=Some(cmd),
                            Err(msg)=>dialog.error=Some(msg.into()),
                        }
                    }
                }
                cancel = ui.button("取消").clicked();
            });
        });
        if let Some(cmd) = pending {
            let existing = db.versions.keys().cloned().collect::<std::collections::BTreeSet<_>>();
            let old_experiments=db.experiments.keys().cloned().collect::<std::collections::BTreeSet<_>>();
            match history.submit(store, db, cmd) {
                Ok(()) => {
                    if let Some(v) = db.versions.values().find(|v| !existing.contains(&v.id)) {
                        owner = v.baseline_id.clone();
                    }
                    new_experiment=db.experiments.keys().find(|id| !old_experiments.contains(*id)).cloned();
                    created = Some(dialog.action.clone());
                }
                Err(e) => { dialog.error = Some(e); return; }
            }
        }
        if let Some(action) = created {
            if matches!(action,Edit::Record(_)) {
                self.editor=None;
                ctx.request_repaint();
                return;
            }
            self.query.clear();
            self.mini_selection = None;
            self.expanded.clear();
            if let Some(id) = owner { self.show_model(&id); }
            match action {
                Edit::Experiment(None) | Edit::FollowUp(_) => self.show_experiments(),
                Edit::Map(id) | Edit::Experiment(Some(id)) => {
                    if let Some(parent) = db.versions.get(&id).and_then(|v| v.baseline_id.as_deref()) {
                        if self.model.as_deref().is_some_and(|bid| bid != parent) || self.current_view(db) != View::Versions {
                            self.show_model(parent);
                        }
                    }
                }
                _ => {}
            }
            if let Some(id)=new_experiment{
                self.reveal_experiment(&id);
                self.created_experiment=Some(id);
            }
            self.editor = None;
            ctx.request_repaint();
        } else if cancel || popup.should_close() {
            self.editor = None;
        }
    }

    pub(super) fn add_menu(&mut self, ui: &mut Ui, db: &Db, jump: &mut Option<Jump>, mini:bool) {
        ui.menu_button(if mini {"＋"}else{"更多 ▾"}, |ui| {
            if !mini {
                if ui.button("恢复默认展开").clicked(){
                    let prefix=format!("{:?}/",self.current_view(db));
                    self.expanded.retain(|key,_|!key.starts_with(&prefix));
                    self.query.clear();
                    ui.close();
                }
                ui.separator();
                ui.weak("新建");
            }
            for (name, edit) in [("模型", Edit::Model), ("实验", Edit::Experiment(None))] {
                if ui.button(name).clicked() { *jump = Some(Jump::EditTree(edit)); ui.close(); }
            }
            if db.versions.is_empty() { return; }
            for (name, version) in [("改进版本", true), ("方法流程", false)] {
                ui.menu_button(name, |ui| {
                    ui.weak("选择模型或版本");
                    ui.set_max_width(410.);
                    egui::ScrollArea::vertical().max_height(325.).show(ui, |ui| {
                        let mut versions = db.versions.values().filter(|v| v.baseline_id.is_some() && !evaluation_tools::is_tool(db, &v.id)).collect::<Vec<_>>();
                        versions.sort_by_key(|v| (&v.baseline_id, v.created_at, &v.id));
                        for v in versions {
                            if ui.button(tree_names::version_title(db, &v.id)).clicked() {
                                *jump = Some(Jump::EditTree(if version { Edit::Version(v.id.clone()) } else { Edit::Map(v.id.clone()) }));
                                ui.close();
                            }
                        }
                    });
                });
            }
        });
    }

    pub(super) fn model_picker(&mut self, ui: &mut Ui, db: &Db) {
        if self.model.as_ref().is_some_and(|id| !db.baselines.contains_key(id)) { self.model = None; }
        let models = db.baselines.values().filter(|b| !evaluation_tools::is_tool_model(db, &b.id));
        if models.clone().take(2).count() < 2 { return; }
        let label = self.model.as_ref().map(|id| tree_names::baseline_title(db, id)).unwrap_or_else(|| "全部模型".into());
        let old = self.model.clone();
        ComboBox::from_id_salt("version_tree_model").width(195.)
            .selected_text(label).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut self.model, None, "全部模型");
                for b in models {
                    ui.selectable_value(&mut self.model, Some(b.id.clone()), tree_names::baseline_title(db, &b.id));
                }
            });
        if old != self.model {
            self.expanded.retain(|key, _| !key.starts_with("Versions/"));
            self.query.clear();
        }
    }
}
