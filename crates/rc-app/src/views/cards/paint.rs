use super::*;
use crate::views::project_tree::desk::cell;
use egui::Color32;

pub(super) fn direction(c: &Comparison) -> &'static str {
    match c.direction.as_str() {
        "higher" => "越高越好",
        "lower" => "越低越好",
        _ => "未指定方向",
    }
}

fn delta(ui: &Ui, c: &Comparison, d: Option<f64>, unit: &str, p: &Palette) -> (String, Color32) {
    let Some(d) = d else { return ("暂不可比".into(), p.muted); };
    let color = match (c.direction.as_str(), d) {
        (_, 0.) => p.muted,
        ("higher", d) if d > 0. => if ui.visuals().dark_mode { p.ok } else { Color32::from_rgb(0,109,78) },
        ("lower", d) if d < 0. => if ui.visuals().dark_mode { p.ok } else { Color32::from_rgb(0,109,78) },
        ("higher" | "lower", _) => if ui.visuals().dark_mode { p.bad } else { Color32::from_rgb(180,51,64) },
        _ => p.ink,
    };
    (difference(d,unit), color)
}

pub(super) fn card(ui: &Ui, db: &Db, card: &Card, rect: Rect, p: &Palette) {
    let r = rect.shrink(15.);
    let w = r.width();
    let row = |y: f32, x: f32, end: f32| Rect::from_min_max(
        r.min + vec2(x,y-10.), r.min + vec2(end,y+10.)
    );
    cell(ui, row(9.,0.,w), &card.title(db), 16., p.ink);
    match card {
        Card::Metric(id) => {
            let c = &db.comparisons[id];
            let a = c.analyze(db);
            let label = c.left.first().and_then(|v|db.find_eval(v))
                .map(|(_,e)|{
                    let condition=results::condition(db,e);
                    let prefix=if c.title.trim()==condition {results::samples(e.sample_count)} else {condition};
                    format!("{prefix}   ·   {}",direction(c))
                })
                .unwrap_or_else(||"缺少评测记录".into());
            cell(ui, row(34.,0.,w), &label, 12.5, p.muted);
            let (diff, color) = delta(ui,c,a.delta,&a.delta_unit,p);
            for (y,ids,name,value) in [(59.,&c.left,"参照",a.left_mean),(84.,&c.right,"实测",a.right_mean)] {
                cell(ui,row(y,0.,35.),name,12.,p.muted);
                cell(ui,row(y,37.,w-90.),&results::side_title(db,ids),13.,p.ink);
                cell(ui,row(y,w-86.,w+4.),&value.map(|v|precise_value(v,&c.unit)).unwrap_or_else(||"—".into()),14.,p.ink);
            }
            cell(ui,row(111.,0.,85.),"相对参照",12.,p.muted);
            cell(ui,row(111.,(w-148.).max(64.),w+4.),&diff,14.,color);
        }
        Card::Run(id) => {
            let run = &db.runs[id];
            cell(ui, row(34.,0.,w), &version_title(db,&run.version_id), 13., p.muted);
            cell(ui, row(68.,0.,w), &format!("{} 条评测   ·   {} 项训练指标",run.evals.len(),run.metrics.len()),15.,p.ink);
            cell(ui, row(91.,0.,w), &super::super::experiment_scope::seed_label(run),13.,p.muted);
        }
        Card::Evaluation(r,id) => {
            let run=&db.runs[r];
            if let Some(ev)=run.evals.iter().find(|e| e.eval_id==*id){
                cell(ui,row(35.,0.,w),&results::short_run(db,run),13.,p.muted);
                cell(ui,row(67.,0.,w),&results::raw_value(db,ev),19.,p.ink);
                cell(ui,row(93.,0.,w),&results::samples(ev.sample_count),12.,p.muted);
            }
        }
    }
}
