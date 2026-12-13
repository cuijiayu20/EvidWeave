//! Compare measured outcomes, not the improvements against two unrelated baselines.
//! A shared, validated reference can connect two saved comparisons. Identical
//! counts, titles or model IDs alone never establish common sample coverage.
use super::*;
use crate::views::project_tree::desk::cell;
use egui::{ComboBox,FontId,UiBuilder};

#[derive(Clone)]
struct Outcome {
    key:Card,
    name:String,
    condition:String,
    side:String,
    context:String,
    value:Option<f64>,
    unit:String,
    reference:BTreeSet<Id>,
    measured:BTreeSet<Id>,
    direction:String,
}

fn context(db:&Db,ev:&rc_core::EvalRecord)->String {
    let name=db.datasets.get(&ev.dataset_id).map_or(&ev.dataset_id,|ds|&ds.name);
    format!("{}   ·   {}   ·   {}",name,ev.protocol,results::samples(ev.sample_count))
}

fn saved(db:&Db,c:&Comparison)->Option<Outcome>{
    let (_,ev)=c.right.first().and_then(|e|db.find_eval(e))?;
    let a=c.analyze(db);
    a.delta?;
    Some(Outcome{
        key:Card::Metric(c.id.clone()),name:c.title.clone(),
        condition:results::condition(db,ev),side:results::side_title(db,&c.right),
        context:context(db,ev),value:a.right_mean,unit:c.unit.clone(),
        reference:c.left.iter().cloned().collect(),
        measured:c.right.iter().cloned().collect(),direction:c.direction.clone(),
    })
}

#[cfg(test)]
fn outcomes(db:&Db,id:&str)->Vec<Outcome>{scoped_outcomes(db,id,None)}

fn scoped_outcomes(db:&Db,id:&str,version:Option<&str>)->Vec<Outcome>{
    let mut options=Vec::new();
    let mut covered=BTreeSet::new();
    for c in metrics(db,id,version) {
        if version.is_some_and(|v| !c.right.iter().all(|i|rc_core::card_library::relations::owns_eval(db,v,id,i))) {continue;}
        if let Some(row)=saved(db,c) {
            if c.right.len()==1 {covered.insert(c.right[0].clone());}
            options.push(row);
        }
    }
    // Uncompared experiments can be read and placed on the same canvas too.
    for r in rc_core::card_library::relations::comparison_runs(db,id,version){
        for ev in &r.evals{
            if covered.contains(&ev.eval_id){continue;}
            let side=results::short_run(db,r);
            let condition=results::condition(db,ev);
            options.push(Outcome{
                key:Card::Evaluation(r.id.clone(),ev.eval_id.clone()),
                name:format!("{condition} · {side}"),side,condition,context:context(db,ev),
                value:ev.value.is_finite().then_some(ev.value),
                unit:results::raw_unit(db,ev).unwrap_or_default().into(),reference:BTreeSet::new(),
                measured:BTreeSet::from([ev.eval_id.clone()]),direction:String::new(),
            });
        }
    }
    options
}

#[derive(Debug,PartialEq)]
enum Match {
    Difference(f64,String),
    Shared,
    Separate(&'static str),
}

fn compare(a:&Outcome,b:&Outcome)->Match{
    use Match::*;
    if a.measured==b.measured { return Shared; }
    if !a.measured.is_disjoint(&b.measured){return Separate("两组结果共用了部分评测");}
    if a.reference.is_empty() || b.reference.is_empty(){return Separate("原始评测尚未确认共同样本范围");}
    if a.condition!=b.condition {return Separate("指标或测试范围不同");}
    if a.unit.is_empty() || a.unit!=b.unit {return Separate("结果单位缺失或不同");}
    if a.reference!=b.reference{return Separate("两项结果没有共同的参照评测");}
    let (Some(x),Some(y))=(a.value,b.value) else {return Separate("缺少有效实测值")};
    let d=(y-x)*if a.unit=="fraction"{100.}else{1.};
    if !d.is_finite(){return Separate("差值超出显示范围");}
    Difference(d,if matches!(a.unit.as_str(),"fraction"|"percent"){"个百分点".into()}else{a.unit.clone()})
}

fn difference_label(d:f64,unit:&str)->String{
    if d==0. { return "A 和 B 的实测值相同".into(); }
    let word=if d>0. {"高"}else{"低"};
    let amount=difference(d.abs(),unit);
    format!("B 比 A {word} {}",amount.trim_start_matches('+'))
}

// Suggest experiments based on the selected measurement, in project order.
// Never recommend an experiment just because it reused the same data.
fn suggestions(db:&Db,source:&Outcome)->BTreeSet<Id>{
    let mut ids=BTreeSet::new();
    if source.reference.is_empty(){return ids;}
    for c in db.comparisons.values() {
        if c.left.len()!=source.reference.len() || !c.left.iter().all(|id|source.reference.contains(id)){continue;}
        if saved(db,c).is_some_and(|row|matches!(compare(source,&row),Match::Difference(..))){
            ids.extend(owners(db,c));
        }
    }
    ids
}

#[derive(Default)]
struct Slot {
    experiment:Option<Id>,
    version:Option<Id>,
    choice:Option<Card>,
    manual:bool,
    query:String,
    result_query:String,
}

impl Slot{
    fn index(&self,options:&[Outcome])->Option<usize>{
        self.choice.as_ref().and_then(|key|options.iter().position(|o|&o.key==key))
    }
}

// A manual choice is sticky. Prefer the first compatible documented pair in
// record order. Never choose a pair on the basis of the size of its effect.
fn align(slots:&mut[Slot],data:&[Vec<Outcome>]){
    for (slot,rows) in slots.iter_mut().zip(data){
        if slot.index(rows).is_none(){slot.choice=rows.first().map(|r|r.key.clone());slot.manual=false;}
    }
    let [a,b,..]=slots else{return};
    if a.manual && b.manual {return;}
    let ai=a.index(&data[0]);let bi=b.index(&data[1]);
    let mut fallback=None;
    // Do not cross-join two large lists of raw evaluations.
    let mut raw=std::collections::BTreeMap::new();
    for (j,y) in data[1].iter().enumerate(){
        if !b.manual || Some(j)==bi {raw.entry((&y.condition,&y.unit,&y.context)).or_insert(j);}
    }
    for (i,x) in data[0].iter().enumerate(){
        if a.manual && Some(i)!=ai{continue;}
        if fallback.is_none(){
            if let Some(j)=raw.get(&(&x.condition,&x.unit,&x.context)){fallback=Some((i,*j));}
        }
        if x.reference.is_empty(){continue;}
        for (j,y) in data[1].iter().take_while(|o|!o.reference.is_empty()).enumerate(){
            if b.manual && Some(j)!=bi{continue;}
            if matches!(compare(x,y),Match::Difference(..)){
                a.choice=Some(x.key.clone());b.choice=Some(y.key.clone());return;
            }
        }
    }
    if let Some((i,j))=fallback {
        a.choice=Some(data[0][i].key.clone());b.choice=Some(data[1][j].key.clone());
    }
}

#[derive(Default)]
pub(super) struct Canvas {
    slots:Vec<Slot>,
    selected:Option<Id>,
    deeper:Option<Id>,
    metric:Option<String>,
    results:Results,
    drag:Option<usize>,
}
#[derive(Default)]
enum Action {
    #[default] None,
    Select(usize,Id),
    Measure(usize,Card),
    Enter(Id),
    Swap(usize,usize),
    Remove(usize),
    Add,
    Align,
}

fn search(ui:&mut Ui,query:&mut String,hint:&str,n:usize)->String{
    if n>8{
        ui.add(egui::TextEdit::singleline(query).hint_text(hint).desired_width(f32::INFINITY));
    }else{query.clear();}
    query.trim().to_lowercase()
}

impl Canvas{
    pub(super) fn new(db:&Db,ids:&[Id])->Self{
        let mut seen=BTreeSet::new();
        let mut slots=ids.iter().filter(|id|db.experiments.contains_key(*id)&&seen.insert(*id))
            .map(|id|Slot{experiment:Some(id.clone()),..Default::default()}).collect::<Vec<_>>();
        slots.resize_with(slots.len().max(2),Slot::default);
        Self{slots,..Default::default()}
    }

    pub(super) fn scope(&mut self,eid:&str,version:&str){
        if let Some(slot)=self.slots.iter_mut().find(|s|s.experiment.as_deref()==Some(eid)){
            slot.version=Some(version.into());
        }
    }

    fn enter(&mut self,id:Id){
        self.deeper=Some(id);
        self.metric=None;
        self.results=Results::default();
    }

    fn draw_slot(&mut self,ui:&mut Ui,db:&Db,rect:Rect,i:usize,options:&[Outcome],peer:Option<&Outcome>,action:&mut Action){
        let p=Palette::from_ui(ui);
        let selected=self.slots.iter().filter_map(|s|s.experiment.clone()).collect::<BTreeSet<_>>();
        let can_remove=self.slots.len()>2;
        let slot=&mut self.slots[i];
        let id=slot.experiment.as_deref();
        let mark=match i{0=>"A".to_owned(),1=>"B".to_owned(),_=>format!("{}",i+1)};
        let hot=Rect::from_min_max(rect.min+vec2(4.,102.),rect.max-vec2(4.,4.));
        let hit=ui.interact(hot,ui.scope_id().with(("outcome",i)),if id.is_some(){Sense::click_and_drag()}else{Sense::hover()})
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.drag_started(){self.drag=Some(i);}
        let drop=self.drag.is_some_and(|j|j!=i)&&ui.input(|s|s.pointer.interact_pos().is_some_and(|pos|rect.contains(pos)));
        if drop && ui.input(|s|s.pointer.any_released()){*action=Action::Swap(self.drag.unwrap(),i);}
        let r=crate::views::graph_canvas::paint_interactive_card(ui.painter(),rect,1.,drop || (id.is_some() && id==self.selected.as_deref()),
            hit.hovered()&&id.is_some(),hit.dragged(),&p).shrink(16.);
        let mut controls=ui.new_child(UiBuilder::new().id_salt(("select",i)).max_rect(r));
        controls.spacing_mut().item_spacing.y=8.;
        controls.spacing_mut().button_padding=vec2(8.,6.);
        controls.horizontal(|ui|{
            crate::views::badge(ui,&mark,p.flow,p.flow_bg);
            let w=(ui.available_width()-2.).max(80.);
            let name=id.map(|e|experiment_name(db,e)).unwrap_or_else(||"选择实验…".to_owned());
            ComboBox::from_id_salt("experiment").width(w).truncate().height(285.)
                .selected_text(theme::text(&name,16.).strong()).show_ui(ui,|ui|{
                    ui.set_width(w);
                    let q=search(ui,&mut slot.query,"按名称搜索实验",db.experiments.len());
                    let mut rows=db.experiments.values().collect::<Vec<_>>();
                    rows.sort_by_key(|e|(e.seq,&e.id));
                    let mut found=false;
                    for e in rows {
                        if selected.contains(&e.id) && id!=Some(&e.id){continue;}
                        let name=experiment_name(db,&e.id);
                        if !name.to_lowercase().contains(&q){continue;}
                        found=true;
                        if ui.selectable_label(id==Some(&e.id),name).clicked(){
                            *action=Action::Select(i,e.id.clone());ui.close();
                        }
                    }
                    if !found{ui.weak("没有其他匹配的实验");}
                }).response.on_hover_text(name);
        });
        let Some(eid)=id else{
            let region=Rect::from_min_max(r.min+vec2(0.,50.),r.max);
            let mut empty=ui.new_child(UiBuilder::new().id_salt(("empty",i)).max_rect(region));
            empty.vertical_centered(|ui|{
                ui.add_space(26.);
                let suggested=peer.map(|o|suggestions(db,o)).unwrap_or_default();
                let mut exps=db.experiments.values().filter(|e|!selected.contains(&e.id) && suggested.contains(&e.id)).collect::<Vec<_>>();
                exps.sort_by_key(|e|(e.seq,&e.id));
                if exps.is_empty(){
                    ui.add_space(47.);
                    ui.weak(if peer.is_some() {"从上方选择另一项实验，可并排查看原值"} else {"从上方下拉框选择实验"});
                }else{
                    ui.weak("以下实验有共同参照，可直接比较");
                    ui.add_space(8.);
                    for e in exps.into_iter().take(3){
                        let text=experiment_name(db,&e.id);
                        if ui.add(egui::Button::new(&text).truncate().min_size(vec2(r.width()-22.,32.))).on_hover_text(text).clicked(){
                            *action=Action::Select(i,e.id.clone());
                        }
                        ui.add_space(3.);
                    }
                }
            });
            return;
        };
        let current=slot.index(options).map(|index|&options[index]);
        let w=r.width();
        let line=|y:f32,h:f32|Rect::from_min_size(r.min+vec2(0.,y),vec2(w,h));
        if let Some(row)=current{
            controls.horizontal(|ui|{
                ui.weak("结果");
                let width=(ui.available_width()-2.).max(120.);
                ComboBox::from_id_salt("measure").width(width).truncate().height(264.)
                    .selected_text(&row.name).show_ui(ui,|ui|{
                        ui.set_width(width);
                        let q=search(ui,&mut slot.result_query,"搜索指标、切片或运行",options.len());
                        let mut found=false;
                        let mut raw=false;
                        for (n,o) in options.iter().enumerate(){
                            if !format!("{} {} {} {}",o.name,o.condition,o.side,o.context).to_lowercase().contains(&q){continue;}
                            if !raw && matches!(o.key,Card::Evaluation(..)){ui.separator();ui.weak("其他原始评测");raw=true;}
                            found=true;
                            let label=format!("{}    {}",o.name,o.value.map(|v|precise_value(v,&o.unit)).unwrap_or_default());
                            if ui.push_id(n,|ui|ui.selectable_label(row.key==o.key,label)
                                .on_hover_text(format!("{}\n{}\n{}",o.condition,o.side,o.context))).inner.clicked(){
                                *action=Action::Measure(i,o.key.clone());ui.close();
                            }
                        }
                        if !found{ui.weak("没有匹配的结果");}
                    }).response.on_hover_text(&row.name);
            });
            cell(ui,line(91.,22.),&row.condition,15.,p.ink);
            let value=row.value.map(|v|precise_value(v,&row.unit)).unwrap_or_else(||"未记录".into());
            cell(ui,line(117.,39.),&value,30.,p.flow);
            cell(ui,line(164.,21.),&row.side,15.,p.ink);
            cell(ui,line(189.,20.),&row.context,12.,p.muted);
        }else{
            cell(ui,line(105.,25.),"还没有数值评测",17.,p.muted);
        }
        let note=results::note(db,eid).unwrap_or("");
        let caption=if note.is_empty(){String::new()}else{format!("实验摘要   {note}")};
        let mut job=egui::text::LayoutJob::simple(caption,FontId::proportional(13.5),p.muted,w);
        job.wrap.max_rows=if current.is_some(){2}else{4};
        job.wrap.break_anywhere=true;
        let galley=ui.painter().layout_job(job);
        ui.painter().galley(r.min+vec2(0.,if current.is_some(){221.}else{150.}),galley,p.muted);
        ui.painter().hline(r.x_range(),r.bottom()-32.,Stroke::new(1.,p.line));
        cell(ui,Rect::from_min_size(r.left_bottom()-vec2(0.,23.),vec2(w,24.)),"查看实验结果 →",14.,p.flow);
        if hit.secondary_clicked(){self.selected=Some(eid.into());}
        hit.context_menu(|menu|{
            if menu.button("查看实验结果").clicked(){*action=Action::Enter(eid.into());menu.close();}
            if let Some(row)=current{
                if let Some(value)=row.value{
                    if menu.button("复制数值").clicked(){
                        menu.ctx().copy_text(precise_value(value,&row.unit));
                        menu.close();
                    }
                }
            }
            if menu.button("交换左右位置").clicked(){
                *action=Action::Swap(i,if i==0 {1}else{i-1});
                menu.close();
            }
            if can_remove && menu.button("移出比较").clicked(){*action=Action::Remove(i);menu.close();}
        });
        if hit.double_clicked() || (hit.clicked() && hit.interact_pointer_pos().is_some_and(|pt|pt.y>r.bottom()-32.)) {
            *action=Action::Enter(eid.into());
        } else if hit.clicked() { self.selected=Some(eid.into()); }
        hit.on_hover_text(format!("{}\n{}\n单击选中，双击查看实验结果，拖动交换位置",experiment_name(db,eid),note));
    }

    fn grid(&mut self,ui:&mut Ui,db:&Db,action:&mut Action){
        let data=self.slots.iter().map(|s|{
            let Some(eid)=&s.experiment else{return Vec::new()};
            scoped_outcomes(db,eid,s.version.as_deref())
        }).collect::<Vec<_>>();
        align(&mut self.slots,&data);
        let current=|i:usize| self.slots[i].index(&data[i]).map(|j|&data[i][j]);
        let p=Palette::from_ui(ui);
        let mut diff="分别选择两项实验，画布会优先对齐可比的结果。".to_owned();
        let mut reason=String::new();
        if let (Some(a),Some(b))=(current(0),current(1)){
            match compare(a,b){
                Match::Difference(d,unit)=>{
                    diff=difference_label(d,&unit);
                    let hint=match (a.direction.as_str(),b.direction.as_str()){
                        ("higher","higher")=>"越高越好",("lower","lower")=>"越低越好",_=>"实测差值",
                    };
                    reason=format!("{}   ·   {hint}   ·   同一参照评测",a.condition);
                }
                Match::Shared=>{diff="两项实验引用了同一份评测".into();reason="不能视作两次独立测量".into();}
                Match::Separate(why)=>{diff="仅并排展示".into();reason=format!("{why}，不计算差值");}
            }
        }else if self.slots[..2].iter().all(|s|s.experiment.is_some()){
            diff="仅并排展示".into();reason="至少有一项实验未记录数值评测".into();
        }
        let peers=[current(1),current(0)];
        let full=ui.available_rect_before_wrap();
        GraphCamera::default().draw_background(ui.painter(),full,&p);
        let mut over_card=false;
        ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
            let total=ui.available_width();
            let width=(total-48.)/2.;
            let count=self.slots.len();
            let start=ui.cursor().min;
            ui.allocate_space(vec2(total,16.+count.div_ceil(2) as f32*356.+76.));
            for (i,options) in data.iter().enumerate(){
                let x=16.+(i%2) as f32*(width+16.);
                let y=14.+(i/2) as f32*356.+if i>=2{76.}else{0.};
                let rect=Rect::from_min_size(start+vec2(x,y),vec2(width,340.));
                over_card |= ui.input(|s|s.pointer.interact_pos().is_some_and(|p|rect.contains(p)));
                if ui.is_rect_visible(rect){self.draw_slot(ui,db,rect,i,options,peers.get(i).copied().flatten(),action);}
            }
            let footer=Rect::from_min_size(start+vec2(16.,370.),vec2(total-32.,60.));
            ui.painter().rect_filled(footer,10,p.flow_bg);
            let mut left=footer.shrink(16.);
            if !reason.is_empty(){left.set_width(274.);}
            cell(ui,left,&diff,if reason.is_empty(){14.}else{17.},p.flow);
            if !reason.is_empty(){
                let mut right=footer.shrink(16.);right.min.x=left.right()+14.;
                cell(ui,right,&reason,14.,p.ink);
            }
        });
        if ui.input(|s|!s.pointer.any_down()){self.drag=None;}
        if !over_card && ui.rect_contains_pointer(full) && ui.input(|s|s.pointer.primary_clicked()){
            self.selected=None;
        }
    }

    pub(super) fn show(&mut self,ctx:&Context,store:&Store,db:&Db,root:&Path,windows:&mut ComparisonWindows)
        ->(bool,Option<(Option<Id>,Jump)>){
        for slot in &mut self.slots{
            if slot.experiment.as_ref().is_some_and(|e|!db.experiments.contains_key(e)){*slot=Slot::default();}
        }
        if !self.slots.iter().any(|s|s.experiment==self.selected) {self.selected=None;}
        let mut close=false;
        let mut go=None;
        let mut action=Action::None;
        let key=egui::Id::unique("experiment_canvas");
        let modal=theme::modal(ctx,key).area(egui::Modal::default_area(key).fade_in(false)).show(ctx,|ui|{
            let size=ctx.content_rect().size();
            ui.set_width((size.x-90.).min(1160.));
            ui.set_height((size.y-94.).min(if self.deeper.is_some()||self.slots.len()>2{744.}else{502.}));
            ui.horizontal(|ui|{
                if self.deeper.is_some(){
                    if ui.button("← 返回指标明细").clicked(){self.deeper=None;}
                }else{ui.heading("指标明细");}
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    if ui.button("关闭").clicked(){close=true;}
                    ui.menu_button("关联记录 ▾",|ui|{
                        let id = self.deeper.as_ref().or(self.selected.as_ref());
                        let result = if let Some(id) = &self.deeper {
                            self.results.records(ui,db,id)
                        } else {
                            use crate::views::tree_focus::{Relations,RelationsUi};
                            use crate::views::reasoning::model::Graph;
                            let (ids,title) = if let Some(e) = id {
                                (vec![e.clone()],format!("所选卡片 · {}",experiment_name(db,e)))
                            } else {
                                (self.slots.iter().filter_map(|s|s.experiment.clone()).collect(),"整个画布 · 实验比较".into())
                            };
                            if let Some((eid,vid))=id.and_then(|e|self.slots.iter().find(|s|s.experiment.as_ref()==Some(e))
                                .and_then(|s|s.version.as_ref().map(|v|(e,v)))) {
                                let runs=results::runs(db,eid,Some(vid)).iter().map(|r|r.id.clone()).collect::<Vec<_>>();
                                Relations::result_menu(db,&runs,Some(eid),Some(vid)).scoped(ui,db,&title)
                            }else{
                                Relations::research_cards(db,&Graph::build(db),&ids).scoped(ui,db,&title)
                            }
                        };
                        if let Some(j)=result {go=Some((id.cloned(),j));ui.close();}
                    });
                    if self.deeper.is_some(){return;}
                    ui.menu_button("画布 ▾",|ui|{
                        if ui.button("交换 A 和 B").clicked(){action=Action::Swap(0,1);ui.close();}
                        if ui.button("重新对齐结果").clicked(){action=Action::Align;ui.close();}
                        if self.slots.len()<db.experiments.len() && ui.button("添加实验卡片").clicked(){action=Action::Add;ui.close();}
                        if self.slots.len()>2{
                            ui.menu_button("移除卡片",|ui|{
                                for (i,slot) in self.slots.iter().enumerate(){
                                    let name=slot.experiment.as_deref().map(|e|experiment_name(db,e)).unwrap_or_else(||format!("空卡片 {}",i+1));
                                    if ui.button(name).clicked(){action=Action::Remove(i);ui.close();}
                                }
                            });
                        }
                        let ids=self.slots.iter().filter_map(|s|s.experiment.clone()).collect::<Vec<_>>();
                        if !ids.is_empty() && ui.button("在独立窗口打开").clicked(){
                            windows.open_experiments(db,&ids);close=true;ui.close();
                        }
                    });
                });
            });
            ui.separator();
            if let Some(id)=&self.deeper{
                let version=self.slots.iter().find(|s|s.experiment.as_ref()==Some(id)).and_then(|s|s.version.as_deref());
                if let Some(j)=self.results.show(ui,store,db,root,version,id,&mut self.metric,true) {
                    go=Some((Some(id.clone()),j));
                }
            }else {self.grid(ui,db,&mut action);}
        });
        if modal.should_close(){
            if self.deeper.is_none(){close=true;}
            else if !self.results.back(){self.deeper=None;}
            ctx.request_repaint();
        }
        match action{
            Action::Select(i,e)=>{if self.slots[i].experiment.as_ref()!=Some(&e) {
                self.selected=None;self.slots[i]=Slot{experiment:Some(e),..Default::default()};
            }}
            Action::Measure(i,key)=>{let slot=&mut self.slots[i];self.selected=slot.experiment.clone();slot.choice=Some(key);slot.manual=true;slot.result_query.clear();}
            Action::Enter(id)=>self.enter(id),
            Action::Swap(a,b)=>self.slots.swap(a,b),
            Action::Add=>self.slots.push(Slot::default()),
            Action::Remove(i)=>{self.slots.remove(i);}
            Action::Align=>{for s in &mut self.slots{s.manual=false;s.choice=None;}}
            Action::None=>return (close,go),
        }
        ctx.request_repaint();
        (close,go)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn sample()->Db{
        let dir=tempfile::tempdir().unwrap();
        let (space,_)=Store::init_space(dir.path(),"实验结果").unwrap();
        rc_core::workspace::create_demo(&space).unwrap().1
    }
    #[test]
    fn only_validated_results_with_shared_reference_have_a_difference(){
        let db=sample();
        let mut a=outcomes(&db,"exp_distinguish").into_iter().find(|o|o.key.id()=="cmp_budget").unwrap();
        let mut b=a.clone();
        assert_eq!(compare(&a,&b),Match::Shared);
        b.measured=BTreeSet::from(["other".into()]);
        a.value=Some(0.4);b.value=Some(0.5);
        assert!(matches!(compare(&a,&b),Match::Difference(d,u) if (d-10.).abs()<1e-8 && u=="个百分点"));
        assert!(matches!(compare(&b,&a),Match::Difference(d,_) if (d+10.).abs()<1e-8));
        b.unit="percent".into();
        assert!(matches!(compare(&a,&b),Match::Separate(_)));
        b.unit=a.unit.clone();b.reference=BTreeSet::from(["different".into()]);
        assert!(matches!(compare(&a,&b),Match::Separate(_)));
        b.reference.clear();
        assert!(matches!(compare(&a,&b),Match::Separate(_)));
    }
    #[test]
    fn suggested_pairs_have_evidence_and_the_label_uses_the_right_sign(){
        let mut db=sample();
        let a=saved(&db,&db.comparisons["cmp_budget"]).unwrap();
        let b=saved(&db,&db.comparisons["cmp_full"]).unwrap();
        assert!(matches!(compare(&a,&b),Match::Difference(..)));
        let before=suggestions(&db,&a);
        let owners=db.comparisons["cmp_full"].experiment_ids(&db);
        assert!(!owners.is_empty() && owners.iter().all(|e|before.contains(e)));
        db.comparisons.get_mut("cmp_full").unwrap().coverage.clear();
        assert!(saved(&db,&db.comparisons["cmp_full"]).is_none());
        assert_eq!(difference_label(-0.0482,"个百分点"),"B 比 A 低 0.0482 个百分点");
        assert_eq!(difference_label(0.0482,"个百分点"),"B 比 A 高 0.0482 个百分点");
        assert_eq!(difference_label(0.0,"次"),"A 和 B 的实测值相同");
    }
    #[test]
    fn manual_selection_and_raw_results_survive_without_saved_comparisons(){
        let mut db=sample();
        db.comparisons.clear();
        let data=[outcomes(&db,"exp_verify"),outcomes(&db,"exp_distinguish")];
        assert!(!data[0].is_empty() && !data[1].is_empty());
        let mut slots=vec![Slot::default(),Slot::default()];
        let key=data[0].last().unwrap().key.clone();
        slots[0].choice=Some(key.clone());slots[0].manual=true;
        align(&mut slots,&data);
        assert_eq!(slots[0].choice,Some(key));
        assert!(data.iter().flatten().all(|o|o.reference.is_empty()));
    }
}
