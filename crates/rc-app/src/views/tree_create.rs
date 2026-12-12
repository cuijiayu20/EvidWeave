//! Add a connected record from the project tree without leaving its current branch.
use super::{baselines, method_maps, tree_names};
use crate::history::{Change, Command};
use rc_core::{new_id, now_ms, Db, Experiment, ExperimentKind, ExperimentPurpose, Id, Kind, Link, Role};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Create {
    Model,
    Version(Id),
    Experiment(Option<Id>),
    Map(Id),
}

#[derive(Default)]
pub(crate) struct Form {
    name: String,
    note: String,
    paper_only: bool,
    tuning: bool,
    planned: std::collections::BTreeSet<Id>,
    sources: Vec<(Role, Id, bool)>,
    purpose: ExperimentPurpose,
    query: String,
    focused: bool,
    error: String,
}

impl Form {
    pub(super) fn from_sources(sources: &[(Role, Id)]) -> Self {
        let mut form = Self::default();
        for (role, id) in sources {
            if *role == Role::Replicates {
                form.purpose = ExperimentPurpose::Reproduce;
            }
            form.sources.push((*role, id.clone(), true));
        }
        form
    }
}

fn build(db: &Db, kind: &Create, form: &Form) -> Result<Command, String> {
    let name = form.name.trim();
    match kind {
        Create::Model => {
            if !baselines::meaningful_name(name) {
                return Err("请用方法或用途为模型命名。".into());
            }
            if db.baselines.values().any(|b| b.name.trim() == name) {
                return Err("这个模型已经存在。要改进它，请在对应版本下新建版本。".into());
            }
            tree_names::check_map_title(db, &format!("{name} 方法流程"), None)?;
            Ok(baselines::new_model(db, name, form.paper_only).0)
        }
        Create::Version(parent) => {
            let old = db.versions.get(parent).ok_or("原版本已移除，请重新选择。")?;
            let model = old.baseline_id.as_deref().filter(|m| db.baselines.contains_key(*m))
                .ok_or("请先将原版本归入模型。")?;
            let label = tree_names::change_label(db, model, parent, form.tuning, name)?;
            // Identical source, parameters and snapshot mean the fingerprint remains valid.
            // Experiments and runs are attached to version IDs, never copied here.
            let mut next = old.clone();
            next.id = new_id(Kind::Version);
            next.parent_id = Some(parent.clone());
            next.label = Some(label);
            next.created_at = now_ms();
            next.note = form.note.trim().to_owned();
            next.changes_summary.clear();
            if !name.is_empty() { next.changes_summary.push(name.to_owned()); }
            next.planned_changes.clear();
            next.borrows_from.clear();
            Ok(Command::new(db, "新建改进版本", vec![Change::put(db, next)]))
        }
        Create::Experiment(fixed) => {
            if name.is_empty() { return Err("请写下这项实验想弄清什么。".into()); }
            let mut planned=form.planned.clone();
            planned.extend(fixed.iter().cloned());
            let exp = Experiment {
                id: new_id(Kind::Experiment),
                seq: db.experiments.values().map(|e| e.seq).max().unwrap_or(0).saturating_add(1),
                title: name.to_owned(),
                kind: ExperimentKind::Comparison,
                purpose: form.note.trim().to_owned(),
                purpose_kind: form.purpose,
                design: vec![], result: vec![], figures: vec![],
                updated_at: now_ms(),
            };
            let eid = exp.id.clone();
            let mut changes = vec![Change::put(db, exp)];
            if !planned.is_empty() || form.sources.iter().any(|(_, _, active)| *active) {
                let mut links = db.links.clone();
                for (role, target, active) in &form.sources {
                    if !active {
                        continue;
                    }
                    if !db.contains(target) {
                        return Err("来源已移除，请取消这项关联。".into());
                    }
                    let link = Link::new(&eid, *role, target);
                    rc_core::research::check_link(db, &link)?;
                    links
                        .insert_checked(link, rc_core::Layer::Project)
                        .map_err(|e| e.to_string())?;
                }
                for id in &planned {
                    if !db.versions.contains_key(id) || super::evaluation_tools::is_tool(db,id) {return Err("计划版本不可用，请重新选择。".into());}
                    links.insert(Link::new(&eid, Role::Plans, id)).map_err(|e|e.to_string())?;
                }
                changes.push(Change::Links { before: db.links.clone(), after: links });
            }
            Ok(Command::new(db, "新建实验计划", changes))
        }
        Create::Map(id) => method_maps::new_version_map(db, id, name),
    }
}

pub(crate) fn edit(ui: &mut egui::Ui, db: &Db, kind: &Create, state: &mut Form) -> Option<Command> {
    let (hint, action) = match kind {
        Create::Model => {
            ui.weak("同时创建方法流程和实现架构。首次改进自动编号为 v1。");
            ui.checkbox(&mut state.paper_only, "目前只有论文资料");
            ("模型名称，例如多尺度检测器".to_owned(), "创建模型")
        }
        Create::Version(id) => {
            ui.label(format!("基于「{}」", tree_names::version_title(db, id)));
            let model = db.versions.get(id)?.baseline_id.as_deref()?;
            tree_names::change_picker(ui, db, model, id, &mut state.tuning);
            ("改了什么，例如学习率从 0.001 降到 0.0001".into(), "创建版本")
        }
        Create::Map(id) => {
            ui.label(format!("所属模型或版本 · {}", tree_names::version_title(db, id)));
            ("图名，例如候选目标的筛选流程".into(), "创建方法流程")
        }
        Create::Experiment(_) => ("例如，去掉局部卷积会影响雨天检测吗？".into(),"创建实验"),
    };
    if matches!(kind,Create::Experiment(_)){ui.label("实验名称");}
    let name=ui.add(egui::TextEdit::singleline(&mut state.name).hint_text(hint).desired_width(f32::INFINITY));
    if !state.focused {name.request_focus();state.focused=true;}
    let enter=name.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter)) && !state.name.trim().is_empty();
    if let Create::Experiment(fixed)=kind{
        ui.horizontal_wrapped(|ui|{
            ui.label("实验类型");
            egui::ComboBox::from_id_salt("experiment_kind").selected_text(state.purpose.label()).show_ui(ui,|ui|{
                use ExperimentPurpose::*;
                for p in [Compare,Ablation,Measure,Reproduce,Diagnose,Distinguish,Robustness]{
                    ui.selectable_value(&mut state.purpose,p,p.label());
                }
            });
        });
        if !state.sources.is_empty() {
            let graph = rc_core::card_library::CardLibrary::build(db);
            for (role, id, active) in &mut state.sources {
                let name = graph
                    .nodes
                    .get(id)
                    .map_or("原卡片已移除", |n| n.title.as_str());
                ui.checkbox(active, format!("{} · {name}", role.label()));
            }
        }
        if let Some(id)=fixed{state.planned.insert(id.clone());}
        if !db.versions.is_empty(){
            let caption=if state.planned.is_empty(){"选择模型或版本（可选）".into()}else{format!("已选 {} 项，点击调整",state.planned.len())};
            let open=ui.button(caption);
            egui::Popup::from_toggle_button_response(&open).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .layout(egui::Layout::top_down(egui::Align::Min)).show(|ui|{
                ui.set_width(398.);
                ui.add(egui::TextEdit::singleline(&mut state.query).hint_text("搜索模型或版本").desired_width(f32::INFINITY));
                let q=state.query.trim().to_lowercase();
                let mut choices=db.versions.values().filter(|v|!super::evaluation_tools::is_tool(db,&v.id)).collect::<Vec<_>>();
                choices.sort_by_key(|v|(&v.baseline_id,v.created_at,&v.id));
                egui::ScrollArea::vertical().max_height(198.).show(ui,|ui|{
                    for v in choices {
                        let label=tree_names::version_title(db,&v.id);
                        if !label.to_lowercase().contains(&q){continue;}
                        let mut checked=state.planned.contains(&v.id);
                        if ui.add_enabled(fixed.as_ref()!=Some(&v.id),egui::Checkbox::new(&mut checked,label)).changed(){
                            if checked {state.planned.insert(v.id.clone());} else {state.planned.remove(&v.id);}
                        }
                    }
                });
                if ui.button("选好了").clicked(){ui.close();}
            });
            let mut remove=None;
            for id in &state.planned{
                ui.horizontal(|ui|{
                    if Some(id)!=fixed.as_ref() && ui.small_button("移除").clicked(){remove=Some(id.clone());}
                    ui.add(egui::Label::new(tree_names::version_title(db,id)).wrap());
                });
            }
            if let Some(id)=remove {state.planned.remove(&id);}
        }
        ui.weak("这里只记录计划。关联实际运行后才会有测量值。");
    }
    if matches!(kind, Create::Experiment(_) | Create::Version(_)) {
        ui.add(egui::TextEdit::multiline(&mut state.note).desired_rows(2).desired_width(f32::INFINITY)
            .hint_text(if matches!(kind, Create::Version(_)) { "改进动机（可选）" } else { "实验目的（可选）" }));
    }
    if !state.error.is_empty() { ui.colored_label(ui.visuals().warn_fg_color, &state.error); }
    let valid=!state.name.trim().is_empty() || matches!(kind,Create::Version(_));
    if ui.add_enabled(valid,egui::Button::new(egui::RichText::new(action).color(egui::Color32::WHITE))
        .fill(crate::theme::BLUE).min_size(egui::vec2(110.,32.))).clicked() || enter {
        match build(db, kind, state) {
            Ok(command) => return Some(command),
            Err(error) => state.error = error,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    #[test]
    fn progress19_followup_keeps_confirmed_sources_without_copying_results() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = rc_core::Store::init_space(dir.path(), "复现").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut form = Form::from_sources(&[
            (Role::Addresses, "q_sci_1".into()),
            (Role::Replicates, "exp_verify".into()),
            (Role::TriggeredBy, "obs_budget".into()),
        ]);
        form.name = "再次独立检验".into();
        form.sources[2].2 = false;
        let cmd = build(&db, &Create::Experiment(None), &form).unwrap();
        let mut history = History::default();
        let original = db.links.to_jsonl();
        history.submit(&store, &mut db, cmd).unwrap();
        let saved = store.load().unwrap().0;
        let e = saved
            .experiments
            .values()
            .find(|e| e.title == form.name)
            .unwrap();
        assert!(saved
            .links
            .find(&e.id, Role::Replicates, "exp_verify")
            .is_some());
        assert!(saved
            .links
            .find(&e.id, Role::TriggeredBy, "obs_budget")
            .is_none());
        assert!(rc_core::research::Topic::build(&saved, Some("q_sci_1"))
            .experiments
            .contains(&e.id));
        assert!(e.result.is_empty() && saved.links.runs_of(&e.id).next().is_none());
        history.step(false, &store, &mut db).unwrap();
        assert_eq!(original, db.links.to_jsonl());
    }
    #[test]
    fn multi_version_plan_roundtrips_without_claiming_measurements() {
        let dir=tempfile::tempdir().unwrap();
        let (space,_)=rc_core::Store::init_space(dir.path(),"计划").unwrap();
        let (store,mut db)=rc_core::workspace::create_demo(&space).unwrap();
        let before=db.experiments.len();
        let form=Form{name:"移除分支".into(),purpose:ExperimentPurpose::Ablation,
            planned:["mv_a0".into(),"mv_a1".into()].into(),..Default::default()};
        let cmd=build(&db,&Create::Experiment(Some("mv_a0".into())),&form).unwrap();
        let mut h=History::default();
        h.submit(&store,&mut db,cmd).unwrap();
        let saved=store.load().unwrap().0;
        let e=saved.experiments.values().find(|e|e.title=="移除分支").unwrap();
        assert_eq!(e.purpose_kind,ExperimentPurpose::Ablation);
        assert_eq!(saved.links.targets(&e.id,Role::Plans).count(),2);
        assert_eq!(saved.links.runs_of(&e.id).count(),0);
        h.step(false,&store,&mut db).unwrap();
        assert_eq!(db.experiments.len(),before);
        assert_eq!(db.links.targets(&e.id,Role::Plans).count(),0);
    }
    #[test]
    fn version46_tree_creates_connected_records_and_undoes_each_action() {
        let dir = tempfile::tempdir().unwrap();
        let (store, mut db) = rc_core::Store::init_project(dir.path(), "项目树").unwrap();
        let mut history = History::default();
        let mut add = |db: &mut Db, kind: Create, name: &str| {
            let cmd = build(db, &kind, &Form { name: name.into(), ..Default::default() }).unwrap();
            history.submit(&store, db, cmd).unwrap();
        };
        add(&mut db, Create::Model, "稠密检索");
        let parent = db.versions.values().next().unwrap().clone();
        assert_eq!(db.snapshots.len(), 1);
        assert_eq!(db.method_maps.len(), 1);
        add(&mut db, Create::Version(parent.id.clone()), "");
        let child = db.versions.values().find(|v| v.parent_id.as_ref() == Some(&parent.id)).unwrap().clone();
        assert_eq!(child.label.as_deref(), Some("v1"));
        assert_eq!(child.snapshot_id, parent.snapshot_id);
        assert_eq!(child.method_map_id, parent.method_map_id);
        add(&mut db, Create::Map(child.id.clone()), "候选重排流程");
        add(&mut db, Create::Experiment(Some(child.id.clone())), "检验候选召回");
        let saved = store.load().unwrap().0;
        assert!(saved.method_maps.values().any(|m| m.version_id.as_ref() == Some(&child.id)));
        let id = saved.experiments.keys().next().unwrap();
        assert!(saved.links.find(id, Role::Plans, &child.id).is_some());
        assert!(saved.links.runs_of(id).next().is_none());
        for _ in 0..4 { history.step(false, &store, &mut db).unwrap(); }
        assert!(db.baselines.is_empty() && db.experiments.is_empty() && db.versions.is_empty());
        assert!(db.method_maps.is_empty() && db.snapshots.is_empty());
    }
}
