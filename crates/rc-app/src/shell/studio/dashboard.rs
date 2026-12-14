use super::*;
use api::dashboard::Section::*;
impl Desk {
    pub(super) fn home(&mut self, ui: &mut Ui, db: &Db, g: &Library, st: &Studio) {
        let p = Palette::from_ui(ui);
        let o = api::overview(db);
        let config = st.dashboard.clone().unwrap_or_default();
        egui::ScrollArea::vertical()
            .id_salt("project-dashboard")
            .show(ui, |ui| {
                self.daily_start(ui, db, g, &o);
                for (i, block) in config.panels.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        let title = if !block.title.is_empty() {
                            block.title.as_str()
                        } else {
                            match block.kind {
                                Stats => "",
                                Progress => "实验进度",
                                Recent => "最近实验",
                                Pending => "待测与待补测",
                                Observations => "最近观察",
                                Computations => "计算图",
                                Pinned => "置顶卡片",
                                ExternalCards => "外部自定义功能卡",
                            }
                        };
                        if !title.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(text(title, 17.).strong());
                                if block.kind == Recent && link(ui, "全部实验") {
                                    self.action = Some(Go::Mode(Mode::Results));
                                }
                            });
                            ui.add_space(4.);
                        }
                        match block.kind {
                            Stats => {
                                ui.horizontal_wrapped(|ui| {
                                    for (name, count, action) in [
                                        ("模型",o.models,Go::Tree(View::Versions)),
                                        ("实验",o.experiments,Go::Mode(Mode::Results)),
                                        ("观察",o.observations,Go::Page(Page::Phenomena)),
                                        ("研究问题",o.questions,Go::Mode(Mode::Study)),
                                    ] {
                                        if ui.button(text(format!("{name}   {count}"),13.).color(p.muted)).clicked(){self.action=Some(action);}
                                    }
                                });
                            }
                            Progress => {
                                let t=&o.progress;
                                let items=[
                                    ("实验实测",t.complete,o.experiments,"完成的非参考运行有评测，且所有计划版本都有实测"),
                                    ("计划基线",t.covered,t.planned,"按实验分别统计，至少一个计划版本已实测的基线"),
                                    ("对照与消融",t.paired,t.controls,"对照组和实验组均有评测，消融实验还需同方案、同基线的完整与消融版本。仍需研究员检查控制变量。"),
                                    ("已作判定",t.judged,db.hypotheses.len(),"所有关联检验均有人工作出判定的假设，含暂时无法区分"),
                                ];
                                let cols=if ui.available_width()<600. {2} else {4};
                                for chunk in items.chunks(cols) {
                                    ui.columns(cols,|cells|{
                                        for (u,&(name,n,total,help)) in cells.iter_mut().zip(chunk) {
                                            u.horizontal_wrapped(|ui|{
                                                ui.label(text(name,14.).color(p.muted)).on_hover_text(help);
                                                ui.strong(if total==0 {"—".into()}else{format!("{n} / {total}")});
                                            });
                                            let (r,_)=u.allocate_exact_size(vec2(u.available_width(),5.),Sense::hover());
                                            u.painter().rect_filled(r,3,p.track);
                                            if n>0 {u.painter().rect_filled(Rect::from_min_size(r.min,vec2(r.width()*n as f32/total.max(1) as f32,5.)),3,if n==total {p.ok}else{p.flow});}
                                        }
                                    });
                                }
                                ui.add_space(6.);
                                ui.horizontal_wrapped(|ui|{
                                    if link(ui,"打开问题工作台  →"){self.action=Some(Go::Mode(Mode::Study));}
                                    ui.weak(format!("{} 项待补测   ·   {} 个假设未安排检验",o.todo,db.hypotheses.len().saturating_sub(t.tested)));
                                });
                                for (id,missing) in t.missing.iter().take(3) {
                                    ui.horizontal_wrapped(|ui|{
                                        ui.label(text("待补测",13.).color(p.warn));
                                        if link(ui,&db.experiments[id].title){self.action=Some(Go::Open(id.clone()));}
                                        for v in missing {
                                            ui.weak(rc_core::card_library::version_name(db,v));
                                        }
                                    });
                                }
                            }
                            _ => {
                                let ids = block.resolve(db, g, &o);
                                if ids.is_empty() {
                                    if block.kind == Computations {
                                        if link(ui, "新建计算图示例") {
                                            self.action = Some(Go::Edit(
                                                Scene::Mixed,
                                                Edit::ExampleFlow(api::fresh()),
                                            ));
                                        }
                                    } else {
                                        ui.weak(match block.kind {
                                            Pending => "没有待测实验",
                                            Recent => "还没有实验",
                                            _ => "暂无记录",
                                        });
                                    }
                                }
                                if matches!(block.kind, Pinned | Recent | ExternalCards) {
                                    let cols = ((ui.available_width() / 250.) as usize)
                                        .clamp(1, 3)
                                        .min(ids.len().max(1));
                                    for batch in ids.chunks(cols) {
                                        ui.columns(cols, |u| {
                                            for (col, id) in u.iter_mut().zip(batch) {
                                                if let Some(c) = g.find(id) {
                                                    self.tile(col, db, g, c, true);
                                                } else {
                                                    col.weak("卡片已不可用");
                                                }
                                            }
                                        });
                                    }
                                } else {
                                    for id in ids {
                                        if let Some(c) = g.find(&id) {
                                            ui.horizontal(|ui| {
                                                if block.kind == Computations {
                                                    ui.label(text(&c.meta, 12.).color(p.flow));
                                                }
                                                let hit = ui
                                                    .add(
                                                        Button::new(
                                                            text(&c.title, 14.).color(p.ink),
                                                        )
                                                        .frame(false)
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&c.title);
                                                if hit.double_clicked() {
                                                    self.action = Some(Go::Dive(id.clone()));
                                                } else if hit.clicked() {
                                                    self.defer_title(ui, &id);
                                                }
                                                hit.context_menu(|ui| {
                                                            library::records(
                                                        ui,
                                                        db,
                                                        g,
                                                        std::slice::from_ref(&id),
                                                        false,
                                                        &mut self.action,
                                                        &mut self.links_filter,
                                                    );
                                                    card_menu(ui, db, g, c, &mut self.action);
                                                });
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    });
                    ui.add_space(16.);
                }
            });
    }
}
