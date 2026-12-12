//! A component always belongs to the selected version's snapshot. Sharing
//! lineage across versions does not make the corresponding measurements equal.
use super::*;
use rc_core::{BaselineComponent as Part, StructureSnapshot as Snapshot,ImplTarget,FieldStatus};
use crate::views::source_code;

#[derive(Default)]
pub(super) struct Catalog {
    pub(super) version:Option<Id>,
    pub(super) part:Option<Id>,
    pub(super) reveal:bool,
}
fn ordered(s:&Snapshot)->Vec<(usize,&Part)>{
    let mut seen=BTreeSet::new();
    let mut list=Vec::new();
    let mut stack:Vec<_>=s.components.iter().rev().filter(|c|c.parent_lineage_id.is_none()).map(|c|(0,c)).collect();
    while let Some((depth,c))=stack.pop(){
        if !seen.insert(&c.lineage_id){continue;}
        list.push((depth,c));
        stack.extend(s.components.iter().rev().filter(|n|n.parent_lineage_id.as_ref()==Some(&c.lineage_id)).map(|n|(depth+1,n)));
    }
    list.extend(s.components.iter().filter(|c|!seen.contains(&c.lineage_id)).map(|c|(0,c)));
    list
}
fn description(c:&Part)->Option<&str>{
    c.params.get("本版说明").filter(|v|v.status==FieldStatus::Confirmed)
        .and_then(|v|v.value.as_str()).filter(|s|!s.is_empty())
}
fn matches(c:&Part,q:&str)->bool{
    let has=|s:&str|s.to_lowercase().contains(q);
    q.is_empty() || has(&c.title) || has(&tree_names::component_name(&c.title)) || description(c).is_some_and(has)
        || c.code_ref.as_ref().is_some_and(|r|has(&r.symbol)||has(&r.file))
}
fn architecture_target(db:&Db,vid:&str,c:&Part)->Jump{
    Jump::BaselineComponent{baseline_id:db.versions[vid].baseline_id.clone().unwrap_or_default(),
        version_id:vid.into(),lineage_id:Some(c.lineage_id.clone())}
}
fn related<'a>(db:&'a Db,vid:&str,c:&Part)->Vec<&'a rc_core::Experiment>{
    let mut exps=db.experiments.values().filter(|e|{
        db.links.find(&e.id, Role::Investigates,&c.lineage_id).is_some()
            && (db.links.runs_of(&e.id).any(|(rid,_)|db.runs.get(rid).is_some_and(|r|r.version_id==vid))
                || db.links.find(&e.id,Role::Plans,vid).is_some())
    }).collect::<Vec<_>>();
    exps.sort_by_key(|e|e.seq);
    exps
}
impl Catalog{
    pub(super) fn selector(&mut self,ui:&mut Ui,db:&Db){
        let mut versions=db.versions.values().filter(|v|!evaluation_tools::is_tool(db,&v.id)
            && db.snapshot_of_version(&v.id).is_some_and(|s|!s.components.is_empty())).collect::<Vec<_>>();
        versions.sort_by_key(|v|(&v.baseline_id,v.created_at,&v.id));
        if !versions.iter().any(|v|Some(&v.id)==self.version.as_ref()){
            // A frequently reused reference can have more runs than the model
            // being investigated. Prefer distinct experiments testing a version.
            let mut used=BTreeMap::<&str,(usize,usize)>::new();
            for eid in db.experiments.keys(){
                let mut roles=BTreeMap::<&str,bool>::new();
                for (rid,role) in db.links.runs_of(eid) {
                    if let Some(run)=db.runs.get(rid){
                        *roles.entry(&run.version_id).or_default() |= role==RunRole::Treatment;
                    }
                }
                for (id,tested) in roles {
                    let pair=used.entry(id).or_default();
                    pair.0+=usize::from(tested);
                    pair.1+=1;
                }
            }
            self.version=versions.iter().max_by_key(|v|(used.get(v.id.as_str()).copied().unwrap_or_default(),v.created_at)).map(|v|v.id.clone());
        }
        let Some(id)=self.version.clone() else{return;};
        egui::ComboBox::from_id_salt("component-owner").selected_text(tree_names::version_title(db,&id))
            .width((ui.available_width()-250.).clamp(192.,386.)).truncate().show_ui(ui,|ui|{
                ui.set_max_width(460.);
                for v in versions {ui.selectable_value(&mut self.version,Some(v.id.clone()),tree_names::version_title(db,&v.id));}
            }).response.on_hover_text("选择有实现架构的模型或版本");
        if self.version.as_ref()!=Some(&id){self.reveal=true;}
    }
    pub(super) fn show(&mut self,ui:&mut Ui,db:&Db,query:&mut String,root:Option<&std::path::Path>)->Option<Jump>{
        let Some(vid)=self.version.clone()else{
            ui.weak("还没有登记组件。打开模型的实现架构，添加组件后即可在这里浏览。");return None;
        };
        let s=db.snapshot_of_version(&vid)?;
        let q=query.trim().to_lowercase();
        let rows=ordered(s).into_iter().filter(|(_,c)|matches(c,&q)).collect::<Vec<_>>();
        if rows.is_empty(){
            ui.horizontal(|ui|{
                ui.label("当前版本未找到匹配的组件");
                if ui.button("清空搜索").clicked(){query.clear();}
            });return None;
        }
        if !rows.iter().any(|(_,c)|Some(&c.lineage_id)==self.part.as_ref()){
            let c=rows.iter().enumerate().max_by_key(|(i,(_,c))|
                (related(db,&vid,c).len(),s.components.iter().filter(|k|k.parent_lineage_id.as_ref()==Some(&c.lineage_id)).count(),std::cmp::Reverse(*i))).unwrap().1.1;
            self.part=Some(c.lineage_id.clone());
        }
        let p=Palette::from_ui(ui);
        let w=ui.available_width();
        let mut dest=None;
        let mut pick=None;
        ui.horizontal_top(|ui|{
            let width=(w*0.32).clamp(212.,380.);
            ui.vertical(|ui|{
                ui.set_width(width);
                Frame::new().fill(p.bg).corner_radius(9).inner_margin(10).show(ui,|ui|{
                    ui.set_min_width(ui.available_width());
                    ui.label(theme::text(format!("组件目录    {} / {}",rows.len(),s.components.len()),13.).color(p.muted));
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt(("catalog",&vid,&q)).auto_shrink([false,false]).show(ui,|ui|{
                        ui.spacing_mut().item_spacing.y=1.;
                        for (depth,c) in rows {
                            ui.push_id(&c.lineage_id,|ui|{
                                let level=depth.min(6);
                                let selected=self.part.as_ref()==Some(&c.lineage_id);
                                let (r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),32.),egui::Sense::click());
                                if ui.is_rect_visible(r){
                                    if selected||resp.hovered(){ui.painter().rect_filled(r,5,if selected{p.flow_bg}else{p.panel});}
                                    let inset=12.+level as f32*20.;
                                    if level>0{
                                        let y=r.center().y;
                                        let x=r.left()+inset-12.;
                                        ui.painter().line_segment([pos2(x,r.top()),pos2(x,y)],Stroke::new(1.,p.subtle));
                                        ui.painter().line_segment([pos2(x,y),pos2(x+7.,y)],Stroke::new(1.,p.subtle));
                                    }
                                    super::desk::cell(ui,super::desk::span(r,inset,r.width()-30.),&tree_names::component_name(&c.title),
                                        if level==0{15.}else{14.},if selected{p.flow}else if level==0{p.ink}else{p.muted});
                                    let n=s.components.iter().filter(|k|k.parent_lineage_id.as_ref()==Some(&c.lineage_id)).count();
                                    if n>0 {super::desk::cell(ui,super::desk::span(r,r.width()-26.,r.width()),&n.to_string(),12.,p.muted);}
                                }
                                if resp.clicked(){self.part=Some(c.lineage_id.clone());}
                                if selected && self.reveal{resp.scroll_to_me(Some(egui::Align::Center));self.reveal=false;}
                                resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&c.title);
                            });
                        }
                    });
                });
            });
            ui.add_space(13.);
            ui.vertical(|ui|{
                ui.set_width(ui.available_width().max(145.));
                let Some(c)=s.components.iter().find(|c|Some(&c.lineage_id)==self.part.as_ref())else{return;};
                let lin=&c.lineage_id;
                egui::ScrollArea::vertical().id_salt(("part",&vid,lin)).auto_shrink([false,false]).show(ui,|ui|{
                    ui.add_space(7.);
                    ui.horizontal_wrapped(|ui|{
                        ui.heading(theme::text(tree_names::component_name(&c.title),21.).strong());
                        if ui.button("在实现架构中定位 →").clicked(){dest=Some(architecture_target(db,&vid,c));}
                    });
                    ui.add_space(6.);
                    if let Some(text)=description(c){ui.label(theme::text(text,15.));}
                    if let Some(meta)=db.lineages.get(lin).filter(|m|!m.note.is_empty()){
                        ui.collapsing("跨版本组件备注",|ui|{ui.label(&meta.note);});
                    }
                    let version=vid.as_str();
                    let mappings=db.method_maps.values().flat_map(|m|m.mappings.iter().filter_map(move |link|{
                        if link.version_id!=version||!matches!(&link.target,ImplTarget::Component{lineage_id} if lineage_id==lin){return None}
                        Some((m,m.nodes.iter().find(|n|n.id==link.node_id)?))
                    })).collect::<Vec<_>>();
                    if description(c).is_none(){
                        if let Some((_,n))=mappings.first().filter(|(_,n)|!n.summary.trim().is_empty()){
                            ui.label(format!("方法说明    {}",n.summary));
                        }else{ui.weak("暂无组件说明");}
                    }
                    ui.add_space(12.);
                    ui.separator();
                    let neighbors=|input:bool|s.edges.iter().filter(|e|e.style==rc_core::EdgeStyle::Dataflow)
                        .filter_map(|e|if input&&&e.to_lin==lin{Some(&e.from_lin)}else if !input&&&e.from_lin==lin{Some(&e.to_lin)}else{None})
                        .collect::<BTreeSet<_>>();
                    let inputs=neighbors(true);
                    let outputs=neighbors(false);
                    let mut group=|title:&str,ids:Vec<&Part>|{
                        if ids.is_empty(){return;}
                        ui.add_space(4.);
                        ui.horizontal_wrapped(|ui|{
                            ui.add_sized([86.,25.],egui::Label::new(theme::text(title,13.).color(p.muted)));
                            for n in ids{
                                if ui.button(tree_names::component_name(&n.title)).clicked(){pick=Some(n.lineage_id.clone());}
                            }
                        });
                    };
                    group("所属组件",s.components.iter().filter(|n|Some(&n.lineage_id)==c.parent_lineage_id.as_ref()).collect());
                    group("输入来自",s.components.iter().filter(|n|inputs.contains(&n.lineage_id)).collect());
                    group("输出到",s.components.iter().filter(|n|outputs.contains(&n.lineage_id)).collect());
                    group("子模块",s.components.iter().filter(|n|n.parent_lineage_id.as_ref()==Some(lin)).collect());
                    for (m,n) in mappings{
                        ui.horizontal_wrapped(|ui|{
                            ui.add_sized([86.,25.],egui::Label::new(theme::text("方法流程",13.).color(p.muted)));
                            if ui.link(&n.title).on_hover_text(&m.title).clicked(){
                                dest=Some(Jump::MethodNode{map_id:m.id.clone(),node_id:n.id.clone()});
                            }
                        });
                    }
                    ui.add_space(8.);
                    ui.separator();
                    ui.strong("源码位置");
                    if let Some(code)=&c.code_ref {source_code::show(ui,root,code);}
                    else{ui.weak("此版本没有登记该组件的源码位置");}
                    if c.params.keys().any(|k|k!="本版说明"||description(c).is_none()){
                        ui.collapsing("组件参数",|ui|{
                            for (k,v) in &c.params{
                                if k=="本版说明"&&description(c).is_some(){continue;}
                                let state=match v.status{FieldStatus::Confirmed=>"",FieldStatus::Conflict=>"（有冲突）",FieldStatus::Missing=>"（缺失）",FieldStatus::Unverified=>"（待核对）"};
                                ui.label(format!("{k}{state}   {}",v.value));
                            }
                        });
                    }
                    let exps=related(db,&vid,c);
                    if !exps.is_empty(){
                        ui.add_space(8.);ui.separator();ui.strong("本版本中研究此组件的实验");
                        for e in exps{
                            ui.horizontal_wrapped(|ui|{
                                if ui.link(experiment_name(db,&e.id)).clicked(){dest=Some(Jump::ExperimentResults(e.id.clone()));}
                                if !db.links.runs_of(&e.id).any(|(rid,_)|db.runs.get(rid).is_some_and(|r|r.version_id==vid)){
                                    ui.weak("仅计划");
                                }
                            });
                        }
                    }
                });
            });
        });
        if let Some(lin)=pick{query.clear();self.part=Some(lin);self.reveal=true;ui.ctx().request_repaint();}
        dest
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn catalog_uses_the_chosen_snapshot_and_never_loses_nested_parts(){
        let tmp=tempfile::tempdir().unwrap();
        let (space,_)=rc_core::Store::init_space(tmp.path(),"组件").unwrap();
        let (_,db)=rc_core::workspace::create_demo(&space).unwrap();
        for id in db.versions.keys(){
            let Some(s)=db.snapshot_of_version(id) else{continue};
            let parts=ordered(s);
            assert_eq!(parts.len(),s.components.len());
            for (_,part) in parts {
                assert!(matches(part,&part.title.to_lowercase()));
                assert!(matches!(architecture_target(&db,id,part),Jump::BaselineComponent{version_id,lineage_id:Some(lin),..} if &version_id==id&&lin==part.lineage_id));
            }
        }
    }
}
