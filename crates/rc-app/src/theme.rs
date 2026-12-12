use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, RichText, Stroke, Theme, Ui};
use skrifa::{FontRef, MetadataProvider};
use std::fs;
use std::path::PathBuf;

pub const BLUE: Color32 = Color32::from_rgb(51, 88, 224);

pub const CARD_RADIUS: u8 = 10;
pub const CAPTION: f32 = 11.0;
pub const SMALL: f32 = 12.0;
pub const META: f32 = SMALL;
pub const BODY: f32 = 13.0;
pub const TITLE: f32 = 15.0;
pub const HEADING: f32 = 22.0;
pub const LINE_HEIGHT: f32 = 1.45;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub dot: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub subtle: Color32,
    pub flow: Color32,
    pub flow_bg: Color32,
    pub hyp: Color32,
    pub hyp_bg: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub ok: Color32,
    pub bad: Color32,
    pub none: Color32,
}

/// 每个窗口每次绘制分别保留一个交互焦点、一个状态和一条连线。
/// 模型栏、总画布节点、差距正文和锚点连线共享这三个位置。
/// 原生控件、导航和应用标志在数据画布之外。
#[derive(Clone, Copy)]
pub enum Focus {
    Interaction,
    Status,
    Connection,
}

#[derive(Clone, Default)]
struct FocusSlots {
    pass: u64,
    occupied: [bool; 3],
}

impl Palette {
    pub fn from_ui(ui: &Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }

    pub fn focus(self, painter: &egui::Painter, bounds: egui::Rect, role: Focus) -> Self {
        if !painter.clip_rect().intersects(bounds) {
            return self.quiet();
        }
        let ctx = painter.ctx();
        let pass = ctx.cumulative_pass_nr();
        let key = egui::Id::unique(("content-color-focus", ctx.viewport_id()));
        let available = ctx.data_mut(|data| {
            let state = data.get_temp_mut_or_default::<FocusSlots>(key);
            if state.pass != pass {
                *state = FocusSlots {
                    pass,
                    ..Default::default()
                };
            }
            !std::mem::replace(&mut state.occupied[role as usize], true)
        });
        if available {
            self
        } else {
            self.quiet()
        }
    }

    /// 弱化非焦点元素的饱和度，保留语义色相和亮度。
    pub fn quiet(self) -> Self {
        fn tint(c: Color32, base: Color32) -> Color32 {
            let gray =
                (u16::from(base.r()) * 2 + u16::from(base.g()) * 5 + u16::from(base.b())) / 8;
            let channel = |v: u8| ((gray * 7 + u16::from(v)) / 8) as u8;
            Color32::from_rgb(channel(c.r()), channel(c.g()), channel(c.b()))
        }
        Self {
            flow: tint(self.flow, self.muted),
            hyp: tint(self.hyp, self.muted),
            warn: tint(self.warn, self.muted),
            ok: tint(self.ok, self.muted),
            bad: tint(self.bad, self.muted),
            flow_bg: tint(self.flow_bg, self.bg),
            hyp_bg: tint(self.hyp_bg, self.bg),
            warn_bg: tint(self.warn_bg, self.bg),
            ..self
        }
    }

    pub fn new(dark: bool) -> Self {
        let rgb = |light: u32, night: u32| {
            let n = if dark { night } else { light };
            Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
        };
        let subtle = rgb(0x9AA5B1, 0x677382);
        Self {
            bg: rgb(0xF5F7FA, 0x0E1217),
            dot: rgb(0xD9DEE5, 0x222A33),
            panel: rgb(0xFFFFFF, 0x151B22),
            raised: rgb(0xFFFFFF, 0x1B222B),
            line: rgb(0xE4E7EB, 0x262E38),
            ink: rgb(0x1F2933, 0xE6EAF0),
            muted: rgb(0x52606D, 0xA3AEBB),
            subtle,
            flow: if dark {
                Color32::from_rgb(0x6E, 0x8C, 0xFF)
            } else {
                BLUE
            },
            flow_bg: rgb(0xECF0FD, 0x1A2340),
            hyp: rgb(0x7C3AED, 0xA78BFA),
            hyp_bg: rgb(0xF2ECFE, 0x241B3A),
            warn: rgb(0xE08A00, 0xF5B142),
            warn_bg: rgb(0xFEF5E6, 0x2E2414),
            ok: rgb(0x0E9F6E, 0x34C38F),
            bad: rgb(0xE11D48, 0xFB5A7C),
            none: subtle,
        }
    }
}

pub fn text(value: impl Into<String>, size: f32) -> RichText {
    RichText::new(value)
        .size(size)
        .line_height(Some(size * LINE_HEIGHT))
}

// Keep dialog chrome local: canvas controls and native sidebar sizes stay unchanged.
fn dialog_frame(ctx: &Context) -> egui::Frame {
    let dark = ctx.global_style().visuals.dark_mode;
    let palette = Palette::new(dark);
    egui::Frame::new()
        .fill(palette.raised)
        .stroke(Stroke::new(
            1.0,
            if dark { palette.dot } else { palette.line },
        ))
        .corner_radius(16)
        .inner_margin(egui::Margin::symmetric(20, 18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 9],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 115 } else { 46 }),
        })
}

pub fn modal(ctx: &Context, id: egui::Id) -> egui::Modal {
    let shade = if ctx.global_style().visuals.dark_mode {
        Color32::from_black_alpha(125)
    } else {
        Color32::from_rgba_unmultiplied(18, 31, 54, 63)
    };
    egui::Modal::new(id)
        .frame(dialog_frame(ctx))
        .backdrop_color(shade)
}

fn dialog_width(ctx: &Context) -> f32 {
    (ctx.content_rect().width() - 76.0).max(165.0)
}

pub fn dialog_height(ctx: &Context, reserved: f32) -> f32 {
    (ctx.content_rect().height() - reserved).max(64.0)
}

/// The board and comparison editors are movable and can stay beside the document.
pub fn editor_window(ctx: &Context, title: &str, preferred_width: f32) -> egui::Window<'static> {
    let width = dialog_width(ctx);
    egui::Window::new(text(title, 17.0).strong())
        .frame(dialog_frame(ctx))
        .collapsible(false)
        .default_width(preferred_width.min(width))
        // Fit the inner card list and footer before falling back to scrolling on small screens.
        .default_height(490.0_f32.min(dialog_height(ctx, 112.0)))
        .min_width(250.0_f32.min(width))
        .max_width(width)
        .max_height(dialog_height(ctx, 112.0))
        .vscroll(true)
}

pub fn dialog_body(ui: &mut Ui, preferred_width: f32) {
    ui.set_width(preferred_width.min(dialog_width(ui.ctx())));
    dialog_fields(ui);
}

pub fn dialog_fields(ui: &mut Ui) {
    let p = Palette::from_ui(ui);
    let style = ui.style_mut();
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(11., 6.);
    style.spacing.interact_size.y = 29.;
    style.visuals.text_edit_bg_color = Some(p.bg);
    let w = &mut style.visuals.widgets;
    w.inactive.corner_radius = 8.into();
    w.hovered.corner_radius = 8.into();
    w.active.corner_radius = 8.into();
    w.open.corner_radius = 8.into();
    w.inactive.bg_stroke = Stroke::new(1., p.line);
    w.hovered.bg_stroke = Stroke::new(1., p.flow.gamma_multiply(0.6));
    w.active.bg_stroke = Stroke::new(1.5, p.flow);
}

pub fn dialog_heading(ui: &mut Ui, title: &str, subtitle: &str) {
    let p = Palette::from_ui(ui);
    ui.label(text(title, 19.).strong().color(p.ink));
    if !subtitle.is_empty() {
        ui.add_space(-4.);
        ui.label(text(subtitle, BODY).color(p.muted));
    }
    ui.add_space(4.);
}

/// Keep validation local to each editor and never bind a destructive action to Enter.
pub fn dialog_actions(ui: &mut Ui, label: &str, enabled: bool, destructive: bool) -> Option<bool> {
    ui.add_space(2.);
    ui.separator();
    ui.add_space(2.);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let enabled_color = if destructive {
            Color32::from_rgb(193, 39, 63)
        } else {
            BLUE
        };
        let main = ui
            .scope(|ui| {
                let w = &mut ui.visuals_mut().widgets;
                w.inactive.weak_bg_fill = enabled_color;
                w.hovered.weak_bg_fill = enabled_color.lerp_to_gamma(Color32::WHITE, 0.09);
                w.active.weak_bg_fill = enabled_color.lerp_to_gamma(Color32::BLACK, 0.13);
                ui.add_enabled(
                    enabled,
                    egui::Button::new(text(label, BODY).color(Color32::WHITE).strong())
                        .min_size(egui::vec2(82., 32.))
                        .stroke(Stroke::NONE),
                )
            })
            .inner;
        let cancel = ui.add(egui::Button::new("取消").min_size(egui::vec2(68., 32.)));
        if main.clicked() {
            Some(true)
        } else if cancel.clicked() {
            Some(false)
        } else {
            None
        }
    })
    .inner
}

/// 段落保存前后使用相同的字号和行高。
pub fn body_layout(
    ui: &Ui,
    buffer: &dyn egui::TextBuffer,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    job.first_row_min_height = BODY * LINE_HEIGHT;
    job.append(
        buffer.as_str(),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(BODY),
            line_height: Some(BODY * LINE_HEIGHT),
            color: Palette::from_ui(ui).ink,
            ..Default::default()
        },
    );
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

// 单位质量阻尼弹簧对单位阶跃的解析解。和屏幕刷新率无关。
pub fn spring(seconds: f32) -> f32 {
    let decay = 26.0_f32 / 2.0;
    let frequency = (280.0_f32 - decay * decay).sqrt();
    let time = seconds.max(0.0);
    let angle = frequency * time;
    1.0 - (-decay * time).exp() * (angle.cos() + decay / frequency * angle.sin())
}

/// 两层阴影和选中光晕绘制在卡片边框下方（静置态）。
pub fn card(p: &egui::Painter, r: egui::Rect, zoom: f32, selected: bool, colors: &Palette) {
    card_elevated(p, r, zoom, selected, 0.0, false, true, colors);
}

/// M3 增补 2 · 卡片交互浮动（沿用双层阴影）：
/// - 静置：`lift = 0`；悬停：卡面轻抬约 2pt、阴影略加深；拖动：保持浮起、阴影进一步加深；
/// - 松手/离开：由调用方以短弹簧回落到 0；
/// - `reduce_motion = true` 时禁止位移（仅切换静态阴影），绝不改变逻辑布局、命中区域与锚点连线。
/// 返回用于绘制卡面文字的视觉矩形（`reduce_motion` 或静置时等于原 `r`）。
#[allow(clippy::too_many_arguments)]
pub fn card_elevated(
    p: &egui::Painter,
    r: egui::Rect,
    zoom: f32,
    selected: bool,
    lift_progress: f32,
    dragging: bool,
    reduce_motion: bool,
    colors: &Palette,
) -> egui::Rect {
    let radius = (f32::from(CARD_RADIUS) * zoom).round() as u8;
    let clamped = lift_progress.clamp(0.0, 1.35);
    let shadow_t = if dragging {
        1.35
    } else if reduce_motion {
        if lift_progress > 0.5 { 1.0 } else { 0.0 }
    } else {
        clamped.clamp(0.0, 1.0)
    };
    let lift_pt = if reduce_motion {
        0.0
    } else if dragging {
        2.5 * zoom
    } else {
        2.0 * zoom * clamped
    };
    let draw_rect = r.translate(egui::vec2(0.0, -lift_pt));

    // 深色模式下提高阴影可见度，浅色保持克制双层阴影
    let dark = p.ctx().global_style().visuals.dark_mode;
    let alpha_scale = if dark { 1.8 } else { 1.0 };
    let layers = [
        (
            4.0 + 2.2 * shadow_t,
            12.0 + 5.0 * shadow_t,
            ((15.0 + 8.0 * shadow_t) * alpha_scale).min(72.0) as u8,
        ),
        (
            1.0 + 1.0 * shadow_t,
            2.0 + 2.5 * shadow_t,
            ((10.0 + 5.0 * shadow_t) * alpha_scale).min(48.0) as u8,
        ),
    ];
    for (offset, blur, alpha) in layers {
        p.add(
            egui::epaint::Shadow {
                offset: [0, (offset * zoom).round() as i8],
                blur: (blur * zoom).round() as u8,
                spread: 0,
                color: Color32::from_black_alpha(alpha),
            }
            .as_shape(draw_rect, radius),
        );
    }
    if selected {
        p.rect_filled(
            draw_rect.expand(3.0 * zoom),
            radius + (3.0 * zoom).round() as u8,
            colors.flow_bg,
        );
    }
    p.rect(
        draw_rect,
        radius,
        colors.panel,
        Stroke::new(zoom, if selected { colors.flow } else { colors.line }),
        egui::StrokeKind::Inside,
    );
    draw_rect
}

pub fn contested_dot(p: &egui::Painter, at: egui::Pos2, radius: f32, colors: &Palette) {
    for (start, color) in [(0.0, colors.ok), (std::f32::consts::PI, colors.bad)] {
        let rim = (0..=12)
            .map(|n| {
                let angle = start + (n as f32 / 12.0 - 0.5) * std::f32::consts::PI;
                at + egui::Vec2::angled(angle) * radius
            })
            .collect();
        p.add(egui::Shape::convex_polygon(rim, color, Stroke::NONE));
    }
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (family, file) in [
        (FontFamily::Proportional, "SFNS"),
        (FontFamily::Monospace, "SFNSMono"),
    ] {
        if let Ok(bytes) = fs::read(format!("/System/Library/Fonts/{file}.ttf")) {
            fonts
                .font_data
                .insert(file.into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, file.into());
        }
    }
    let mut candidates = vec![PathBuf::from("/System/Library/PrivateFrameworks/FontServices.framework/Versions/A/Resources/Reserved/PingFangUI.ttc")];
    if let Ok(groups) = fs::read_dir("/System/Library/AssetsV2") {
        for group in groups.flatten().filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("com_apple_MobileAsset_Font")
        }) {
            if let Ok(entries) = fs::read_dir(group.path()) {
                candidates.extend(
                    entries
                        .flatten()
                        .map(|e| e.path().join("AssetData/PingFang.ttc")),
                );
            }
        }
    }
    candidates.extend(
        [
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
        ]
        .map(PathBuf::from),
    );
    let compatible_font = candidates.iter().find_map(|path| {
        let bytes = fs::read(path).ok()?;
        let mut first = None;
        // Some macOS UI faces contain Apple-only outlines. Such a face has character mappings
        // but draws no Chinese text in egui. Prefer a drawable Simplified Chinese regular face.
        for index in 0.. {
            let Ok(face) = FontRef::from_index(&bytes, index) else {
                break;
            };
            if face
                .charmap()
                .map('研')
                .and_then(|glyph| face.outline_glyphs().get(glyph))
                .is_none()
            {
                continue;
            }
            first.get_or_insert(index);
            let name = face
                .localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME)
                .english_or_first()
                .map(|s| s.chars().collect::<String>());
            if name.as_deref() == Some("PingFangSC-Regular") {
                first = Some(index);
                break;
            }
            if !bytes.starts_with(b"ttcf") {
                break;
            }
        }
        let mut font = FontData::from_owned(bytes);
        font.index = first?;
        Some(font)
    });
    if let Some(font) = compatible_font {
        fonts.font_data.insert("CJK".into(), font.into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("CJK".into());
        }
    }
    ctx.set_fonts(fonts);
    let reduce_motion = crate::settings::reduce_motion();
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            if reduce_motion {
                style.animation_time = 0.0;
            }
            let palette = Palette::new(theme == Theme::Dark);
            for (role, size) in [
                (egui::TextStyle::Small, CAPTION),
                (egui::TextStyle::Body, BODY),
                (egui::TextStyle::Button, BODY),
                (egui::TextStyle::Heading, HEADING),
                (egui::TextStyle::Monospace, BODY),
            ] {
                if let Some(font) = style.text_styles.get_mut(&role) {
                    font.size = size;
                }
            }
            let v = &mut style.visuals;
            v.panel_fill = palette.panel;
            v.window_fill = palette.raised;
            v.window_corner_radius = CARD_RADIUS.into();
            v.extreme_bg_color = palette.bg;
            v.faint_bg_color = palette.bg;
            v.weak_text_color = Some(palette.muted);
            v.warn_fg_color = palette.warn;
            v.error_fg_color = palette.bad;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.line);
            v.widgets.noninteractive.fg_stroke.color = palette.ink;
            v.widgets.inactive.weak_bg_fill = palette.bg;
            v.widgets.inactive.fg_stroke.color = palette.ink;
            v.widgets.hovered.weak_bg_fill = palette.flow_bg;
            v.widgets.hovered.fg_stroke.color = palette.ink;
            v.selection.bg_fill = palette.flow_bg;
            v.selection.stroke.color = palette.flow;
            v.hyperlink_color = palette.flow;
            style.spacing.item_spacing = egui::vec2(8.0, 7.0);
            style.spacing.button_padding = egui::vec2(9.0, 5.0);
            style.spacing.interact_size.y = 25.0;
        });
    }
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(text(title, SMALL).color(ui.visuals().weak_text_color()));
    ui.add_space(2.0);
}

pub fn logo(p: &egui::Painter, center: egui::Pos2, size: f32) {
    let r = egui::Rect::from_center_size(center, egui::vec2(size, size));
    let flow = Palette::new(p.ctx().global_style().visuals.dark_mode).flow;
    p.rect_filled(r, size * 0.24, flow);
    for (x, y) in [(0.32, 0.64), (0.50, 0.51), (0.68, 0.37)] {
        let at = r.min + egui::vec2(size * x, size * y);
        let rc = egui::Rect::from_center_size(at, egui::vec2(size * 0.39, size * 0.29));
        p.rect_filled(rc, 2.0, flow);
        p.rect_stroke(
            rc,
            2.0,
            Stroke::new((size * 0.045).max(1.0), Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    }
}
