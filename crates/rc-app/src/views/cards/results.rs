//! One route for a whole experiment, a version's participation, and a comparison card.
use super::*;
use rc_core::{EvalRecord,Run};
use std::collections::BTreeMap;

fn runs<'a>(db:&'a Db, eid:&str, version:Option<&str>) -> Vec<&'a Run> {
    let mut rows=db.links.runs_of(eid).filter_map(|(id,_)|db.runs.get(id))
        .filter(|r|version.is_none_or(|v|v==r.version_id)).collect::<Vec<_>>();
    rows.sort_by_key(|r|(r.started_at,&r.id));
    rows
}

pub(crate) fn metric_groups(db:&Db, eid:&str, version:Option<&str>)->BTreeMap<String,usize>{
    let mut counts=BTreeMap::new();
    for ev in runs(db,eid,version).into_iter().flat_map(|r|&r.evals) {
        *counts.entry(ev.metric.clone()).or_default()+=1;
    }
    counts
}

pub(super) fn condition(db:&Db,e:&EvalRecord)->String{
    let slice=db.slices.get(&e.slice_id).filter(|s|s.version==e.slice_version)
        .map_or(e.slice_id.as_str(),|s|s.name.trim());
    let metric=metric_label(&e.metric);
    if slice.is_empty(){metric.into()}else{format!("{slice} · {metric}")}
}

pub(super) fn samples(n:u32)->String{
    if n==0 {"样本数未记录".into()} else {format!("{n} 个样本")}
}

pub(super) fn short_run(db:&Db,r:&Run)->String{
    record_title(r).map(str::to_owned).unwrap_or_else(||version_title(db,&r.version_id))
}

pub(super) fn side_title(db:&Db,ids:&[Id])->String{
    let labels=ids.iter().filter_map(|id|db.find_eval(id)).map(|(r,_)|short_run(db,r)).collect::<BTreeSet<_>>();
    if ids.len()==1 {labels.into_iter().next().unwrap_or_else(||"记录缺失".into())}
    else if labels.len()==1 {format!("{} · {} 次均值",labels.first().unwrap(),ids.len())}
    else {format!("{} 次运行的均值",ids.len())}
}

pub(super) fn note<'a>(db:&'a Db,eid:&str)->Option<&'a str>{
    db.experiments.get(eid)?.result.iter().map(|b|b.text.trim()).find(|s|!s.is_empty())
}

// Only scale an evaluation if its unit is explicitly known and unambiguous.
pub(super) fn raw_unit<'a>(db:&'a Db,ev:&EvalRecord)->Option<&'a str>{
    let units=db.comparisons.values().filter(|c|c.eval_ids().any(|i|i==&ev.eval_id))
        .map(|c|c.unit.as_str()).collect::<BTreeSet<_>>();
    if units.len()==1 {units.first().copied().filter(|s|!s.is_empty())}
    else if units.is_empty() && ev.metric.ends_with("_pct"){Some("percent")}
    else {None}
}

pub(super) fn raw_value(db:&Db,ev:&EvalRecord)->String{
    precise_value(ev.value,raw_unit(db,ev).unwrap_or_default())
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default] Summary, Evaluations, Runs, Analysis
}

#[derive(Default)]
pub(crate) struct Results {
    key: Option<(Id,Option<Id>,Option<String>)>,
    board:Board,
    mode:Mode,
    marking:bool,
}

impl Results {
    pub(crate) fn records(&self, ui:&mut Ui, db:&Db, id:&str) -> Option<Jump> {
        use super::super::tree_focus::{Focus,Relations};
        if self.board.origin.as_deref()==Some(id) && self.mode!=Mode::Analysis
            && (self.board.selected.is_some() || !self.board.stack.is_empty()) {
            return self.board.records(ui,db);
        }
        if self.board.origin.as_deref()==Some(id) && self.mode!=Mode::Analysis
            && !self.board.cards.is_empty() && self.key.as_ref().is_some_and(|k|k.1.is_some() || k.2.is_some()) {
            return self.board.records(ui,db);
        }
        let focus = Focus::Experiment(id.into());
        Relations::for_focus(db,&focus).scoped(ui,db,&format!("整个画布 · {}",experiment_name(db,id)))
    }

    pub(super) fn back(&mut self)->bool{
        if self.board.stack.pop().is_some() {return true;}
        if self.mode==Mode::Analysis {self.mode=Mode::Summary;return true;}
        false
    }

    pub(crate) fn show(&mut self,ui:&mut Ui,store:&Store,db:&Db,root:&Path,version:Option<&str>,
        eid:&str,metric:&mut Option<String>,nested:bool)->Option<Jump>{
        let Some(_)=db.experiments.get(eid) else {ui.weak("找不到这个实验");return None};
        let groups=metric_groups(db,eid,version);
        if metric.as_ref().is_some_and(|m|!groups.contains_key(m)) {*metric=None;}
        let key=(eid.to_owned(),version.map(str::to_owned),metric.clone());
        if self.key.as_ref()!=Some(&key){
            let mode=if self.mode==Mode::Evaluations && self.key.as_ref().is_some_and(|k|k.0==key.0 && k.1==key.1){
                Mode::Evaluations
            }else{ Mode::Summary };
            *self=Self{key:Some(key),mode,board:Board{origin:Some(eid.into()),hide_properties:true,..Default::default()},..Default::default()};
        }
        let mut go=None;
        let board=&mut self.board;
        if !board.stack.iter().all(|c|c.valid(db,Some(eid))){board.stack.clear();}
        if !board.stack.is_empty(){
            ui.horizontal(|ui|board.back(ui));
            if !nested && ui.memory(|m|m.top_modal_layer().is_none()&&m.focused().is_none())
                && ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){board.stack.pop();}
            if !board.stack.is_empty(){return board.detail(ui,store,db,root);}
        }
        if self.mode==Mode::Analysis{
            if ui.button("← 返回结果卡片").clicked(){self.mode=Mode::Summary;}
            board.results.restrict_to(Some(eid),None,None);
            let action=board.results.show_detached(ui,store,db,root);
            if let Some(Jump::Comparison(id))=action {board.drill(Card::Metric(id));return None;}
            return action;
        }
        let all_runs=runs(db,eid,version);
        let matches=|ev:&EvalRecord| metric.as_ref().is_none_or(|m|*m==ev.metric);
        let saved=metrics(db,eid,version).into_iter().filter(|c|c.eval_ids().any(|id|
            db.find_eval(id).is_some_and(|(_,ev)|matches(ev)))).map(|c|Card::Metric(c.id.clone())).collect::<Vec<_>>();
        let evaluations=all_runs.iter().flat_map(|r|r.evals.iter().filter(|e|matches(e))
            .map(|ev|Card::Evaluation(r.id.clone(),ev.eval_id.clone()))).collect::<Vec<_>>();
        let mut view=self.mode;
        if saved.is_empty() && view==Mode::Summary {view=Mode::Evaluations;}
        if evaluations.is_empty() && view==Mode::Evaluations {view=Mode::Runs;}
        let before=view;
        let p=Palette::from_ui(ui);
        ui.horizontal(|ui|{
            let reserve=if nested {0.}else{210.};
            if version.is_none(){
                let name=experiment_name(db,eid);
                let (r,response)=ui.allocate_exact_size(vec2((ui.available_width()-reserve).max(120.),28.),Sense::hover());
                super::super::project_tree::desk::cell(ui,r,&name,18.,p.ink);
                response.on_hover_text(name);
            } else {
                ui.strong("本版结果");
            }
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                ui.menu_button("操作 ▾",|ui|{
                    ui.set_min_width(176.);
                    if ui.button("实验详情").clicked(){go=Some(Jump::Experiment(eid.into()));ui.close();}
                    if version.is_some() && ui.button("查看完整实验结果").clicked(){go=Some(Jump::ExperimentResults(eid.into()));ui.close();}
                    if !all_runs.is_empty() && ui.button("完整图表与运行明细").clicked(){view=Mode::Analysis;ui.close();}
                    if !nested && saved.len()>1 && before==Mode::Summary && ui.button("并排选择指标卡片").clicked(){self.marking=true;ui.close();}
                    ui.separator();
                    for (label,target) in [
                        ("编辑记录",Jump::EditTree(Edit::Record(eid.into()))),
                        ("关联版本和运行",Jump::EditExperimentLinks(eid.into())),
                        ("新建指标比较",Jump::NewComparison(Some(eid.into())))
                    ] {
                        if ui.button(label).clicked(){go=Some(target);ui.close();}
                    }
                });
                if !nested {
                    if let Some(action)=super::super::experiment_scope::compare_button(ui,db,Some(eid)){go=Some(action);}
                }
            });
        });
        if super::super::errors::summary_card(ui, db, eid, version.is_some()) {
            return Some(Jump::ExperimentErrors(eid.into()));
        }
        if all_runs.is_empty() && version.is_some(){
            ui.weak("已列入实验计划，这一版还没有运行记录。");
            if ui.button("关联版本和运行").clicked(){go=Some(Jump::EditExperimentLinks(eid.into()));}
            return go;
        }
        if version.is_none(){
            if let Some(note)=note(db,eid) {
                let mut job=egui::text::LayoutJob::simple(note.into(),egui::FontId::proportional(15.),p.ink,ui.available_width());
                job.wrap.max_rows=if all_runs.is_empty(){6}else{2};
                ui.add(egui::Label::new(job).wrap()).on_hover_text(note);
            }
        }
        if all_runs.is_empty(){
            if note(db,eid).is_none(){ui.weak("尚无实验结果。可以先记录观察，或关联已有运行。");}
            if ui.button("编辑记录").clicked(){go=Some(Jump::EditTree(Edit::Record(eid.into())));}
            return go;
        }
        ui.horizontal_wrapped(|ui|{
            let mut modes=vec![];
            if !saved.is_empty(){modes.push((Mode::Summary,format!("核心结果 · {}",saved.len())));}
            if !evaluations.is_empty(){modes.push((Mode::Evaluations,format!("全部评测 · {}",evaluations.len())));}
            modes.push((Mode::Runs,format!("运行记录 · {}",all_runs.len())));
            egui::ComboBox::from_id_salt("result_view").width(152.)
                .selected_text(&modes.iter().find(|(m,_)|*m==view).unwrap().1)
                .show_ui(ui,|ui|{for (m,name) in modes{ui.selectable_value(&mut view,m,name);}});
            if before!=Mode::Runs && !groups.is_empty(){
                egui::ComboBox::from_id_salt("result_metric").width(195.).truncate()
                    .selected_text(metric.as_deref().map(metric_label).unwrap_or("全部指标"))
                    .show_ui(ui,|ui|{
                        ui.selectable_value(metric,None,"全部指标");
                        for (m,n) in groups{let label=format!("{}  ·  {n} 条评测",metric_label(&m));ui.selectable_value(metric,Some(m),label);}
                    });
            }
            if !board.hide_properties {board.toggle(ui);}
        });
        if view!=before {board.selected=None;self.mode=view;self.marking=false;board.marked.clear();ui.ctx().request_repaint();return go;}
        board.sync(match view{
            Mode::Summary=>saved,
            Mode::Evaluations=>evaluations,
            Mode::Runs=>all_runs.into_iter().map(|r|Card::Run(r.id.clone())).collect(),
            Mode::Analysis=>unreachable!(),
        });
        if self.marking {
            ui.horizontal(|ui|{
                let n=board.marked.len();
                if ui.add_enabled(n>=2,egui::Button::new(format!("并排查看 {n} 项"))).clicked(){
                    go=Some(Jump::CompareWindows(board.cards.iter().filter(|c|board.marked.contains(c.id())).map(|c|c.id().into()).collect()));
                    self.marking=false;board.marked.clear();
                }
                if ui.small_button("取消选择").clicked(){self.marking=false;board.marked.clear();}
            });
        }
        ui.add_space(4.);
        board.grid(ui,db,self.marking);
        go
    }
}
