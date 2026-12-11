//! 把 AppKit 材质放到 Metal 画布后面，保留 winit 的内容视图和事件处理。
use objc2::{rc::Retained, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectView,
    NSWindowOrderingMode,
};
use objc2_foundation::NSRect;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub struct Sidebar {
    content: Retained<NSView>,
    material: Retained<NSVisualEffectView>,
    dark: Option<bool>,
}

impl Sidebar {
    pub fn install(frame: &eframe::Frame) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = frame.window_handle().ok()?.as_raw() else {
            return None;
        };
        // AppKit 窗口句柄提供当前内容视图；本函数始终在主线程运行。
        let content = unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) }?;
        let parent = unsafe { content.superview() }?;
        let material =
            NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
        material.setMaterial(NSVisualEffectMaterial::Sidebar);
        material.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        // 放在整个 Metal 视图之后，避免原生子视图遮住侧栏按钮。
        parent.addSubview_positioned_relativeTo(
            &material,
            NSWindowOrderingMode::Below,
            Some(&content),
        );
        Some(Self {
            content,
            material,
            dark: None,
        })
    }

    pub fn sync(&mut self, width: f32, viewport_width: f32, dark: bool) {
        let mut rect = self.content.frame();
        // egui 支持界面缩放，侧栏宽度要先换算成 AppKit 的逻辑点。
        rect.size.width *= f64::from((width / viewport_width.max(1.0)).clamp(0.0, 1.0));
        if self.material.frame() != rect {
            self.material.setFrame(rect);
        }
        if self.dark != Some(dark) {
            let name = unsafe {
                if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            self.material
                .setAppearance(NSAppearance::appearanceNamed(name).as_deref());
            self.dark = Some(dark);
        }
    }
}
