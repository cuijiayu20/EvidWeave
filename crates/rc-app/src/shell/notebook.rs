//! The default workspace is a single experiment document. Selection and unsent
//! text live in the window. Membership, values and edits all come from rc-core.
use super::*;
use crate::views::{
    comparisons::precise_value,
    project_tree::{
        desk::{cell, span},
        Edit, View,
    },
    tree_names::version_caption,
    JumpTarget as Jump,
};
use egui::{pos2, Align, Rect, Sense, Stroke};
use rc_core::{
    notebook::{self as data, Contrast, Entry, Sheet},
    Id,
};
use theme::{text, Palette};

#[derive(Default)]
pub(super) struct Notebook {
    pub selected: Option<Id>,
    pub version: Option<Id>,
    pub filter: String,
    drafts: BTreeMap<Id, Draft>,
    project: Option<PathBuf>,
    pending: BTreeMap<PathBuf, BTreeMap<Id, Draft>>,
    anchor: Option<Id>,
    reveal: bool,
    focus_search: bool,
    copied: Option<(Id, f64)>,
}
#[derive(Default)]
struct Draft {
    peek: Option<Id>,
    text: String,
    evidence: Option<Id>,
    focus: bool,
    error: Option<String>,
}

fn link_home(ui:&mut Ui)->bool{ui.link("←  项目总览").clicked()}
fn new_experiment() -> Jump {
    Jump::EditTree(Edit::Experiment(None))
}

fn actions(ui: &mut Ui, id: &str, jump: &mut Option<Jump>) {
    ui.set_min_width(140.);
    let new_label = format!("新建实验    {}", theme::shortcut("N"));
    for (label, action) in [
        (new_label.as_str(), new_experiment()),
        ("查看全部结果", Jump::ExperimentResults(id.into())),
        ("比较实验…", Jump::CompareExperiments(vec![id.into()])),
        ("记录指标比较", Jump::NewComparison(Some(id.into()))),
        ("失败样例", Jump::ExperimentErrors(id.into())),
        ("实验详情", Jump::Experiment(id.into())),
        ("编辑实验", Jump::EditTree(Edit::Record(id.into()))),
        ("关联版本和运行", Jump::EditExperimentLinks(id.into())),
    ] {
        if label == "实验详情" {
            ui.separator();
        }
        if ui.button(label).clicked() {
            *jump = Some(action);
            ui.close();
        }
    }
}

impl Notebook {
    pub fn switch(&mut self, root: &Path) {
        let mut pending = std::mem::take(&mut self.pending);
        if let Some(current) = self.project.take() {
            self.drafts.retain(|_, d| !d.text.trim().is_empty());
            if !self.drafts.is_empty() {
                pending.insert(current, std::mem::take(&mut self.drafts));
            }
        }
        *self = Self {
            project: Some(root.into()),
            drafts: pending.remove(root).unwrap_or_default(),
            pending,
            ..Default::default()
        };
    }
    pub fn select(&mut self, id: Id) {
        self.selected = Some(id);
        self.anchor = None;
        self.reveal = true;
        self.copied = None;
    }
    fn ensure(&mut self, db: &Db) {
        if self
            .selected
            .as_ref()
            .is_none_or(|id| !db.experiments.contains_key(id))
        {
            self.selected = data::index(db, "")
                .into_iter()
                .max_by_key(|e| e.updated)
                .map(|e| e.id);
            self.reveal = true;
        }
        if self
            .anchor
            .as_ref()
            .is_some_and(|id| !db.experiments.contains_key(id))
        {
            self.anchor = None;
        }
    }
    fn list(&mut self, ui: &mut Ui, db: &Db) -> Option<Jump> {
        self.ensure(db);
        let p = Palette::from_ui(ui);
        let mut jump = None;
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("查找实验或观察")
                .desired_width(f32::INFINITY)
                .margin(vec2(9., 7.)),
        );
        if self.focus_search {
            search.request_focus();
            self.focus_search = false;
        }
        if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.filter.clear();
            self.reveal = true;
        }
        let entries = data::index(db, &self.filter);
        let can_key =
            ui.memory(|m| m.top_modal_layer().is_none()) && !egui::Popup::is_any_open(ui.ctx());
        if can_key && !ui.ctx().text_edit_focused() {
            let at = entries
                .iter()
                .position(|e| self.selected.as_ref() == Some(&e.id));
            for (key, step) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    let idx = at.map_or(0, |n| n.saturating_add_signed(step));
                    if let Some(e) = entries.get(idx) {
                        self.select(e.id.clone());
                    }
                }
            }
            if self.anchor.is_some()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.anchor = None;
            }
        }
        if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            if let Some(e) = entries.first() {
                self.select(e.id.clone());
            }
        }
        ui.add_space(7.);
        ui.horizontal(|ui| {
            ui.add_space(4.);
            if self.anchor.is_some() {
                if ui.link("选择另一项 · 取消比较").clicked() {
                    self.anchor = None;
                }
            } else {
                ui.label(
                    text(format!("实验    {}", entries.len()), 13.)
                        .strong()
                        .color(p.muted),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(Button::new(text("＋", 19.).color(p.ink)).frame(false))
                    .on_hover_text(format!("新建实验   {}", theme::shortcut("N")))
                    .clicked()
                {
                    jump = Some(new_experiment());
                }
            });
        });
        ui.add_space(3.);
        let height = (ui.available_height() - 148.).max(50.);
        egui::ScrollArea::vertical()
            .id_salt("experiment_index")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                if entries.is_empty() && !self.filter.is_empty() {
                    if ui.link("没有匹配项，清空搜索").clicked() {
                        self.filter.clear();
                        self.reveal = true;
                    }
                }
                for Entry {
                    id, name, measured, ..
                } in entries
                {
                    let active = self.selected.as_ref() == Some(&id);
                    let marked = self.anchor.as_ref() == Some(&id);
                    let (r, hit) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::click());
                    if active && self.reveal {
                        hit.scroll_to_me(Some(Align::Center));
                        self.reveal = false;
                    }
                    if active || marked || hit.hovered() {
                        ui.painter().rect_filled(
                            r,
                            7,
                            if active || marked {
                                p.flow_bg
                            } else {
                                p.control_hover
                            },
                        );
                    }
                    if marked {
                        ui.painter().vline(
                            r.left() + 2.,
                            r.shrink(6.).y_range(),
                            Stroke::new(2.5, p.flow),
                        );
                    }
                    let pending = self
                        .drafts
                        .get(&id)
                        .is_some_and(|d| !d.text.trim().is_empty());
                    cell(
                        ui,
                        span(r, 10., r.width() - 18.),
                        &name,
                        14.,
                        if marked || active { p.flow } else { p.ink },
                    );
                    if pending || !measured {
                        ui.painter().circle_filled(
                            r.right_center() - vec2(9., 0.),
                            3.,
                            if pending { p.warn } else { p.subtle },
                        );
                    }
                    if hit.double_clicked() {
                        self.select(id.clone());
                        jump = Some(Jump::ExperimentResults(id.clone()));
                    } else if hit.clicked() {
                        if let Some(a) = self.anchor.take() {
                            if a != id {
                                jump = Some(Jump::CompareExperiments(vec![a, id.clone()]));
                            }
                        } else if ui.input(|i| i.modifiers.command) {
                            self.anchor = Some(id.clone());
                        } else {
                            self.select(id.clone());
                        }
                    }
                    hit.context_menu(|ui| actions(ui, &id, &mut jump));
                    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{name}{}\n双击查看全部结果 · {} 单击开始比较",
                            if pending {
                                " · 观察待保存"
                            } else if !measured {
                                " · 暂无实测指标"
                            } else {
                                ""
                            },
                            theme::CMD_KEY
                        ));
                }
            });
        jump
    }
}

impl App {
    pub(super) fn in_notebook(&self) -> bool {
        self.on_tree_home() && self.tree.progress.open && !self.tree.analysis
    }
    pub(super) fn book_keys(&mut self, ui: &mut Ui) {
        if !self.in_notebook() || egui::Popup::is_any_open(ui.ctx()) {
            return;
        }
        let typing = ui.ctx().text_edit_focused();
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            if self.in_studio() {
                if self.desk.has_catalog() {
                    self.set_sidebar_open(true);
                    self.desk.focus_search = true;
                } else if self.desk.mode == super::studio::Mode::Results
                    || self.desk.mode.collection()
                {
                    self.desk.focus_search = true;
                } else {
                    self.open_palette();
                }
            } else {
                self.set_sidebar_open(true);
                self.book.focus_search = true;
            }
        }
        if !typing && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
            if self.in_studio() && self.desk.has_catalog() {
                self.desk.trigger_new_note();
            } else if self.in_studio() && self.desk.mode == super::studio::Mode::Samples {
                self.desk.trigger_new_sample();
            } else {
                self.jump_from_tree(new_experiment());
            }
        }
    }
    pub(super) fn book_side(&mut self, ui: &mut Ui) {
        let Some((_, db)) = &self.project else { return };
        if let Some(mode) = self.desk.return_to {
            let label = if self.desk.reader.is_some() { "←  返回卡片" } else { "←  返回画布" };
            if ui.link(label).clicked() {
                self.desk.mode = mode;
                self.desk.return_to = None;
                return;
            }
        } else if link_home(ui) {
            self.studio_mode(super::studio::Mode::Home);
            return;
        }
        let action = self.book.list(ui, db);
        self.tree.context = self.book.selected.clone();
        if let Some(jump) = action {
            self.jump_from_tree(jump);
        }
    }

    pub(super) fn book_page(&mut self, ui: &mut Ui) {
        let Some((store, db)) = &mut self.project else {
            return;
        };
        self.book.ensure(db);
        let p = Palette::from_ui(ui);
        let Some(page) = self
            .book
            .selected
            .as_deref()
            .and_then(|id| data::sheet(db, id))
        else {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.32).max(8.));
                ui.heading("还没有实验");
                ui.add_space(12.);
                if theme::primary_button(ui, "新建第一个实验").clicked() {
                    self.jump_from_tree(new_experiment());
                }
                if ui.link("导入已有材料").clicked() {
                    self.dispatch(Action::Page(Page::Submissions));
                }
                if self.rail_hidden && ui.link("展开侧栏").clicked() {
                    self.rail_hidden = false;
                }
            });
            return;
        };
        self.tree.context = Some(page.id.clone());
        let mut jump = None;
        let mut save = false;
        let mut copied = false;
        let draft = self.book.drafts.entry(page.id.clone()).or_default();
        let labels: BTreeMap<_, _> = page
            .measurements
            .iter()
            .map(|m| &m.version)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|v| {
                let name = version_caption(db, v);
                let name = if name == "原模型" {
                    format!(
                        "原模型 · {}",
                        crate::views::tree_names::version_title(db, v)
                    )
                } else {
                    name
                };
                (v.clone(), name)
            })
            .collect();
        let rows = present(&page, &labels);
        let width = (ui.available_width() - 38.).clamp(210., 940.);
        let inset = ((ui.available_width() - width) / 2.).max(0.);
        let mut report = false;
        let now = ui.input(|i| i.time);
        let was_copied = self
            .book
            .copied
            .as_ref()
            .is_some_and(|(id, until)| *id == page.id && now < *until);
        ui.horizontal(|ui| {
            ui.add_space(inset.min(22.));
            let menu = ui.add(Button::new(text("操作  ▾", 14.)).frame(false));
            egui::Popup::menu(&menu).show(|ui| actions(ui, &page.id, &mut jump));
            if ui.available_width() > 300.
                && ui
                    .add(Button::new(text("比较…", 14.)).frame(false))
                    .on_hover_text("把当前实验和另一项实验放在一起")
                    .clicked()
            {
                jump = Some(Jump::CompareExperiments(vec![page.id.clone()]));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(inset.min(22.));
                if ui
                    .add(
                        Button::new(
                            text(
                                if was_copied {
                                    "已复制"
                                } else {
                                    "复制汇报"
                                },
                                13.,
                            )
                            .color(p.muted),
                        )
                        .frame(false),
                    )
                    .on_hover_text("复制实验目的、结果、对比表和观察，粘贴到研究笔记或周报")
                    .clicked()
                {
                    report = true;
                }
                let (_, drag) =
                    ui.allocate_exact_size(vec2(ui.available_width().max(1.), 26.), Sense::drag());
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            });
        });
        ui.add_space(5.);
        egui::ScrollArea::vertical()
            .id_salt(("notebook_sheet", &page.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space((inset - ui.spacing().item_spacing.x).max(0.));
                    ui.vertical(|ui| {
                        ui.set_width(width.min(ui.available_width()));
                        ui.add_space(18.);
                        ui.label(text(&page.title, 27.).strong().color(p.ink));
                        if !page.purpose.is_empty() && page.title != page.purpose {
                            ui.add_space(3.);
                            ui.label(text(&page.purpose, 15.).color(p.muted));
                        }
                        ui.add_space(17.);
                        if let Some(summary) = page.result.first() {
                            Frame::NONE
                                .fill(p.flow_bg)
                                .corner_radius(8)
                                .inner_margin(egui::Margin::symmetric(16, 13))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(text(summary, 16.).strong().color(p.ink));
                                });
                            ui.add_space(13.);
                        }
                        if page.result.len() > 1 || !page.design.is_empty() {
                            ui.push_id(&page.id, |ui| {
                                ui.collapsing(
                                    if page.result.len() > 1 {
                                        "实验设计与补充结果"
                                    } else {
                                        "实验设计"
                                    },
                                    |ui| {
                                        for s in
                                            page.design.iter().chain(page.result.iter().skip(1))
                                        {
                                            ui.label(s);
                                        }
                                    },
                                );
                            });
                            ui.add_space(6.);
                        }
                        if rows.is_empty() {
                            ui.weak("还没有实测结果");
                            if ui.link("关联版本和运行").clicked() {
                                jump = Some(Jump::EditExperimentLinks(page.id.clone()));
                            }
                        } else {
                            results(ui, &page, &rows, draft, &mut jump, &mut copied);
                        }
                        ui.add_space(20.);
                        save = journal(ui, &page, &rows, draft, &mut jump);
                        ui.add_space(64.);
                    });
                });
            });
        if draft.peek.is_none()
            && !ui.ctx().text_edit_focused()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|m| m.top_modal_layer().is_none())
            && draft.evidence.is_some()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space))
        {
            draft.peek = draft.evidence.clone();
        }
        preview(ui, &page, &rows, draft, &mut jump);
        if report {
            ui.ctx().copy_text(markdown(&page, &rows));
            copied = true;
        }
        if copied {
            self.book.copied = Some((page.id.clone(), now + 1.8));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(1850));
        }
        if save {
            match data::record(db, &page.id, draft.evidence.as_deref(), &draft.text)
                .and_then(|cmd| self.history.submit(store, db, cmd))
            {
                Ok(()) => {
                    *draft = Draft::default();
                    ui.ctx().request_repaint();
                }
                Err(msg) => draft.error = Some(msg),
            }
        }
        if let Some(target) = jump {
            self.jump_from_tree(target);
        }
    }
}

struct Row {
    key: Id,
    name: String,
    metric: String,
    left: String,
    right: String,
    change: String,
    number: Option<f64>,
    details: String,
    left_label: String,
    right_label: String,
    unit: String,
    run: Option<Id>,
}
fn labels_for(ids: &[Id], labels: &BTreeMap<Id, String>) -> String {
    ids.iter()
        .filter_map(|id| labels.get(id).cloned())
        .collect::<Vec<_>>()
        .join("、")
}
fn contrast(c: &Contrast, labels: &BTreeMap<Id, String>) -> Row {
    let a = &c.analysis;
    let fmt = |v: Option<f64>| {
        v.map(|n| precise_value(n, &c.unit))
            .unwrap_or_else(|| "—".into())
    };
    let left_label = labels_for(&c.left, labels);
    let right_label = labels_for(&c.right, labels);
    let delta = a
        .delta
        .map(|n| {
            if n != 0. && n.abs() < 0.0001 {
                format!("{n:+.2e}")
            } else {
                format!("{n:+.4}")
            }
        })
        .unwrap_or_else(|| "待核对".into());
    let details = [
        format!("参照    {left_label}\n比较    {right_label}"),
        c.detail.clone(),
        a.issues.join("\n"),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    Row {
        key: c.id.clone(),
        name: c.title.clone(),
        metric: c.metric.clone(),
        left: fmt(a.left_mean),
        right: fmt(a.right_mean),
        number: a.delta,
        change: delta,
        unit: a.delta_unit.clone(),
        details,
        left_label,
        right_label,
        run: None,
    }
}
fn present(page: &Sheet, labels: &BTreeMap<Id, String>) -> Vec<Row> {
    let mut rows = page
        .contrasts
        .iter()
        .map(|c| contrast(c, labels))
        .collect::<Vec<_>>();
    for m in &page.measurements {
        let e = &m.record;
        let label = labels.get(&m.version).cloned().unwrap_or_default();
        let role = rc_core::card_library::relations::role_name(m.role);
        let count = if e.sample_count > 0 {
            format!("{} 个样本", e.sample_count)
        } else {
            "样本量未登记".into()
        };
        let details = [
            format!("{role}    {label}"),
            e.protocol.clone(),
            count.clone(),
            e.eval_script_version.clone(),
        ]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
        rows.push(Row {
            key: e.eval_id.clone(),
            name: format!("{} · {}", m.slice, e.metric),
            metric: e.metric.clone(),
            left: match m.role {
                rc_core::RunRole::Treatment => label.clone(),
                rc_core::RunRole::Reference => format!("参考 · {label}"),
                rc_core::RunRole::Control => format!("对照 · {label}"),
            },
            right: precise_value(e.value, &m.unit),
            change: count,
            number: None,
            details,
            left_label: label,
            right_label: role.into(),
            unit: m.unit.clone(),
            run: Some(m.run.clone()),
        });
    }
    rows
}
impl Row {
    fn open(&self) -> Jump {
        if let Some(r) = &self.run {
            Jump::RunEval {
                run_id: r.clone(),
                eval_id: Some(self.key.clone()),
            }
        } else {
            Jump::Comparison(self.key.clone())
        }
    }
    fn summary(&self) -> String {
        if self.run.is_some() {
            format!(
                "{} · {} · {}  {}  {}",
                self.name, self.right_label, self.left, self.right, self.change
            )
        } else {
            format!(
                "{}    {} {} → {} {}    {} {}",
                self.name,
                self.left_label,
                self.left,
                self.right_label,
                self.right,
                self.change,
                self.unit
            )
        }
    }
}
fn results(
    ui: &mut Ui,
    page: &Sheet,
    items: &[Row],
    draft: &mut Draft,
    jump: &mut Option<Jump>,
    copied: &mut bool,
) {
    let p = Palette::from_ui(ui);
    let id = ui.scope_id().with(("result_mode", &page.id));
    let mut raw = page.contrasts.is_empty() || ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    ui.horizontal(|ui| {
        if page.contrasts.is_empty() {
            ui.label(text("实测结果", 17.).strong());
        } else {
            for (raw_mode, label) in [(false, "结果对比"), (true, "原始评测")] {
                let on = raw == raw_mode;
                let res = ui.add(
                    Button::new(
                        text(label, if on { 17. } else { 14. })
                            .strong()
                            .color(if on { p.ink } else { p.muted }),
                    )
                    .frame(false),
                );
                if on {
                    ui.painter().hline(
                        res.rect.x_range(),
                        res.rect.bottom() + 2.,
                        Stroke::new(2., p.flow),
                    );
                }
                if res.clicked() {
                    raw = raw_mode;
                    ui.data_mut(|d| d.insert_temp(id, raw));
                }
            }
        }
    });
    ui.add_space(9.);
    let rows = if raw {
        &items[page.contrasts.len()..]
    } else {
        &items[..page.contrasts.len()]
    };
    let Some(first) = rows.first() else {
        ui.weak("暂无评测");
        return;
    };
    let uniform = !raw && rows.iter().all(|r| r.unit == first.unit);
    let same_metric =
        !raw && !first.metric.is_empty() && rows.iter().all(|r| r.metric == first.metric);
    let extent = if uniform && same_metric {
        rows.iter()
            .filter_map(|r| r.number)
            .map(f64::abs)
            .fold(0., f64::max)
    } else {
        0.
    };
    fn compact_label(s: &str) -> &str {
        let head = s.split(" · ").next().unwrap_or(s);
        if head == "原模型" && !s.contains('、') {
            return head;
        }
        if !s.contains('、')
            && head.starts_with('v')
            && head.chars().nth(1).is_some_and(|c| c.is_ascii_digit())
        {
            head
        } else {
            s
        }
    }
    let same_versions = !raw
        && rows
            .iter()
            .all(|r| r.left_label == first.left_label && r.right_label == first.right_label);
    let left = if same_versions {
        format!("参照 · {}", compact_label(&first.left_label))
    } else {
        "参照".into()
    };
    let right = if same_versions {
        format!("比较 · {}", compact_label(&first.right_label))
    } else {
        "比较".into()
    };
    let w = ui.available_width();
    let graph = extent > 0. && w >= 655.;
    let split = if graph { w - 116. } else { w };
    let last = if w >= 740. {
        132.
    } else {
        (w * 0.206).min(114.)
    };
    let num = (w * 0.155).clamp(58., 113.);
    let start = (split - last - 2. * num).max(0.);
    let columns = [
        (10., start - 7.),
        (start, split - last - num - 4.),
        (split - last - num, split - last - 4.),
        (split - last, split - 4.),
    ];
    let unit = if uniform && !first.unit.is_empty() {
        format!("变化 / {}", first.unit)
    } else {
        "变化".into()
    };
    let heads = if raw {
        ["评测条件与指标", "版本", "数值", "样本量"]
    } else {
        [
            if same_metric {
                &first.metric
            } else {
                "比较内容"
            },
            &left,
            &right,
            &unit,
        ]
    };
    let (h, _) = ui.allocate_exact_size(vec2(w, 30.), Sense::hover());
    ui.painter().rect_filled(h, 5, p.bg);
    let mut header = columns;
    if !raw && !same_versions && start > 270. {
        cell(ui, span(h, start - 106., start - 7.), "版本", 12.5, p.muted);
        header[0].1 -= 105.;
    }
    for (s, (l, r)) in heads.iter().zip(header) {
        cell(ui, span(h, l, r), s, 12.5, p.muted);
    }
    if graph {
        cell(ui, span(h, split, w), "变化幅度", 12.5, p.muted);
    }
    let expand = id.with(raw);
    let mut all = ui.data(|d| d.get_temp::<bool>(expand).unwrap_or(false));
    let n = if all {
        rows.len()
    } else {
        if rows.len() <= 8 {
            rows.len()
        } else {
            6
        }
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        for row in rows.iter().take(n) {
            let active = draft.evidence.as_ref() == Some(&row.key);
            let (rect, hit) = ui.allocate_exact_size(vec2(w, 37.), Sense::click());
            let pale = if active { p.flow_bg } else { p.bg };
            if active || hit.hovered() {
                ui.painter().rect_filled(rect, 4, pale);
            }
            ui.painter()
                .hline(rect.x_range(), rect.bottom(), Stroke::new(0.65, p.line));
            let color = match row.number {
                Some(n) if n > 0. => p.flow,
                Some(n) if n < 0. => p.warn,
                Some(_) => p.ink,
                None => p.muted,
            };
            let change = if raw || uniform || row.unit.is_empty() {
                row.change.clone()
            } else {
                format!("{} {}", row.change, row.unit)
            };
            let mut label = row.name.clone();
            if same_metric {
                if let Some(t) = label.strip_suffix(&format!(" · {}", first.metric)) {
                    label = t.to_owned();
                }
            } else if !raw && !label.contains(&row.metric) && !row.metric.is_empty() {
                label = format!("{label} · {}", row.metric);
            }
            let mut cols = columns;
            if !raw && !same_versions && start > 270. {
                let a = compact_label(&row.left_label);
                let b = compact_label(&row.right_label);
                let versions = if a == b {
                    a.to_owned()
                } else {
                    format!("{a} → {b}")
                };
                cell(
                    ui,
                    span(rect, start - 106., start - 7.),
                    &versions,
                    12.,
                    p.muted,
                );
                cols[0].1 -= 105.;
            }
            for ((s, c), (l, r)) in [
                (&label, if active { p.flow } else { p.ink }),
                (&row.left, p.muted),
                (&row.right, p.ink),
                (&change, color),
            ]
            .into_iter()
            .zip(cols)
            {
                cell(ui, span(rect, l, r), s, 14., c);
            }
            if graph {
                let mid = pos2(rect.right() - 61., rect.center().y);
                ui.painter().vline(
                    mid.x,
                    rect.shrink(8.).y_range(),
                    Stroke::new(1., p.border_strong),
                );
                if let Some(v) = row.number {
                    let dx = (v / extent) as f32 * 49.;
                    ui.painter().rect_filled(
                        Rect::from_two_pos(mid - vec2(0., 4.), mid + vec2(dx, 4.)),
                        2,
                        color,
                    );
                }
            }
            if hit.double_clicked() {
                draft.peek = Some(row.key.clone());
            } else if hit.clicked() {
                draft.evidence = (!active).then(|| row.key.clone());
                draft.error = None;
            }
            hit.context_menu(|ui| {
                if ui.button("快速查看").clicked() {
                    draft.peek = Some(row.key.clone());
                    ui.close();
                }
                if ui.button("记录观察").clicked() {
                    draft.evidence = Some(row.key.clone());
                    draft.focus = true;
                    ui.close();
                }
                if ui.button("复制这条结果").clicked() {
                    ui.ctx()
                        .copy_text(format!("{}\n{}", row.summary(), row.details));
                    *copied = true;
                    ui.close();
                }
                if ui.button("查看原始记录").clicked() {
                    *jump = Some(row.open());
                    ui.close();
                }
            });
            hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "{}\n{}\n\n单击选为依据 · 双击或选中后按空格预览",
                    row.summary(),
                    row.details
                ));
        }
    });
    if rows.len() > 8 {
        if ui
            .link(if all {
                "收起".to_owned()
            } else {
                format!("显示其余 {} 条", rows.len() - 6)
            })
            .clicked()
        {
            all = !all;
            ui.data_mut(|d| d.insert_temp(expand, all));
        }
    }
}
fn journal(
    ui: &mut Ui,
    page: &Sheet,
    rows: &[Row],
    draft: &mut Draft,
    jump: &mut Option<Jump>,
) -> bool {
    let p = Palette::from_ui(ui);
    ui.label(text("观察记录", 17.).strong().color(p.ink));
    ui.add_space(5.);
    let mut save = false;
    ui.push_id(("journal", &page.id), |ui| {
        if let Some(id) = &draft.evidence {
            let summary = rows
                .iter()
                .find(|r| &r.key == id)
                .map(Row::summary)
                .unwrap_or_else(|| "所选结果已失效".into());
            ui.horizontal(|ui| {
                if ui.small_button("×").on_hover_text("取消引用").clicked() {
                    draft.evidence = None;
                    draft.error = None;
                }
                ui.add(egui::Label::new(text(&summary, 13.).color(p.flow)).truncate())
                    .on_hover_text(summary);
            });
        }
        let lines = if draft.text.is_empty() { 1 } else { 2 };
        let input = ui.scope_id().with("note");
        let key = ui.memory(|m| m.has_focus(input))
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let res = ui.add(
            egui::TextEdit::multiline(&mut draft.text)
                .id(input)
                .margin(vec2(13., 10.))
                .hint_text(if draft.evidence.is_some() {
                    "写下对这条结果的观察…"
                } else {
                    "写下观察…    可以先点选上方结果作为依据"
                })
                .desired_width(f32::INFINITY)
                .desired_rows(lines),
        );
        if draft.focus {
            res.request_focus();
            res.scroll_to_me(Some(Align::Center));
            draft.focus = false;
        }
        if !draft.text.trim().is_empty() {
            ui.horizontal(|ui| {
                save = theme::primary_button(ui, "保存观察").clicked() || key;
                ui.weak(if cfg!(target_os = "macos") {
                    "⌘ Enter"
                } else {
                    "Ctrl+Enter"
                });
                if let Some(error) = &draft.error {
                    ui.colored_label(p.bad, error);
                }
            });
        }

        for o in &page.observations {
            ui.add_space(4.);
            ui.horizontal_top(|ui| {
                let time = rc_core::format_timestamp_ms(o.created_at);
                let stamp = time.get(5..10).unwrap_or(&time);
                let link = ui.add(Button::new(text(stamp, 13.).color(p.muted)).frame(false));
                if link
                    .on_hover_text(format!("{time} · 查看观察详情"))
                    .clicked()
                {
                    draft.peek = Some(o.id.clone());
                }
                ui.vertical(|ui| {
                    let res = ui.add(
                        egui::Label::new(text(&o.text, 15.).color(p.ink))
                            .wrap()
                            .sense(Sense::click()),
                    );
                    if res.double_clicked() {
                        draft.peek = Some(o.id.clone());
                    }
                    res.context_menu(|ui| {
                        if ui.button("查看观察详情").clicked() {
                            *jump = Some(Jump::Observation(o.id.clone()));
                            ui.close();
                        }
                        if ui.button("复制文字").clicked() {
                            ui.ctx().copy_text(o.text.clone());
                            ui.close();
                        }
                    });
                    for row in o
                        .evidence
                        .iter()
                        .filter_map(|id| rows.iter().find(|r| r.key == *id))
                        .take(1)
                    {
                        let label = format!("依据 · {}", row.name);
                        if ui
                            .add(
                                Button::new(text(label, 12.5).color(p.flow))
                                    .frame(false)
                                    .truncate(),
                            )
                            .on_hover_text(row.summary())
                            .clicked()
                        {
                            draft.peek = Some(row.key.clone());
                        }
                    }
                });
            });
        }
    });
    save
}
fn markdown(page: &Sheet, rows: &[Row]) -> String {
    let clean = |s: &str| s.replace('|', "\\|").replace(['\n', '\r'], " ");
    let mut out = format!("# {}\n\n{}\n\n", page.title, page.purpose);
    for s in &page.result {
        out += s;
        out += "\n\n";
    }
    if !page.contrasts.is_empty() {
        out += "| 比较内容 | 参照 | 比较 | 变化 |\n|---|---|---|---|\n";
        for r in rows.iter().filter(|r| r.run.is_none()) {
            out += &format!(
                "| {} | {} {} | {} {} | {} {} |\n",
                clean(&r.name),
                clean(&r.left_label),
                r.left,
                clean(&r.right_label),
                r.right,
                r.change,
                clean(&r.unit)
            );
            if r.number.is_none() {
                out += &format!("| 核对原因 | {} | | |\n", clean(&r.details));
            }
        }
    } else if !rows.is_empty() {
        out += "| 评测条件与指标 | 版本 | 数值 | 样本量 |\n|---|---|---|---|\n";
        for r in rows {
            out += &format!(
                "| {} | {} · {} | {} | {} |\n",
                clean(&r.name),
                r.right_label,
                clean(&r.left),
                r.right,
                r.change
            );
        }
    }
    if !page.observations.is_empty() {
        out += "\n## 观察记录\n\n";
        for o in &page.observations {
            out += &format!("- {}\n", o.text);
            for r in o
                .evidence
                .iter()
                .filter_map(|id| rows.iter().find(|r| &r.key == id))
            {
                out += &format!("  - 依据 · {}\n", r.summary());
            }
        }
    }
    out
}

// Keep the project menu in one place, irrespective of the current workspace.
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Destination {
    Mode(super::studio::Mode),
    Results,
    Section(Option<View>),
    Page(Page),
    Progress,
    Search,
}
impl Destination {
    pub(super) fn title(self)->&'static str {
        match self {
            Self::Mode(m)=>m.name(),
            Self::Results=>"实验记录",
            Self::Section(None)=>"指标明细",
            Self::Section(Some(View::Versions))=>"版本树",
            Self::Section(Some(View::Questions))=>"问题树",
            Self::Section(Some(View::Experiments))=>"实验树",
            Self::Section(Some(View::Components))=>"组件目录",
            Self::Page(Page::Compare)=>"领域与理想模型",
        Self::Page(Page::Claims)=>"结论与决策",
        Self::Page(Page::Submissions)=>"导入材料",
            Self::Page(Page::Outputs)=>"导出成果",
            Self::Page(Page::Statistics)=>"统计分析",
            Self::Page(p)=>p.name(),
            Self::Progress=>"研究进展",
            Self::Search => if cfg!(target_os = "macos") {
                "搜索卡片    ⌘K"
            } else {
                "搜索卡片    Ctrl+K"
            },
        }
    }
}
pub(super) fn destinations(ui:&mut Ui,current:Destination)->Option<Destination>{
    use super::studio::Mode;
    use Destination as D;
    ui.set_min_width(176.);
    let mut target=None;
    let groups=[
        ("追踪",&[D::Section(Some(View::Versions)),D::Section(Some(View::Questions)),D::Section(Some(View::Experiments)),D::Section(Some(View::Components))][..]),
        ("视图",&[D::Mode(Mode::Home),D::Mode(Mode::Study),D::Results,D::Mode(Mode::Samples),D::Mode(Mode::Phenomena),D::Mode(Mode::Hypotheses),D::Mode(Mode::Methods),D::Mode(Mode::Collections),D::Progress,D::Page(Page::Statistics),D::Page(Page::Metro)][..]),
        ("画布",&[D::Mode(Mode::Mixed),D::Mode(Mode::Reasoning),D::Mode(Mode::Lab)][..]),
        ("研究",&[D::Page(Page::Compare),D::Page(Page::Domain),D::Page(Page::Ideal),D::Page(Page::Research),D::Page(Page::Claims)][..]),
        ("工具",&[D::Page(Page::Submissions),D::Page(Page::Outputs),D::Search][..]),
    ];
    egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height()-125.).clamp(220.,690.)).show(ui,|ui|{
        for (group,items) in groups {
            ui.weak(group);
            for &item in items {
                if ui.selectable_label(current==item,item.title()).clicked(){target=Some(item);ui.close();}
            }
            ui.separator();
        }
        if ui.button("刷新卡片与总览").clicked(){
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::unique("refresh-cards"),true));
            ui.ctx().request_repaint();ui.close();
        }
    });
    target
}
pub(super) fn views_menu(ui:&mut Ui,current:Destination)->Option<Destination>{
    let mut target=None;
    let hit=ui.add(Button::new(text(format!("{}  ▾",current.title()),14.)).frame(false));
    egui::Popup::menu(&hit).show(|ui|target=destinations(ui,current));
    target
}
impl App {
    pub(super) fn current_destination(&self)->Destination{
        if self.in_studio(){return if self.desk.mode==super::studio::Mode::Results{Destination::Results}else{Destination::Mode(self.desk.mode)};}
        if self.in_notebook(){return Destination::Section(None);}
        if self.page==Page::Overview {
            if self.tree.analysis{return Destination::Progress;}
            if let Some((_,db))=&self.project{return Destination::Section(self.tree.section(db));}
        }
        if matches!((&self.page,&self.focus),(Page::RunsCompare,Some(Focus::Experiment(_)))|(Page::Experiments,Some(Focus::Version{lineage:None,..}))) {return Destination::Results;}
        Destination::Page(self.page)
    }
    pub(super) fn show_place(&mut self, place: Destination) {
        if place==Destination::Page(Page::Metro) {
            self.dispatch(Action::Page(Page::Metro));
            return;
        }
        self.sheet=None;
        let experiment=self.focus.as_ref().and_then(Focus::experiment).map(str::to_owned)
            .or_else(||self.choices.experiment.clone())
            .or_else(||self.book.selected.clone());
        match place {
            Destination::Mode(m)=>self.studio_mode(m),
            Destination::Section(None)=>{
                if let Some(id)=experiment {self.book.select(id);}
                self.studio_mode(super::studio::Mode::Book);
            }
            Destination::Results=>{
                if let Some(v)=self.focus.as_ref().and_then(Focus::version).map(str::to_owned){
                    self.desk.view_model=self.project.as_ref().and_then(|(_,db)|db.versions.get(&v)).and_then(|v|v.baseline_id.clone());
                    self.desk.view_version=Some(v);
                }
                self.studio_mode(super::studio::Mode::Results);
            }
            Destination::Page(p) => {
                if p == Page::Statistics {
                    self.statistics.path = false;
                }
                self.dispatch(Action::Page(p));
            }
            Destination::Section(v) => self.go_section(v),
            Destination::Progress => {
                self.go_section(None);
                self.tree.analysis = true;
            }
            Destination::Search => self.open_palette(),
        }
    }
    pub(super) fn version_peek(&mut self, ui: &mut Ui) {
        let Some((_, db)) = &self.project else { return };
        let Some(version) = self.book.version.as_ref() else {
            return;
        };
        let sections = data::by_version(db, version);
        let mut close = false;
        let mut open = None;
        let mut advanced = None;
        let modal = theme::modal(ui.ctx(), egui::Id::unique(("version-quick-look", version))).show(
            ui.ctx(),
            |ui| {
                let p = Palette::from_ui(ui);
                let width = (ui.ctx().content_rect().width() - 98.).clamp(220., 780.);
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.label(text("版本实测", 13.).color(p.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button("关闭").clicked();
                        if let Some(action) = crate::views::project_tree::architecture(db, version)
                        {
                            if ui.link("查看结构").clicked() {
                                advanced = Some(action);
                            }
                        }
                    });
                });
                ui.label(text(crate::views::tree_names::version_title(db, version), 21.).strong());
                ui.add_space(9.);
                if sections.is_empty() {
                    ui.weak("这个版本还没有关联实验。");
                }
                let limit = (ui.ctx().content_rect().height() - 228.).max(100.);
                let content = sections
                    .iter()
                    .map(|g| 55. + g.rows.len().max(1) as f32 * 35.)
                    .sum::<f32>();
                egui::ScrollArea::vertical()
                    .min_scrolled_height(content.min(limit))
                    .max_height(limit)
                    .id_salt(("version-results", version))
                    .show(ui, |ui| {
                        for group in &sections {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(text(&group.title, 16.).strong());
                                ui.label(text(&group.role, 13.).color(p.muted));
                                if ui.link("实验报告").clicked() {
                                    open = Some(group.id.clone());
                                }
                            });
                            if group.rows.is_empty() {
                                ui.weak("暂无实测指标");
                            }
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.;
                                for m in &group.rows {
                                    let v = &m.record;
                                    let s = precise_value(v.value, &m.unit);
                                    let title = format!("{} · {}", m.slice, v.metric);
                                    let role = rc_core::card_library::relations::role_name(m.role);
                                    let count = if v.sample_count == 0 {
                                        String::new()
                                    } else {
                                        format!("{} 个样本", v.sample_count)
                                    };
                                    let condition = if role == group.role.as_str() {
                                        [v.protocol.as_str(), count.as_str()]
                                            .into_iter()
                                            .filter(|s| !s.is_empty())
                                            .collect::<Vec<_>>()
                                            .join(" · ")
                                    } else {
                                        format!("{role} · {}", v.protocol)
                                    };
                                    let (rect, hit) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 35.),
                                        Sense::click(),
                                    );
                                    if hit.hovered() {
                                        ui.painter().rect_filled(rect, 5, p.flow_bg);
                                    }
                                    let w = rect.width();
                                    let split = if w > 540. { w * 0.42 } else { w - 110. };
                                    cell(ui, span(rect, 6., split - 4.), &title, 14., p.ink);
                                    if w > 540. {
                                        cell(
                                            ui,
                                            span(rect, split, w - 122.),
                                            &condition,
                                            13.,
                                            p.muted,
                                        );
                                    }
                                    cell(ui, span(rect, w - 110., w), &s, 15., p.flow);
                                    if hit.double_clicked() {
                                        advanced = Some(Jump::RunEval {
                                            run_id: m.run.clone(),
                                            eval_id: Some(v.eval_id.clone()),
                                        });
                                    }
                                    hit.context_menu(|ui| {
                                        if ui.button("复制数值").clicked() {
                                            ui.ctx().copy_text(s.clone());
                                            ui.close();
                                        }
                                        if ui.button("复制结果和条件").clicked() {
                                            ui.ctx().copy_text(format!(
                                                "{}\n{}\n{title}  {s}  {condition}",
                                                crate::views::tree_names::version_title(
                                                    db, version
                                                ),
                                                group.title
                                            ));
                                            ui.close();
                                        }
                                    });
                                    hit.on_hover_text(format!(
                                        "{title}  {s}\n{condition}\n{}\n双击查看原始评测",
                                        v.eval_script_version
                                    ));
                                }
                            });
                            ui.add_space(9.);
                        }
                    });
            },
        );
        if close || modal.should_close() || open.is_some() || advanced.is_some() {
            if let Some(e) = open {
                crate::views::graph_canvas::request(ui,crate::views::graph_canvas::Inspect::Related(e,Some(version.clone())));
            }
            self.book.version = None;
        }
        if let Some(action) = advanced {
            self.jump_from_tree(action);
        }
    }
}
fn preview(ui: &mut Ui, page: &Sheet, rows: &[Row], draft: &mut Draft, jump: &mut Option<Jump>) {
    let Some(id) = draft.peek.as_ref() else {
        return;
    };
    let row = rows.iter().find(|r| &r.key == id);
    let obs = page.observations.iter().find(|o| &o.id == id);
    if row.is_none() && obs.is_none() {
        draft.peek = None;
        return;
    }
    let mut close = false;
    let mut pin = false;
    let modal =
        theme::modal(ui.ctx(), egui::Id::unique(("peek", &page.id, id))).show(ui.ctx(), |ui| {
            let p = Palette::from_ui(ui);
            ui.set_width((ui.ctx().content_rect().width() - 86.).clamp(212., 620.));
            ui.horizontal(|ui| {
                if ui.button("关闭").clicked() {
                    close = true;
                }
                ui.add(egui::Label::new(text(&page.title, 14.).color(p.muted)).truncate());
            });
            ui.add_space(12.);
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 235.).max(112.))
                .show(ui, |ui| {
                    if let Some(r) = row {
                        ui.label(text(&r.name, 19.).strong());
                        ui.add_space(6.);
                        if r.run.is_some() {
                            ui.label(text(&r.right, 24.).strong().color(p.flow));
                        } else {
                            ui.label(
                                text(
                                    format!(
                                        "{}  →  {}     {} {}",
                                        r.left, r.right, r.change, r.unit
                                    ),
                                    21.,
                                )
                                .strong()
                                .color(p.flow),
                            );
                        }
                        ui.add_space(8.);
                        ui.label(&r.details);
                    }
                    if let Some(o) = obs {
                        ui.label(text(&o.text, 17.).strong());
                        for s in [&o.conditions, &o.judgment, &o.source] {
                            if !s.trim().is_empty() {
                                ui.label(s);
                            }
                        }
                        for r in o
                            .evidence
                            .iter()
                            .filter_map(|e| rows.iter().find(|r| r.key == *e))
                        {
                            ui.separator();
                            ui.label(text(r.summary(), 15.).strong().color(p.flow));
                            ui.label(&r.details);
                        }
                    }
                });
            ui.add_space(15.);
            ui.horizontal(|ui| {
                if let Some(r) = row {
                    pin = theme::primary_button(ui, "据此记录").clicked();
                    if ui.button("复制").clicked() {
                        ui.ctx()
                            .copy_text(format!("{}\n{}", r.summary(), r.details));
                        close = true;
                    }
                    if ui.link("完整记录").clicked() {
                        *jump = Some(r.open());
                    }
                } else if let Some(o) = obs {
                    if ui.button("编辑观察").clicked() {
                        *jump = Some(Jump::Observation(o.id.clone()));
                    }
                }
            });
        });
    if pin {
        draft.evidence = Some(id.clone());
        draft.focus = true;
    }
    if close || pin || modal.should_close() || jump.is_some() {
        draft.peek = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notebook_journal_select_type_save_and_switch() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(
            &ctx,
            Options {
                space: Some(root.path().to_owned()),
                demo: true,
                page: Some(crate::StartPage::Work(Page::Overview)),
                ..Default::default()
            },
        )
        .unwrap();
        app.desk.mode=super::super::studio::Mode::Book;
        app.book.select("exp_distinguish".into());
        let frame = |app: &mut App, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1250., 1200.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| app.content(ui));
                },
            )
        };
        let locate = |out: &egui::FullOutput, label: &str| {
            out.shapes
                .iter()
                .find_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    let r = Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
                    (r.is_positive() && t.galley.text().contains(label)).then_some(r.center())
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        let click = |app: &mut App, pos| {
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::default(),
                        },
                    ],
                );
            }
        };
        let sheet = data::sheet(&app.project.as_ref().unwrap().1, "exp_distinguish").unwrap();
        let rows = present(&sheet, &BTreeMap::new());
        let first = rows.first().unwrap();
        assert!(markdown(&sheet, &rows).contains(&first.right));
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
        let pos = locate(
            &out,
            if first.run.is_some() {
                "样本量"
            } else {
                "变化"
            },
        );
        click(&mut app, pos + vec2(0., 38.));
        let out = frame(&mut app, vec![]);
        assert_eq!(
            app.book.drafts["exp_distinguish"].evidence.as_ref(),
            Some(&first.key)
        );
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        };
        frame(&mut app, vec![key(Key::Space)]);
        assert!(app.book.drafts["exp_distinguish"].peek.is_some());
        frame(&mut app, vec![]);
        frame(&mut app, vec![key(Key::Escape)]);
        assert!(app.book.drafts["exp_distinguish"].peek.is_none());
        assert!(app.in_notebook());
        frame(&mut app, vec![]);
        click(&mut app, locate(&out, "写下对这条结果"));
        frame(&mut app, vec![egui::Event::Text("查验单独的观察".into())]);
        app.book.select("exp_verify".into());
        frame(&mut app, vec![]);
        assert_eq!(app.book.drafts["exp_verify"].text, "");
        app.book.select("exp_distinguish".into());
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
        click(&mut app, locate(&out, "保存观察"));
        let (store, _) = app.project.as_ref().unwrap();
        let saved = store.load().unwrap().0;
        let o = saved
            .observations
            .values()
            .find(|o| o.text == "查验单独的观察")
            .unwrap();
        assert_eq!(o.experiment_ids, ["exp_distinguish"]);
        assert_eq!(o.evidence, [first.key.clone()]);
        assert_eq!(app.book.drafts["exp_distinguish"].text, "");
        app.show_place(Destination::Section(Some(View::Versions)));
        app.book.version = Some("mv_a1".into());
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![key(Key::Escape)]);
        assert!(app.book.version.is_none());
        app.show_place(Destination::Section(None));
        assert!(app.in_notebook());
        assert_eq!(app.book.selected.as_deref(), Some("exp_distinguish"));
    }
}
