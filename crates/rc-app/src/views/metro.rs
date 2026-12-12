//! M2c · 七站研究线索地铁图、能力五项诊断看板、能力 × 路线覆盖矩阵。
//! 所有展示全部由 `rc_core::derive` 实时从落盘数据推导，点击站点直达对应证据。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::theme::{self, Palette};
use egui::{vec2, CornerRadius, Frame, RichText, Stroke, Ui};
use rc_core::derive::{
    capability_diagnostics, capability_route_matrix, metro_board, MetroStation,
};
use rc_core::{CardRole, Db, Id, Kind, ModelKind};

#[derive(Default)]
pub struct MetroState {
    pub selected_capability: Option<Id>,
}

impl MetroState {
    pub fn focus_capability(&mut self, cap_id: &str) {
        self.selected_capability = Some(cap_id.to_owned());
    }

    /// 七站研究线索地铁图（能力差距 → 现象 → 成因 → 科学问题 → 方案 → 验证 → 结论）
    pub fn show_metro(&mut self, ui: &mut Ui, db: &Db, space_db: &Db) -> Option<JumpTarget> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);
        let board = metro_board(db, Some(space_db));

        ui.horizontal_wrapped(|ui| {
            ui.label(
                theme::text(
                    "七站研究线索地铁图 · 实心圆=已有判定/实测证据，空心圆=尚无证据，琥珀色提示约束越界或未排除竞争解释",
                    theme::META,
                )
                .color(palette.muted),
            );
        });
        ui.add_space(8.0);

        let columns: [(&str, &[MetroStation]); 7] = [
            ("① 能力差距", &board.capabilities_gaps),
            ("② 现象", &board.phenomena),
            ("③ 成因假设", &board.causes),
            ("④ 科学问题", &board.scientific_questions),
            ("⑤ 方案", &board.solutions),
            ("⑥ 验证实验", &board.verifications),
            ("⑦ 结论", &board.claims),
        ];

        egui::ScrollArea::both()
            .id_salt("metro_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for (col_idx, (heading, stations)) in columns.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.set_width(210.0);
                            Frame::new()
                                .fill(palette.flow_bg)
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_min_width(194.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(*heading)
                                                .strong()
                                                .color(palette.flow),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.small(format!("{}", stations.len()));
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);

                            if stations.is_empty() {
                                ui.weak("（暂无）");
                            }
                            for st in *stations {
                                let has_warn = !st.warnings.is_empty();
                                Frame::new()
                                    .fill(if has_warn {
                                        palette.warn_bg
                                    } else {
                                        palette.panel
                                    })
                                    .stroke(Stroke::new(
                                        if has_warn { 1.3 } else { 1.0 },
                                        if has_warn { palette.warn } else { palette.line },
                                    ))
                                    .corner_radius(theme::CARD_RADIUS)
                                    .inner_margin(8)
                                    .show(ui, |ui| {
                                        ui.set_min_width(190.0);
                                        ui.horizontal(|ui| {
                                            let (dot_rect, _) = ui.allocate_exact_size(
                                                vec2(12.0, 12.0),
                                                egui::Sense::hover(),
                                            );
                                            let dot_color = if has_warn {
                                                palette.warn
                                            } else if st.judged {
                                                palette.flow
                                            } else {
                                                palette.muted
                                            };
                                            if st.judged {
                                                ui.painter().circle_filled(
                                                    dot_rect.center(),
                                                    4.5,
                                                    dot_color,
                                                );
                                            } else {
                                                ui.painter().circle_stroke(
                                                    dot_rect.center(),
                                                    4.5,
                                                    Stroke::new(1.5, dot_color),
                                                );
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::selectable(
                                                        false,
                                                        RichText::new(&st.title).strong(),
                                                    )
                                                    .wrap(),
                                                )
                                                .clicked()
                                            {
                                                jump = Some(station_jump(st));
                                            }
                                        });
                                        if !st.detail.is_empty() {
                                            ui.label(
                                                RichText::new(&st.detail)
                                                    .size(theme::META)
                                                    .color(palette.muted),
                                            );
                                        }
                                        for w in &st.warnings {
                                            ui.label(
                                                RichText::new(format!("⚠ {w}"))
                                                    .size(theme::META)
                                                    .color(palette.warn),
                                            );
                                        }
                                    });
                                ui.add_space(6.0);
                            }
                        });
                        if col_idx + 1 < columns.len() {
                            ui.vertical(|ui| {
                                ui.add_space(10.0);
                                ui.label(RichText::new("→").color(palette.muted).strong());
                            });
                        }
                    }
                });
            });

        jump
    }

    /// 能力五项诊断看板（① 测差距 + 现实约束检查 ② 切分定位 ③ 找失效边界 ④ 追踪失效过程 ⑤ 检查违反假设）
    pub fn show_diagnostics(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        space_db: &Db,
    ) -> Option<JumpTarget> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        let im = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
        let mut caps: Vec<_> = db
            .cards
            .values()
            .filter(|c| {
                c.parent_id.is_some()
                    && Some(c.model_id.as_str()) == im
                    && matches!(c.role, Some(CardRole::Capability) | None)
            })
            .collect();
        caps.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));

        if self
            .selected_capability
            .as_ref()
            .is_none_or(|id| !caps.iter().any(|c| &c.id == id))
        {
            self.selected_capability = caps.first().map(|c| c.id.clone());
        }

        ui.horizontal_wrapped(|ui| {
            ui.strong("选择理想能力：");
            for c in &caps {
                let sel = self.selected_capability.as_deref() == Some(c.id.as_str());
                if ui.selectable_label(sel, &c.title).clicked() {
                    self.selected_capability = Some(c.id.clone());
                }
            }
        });
        ui.add_space(6.0);

        let Some(cap_id) = self.selected_capability.clone() else {
            ui.weak("理想模型中尚未定义能力卡。");
            return None;
        };
        let Some(diag) = capability_diagnostics(db, Some(space_db), &cap_id) else {
            return None;
        };

        // 顶部现实约束核查条
        let violated: Vec<_> = diag
            .constraint_checks
            .iter()
            .filter(|c| c.violated && c.eval.incomparable.is_none())
            .collect();
        if !violated.is_empty() {
            for cc in violated {
                warn_box(
                    ui,
                    &format!(
                        "现实约束退化越界：{} — {} ({}) 实测 {:.2}，要求 {}{:.2} ［评测 {}］",
                        cc.constraint_title,
                        cc.eval.baseline_name,
                        cc.eval.version_id,
                        cc.eval.value,
                        cc.criterion.direction.symbol(),
                        cc.criterion.target,
                        cc.eval.eval_id
                    ),
                );
                ui.add_space(4.0);
            }
        }

        egui::ScrollArea::both()
            .id_salt("cap_diag_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.columns(5, |cols| {
                    // ① 测差距
                    diag_col(&mut cols[0], "① 测差距（含约束）", &palette, |ui| {
                        if let Some(crit) = &diag.criterion {
                            ui.small(format!(
                                "目标：{} {} {:.2}（切片 {} v{}）",
                                crit.metric,
                                crit.direction.symbol(),
                                crit.target,
                                crit.slice_id,
                                crit.slice_version
                            ));
                        } else {
                            ui.weak("尚未设置要达到的指标");
                        }
                        ui.add_space(4.0);
                        for m in &diag.gap_matches {
                            let (detail,color) = match (&m.incomparable, m.delta) {
                                (Some(reason), _) => (format!("不可比较：{reason}"), palette.muted),
                                (None,Some(delta)) => (format!("相对目标 {delta:+.2}"), if m.satisfied { palette.flow } else { palette.warn }),
                                _ => ("缺少可比较记录".into(), palette.muted),
                            };
                            ui.label(RichText::new(format!("{} ({}) · {:.2} · {}",m.baseline_name,m.version_id,m.value,detail)).color(color));
                            if id_pill(ui, &m.eval_id).clicked() {
                                jump = Some(JumpTarget::RunEval {
                                    run_id: m.run_id.clone(),
                                    eval_id: Some(m.eval_id.clone()),
                                });
                            }
                            ui.add_space(3.0);
                        }
                        if !diag.constraint_checks.is_empty() {
                            ui.separator();
                            ui.strong("需要满足的现实约束");
                            for cc in &diag.constraint_checks {
                                let (tag,fg) = if let Some(reason) = &cc.eval.incomparable { (reason.as_str(), palette.muted) }
                                    else if cc.violated { ("越界", palette.warn) } else { ("达标", palette.flow) };
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, tag, fg, palette.panel);
                                    ui.small(format!(
                                        "{} · {}: {:.1}",
                                        cc.constraint_title, cc.eval.baseline_name, cc.eval.value
                                    ));
                                });
                            }
                        }
                    });

                    // ② 切分定位
                    diag_col(&mut cols[1], "② 切分定位", &palette, |ui| {
                        if diag.slice_evals.is_empty() {
                            ui.weak("暂无切片评测记录。");
                        }
                        for (sl, label, val, rid, eid) in &diag.slice_evals {
                            ui.label(format!("{sl} · {label} = {val:.2}"));
                            if id_pill(ui, eid).clicked() {
                                jump = Some(JumpTarget::RunEval {
                                    run_id: rid.clone(),
                                    eval_id: Some(eid.clone()),
                                });
                            }
                            ui.add_space(3.0);
                        }
                    });

                    // ③ 找失效边界
                    diag_col(&mut cols[2], "③ 找失效边界", &palette, |ui| {
                        if diag.phenomenon_ids.is_empty() {
                            ui.weak("暂无关联现象。");
                        }
                        for pid in &diag.phenomenon_ids {
                            if let Some(p) = db.phenomena.get(pid) {
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, p.level.label(), palette.flow, palette.flow_bg);
                                    ui.strong(&p.title);
                                });
                                if !p.boundary.is_empty() {
                                    ui.small(format!("边界：{}", p.boundary));
                                }
                                if id_pill(ui, "查看现象 →").clicked() {
                                    jump = Some(JumpTarget::Phenomenon(p.id.clone()));
                                }
                                ui.add_space(4.0);
                            }
                        }
                    });

                    // ④ 追踪失效过程
                    diag_col(&mut cols[3], "④ 追踪失效过程", &palette, |ui| {
                        if diag.anomaly_ids.is_empty() && diag.trace_ids.is_empty() {
                            ui.weak("还没有异常观测或执行轨迹。");
                        }
                        for aid in &diag.anomaly_ids {
                            if let Some(a) = db.anomalies.get(aid) {
                                ui.label(format!("样本 {}：{}", a.sample_key, a.description));
                                if let Some(lin) = &a.observed_lineage_id {
                                    ui.small(format!("观测位置：{lin}"));
                                }
                                ui.add_space(3.0);
                            }
                        }
                        for tid in &diag.trace_ids {
                            if let Some(tr) = db.traces.get(tid) {
                                badge(
                                    ui,
                                    &format!("执行轨迹 {}（{} 个节点）", tr.sample_key, tr.node_stats.len()),
                                    palette.flow,
                                    palette.flow_bg,
                                );
                                if let Some(run) = db.runs.get(&tr.run_id) {
                                    if let Some(mv) = db.versions.get(&run.version_id) {
                                        if let Some(bid) = &mv.baseline_id {
                                            if id_pill(ui, "查看执行轨迹 →").clicked() {
                                                jump = Some(JumpTarget::BaselineComponent {
                                                    baseline_id: bid.clone(),
                                                    version_id: mv.id.clone(),
                                                    lineage_id: None,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    });

                    // ⑤ 检查违反假设
                    diag_col(&mut cols[4], "⑤ 检查违反假设", &palette, |ui| {
                        if diag.suspected_assumptions.is_empty() {
                            ui.weak("还没有被质疑的领域假设。");
                        }
                        for (cid, title, proven) in &diag.suspected_assumptions {
                            ui.horizontal_wrapped(|ui| {
                                badge(
                                    ui,
                                    if *proven { "相关解释有支持证据" } else { "怀疑违反" },
                                    if *proven { palette.warn } else { palette.muted },
                                    if *proven {
                                        palette.warn_bg
                                    } else {
                                        palette.panel
                                    },
                                );
                                ui.strong(title);
                            });
                            for (_, vid, scope) in diag.assumption_failures.iter().filter(|(id, _, _)| id == cid) {
                                if ui.link(format!("人工判定的失效条件 · {scope}")).clicked() {
                                    jump = Some(JumpTarget::Verdict(vid.clone()));
                                }
                            }
                            if id_pill(ui, cid).clicked() {
                                jump = Some(JumpTarget::DomainCard(cid.clone()));
                            }
                            ui.add_space(4.0);
                        }
                    });
                });
            });

        jump
    }

    /// 能力 × 技术路线覆盖矩阵（§3.2）
    pub fn show_coverage_matrix(
        &mut self,
        ui: &mut Ui,
        db: &Db,
        space_db: &Db,
    ) -> Option<JumpTarget> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);
        let matrix = capability_route_matrix(db, Some(space_db));

        if matrix.capabilities.is_empty() || matrix.routes.is_empty() {
            ui.weak("需要理想模型中的能力卡与领域模型中的路线卡来生成覆盖矩阵。");
            return None;
        }

        ui.label(
            theme::text(
                "行 = 理想能力，列 = 技术路线。格子展示：论文声称、完整实现实测结果（不含消融变体）、现实约束越界警示与差距正文跳转。",
                theme::META,
            )
            .color(palette.muted),
        );
        ui.add_space(8.0);

        egui::ScrollArea::both()
            .id_salt("cov_matrix_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("coverage_matrix_grid")
                    .striped(true)
                    .spacing(vec2(10.0, 10.0))
                    .show(ui, |ui| {
                        ui.strong("理想能力 \\ 技术路线");
                        for (_, rtitle) in &matrix.routes {
                            ui.strong(rtitle);
                        }
                        ui.end_row();

                        for (cap_id, cap_title) in &matrix.capabilities {
                            ui.vertical(|ui| {
                                ui.strong(cap_title);
                                if id_pill(ui, "五项诊断 →").clicked() {
                                    jump = Some(JumpTarget::CapabilityDiagnostics(cap_id.clone()));
                                }
                            });

                            for (route_id, _) in &matrix.routes {
                                let cell = matrix.cells.get(&(cap_id.clone(), route_id.clone()));
                                Frame::new()
                                    .fill(
                                        if cell.is_some_and(|c| !c.constraint_warnings.is_empty()) {
                                            palette.warn_bg
                                        } else {
                                            palette.panel
                                        },
                                    )
                                    .stroke(Stroke::new(1.0, palette.line))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(8)
                                    .show(ui, |ui| {
                                        ui.set_min_width(200.0);
                                        if let Some(c) = cell {
                                            ui.horizontal_wrapped(|ui| {
                                                if c.claimed {
                                                    badge(
                                                        ui,
                                                        "论文声称覆盖",
                                                        palette.flow,
                                                        palette.flow_bg,
                                                    );
                                                } else {
                                                    badge(
                                                        ui,
                                                        "未声称",
                                                        palette.muted,
                                                        palette.panel,
                                                    );
                                                }
                                            });
                                            for m in &c.measured_summary {
                                                ui.small(m);
                                            }
                                            for w in &c.constraint_warnings {
                                                ui.label(
                                                    RichText::new(format!("⚠ {w}"))
                                                        .size(theme::META)
                                                        .color(palette.warn),
                                                );
                                            }
                                            for gid in &c.gap_ids {
                                                if id_pill(ui, &format!("差距正文 {gid}")).clicked() {
                                                    jump = Some(JumpTarget::Gap(gid.clone()));
                                                }
                                            }
                                        }
                                    });
                            }
                            ui.end_row();
                        }
                    });
            });

        jump
    }
}

fn diag_col(ui: &mut Ui, title: &str, palette: &Palette, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(palette.panel)
        .stroke(Stroke::new(1.0, palette.line))
        .corner_radius(theme::CARD_RADIUS)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 20.0).max(110.0));
            ui.set_min_height(320.0);
            ui.label(RichText::new(title).strong().color(palette.flow));
            ui.separator();
            body(ui);
        });
}

fn station_jump(st: &MetroStation) -> JumpTarget {
    match st.kind {
        Kind::Card => JumpTarget::CapabilityDiagnostics(st.entity_id.clone()),
        Kind::Phenomenon => JumpTarget::Phenomenon(st.entity_id.clone()),
        Kind::Hypothesis => JumpTarget::Hypothesis(st.entity_id.clone()),
        Kind::Question => JumpTarget::Question(st.entity_id.clone()),
        Kind::Solution => JumpTarget::Solution(st.entity_id.clone()),
        Kind::Experiment => JumpTarget::Experiment(st.entity_id.clone()),
        Kind::Claim => JumpTarget::Claim(st.entity_id.clone()),
        _ => JumpTarget::Gap(st.entity_id.clone()),
    }
}
