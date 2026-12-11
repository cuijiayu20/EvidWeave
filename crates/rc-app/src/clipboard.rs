//! Copy through the system pasteboard. A slow pasteboard service must not stall the window.
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Clipboard {
    pending: Option<Receiver<Result<(), String>>>,
    message: String,
    clear_at: Option<Instant>,
}

impl Clipboard {
    pub fn copy(&mut self, ctx: &egui::Context, text: String, label: &str) {
        self.copy_with(ctx, label, move || Ok(text));
    }

    pub fn copy_with(
        &mut self,
        ctx: &egui::Context,
        label: &str,
        prepare: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) {
        if self.pending.is_some() {
            self.message = format!("正在处理上一次复制，请稍后再复制{label}。");
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let task = std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                let result = prepare().and_then(|text| {
                    arboard::Clipboard::new()
                        .and_then(|mut board| board.set_text(text))
                        .map_err(|error| format!("复制失败：{error}。请重试。"))
                });
                let _ = sender.send(result);
                ctx.request_repaint();
            });
        self.clear_at = None;
        match task {
            Ok(_) => {
                self.pending = Some(receiver);
                self.message = format!("正在复制{label}…");
            }
            Err(error) => self.message = format!("无法开始复制：{error}。请重试。"),
        }
    }

    pub fn show_feedback(&mut self, ui: &mut egui::Ui) {
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    self.message = match result {
                        Ok(()) => {
                            let duration = Duration::from_secs(4);
                            self.clear_at = Some(Instant::now() + duration);
                            ui.ctx().request_repaint_after(duration);
                            "已复制到系统剪贴板，可在其他应用粘贴。".into()
                        }
                        Err(error) => error,
                    };
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.message = "复制未完成，请重试。".into();
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self
            .clear_at
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.message.clear();
            self.clear_at = None;
        }
        if !self.message.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(&self.message);
                if self.pending.is_none() && ui.small_button("关闭提示").clicked() {
                    self.message.clear();
                    self.clear_at = None;
                }
            });
        }
    }
}
