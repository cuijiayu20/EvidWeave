//! M3 · 研究输出页：决策日志（Decision Log）+ Markdown 周报 / Markdown & LaTeX 论文结果表 / 证据附录导出。

use super::{badge, id_pill, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use rc_core::export::{
    export_evidence_appendix_md, export_paper_table_latex, export_paper_table_md,
    export_weekly_report_md, write_all_exports,
};
use rc_core::{new_id, now_ms, Db, Decision, Kind, Link, Role, Store};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PreviewTab {
    #[default]
    Weekly,
    PaperMd,
    PaperTex,
    Appendix,
}

#[derive(Default)]
pub struct OutputsState {
    tab: PreviewTab,
    export_dir: String,
    new_chose: String,
    new_rejected: String,
    new_reason: String,
    new_about_id: String,
    last_exported: Option<String>,
}

impl OutputsState {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        submit: &mut Submit,
        db: &mut Db,
        space_db: &Db,
        space_store: &Store,
        clipboard: &mut crate::clipboard::Clipboard,
    ) -> Result<Option<JumpTarget>, String> {
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        if self.export_dir.is_empty() {
            self.export_dir = store.root().join("exports").to_string_lossy().into_owned();
        }

        if let Some(msg) = &self.last_exported {
            warn_box(ui, msg);
            ui.add_space(6.0);
        }

        ui.columns(2, |cols| -> Result<(), String> {
            // 左栏：研究决策日志 + 可反查导出结论
            let left = &mut cols[0];
            left.label(
                theme::text("研究决策 · 记录采用和舍弃的方案及理由", theme::TITLE)
                    .strong(),
            );
            left.add_space(6.0);

            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(8)
                .show(left, |ui| -> Result<(), String> {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_chose)
                            .hint_text("本次选择的路线/方案/做法")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_rejected)
                            .hint_text("放弃的备选（分号；分隔）")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut self.new_reason)
                            .hint_text("取舍理由与代价评估")
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal(|ui| -> Result<(), String> {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_about_id)
                                .hint_text("关联记录的编号（选填）")
                                .desired_width(180.0),
                        );
                        if ui.small_button("＋ 记录决策").clicked()
                            && !self.new_chose.trim().is_empty()
                        {
                            let rejected: Vec<String> = self
                                .new_rejected
                                .split([';', '；'])
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .collect();
                            let dec = Decision {
                                review: None,
                                id: new_id(Kind::Decision),
                                chose: self.new_chose.trim().to_owned(),
                                rejected,
                                reason: self.new_reason.trim().to_owned(),
                                created_at: now_ms(),
                            };
                            let did = dec.id.clone();
                            let mut changes = vec![Change::put(db, dec)];
                            let about = self.new_about_id.trim();
                            if !about.is_empty() && db.contains(about) {
                                let mut links = db.links.clone();
                                if links.insert(Link::new(&did, Role::About, about)).is_ok() {
                                    changes.push(Change::Links {
                                        before: db.links.clone(),
                                        after: links,
                                    });
                                }
                            }
                            submit(db, Command::new(db, "新增研究决策", changes))?;
                            self.new_chose.clear();
                            self.new_rejected.clear();
                            self.new_reason.clear();
                            self.new_about_id.clear();
                        }
                        Ok(())
                    })
                    .inner
                })
                .inner?;

            left.add_space(8.0);

            let mut decs: Vec<Decision> = db.decisions.values().cloned().collect();
            decs.sort_by(|a, b| b.created_at.cmp(&a.created_at));

            egui::ScrollArea::vertical()
                .id_salt("decisions_scroll")
                .max_height((left.available_height() * 0.55).max(160.0))
                .show(left, |ui| {
                    if decs.is_empty() {
                        ui.weak("暂无决策记录。");
                    }
                    for d in &decs {
                        Frame::new()
                            .fill(palette.panel)
                            .stroke(Stroke::new(1.0, palette.line))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, &d.id, palette.flow, palette.flow_bg);
                                    ui.strong(&d.chose);
                                });
                                if !d.rejected.is_empty() {
                                    ui.small(format!("舍弃：{}", d.rejected.join("；")));
                                }
                                if !d.reason.is_empty() {
                                    ui.label(theme::text(&d.reason, theme::BODY));
                                }
                                let abouts: Vec<_> =
                                    db.links.targets(&d.id, Role::About).cloned().collect();
                                if !abouts.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.weak("涉及：");
                                        for aid in &abouts {
                                            if id_pill(ui, aid).clicked() {
                                                if db.solutions.contains_key(aid) {
                                                    jump = Some(JumpTarget::Solution(aid.clone()));
                                                } else if db.experiments.contains_key(aid) {
                                                    jump =
                                                        Some(JumpTarget::Experiment(aid.clone()));
                                                } else if db.claims.contains_key(aid) {
                                                    jump = Some(JumpTarget::Claim(aid.clone()));
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                        ui.add_space(6.0);
                    }
                });

            // 导出结论快速反查入口
            left.add_space(8.0);
            left.separator();
            left.strong("点选结论，查看相关判定和评测");
            for clm in db.claims.values() {
                left.horizontal_wrapped(|ui| {
                    if id_pill(ui, &format!("结论 {}", clm.seq)).clicked() {
                        jump = Some(JumpTarget::Claim(clm.id.clone()));
                    }
                    ui.small(&clm.statement);
                });
                left.horizontal_wrapped(|ui| {
                    for vid in &clm.verdict_ids {
                        if let Some(v) = db.verdicts.get(vid) {
                            if id_pill(ui, &v.id).clicked() {
                                jump = Some(JumpTarget::Verdict(v.id.clone()));
                            }
                            for ev in &v.evidence {
                                if let Some((run, er)) = db.find_eval(ev) {
                                    if id_pill(ui, &format!("{} ({:.2})", er.eval_id, er.value))
                                        .clicked()
                                    {
                                        jump = Some(JumpTarget::RunEval {
                                            run_id: run.id.clone(),
                                            eval_id: Some(er.eval_id.clone()),
                                        });
                                    }
                                }
                            }
                        }
                    }
                });
            }

            // 右栏：导出工作台（Markdown 周报 / 论文表 MD / 论文表 LaTeX / 证据附录）
            let right = &mut cols[1];
            right.label(
                theme::text("导出工作台（组会周报 · 论文结果表 · 证据附录）", theme::TITLE)
                    .strong(),
            );
            right.add_space(6.0);

            right.horizontal_wrapped(|ui| -> Result<(), String> {
                ui.label("导出目录：");
                ui.add(
                    egui::TextEdit::singleline(&mut self.export_dir).desired_width(260.0),
                );
                if ui.button("导出全套文件").clicked() {
                    let dir = PathBuf::from(self.export_dir.trim());
                    let (project_snapshot, space_snapshot) = read_export_inputs(store, space_store)?;
                    let bundle = write_all_exports(&project_snapshot, Some(&space_snapshot), &dir)
                        .map_err(|e| e.to_string())?;
                    self.last_exported = Some(format!(
                        "已导出 4 份文件至 {}：\n· {}\n· {}\n· {}\n· {}",
                        dir.display(),
                        bundle.weekly_md.file_name().unwrap_or_default().to_string_lossy(),
                        bundle.paper_md.file_name().unwrap_or_default().to_string_lossy(),
                        bundle.paper_tex.file_name().unwrap_or_default().to_string_lossy(),
                        bundle.appendix_md.file_name().unwrap_or_default().to_string_lossy(),
                    ));
                }
                Ok(())
            })
            .inner?;

            right.add_space(6.0);
            right.horizontal_wrapped(|ui| {
                for (t, lbl) in [
                    (PreviewTab::Weekly, "组会周报 (MD)"),
                    (PreviewTab::PaperMd, "论文结果表 (MD)"),
                    (PreviewTab::PaperTex, "论文结果表 (LaTeX)"),
                    (PreviewTab::Appendix, "证据附录 (MD)"),
                ] {
                    if ui.selectable_label(self.tab == t, lbl).clicked() {
                        self.tab = t;
                    }
                }
            });
            right.add_space(6.0);

            let content = match self.tab {
                PreviewTab::Weekly => export_weekly_report_md(db, Some(space_db)),
                PreviewTab::PaperMd => export_paper_table_md(db, Some(space_db)),
                PreviewTab::PaperTex => export_paper_table_latex(db, Some(space_db)),
                PreviewTab::Appendix => export_evidence_appendix_md(db, Some(space_db)),
            };

            if right.small_button("复制当前导出全文").clicked() {
                let project_store = store.clone();
                let space_store = space_store.clone();
                let tab = self.tab;
                clipboard.copy_with(right.ctx(), "导出全文", move || {
                    let (project, space) = read_export_inputs(&project_store, &space_store)?;
                    let issues = rc_core::validate::validate(&project)
                        .into_iter()
                        .chain(rc_core::validate::validate(&space));
                    if let Some(issue) = issues.into_iter().find(|i| i.level == rc_core::Level::Error) {
                        return Err(format!("无法复制导出材料：{issue}"));
                    }
                    Ok(match tab {
                        PreviewTab::Weekly => export_weekly_report_md(&project, Some(&space)),
                        PreviewTab::PaperMd => export_paper_table_md(&project, Some(&space)),
                        PreviewTab::PaperTex => export_paper_table_latex(&project, Some(&space)),
                        PreviewTab::Appendix => export_evidence_appendix_md(&project, Some(&space)),
                    })
                });
            }
            right.add_space(4.0);

            Frame::new()
                .fill(palette.bg)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(10)
                .show(right, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("export_preview_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&content)
                                    .monospace()
                                    .size(theme::SMALL)
                                    .color(palette.ink),
                            );
                        });
                });

            Ok(())
        })?;

        Ok(jump)
    }
}


fn read_export_inputs(project: &Store, space: &Store) -> Result<(Db,Db),String> {
    let load = |store: &Store| {
        let (db,issues) = store.load().map_err(|e| e.to_string())?;
        if let Some(issue) = issues.iter().find(|issue| issue.level == rc_core::Level::Error) {
            return Err(format!("无法导出 {}：{issue}",store.root().display()));
        }
        Ok(db)
    };
    Ok((load(project)?,load(space)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_project_or_space_refuses_export() {
        let dir = rc_core::testutil::tmpdir("bad-export");
        let (space, _) = Store::init_space(dir.join("space"), "space").unwrap();
        let (project, _) = Store::init_project(dir.join("project"), "project").unwrap();
        assert!(read_export_inputs(&project,&space).is_ok());
        for store in [&project,&space] {
            let file=store.entity_path(Kind::Card,"card_broken");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file,"{broken").unwrap();
            assert!(read_export_inputs(&project,&space).unwrap_err().contains("card_broken.json"));
            std::fs::remove_file(file).unwrap();
        }
    }
}
