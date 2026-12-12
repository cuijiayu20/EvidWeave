//! The experiment is the unit of navigation. Provenance is optional and never splits the card.
use super::{
    badge,
    error_image_io::{load_picture, reopen_picture},
    experiment_scope::{experiment_name, run_summary, seed_label},
    image_anomaly::{Draft, Preview},
    tree_names::version_title,
    JumpTarget as Jump,
};
use crate::{
    history::{Change, Command, Submit},
    theme::{self, Palette},
};
use egui::{
    vec2, Align, ComboBox, Context, Frame, Layout, ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use rc_core::{
    issues::{for_experiment, summary, ExperimentIssue, IssueKind as K},
    new_id, Anomaly, Db, Id, Kind, Store,
};
use rc_core::card_library::relations::{issues as scoped_rows,versions,runs};

pub(super) fn summary_card(ui: &mut Ui, db: &Db, eid: &str, version: Option<&str>) -> bool {
    use super::project_tree::desk::{cell, span};
    let p = Palette::from_ui(ui);
    let rows = scoped_rows(db, eid, version);
    if rows.is_empty() && version.is_some() { return false; }
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::click());
    let hot = hit.hovered();
    let paint = ui.painter();
    paint.rect_filled(r, 8., if hot { p.flow_bg } else { p.panel });
    paint.rect_stroke(
        r,
        8.,
        Stroke::new(1., if hot { p.flow } else { p.line }),
        egui::StrokeKind::Inside,
    );
    let name = if version.is_some() {
        "本版错误"
    } else {
        "实验错误"
    };
    let title = format!("{name}  ·  {}", rows.len());
    let width = r.width();
    let text = summary(&rows);
    cell(
        ui,
        span(r, 12., 125_f32.min(width - 96.)),
        &title,
        14.,
        if rows.is_empty() { p.muted } else { p.ink },
    );
    cell(ui, span(r, 128., width - 108.), &text, 13., p.muted);
    cell(
        ui,
        span(r, width - 94., width - 4.),
        if rows.is_empty() {
            "＋ 记录错误"
        } else {
            "查看错误 →"
        },
        14.,
        p.flow,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if text.is_empty() {
            "为这个实验记录图像、文本、数据、数值或 Loss 异常".into()
        } else {
            text
        })
        .clicked()
}

pub(super) fn run_label(db: &Db, id: &str) -> String {
    db.runs.get(id).map_or_else(
        || "来源缺失".into(),
        |r| format!("{} · {}", run_summary(db, r), seed_label(r)),
    )
}

pub(super) fn source_picker(ui: &mut Ui, db: &Db, eid: &str, version: &mut Id, run: &mut Id) {
    let options = versions(db, eid);
    if options.is_empty() {
        return;
    }
    let before = version.clone();
    let label = if version.is_empty() {
        "整个实验 · 可选具体版本".to_owned()
    } else {
        version_title(db, version)
    };
    ComboBox::from_id_salt("error_version")
        .width(ui.available_width())
        .truncate()
        .selected_text(&label)
        .show_ui(ui, |ui| {
            ui.set_max_width(510.);
            ui.selectable_value(version, Id::new(), "整个实验");
            for v in options {
                ui.selectable_value(version, v.clone(), version_title(db, v));
            }
        })
        .response
        .on_hover_text(label);
    if *version != before {
        run.clear();
    }
    if version.is_empty() {
        return;
    }
    let matching=runs(db,eid,Some(version));
    if matching.is_empty() {
        return;
    }
    ui.collapsing("追溯到某次测量（可选）", |ui| {
        let caption = if run.is_empty() {
            "不区分次数".into()
        } else {
            run_label(db, run)
        };
        ComboBox::from_id_salt("issue_source")
            .width(ui.available_width())
            .truncate()
            .selected_text(caption)
            .show_ui(ui, |ui| {
                ui.set_max_width(470.);
                ui.selectable_value(run, Id::new(), "不区分次数");
                for r in matching {
                    ui.selectable_value(run, r.id.clone(), run_label(db, &r.id));
                }
            });
    });
}

struct Entry {
    title: String,
    run: Id,
    issue: ExperimentIssue,
}
impl Entry {
    fn new(eid: &str, k: K) -> Self {
        Self {
            title: if k == K::Loss {
                "Loss".into()
            } else {
                String::new()
            },
            run: Id::new(),
            issue: ExperimentIssue::new(eid, k),
        }
    }
    fn save(&self, db: &mut Db, submit: &mut Submit) -> Result<Id, String> {
        self.issue.validate_source(db, &self.run)?;
        let id = new_id(Kind::Anomaly);
        let mut issue = self.issue.clone();
        issue.created_at = rc_core::now_ms();
        let description = if self.title.trim().is_empty() && issue.kind.numeric() {
            issue.kind.label().to_owned()
        } else if self.title.trim().is_empty() {
            issue
                .actual
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(52)
                .collect()
        } else {
            self.title.trim().to_owned()
        };
        let a = Anomaly {
            id: id.clone(),
            run_id: self.run.clone(),
            sample_key: String::new(),
            sample_ref: String::new(),
            description,
            provenance: Default::default(),
            observed_lineage_id: None,
            observed_graph_node: None,
            slice_id: None,
            conditions: String::new(),
            issue: Some(issue),
        };
        submit(
            db,
            Command::new(db, "记录实验错误", vec![Change::put(db, a)]),
        )?;
        Ok(id)
    }
    fn form(&mut self, ui: &mut Ui, db: &Db) {
        let i = &mut self.issue;
        source_picker(ui, db, &i.experiment_id, &mut i.version_id, &mut self.run);
        let (name, hint) = match i.kind {
            K::Loss => ("损失项", "例如 box_loss"),
            K::Number => ("指标名称", "例如召回率"),
            K::Data => ("数据位置或问题", "例如验证集第 34 行，标签缺失"),
            _ => ("简短标题（可选）", "留空会使用内容的第一行"),
        };
        ui.label(name);
        ui.add(
            TextEdit::singleline(&mut self.title)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        if i.kind.numeric() {
            ui.columns(2, |cols| {
                cols[0].label("实测值");
                cols[0].add(
                    TextEdit::singleline(&mut i.actual)
                        .hint_text("例如 0、NaN 或 2.3e-4")
                        .desired_width(f32::INFINITY),
                );
                cols[1].label("期望值或范围（可选）");
                cols[1].add(
                    TextEdit::singleline(&mut i.expected)
                        .hint_text("例如 0.2 至 0.3")
                        .desired_width(f32::INFINITY),
                );
            });
            ui.columns(2, |cols| {
                cols[0].label("步数或轮次（可选）");
                cols[0].add(
                    TextEdit::singleline(&mut i.step)
                        .hint_text("例如 epoch 8 · step 200")
                        .desired_width(f32::INFINITY),
                );
                cols[1].label("单位（可选）");
                cols[1].add(
                    TextEdit::singleline(&mut i.unit)
                        .hint_text("例如 %、ms")
                        .desired_width(f32::INFINITY),
                );
            });
        } else {
            ui.label(if i.kind == K::Data {
                "原始数据"
            } else {
                "实际内容"
            });
            ui.add(
                TextEdit::multiline(&mut i.actual)
                    .desired_rows(4)
                    .hint_text(if i.kind == K::Data {
                        "粘贴数据行、表格或 JSON 片段"
                    } else {
                        "粘贴原文、输出或错误信息"
                    })
                    .desired_width(f32::INFINITY),
            );
            ui.add(
                TextEdit::multiline(&mut i.expected)
                    .desired_rows(2)
                    .hint_text("预期内容（可选）")
                    .desired_width(f32::INFINITY),
            );
        }
        ui.add(
            TextEdit::multiline(&mut i.note)
                .desired_rows(2)
                .hint_text("补充说明或出处（可选）")
                .desired_width(f32::INFINITY),
        );
    }
}

enum Editor {
    Image(Draft),
    Other(Entry),
}
#[derive(Default)]
pub(crate) struct Browser {
    eid: Id,
    version: Option<Id>,
    editor: Option<Editor>,
    filter: Option<K>,
    query: String,
    expanded: Id,
    preview: Option<Preview>,
    notice: String,
}
impl Browser {
    pub(crate) fn new(eid: &str) -> Self {
        Self {
            eid: eid.to_owned(),
            ..Default::default()
        }
    }
    pub(crate) fn for_version(eid:&str, version:&str) -> Self {
        Self { version:Some(version.to_owned()), ..Self::new(eid) }
    }
    fn add(&mut self, kind: K) {
        self.notice.clear();
        if kind == K::Image {
            if let Some(path) = crate::settings::pick_file("选择 PNG 或 JPEG 图像") {
                match load_picture(&path) {
                    Ok(pic) => {
                        let mut draft=Draft::for_experiment(pic,&self.eid);
                        draft.version=self.version.clone().unwrap_or_default();
                        self.editor=Some(Editor::Image(draft));
                    }
                    Err(e) => self.notice = e,
                }
            }
        } else {
            let mut draft=Entry::new(&self.eid,kind);
            draft.issue.version_id=self.version.clone().unwrap_or_default();
            self.editor=Some(Editor::Other(draft));
        }
    }
    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        store: &Store,
        db: &mut Db,
        submit: &mut Submit,
    ) -> (bool, Option<Jump>) {
        let mut close = false;
        let mut go = None;
        let mut save = false;
        let mut cancel = false;
        let editing = self.editor.is_some();
        let modal = theme::modal(ctx, egui::Id::unique("experiment_issues")).show(ctx, |ui| {
            let image = matches!(self.editor, Some(Editor::Image(_)));
            theme::dialog_body(
                ui,
                if image {
                    970.
                } else if editing {
                    565.
                } else {
                    732.
                },
            );
            ui.set_max_height(theme::dialog_height(ctx, 80.));
            let p = Palette::from_ui(ui);
            ui.horizontal(|ui| {
                ui.heading(if editing {
                    "记录错误"
                } else {
                    "实验错误"
                });
                if let Some(ed) = &self.editor {
                    let k = match ed {
                        Editor::Image(_) => K::Image,
                        Editor::Other(e) => e.issue.kind,
                    };
                    badge(ui, k.label(), p.flow, p.flow_bg);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if editing {
                        cancel = ui.button("取消").clicked();
                    } else {
                        close = ui.button("关闭").clicked();
                    }
                });
            });
            if !self.notice.is_empty() {
                ui.colored_label(p.warn, &self.notice);
            }
            if let Some(ed) = &mut self.editor {
                let name = experiment_name(db, &self.eid);
                ui.add(egui::Label::new(&name).truncate())
                    .on_hover_text(name);
                let h = theme::dialog_height(ctx, if image { 182. } else { 230. }).min(595.);
                ScrollArea::vertical()
                    .id_salt("write_issue")
                    .max_height(h)
                    .show(ui, |ui| match ed {
                        Editor::Other(entry) => entry.form(ui, db),
                        Editor::Image(d) => save = d.draw(ui, db, &mut self.notice, h - 60.),
                    });
                if !image {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        save = ui.button("保存记录").clicked();
                    });
                }
                return;
            }
            if db.experiments.is_empty() {
                ui.label("先创建实验，再记录这个实验遇到的问题。");
                return;
            }
            let before = self.eid.clone();
            ui.horizontal(|ui| {
                let label = if self.eid.is_empty() {
                    "选择实验".into()
                } else {
                    experiment_name(db, &self.eid)
                };
                ComboBox::from_id_salt("issue_eid")
                    .width((ui.available_width() - 126.).max(120.))
                    .selected_text(&label)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.set_max_width(560.);
                        let mut rows = db.experiments.values().collect::<Vec<_>>();
                        rows.sort_by_key(|e| e.seq);
                        for e in rows {
                            ui.selectable_value(
                                &mut self.eid,
                                e.id.clone(),
                                experiment_name(db, &e.id),
                            );
                        }
                    })
                    .response
                    .on_hover_text(label);
                if db.experiments.contains_key(&self.eid) {
                    ui.menu_button("＋ 记录错误 ▾", |ui| {
                        ui.set_min_width(115.);
                        for kind in K::ALL {
                            if ui.button(kind.label()).clicked() {
                                ui.close();
                                self.add(kind);
                            }
                        }
                    });
                }
            });
            if self.eid != before {
                *self = Self::new(&self.eid);
            }
            let height = theme::dialog_height(ctx, 236.).min(480.);
            if self.eid.is_empty() {
                let mut groups = db.experiments.values().collect::<Vec<_>>();
                groups.sort_by_key(|e| e.seq);
                ui.weak("选择实验查看或添加记录");
                ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    for e in groups {
                        let rows = for_experiment(db, &e.id);
                        let name = experiment_name(db, &e.id);
                        if ui
                            .add_sized(
                                [ui.available_width(), 45.],
                                egui::Button::new(format!(
                                    "{}  ·  {} 条\n{}",
                                    name,
                                    rows.len(),
                                    summary(&rows)
                                ))
                                .truncate(),
                            )
                            .clicked()
                        {
                            *self = Self::new(&e.id);
                        }
                    }
                });
                return;
            }
            if let Some(version)=self.version.as_deref() {
                let mut all=false;
                ui.horizontal_wrapped(|ui|{
                    ui.strong(version_title(db,version));
                    all=ui.link("查看整个实验").clicked();
                });
                if all {self.version=None;}
            }
            let rows = scoped_rows(db,&self.eid,self.version.as_deref());
            if rows.is_empty() {
                ui.separator();
                ui.weak("还没有错误记录。选择一种类型开始记录。");
                ui.horizontal_wrapped(|ui| {
                    for k in K::ALL {
                        if ui.button(k.label()).clicked() {
                            self.add(k);
                        }
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                let caption = self.filter.map_or_else(
                    || format!("全部类型 · {}", rows.len()),
                    |k| k.label().into(),
                );
                ComboBox::from_id_salt("issue_filter")
                    .selected_text(caption)
                    .width(146.)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.filter,
                            None,
                            format!("全部类型 · {}", rows.len()),
                        );
                        for k in K::ALL {
                            let n = rows.iter().filter(|a| a.issue_kind() == k).count();
                            if n > 0 {
                                ui.selectable_value(
                                    &mut self.filter,
                                    Some(k),
                                    format!("{} · {n}", k.label()),
                                );
                            }
                        }
                    });
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("搜索内容、版本或步数")
                        .desired_width(f32::INFINITY),
                );
            });
            let q = self.query.trim().to_lowercase();
            let mut shown = 0;
            ScrollArea::vertical()
                .max_height(height)
                .id_salt(("issue_rows", &self.eid, self.filter.map(K::label), &q))
                .show(ui, |ui| {
                    for a in rows {
                        if self.filter.is_some_and(|k| k != a.issue_kind()) {
                            continue;
                        }
                        let version = a
                            .issue_version(db)
                            .map(|id| version_title(db, id))
                            .unwrap_or_default();
                        if !q.is_empty()
                            && !format!(
                                "{} {} {} {} {}",
                                a.headline(),
                                version,
                                a.conditions,
                                a.issue_kind().label(),
                                a.issue.as_ref().map_or_else(String::new, |i| i.detail())
                            )
                            .to_lowercase()
                            .contains(&q)
                        {
                            continue;
                        }
                        shown += 1;
                        ui.push_id(&a.id, |ui| {
                            let open = self.expanded == a.id;
                            Frame::new()
                                .fill(p.panel)
                                .inner_margin(11)
                                .corner_radius(9)
                                .stroke(Stroke::new(1., if open { p.flow } else { p.line }))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let mut title = a.headline();
                                    if let Some(i) = a.issue.as_ref().filter(|i| i.kind.numeric()) {
                                        title = format!(
                                            "{}   {} {}  {}",
                                            title, i.actual, i.unit, i.step
                                        );
                                    }
                                    ui.horizontal(|ui| {
                                        badge(ui, a.issue_kind().label(), p.flow, p.flow_bg);
                                        let (r, hit) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 28.),
                                            Sense::click(),
                                        );
                                        super::project_tree::desk::cell(
                                            ui,
                                            r,
                                            &format!("{}  {title}", if open { "▾" } else { "▸" }),
                                            14.,
                                            if hit.hovered() { p.flow } else { p.ink },
                                        );
                                        let hit = hit
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(&title);
                                        if hit.clicked() && !hit.double_clicked() {
                                            self.notice.clear();
                                            self.preview = None;
                                            self.expanded =
                                                if open { Id::new() } else { a.id.clone() };
                                            if !open && a.issue_kind() == K::Image {
                                                match reopen_picture(store, &a.sample_ref) {
                                                    Ok(pic) => {
                                                        self.preview = Some(Preview::new(pic))
                                                    }
                                                    Err(e) => self.notice = e,
                                                }
                                            }
                                        }
                                    });
                                    if !version.is_empty() {
                                        let label = if a.issue.is_none() && a.owners(db).len() > 1 {
                                            format!("{version} · 共享运行")
                                        } else {
                                            version.clone()
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&label).small().weak(),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&label);
                                    }
                                    if !open {
                                        return;
                                    }
                                    ui.separator();
                                    ui.label(a.headline());
                                    if let Some(i) = &a.issue {
                                        if !i.actual.is_empty() {
                                            ui.strong("实测");
                                            ui.label(format!("{} {}", i.actual, i.unit).trim_end());
                                        }
                                        if !i.expected.is_empty() {
                                            ui.strong("预期");
                                            ui.label(&i.expected);
                                        }
                                        if !i.step.is_empty() {
                                            ui.label(format!("位置 · {}", i.step));
                                        }
                                        if !i.note.is_empty() {
                                            ui.label(&i.note);
                                        }
                                        ui.weak(format!(
                                            "记录于 {}",
                                            rc_core::format_timestamp_ms(i.created_at)
                                        ));
                                    }
                                    if !a.conditions.is_empty() {
                                        ui.label(&a.conditions);
                                    }
                                    if let Some(pic) = &mut self.preview {
                                        pic.paint(ui, None, 315.);
                                    }
                                    if let Some(v) = a.issue_version(db) {
                                        if ui.link(format!("查看版本 · {version}")).clicked() {
                                            go = Some(Jump::VersionDetails(v.clone()));
                                        }
                                    }
                                    if !a.run_id.is_empty()
                                        && ui
                                            .link(format!(
                                                "测量来源 · {}",
                                                run_label(db, &a.run_id)
                                            ))
                                            .clicked()
                                    {
                                        go = Some(Jump::RunEval {
                                            run_id: a.run_id.clone(),
                                            eval_id: None,
                                        });
                                    }
                                });
                        });
                    }
                    if shown == 0 {
                        ui.weak("没有符合条件的记录");
                    }
                });
        });
        if cancel {
            self.editor = None;
            self.notice.clear();
        }
        if save {
            if let Some(ed) = &self.editor {
                let result = match ed {
                    Editor::Image(d) => d.save(store, db, submit),
                    Editor::Other(e) => e.save(db, submit),
                };
                match result {
                    Ok(_) => *self = Self::new(&self.eid),
                    Err(msg) => self.notice = msg,
                }
            }
        }
        if editing != self.editor.is_some() {
            ctx.request_repaint();
        }
        (
            close || (!editing && self.editor.is_none() && modal.should_close()),
            go,
        )
    }
}
