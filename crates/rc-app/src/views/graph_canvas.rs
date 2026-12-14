//! 无限画布相机与通用交互辅助（供「绘制方法流程」与「管理基线版本」复用）：
//! 支持无限平移、双指/滚轮缩放、适应画布、点阵背景、悬浮缩放条。

use crate::theme::{self, Palette};
use egui::{
    pos2, vec2, CornerRadius, FontId, Frame, Pos2, Rect, Response, RichText, Stroke, Ui, Vec2,
};
use rc_core::Pos;

#[derive(Clone, Debug)]
pub struct GraphCamera {
    pub offset: Vec2,
    pub zoom: f32,
    needs_fit: bool,
    last_width: f32,
}

impl Default for GraphCamera {
    fn default() -> Self {
        Self {
            offset: vec2(32.0, 32.0),
            zoom: 1.0,
            needs_fit: true,
            last_width: 0.,
        }
    }
}

impl GraphCamera {
    pub fn request_fit(&mut self) {
        self.needs_fit = true;
    }

    pub fn needs_fit(&self, rect: Rect) -> bool {
        self.needs_fit || (self.last_width - rect.width()).abs() > 2.0
    }

    pub fn world_to_screen(&self, canvas_rect: Rect, p: Pos) -> Pos2 {
        canvas_rect.min + self.offset + vec2(p.x * self.zoom, p.y * self.zoom)
    }

    #[allow(dead_code)]
    pub fn screen_to_world(&self, canvas_rect: Rect, screen: Pos2) -> Pos {
        let rel = (screen - canvas_rect.min - self.offset) / self.zoom.max(0.1);
        Pos::new(rel.x, rel.y)
    }

    pub fn node_rect(&self, canvas_rect: Rect, pos: Pos, world_size: Vec2) -> Rect {
        Rect::from_min_size(
            self.world_to_screen(canvas_rect, pos),
            world_size * self.zoom,
        )
    }

    pub fn fit_nodes(&mut self, canvas_rect: Rect, nodes: &[(Pos, Vec2)]) {
        self.last_width = canvas_rect.width();
        self.needs_fit = false;
        if canvas_rect.width() < 40.0 || canvas_rect.height() < 40.0 {
            return;
        }
        if nodes.is_empty() {
            self.zoom = 1.0;
            self.offset = vec2(36.0, 36.0);
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (p, sz) in nodes {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x + sz.x);
            max_y = max_y.max(p.y + sz.y);
        }
        let content_w = (max_x - min_x).max(120.0);
        let content_h = (max_y - min_y).max(80.0);
        let pad = 32.0;
        let avail_w = (canvas_rect.width() - pad * 2.0).max(120.0);
        let avail_h = (canvas_rect.height() - pad * 2.0).max(80.0);
        let z = (avail_w / content_w)
            .min(avail_h / content_h)
            .clamp(0.4, 1.15);
        self.zoom = z;
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        self.offset = vec2(
            canvas_rect.width() * 0.5 - cx * z,
            canvas_rect.height() * 0.5 - cy * z,
        );
    }

    /// 处理画布拖拽平移、触控板双指平移与缩放。
    pub fn handle_interaction(&mut self, ui: &Ui, canvas_rect: Rect, bg_resp: &Response) {
        if bg_resp.dragged() {
            self.offset += bg_resp.drag_delta();
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if bg_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
            if canvas_rect.contains(pointer) {
                let (zoom_delta, scroll_delta, ctrl_or_cmd) = ui.input(|i| {
                    (
                        i.zoom_delta(),
                        i.smooth_scroll_delta,
                        i.modifiers.ctrl || i.modifiers.command,
                    )
                });
                let factor = if (zoom_delta - 1.0).abs() > 0.001 {
                    Some(zoom_delta)
                } else if ctrl_or_cmd && scroll_delta.y.abs() > 0.5 {
                    Some((1.0 + scroll_delta.y * 0.003).clamp(0.85, 1.15))
                } else {
                    None
                };
                if let Some(f) = factor {
                    let old_z = self.zoom;
                    let new_z = (old_z * f).clamp(0.4, 2.2);
                    let world_under = (pointer - canvas_rect.min - self.offset) / old_z;
                    self.zoom = new_z;
                    self.offset = (pointer - canvas_rect.min) - world_under * new_z;
                } else if scroll_delta.length_sq() > 0.1 {
                    self.offset += scroll_delta;
                }
            }
        }
    }

    pub fn draw_background(&self, painter: &egui::Painter, rect: Rect, palette: &Palette) {
        painter.rect_filled(rect, CornerRadius::same(theme::CARD_RADIUS), palette.panel);
        let step = (24.0 * self.zoom).max(12.0);
        let start_x = rect.min.x + self.offset.x.rem_euclid(step);
        let start_y = rect.min.y + self.offset.y.rem_euclid(step);
        let mut y = start_y;
        while y < rect.max.y {
            let mut x = start_x;
            while x < rect.max.x {
                painter.circle_filled(pos2(x, y), 1.05, palette.dot);
                x += step;
            }
            y += step;
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(theme::CARD_RADIUS),
            Stroke::new(1.0, palette.line),
            egui::StrokeKind::Inside,
        );
    }

    /// 画布右下角悬浮控制条：缩小 / 缩放百分比 / 放大 / 适应画布。
    pub fn show_controls(
        &mut self,
        ui: &mut Ui,
        canvas_rect: Rect,
        nodes: &[(Pos, Vec2)],
        palette: &Palette,
    ) {
        let dark = ui.visuals().dark_mode;
        let bar_rect = Rect::from_min_size(
            pos2(canvas_rect.max.x - 228.0, canvas_rect.max.y - 40.0),
            vec2(220.0, 32.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
        Frame::new()
            .fill(palette.raised)
            .stroke(Stroke::new(1.0, palette.border_strong))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::symmetric(7, 3))
            .shadow(egui::epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: egui::Color32::from_black_alpha(if dark { 52 } else { 18 }),
            })
            .show(&mut child, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.small_button("−").on_hover_text("缩小画布").clicked() {
                        self.zoom_around_center(canvas_rect, 0.85);
                    }
                    ui.label(
                        RichText::new(format!("{:.0}%", self.zoom * 100.0))
                            .monospace()
                            .size(theme::CAPTION)
                            .color(palette.muted),
                    );
                    if ui.small_button("＋").on_hover_text("放大画布").clicked() {
                        self.zoom_around_center(canvas_rect, 1.18);
                    }
                    ui.separator();
                    if ui
                        .small_button("适应画布")
                        .on_hover_text("自动缩放并居中当前层全部节点")
                        .clicked()
                    {
                        self.fit_nodes(canvas_rect, nodes);
                    }
                });
            });
    }

    fn zoom_around_center(&mut self, canvas_rect: Rect, factor: f32) {
        let center = canvas_rect.center();
        let old_z = self.zoom;
        let new_z = (old_z * factor).clamp(0.4, 2.2);
        let world_c = (center - canvas_rect.min - self.offset) / old_z;
        self.zoom = new_z;
        self.offset = (center - canvas_rect.min) - world_c * new_z;
    }
}

/// 绘制交互卡片的悬停轻微抬起效果（复用 M3 卡片浮动风格）。
pub fn paint_interactive_card(
    painter: &egui::Painter,
    rect: Rect,
    zoom: f32,
    selected: bool,
    hovered: bool,
    dragging: bool,
    palette: &Palette,
) -> Rect {
    let reduce = crate::settings::reduce_motion();
    let lift = if dragging {
        1.0
    } else if hovered {
        0.9
    } else {
        0.0
    };
    theme::card_elevated(
        painter, rect, zoom, selected, lift, dragging, reduce, palette,
    )
}

pub(super) fn column_widths(ui: &Ui, left: bool, right: bool) -> (f32, f32, f32) {
    let total = ui.available_width();
    let list = if left { 194.0 } else { 0.0 };
    let details = if right {
        (total * 0.46).min(320.0)
    } else {
        0.0
    };
    let gap = ui.spacing().item_spacing.x * 2.0 + 8.0;
    let gaps = gap * (usize::from(left) + usize::from(right)) as f32;
    (list, (total - list - details - gaps).max(145.0), details)
}

/// Drop to group only when the two card bodies overlap substantially.
pub(crate) fn overlap(
    boxes: &std::collections::BTreeMap<String, Rect>,
    source: &str,
) -> Option<String> {
    let moving = *boxes.get(source)?;
    boxes
        .iter()
        .filter(|(key, r)| {
            key.as_str() != source
                && r.contains(moving.center())
                && r.intersect(moving).area() >= 0.48 * r.area().min(moving.area())
        })
        .min_by(|(_, a), (_, b)| {
            a.center()
                .distance(moving.center())
                .total_cmp(&b.center().distance(moving.center()))
        })
        .map(|(id, _)| id.clone())
}
pub(crate) fn group_hint(painter: &egui::Painter, r: Rect, p: Palette) {
    painter.rect_stroke(
        r.expand(3.),
        10,
        Stroke::new(2.5, p.hyp),
        egui::StrokeKind::Outside,
    );
    let label = r.center();
    painter.rect_filled(Rect::from_center_size(label, vec2(124., 30.)), 8, p.hyp_bg);
    painter.text(
        label,
        egui::Align2::CENTER_CENTER,
        "松开组成卡片",
        FontId::proportional(14.),
        p.hyp,
    );
}

/// 只绘制名称与操作提示。两行名称和单行说明使用独立的裁切范围。
pub(super) fn paint_node_text(
    painter: &egui::Painter,
    r: Rect,
    z: f32,
    title: &str,
    hint: &str,
    ink: egui::Color32,
    accent: egui::Color32,
) {
    let content = r.shrink2(vec2(12.0, 6.0) * z);
    let split = content.bottom() - 21.0 * z;
    let mut name = content;
    name.max.y = split;
    let mut footer = content;
    footer.min.y = split;
    for (area, text, font_size, max_rows, color) in
        [(name, title, 15.0, 2, ink), (footer, hint, 12.0, 1, accent)]
    {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = area.width();
        job.wrap.max_rows = max_rows;
        job.wrap.break_anywhere = true;
        job.append(
            &text.replace(['\r', '\n'], " "),
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(font_size * z),
                color,
                ..Default::default()
            },
        );
        let galley = painter.layout_job(job);
        let pos = pos2(area.left(), area.center().y - galley.size().y * 0.5);
        painter.with_clip_rect(area).galley(pos, galley, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_text_scales_and_stays_inside_its_lane() {
        for z in [0.4, 1.0, 2.2] {
            let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(174., 74.) * z);
            let mut output = egui::Context::default().run_ui(Default::default(), |ui| {
                paint_node_text(
                    ui.painter(),
                    rect,
                    z,
                    &"long_name_中文模块".repeat(12),
                    &"a".repeat(128),
                    egui::Color32::WHITE,
                    egui::Color32::GRAY,
                );
            });
            output.textures_delta.clear();
            let mut count = 0;
            for shape in output.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    let size = if count == 0 { 15.0 } else { 12.0 };
                    assert!(rect.contains_rect(shape.clip_rect));
                    assert_eq!(t.galley.job.sections[0].format.font_id.size, size * z);
                    assert!(t.galley.elided);
                    assert!(t.galley.rows.len() <= 2 - count);
                    count += 1;
                }
            }
            assert_eq!(count, 2);
        }
    }
}

/// Graph clicks never change the canvas geometry during the double-click interval.
#[derive(Clone)]
pub(crate) enum Inspect {
    Read(String),
    Framework(String),
    Explore(String),
    AllCards,
    Related(String, Option<String>),
    Edit(String),
    Dive(String),
    Place(String, rc_core::studio::Scene),
    Compare(Vec<String>),
    Close,
}
fn inspect_id() -> egui::Id {
    egui::Id::unique("graph-article")
}
fn timer_id() -> egui::Id {
    egui::Id::unique("graph-article-timer")
}
pub(crate) fn request(ui: &Ui, action: Inspect) {
    ui.ctx().data_mut(|d| {
        d.remove::<(Inspect, f64)>(timer_id());
        d.insert_temp(inspect_id(), action);
    });
    ui.ctx().request_repaint();
}
pub(crate) fn preview(ui: &Ui, id: String) {
    preview_in(ui, id, None)
}
pub(crate) fn preview_in(ui: &Ui, id: String, version: Option<String>) {
    delayed(ui, Inspect::Related(id, version));
}
fn delayed(ui: &Ui, action: Inspect) {
    let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
    let until = ui.input(|i| i.time) + delay;
    ui.ctx()
        .data_mut(|d| d.insert_temp(timer_id(), (action, until)));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(delay));
}
pub(crate) const CARD_HINT: &str = "单击打开写作 · 双击进入子卡 · 右键查看卡片关系";

pub(crate) fn card_click(ui: &Ui, hit: &egui::Response, id: &str) {
    if hit.double_clicked() {
        request(ui, Inspect::Dive(id.to_owned()));
    } else if hit.clicked() {
        delayed(ui, Inspect::Edit(id.to_owned()));
    }
}
pub(crate) fn take_request(ui: &Ui) -> Option<Inspect> {
    let (time, pressed) =
        ui.input(|i| (i.time, i.pointer.any_pressed() && !i.pointer.any_released()));
    ui.ctx().data_mut(|d| {
        let x = d.get_temp::<Inspect>(inspect_id());
        d.remove::<Inspect>(inspect_id());
        if pressed {
            d.remove::<(Inspect, f64)>(timer_id());
        }
        if x.is_some() {
            return x;
        }
        if let Some((action, until)) = d.get_temp::<(Inspect, f64)>(timer_id())
        {
            if time >= until {
                d.remove::<(Inspect, f64)>(timer_id());
                return Some(action);
            }
        }
        None
    })
}
pub(crate) fn version_folders<'a>(
    ui: &mut Ui,
    db: &rc_core::Db,
    items: &[&'a rc_core::studio::Face],
    searching: bool,
    mut show: impl FnMut(&mut Ui, &'a rc_core::studio::Face),
) {
    let mut groups = rc_core::studio::Library::version_groups(db, items);
    for c in items.iter().filter(|c| db.baselines.contains_key(&c.id)) {
        if !groups.iter().any(|(m, _)| m.as_ref() == Some(&c.id)) {
            groups.push((Some(c.id.clone()), Vec::new()));
        }
    }
    for (model, rows) in groups {
        let parent = items
            .iter()
            .find(|c| Some(&c.id) == model.as_ref())
            .copied();
        let name = model
            .as_deref()
            .map(|m| super::tree_names::baseline_title(db, m))
            .unwrap_or_else(|| "未归属模型".to_owned());
        egui::CollapsingHeader::new(
            egui::RichText::new(format!("{name}  ·  {} 个版本", rows.len())).strong(),
        )
        .id_salt(("model-folder", model, searching))
        .default_open(searching)
        .show(ui, |ui| {
            if let Some(card) = parent {
                ui.push_id(&card.id, |ui| show(ui, card));
            }
            for card in rows {
                ui.push_id(&card.id, |ui| show(ui, card));
            }
        });
    }
}

/// Keep the popup tree open for disclosure, search and scrolling.
pub(crate) fn relations_menu(
    ui: &mut Ui,
    body: impl FnOnce(&mut Ui),
) -> egui::InnerResponse<Option<()>> {
    use egui::containers::menu::{self, MenuButton, MenuConfig, SubMenuButton};
    let config = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let (response, inner) = if menu::is_in_menu(ui) {
        SubMenuButton::new("卡片关系").config(config).ui(ui, body)
    } else {
        MenuButton::new("卡片关系 ▾").config(config).ui(ui, body)
    };
    egui::InnerResponse::new(inner.map(|r| r.inner), response)
}

pub(crate) fn record_rows(
    ui: &mut Ui,
    db: &rc_core::Db,
    g: &rc_core::studio::Library,
    ids: &[String],
    scope: Option<&str>,
    filter: &mut String,
) -> Option<(String, Option<String>)> {
    let version = if let [id] = ids {
        g.scope_version(db, id, scope).or_else(|| {
            scope
                .filter(|v| g.source_versions(db, id, scope).contains(*v))
                .map(str::to_owned)
        })
    } else {
        scope.map(str::to_owned)
    };
    let sources = ids
        .iter()
        .flat_map(|id| g.source_versions(db, id, version.as_deref()))
        .collect::<std::collections::BTreeSet<_>>();
    let rows = g.linked_in(db, ids, version.as_deref());
    if let [id] = ids {
        if ui.link("查看关联图").clicked() {
            request(ui, Inspect::Explore(id.clone()));
            ui.close();
            return None;
        }
    }
    if rows.is_empty() {
        ui.weak("暂无关联记录");
        return None;
    }
    if rows.len() > 6 || !filter.is_empty() {
        ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("搜索卡片或关系")
                .desired_width(f32::INFINITY),
        );
    }
    let q = filter.trim().to_lowercase();
    let mut groups = std::collections::BTreeMap::new();
    let mut pick = None;
    let mut versions = rows
        .keys()
        .filter(|k| db.versions.contains_key(*k))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    for v in &sources {
        if rc_core::derive::baseline_of_version(db, v).is_some_and(|m| rows.contains_key(&m.id)) {
            versions.insert(v.clone());
        }
    }
    let version_cards = versions
        .iter()
        .filter_map(|v| g.find(v))
        .filter(|c| {
            let haystack = format!(
                "模型版本 {} {}",
                c.title,
                rows.get(&c.id)
                    .map(|rs| rs.iter().cloned().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default()
            )
            .to_lowercase();
            q.split_whitespace().all(|word| haystack.contains(word))
        })
        .collect::<Vec<_>>();
    let folders = rc_core::studio::Library::version_groups(db, &version_cards);
    let models = folders
        .iter()
        .filter_map(|(model, _)| model.as_ref())
        .collect::<std::collections::BTreeSet<_>>();
    for (key, labels) in &rows {
        if db.versions.contains_key(key) || models.contains(key) {
            continue;
        }
        let key = key.clone();
        let why = labels.clone();
        let Some(card) = g.find(&key) else { continue };
        let label = if card.experiment {
            "实验"
        } else {
            card.label.as_str()
        };
        let why = why.into_iter().collect::<Vec<_>>().join(" · ");
        if !q.is_empty()
            && !format!("{} {} {}", card.title, label, why)
                .to_lowercase()
                .contains(&q)
        {
            continue;
        }
        let order = match label {
            "模型" => 0,
            "模型版本" => 1,
            "实验" => 2,
            "评测结果" => 3,
            "结果比较" => 4,
            "观察" => 5,
            "计算图" => 6,
            _ => 7,
        };
        groups
            .entry((order, label))
            .or_insert_with(Vec::new)
            .push((card, why));
    }
    if groups.is_empty() && folders.is_empty() {
        ui.weak("没有匹配的记录");
    }
    let small = groups.values().map(Vec::len).sum::<usize>() <= 6;
    let comparison = matches!(ids, [id] if db.comparisons.contains_key(id));
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .max_height(365.)
        .id_salt(("related", ids, &q, scope))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            for (model, versions) in folders {
                let name = model
                    .as_deref()
                    .map(|k| super::tree_names::baseline_title(db, k))
                    .unwrap_or("未归属模型".into());
                let single = versions.len() == 1;
                egui::CollapsingHeader::new(format!("{name}  ·  {} 个版本", versions.len()))
                    .id_salt(("linked-model", ids, &model, scope, &q))
                    .default_open(single || !q.is_empty())
                    .show(ui, |ui| {
                        if let Some(key) = model.as_ref().filter(|k| rows.contains_key(*k)) {
                            if ui.link("模型笔记").clicked() {
                                pick = Some((key.clone(), single.then(|| versions[0].id.clone())));
                                ui.close();
                            }
                        }
                        for card in versions {
                            let reasons = rows.get(&card.id);
                            let has = |s: &str| reasons.is_some_and(|r| r.contains(s));
                            let role = if has("参照版本") {
                                "参照 · "
                            } else if has("实测版本") {
                                "实测 · "
                            } else {
                                ""
                            };
                            let caption = super::tree_names::version_caption(db, &card.id);
                            ui.horizontal_top(|ui| {
                                if ui.link("框架").on_hover_text("打开此版本的结构").clicked()
                                {
                                    request(ui, Inspect::Framework(card.id.clone()));
                                    ui.close();
                                }
                                if ui
                                    .add(
                                        egui::Button::new(format!("{role}{caption}"))
                                            .frame(false)
                                            .wrap(),
                                    )
                                    .on_hover_text(&card.title)
                                    .clicked()
                                {
                                    pick = Some((card.id.clone(), Some(card.id.clone())));
                                    ui.close();
                                }
                            });
                        }
                    });
            }
            for ((_, label), mut items) in groups {
                items.sort_by_key(|(c, why)| (why.contains("计划实验"), c.title.as_str()));
                egui::CollapsingHeader::new(format!("{} · {}", label, items.len()))
                    .id_salt((ids, scope, label, &q))
                    .default_open(matches!(label, "模型" | "模型版本") || small || !q.is_empty())
                    .show(ui, |ui| {
                        for (card, why) in items {
                            let caption = if comparison
                                && matches!(label, "评测结果" | "模型" | "模型版本")
                            {
                                let reference = why.contains("参照");
                                let measured = why.contains("实测") || why.contains("比较评测");
                                match (reference, measured) {
                                    (true, false) => format!("参照  ·  {}", card.title),
                                    (false, true) => format!("实测  ·  {}", card.title),
                                    _ => card.title.clone(),
                                }
                            } else if card.experiment && version.is_some() {
                                let badge = ["本版实测", "等待评测", "仅供参考", "计划实验"]
                                    .into_iter()
                                    .find(|s| why.contains(s))
                                    .unwrap_or("关联");
                                format!("{badge}  ·  {}", card.title)
                            } else {
                                card.title.clone()
                            };
                            if ui
                                .add(egui::Button::new(&caption).frame(false).wrap())
                                .on_hover_text(format!("{}\n{}", card.title, why))
                                .clicked()
                            {
                                let target = db
                                    .find_eval(&card.id)
                                    .map(|(r, _)| r.version_id.clone())
                                    .or_else(|| version.clone());
                                pick = Some((card.id.clone(), target));
                                ui.close();
                            }
                        }
                    });
            }
        });
    pick
}
pub(crate) fn result_records(
    ui: &mut Ui,
    db: &rc_core::Db,
    space: &rc_core::Db,
    ids: &[String],
    version: Option<&str>,
) -> bool {
    let Some(project) = &db.project else {
        return false;
    };
    let g = rc_core::studio::Library::new(db, space, &project.studio);
    ui.set_width(334.);
    let key = ui.make_persistent_id(("result-search", ids, version));
    let mut query = ui.data_mut(|d| d.get_temp::<String>(key).unwrap_or_default());
    if let Some((id, v)) = record_rows(ui, db, &g, ids, version, &mut query) {
        request(ui, Inspect::Related(id, v));
    }
    ui.data_mut(|d| {
        let picked = d.get_temp::<Inspect>(inspect_id()).is_some();
        if picked {
            d.remove::<String>(key);
        } else {
            d.insert_temp(key, query);
        }
        picked
    })
}

pub(crate) fn related(ui: &mut Ui, db: &rc_core::Db, space: &rc_core::Db, ids: Vec<String>) {
    related_in(ui, db, space, ids, None);
}
pub(crate) fn related_in(
    ui: &mut Ui,
    db: &rc_core::Db,
    space: &rc_core::Db,
    ids: Vec<String>,
    version: Option<&str>,
) {
    let key = ui.make_persistent_id(("relation-search", &ids, version));
    let mut q = ui.data_mut(|d| d.get_temp::<String>(key).unwrap_or_default());
    let menu = relations_menu(ui, |ui| {
        let Some(p) = db.project.as_ref() else { return };
        let g = rc_core::studio::Library::new(db, space, &p.studio);
        ui.set_width(321.);
        if let Some((id, version)) = record_rows(ui, db, &g, &ids, version, &mut q) {
            request(ui, Inspect::Related(id, version));
        }
    });
    if menu.inner.is_none() {
        q.clear();
    }
    ui.data_mut(|d| d.insert_temp(key, q));
}
pub(crate) fn node_menu(
    ui: &mut Ui,
    db: &rc_core::Db,
    space: &rc_core::Db,
    id: &str,
    version: Option<&str>,
) -> u8 {
    let mut choice = 0;
    if ui.button("详情与笔记").clicked() {
        request(ui, Inspect::Related(id.into(), version.map(str::to_owned)));
        ui.close();
    }
    if ui.button("进入子画布").clicked() {
        choice = 1;
        ui.close();
    }
    related_in(ui, db, space, vec![id.into()], version);
    ui.separator();
    if ui.button("编辑结构与映射…").clicked() {
        choice = 2;
        request(ui, Inspect::Close);
        ui.close();
    }
    choice
}
pub(crate) fn hint(db: &rc_core::Db, id: &str, base: String) -> String {
    if let Some((k, v)) = db
        .project
        .as_ref()
        .and_then(|p| p.studio.documents.get(id))
        .and_then(|d| d.properties.iter().find(|(_, v)| !v.is_empty()))
    {
        return format!("{base} · {k} {v}");
    }
    base
}

#[derive(Clone)]
pub(crate) enum Wiring {
    New(String, String),
    Remove(String),
    Move(String, String),
}
pub(crate) fn port_at(r: Rect, index: usize, count: usize) -> Pos2 {
    pos2(
        r.left(),
        r.center().y
            + (index as f32 - (count as f32 - 1.) / 2.)
                * (r.height() / (count + 1) as f32).min(22.),
    )
}
/// Each input has its own stable handle, even when several lines share a target.
/// Dragging off the graph or pressing Esc cancels without touching the model.
pub(crate) fn wire_handles(
    ui: &Ui,
    area: Rect,
    boxes: &std::collections::BTreeMap<String, Rect>,
    links: &[(String, String, String)],
    outputs: bool,
    describe: impl Fn(&str, &str) -> String,
) -> Option<Wiring> {
    let mut change = None;
    let p = Palette::from_ui(ui);
    let painter = ui.painter_at(area);
    let mouse = ui.input(|i| i.pointer.interact_pos());
    let cancel = ui.make_persistent_id("port-drag-cancel");
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(cancel, true));
    }
    for (key, r) in boxes {
        let inputs = links
            .iter()
            .filter(|(_, _, dst)| dst == key)
            .collect::<Vec<_>>();
        let mut draw = |at: Pos2, edge: Option<&(String, String, String)>| {
            if !area.contains(at) {
                return;
            }
            let id = ui.scope_id().with(("socket", key, edge.map(|e| &e.0)));
            let h = ui.interact(
                Rect::from_center_size(at, vec2(17., 17.)).intersect(area),
                id,
                egui::Sense::click_and_drag(),
            );
            let hot = h.hovered() || h.dragged();
            let color = if edge.is_some() { p.hyp } else { p.flow };
            painter.circle_filled(at, if hot { 7. } else { 5. }, color);
            painter.circle_filled(at, 2.5, p.panel);
            if h.drag_started() {
                ui.data_mut(|d| d.insert_temp(cancel, false));
            }
            if let Some(e) = edge {
                if h.clicked()
                    && ui.input(|i| {
                        (i.modifiers.command || i.modifiers.ctrl)
                            && i.modifiers.alt
                            && !i.modifiers.shift
                    })
                {
                    change = Some(Wiring::Remove(e.0.clone()));
                }
                h.context_menu(|ui| {
                    ui.set_max_width(330.);
                    ui.label(describe(&e.1, &e.2));
                    ui.separator();
                    if ui.button("断开这条线").clicked() {
                        change = Some(Wiring::Remove(e.0.clone()));
                        ui.close();
                    }
                });
            }
            if !ui.data(|d| d.get_temp::<bool>(cancel).unwrap_or(false)) {
                if let Some(m) = mouse.filter(|m| area.contains(*m)) {
                    let source = edge.map_or(key, |e| &e.1);
                    let target = boxes
                        .iter()
                        .filter(|(k, b)| *k != source && b.expand(10.).contains(m))
                        .min_by(|(_, a), (_, b)| {
                            a.center().distance(m).total_cmp(&b.center().distance(m))
                        });
                    if h.dragged() {
                        if let Some((dst, r)) = target {
                            let existing = links.iter().any(|(_, s, t)| s == source && t == dst);
                            painter.rect_stroke(
                                *r,
                                8,
                                Stroke::new(2.5, color),
                                egui::StrokeKind::Outside,
                            );
                            let center = r.center_top() - vec2(0., 15.);
                            painter.rect_filled(
                                Rect::from_center_size(center, vec2(106., 24.)),
                                6,
                                p.panel,
                            );
                            painter.text(
                                center,
                                egui::Align2::CENTER_CENTER,
                                if existing {
                                    "已连接"
                                } else if edge.is_some() && !outputs {
                                    "拖到空白断开"
                                } else {
                                    "松开连接"
                                },
                                FontId::proportional(13.),
                                color,
                            );
                        }
                    }
                    if h.dragged() {
                        let origin = edge
                            .and_then(|e| boxes.get(&e.1))
                            .map(Rect::right_center)
                            .unwrap_or(at);
                        painter.line_segment([origin, m], Stroke::new(2., color));
                        if edge.is_some() && target.is_none() {
                            painter.text(
                                m + vec2(0., -14.),
                                egui::Align2::CENTER_BOTTOM,
                                "松开断线 · Esc 取消",
                                FontId::proportional(13.),
                                p.warn,
                            );
                        }
                    }
                    if h.drag_stopped() {
                        match (edge, target) {
                            (None, Some((to, _))) if to != key => {
                                change = Some(Wiring::New(key.clone(), to.clone()))
                            }
                            (Some(e), None)
                                if !boxes.values().any(|b| b.expand(10.).contains(m)) =>
                            {
                                change = Some(Wiring::Remove(e.0.clone()))
                            }
                            (Some(e), Some((to, _))) if outputs && to != key && to != &e.1 => {
                                change = Some(Wiring::Move(e.0.clone(), to.clone()))
                            }
                            _ => {}
                        }
                    }
                }
            }
            h.on_hover_cursor(egui::CursorIcon::Crosshair)
                .on_hover_text(if edge.is_some() {
                    if cfg!(target_os = "macos") {
                        "拖到空白处断线 · ⌘⌥ 单击断线"
                    } else {
                        "拖到空白处断线 · Ctrl+Alt 单击断线"
                    }
                } else {
                    "拖到另一张卡片连接"
                });
        };
        if outputs {
            draw(r.right_center(), None);
        }
        for (i, e) in inputs.iter().enumerate() {
            draw(port_at(*r, i, inputs.len()), Some(*e));
        }
    }
    change
}

/// Hit-test the same cubic that was drawn. The middle label is always usable,
/// including while its context menu is open away from the curve.
pub(crate) enum WireEdit {
    Label(String),
    Disconnect,
}
pub(crate) fn edge_text(
    ui: &mut Ui,
    painter: &egui::Painter,
    key: egui::Id,
    curve: [Pos2; 4],
    shown: &str,
    value: &str,
    color: egui::Color32,
    note: bool,
    removable: bool,
    describe: impl FnOnce() -> String,
) -> Option<WireEdit> {
    let palette = Palette::from_ui(ui);
    let [a, b, c, d] = curve;
    let point = |t: f32| {
        let u = 1. - t;
        (a.to_vec2() * (u * u * u)
            + b.to_vec2() * (3. * u * u * t)
            + c.to_vec2() * (3. * u * t * t)
            + d.to_vec2() * (t * t * t))
            .to_pos2()
    };
    let mid = point(0.5);
    let mouse = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|pt| painter.clip_rect().contains(*pt));
    let near = mouse.filter(|&pt| {
        if !Rect::from_points(&curve).expand(9.).contains(pt) {
            return false;
        }
        let mut p = a;
        (1..=32).any(|i| {
            let next = point(i as f32 / 32.);
            let delta = next - p;
            let t = ((pt - p).dot(delta) / delta.length_sq().max(0.001)).clamp(0., 1.);
            let dist = pt.distance(p + delta * t);
            p = next;
            dist <= 8.
        })
    });
    let text = if shown.is_empty() {
        "＋ 关系".to_owned()
    } else if shown.chars().count() > 19 {
        format!("{}…", shown.chars().take(18).collect::<String>())
    } else {
        shown.to_owned()
    };
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.5), color);
    let badge = Rect::from_center_size(mid, galley.size() + vec2(12., 6.));
    let over = mouse.is_some_and(|p| badge.contains(p));
    let hitbox = if over || near.is_none() {
        badge
    } else {
        Rect::from_center_size(near.unwrap(), vec2(16., 16.))
    };
    let hit = ui.interact(
        hitbox.intersect(painter.clip_rect()),
        key,
        egui::Sense::click(),
    );
    if over || near.is_some() || !shown.is_empty() {
        painter.rect_filled(badge, 6., palette.panel);
        if over || near.is_some() {
            painter.rect_stroke(badge, 6., Stroke::new(1., color), egui::StrokeKind::Outside);
        }
        painter.galley(badge.min + vec2(6., 3.), galley, color);
    }
    let edit_key = key.with("edit");
    let mut disconnect = false;
    let mut start = hit.double_clicked() || hit.clicked() && over;
    let mut result = None;
    hit.context_menu(|ui| {
        ui.set_max_width(330.);
        ui.label(describe());
        ui.separator();
        if ui
            .button(if note {
                "编辑连线备注"
            } else {
                "编辑关系文字"
            })
            .clicked()
        {
            start = true;
            ui.close();
        }
        if !value.is_empty() && ui.button("清空文字").clicked() {
            result = Some(String::new());
            ui.close();
        }
        ui.separator();
        if removable {
            if ui
                .button("断开这条线")
                .on_hover_text("保留两端卡片与记录")
                .clicked()
            {
                disconnect = true;
                ui.close();
            }
        } else {
            ui.weak("来源记录生成的连线");
            ui.weak("请在原始记录中修改关系");
        }
    });
    if disconnect {
        ui.data_mut(|data| data.remove::<String>(edit_key));
        return Some(WireEdit::Disconnect);
    }
    let hint = if removable {
        "双击编辑 · 右键断开"
    } else {
        "来源记录生成 · 双击写备注"
    };
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if shown.is_empty() {
            hint.to_owned()
        } else {
            format!("{shown}\n{hint}")
        });
    if start {
        ui.data_mut(|data| data.insert_temp(edit_key, value.to_owned()));
    }
    let Some(mut draft) = ui.data(|data| data.get_temp::<String>(edit_key)) else {
        return result.map(WireEdit::Label);
    };
    let mut save = false;
    let mut cancel = false;
    let modal = egui::Modal::new(edit_key).show(ui.ctx(), |ui| {
        ui.set_width(340.);
        ui.heading(if note { "连线备注" } else { "连线关系" });
        if note {
            ui.weak("备注不会更改已有的研究关系或功能输入。");
        }
        let field = ui.add(
            egui::TextEdit::singleline(&mut draft)
                .char_limit(120)
                .hint_text("例如  可能解释、需要复测")
                .desired_width(f32::INFINITY),
        );
        if start {
            field.request_focus();
        }
        ui.horizontal(|ui| {
            cancel = ui.button("取消").clicked();
            save = theme::primary_button(ui, "保存").clicked()
                || field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
    });
    if save || cancel || modal.should_close() {
        ui.data_mut(|data| data.remove::<String>(edit_key));
        if save {
            result = Some(draft.trim().to_owned());
        }
    } else {
        ui.data_mut(|data| data.insert_temp(edit_key, draft));
    }
    result.map(WireEdit::Label)
}
