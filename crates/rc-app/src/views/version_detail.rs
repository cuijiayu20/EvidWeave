//! The model owns its initial evidence. Derived versions retain their own runs.
use super::{experiment_scope::experiment_name, project_tree::Edit, tree_names, JumpTarget as Jump};
use egui::Ui;
use rc_core::{Db, ModelVersion, Role};

pub(crate) fn highlight(ui:&mut Ui,kind:&str,detail:&str) {
    let p=crate::theme::Palette::from_ui(ui);
    let (ink,bg)=match kind {
        "新增"=>(p.ok,p.ok_bg),
        "移除"=>(p.bad,p.bad_bg),
        "待核对"|"缺记录"=>(p.warn,p.warn_bg),
        _=>(p.flow,p.flow_bg),
    };
    ui.horizontal_top(|ui|{
        egui::Frame::NONE.fill(bg).corner_radius(5).inner_margin(4).show(ui,|ui|{
            ui.label(egui::RichText::new(kind).color(ink).strong());
        });
        ui.add(egui::Label::new(detail).wrap());
    });
}

pub(crate) fn show(ui: &mut Ui, db: &Db, id: &str) -> Option<Jump> {
    let Some(v) = db.versions.get(id) else {
        ui.weak("这条记录已移除，请从项目树重新选择。");
        return None;
    };
    let mut jump = None;
    egui::ScrollArea::vertical().id_salt(("version_detail", id)).show(ui, |ui| {
        ui.push_id(id, |ui| {
            ui.heading(tree_names::version_title(db, id));
            if super::evaluation_tools::is_tool(db, id) {
                ui.strong("评测工具");
                if ui.button("查看实现与源码").clicked() {
                    jump = Some(Jump::BaselineComponent {
                        baseline_id: v.baseline_id.clone().unwrap_or_default(),
                        version_id: id.into(), lineage_id: None,
                    });
                }
                ui.strong("用于以下实验");
                for exp in db.experiments.keys() {
                    if super::evaluation_tools::for_experiment(db, exp).iter().any(|t| t.id == id)
                        && ui.link(experiment_name(db, exp)).clicked() {
                        jump = Some(Jump::ExperimentResults(exp.clone()));
                    }
                }
                return;
            }
            let model = tree_names::is_model_root(db, id);
            if model {
                let note = tree_names::model_note(db, id);
                if !note.trim().is_empty() && note.trim() != v.note.trim() { ui.weak(note); }
            }
            ui.horizontal_wrapped(|ui| {
                let derive_hint = if model { "基于这个模型创建版本" } else { "基于这一版继续改进" };
                if ui.button("＋ 版本").on_hover_text(derive_hint).clicked() {
                    jump = Some(Jump::EditTree(Edit::Version(v.id.clone())));
                }
                let exp_hint = if model { "把这个模型加入新实验的计划" } else { "把这一版加入新实验的计划" };
                if ui.button("＋ 实验").on_hover_text(exp_hint).clicked() {
                    jump = Some(Jump::EditTree(Edit::Experiment(Some(v.id.clone()))));
                }
                if ui.button("修改关系").clicked() {
                    jump = Some(Jump::EditTree(Edit::Relations(v.id.clone())));
                }
            });
            ui.add_space(5.);
            architecture(ui, db, v, &mut jump);
            ui.add_space(8.);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let n = super::cards::experiments(db, id).len();
                if ui.button(format!("实验  ·  {n}")).clicked() {
                    jump = Some(Jump::VersionExperiments(id.into()));
                }
                if let Some(parent) = v.parent_id.as_ref().filter(|key| db.versions.contains_key(*key)) {
                    ui.weak("改自");
                    if ui.link(tree_names::version_title(db, parent)).clicked() {
                        jump = Some(Jump::VersionDetails(parent.clone()));
                    }
                }
            });
            ui.add_space(8.);
            notes(ui, db, v, &mut jump);
        });
    });
    jump
}

fn architecture(ui: &mut Ui, db: &Db, v: &ModelVersion, jump: &mut Option<Jump>) {
    let mut maps = db.method_maps.values().filter(|m| {
        v.method_map_id.as_ref() == Some(&m.id) || m.version_id.as_ref() == Some(&v.id)
            || m.mappings.iter().any(|link| link.version_id == v.id)
    }).collect::<Vec<_>>();
    maps.sort_by_key(|m| (v.method_map_id.as_ref() != Some(&m.id), m.created_at, &m.id));
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        let open = |map: &rc_core::MethodMap| Jump::VersionMap { version: v.id.clone(), map: map.id.clone() };
        match maps.as_slice() {
            [] => {
                if ui.button("＋ 方法流程").clicked() { *jump = Some(Jump::EditTree(Edit::Map(v.id.clone()))); }
                ui.weak("画出模型如何工作");
            }
            [map] => {
                if ui.button("方法流程").on_hover_text(tree_names::map_title(db, map)).clicked() { *jump = Some(open(map)); }
                ui.weak("看模型如何工作");
            }
            many => {
                ui.menu_button(format!("方法流程 · {} 张图", many.len()), |ui| {
                    for map in many {
                        if ui.button(tree_names::map_title(db, map)).clicked() { *jump = Some(open(map)); ui.close(); }
                    }
                });
                ui.weak("选择一张图，看模型如何工作");
            }
        }
        let ui = &mut cols[1];
        let model = rc_core::derive::baseline_of_version(db, &v.id);
        let available = model.is_some() && db.snapshot_of_version(&v.id).is_some();
        if ui.add_enabled(available, egui::Button::new("实现架构")).clicked() {
            *jump = model.map(|m| Jump::BaselineComponent { baseline_id: m.id.clone(), version_id: v.id.clone(), lineage_id: None });
        }
        ui.weak(if available { "看具体组件与源码" } else { "尚未记录实现架构" });
    });
}

fn technical(s: &str) -> bool {
    s.contains(['=', '`', '{', '}', '_']) || ["::", ".py", ".rs", ".yaml", ".json", "/Users/", "./", "()", "def ", "import ", "--"].iter().any(|x| s.contains(*x))
}

fn notes(ui: &mut Ui, db: &Db, v: &ModelVersion, jump: &mut Option<Jump>) {
    let mut details = Vec::new();
    let mut why = false;
    let model = tree_names::is_model_root(db, &v.id);
    ui.strong(if model { "模型来源与用途" } else { "为什么做这一版" });
    if model {
        if let Some(base) = rc_core::derive::baseline_of_version(db, &v.id) {
            let summary = base.summary.trim();
            if !summary.is_empty() && summary != v.note.trim() {
                if technical(summary) { details.push(summary); } else { ui.label(summary); why = true; }
            }
        }
    }
    for line in v.note.lines().map(str::trim).filter(|s| !matches!(*s,
        "" | "界面派生版本" | "新派生版本" | "基线初版" | "初始版本")) {
        if technical(line) { details.push(line); } else { ui.label(line); why = true; }
    }
    for target in db.links.targets(&v.id, Role::MotivatedBy) {
        let (text, dest) = if let Some(p) = db.phenomena.get(target) {
            (format!("观察到的现象 · {}", p.title), Jump::Phenomenon(p.id.clone()))
        } else if let Some(h) = db.hypotheses.get(target) {
            (format!("想检验的假设 · {}", h.statement), Jump::Hypothesis(h.id.clone()))
        } else if let Some(s) = db.solutions.get(target) {
            (format!("相关方案 · {}", s.title), Jump::Solution(s.id.clone()))
        } else { continue };
        why = true;
        if ui.link(text).clicked() { *jump = Some(dest); }
    }
    if !why { ui.weak(if model { "尚未填写模型来源与用途。" } else { "还没有写明动机。" }); }
    if !model || !v.changes_summary.is_empty() {
        ui.add_space(5.);
        ui.strong(if model { "模型说明" } else { "这一版改了什么" });
    }
    let mut changed = false;
    for line in v.changes_summary.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if technical(line) { details.push(line); } else { ui.label(line); changed = true; }
    }
    if let Some(parent)=v.parent_id.as_ref() {
        ui.strong(format!("相比父版本 · {}",tree_names::version_caption(db,parent)));
        let mut extra=Vec::new();
        for (kind,detail) in rc_core::studio::version_changes(db,&v.id) {
            if matches!(kind.as_str(),"说明"|"接口"|"缺记录"){extra.push((kind,detail));}
            else{highlight(ui,&kind,&detail);}
            changed=true;
        }
        if !extra.is_empty(){
            ui.collapsing(format!("组件细节与待核对参数 · {}",extra.len()),|ui|{
                for (k,d) in extra {highlight(ui,&k,&d);}
            });
        }
    }
    if !changed && !v.changes_summary.is_empty() {
        ui.weak("原始记录见下方技术细节。");
    } else if !changed && !model {
        ui.weak("尚未填写改动说明。");
    }
    let params = !v.params.is_null() && !v.params.as_object().is_some_and(|m| m.is_empty());
    let original = v.label.as_deref().map(str::trim)
        .filter(|s| !model && !s.is_empty() && *s != tree_names::version_caption(db, &v.id));
    if !details.is_empty() || params || !v.commit.is_empty() || original.is_some() {
        ui.collapsing("技术细节与参数", |ui| {
            if let Some(label) = original { ui.label(format!("原始名称 · {label}")); }
            for line in details { ui.monospace(line); }
            if !v.commit.is_empty() { ui.label(format!("源码版本 · {}", v.commit)); }
            if params { ui.monospace(serde_json::to_string_pretty(&v.params).unwrap_or_default()); }
        });
    }
}
