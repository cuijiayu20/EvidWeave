//! Keep the standard macOS application menu and expose the workbench commands beside it.
use crate::dialogs::DialogKind;
use crate::shell::{Action, Page};
use objc2::{
    define_class, msg_send, rc::Retained, sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSString};
use std::cell::RefCell;

struct MenuState {
    ctx: egui::Context,
    pending: RefCell<Vec<MenuCommand>>,
}

pub enum MenuCommand {
    Search,
    Undo,
    Redo,
    Run(Action),
}

define_class!(
    // SAFETY: NSObject has no additional subclass invariants, and AppKit uses this target on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuState]
    struct ResearchCanvasMenuTarget;

    impl ResearchCanvasMenuTarget {
        #[unsafe(method(performResearchCanvasAction:))]
        fn perform(&self, sender: &NSMenuItem) {
            let command = match sender.tag() {
                0 => MenuCommand::Search,
                1 => MenuCommand::Run(Action::Page(Page::Board)),
                2 => MenuCommand::Run(Action::Page(Page::Compare)),
                3 => MenuCommand::Run(Action::Page(Page::Domain)),
                4 => MenuCommand::Run(Action::Page(Page::Ideal)),
                5 => MenuCommand::Run(Action::Dialog(DialogKind::OpenSpace)),
                6 => MenuCommand::Run(Action::Dialog(DialogKind::NewSpace)),
                7 => MenuCommand::Run(Action::Dialog(DialogKind::NewProject)),
                8 => MenuCommand::Run(Action::Dialog(DialogKind::Register)),
                9 => MenuCommand::Run(Action::Dialog(DialogKind::Migrate)),
                10 => MenuCommand::Undo,
                11 => MenuCommand::Redo,
                12 => MenuCommand::Run(Action::Page(Page::Guide)),
                16 => MenuCommand::Run(Action::Page(Page::Statistics)),
                15 => MenuCommand::Run(Action::Page(Page::Overview)),
                14 => MenuCommand::Run(Action::Page(Page::Settings)),
                13 => MenuCommand::Run(Action::Page(Page::Backup)),
                _ => return
            };
            self.ivars().pending.borrow_mut().push(command);
            self.ivars().ctx.request_repaint();
        }
    }
);

pub struct Menu(Retained<ResearchCanvasMenuTarget>);
impl Menu {
    pub fn install(ctx: &egui::Context) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let bar = NSApplication::sharedApplication(mtm).mainMenu()?;
        let allocated = ResearchCanvasMenuTarget::alloc(mtm).set_ivars(MenuState {
            ctx: ctx.clone(),
            pending: RefCell::default(),
        });
        // SAFETY: NSObject's inherited init returns its initialized instance.
        let target: Retained<ResearchCanvasMenuTarget> =
            unsafe { msg_send![super(allocated), init] };
        for (name, commands) in [
            (
                "文件",
                &[
                    (5, "打开空间…", "o"),
                    (14, "设置…", ","),
                    (13, "备份与恢复…", ""),
                    (6, "新建空间…", ""),
                    (7, "新建项目…", "n"),
                    (8, "关联已有项目…", ""),
                    (9, "迁移旧工作区…", ""),
                ][..],
            ),
            ("编辑", &[(10, "撤销", "z"), (11, "重做", "Z")][..]),
            (
                "视图",
                &[
                    (0, "命令面板…", "k"),
                    (1, "空间总览", "1"),
                    (15, "项目总览", ""),
                    (16, "跨实验统计", ""),
                    (12, "研究导航", ""),
                    (2, "对照现状与目标", "2"),
                    (3, "梳理领域知识", "3"),
                    (4, "定义理想能力", "4"),
                ][..],
            ),
        ] {
            let title = NSString::from_str(name);
            let sub = NSMenu::new(mtm);
            sub.setTitle(&title);
            for &(tag, text, key) in commands {
                // SAFETY: The target implements this selector with one NSMenuItem argument and is retained by Menu.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(text),
                        Some(sel!(performResearchCanvasAction:)),
                        &NSString::from_str(key),
                    )
                };
                item.setTag(tag);
                unsafe {
                    item.setTarget(Some(&target));
                }
                sub.addItem(&item);
            }
            let item = NSMenuItem::new(mtm);
            item.setTitle(&title);
            item.setSubmenu(Some(&sub));
            bar.addItem(&item);
        }
        Some(Self(target))
    }
    pub fn drain(&self) -> Vec<MenuCommand> {
        std::mem::take(&mut *self.0.ivars().pending.borrow_mut())
    }
}
