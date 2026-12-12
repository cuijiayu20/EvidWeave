//! The same analyses feed both views. Never calculate a difference from
//! formatted numbers, and never combine evaluations from distinct comparisons.
use super::*;
use crate::views::{experiment_scope::record_title,project_tree::desk::{cell,span}};
use egui::Sense;

use crate::views::comparisons::precise_value as precise;
fn short_side(db:&Db,ids:&[&str],all:&[&Run])->String{
    if let [id]=ids {
        if let Some(r)=db.runs.get(*id) {
            if let Some(name)=record_title(r) {
                if all.iter().all(|other|other.id==r.id||record_title(other)!=Some(name)){return name.into();}
            }
        }
    }
    side_name(db,ids,all)
}

pub(super) fn render(ui:&mut Ui,db:&Db,groups:&Groups<'_>,mixed:bool,jump:&mut Option<JumpTarget>){
    let p=Palette::from_ui(ui);
    let mut rows=groups.iter().flat_map(|(g,rs)|rs.iter().map(move|r|(g,r))).collect::<Vec<_>>();
    rows.sort_by_key(|(_,r)|(r.cmp.created_at,&r.cmp.id));
    if rows.is_empty(){return;}
    ui.scope(|ui|{
        ui.spacing_mut().item_spacing.y=0.;
        let w=ui.available_width();
        let wide=w>=810.;
        let (h,_)=ui.allocate_exact_size(vec2(w,32.),Sense::hover());
        ui.painter().rect_filled(h,6,p.bg);
        let delta=w-if wide {149.}else{129.};
        let right=delta-if wide {110.}else{86.};
        let left=right-if wide {110.}else{86.};
        let metric=if wide {left*0.65}else{left};
        for (x,label) in [(12.,"比较条件"),(left,"参照值"),(right,"比较值"),(delta,"差值")] {
            cell(ui,span(h,x,(x+110.).min(w)),label,13.,p.muted);
        }
        if wide{cell(ui,span(h,metric,left),"指标",13.,p.muted);}
        for (g,row) in rows {
            let (Some(l),Some(r),Some(d))=(row.result.left_mean,row.result.right_mean,row.result.delta) else{continue;};
            let (rect,resp)=ui.allocate_exact_size(vec2(w,if wide {47.}else{63.}),Sense::click());
            if !ui.is_rect_visible(rect){continue;}
            if resp.hovered(){ui.painter().rect_filled(rect,4,p.flow_bg);}
            let all=g.left.iter().chain(&g.right).filter_map(|id|db.runs.get(*id)).collect::<Vec<_>>();
            let a=short_side(db,&g.left,&all);
            let b=short_side(db,&g.right,&all);
            let label=metric_label(g.metric);
            let mut top=rect;
            top.max.y=rect.top()+25.;
            let mut bottom=rect;
            bottom.min.y=rect.top()+22.;
            bottom.max.y=rect.top()+43.;
            let origin=if mixed {attribution(db,row.cmp).unwrap_or("")}else{""};
            let title=if !origin.is_empty(){format!("{origin} · {}",row.cmp.title)}else{row.cmp.title.clone()};
            cell(ui,span(top,12.,metric-10.),&title,14.,p.ink);
            cell(ui,span(bottom,12.,metric-10.),&format!("{a}  →  {b}"),12.,p.muted);
            let direction=match g.direction{"higher"=>"越高越好","lower"=>"越低越好",_=>""};
            if wide {
                cell(ui,span(top,metric,left-6.),label,13.5,p.ink);
                cell(ui,span(bottom,metric,left-6.),&format!("{} 个样本  {direction}",row.n),12.,p.muted);
            }else{
                let mut sub=rect;
                sub.min.y+=41.;
                cell(ui,span(sub,12.,left-5.),&format!("{label}   {} 个样本",row.n),12.,p.muted);
            }
            let color=match (g.direction,d) {
                (_,0.)=>p.muted,
                ("higher",d) if d>0.=>if ui.visuals().dark_mode{p.ok}else{Color32::from_rgb(0,112,85)},
                ("lower",d) if d<0.=>if ui.visuals().dark_mode{p.ok}else{Color32::from_rgb(0,112,85)},
                ("higher"|"lower",_)=>if ui.visuals().dark_mode{p.bad}else{Color32::from_rgb(185,54,67)},
                _=>p.ink,
            };
            let diff=if d==0.{"持平".into()}else if row.result.delta_unit=="个百分点" && d.abs()>=0.00005{
                format!("{d:+.4} 个百分点")
            }else{delta_label(d,&row.result.delta_unit,false)};
            cell(ui,span(rect,left,right-3.),&precise(l,g.unit),14.,p.ink);
            cell(ui,span(rect,right,delta-3.),&precise(r,g.unit),14.,p.ink);
            cell(ui,span(rect,delta,w-3.),&diff,13.5,color);
            ui.painter().hline(rect.x_range(),rect.bottom(),Stroke::new(1.,p.line));
            if resp.clicked(){*jump=Some(JumpTarget::Comparison(row.cmp.id.clone()));}
            resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui|{
                ui.set_max_width(430.);
                ui.strong(&row.cmp.title);
                ui.label(format!("参照  {}   {}",side_name(db,&g.left,&all),precise(l,g.unit)));
                ui.label(format!("比较  {}   {}",side_name(db,&g.right,&all),precise(r,g.unit)));
                ui.label(format!("{label}   {diff}   {direction}"));
                ui.label(&row.cmp.coverage);
                if !row.cmp.other_changes.trim().is_empty(){ui.label(&row.cmp.other_changes);}
                ui.weak("点击打开原始比较");
            });
        }
    });
}
#[cfg(test)]
mod tests{
    #[test]
    fn percent_and_fraction_keep_sub_hundredth_differences(){
        assert_eq!(super::precise(0.700404,"fraction"),"70.0404%");
        assert_eq!(super::precise(70.0448,"percent"),"70.0448%");
    }
}
