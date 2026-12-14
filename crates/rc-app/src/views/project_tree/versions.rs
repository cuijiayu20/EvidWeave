//! Version lineage never expands evidence. In the experiment view only,
//! participant rows can reveal the runs attached to that experiment.
use super::{
    desk::{cell, span},
    *,
};
use egui::{Align2, CursorIcon, FontId, Sense};
impl ProjectTree {
    pub(super) fn version_row(
        &mut self,
        ui: &mut Ui,
        item: &Branch,
        key: &str,
        depth: usize,
        exp: Option<&str>,
        jump: &mut Option<Jump>,
        searching: bool,
        cards: Option<ModelCards<'_>>,
    ) -> Rect {
        let tools = item.tools.as_ref().unwrap();
        let p = Palette::from_ui(ui);
        let model = item.label() == "模型";
        let role = tools.role.as_deref();
        let expandable = !item.children.is_empty();
        let mut open = self.branch_open(key, item, searching);
        let h = if role.is_some() {
            36.
        } else if model {
            44.
        } else {
            38.
        };
        ui.add_space(if model && role.is_none() { 6. } else { 3. });
        let (mut r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        if role.is_none() {
            r.min.x += (24. * (depth + 1) as f32).min(r.width() * 0.22);
        }
        let w = r.width();
        let mut dest = None;
        let mut toggle = false;
        ui.push_id(key, |ui| {
            if !ui.is_rect_visible(r) {
                return;
            }
            let end = w;
            let links = w;
            let start = if role.is_some() {
                160.
            } else if model {
                78.
            } else {
                30.
            };
            let name_end = if role.is_some() {
                (links - 150.).max(start + 110.)
            } else if w > 700. {
                (ui.max_rect().width() * 0.38).min(420.) - (r.left() - ui.max_rect().left())
            } else {
                links
            };
            let title = ui
                .interact(
                    span(r, 26., links),
                    ui.scope_id().with("name"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let card_fill = if title.hovered() { p.flow_bg } else { p.panel };
            let card_stroke = if title.hovered() {
                Stroke::new(1.2, p.flow)
            } else if model && role.is_none() {
                Stroke::new(1.0, p.border_strong)
            } else {
                Stroke::new(1.0, p.line)
            };
            ui.painter()
                .rect(r, 9, card_fill, card_stroke, egui::StrokeKind::Inside);
            if model && role.is_none() {
                let bar = Rect::from_min_size(r.min + vec2(3., 7.), vec2(3.5, r.height() - 14.));
                ui.painter().rect_filled(bar, 2, p.flow);
            }
            if expandable {
                let arrow = span(r, 0., 26.);
                toggle = ui
                    .interact(arrow, ui.scope_id().with("fold"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(if open {
                        "收起"
                    } else if role.is_some() {
                        "展开运行"
                    } else {
                        "展开分支"
                    })
                    .clicked();
                ui.painter().text(
                    arrow.center(),
                    Align2::CENTER_CENTER,
                    if open { "▾" } else { "▸" },
                    FontId::proportional(16.),
                    p.muted,
                );
            }
            if let Some(role) = role {
                cell(ui, span(r, 30., start - 5.), role, 13., p.muted);
            } else if model {
                cell(ui, span(r, 30., start - 5.), "模型", 13., p.flow);
            }
            cell(
                ui,
                span(r, start, name_end - 8.),
                &item.title,
                if model && role.is_none() { 16. } else { 14.5 },
                if title.hovered() { p.flow } else { p.ink },
            );
            let card = cards.zip(item.model_card());
            if let Some((_, id)) = card {
                crate::shell::onboarding::mark_card(ui, r);
                crate::views::graph_canvas::card_click(ui, &title, id);
            } else if title.clicked() {
                dest = item.target.clone();
            }
            let help = match item.target {
                Some(Jump::ModelTree(_)) => "查看模型及版本",
                Some(Jump::VersionMap { .. }) => "打开方法流程，点左下方「实验」切换本版实验",
                Some(Jump::BaselineComponent { .. }) => "打开实现架构",
                _ => "查看版本详情",
            };
            let actions = |ui: &mut Ui, dest: &mut Option<Jump>| {
                if let Some((cards, id)) = card {
                    cards.menu(ui, id);
                }
                tools.menu(ui, dest);
                for (name, action) in &item.actions {
                    if ui.button(name).clicked() {
                        *dest = Some(action.clone());
                        ui.close();
                    }
                }
            };
            title.context_menu(|ui| actions(ui, &mut dest));
            let help = if card.is_some() {
                crate::views::graph_canvas::CARD_HINT
            } else if role.is_none() && !model {
                "单击打开框架 · 右键查看详情或实验"
            } else {
                help
            };
            title.on_hover_text(format!("{}\n{}\n{help}", item.title, tools.change));
            if role.is_some() {
                cell(ui, span(r, name_end, end - 6.), &item.note, 13., p.muted);
            } else {
                if name_end + 20. < links {
                    let brief;
                    let change = if !tools.decisions.is_empty() {
                        brief = format!(
                            "{} 条决策 · {}",
                            tools.decisions.len(),
                            tools.decisions.join("\n")
                        );
                        &brief
                    } else if model {
                        &item.note
                    } else {
                        &tools.change
                    };
                    let col = span(r, name_end, links - 12.);
                    cell(ui, col, change, 13.5, p.muted);
                    if !change.is_empty() {
                        ui.interact(col, ui.scope_id().with("note"), Sense::hover())
                            .on_hover_text(change);
                    }
                }
            }
        });
        if toggle {
            open = !open;
            self.set_branch_open(key, open, searching);
        }
        if let Some(target) = dest {
            self.context = exp.map(str::to_owned);
            *jump = Some(target);
        }
        if open {
            let mut y = r.bottom();
            for child in &item.children {
                let sub = self.render(ui, child, key, depth + 1, exp, jump, searching, cards);
                if sub.left() > r.left() + 16. {
                    connector(ui, r.left() + 13., y, sub, &p);
                }
                y = sub.center().y;
            }
        }
        r
    }
}
