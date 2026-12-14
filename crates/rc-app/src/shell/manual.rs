//! Searchable offline help. Actions navigate, they never write a record.
use super::studio::Mode;
use super::*;
use crate::views::project_tree::View;
use theme::{text, Palette};

#[derive(Default)]
pub(super) struct Manual {
    pub(super) visible: bool,
    selected: usize,
    query: String,
}
impl Manual {
    pub(super) fn open(&mut self, topic: usize) {
        self.visible = true;
        self.query.clear();
        self.selected = topic;
    }
}

struct Topic(
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);
const TOPICS:&[Topic]=&[
    Topic("模型版本树与卡片","单击写作，双击进入子卡，右键查看关系",&[
        "点左侧「版本树」图标，在侧面查看模型和版本。也可以在「研究库 → 版本树」打开完整视图。点三角展开版本分支，单击模型或版本名称打开写作，双击同一张卡进入子画布。点顶部路径回到上层。",
        "右键卡片打开「卡片关系」，按类别找到相关实验、运行或其他卡片。右键模型版本还可以查看方法流程和实现架构。未关联模型的记录可以从「全部卡片」找到。",
        "视图按规则自动汇集记录。画布由你挑选卡片、摆放和连线。两个地方共用原卡，移出画布不会删除记录。",
        "点「文件 → 新建项目」，给项目命名并选择文件夹。不同项目可放在同一工作区，顶栏可切换。"],"新建项目"),
    Topic("问题与假设","怎样区分两个解释？",&[
        "在「领域与理想模型」对照技术路线、基本假设和目标能力。也可以直接在「问题工作台」点「＋ 新问题」。",
        "同一个问题下点「＋ 假设」，分别记录候选框没生成、候选框被阈值过滤等解释。勾选希望一起验证的假设，点击「检验勾选的假设」。",
        "在「预测矩阵」写明不同假设分别预期什么。结果回来后逐条关联观察并核对。已有实测之后再填的预测会标记为事后补记。"],"打开问题工作台"),
    Topic("实验与对照","从实验计划到结果",&[
        "先在模型版本树添加基线。回到问题工作台点「设计实验」，勾选计划比较的模型版本，写清唯一改动和保持不变的条件。",
        "在自己的训练环境运行模型。用 Python 记录器保存运行，或准备实际配置、日志与评测结果。运行导入后，在实验中关联实际运行，核对数据版本、样本切片和指标。",
        "打开「实验记录」读报告。在列表勾选两项实验后点「比较所选」。选中一项可核对代码、参数和具体评测。如果数据条件不同，分开看结果。到「条件与证据」记录判定，再把理由和适用范围写入「决策历史」。"],"查看实验记录"),
    Topic("追查 AI 的改动","从分数追到代码",&[
        "从实验报告确认实际运行版本。打开「模型版本树」，找到该版本的「相比父版本」，核对新增、移除和修改的组件，以及参数前后值。",
        "对照版本卡里的 Git 提交、配置、权重和运行日志。提交号相同，参数仍可能不同。计划与运行值冲突时保留两个值和出处。",
        "在「设置 → 项目与源码」指定本机代码仓库。从「方法与架构」逐层打开组件，查看文件、行号和函数。查看历史代码前核对本地提交。",
        "从实验结果判断改动是否有效。若同时改了两个组件，保留一处、退回另一处，再做消融。研脉只能追查已记录的内容。"],"打开模型版本树"),
    Topic("卡片与关联","在哪一层？它关联了什么？",&[
        "在工作画布从左栏拖入卡片。单击写作，双击进入子卡，右键查看卡片关系。顶部的斜杠路径可以直接回到任意上级，省略号中是折叠的层级。",
        "选中多张卡后可以归纳为一张卡。拖动连接点建立画布连线，双击线条记录含义。研究关系需要用「关联已有记录」明确指定。",
        "在「视图 → 关联探索」选择中心卡片。搜索或按类型过滤直接关联，单击看详情，双击切换中心。切换布局不会复制或改动卡片。"],"打开关联探索"),
    Topic("异常与计算图","找出变化发生在哪一步",&[
        "把异常图片或数值放到对应实验，记录模型版本、样本编号和实际表现。错误图像可框选异常位置，多个样本有共同特征时再归纳模式。",
        "在「问题工作台 → 实测计算图」选择已经记录的轨迹。点算子查看数值和代码位置，切换前向与反向检查数据依赖。",
        "没有轨迹时无法读取真实梯度。可以从项目总览菜单新建计算图示例，练习播放和逐步查看。"],"查看异常样本"),
    Topic("命令行与 Codex","安装、验证和关闭 CLI",&[
        "打开「设置 → 命令行与 AI」，开启 rc-cli。研脉会安装配套工具并添加用户 PATH。已有手动版本时先核对是否要交给研脉管理。",
        "重新打开终端，运行 rc-cli --version。Windows 可用 where.exe rc-cli，Mac 可用 command -v rc-cli 检查路径。已打开的 Codex 也需要重启。",
        "从设置复制项目路径，把问题和仓库位置交给 Codex。例如请它对照父版本、Git 差异和运行配置，先预览拟补入实验卡的内容。配套的 evidweave-cli 技能可从发布页单独下载。",
        "关闭开关会卸载由研脉管理的命令并移除相应 PATH 设置，保留项目和实验。"],"打开命令行设置"),
    Topic("备份与恢复","把研究迁移到另一台电脑",&[
        "在「文件 → 备份与恢复」导出空间备份。备份包含项目记录、关系和托管资料。",
        "源码仓库、外链文件、原始运行目录和模型权重需要另外保存。迁移后重新指定本机源码目录。",
        "在目标电脑选择备份进行恢复。打开恢复出的独立空间，核对实验数量、图表和关联文件。"],"打开备份与恢复"),
    Topic("快捷键","常用操作",&[
        "F1    打开使用手册      F5    刷新项目",
        "Ctrl + K    全局搜索卡片与命令      Ctrl + F    聚焦当前页搜索",
        "Ctrl + N    按当前视图新建记录      Ctrl + ,    打开设置",
        "Ctrl + B    显示或收起二级左栏      Alt + ← / →（或鼠标侧键、Ctrl + [ / ]）    后退或前进",
        "Ctrl + Z    撤销      Ctrl + Y / Ctrl + Shift + Z    重做",
        "画布：H 切换平移，V 切换框选；选中卡片按空格预览、Ctrl + E 编辑、Enter 进子层、Delete 移出画布、Esc 返回。",
        "实验列表：↑ / ↓ 切换预览，Enter 打开指标明细，右键可编辑或加入比较。",
        "在 Mac 上用 ⌘ 代替 Ctrl。"],""),
    Topic("常见问题","找不到记录时先检查什么？",&[
        "切换空间后项目不见了？点顶栏最左侧的工作空间下拉框，或用「文件 → 打开空间」选回原空间。",
        "版本没有结果？计划中选择过的版本不一定已有实测。核对运行是否完成，评测是否关联到正确版本和实验。",
        "开了 CLI 仍找不到命令？重新打开终端，回到「命令行与 AI」复制程序路径并核对。检测到需要修复时，可直接点「修复」。",
        "想要更多主区宽度或展开卡片库？按 Ctrl + B，或再次点击最左 48px 图标栏的当前工作区图标即可切换二级左栏，拖动宽度会自动记住。"],""),
    Topic("关于研脉","研脉 · EvidWeave",&["面向 AI 研究的本地科研管理工具。你可以从问题跟进到实验，从模型版本追溯组件、代码和评测，再记录下一次决策的依据。","项目保存在本机。MIT 许可证。"],""),
];

impl App {
    pub(super) fn manual_window(&mut self, ctx: &egui::Context) {
        if !self.manual.visible {
            return;
        }
        let mut open = None;
        let mut close = false;
        let m = &mut self.manual;
        let p = Palette::new(ctx.global_style().visuals.dark_mode);
        let size = (ctx.content_rect().size() - vec2(70., 94.)).min(vec2(882., 602.));
        let modal = theme::modal(ctx, egui::Id::unique("manual"))
            .frame(theme::dialog_frame(ctx).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.horizontal(|ui| {
                    ui.heading("研脉使用手册");
                    ui.weak(format!("  v{}", env!("CARGO_PKG_VERSION")));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("关闭   Esc").clicked();
                    });
                });
                ui.add_space(10.);
                ui.separator();
                ui.add_space(6.);
                ui.horizontal_top(|ui| {
                    let h = ui.available_height();
                    ui.allocate_ui_with_layout(
                        vec2(195., h),
                        Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(195.);
                            ui.add(
                                egui::TextEdit::singleline(&mut m.query)
                                    .hint_text("搜索操作、问题或快捷键")
                                    .desired_width(190.),
                            );
                            let query = m.query.trim().to_lowercase();
                            let mut count = 0;
                            egui::ScrollArea::vertical()
                                .id_salt("help-nav")
                                .show(ui, |ui| {
                                    for (i, t) in TOPICS.iter().enumerate() {
                                        if !matches_query(t, &query) {
                                            continue;
                                        }
                                        if count == 0
                                            && !query.is_empty()
                                            && !matches_query(&TOPICS[m.selected], &query)
                                        {
                                            m.selected = i;
                                        }
                                        count += 1;
                                        if ui
                                            .add_sized(
                                                [188., 32.],
                                                Button::new(text(t.0, 14.))
                                                    .selected(i == m.selected)
                                                    .frame(i == m.selected),
                                            )
                                            .clicked()
                                        {
                                            m.selected = i;
                                        }
                                    }
                                    if count == 0 {
                                        ui.weak("没有匹配的主题");
                                        if ui.link("清空搜索").clicked() {
                                            m.query.clear();
                                        }
                                    }
                                });
                        },
                    );
                    ui.separator();
                    ui.add_space(8.);
                    ui.vertical(|ui| {
                        let i = m.selected;
                        let t = &TOPICS[i];
                        if !matches_query(t, &m.query.trim().to_lowercase()) {
                            ui.weak("可以试试「实验」「版本」或「PATH」。");
                            return;
                        }
                        egui::ScrollArea::vertical()
                            .id_salt(("help-topic", i))
                            .show(ui, |ui| {
                                ui.set_width((ui.available_width() - 12.).max(150.));
                                ui.add_space(8.);
                                ui.label(text(t.0, 13.).color(p.flow));
                                ui.label(text(t.1, 21.).strong());
                                for (n, step) in t.2.iter().enumerate() {
                                    ui.add_space(13.);
                                    ui.horizontal_top(|ui| {
                                        if i != 8 && i != 10 {
                                            ui.label(
                                                text(format!("{:02}", n + 1), 13.).color(p.flow),
                                            );
                                        }
                                        ui.add(
                                            egui::Label::new(text(*step, 15.))
                                                .wrap()
                                                .selectable(true),
                                        );
                                    });
                                }
                                ui.add_space(20.);
                                if !t.3.is_empty() {
                                    let enabled = self.project.is_some() || matches!(i, 0 | 6 | 7);
                                    if ui
                                        .add_enabled(
                                            enabled,
                                            Button::new(t.3).min_size(vec2(128., 32.)),
                                        )
                                        .clicked()
                                    {
                                        open = Some(i);
                                    }
                                    if !enabled {
                                        ui.weak("先打开项目，就可以直接前往。");
                                    }
                                }
                                if i == 10 || i == 6 {
                                    ui.hyperlink_to(
                                        "版本下载与更新记录",
                                        "https://github.com/cuijiayu20/EvidWeave/releases/latest",
                                    );
                                }
                                if i == 10 {
                                    ui.hyperlink_to(
                                        "反馈问题",
                                        "https://github.com/cuijiayu20/EvidWeave/issues",
                                    );
                                }
                            });
                    });
                });
            });
        if close || open.is_some() || modal.should_close() {
            m.visible = false;
        }
        if let Some(i) = open {
            match i {
                0 => self.dispatch(Action::Dialog(DialogKind::NewProject)),
                1 => self.studio_mode(Mode::Study),
                2 => self.studio_mode(Mode::Results),
                3 => self.go_section(Some(View::Versions)),
                4 => self.dispatch(Action::Page(Page::Metro)),
                5 => self.studio_mode(Mode::Samples),
                6 => {
                    self.preferences.open(Page::Settings);
                    self.preferences.select_commands();
                }
                7 => self.dispatch(Action::Page(Page::Backup)),
                _ => {}
            }
            ctx.request_repaint();
        }
    }
}
fn matches_query(t: &Topic, q: &str) -> bool {
    let s = format!("{} {} {}", t.0, t.1, t.2.join(" ")).to_lowercase();
    q.split_whitespace().all(|k| s.contains(k))
}
