use super::*;
pub(super) fn curve(painter: &egui::Painter, rect: Rect, values: &[f64], color: Color32) {
    if values.len() < 2 || !rect.is_positive() {
        return;
    }
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut last = None;
    for (i, v) in values.iter().enumerate() {
        let y = if high == low {
            0.5
        } else {
            ((v - low) / (high - low)) as f32
        };
        let pt = pos2(
            rect.left() + rect.width() * i as f32 / (values.len() - 1) as f32,
            rect.bottom() - y * rect.height(),
        );
        if let Some(prev) = last {
            painter.line_segment([prev, pt], Stroke::new(2., color));
        }
        painter.circle_filled(pt, 3., color);
        last = Some(pt);
    }
}
#[derive(Clone, Debug)]
pub(super) struct ExternalDefDrag(pub(super) String);

impl Desk {
    pub(super) fn tools_shelf(&mut self, ui: &mut Ui, st: &Studio) {
        let p = Palette::from_ui(ui);
        ui.weak("拖入画布或点选，再接入内容卡");
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .id_salt("tool-library")
            .show(ui, |ui| {
                for kind in api::Tool::ALL {
                    let (r, hit) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 73.),
                        Sense::click_and_drag(),
                    );
                    ui.painter().rect(
                        r,
                        9,
                        p.panel,
                        Stroke::new(1., if hit.hovered() { p.hyp } else { p.line }),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter()
                        .circle_filled(r.left_center() + vec2(5., 0.), 4., p.hyp);
                    ui.painter().text(
                        r.min + vec2(15., 8.),
                        Align2::LEFT_TOP,
                        kind.label(),
                        FontId::proportional(15.),
                        p.hyp,
                    );
                    line(
                        ui,
                        Rect::from_min_max(r.min + vec2(15., 31.), r.max - vec2(7., 4.)),
                        kind.hint(),
                        12.5,
                        p.muted,
                        2,
                    );
                    if kind == api::Tool::Trend {
                        curve(
                            ui.painter(),
                            Rect::from_min_size(r.right_top() + vec2(-66., 11.), vec2(47., 13.)),
                            &[0., 2., 1., 4.],
                            p.hyp,
                        );
                    }
                    hit.dnd_set_drag_payload(kind);
                    if hit.clicked() {
                        self.action = Some(Go::NewFunction(kind, None));
                    }
                    hit.on_hover_cursor(egui::CursorIcon::Grab);
                    ui.add_space(4.);
                }

                ui.add_space(8.);
                ui.separator();
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.strong("外部自定义功能卡");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button("＋ 导入定义")
                            .on_hover_text("粘贴或导入外部功能卡定义 JSON，预览后启用")
                            .clicked()
                        {
                            self.def_import = Some(String::new());
                        }
                    });
                });
                if st.external_defs.is_empty() {
                    ui.weak("暂无外部定义。可用外部 AI 生成定义 JSON 并导入，与内置卡一样拖放使用。");
                }
                for def in st.external_defs.values() {
                    let (r, hit) = ui.allocate_exact_size(
                        vec2(ui.available_width(), 76.),
                        Sense::click_and_drag(),
                    );
                    ui.painter().rect(
                        r,
                        9,
                        p.panel,
                        Stroke::new(1., if hit.hovered() { p.flow } else { p.line }),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter()
                        .circle_filled(r.left_center() + vec2(5., 0.), 4., p.flow);
                    cell(
                        ui,
                        Rect::from_min_max(r.min + vec2(15., 8.), pos2(r.right() - 50., r.top() + 27.)),
                        &def.name,
                        14.5,
                        p.flow,
                    );
                    ui.painter().text(
                        r.right_top() + vec2(-10., 9.),
                        Align2::RIGHT_TOP,
                        format!("v{}", def.version),
                        FontId::proportional(11.5),
                        p.muted,
                    );
                    let desc = if def.summary.is_empty() {
                        format!("{} 项输入 · {}", def.min_inputs(), def.implementation_ref)
                    } else {
                        def.summary.clone()
                    };
                    line(
                        ui,
                        Rect::from_min_max(r.min + vec2(15., 31.), r.max - vec2(7., 4.)),
                        &desc,
                        12.,
                        p.muted,
                        2,
                    );
                    hit.dnd_set_drag_payload(ExternalDefDrag(def.definition_id.clone()));
                    if hit.clicked() {
                        self.action = Some(Go::NewExternal(def.definition_id.clone(), None));
                    }
                    hit.context_menu(|ui| {
                        if ui.button("新建实例到当前画布").clicked() {
                            self.action = Some(Go::NewExternal(def.definition_id.clone(), None));
                            ui.close();
                        }
                        if ui.button("导出便携定义 JSON（不含项目数据）").clicked() {
                            self.action = Some(Go::ExportExternalDef(def.definition_id.clone()));
                            ui.close();
                        }
                    });
                    hit.on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text(format!(
                            "{} v{}\n实现：{}\n拖入画布或单击新建 · 右键可导出定义",
                            def.name, def.version, def.implementation_ref
                        ));
                    ui.add_space(4.);
                }
            });
    }
}
pub(super) fn records(
    ui: &mut Ui,
    db: &Db,
    g: &Library,
    ids: &[Id],
    whole: bool,
    action: &mut Option<Go>,
    filter: &mut String,
) {
    scoped_records(ui, db, g, ids, whole, action, filter, None);
}
pub(super) fn scoped_records(
    ui: &mut Ui,
    db: &Db,
    g: &Library,
    ids: &[Id],
    whole: bool,
    action: &mut Option<Go>,
    filter: &mut String,
    scope: Option<&str>,
) {
    let menu = crate::views::graph_canvas::relations_menu(ui, |ui| {
        ui.set_width(339.);
        let title = if whole {
            format!("整个画布 · {} 张卡", ids.len())
        } else if ids.len() == 1 {
            g.find(&ids[0])
                .map_or("当前卡片".into(), |c| c.title.clone())
        } else {
            format!("所选 {} 张卡", ids.len())
        };
        ui.add(egui::Label::new(text(title, 14.).strong()).truncate());
        if let Some((id, v)) =
            crate::views::graph_canvas::record_rows(ui, db, g, ids, scope, filter)
        {
            *action = Some(Go::Related(id, v));
        }
    });
    if menu.inner.is_none() {
        filter.clear();
    }
    menu.response
        .on_hover_text("选中只看所选卡片，点空白处查看本层画布");
}
