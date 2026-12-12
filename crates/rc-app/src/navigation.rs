use egui::Ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Today,
    Board,
    SpaceDomain,
    Inbox,
    Settings,
    Backup,
    Overview,
    VersionDetails,
    Statistics,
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
    Page::Settings,
    Page::Backup,
];
pub struct PageGroup {
    pub name: &'static str,
    pub pages: &'static [Page],
}

pub const PROJECT_GROUPS: &[PageGroup] = &[
    PageGroup {
        name: "研究推理",
        pages: &[Page::Compare, Page::Domain, Page::Ideal, Page::Metro],
    },
    PageGroup {
        name: "结构侧",
        pages: &[Page::MethodMaps, Page::Baselines, Page::RunsCompare],
    },
    PageGroup {
        name: "研究链与产出",
        pages: &[
            Page::Phenomena,
            Page::Research,
            Page::Experiments,
            Page::Claims,
            Page::Outputs,
        ],
    },
    PageGroup {
        name: "协作与材料",
        pages: &[Page::Submissions],
    },
];

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Self::Board => "空间总览",
            Self::Overview => "项目总览",
            Self::VersionDetails => "版本详情",
            Self::Statistics => "跨实验统计",
            Self::Today => "待办事项",
            Self::SpaceDomain => "共享知识与文献",
            Self::Inbox => "研究想法收集箱",
            Self::Settings => "设置",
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
            Self::Metro => "推理画布",
            Self::MethodMaps => "方法流程",
            Self::Baselines => "实现架构",
            Self::RunsCompare => "实验结果",
            Self::Submissions => "导入材料与审阅",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Board => "选择一个项目继续研究，或为新的研究问题建立项目。",
            Self::Today => "查看当前项目需要补证据、做判定或核对来源的事项。",
            Self::SpaceDomain => "保存多个项目共用的概念、基本假设和文献笔记。",
            Self::Inbox => "先记下想法或待查的问题，选好项目后再整理。",
            Self::Settings => "外观应用于本机。源码位置按项目分别保存，备份与恢复针对当前空间。",
            Self::Backup => "本地导出与恢复、CSV 评测表和 WebDAV 备份。",
            Self::Statistics => "汇总全项目的实验比较。每项单独排名，点击数值查看明细。",
            Self::Overview => "点实验展开记录，点版本查看方法流程或实现架构。",
            Self::VersionDetails => "查看这一版从哪里来、改了什么、做过哪些实验。",
            Self::Guide => {
                "按手头的研究内容选择页面。可以从一条异常、一个假设、一篇论文或一组实验结果开始。"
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
            Self::Metro => "从左侧卡片库点选或拖入。单击看属性，双击打开详情。",
            Self::MethodMaps => "把论文方法画成步骤、分支和回路，再把步骤对应到具体实现。",
            Self::Baselines => "登记用于对照的模型，查看不同版本改了哪些组件，代码在哪里。",
            Self::RunsCompare => "选择实验，核对参与版本和指标差值。点比较标题可查看原始评测。",
            Self::Submissions => "导入文献或代码材料，查看助手提议的改动，确认后合入项目。",
        }
    }
    pub fn is_space_page(self) -> bool {
        WORKSPACE_PAGES.contains(&self)
    }
}

fn related_pages(page: Page) -> &'static [Page] {
    use Page::*;
    match page {
        Compare => &[Phenomena, Ideal],
        Domain => &[Compare, MethodMaps],
        Ideal => &[Compare, Claims],
        Metro => &[Phenomena, Claims],
        MethodMaps => &[Baselines, Domain],
        Baselines => &[MethodMaps, RunsCompare],
        RunsCompare => &[Statistics, Experiments, Phenomena],
        Phenomena => &[Compare, Research, RunsCompare],
        Research => &[Phenomena, Experiments],
        Experiments => &[Research, RunsCompare, Claims],
        Claims => &[Experiments, Outputs],
        Outputs => &[Claims, Submissions],
        Submissions => &[MethodMaps, Outputs],
        Today | Board | SpaceDomain | Inbox | Settings | Backup | Guide | Overview | VersionDetails | Statistics => &[],
    }
}

pub fn related_work(ui: &mut Ui, page: Page) -> Option<Page> {
    let pages = related_pages(page);
    if pages.is_empty() {
        return None;
    }
    let mut open = None;
    ui.horizontal_wrapped(|ui| {
        ui.weak("相关工作");
        for &destination in pages {
            if crate::theme::chip_button(ui, destination.name())
                .on_hover_text(destination.help())
                .clicked()
            {
                open = Some(destination);
            }
        }
    });
    open
}

fn group_links(ui: &mut Ui, group: &PageGroup) -> Option<Page> {
    let mut open = None;
    let p = crate::theme::Palette::from_ui(ui);
    crate::theme::card_frame(&p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(crate::theme::text(group.name, crate::theme::TITLE).strong());
        ui.add_space(6.0);
        for &page in group.pages {
            egui::Frame::new()
                .fill(p.bg)
                .stroke(egui::Stroke::new(1.0, p.line))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if crate::theme::chip_button(ui, page.name()).clicked() {
                        open = Some(page);
                    }
                    ui.small(page.help());
                });
            ui.add_space(5.0);
        }
    });
    open
}

pub fn guide(ui: &mut Ui) -> Option<Page> {
    let mut open = None;
    egui::ScrollArea::vertical()
        .id_salt("project-guide")
        .show(ui, |ui| {
            if ui.available_width() >= 740.0 {
                for row in PROJECT_GROUPS.chunks(2) {
                    ui.columns(2, |columns| {
                        for (column, group) in columns.iter_mut().zip(row) {
                            if let Some(page) = group_links(column, group) {
                                open = Some(page);
                            }
                        }
                    });
                    ui.add_space(12.0);
                }
            } else {
                for group in PROJECT_GROUPS {
                    if let Some(page) = group_links(ui, group) {
                        open = Some(page);
                    }
                    ui.add_space(12.0);
                }
            }
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    #[test]
    fn each_research_page_has_one_content_group() {
        use Page::*;
        let expected: &[(&str, &[Page])] = &[
            ("研究推理", &[Compare, Domain, Ideal, Metro]),
            ("结构侧", &[MethodMaps, Baselines, RunsCompare]),
            (
                "研究链与产出",
                &[Phenomena, Research, Experiments, Claims, Outputs],
            ),
            ("协作与材料", &[Submissions]),
        ];
        assert!(PROJECT_GROUPS
            .iter()
            .map(|g| (g.name, g.pages))
            .eq(expected.iter().copied()));
        let all: Vec<_> = WORKSPACE_PAGES
            .iter()
            .chain([&Overview, &Statistics, &Guide])
            .chain(PROJECT_GROUPS.iter().flat_map(|g| g.pages))
            .collect();
        for (i, page) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(page));
            assert!(page.name().chars().all(|c| !c.is_ascii_alphabetic()));
            assert!(!page.help().is_empty());
            for related in related_pages(**page) {
                assert!(all.contains(&related));
                assert_ne!(**page, *related);
            }
        }
    }

    #[test]
    fn guide_and_related_links_reopen_research_in_either_direction() {
        use Page::*;
        let ctx = Context::default();
        let mut time = 0.;
        let mut frame = |page: &mut Page, events: Vec<Event>| {
            time += 0.15;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1249., 850.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::left("sidebar")
                        .exact_size(200.)
                        .show(ui, |_| {});
                    ui.add_space(95.);
                    if let Some(destination) = if *page == Guide {
                        guide(ui)
                    } else {
                        related_work(ui, *page)
                    } {
                        *page = destination;
                    }
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        // Wrapped horizontal labels share a row origin; click only the visible text.
                        let text_bounds = t.galley.rows.first()?.rect_without_leading_space();
                        Some((
                            t.galley.text().to_owned(),
                            t.pos + text_bounds.center().to_vec2(),
                        ))
                    }
                    _ => None,
                })
                .collect::<std::collections::BTreeMap<String, Pos2>>()
        };
        let mut click = |page: &mut Page, destination: Page| {
            let previous = *page;
            frame(page, vec![]);
            let labels = frame(page, vec![]);
            let pos = labels[destination.name()];
            frame(page, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    page,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            assert_eq!(
                *page, destination,
                "页面 {previous:?}，目标坐标 {pos:?}，页面入口 {labels:?}"
            );
        };
        for &destination in PROJECT_GROUPS.iter().flat_map(|g| g.pages) {
            let mut page = Guide;
            click(&mut page, destination);
        }
        let mut page = Guide;
        for destination in [
            Experiments,
            Research,
            Experiments,
            RunsCompare,
            Phenomena,
            Compare,
            Phenomena,
        ] {
            click(&mut page, destination);
        }
    }
}
