//! The experiment list uses the same branch identities as the inspector. A
//! measurement, a saved comparison and a written note are independent records.
use super::*;
use egui::{Align, Align2, CursorIcon, FontId, Layout, Sense, UiBuilder};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Filter {
    #[default] All, Compared, Measured, NoRuns, NeedsComparison,
}
impl Filter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "全部实验",
            Self::Compared => "已有比较",
            Self::Measured => "已有评测",
            Self::NoRuns => "暂无实测运行",
            Self::NeedsComparison => "已有评测，未比较",
        }
    }
    pub(super) fn picker(&mut self, ui:&mut Ui) {
        egui::ComboBox::from_id_salt("experiment-filter")
            .width(130.).selected_text(self.label()).show_ui(ui, |ui| {
            for f in [Self::All,Self::Compared,Self::Measured,Self::NeedsComparison,Self::NoRuns] {
                ui.selectable_value(self, f, f.label());
            }
        });
    }
}

#[derive(Debug, Default)]
struct Counts { runs:usize, evals:usize, comparisons:usize }
impl Counts {
    fn for_row(db:&Db, row:&Branch) -> Self {
        let mut c = Self { comparisons:row.result_titles.len(), ..Default::default() };
        if let Some(id) = &row.experiment {
            for r in rc_core::derive::experiment_measurements(db,id) {
                c.runs+=1;
                c.evals+=r.evals.len();
            }
        }
        c
    }
    fn accepts(&self,f:Filter) -> bool {
        match f {
            Filter::All=>true,
            Filter::NoRuns=>self.runs==0,
            Filter::Compared=>self.comparisons>0,
            Filter::Measured=>self.evals>0,
            Filter::NeedsComparison=>self.evals>0 && self.comparisons==0,
        }
    }
}

pub(crate) fn cell(ui:&Ui, rect:Rect, text:&str, size:f32, color:egui::Color32) {
    if !ui.is_rect_visible(rect) || rect.width()<2. {return}
    let mut job=egui::text::LayoutJob::simple_singleline(text.replace(['\n','\r']," "),FontId::proportional(size),color);
    job.wrap.max_width=rect.width();
    job.wrap.max_rows=1;
    job.wrap.break_anywhere=true;
    let g=ui.painter().layout_job(job);
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(
        pos2(rect.left(),rect.center().y-g.size().y/2.),g,color);
}
pub(crate) fn span(r:Rect,a:f32,b:f32)->Rect {
    Rect::from_min_max(pos2(r.left()+a,r.top()),pos2(r.left()+b,r.bottom()))
}
pub(super) fn slot(ui:&mut Ui, r:Rect, salt:&str)->Ui {
    ui.new_child(UiBuilder::new().id_salt(salt).max_rect(r).layout(Layout::left_to_right(Align::Center)))
}
fn columns(w:f32)->[f32;3]{
    let end=w-104.;
    let count=end-80.;
    [if w>=710. { (count*0.39).min(424.) } else {count},count,end]
}
pub(super) fn more(ui:&mut Ui,id:&str,jump:&mut Option<Jump>) {
    for (label,target) in [
        ("查看结果",Jump::ExperimentResults(id.into())),
        ("在实验画布比较",Jump::CompareExperiments(vec![id.into()])),
        ("实验详情",Jump::Experiment(id.into())),
        ("编辑记录",Jump::EditTree(Edit::Record(id.into()))),
        ("关联版本和运行",Jump::EditExperimentLinks(id.into())),
    ] {
        if ui.button(label).clicked(){*jump=Some(target);ui.close();}
    }
}
pub(super) fn other_metrics(ui:&mut Ui,item:&Branch,jump:&mut Option<Jump>){
    if item.children.len()<=3{return;}
    ui.menu_button(format!("更多指标 · {} ▾",item.children.len()-3),|ui|{
        ui.set_max_width(360.);
        egui::ScrollArea::vertical().max_height(265.).show(ui,|ui|{
            for row in item.children.iter().skip(3){
                if ui.button(&row.title).on_hover_text(&row.note).clicked(){
                    *jump=row.target.clone();ui.close();
                }
            }
        });
    });
}
impl ProjectTree {
    fn metric_rows(ui:&mut Ui,item:&Branch,jump:&mut Option<Jump>){
        let p=Palette::from_ui(ui);
        Frame::new().fill(p.bg).inner_margin(egui::Margin {left:36,right:14,top:6,bottom:6})
            .show(ui,|ui|{
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui|{
                    ui.spacing_mut().item_spacing=vec2(12.,4.);
                    ui.weak("按指标查看");
                    for row in item.children.iter().take(3){
                        if ui.link(&row.title).on_hover_text(&row.note).clicked(){*jump=row.target.clone();}
                    }
                    other_metrics(ui,item,jump);
                });
            });
    }
    pub(super) fn desk(&mut self,ui:&mut Ui,db:&Db,tree:&[Branch],jump:&mut Option<Jump>) {
        let p=Palette::from_ui(ui);
        let mut items=tree.iter().filter_map(|row|{
            let e=db.experiments.get(row.experiment.as_ref()?)?;
            let c=Counts::for_row(db,row);
            c.accepts(self.filter).then_some((row,e,c))
        }).collect::<Vec<_>>();
        if self.recent {items.sort_by_key(|(_,e,_)|std::cmp::Reverse(e.updated_at));}
        let searching=!self.query.trim().is_empty();
        theme::card_frame(&p)
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
        ui.spacing_mut().item_spacing.y=0.;
        let (h,_)=ui.allocate_exact_size(vec2(ui.available_width(),38.),Sense::hover());
        ui.painter().rect_filled(h,6,p.bg);
        let [question,count,action]=columns(h.width());
        cell(ui,span(h,32.,question-3.),&format!("实验名称   {}",items.len()),13.,p.muted);
        if h.width()>=710. {
            let mut col=slot(ui,span(h,question-7.,count),"summary-column");
            col.menu_button(if self.show_purpose {"实验目的 ▾"} else {"结果摘要 ▾"},|ui|{
                for (v,s) in [(false,"结果摘要"),(true,"实验目的")] {
                    if ui.selectable_value(&mut self.show_purpose,v,s).clicked(){ui.close()}
                }
            });
        }
        cell(ui,span(h,count,action),"指标",13.,p.muted);
        let salt=("experiment-desk",&db.project.as_ref().unwrap().id,self.filter,self.recent,searching);
        egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false,false]).show(ui,|ui|{
            if items.is_empty(){
                ui.add_space(22.);
                ui.horizontal_wrapped(|ui|{
                    if !db.experiments.is_empty() {
                        ui.label("没有符合条件的实验");
                        if ui.button("显示全部实验").clicked(){self.query.clear();self.filter=Filter::All;}
                    } else {
                        ui.label("先记下想验证的问题，稍后再关联模型和运行。");
                        if theme::primary_button(ui, "创建第一个实验").clicked(){*jump=Some(Jump::EditTree(Edit::Experiment(None)));}
                    }
                });
            }
            for (item,e,counts) in items {
                ui.push_id(&e.id,|ui|{
                    let key=format!("Experiments/{}",item.key);
                    let mut open=self.branch_open(&key,item,false);
                    let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),54.),Sense::hover());
                    if self.reveal.as_ref()==Some(&e.id){
                        ui.scroll_to_rect(r,Some(Align::Min));
                        self.reveal=None;
                    }
                    let [q,count,a]=columns(r.width());
                    let button=ui.interact(span(r,30.,a-1.),ui.scope_id().with("open"),Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let mut dest=None;
                    let anchor=self.compare_anchor.as_deref()==Some(&e.id);
                    if button.clicked(){
                        if let Some(other)=self.compare_anchor.take() {
                            if other!=e.id { dest=Some(Jump::CompareExperiments(vec![other,e.id.clone()])); }
                        } else if ui.input(|i|i.modifiers.command) && db.experiments.len()>1 {
                            self.compare_anchor=Some(e.id.clone());
                        } else {
                            dest=Some(Jump::ExperimentResults(e.id.clone()));
                        }
                    }
                    let hover=ui.rect_contains_pointer(r);
                    if !item.children.is_empty() && ui.interact(span(r,0.,30.),ui.scope_id().with("expand"),Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand).on_hover_text("展开或收起结果指标").clicked(){
                        open=!open;
                        self.set_branch_open(&key,open,false);
                    }
                    let summary=if !self.show_purpose {
                        e.result.iter().map(|b|b.text.trim()).find(|t|!t.is_empty()).unwrap_or(if counts.evals>0 {"已有评测，点击查看结果"}else{"尚无结果"})
                    }else{e.purpose.trim()};
                    if ui.is_rect_visible(r) {
                        if open || hover || anchor {
                            ui.painter().rect_filled(r,7,if open || anchor {p.flow_bg}else{p.bg});
                        }
                        if !item.children.is_empty() {
                            ui.painter().text(pos2(r.left()+16.,r.center().y),Align2::CENTER_CENTER,if open {"▾"}else{"▸"},FontId::proportional(16.),p.muted);
                        }
                        cell(ui,span(r,32.,q-14.),&item.title,15.,if open {p.flow}else{p.ink});
                        if r.width()>=710. {
                            cell(ui,span(r,q,count-18.),if summary.is_empty(){"—"}else{summary},13.5,p.muted);
                        }
                        cell(ui,span(r,count,a-4.),&item.children.len().to_string(),14.,p.muted);
                        if (hover || anchor) && db.experiments.len()>1 && slot(ui,span(r,a,a+62.),"compare")
                        .add(egui::Button::new(theme::text(if anchor {"取消"}else{"对比"},13.).color(p.flow).strong()).corner_radius(6).min_size(vec2(52.,26.)))
                        .on_hover_text("创建比较卡，继续拖入其他实验").clicked(){
                            if let Some(other)=self.compare_anchor.take(){
                                if other!=e.id {dest=Some(Jump::CompareExperiments(vec![other,e.id.clone()]));}
                            }else{dest=Some(Jump::CompareExperiments(vec![e.id.clone()]));}
                        }
                        slot(ui,span(r,a+62.,r.width()),"more").menu_button("···",|ui|more(ui,&e.id,&mut dest))
                            .response.on_hover_text("实验详情、编辑记录和关联运行");
                        button.context_menu(|ui|more(ui,&e.id,&mut dest));
                        button.on_hover_text(format!(
                            "{}\n{}\n单击看结果，{} 单击选为比较起点，右键查看更多",
                            item.title,
                            summary,
                            theme::CMD_KEY
                        ));
                    }
                    if let Some(target)=dest{self.compare_anchor=None;self.context=Some(e.id.clone());*jump=Some(target);}
                    if open {
                        Self::metric_rows(ui,item,jump);
                    }
                    let edge=ui.cursor().top();
                    ui.painter().hline(r.x_range(),edge,Stroke::new(1.,p.line));
                });
            }
            for orphan in tree.iter().filter(|row|row.experiment.is_none()) {
                self.render(ui,orphan,"Experiments",0,None,jump,searching,None);
            }
            ui.add_space(6.);
        });
            });
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn evidence_routes_do_not_infer_a_comparison_or_a_training_state(){
        let c=Counts::default();
        assert!(c.accepts(Filter::NoRuns));
        assert!(!c.accepts(Filter::Measured));
        let c=Counts{runs:1,evals:1,comparisons:0};
        assert!(c.accepts(Filter::NeedsComparison));
        assert!(c.accepts(Filter::Measured));
        assert!(!c.accepts(Filter::Compared));
    }
}
