use egui::{Button, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Today,
    Board,
    SpaceDomain,
    Inbox,
    Backup,
    Guide,
    Domain,
    Ideal,
    Compare,
    Phenomena,
    Research,
    Experiments,
    Claims,
    Outputs,
    Metro,
    MethodMaps,
    Baselines,
    RunsCompare,
    Submissions,
}

pub const WORKSPACE_PAGES: &[Page] = &[
    Page::Board,
    Page::Today,
    Page::SpaceDomain,
    Page::Inbox,
    Page::Backup,
];
pub const STEPS: &[Page] = &[
    Page::Domain,
    Page::Ideal,
    Page::Compare,
    Page::Phenomena,
    Page::Research,
    Page::Experiments,
    Page::Claims,
    Page::Outputs,
];
pub const TOOLS: &[Page] = &[
    Page::MethodMaps,
    Page::Baselines,
    Page::RunsCompare,
    Page::Metro,
    Page::Submissions,
];

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Self::Board => "项目总览",
            Self::Today => "待办事项",
            Self::SpaceDomain => "共享知识与文献",
            Self::Inbox => "研究想法收集箱",
            Self::Backup => "备份与恢复",
            Self::Guide => "研究导航",
            Self::Domain => "梳理领域知识",
            Self::Ideal => "定义理想能力",
            Self::Compare => "对照现状与目标",
            Self::Phenomena => "记录现象与异常",
            Self::Research => "提出假设与方案",
            Self::Experiments => "做实验与判定",
            Self::Claims => "整理结论与判据",
            Self::Outputs => "导出研究成果",
            Self::Metro => "查看研究线索",
            Self::MethodMaps => "绘制方法流程",
            Self::Baselines => "管理基线版本",
            Self::RunsCompare => "比较实验结果",
            Self::Submissions => "导入材料与审阅",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Board => "选择一个项目继续研究，或为新的研究问题建立项目。",
            Self::Today => "查看当前项目需要补证据、做判定或核对来源的事项。",
            Self::SpaceDomain => "保存多个项目共用的概念、基本假设和文献笔记。",
            Self::Inbox => "先记下想法或待查的问题，选好项目后再整理。",
            Self::Backup => "将当前空间备份到 WebDAV 服务器，或从备份恢复到新的本地文件夹。",
            Self::Guide => {
                "第一次使用可以从第一步开始。已有论文、异常样本或实验结果时，直接点相应步骤。"
            }
            Self::Domain => "用卡片记录已有方法怎样工作、依赖哪些假设，以及信息来自哪里。",
            Self::Ideal => "写下希望方法做到什么，在什么条件下才算达标。",
            Self::Compare => "把已有方法与理想能力放在两侧，在中间写下观察到的差距。",
            Self::Phenomena => "记录读论文或做实验时看到的现象；有具体样本时，把它关联到对应运行。",
            Self::Research => {
                "为现象写下可检验的解释，从得到支持的成因中提炼问题，再提出改进方案。"
            }
            Self::Experiments => {
                "建实验、选假设、关联运行。选中支持或削弱假设的证据后，写下你的判定。"
            }
            Self::Claims => "从已有判定写出结论、适用范围和判据，需要时沿证据回查。",
            Self::Outputs => "记录研究决策，导出周报、论文结果表和证据附录。",
            Self::Metro => "沿能力差距、现象、假设、实验和结论，点回产生证据的位置。",
            Self::MethodMaps => "把论文方法画成步骤、分支和回路，再把步骤对应到具体实现。",
            Self::Baselines => "登记用于对照的模型，查看不同版本改了哪些组件，代码在哪里。",
            Self::RunsCompare => "选择要比较的运行，核对指标、参数、曲线和样本的计算记录。",
            Self::Submissions => "导入文献或代码材料，查看助手提议的改动，确认后合入项目。",
        }
    }
    pub fn is_space_page(self) -> bool {
        WORKSPACE_PAGES.contains(&self)
    }
}

pub fn guide(ui: &mut Ui) -> Option<Page> {
    let mut open = None;
    egui::ScrollArea::vertical()
        .id_salt("project-guide")
        .show(ui, |ui| {
            for (index, &page) in STEPS.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_sized(
                            [170.0, 32.0],
                            Button::new(
                                RichText::new(format!("{}　{}", index + 1, page.name())).strong(),
                            ),
                        )
                        .clicked()
                    {
                        open = Some(page);
                    }
                    ui.label(page.help());
                });
                ui.add_space(3.0);
            }
            ui.add_space(8.0);
            ui.separator();
            ui.heading("配套工具");
            for &page in TOOLS {
                ui.horizontal_wrapped(|ui| {
                    if ui.link(page.name()).clicked() {
                        open = Some(page);
                    }
                    ui.weak(page.help());
                });
            }
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_routes_are_distinct_and_have_chinese_explanations() {
        let all: Vec<_> = WORKSPACE_PAGES
            .iter()
            .chain(STEPS)
            .chain(TOOLS)
            .chain([&Page::Guide])
            .collect();
        for (i, page) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(page));
            assert!(page.name().chars().all(|c| !c.is_ascii_alphabetic()));
            assert!(!page.help().is_empty());
        }
    }
}
