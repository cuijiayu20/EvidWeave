//! An image can document an experiment before its first run. Its boxes use original-image coordinates.
use super::error_image_io::{
    attachment_paths, load_marks, load_picture, reopen_picture, save_picture, Mark, Picture,
};
use super::{
    experiment_scope::{experiment_name, run_summary, seed_label},
    JumpTarget,
};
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
    compare_peer: Option<Id>,
    notice: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SameImageVerdict {
    /// Both sides exist, share verified sample identity & image/coordinate frame -> synchronized pan/zoom enabled.
    Synced,
    /// One side is missing -> single image only, never infer fixed or regressed.
    MissingSide,
    /// Both sides exist, but identity or coordinate dimensions do not reliably match -> independent viewports.
    Independent(String),
}

pub(crate) fn verify_same_image(
    claimed_verified: bool,
    left_sample: Option<&str>,
    right_sample: Option<&str>,
    left_dataset_ver: Option<&str>,
    right_dataset_ver: Option<&str>,
    left_dims: Option<(u32, u32)>,
    right_dims: Option<(u32, u32)>,
) -> SameImageVerdict {
    let (Some(ls), Some(rs)) = (left_sample, right_sample) else {
        return SameImageVerdict::MissingSide;
    };
    if !claimed_verified {
        return SameImageVerdict::Independent("未核验同图坐标系，保持独立查看".into());
    }
    if ls.trim().is_empty() || rs.trim().is_empty() || ls.trim() != rs.trim() {
        return SameImageVerdict::Independent("样本编号不一致，保持独立查看".into());
    }
    if let (Some(ld), Some(rd)) = (left_dataset_ver, right_dataset_ver) {
        if !ld.is_empty() && !rd.is_empty() && ld != rd {
            return SameImageVerdict::Independent(format!(
                "数据集版本不一致（{ld} vs {rd}），保持独立查看"
            ));
        }
    }
    if let (Some((lw, lh)), Some((rw, rh))) = (left_dims, right_dims) {
        if lw != rw || lh != rh {
            return SameImageVerdict::Independent(format!(
                "原图尺寸不一致（{lw}×{lh} vs {rw}×{rh}），保持独立查看"
            ));
        }
    }
    SameImageVerdict::Synced
}

#[derive(Clone, Debug)]
struct PairViewerState {
    index: usize,
    zoom_left: f32,
    pan_left: egui::Vec2,
    zoom_right: f32,
    pan_right: egui::Vec2,
    hide_marks: bool,
}

impl Default for PairViewerState {
    fn default() -> Self {
        Self {
            index: 0,
            zoom_left: 1.0,
            pan_left: egui::Vec2::ZERO,
            zoom_right: 1.0,
            pan_right: egui::Vec2::ZERO,
            hide_marks: false,
        }
    }
}

#[derive(Clone)]
struct LoadedSide {
    texture: egui::TextureHandle,
    dimensions: (u32, u32),
    marks: Vec<rc_core::studio::external::BoxMark>,
    pixels: blake3::Hash,
}

fn load_side_image(ui: &Ui, store: &Store, image_ref: &str) -> Result<LoadedSide, String> {
    let cache_id = ui.make_persistent_id(("synced-img-tex", store.root(), image_ref));
    if let Some(cached) = ui.data(|d| d.get_temp::<LoadedSide>(cache_id)) {
        return Ok(cached);
    }
    let (pixels, marks) = if attachment_paths(image_ref).is_some() {
        let pic = reopen_picture(store, image_ref)?;
        let marks = pic
            .marks
            .into_iter()
            .map(|m| rc_core::studio::external::BoxMark {
                xyxy: m.xyxy,
                label: m.label,
            })
            .collect();
        (pic.pixels, marks)
    } else {
        let full = rc_core::studio::image_path(store.root(), image_ref).or_else(|_| {
            let candidate = store.root().join(image_ref);
            let root = store.root().canonicalize().map_err(|e| e.to_string())?;
            let canon = candidate.canonicalize().map_err(|e| e.to_string())?;
            if canon.starts_with(&root) && canon.is_file() {
                Ok::<PathBuf, String>(canon)
            } else {
                Err("图像路径无效或不在当前项目内".to_owned())
            }
        })?;
        let img = image::open(&full)
            .map_err(|e| format!("无法读取图像：{e}"))?
            .to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        (pixels, Vec::new())
    };
    let res = pixels.resolution();
    let dims = (res[0] as u32, res[1] as u32);
    let fingerprint = blake3::hash(pixels.as_raw());
    let tex = ui.ctx().load_texture(
        format!("synced_img_{image_ref}"),
        pixels,
        egui::TextureOptions::LINEAR,
    );
    let entry = LoadedSide {
        texture: tex,
        dimensions: dims,
        marks,
        pixels: fingerprint,
    };
    ui.data_mut(|d| d.insert_temp(cache_id, entry.clone()));
    Ok(entry)
}

fn paint_zoomable_image(
    ui: &mut Ui,
    tex: &egui::TextureHandle,
    boxes: &[rc_core::studio::external::BoxMark],
    hide_marks: bool,
    zoom: &mut f32,
    pan: &mut egui::Vec2,
    height: f32,
) -> (bool, f32, egui::Vec2) {
    let prev_zoom = *zoom;
    let prev_pan = *pan;
    let w = ui.available_width().max(180.);
    let (viewport, resp) = ui.allocate_exact_size(vec2(w, height), egui::Sense::drag());
    let painter = ui.painter().with_clip_rect(viewport);
    let p = crate::theme::Palette::from_ui(ui);
    painter.rect_filled(viewport, 6, p.bg);
    painter.rect_stroke(
        viewport,
        6,
        Stroke::new(1., p.line),
        egui::StrokeKind::Inside,
    );
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = if scroll > 0. { 1.12 } else { 1.0 / 1.12 };
            *zoom = (*zoom * factor).clamp(0.5, 6.0);
        }
    }
    if resp.dragged() {
        *pan += resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let img_sz = tex.resolution_vec2();
    let fit = (viewport.width() / img_sz.x)
        .min(viewport.height() / img_sz.y)
        .max(0.001);
    let drawn_sz = img_sz * fit * (*zoom);
    let center = viewport.center() + *pan;
    let area = Rect::from_center_size(center, drawn_sz);
    painter.image(
        tex.id(),
        area,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
    if !hide_marks {
        let orange = Color32::from_rgb(255, 158, 46);
        for m in boxes {
            let [x1, y1, x2, y2] = m.xyxy;
            let r = Rect::from_min_max(
                area.min + area.size() * vec2(x1, y1),
                area.min + area.size() * vec2(x2, y2),
            );
            painter.rect_stroke(r, 0, Stroke::new(2., orange), egui::StrokeKind::Inside);
            if !m.label.is_empty() {
                let galley = painter.layout_no_wrap(
                    m.label.clone(),
                    egui::FontId::proportional(12.5),
                    Color32::WHITE,
                );
                let bx = r
                    .left()
                    .min(area.right() - galley.size().x - 6.)
                    .max(area.left());
                let by = (r.top() - galley.size().y - 2.).max(area.top());
                let bg = Rect::from_min_size(pos2(bx, by), galley.size() + vec2(6., 2.));
                painter.rect_filled(bg, 2, Color32::from_black_alpha(205));
                painter.galley(bg.min + vec2(3., 1.), galley, Color32::WHITE);
            }
        }
    }
    let changed = (*zoom - prev_zoom).abs() > 1e-4 || (*pan - prev_pan).length() > 0.1;
    (changed, *zoom, *pan)
}

/// Reusable generic side-by-side image comparison viewer for both `image_anomaly.rs`
/// and external function cards (`ResultBlock::ImageCompare`).
/// Synchronizes zoom/pan ONLY when `verify_same_image` returns `SameImageVerdict::Synced`.
pub(crate) fn show_synced_image_pairs(
    ui: &mut Ui,
    store: &Store,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    pairs: &[rc_core::studio::external::ImageComparePair],
    height: f32,
) -> Option<String> {
    if pairs.is_empty() {
        ui.weak("暂无可对照的图像样本。");
        return None;
    }
    let state_id = ui.make_persistent_id(id_salt);
    let mut st = ui
        .data(|d| d.get_temp::<PairViewerState>(state_id))
        .unwrap_or_default();
    if st.index >= pairs.len() {
        st.index = 0;
    }
    if pairs.len() > 1 && !ui.ctx().text_edit_focused() {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
            st.index = st.index.saturating_sub(1);
        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
            st.index = (st.index + 1).min(pairs.len() - 1);
        }
    }
    let pair = &pairs[st.index];
    // Keep the label and both images on the same index even for a button click.
    let current_index = st.index;
    let p = crate::theme::Palette::from_ui(ui);
    let mut jump_source: Option<String> = None;

    let left_loaded = pair
        .left
        .as_ref()
        .map(|s| load_side_image(ui, store, &s.image_ref));
    let right_loaded = pair
        .right
        .as_ref()
        .map(|s| load_side_image(ui, store, &s.image_ref));

    // Declared dimensions or matching filenames do not establish pixel identity.
    // The digest is cached alongside the decoded original, before overlays are painted.
    let originals = left_loaded
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .zip(right_loaded.as_ref().and_then(|r| r.as_ref().ok()));
    let verdict = match originals {
        None => SameImageVerdict::MissingSide,
        Some((a, b)) if a.pixels != b.pixels => {
            SameImageVerdict::Independent("原图像素不同，保持独立查看".into())
        }
        Some((a, b)) => {
            let declared_matches = |side: Option<&rc_core::studio::external::ImageSide>,
                                    dim: (u32, u32)| {
                side.is_some_and(|s| {
                    s.width.is_none_or(|w| w == dim.0) && s.height.is_none_or(|h| h == dim.1)
                })
            };
            verify_same_image(
                pair.same_image_verified
                    && declared_matches(pair.left.as_ref(), a.dimensions)
                    && declared_matches(pair.right.as_ref(), b.dimensions),
                Some(&pair.sample_key),
                Some(&pair.sample_key),
                pair.dataset_version.as_deref(),
                pair.dataset_version.as_deref(),
                Some(a.dimensions),
                Some(b.dimensions),
            )
        }
    };
    let synced = verdict == SameImageVerdict::Synced;

    // 顶部控制条：翻样本、状态标识、缩放与标注开关
    ui.horizontal_wrapped(|ui| {
        if pairs.len() > 1 {
            if ui
                .add_enabled(st.index > 0, egui::Button::new("← 上一样本"))
                .clicked()
            {
                st.index -= 1;
            }
            ui.strong(format!(
                "样本 {} / {} · {}",
                st.index + 1,
                pairs.len(),
                pair.sample_key
            ));
            if ui
                .add_enabled(st.index + 1 < pairs.len(), egui::Button::new("下一样本 →"))
                .clicked()
            {
                st.index += 1;
            }
        } else {
            ui.strong(format!("样本 · {}", pair.sample_key));
        }
        match &verdict {
            SameImageVerdict::Synced => {
                super::badge(ui, "同图同步缩放与平移", p.ok, p.flow_bg);
            }
            SameImageVerdict::MissingSide => {
                super::badge(ui, "单侧未提供 · 不推断纠正或退化", p.warn, p.warn_bg);
            }
            SameImageVerdict::Independent(reason) => {
                super::badge(ui, reason, p.muted, p.panel);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut st.hide_marks, "只看原图");
            if ui.small_button("100%").clicked() {
                st.zoom_left = 1.0;
                st.pan_left = egui::Vec2::ZERO;
                st.zoom_right = 1.0;
                st.pan_right = egui::Vec2::ZERO;
            }
            if ui.small_button("＋").clicked() {
                st.zoom_left = (st.zoom_left * 1.25).clamp(0.5, 6.0);
                if synced {
                    st.zoom_right = st.zoom_left;
                } else {
                    st.zoom_right = (st.zoom_right * 1.25).clamp(0.5, 6.0);
                }
            }
            if ui.small_button("−").clicked() {
                st.zoom_left = (st.zoom_left / 1.25).clamp(0.5, 6.0);
                if synced {
                    st.zoom_right = st.zoom_left;
                } else {
                    st.zoom_right = (st.zoom_right / 1.25).clamp(0.5, 6.0);
                }
            }
        });
    });
    if current_index != st.index {
        ui.data_mut(|d| {
            d.insert_temp(
                state_id,
                PairViewerState {
                    index: st.index,
                    ..Default::default()
                },
            )
        });
        ui.ctx().request_repaint();
        return None;
    }
    if !pair.note.trim().is_empty() {
        ui.weak(&pair.note);
    }
    ui.add_space(4.0);

    let mut left_changed = None;
    let mut right_changed = None;
    let render_side = |ui: &mut Ui,
                       side: Option<&rc_core::studio::external::ImageSide>,
                       loaded: Option<&Result<LoadedSide, String>>,
                       zoom: &mut f32,
                       pan: &mut egui::Vec2,
                       jump: &mut Option<String>|
     -> Option<(f32, egui::Vec2)> {
        let Some(side) = side else {
            egui::Frame::NONE
                .fill(p.panel)
                .stroke(Stroke::new(1., p.line))
                .corner_radius(6)
                .inner_margin(16)
                .show(ui, |ui| {
                    ui.set_min_height(height * 0.65);
                    ui.centered_and_justified(|ui| {
                        ui.weak("此侧未提供图像记录（保留单侧查看，不推断已纠正或退化）");
                    });
                });
            return None;
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(&side.label);
            if let Some(src) = &side.source_id {
                if ui.link("查看来源").clicked() {
                    *jump = Some(src.clone());
                }
            }
        });
        match loaded {
            Some(Ok(LoadedSide {
                texture: tex,
                dimensions: dims,
                marks: default_marks,
                ..
            })) => {
                let marks = if side.boxes.is_empty() {
                    default_marks.as_slice()
                } else {
                    side.boxes.as_slice()
                };
                ui.weak(format!("{}×{} · {} 个标注框", dims.0, dims.1, marks.len()));
                let (changed, nz, np) =
                    paint_zoomable_image(ui, tex, marks, st.hide_marks, zoom, pan, height);
                changed.then_some((nz, np))
            }
            Some(Err(err)) => {
                ui.colored_label(p.warn, format!("图像不可用：{err}"));
                None
            }
            None => None,
        }
    };

    if pair.left.is_some() && pair.right.is_some() {
        ui.columns(2, |cols| {
            left_changed = render_side(
                &mut cols[0],
                pair.left.as_ref(),
                left_loaded.as_ref(),
                &mut st.zoom_left,
                &mut st.pan_left,
                &mut jump_source,
            );
            right_changed = render_side(
                &mut cols[1],
                pair.right.as_ref(),
                right_loaded.as_ref(),
                &mut st.zoom_right,
                &mut st.pan_right,
                &mut jump_source,
            );
        });
        if synced {
            if let Some((nz, np)) = left_changed {
                st.zoom_right = nz;
                st.pan_right = np;
            } else if let Some((nz, np)) = right_changed {
                st.zoom_left = nz;
                st.pan_left = np;
            }
        }
    } else if pair.left.is_some() {
        render_side(
            ui,
            pair.left.as_ref(),
            left_loaded.as_ref(),
            &mut st.zoom_left,
            &mut st.pan_left,
            &mut jump_source,
        );
    } else {
        render_side(
            ui,
            pair.right.as_ref(),
            right_loaded.as_ref(),
            &mut st.zoom_right,
            &mut st.pan_right,
            &mut jump_source,
        );
    }

    ui.data_mut(|d| d.insert_temp(state_id, st));
    jump_source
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
    let Some(run) = db.runs.get(id) else {
        return "找不到运行记录".into();
    };
    let mut names = db
        .links
        .sources(id, Role::Uses)
        .filter(|eid| db.experiments.contains_key(*eid))
        .map(|eid| experiment_name(db, eid))
        .collect::<Vec<_>>();
    if names.is_empty() {
        names.push("未关联实验".to_owned());
    }
    format!(
        "{} · {} · {}",
        names.join("、"),
        run_summary(db, run),
        seed_label(run)
    )
}

fn normalized(image: Rect, start: Pos2, end: Pos2) -> Option<[f32; 4]> {
    let region = Rect::from_two_pos(image.clamp(start), image.clamp(end));
    if region.width() < 3.0 || region.height() < 3.0 {
        return None;
    }
    let a = (region.min - image.min) / image.size();
    let b = (region.max - image.min) / image.size();
    Some([a.x, a.y, b.x, b.y])
}

impl Preview {
    pub(super) fn new(picture: Picture) -> Self {
        Self {
            picture,
            texture: None,
            start: None,
            hide_marks: false,
        }
    }

    pub(crate) fn from_sample(store: &Store, path: &str) -> Result<Self, String> {
        reopen_picture(store, path).map(Self::new)
    }

    pub(crate) fn paint(&mut self, ui: &mut Ui, category: Option<&str>, height: f32) {
        let pic = &mut self.picture;
        let texture = self.texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "error_image",
                pic.pixels.clone(),
                egui::TextureOptions::LINEAR,
            )
        });
        ui.horizontal_wrapped(|ui| {
            ui.strong(&pic.name);
            ui.weak(format!("{} 个标注框", pic.marks.len()));
            if !pic.marks.is_empty() {
                ui.checkbox(&mut self.hide_marks, "只看原图");
            }
        });
        let size = texture.resolution_vec2();
        let scale = (ui.available_width() / size.x)
            .min(height / size.y)
            .max(0.001);
        let editable = category.is_some() && !self.hide_marks;
        let sense = if editable {
            egui::Sense::drag()
        } else {
            egui::Sense::hover()
        };
        let (area, response) = ui.allocate_exact_size(size * scale, sense);
        let painter = ui.painter().with_clip_rect(area);
        painter.image(
            texture.id(),
            area,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        let orange = Color32::from_rgb(255, 158, 46);
        if editable {
            let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.start = ui
                    .input(|i| i.pointer.press_origin())
                    .filter(|p| area.contains(*p));
            }
            if let (Some(start), Some(end)) = (
                self.start,
                response
                    .interact_pointer_pos()
                    .or_else(|| ui.input(|i| i.pointer.latest_pos())),
            ) {
                if response.dragged() {
                    painter.rect_stroke(
                        Rect::from_two_pos(start, area.clamp(end)),
                        0,
                        Stroke::new(2., orange),
                        egui::StrokeKind::Inside,
                    );
                }
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    if let Some(xyxy) = normalized(area, start, end) {
                        let label = category.filter(|s| !s.is_empty()).unwrap_or("待核对");
                        pic.marks.push(Mark {
                            xyxy,
                            label: label.to_owned(),
                        });
                    }
                }
            }
            if !response.dragged() {
                self.start = None;
            }
        } else {
            self.start = None;
        }
        if self.hide_marks {
            return;
        }
        for mark in &pic.marks {
            let [x1, y1, x2, y2] = mark.xyxy;
            let r = Rect::from_min_max(
                area.min + area.size() * vec2(x1, y1),
                area.min + area.size() * vec2(x2, y2),
            );
            painter.rect_stroke(r, 0, Stroke::new(2., orange), egui::StrokeKind::Inside);
            let label = painter.layout_no_wrap(
                mark.label.clone(),
                egui::FontId::proportional(13.),
                Color32::WHITE,
            );
            let x = r
                .left()
                .min(area.right() - label.size().x - 6.)
                .max(area.left());
            let top = (r.top() - label.size().y - 2.).max(area.top());
            let bg = Rect::from_min_size(pos2(x, top), label.size() + vec2(6., 2.));
            painter.rect_filled(bg, 2, Color32::from_black_alpha(205));
            painter.galley(bg.min + vec2(3., 1.), label, Color32::WHITE);
        }
    }
}

impl Draft {
    fn new(picture: Picture, pref: Option<&str>) -> Self {
        let key = Path::new(&picture.name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Self {
            experiment: None,
            fixed_experiment: false,
            version: Id::new(),
            preview: Preview::new(picture),
            run: String::new(),
            phenomenon: pref.unwrap_or_default().into(),
            key,
            category: String::new(),
            description: String::new(),
        }
    }

    pub(super) fn for_experiment(pic: Picture, eid: &str) -> Self {
        Self {
            experiment: Some(eid.into()),
            fixed_experiment: true,
            ..Self::new(pic, None)
        }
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

    pub(super) fn save(
        &self,
        store: &Store,
        db: &mut Db,
        submit: &mut Submit,
    ) -> Result<Id, String> {
        let issue = self.experiment.as_deref().map(|eid| {
            let mut i =
                rc_core::issues::ExperimentIssue::new(eid, rc_core::issues::IssueKind::Image);
            i.version_id = self.version.clone();
            i
        });
        if let Some(i) = &issue {
            i.validate_source(db, &self.run)?;
        } else if !db.runs.contains_key(&self.run) {
            return Err("请选择图像来自哪次运行。".into());
        }
        if self.key.trim().is_empty() {
            return Err("请填写样本编号，便于跨模型追踪。".into());
        }
        if !self.phenomenon.is_empty() && !db.phenomena.contains_key(&self.phenomenon) {
            return Err("原现象已移除，请重新选择。".into());
        }
        let id = new_id(Kind::Anomaly);
        let mut changes = vec![];
        if !self.phenomenon.is_empty() {
            let mut after = db.links.clone();
            after
                .insert(Link::new(&id, Role::Exhibits, &self.phenomenon))
                .map_err(|e| e.to_string())?;
            changes.push(Change::Links {
                before: db.links.clone(),
                after,
            });
        }
        let mut description = [self.category.trim(), self.description.trim()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if description.is_empty() {
            description = if self.preview.picture.marks.is_empty() {
                "错误图像待核对".into()
            } else {
                format!("已标注 {} 个区域", self.preview.picture.marks.len())
            };
        }
        let sample_ref = save_picture(store, &id, &self.preview.picture)?;
        let record = Anomaly {
            issue,
            id: id.clone(),
            run_id: self.run.clone(),
            sample_key: self.key.trim().to_owned(),
            sample_ref,
            description,
            provenance: Default::default(),
            observed_lineage_id: None,
            observed_graph_node: None,
            slice_id: None,
            conditions: String::new(),
        };
        changes.insert(0, Change::put(db, record));
        submit(db, Command::new(db, "保存错误图像与标注", changes))?;
        Ok(id)
    }

    fn form(&mut self, ui: &mut Ui, db: &Db, notice: &mut String) -> bool {
        if !self.fixed_experiment && !db.experiments.is_empty() {
            let before = self.experiment.clone();
            let name = before
                .as_deref()
                .map(|e| experiment_name(db, e))
                .unwrap_or_else(|| "选择所属实验".into());
            ComboBox::from_id_salt("image_experiment")
                .width(ui.available_width())
                .truncate()
                .selected_text(&name)
                .show_ui(ui, |ui| {
                    ui.set_max_width(450.);
                    let mut rows = db.experiments.values().collect::<Vec<_>>();
                    rows.sort_by_key(|e| e.seq);
                    for e in rows {
                        ui.selectable_value(
                            &mut self.experiment,
                            Some(e.id.clone()),
                            experiment_name(db, &e.id),
                        );
                    }
                })
                .response
                .on_hover_text(name);
            if before != self.experiment {
                self.version.clear();
                self.run.clear();
            }
        }
        if let Some(eid) = &self.experiment {
            super::errors::source_picker(ui, db, eid, &mut self.version, &mut self.run);
        } else if db.experiments.is_empty() {
            ui.strong("来自哪次运行");
            let mut runs = db.runs.values().collect::<Vec<_>>();
            runs.sort_by_key(|run| (std::cmp::Reverse(run.started_at), &run.id));
            let label = if self.run.is_empty() {
                "选择实验和运行".to_owned()
            } else {
                run_name(db, &self.run)
            };
            ComboBox::from_id_salt("error_run")
                .width(ui.available_width())
                .truncate()
                .selected_text(&label)
                .show_ui(ui, |ui| {
                    ui.set_max_width(450.);
                    for (n, r) in runs.iter().enumerate() {
                        let name = format!("{} · {}", n + 1, run_name(db, &r.id));
                        ui.selectable_value(&mut self.run, r.id.clone(), name);
                    }
                })
                .response
                .on_hover_text(label);
            if runs.is_empty() {
                ui.weak("请先创建实验，然后从「实验错误」保存图片。");
            }
        }
        ui.label("样本编号");
        ui.add(egui::TextEdit::singleline(&mut self.key).desired_width(f32::INFINITY));
        ui.label("关联现象（可选）");
        ComboBox::from_id_salt("error_phenomenon")
            .width(ui.available_width())
            .truncate()
            .selected_text(
                db.phenomena
                    .get(&self.phenomenon)
                    .map_or("暂不关联", |p| p.title.as_str()),
            )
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
            for name in ["误检", "漏检", "分类错误", "定位偏差", "标注错误", "其他"]
            {
                ui.selectable_value(&mut self.category, name.to_owned(), name);
            }
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.description)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .hint_text("补充说明，例如把行人识别成骑车人"),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("导入 YOLO 标注")
                .on_hover_text("选择与图像对应的检测框标注文件（.txt）")
                .clicked()
            {
                if let Some(path) = crate::settings::pick_file("选择 YOLO 检测框标注文件")
                {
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
            if ui
                .add_enabled(
                    !self.preview.picture.marks.is_empty(),
                    egui::Button::new("撤销上一个框"),
                )
                .clicked()
            {
                self.preview.picture.marks.pop();
                self.preview.hide_marks = false;
            }
        });
        ui.weak("选好类型后在图上拖动即可画框。已有标注的图片也可以直接保存。");
        ui.add_space(6.);
        ui.add_enabled(
            (self.experiment.is_some() || db.runs.contains_key(&self.run))
                && !self.key.trim().is_empty(),
            egui::Button::new("保存错误图像"),
        )
        .on_disabled_hover_text("请选择来源并填写样本编号")
        .clicked()
    }
}

impl ImageAnomalyState {
    pub(super) fn focus(&mut self, id: &str) {
        self.pending = Some(id.to_owned());
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        db: &mut Db,
        submit: &mut Submit,
        pref_phenomenon: Option<&str>,
    ) -> Result<Option<JumpTarget>, String> {
        if self.root != store.root() {
            *self = Self {
                root: store.root().to_owned(),
                pending: self.pending.take(),
                ..Default::default()
            };
        }
        if self
            .review
            .as_ref()
            .is_some_and(|(id, path, _)| db.anomalies.get(id).is_none_or(|a| a.sample_ref != *path))
        {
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
                                self.draft = Some(Draft::new(
                                    pic,
                                    pref_phenomenon.filter(|id| db.phenomena.contains_key(*id)),
                                ));
                                self.notice.clear();
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                }
            } else if self.review.is_some() {
                if ui.button("返回未保存的标注").clicked() {
                    self.review = None;
                    self.notice.clear();
                }
            } else if ui.button("放弃本次导入").clicked() {
                self.draft = None;
                self.notice.clear();
            }
            let mut saved = db
                .anomalies
                .values()
                .filter(|a| attachment_paths(&a.sample_ref).is_some())
                .collect::<Vec<_>>();
            saved.sort_by_key(|a| (&a.sample_key, &a.id));
            let selected = self
                .review
                .as_ref()
                .and_then(|(id, _, _)| db.anomalies.get(id));
            let label = selected
                .map(|a| format!("{} · {}", a.sample_key, a.description))
                .unwrap_or_else(|| format!("已保存的错误图像（{}）", saved.len()));
            ComboBox::from_id_salt("saved_images")
                .width(ui.available_width().clamp(180., 395.))
                .selected_text(label)
                .truncate()
                .show_ui(ui, |ui| {
                    ui.set_max_width(490.);
                    if saved.is_empty() {
                        ui.weak("尚未保存错误图像");
                    }
                    for a in saved {
                        let source = a.issue.as_ref().map_or_else(
                            || run_name(db, &a.run_id),
                            |i| experiment_name(db, &i.experiment_id),
                        );
                        let name = format!("{} · {}\n{}", a.sample_key, a.description, source);
                        if ui
                            .selectable_label(selected.is_some_and(|o| o.id == a.id), name)
                            .clicked()
                        {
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
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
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
                // 同样本图像并排对照（仅核对样本身份与原图坐标系后联动，缺图/异图独立查看）
                let peers: Vec<&Anomaly> = db
                    .anomalies
                    .values()
                    .filter(|other| {
                        other.id != *id && attachment_paths(&other.sample_ref).is_some()
                    })
                    .collect();
                if !peers.is_empty() {
                    if self
                        .compare_peer
                        .as_ref()
                        .is_some_and(|pid| !peers.iter().any(|o| o.id == *pid))
                    {
                        self.compare_peer = None;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("并排对照：");
                        let peer_label = self
                            .compare_peer
                            .as_ref()
                            .and_then(|pid| db.anomalies.get(pid))
                            .map(|o| format!("{} · {}", o.sample_key, o.description))
                            .unwrap_or_else(|| "单图查看（选择另一条记录对照）".into());
                        ComboBox::from_id_salt("anomaly_compare_peer")
                            .width(280.)
                            .selected_text(peer_label)
                            .truncate()
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.compare_peer, None, "单图查看");
                                for o in &peers {
                                    let same_tag = if o.sample_key == a.sample_key {
                                        "[同样本] "
                                    } else {
                                        ""
                                    };
                                    let lbl = format!("{same_tag}{} · {}", o.sample_key, o.description);
                                    ui.selectable_value(
                                        &mut self.compare_peer,
                                        Some(o.id.clone()),
                                        lbl,
                                    );
                                }
                            });
                    });
                }
                if let Some(peer_id) = self.compare_peer.clone() {
                    if let Some(peer) = db.anomalies.get(&peer_id) {
                        let same_sample = !a.sample_key.is_empty() && a.sample_key == peer.sample_key;
                        let left_side = rc_core::studio::external::ImageSide {
                            label: format!(
                                "{} · {}",
                                a.sample_key,
                                a.issue_version(db)
                                    .map(|v| super::tree_names::version_title(db, v))
                                    .unwrap_or_else(|| a.description.clone())
                            ),
                            source_id: Some(a.id.clone()),
                            image_ref: a.sample_ref.clone(),
                            width: Some(preview.picture.pixels.resolution()[0] as u32),
                            height: Some(preview.picture.pixels.resolution()[1] as u32),
                            boxes: Vec::new(),
                        };
                        let right_side = rc_core::studio::external::ImageSide {
                            label: format!(
                                "{} · {}",
                                peer.sample_key,
                                peer.issue_version(db)
                                    .map(|v| super::tree_names::version_title(db, v))
                                    .unwrap_or_else(|| peer.description.clone())
                            ),
                            source_id: Some(peer.id.clone()),
                            image_ref: peer.sample_ref.clone(),
                            width: None,
                            height: None,
                            boxes: Vec::new(),
                        };
                        let pair = rc_core::studio::external::ImageComparePair {
                            sample_key: if same_sample {
                                a.sample_key.clone()
                            } else {
                                format!("{} vs {}", a.sample_key, peer.sample_key)
                            },
                            dataset_version: None,
                            left: Some(left_side),
                            right: Some(right_side),
                            same_image_verified: same_sample,
                            note: String::new(),
                        };
                        if let Some(src) = show_synced_image_pairs(
                            ui,
                            store,
                            ("anomaly_pair_view", id.as_str(), peer_id.as_str()),
                            &[pair],
                            height.min(440.),
                        ) {
                            jump = Some(JumpTarget::ErrorImage(src));
                        }
                    }
                } else {
                    preview.paint(ui, None, height);
                }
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
                            self.review = Some((
                                id.clone(),
                                db.anomalies[&id].sample_ref.clone(),
                                draft.preview,
                            ));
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
    use super::*;
    use crate::views::tree_focus::FocusUi;
    #[test]
    fn image18_experiment_does_not_need_a_run_and_does_not_leak_to_other_experiments() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path(), "实验图像").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let path = tmp.path().join("待检查.png");
        image::RgbaImage::new(32, 24).save(&path).unwrap();
        let mut draft = Draft::for_experiment(load_picture(&path).unwrap(), "exp_verify");
        draft.version = "mv_a2".into();
        draft.preview.picture.marks.push(Mark {
            xyxy: [0.1, 0.2, 0.5, 0.8],
            label: "漏检".into(),
        });
        let mut history = crate::history::History::default();
        let id = draft
            .save(&store, &mut db, &mut |db, c| history.submit(&store, db, c))
            .unwrap();
        let loaded = store.load().unwrap().0;
        let a = &loaded.anomalies[&id];
        assert!(a.run_id.is_empty());
        assert_eq!(a.issue_version(&loaded).unwrap(), "mv_a2");
        assert_eq!(a.owners(&loaded), vec!["exp_verify"]);
        assert_eq!(
            reopen_picture(&store, &a.sample_ref).unwrap().marks[0].label,
            "漏检"
        );
        assert_eq!(
            rc_core::issues::for_experiment(&loaded, "exp_distinguish").len(),
            1
        );
        assert!(
            matches!(super::super::tree_focus::Focus::from_jump(&loaded,&JumpTarget::ErrorImage(id),None),
            Some(super::super::tree_focus::Focus::Experiment(e)) if e=="exp_verify")
        );
    }
    #[test]
    fn image49_requires_run_and_restores_image_boxes_and_phenomenon() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path(), "图片验收").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let path = tmp.path().join("雪天.png");
        image::RgbaImage::new(32, 24).save(&path).unwrap();
        let mut draft = Draft::new(load_picture(&path).unwrap(), Some("phen_own"));
        let bounds = Rect::from_min_size(pos2(50., 10.), vec2(200., 100.));
        let xyxy = normalized(bounds, pos2(200., 90.), pos2(30., 30.)).unwrap();
        assert_eq!(xyxy, [0., 0.2, 0.75, 0.8]);
        draft.preview.picture.marks.push(Mark {
            xyxy,
            label: "漏检".into(),
        });
        let mut history = crate::history::History::default();
        assert!(draft
            .save(&store, &mut db, &mut |_, _| panic!("不能代选运行"))
            .is_err());
        draft.run = "run_a0".into();
        let id = draft
            .save(&store, &mut db, &mut |db, c| history.submit(&store, db, c))
            .unwrap();
        let loaded = store.load().unwrap().0;
        assert_eq!(loaded.anomalies[&id].sample_key, "雪天");
        assert_eq!(loaded.anomalies[&id].run_id, "run_a0");
        let jump = crate::views::tree_focus::destination(&loaded, &id).unwrap();
        assert!(matches!(&jump, JumpTarget::ErrorImage(key) if key == &id));
        use crate::views::tree_focus::Focus;
        assert!(
            matches!(Focus::from_jump(&loaded, &jump, None), Some(Focus::Run { id, .. }) if id == "run_a0")
        );
        assert!(loaded.links.find(&id, Role::Exhibits, "phen_own").is_some());
        let picture = reopen_picture(&store, &loaded.anomalies[&id].sample_ref).unwrap();
        assert_eq!(picture.marks[0].xyxy, xyxy);
        history.step(false, &store, &mut db).unwrap();
        assert!(!db.anomalies.contains_key(&id));
        history.step(true, &store, &mut db).unwrap();
        assert!(reopen_picture(&store, &db.anomalies[&id].sample_ref).is_ok());
    }

    #[test]
    fn m3_same_image_verdict_guards_sync_mismatch_and_missing_side() {
        // Case 1: Verified same sample, dataset version & dimensions -> Synced
        assert_eq!(
            verify_same_image(
                true,
                Some("sample_01"),
                Some("sample_01"),
                Some("v2"),
                Some("v2"),
                Some((640, 480)),
                Some((640, 480)),
            ),
            SameImageVerdict::Synced
        );

        // Case 2: Different image dimensions -> Independent (never synced)
        assert!(matches!(
            verify_same_image(
                true,
                Some("sample_01"),
                Some("sample_01"),
                Some("v2"),
                Some("v2"),
                Some((640, 480)),
                Some((1280, 720)),
            ),
            SameImageVerdict::Independent(_)
        ));

        // Case 3: Different sample keys -> Independent
        assert!(matches!(
            verify_same_image(
                true,
                Some("sample_01"),
                Some("sample_02"),
                None,
                None,
                Some((640, 480)),
                Some((640, 480)),
            ),
            SameImageVerdict::Independent(_)
        ));

        // Case 4: Missing right side -> MissingSide (never infer fixed/regressed)
        assert_eq!(
            verify_same_image(
                true,
                Some("sample_01"),
                None,
                Some("v2"),
                None,
                Some((640, 480)),
                None,
            ),
            SameImageVerdict::MissingSide
        );
    }
}
