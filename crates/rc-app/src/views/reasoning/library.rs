//! A source of references, never a second copy of the underlying research records.
use super::*;
use egui::{Color32, FontId, Painter, StrokeKind};

pub(super) struct Drag(pub Id);

#[derive(Default, Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) struct Filter(Option<Kind>, Option<&'static str>);

impl Filter {
    fn name(self) -> &'static str {
        self.1
            .or_else(|| self.0.map(category))
            .unwrap_or("全部分类")
    }

    pub fn matches(self, graph: &Graph, id: &Id, query: &str) -> bool {
        let n = &graph.nodes[id];
        if self.0.is_some_and(|k| n.kind != k) || self.1.is_some_and(|s| n.label != s) {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        let fields = [
            n.title.as_str(),
            &n.body,
            &n.meta,
            n.label,
            category(n.kind),
        ]
        .map(str::to_lowercase);
        query.split_whitespace().all(|word| {
            let ordinal = word
                .strip_prefix("实验")
                .filter(|suffix| suffix.starts_with(|c: char| c.is_ascii_digit()));
            if let Some(number) = ordinal {
                return n.kind == Kind::Experiment && fields[0].starts_with(number);
            }
            fields.iter().any(|s| s.contains(word))
                || graph
                    .aliases
                    .get(id)
                    .is_some_and(|names| names.iter().any(|s| s.to_lowercase().contains(word)))
        })
    }

    pub fn menu(&mut self, ui: &mut Ui, graph: &Graph, ids: &[&Id], width: f32) {
        let mut counts = BTreeMap::new();
        for id in ids {
            let n = &graph.nodes[*id];
            *counts
                .entry(n.kind)
                .or_insert_with(BTreeMap::new)
                .entry(n.label)
                .or_insert(0usize) += 1;
        }
        egui::ComboBox::from_id_salt("library_filter")
            .width(width)
            .height(360.)
            .selected_text(if let Some(kind) = self.0.filter(|_| self.1.is_none()) {
                format!(
                    "{}  {}",
                    self.name(),
                    counts
                        .get(&kind)
                        .map(|c| c.values().sum::<usize>())
                        .unwrap_or_default()
                )
            } else {
                self.name().to_owned()
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(self, Self::default(), format!("全部分类   {}", ids.len()));
                for &k in TYPES {
                    let Some(groups) = counts.get(&k) else {
                        continue;
                    };
                    ui.selectable_value(
                        self,
                        Self(Some(k), None),
                        format!("{}   {}", category(k), groups.values().sum::<usize>()),
                    );
                    if groups.len() > 1 || k == Kind::Card {
                        for (&label, count) in groups {
                            ui.selectable_value(
                                self,
                                Self(Some(k), Some(label)),
                                format!("    {label}   {count}"),
                            );
                        }
                    }
                }
            });
    }
}

// Titles in imported projects may already have a display ordinal. Keep it searchable
// and in the original record, off the face of the reasoning card.
pub(super) fn title(n: &Node) -> &str {
    if n.kind == Kind::Experiment {
        if let Some((left, right)) = n.title.split_once('·') {
            let s = left.trim();
            let d = s.bytes().take_while(u8::is_ascii_digit).count();
            if (1..=3).contains(&d)
                && s.len() <= d + 1
                && s[d..].bytes().all(|c| c.is_ascii_alphabetic())
                && !right.trim().is_empty()
            {
                return right.trim();
            }
        }
    }
    &n.title
}

pub(super) fn badge(painter: &Painter, at: egui::Pos2, n: &Node, p: &Palette, z: f32) -> Rect {
    let (ink, bg) = match n.kind {
        Kind::Question | Kind::Hypothesis | Kind::Prediction => (p.hyp, p.hyp_bg),
        Kind::Observation | Kind::Phenomenon | Kind::Verdict | Kind::Claim => {
            if p.bg.r() < 100 {
                (
                    Color32::from_rgb(95, 210, 183),
                    Color32::from_rgb(20, 52, 49),
                )
            } else {
                (
                    Color32::from_rgb(10, 114, 92),
                    Color32::from_rgb(227, 245, 239),
                )
            }
        }
        Kind::Gap | Kind::Card => (p.muted, p.bg),
        _ => (p.flow, p.flow_bg),
    };
    let galley = painter.layout_no_wrap(n.label.into(), FontId::proportional(12.5 * z), ink);
    let r = Rect::from_min_size(at, vec2(galley.size().x + 14. * z, 22. * z));
    painter.rect_filled(r, 5., bg);
    painter.galley(r.center() - galley.size() * 0.5, galley, ink);
    r
}

fn entry(
    ui: &mut Ui,
    n: &Node,
    id: &Id,
    p: &Palette,
    in_use: bool,
    selected: bool,
) -> egui::Response {
    let w = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(
        title(n).replace(['\n', '\r'], " "),
        FontId::proportional(14.),
        p.ink,
        w - 24.,
    );
    job.wrap.max_rows = 3;
    let text = ui.painter().layout_job(job);
    let context = (n.kind == Kind::Run && n.label == "评测结果") || (n.kind == Kind::Anomaly && n.label == "实验错误");
    let (r, hit) = ui.allocate_exact_size(
        vec2(w, text.size().y + if context { 91. } else { 52. }),
        Sense::click_and_drag(),
    );
    if !ui.is_rect_visible(r) && !hit.dragged() {
        return hit;
    }
    hit.dnd_set_drag_payload(Drag(id.clone()));
    let painter = ui.painter();
    let hot = hit.hovered() || hit.dragged();
    painter.rect_filled(r, 9., p.panel);
    painter.rect_stroke(
        r,
        9.,
        Stroke::new(
            if selected { 1.6 } else { 1. },
            if selected || hot { p.flow } else { p.line },
        ),
        StrokeKind::Inside,
    );
    let tag = badge(painter, r.min + vec2(11., 10.), n, p, 1.);
    if n.kind == Kind::MethodMap && tag.right() + 92. < r.right() {
        if let Some((_, count)) = n.meta.split_once('·') {
            painter.text(
                tag.right_center() + vec2(9., 0.),
                egui::Align2::LEFT_CENTER,
                count.trim(),
                FontId::proportional(12.),
                p.muted,
            );
        }
    }
    let tip = r.right_top() + vec2(-19., 21.);
    if in_use {
        painter.circle_filled(tip, 8., p.flow_bg);
        painter.line_segment(
            [tip + vec2(-3.5, 0.), tip + vec2(-1., 2.5)],
            Stroke::new(1.6, p.flow),
        );
        painter.line_segment(
            [tip + vec2(-1., 2.5), tip + vec2(4., -3.)],
            Stroke::new(1.6, p.flow),
        );
    } else {
        for x in [-2.4, 2.4] {
            for y in [-4.5, 0., 4.5] {
                painter.circle_filled(tip + vec2(x, y), 1.25, p.subtle);
            }
        }
    }
    if context {
        super::paint::text(
            painter,
            Rect::from_min_max(
                r.min + vec2(12., text.size().y + 44.),
                r.max - vec2(12., 4.),
            ),
            &n.body,
            12.5,
            p.muted,
            2,
            false,
        );
    }
    painter.galley(r.min + vec2(12., 39.), text, p.ink);
    hit.on_hover_text(format!(
        "{}\n{}",
        if context {
            format!("{}\n{}", title(n), n.body)
        } else {
            title(n).to_owned()
        },
        if in_use {
            "已在画布上，点按定位"
        } else {
            "点按加入，或拖到右侧画布"
        }
    ))
}

impl Canvas {
    pub fn methods(&mut self, db: &Db, space: &Db) {
        let groups = rc_core::card_library::frameworks(db, space);
        self.query.clear();
        self.filter = if groups.is_empty() {
            Filter::default()
        } else {
            Filter(Some(Kind::MethodMap), None)
        };
        if groups.len() == 1 {
            self.focus(groups.keys().next().unwrap());
        } else {
            self.focus("");
        }
    }

    #[allow(dead_code)]
    pub fn sidebar(&mut self, ui: &mut Ui, db: &Db, space: &Db) {
        let graph = self.index(ui, db, space);
        self.ensure(&graph);
        let all = graph.library_ids();
        let members = self.members(&graph);
        let p = Palette::from_ui(ui);
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.strong(theme::text("卡片库", 16.));
            let plain = self.query.trim().is_empty() && self.filter.0.is_none();
            if plain && !all.is_empty() {
                let closed = all
                    .iter()
                    .all(|id| self.layouts.folded.contains(&graph.nodes[*id].kind));
                if ui
                    .link(theme::text(
                        if closed {
                            "全部展开"
                        } else {
                            "全部折叠"
                        },
                        12.,
                    ))
                    .clicked()
                {
                    for &k in TYPES {
                        self.layouts.fold(k, !closed);
                    }
                    ui.ctx().request_repaint();
                }
            }
            if self.filter.0.is_some()
                && ui
                    .link(theme::text("显示全部", 12.))
                    .on_hover_text("清除分类限制，保留搜索词")
                    .clicked()
            {
                self.filter = Filter::default();
            }
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                vec2(width, 26.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect().expand(2.)));
                    self.filter.menu(ui, &graph, &all, width);
                },
            );
        });
        ui.add_space(2.);
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1., p.line))
            .corner_radius(7)
            .inner_margin(egui::Margin::symmetric(9, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let has = !self.query.is_empty();
                    let w = ui.available_width() - if has { 42. } else { 0. };
                    let at = ui.cursor().min + vec2(6., 8.);
                    ui.painter()
                        .circle_stroke(at, 4.6, Stroke::new(1.4, p.muted));
                    ui.painter().line_segment(
                        [at + vec2(3., 3.), at + vec2(7., 7.)],
                        Stroke::new(1.5, p.muted),
                    );
                    ui.add_space(19.);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text("搜索卡片")
                            .frame(Frame::NONE)
                            .desired_width((w - 23.).max(50.)),
                    );
                    if has && ui.small_button("×").clicked() {
                        self.query.clear();
                    }
                });
            });
        ui.add_space(3.);
        let query = self.query.trim().to_lowercase();
        let h = (ui.available_height() - 91.).max(68.);
        let mut groups: BTreeMap<Kind, Vec<&Id>> = BTreeMap::new();
        for id in all {
            let n = &graph.nodes[id];
            if self.filter.matches(&graph, id, &query) {
                groups.entry(n.kind).or_default().push(id);
            }
        }
        let mut drill = None;
        egui::ScrollArea::vertical()
            .id_salt(("card_library", self.filter, &query))
            .max_height(h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                for &kind in TYPES {
                    let Some(group) = groups.get_mut(&kind) else {
                        continue;
                    };
                    let compact = self.filter.0.is_none() && query.is_empty();
                    if self.filter.0.is_none() {
                        if compact {
                            group.sort_by_key(|id| *id != &self.center);
                        }
                        let closed = compact && self.layouts.folded.contains(&kind);
                        ui.horizontal(|ui| {
                            if compact {
                                let head = format!(
                                    "{}  {}   {}",
                                    if closed { "▸" } else { "▾" },
                                    category(kind),
                                    group.len()
                                );
                                if ui
                                    .add(
                                        egui::Button::new(
                                            theme::text(head, 13.).color(p.muted).strong(),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.layouts.fold(kind, !closed);
                                    ui.ctx().request_repaint();
                                }
                            } else {
                                ui.label(theme::text(category(kind), 12.5).color(p.muted).strong());
                            }
                            if compact && !closed && group.len() > 3 {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.link(theme::text("查看全部", 12.)).clicked() {
                                        drill = Some(kind);
                                    }
                                });
                            }
                        });
                        if closed {
                            continue;
                        }
                    }
                    for &id in group.iter().take(if compact { 3 } else { usize::MAX }) {
                        let n = &graph.nodes[id];
                        let hit = entry(
                            ui,
                            n,
                            id,
                            &p,
                            members.contains(id),
                            self.picked && self.selected == *id,
                        );
                        if self.reveal && self.center == *id {
                            hit.scroll_to_me(Some(Align::Center));
                        }
                        if hit.clicked() {
                            self.pending.set(Some(id.clone()));
                        }
                    }
                }
                if groups.is_empty() {
                    ui.weak(if graph.nodes.is_empty() {
                        "暂无卡片。可在右侧新建。"
                    } else {
                        "没有匹配的卡片"
                    });
                    if !graph.nodes.is_empty() && ui.link("查看全部卡片").clicked() {
                        self.filter = Filter::default();
                        self.query.clear();
                    }
                }
            });
        self.reveal = false;
        if let Some(k) = drill {
            self.filter = Filter(Some(k), None);
            self.reveal = true;
            ui.ctx().request_repaint();
        }
    }
}
