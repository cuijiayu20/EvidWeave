use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, RichText, Stroke, Theme, Ui};
use skrifa::{FontRef, MetadataProvider};
use std::fs;
use std::path::PathBuf;

pub const BLUE: Color32 = Color32::from_rgb(40, 85, 218);

pub const CARD_RADIUS: u8 = 12;
pub const CAPTION: f32 = 11.0;
pub const SMALL: f32 = 12.0;
pub const META: f32 = SMALL;
pub const BODY: f32 = 13.0;
pub const TITLE: f32 = 15.0;
pub const HEADING: f32 = 22.0;
pub const LINE_HEIGHT: f32 = 1.45;

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Palette {
    pub bg: Color32,
    pub dot: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub track: Color32,
    pub line: Color32,
    pub border_strong: Color32,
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
    pub ok_bg: Color32,
    pub bad: Color32,
    pub bad_bg: Color32,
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
        let subtle = rgb(0x8C98A9, 0x687588);
        Self {
            bg: rgb(0xF6F8FB, 0x0C1016),
            dot: rgb(0xD5DCE6, 0x222C3A),
            panel: rgb(0xFFFFFF, 0x141A23),
            raised: rgb(0xFFFFFF, 0x1B2330),
            control: rgb(0xFFFFFF, 0x1C2432),
            control_hover: rgb(0xE9EEF5, 0x253042),
            track: rgb(0xEBF0F6, 0x0F141C),
            line: rgb(0xDDE4EE, 0x242E3D),
            border_strong: rgb(0xCAD4E5, 0x313E52),
            ink: rgb(0x1E293C, 0xECF0F6),
            muted: rgb(0x60708A, 0x9BA7B8),
            subtle,
            flow: if dark {
                Color32::from_rgb(0x68, 0x8B, 0xFF)
            } else {
                BLUE
            },
            flow_bg: rgb(0xE8EFFF, 0x1B2748),
            hyp: rgb(0x7C3AED, 0xA78BFA),
            hyp_bg: rgb(0xF3EEFF, 0x241B3B),
            warn: rgb(0xD97706, 0xF59E0B),
            warn_bg: rgb(0xFEF6E7, 0x2D2212),
            ok: rgb(0x0D9468, 0x34D399),
            ok_bg: rgb(0xE7F8F2, 0x122D26),
            bad: rgb(0xE11D48, 0xFB7185),
            bad_bg: rgb(0xFEECEE, 0x311720),
            none: subtle,
        }
    }
}

// Measure mixed CJK / Latin titles with the active font and reserve only the glyphs' width.
pub fn crumb_width(ui: &Ui, title: &str, size: f32, limit: f32) -> f32 {
    let galley = ui.painter().layout_no_wrap(title.to_owned(), egui::FontId::proportional(size), Color32::WHITE);
    (galley.size().x.ceil() + 2.).min(limit.max(1.))
}

pub fn text(value: impl Into<String>, size: f32) -> RichText {
    RichText::new(value)
        .size(size)
        .line_height(Some(size * LINE_HEIGHT))
}

// Keep dialog chrome local: canvas controls and native sidebar sizes stay unchanged.
pub(crate) fn dialog_frame(ctx: &Context) -> egui::Frame {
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
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_stroke = Stroke::NONE;
    w.active.bg_stroke = Stroke::new(1., p.flow.gamma_multiply(0.50));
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

fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut candidates: Vec<PathBuf> = Vec::new();
    let preferred_cjk_names: &[&str];

    #[cfg(target_os = "macos")]
    {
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
        candidates.push(PathBuf::from(
            "/System/Library/PrivateFrameworks/FontServices.framework/Versions/A/Resources/Reserved/PingFangUI.ttc",
        ));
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
        preferred_cjk_names = &["PingFangSC-Regular"];
    }

    #[cfg(target_os = "windows")]
    {
        let mut font_dirs = Vec::new();
        let sys_fonts = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        font_dirs.push(sys_fonts);
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            font_dirs.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
        }
        let find_font = |names: &[&str]| -> Option<Vec<u8>> {
            for name in names {
                for dir in &font_dirs {
                    if let Ok(bytes) = fs::read(dir.join(name)) {
                        return Some(bytes);
                    }
                }
            }
            None
        };
        if let Some(bytes) = find_font(&["segoeui.ttf", "arial.ttf"]) {
            fonts
                .font_data
                .insert("SegoeUI".into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "SegoeUI".into());
        }
        if let Some(bytes) = find_font(&["CascadiaMono.ttf", "consola.ttf"]) {
            fonts
                .font_data
                .insert("WinMono".into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "WinMono".into());
        }
        if let Some(bytes) = find_font(&["seguisym.ttf"]) {
            fonts
                .font_data
                .insert("SegoeSymbol".into(), FontData::from_owned(bytes).into());
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("SegoeSymbol".into());
            }
        }
        for name in ["msyh.ttc", "Deng.ttf", "simhei.ttf", "simsun.ttc"] {
            for dir in &font_dirs {
                candidates.push(dir.join(name));
            }
        }
        preferred_cjk_names = &["MicrosoftYaHeiUI", "MicrosoftYaHei", "DengXian"];
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        candidates.extend(
            [
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            ]
            .map(PathBuf::from),
        );
        preferred_cjk_names = &["NotoSansCJKsc-Regular", "WenQuanYiMicroHei"];
    }

    let compatible_font = candidates.iter().find_map(|path| {
        let bytes = fs::read(path).ok()?;
        let mut first = None;
        // Prefer a drawable horizontal Simplified Chinese regular face with real glyph outlines.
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
            let name = face
                .localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME)
                .english_or_first()
                .map(|s| s.chars().collect::<String>());
            if name.as_deref().is_some_and(|n| n.starts_with('@')) {
                continue;
            }
            first.get_or_insert(index);
            if name
                .as_deref()
                .is_some_and(|n| preferred_cjk_names.contains(&n))
            {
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
            let list = fonts.families.entry(family).or_default();
            // Place CJK right after the primary Latin UI/Mono face so Chinese uses native glyphs before bundled fallbacks.
            let insert_at = if cfg!(target_os = "windows") && !list.is_empty() {
                1
            } else {
                list.len()
            };
            list.insert(insert_at, "CJK".into());
        }
    }
    fonts
}

// Preserve the exact geometry of compact actions in tables, trees and breadcrumbs.
// egui's frameless button normally suppresses all hover and focus feedback as well.
struct AppButtons;

impl egui::theme::StyleProvider<egui::widget_style::ButtonStyle> for AppButtons {
    fn style(&mut self, args: &egui::widget_style::StyleArgs<'_>) -> egui::widget_style::ButtonStyle {
        use egui::class::HasClasses;
        use egui::widget_style::{ButtonStyle, WidgetState};
        let mut button: ButtonStyle = egui::theme::DefaultStyle.style(args);
        if args.classes.has_class(&egui::Button::CLASS_NO_FRAME)
            && matches!(args.state, WidgetState::Hovered | WidgetState::Active)
        {
            let v = args.style.visuals.widgets.state(args.state);
            button.atom_layout.frame = egui::Frame::new()
                .fill(v.weak_bg_fill)
                .corner_radius(5)
                .inner_margin(egui::Margin::symmetric(3, 0))
                .outer_margin(egui::Margin::symmetric(-3, 0));
        }
        button
    }
}

pub fn install(ctx: &Context) {
    ctx.add_widget_theme::<egui::widget_style::ButtonStyle>(AppButtons);
    let fonts = build_font_definitions();
    ctx.set_fonts(fonts);
    let reduce_motion = crate::settings::reduce_motion();
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            if reduce_motion {
                style.animation_time = 0.0;
            }
            let dark = theme == Theme::Dark;
            let palette = Palette::new(dark);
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
            v.window_stroke = Stroke::new(1.0, palette.line);
            v.menu_corner_radius = 10.into();
            v.popup_shadow = egui::epaint::Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha(if dark { 96 } else { 28 }),
            };
            v.extreme_bg_color = if dark {
                Color32::from_rgb(0x10, 0x15, 0x1E)
            } else {
                Color32::WHITE
            };
            v.text_edit_bg_color = Some(if dark {
                Color32::from_rgb(0x10, 0x15, 0x1E)
            } else {
                Color32::from_rgb(237, 241, 247)
            });
            v.faint_bg_color = palette.bg;
            v.weak_text_color = Some(palette.muted);
            v.warn_fg_color = palette.warn;
            v.error_fg_color = palette.bad;
            v.interact_cursor = Some(egui::CursorIcon::PointingHand);
            v.button_frame = true;

            // 非交互卡片与分隔线
            v.widgets.noninteractive.bg_fill = palette.panel;
            v.widgets.noninteractive.weak_bg_fill = palette.panel;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.line);
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.ink);
            v.widgets.noninteractive.corner_radius = 8.into();

            // 静置按钮 / 下拉框 / 输入框：普通按钮融入背景，输入框与开关保留底色
            v.widgets.inactive.bg_fill = if dark { palette.control_hover } else { Color32::from_rgb(219, 226, 237) };
            v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = Stroke::NONE;
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, if dark { palette.ink } else { Color32::from_rgb(58, 69, 87) });
            v.widgets.inactive.corner_radius = 7.into();
            v.widgets.inactive.expansion = 0.0;

            // 悬停态：浅色底反馈
            v.widgets.hovered.bg_fill = palette.control_hover;
            v.widgets.hovered.weak_bg_fill = palette.control_hover;
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            v.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.ink);
            v.widgets.hovered.corner_radius = 7.into();
            v.widgets.hovered.expansion = 0.;

            // 按下激活态（保持 fg_stroke 为 ink，避免未显式配色的 strong 文本被染蓝）
            v.widgets.active.bg_fill = palette.flow_bg;
            v.widgets.active.weak_bg_fill = palette.flow_bg;
            v.widgets.active.bg_stroke = Stroke::new(1., palette.flow.gamma_multiply(0.42));
            v.widgets.active.fg_stroke = Stroke::new(1.0, palette.ink);
            v.widgets.active.corner_radius = 7.into();
            v.widgets.active.expansion = 0.0;

            // 展开菜单 / 下拉打开态
            v.widgets.open.bg_fill = palette.flow_bg;
            v.widgets.open.weak_bg_fill = palette.flow_bg;
            v.widgets.open.bg_stroke = Stroke::NONE;
            v.widgets.open.fg_stroke = Stroke::new(1.0, palette.ink);
            v.widgets.open.corner_radius = 7.into();
            v.widgets.open.expansion = 0.0;

            v.selection.bg_fill = palette.flow_bg;
            v.selection.stroke = Stroke::new(1.2, palette.flow);
            v.hyperlink_color = palette.flow;

            style.spacing.item_spacing = egui::vec2(8.0, 7.0);
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
            style.spacing.interact_size.y = 27.0;
            style.spacing.menu_margin = egui::Margin::same(6);
        });
    }
}

/// 标准内容大卡片容器（「卡片为一切」主容器：白/深石板卡面 + 1px 细边框 + 柔和环境投影）。
pub fn card_frame(p: &Palette) -> egui::Frame {
    let dark = p.panel.r() < 60;
    egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CARD_RADIUS)
        .inner_margin(14)
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 34 } else { 11 }),
        })
}

/// 紧凑子卡片容器（列表项、侧栏分块、指标小卡）。
pub fn sub_card_frame(p: &Palette) -> egui::Frame {
    let dark = p.panel.r() < 60;
    egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(10)
        .inner_margin(10)
        .shadow(egui::epaint::Shadow {
            offset: [0, 1],
            blur: 5,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 24 } else { 8 }),
        })
}

/// 工具栏卡片条（承托页面顶部筛选、搜索与新建按钮）。
pub fn toolbar_card(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(10, 7))
}

/// 主行动按钮（Primary CTA Card Button）：品牌靛蓝实心底 + 柔和外阴影 + 高对比白字。
pub fn primary_button(ui: &mut Ui, label: impl Into<String>) -> egui::Response {
    primary_button_sized(ui, label, egui::vec2(0.0, 29.0))
}

pub fn primary_button_sized(
    ui: &mut Ui,
    label: impl Into<String>,
    min_size: egui::Vec2,
) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let base = if dark {
        Color32::from_rgb(0x47, 0x6E, 0xF5)
    } else {
        BLUE
    };
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = base;
        w.inactive.weak_bg_fill = base;
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.bg_fill = base.lerp_to_gamma(Color32::WHITE, 0.10);
        w.hovered.weak_bg_fill = base.lerp_to_gamma(Color32::WHITE, 0.10);
        w.hovered.bg_stroke = Stroke::NONE;
        w.active.bg_fill = base.lerp_to_gamma(Color32::BLACK, 0.12);
        w.active.weak_bg_fill = base.lerp_to_gamma(Color32::BLACK, 0.12);
        w.active.bg_stroke = Stroke::new(1.0, base);
        ui.add(
            egui::Button::new(text(label, BODY).color(Color32::WHITE).strong())
                .corner_radius(8)
                .min_size(min_size),
        )
    })
    .inner
}

/// 轻巧微卡片胶囊按钮（用于跳转入口、相关工作、标签操作）。
pub fn chip_button(ui: &mut Ui, label: impl Into<String>) -> egui::Response {
    let p = Palette::from_ui(ui);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.weak_bg_fill = p.flow_bg;
        w.hovered.bg_stroke = Stroke::NONE;
        ui.add(
            egui::Button::new(RichText::new(label).size(SMALL).color(p.ink))
                .corner_radius(6)
                .min_size(egui::vec2(0.0, 23.0)),
        )
    })
    .inner
}

/// 分段选项卡槽（Shadcn / macOS Segmented Control Track）：把原本散落的标签收进统一的圆角卡槽。
pub fn segmented_bar<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::from_ui(ui);
    egui::Frame::new()
        .fill(p.track)
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(3, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            add_contents(ui)
        })
        .inner
}

/// 分段槽内的单个选项卡：选中态浮起为独立小卡片，未选中态为安静无框文字胶囊。
pub fn segment(ui: &mut Ui, active: bool, label: impl Into<String>) -> egui::Response {
    segment_sized(ui, active, label, BODY, egui::vec2(10.0, 4.0))
}

/// 紧凑型分段选项卡（用于窄侧栏与高密度子栏，确保单行不折行）。
pub fn compact_segment(ui: &mut Ui, active: bool, label: impl Into<String>) -> egui::Response {
    segment_sized(ui, active, label, SMALL, egui::vec2(5.0, 3.0))
}

fn segment_sized(
    ui: &mut Ui,
    active: bool,
    label: impl Into<String>,
    font_size: f32,
    pad: egui::Vec2,
) -> egui::Response {
    let p = Palette::from_ui(ui);
    let dark = ui.visuals().dark_mode;
    let label_str = label.into();
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = pad;
        let w = &mut ui.visuals_mut().widgets;
        if active {
            let fill = if dark { p.control_hover } else { p.panel };
            w.inactive.weak_bg_fill = fill;
            w.inactive.bg_fill = fill;
            w.inactive.bg_stroke = Stroke::NONE;
            w.hovered.weak_bg_fill = fill;
            w.hovered.bg_stroke = Stroke::NONE;
        } else {
            w.inactive.weak_bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_fill = Color32::TRANSPARENT;
            w.inactive.bg_stroke = Stroke::NONE;
            w.hovered.weak_bg_fill = p.panel.gamma_multiply(if dark { 0.55 } else { 0.72 });
            w.hovered.bg_stroke = Stroke::NONE;
        }
        let rt = if active {
            RichText::new(label_str)
                .size(font_size)
                .color(p.flow)
                .strong()
        } else {
            RichText::new(label_str).size(font_size).color(p.muted)
        };
        ui.add(
            egui::Button::new(rt)
                .corner_radius(6)
                .min_size(egui::vec2(0.0, 24.0)),
        )
    })
    .inner
}

pub const CMD_KEY: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};

pub fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_fonts_include_drawable_cjk_glyphs() {
        let defs = build_font_definitions();
        #[cfg(target_os = "windows")]
        {
            assert!(defs.font_data.contains_key("CJK"), "Windows 应加载中文字体");
            assert!(defs.font_data.contains_key("SegoeUI"), "Windows 应加载 Segoe UI");
            assert!(defs.font_data.contains_key("WinMono"), "Windows 应加载等宽字体");
            let cjk = &defs.font_data["CJK"];
            let bytes: &[u8] = (*cjk.font).as_ref();
            let face = FontRef::from_index(bytes, cjk.index).unwrap();
            for ch in ['研', '脉', '实', '验', '画', '布'] {
                assert!(
                    face.charmap()
                        .map(ch)
                        .and_then(|g| face.outline_glyphs().get(g))
                        .is_some(),
                    "缺少中文字形：{ch}"
                );
            }
            assert!(defs.families[&FontFamily::Proportional]
                .iter()
                .any(|f| f == "CJK"));
            assert!(defs.families[&FontFamily::Monospace]
                .iter()
                .any(|f| f == "CJK"));
        }
        let _ = defs;
    }
}
