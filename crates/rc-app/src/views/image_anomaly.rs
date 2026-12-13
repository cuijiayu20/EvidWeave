//! An image can document an experiment before its first run. Its boxes use original-image coordinates.
use super::error_image_io::{
    attachment_paths, load_marks, load_picture, reopen_picture, save_picture, Mark, Picture,
};
use super::{experiment_scope::{experiment_name, run_summary, seed_label}, JumpTarget};
use crate::history::{Change, Command, Submit};
use egui::{pos2, vec2, Color32, ComboBox, Pos2, Rect, Stroke, Ui};
use rc_core::{new_id, Anomaly, Db, Id, Kind, Link, Role, Store};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct ImageAnomalyState {
    root: PathBuf,
    pending: Option<Id>,
    draft: Option<Draft>,
    review: Option<(Id, String, Preview)>,
    notice: String,
}

pub(super) struct Draft {
    experiment: Option<Id>,
    fixed_experiment: bool,
    pub(super) version: Id,
    preview: Preview,
    run: Id,
    phenomenon: Id,
    key: String,
    category: String,
    description: String,
}

pub(crate) struct Preview {
    picture: Picture,
    texture: Option<egui::TextureHandle>,
    start: Option<Pos2>,
    hide_marks: bool,
}

fn run_name(db: &Db, id: &str) -> String {
    let Some(run) = db.runs.get(id) else { return "找不到运行记录".into() };
    let mut names = db.links.sources(id, Role::Uses)
        .filter(|eid| db.experiments.contains_key(*eid))
        .map(|eid| experiment_name(db, eid)).collect::<Vec<_>>();
    if names.is_empty() { names.push("未关联实验".to_owned()); }
    format!("{} · {} · {}", names.join("、"), run_summary(db, run), seed_label(run))
}

fn normalized(image: Rect, start: Pos2, end: Pos2) -> Option<[f32; 4]> {
    let region = Rect::from_two_pos(image.clamp(start), image.clamp(end));
    if region.width() < 3.0 || region.height() < 3.0 { return None; }
    let a = (region.min - image.min) / image.size();
    let b = (region.max - image.min) / image.size();
    Some([a.x, a.y, b.x, b.y])
}

impl Preview {
    pub(super) fn new(picture: Picture) -> Self {
        Self { picture, texture: None, start: None, hide_marks: false }
    }

    pub(crate) fn from_sample(store: &Store, path: &str) -> Result<Self, String> {
        reopen_picture(store, path).map(Self::new)
    }

    pub(crate) fn paint(&mut self, ui: &mut Ui, category: Option<&str>, height: f32) {
        let pic = &mut self.picture;
        let texture = self.texture.get_or_insert_with(|| {
            ui.ctx().load_texture("error_image", pic.pixels.clone(), egui::TextureOptions::LINEAR)
        });
        ui.horizontal_wrapped(|ui| {
            ui.strong(&pic.name);
            ui.weak(format!("{} 个标注框", pic.marks.len()));
            if !pic.marks.is_empty() { ui.checkbox(&mut self.hide_marks, "只看原图"); }
        });
        let size = texture.resolution_vec2();
        let scale = (ui.available_width() / size.x).min(height / size.y).max(0.001);
        let editable = category.is_some() && !self.hide_marks;
        let sense = if editable { egui::Sense::drag() } else { egui::Sense::hover() };
        let (area, response) = ui.allocate_exact_size(size * scale, sense);
        let painter = ui.painter().with_clip_rect(area);
        painter.image(texture.id(), area, Rect::from_min_max(Pos2::ZERO, pos2(1.,1.)), Color32::WHITE);
        let orange = Color32::from_rgb(255, 158, 46);
        if editable {
            let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.start = ui.input(|i| i.pointer.press_origin()).filter(|p| area.contains(*p));
            }
            if let (Some(start), Some(end)) = (self.start, response.interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))) {
                if response.dragged() {
                    painter.rect_stroke(Rect::from_two_pos(start, area.clamp(end)), 0,
                        Stroke::new(2., orange), egui::StrokeKind::Inside);
                }
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    if let Some(xyxy) = normalized(area, start, end) {
                        let label = category.filter(|s| !s.is_empty()).unwrap_or("待核对");
                        pic.marks.push(Mark { xyxy, label: label.to_owned() });
                    }
                }
            }
            if !response.dragged() { self.start = None; }
        } else { self.start = None; }
        if self.hide_marks { return; }
        for mark in &pic.marks {
            let [x1,y1,x2,y2] = mark.xyxy;
            let r = Rect::from_min_max(area.min + area.size() * vec2(x1,y1),
                area.min + area.size() * vec2(x2,y2));
            painter.rect_stroke(r, 0, Stroke::new(2., orange), egui::StrokeKind::Inside);
            let label = painter.layout_no_wrap(mark.label.clone(), egui::FontId::proportional(13.), Color32::WHITE);
            let x = r.left().min(area.right() - label.size().x - 6.).max(area.left());
            let top = (r.top() - label.size().y - 2.).max(area.top());
            let bg = Rect::from_min_size(pos2(x,top), label.size()+vec2(6.,2.));
            painter.rect_filled(bg, 2, Color32::from_black_alpha(205));
            painter.galley(bg.min+vec2(3.,1.), label, Color32::WHITE);
        }
    }
}

impl Draft {
    fn new(picture: Picture, pref: Option<&str>) -> Self {
        let key = Path::new(&picture.name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Self { experiment: None, fixed_experiment: false, version: Id::new(), preview: Preview::new(picture), run: String::new(), phenomenon: pref.unwrap_or_default().into(),
            key, category: String::new(), description: String::new() }
    }

    pub(super) fn for_experiment(pic: Picture, eid: &str) -> Self {
        Self {experiment: Some(eid.into()), fixed_experiment: true, ..Self::new(pic, None)}
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, db: &Db, notice: &mut String, height: f32) -> bool {
        let form = (ui.available_width() * 0.36).clamp(230., 325.);
        let mut save = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(form);
                save = self.form(ui, db, notice);
            });
            ui.add_space(8.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                self.preview.paint(ui, Some(&self.category), height);
            });
        });
        save
    }

    pub(super) fn save(&self, store: &Store, db: &mut Db, submit: &mut Submit) -> Result<Id, String> {
        let issue = self.experiment.as_deref().map(|eid| {
            let mut i=rc_core::issues::ExperimentIssue::new(eid, rc_core::issues::IssueKind::Image);
            i.version_id=self.version.clone();
            i
        });
        if let Some(i) = &issue {
            i.validate_source(db, &self.run)?;
        } else if !db.runs.contains_key(&self.run) { return Err("请选择图像来自哪次运行。".into()); }
        if self.key.trim().is_empty() { return Err("请填写样本编号，便于跨模型追踪。".into()); }
        if !self.phenomenon.is_empty() && !db.phenomena.contains_key(&self.phenomenon) {
            return Err("原现象已移除，请重新选择。".into());
        }
        let id = new_id(Kind::Anomaly);
        let mut changes = vec![];
        if !self.phenomenon.is_empty() {
            let mut after = db.links.clone();
            after.insert(Link::new(&id, Role::Exhibits, &self.phenomenon)).map_err(|e| e.to_string())?;
            changes.push(Change::Links { before: db.links.clone(), after });
        }
        let mut description = [self.category.trim(), self.description.trim()]
            .into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        if description.is_empty() {
            description = if self.preview.picture.marks.is_empty() { "错误图像待核对".into() }
                else { format!("已标注 {} 个区域", self.preview.picture.marks.len()) };
        }
        let sample_ref = save_picture(store, &id, &self.preview.picture)?;
        let record = Anomaly {
            issue,
            id: id.clone(), run_id: self.run.clone(), sample_key: self.key.trim().to_owned(),
            sample_ref, description, provenance: Default::default(),
            observed_lineage_id: None, observed_graph_node: None, slice_id: None, conditions: String::new(),
        };
        changes.insert(0, Change::put(db, record));
        submit(db, Command::new(db, "保存错误图像与标注", changes))?;
        Ok(id)
    }

    fn form(&mut self, ui: &mut Ui, db: &Db, notice: &mut String) -> bool {
        if !self.fixed_experiment && !db.experiments.is_empty() {
            let before = self.experiment.clone();
            let name = before.as_deref().map(|e| experiment_name(db,e)).unwrap_or_else(|| "选择所属实验".into());
            ComboBox::from_id_salt("image_experiment").width(ui.available_width()).truncate()
                .selected_text(&name).show_ui(ui, |ui| {
                    ui.set_max_width(450.);
                    let mut rows = db.experiments.values().collect::<Vec<_>>();
                    rows.sort_by_key(|e| e.seq);
                    for e in rows {
                        ui.selectable_value(&mut self.experiment, Some(e.id.clone()), experiment_name(db,&e.id));
                    }
                }).response.on_hover_text(name);
            if before != self.experiment { self.version.clear(); self.run.clear(); }
        }
        if let Some(eid) = &self.experiment {
            super::errors::source_picker(ui, db, eid, &mut self.version, &mut self.run);
        } else if db.experiments.is_empty() {
            ui.strong("来自哪次运行");
            let mut runs = db.runs.values().collect::<Vec<_>>();
            runs.sort_by_key(|run| (std::cmp::Reverse(run.started_at), &run.id));
            let label = if self.run.is_empty() { "选择实验和运行".to_owned() } else { run_name(db, &self.run) };
            ComboBox::from_id_salt("error_run").width(ui.available_width()).truncate()
                .selected_text(&label).show_ui(ui, |ui| {
                    ui.set_max_width(450.);
                    for (n, r) in runs.iter().enumerate() {
                        let name = format!("{} · {}", n+1, run_name(db, &r.id));
                        ui.selectable_value(&mut self.run, r.id.clone(), name);
                    }
                }).response.on_hover_text(label);
            if runs.is_empty() { ui.weak("请先创建实验，然后从「实验错误」保存图片。"); }
        }
        ui.label("样本编号");
        ui.add(egui::TextEdit::singleline(&mut self.key).desired_width(f32::INFINITY));
        ui.label("关联现象（可选）");
        ComboBox::from_id_salt("error_phenomenon").width(ui.available_width()).truncate()
            .selected_text(db.phenomena.get(&self.phenomenon).map_or("暂不关联", |p| p.title.as_str()))
            .show_ui(ui, |ui| {
                ui.set_max_width(450.);
                ui.selectable_value(&mut self.phenomenon, String::new(), "暂不关联");
                for p in db.phenomena.values() {
                    ui.selectable_value(&mut self.phenomenon, p.id.clone(), &p.title);
                }
            });
        ui.separator();
        ui.strong("错误类型");
        ui.horizontal_wrapped(|ui| {
            for name in ["误检", "漏检", "分类错误", "定位偏差", "标注错误", "其他"] {
                ui.selectable_value(&mut self.category, name.to_owned(), name);
            }
        });
        ui.add(egui::TextEdit::multiline(&mut self.description).desired_width(f32::INFINITY)
            .desired_rows(2).hint_text("补充说明，例如把行人识别成骑车人"));
        ui.horizontal_wrapped(|ui| {
            if ui.button("导入 YOLO 标注").on_hover_text("选择与图像对应的检测框标注文件（.txt）").clicked() {
                if let Some(path) = crate::settings::pick_file("选择 YOLO 检测框标注文件") {
                    match load_marks(&path) {
                        Err(e) => *notice = e,
                        Ok(marks) => {
                            let n = marks.len();
                            self.preview.picture.marks.extend(marks);
                            self.preview.hide_marks = false;
                            *notice = format!("已添加 {n} 个标注框，请核对位置。");
                        }
                    }
                }
            }
            if ui.add_enabled(!self.preview.picture.marks.is_empty(), egui::Button::new("撤销上一个框")).clicked() {
                self.preview.picture.marks.pop();
                self.preview.hide_marks = false;
            }
        });
        ui.weak("选好类型后在图上拖动即可画框。已有标注的图片也可以直接保存。");
        ui.add_space(6.);
        ui.add_enabled((self.experiment.is_some() || db.runs.contains_key(&self.run)) && !self.key.trim().is_empty(),
            egui::Button::new("保存错误图像")).on_disabled_hover_text("请选择来源并填写样本编号").clicked()
    }
}

impl ImageAnomalyState {
    pub(super) fn focus(&mut self, id: &str) {
        self.pending = Some(id.to_owned());
    }

    pub(super) fn show(&mut self, ui: &mut Ui, store: &Store, db: &mut Db,
        submit: &mut Submit, pref_phenomenon: Option<&str>) -> Result<Option<JumpTarget>, String> {
        if self.root != store.root() {
            *self = Self { root: store.root().to_owned(), pending: self.pending.take(), ..Default::default() };
        }
        if self.review.as_ref().is_some_and(|(id, path, _)| {
            db.anomalies.get(id).is_none_or(|a| a.sample_ref != *path)
        }) {
            self.review = None;
            self.notice.clear();
        }
        let mut jump = None;
        ui.horizontal_wrapped(|ui| {
            if self.draft.is_none() {
                if ui.button("＋ 导入错误图像").clicked() {
                    if let Some(path) = crate::settings::pick_file("选择 PNG 或 JPEG 图像") {
                        match load_picture(&path) {
                            Ok(pic) => {
                                self.review = None;
                                self.draft = Some(Draft::new(pic, pref_phenomenon.filter(|id| db.phenomena.contains_key(*id))));
                                self.notice.clear();
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                }
            } else if self.review.is_some() {
                if ui.button("返回未保存的标注").clicked() { self.review = None; self.notice.clear(); }
            } else if ui.button("放弃本次导入").clicked() {
                self.draft = None;
                self.notice.clear();
            }
            let mut saved = db.anomalies.values().filter(|a| attachment_paths(&a.sample_ref).is_some()).collect::<Vec<_>>();
            saved.sort_by_key(|a| (&a.sample_key, &a.id));
            let selected = self.review.as_ref().and_then(|(id, _, _)| db.anomalies.get(id));
            let label = selected.map(|a| format!("{} · {}", a.sample_key, a.description))
                .unwrap_or_else(|| format!("已保存的错误图像（{}）", saved.len()));
            ComboBox::from_id_salt("saved_images").width(ui.available_width().clamp(180., 395.))
                .selected_text(label).truncate().show_ui(ui, |ui| {
                    ui.set_max_width(490.);
                    if saved.is_empty() { ui.weak("尚未保存错误图像"); }
                    for a in saved {
                        let source = a.issue.as_ref().map_or_else(||run_name(db,&a.run_id), |i|experiment_name(db,&i.experiment_id));
                        let name = format!("{} · {}\n{}", a.sample_key, a.description, source);
                        if ui.selectable_label(selected.is_some_and(|o| o.id==a.id), name).clicked() {
                            self.pending = Some(a.id.clone());
                        }
                    }
                });
        });
        if let Some(id) = self.pending.take() {
            self.review = None;
            if let Some(a) = db.anomalies.get(&id) {
                match reopen_picture(store, &a.sample_ref) {
                    Ok(pic) => {
                        self.review = Some((id, a.sample_ref.clone(), Preview::new(pic)));
                        self.notice.clear();
                    }
                    Err(e) => self.notice = e,
                }
            } else {
                self.notice = "找不到这张图像的记录。".into();
            }
        }
        if !self.notice.is_empty() { ui.label(&self.notice); }
        ui.separator();
        let height = (ui.available_height() - 85.).clamp(210., 820.);
        let mut save = false;
        egui::ScrollArea::vertical().id_salt("error_image_details").show(ui, |ui| {
            if let Some((id, _, preview)) = &mut self.review {
                let a = &db.anomalies[id.as_str()];
                ui.strong(format!("{} · {}", a.sample_key, a.description));
                for eid in a.owners(db) {
                    if ui.link(format!("实验错误 · {}",experiment_name(db,eid))).clicked() {
                        jump = Some(JumpTarget::ExperimentErrors(eid.clone()));
                    }
                }
                if let Some(vid) = a.issue_version(db) {
                    if ui.link(super::tree_names::version_title(db,vid)).clicked() {jump=Some(JumpTarget::VersionDetails(vid.clone()));}
                }
                if !a.run_id.is_empty() && ui.link(super::errors::run_label(db,&a.run_id)).clicked() {
                    jump = Some(JumpTarget::RunEval {run_id: a.run_id.clone(), eval_id: None});
                }
                for pid in db.links.targets(id, Role::Exhibits) {
                    if let Some(phen) = db.phenomena.get(pid) {
                        if ui.link(format!("现象 · {}", phen.title)).clicked() { jump = Some(JumpTarget::Phenomenon(pid.clone())); }
                    }
                }
                preview.paint(ui, None, height);
            } else if let Some(draft) = &mut self.draft {
                save = draft.draw(ui, db, &mut self.notice, height);
            } else {
                if ui.button("按实验记录错误").clicked(){jump=Some(JumpTarget::ExperimentErrors(Id::new()));}
                ui.strong("保存一次误检、漏检或标注错误");
                ui.label("导入 PNG 或 JPEG，选择所属实验。可以在图上拖动标注，也可以载入 YOLO 检测框。");
                ui.weak("项目会保存图片副本和标注，原始文件保持不变。");
            }
        });
        if save {
            if let Some(draft) = &self.draft {
                match draft.save(store, db, submit) {
                    Ok(id) => {
                        if let Some(draft) = self.draft.take() {
                            self.review = Some((id.clone(), db.anomalies[&id].sample_ref.clone(), draft.preview));
                        }
                        self.notice = "图像和标注已保存。".into();
                    }
                    Err(e) => self.notice = e,
                }
                ui.ctx().request_repaint();
            }
        }
        Ok(jump)
    }
}

#[cfg(test)]
mod tests {
    use crate::views::tree_focus::FocusUi;
    use super::*;
    #[test]
    fn image18_experiment_does_not_need_a_run_and_does_not_leak_to_other_experiments() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path(), "实验图像").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let path = tmp.path().join("待检查.png");
        image::RgbaImage::new(32, 24).save(&path).unwrap();
        let mut draft = Draft::for_experiment(load_picture(&path).unwrap(), "exp_verify");
        draft.version="mv_a2".into();
        draft.preview.picture.marks.push(Mark { xyxy: [0.1,0.2,0.5,0.8], label:"漏检".into() });
        let mut history = crate::history::History::default();
        let id = draft.save(&store, &mut db, &mut |db,c|history.submit(&store,db,c)).unwrap();
        let loaded = store.load().unwrap().0;
        let a=&loaded.anomalies[&id];
        assert!(a.run_id.is_empty());
        assert_eq!(a.issue_version(&loaded).unwrap(),"mv_a2");
        assert_eq!(a.owners(&loaded),vec!["exp_verify"]);
        assert_eq!(reopen_picture(&store,&a.sample_ref).unwrap().marks[0].label,"漏检");
        assert_eq!(rc_core::issues::for_experiment(&loaded,"exp_distinguish").len(),1);
        assert!(matches!(super::super::tree_focus::Focus::from_jump(&loaded,&JumpTarget::ErrorImage(id),None),
            Some(super::super::tree_focus::Focus::Experiment(e)) if e=="exp_verify"));
    }
    #[test]
    fn image49_requires_run_and_restores_image_boxes_and_phenomenon() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path(), "图片验收").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let path = tmp.path().join("雪天.png");
        image::RgbaImage::new(32, 24).save(&path).unwrap();
        let mut draft = Draft::new(load_picture(&path).unwrap(), Some("phen_own"));
        let bounds = Rect::from_min_size(pos2(50.,10.), vec2(200.,100.));
        let xyxy = normalized(bounds, pos2(200.,90.), pos2(30.,30.)).unwrap();
        assert_eq!(xyxy, [0.,0.2,0.75,0.8]);
        draft.preview.picture.marks.push(Mark { xyxy, label:"漏检".into() });
        let mut history = crate::history::History::default();
        assert!(draft.save(&store, &mut db, &mut |_, _| panic!("不能代选运行")).is_err());
        draft.run = "run_a0".into();
        let id = draft.save(&store, &mut db, &mut |db, c| history.submit(&store,db,c)).unwrap();
        let loaded = store.load().unwrap().0;
        assert_eq!(loaded.anomalies[&id].sample_key, "雪天");
        assert_eq!(loaded.anomalies[&id].run_id, "run_a0");
        let jump = crate::views::tree_focus::destination(&loaded, &id).unwrap();
        assert!(matches!(&jump, JumpTarget::ErrorImage(key) if key == &id));
        use crate::views::tree_focus::Focus;
        assert!(matches!(Focus::from_jump(&loaded, &jump, None), Some(Focus::Run { id, .. }) if id == "run_a0"));
        assert!(loaded.links.find(&id, Role::Exhibits, "phen_own").is_some());
        let picture = reopen_picture(&store, &loaded.anomalies[&id].sample_ref).unwrap();
        assert_eq!(picture.marks[0].xyxy, xyxy);
        history.step(false, &store, &mut db).unwrap();
        assert!(!db.anomalies.contains_key(&id));
        history.step(true, &store, &mut db).unwrap();
        assert!(reopen_picture(&store, &db.anomalies[&id].sample_ref).is_ok());
    }
}
