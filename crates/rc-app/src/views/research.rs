//! M2b · 研究推理链四页：现象与异常 / 问题·假设·方案 / 实验·运行·判定 / 结论·判据·五问。
//! 遵循 S7 语境隐含建边原则：用户在具体上下文按钮上操作，通过上下文建立关系。

mod relations;

use super::comparisons::{change_text, eval_text};
use super::experiment_scope::{experiment_name, owners, version_name};
use super::{badge, id_pill, warn_box, JumpTarget};
use crate::history::{Change, Command, Submit};
use crate::theme::{self, Palette};
use egui::{CornerRadius, Frame, RichText, Stroke, Ui};
use rc_core::derive::{
    claim_evidence_runs, evidence_to_run, experiment_status,
    hypothesis_baseline_coverage, hypothesis_status, scientific_question_has_support,
    solution_implementations, unexcluded_competing_hypotheses, BaselineCoverageStatus,
};
use rc_core::{
    new_id, now_ms, Anomaly, Author, Claim, ContributionDoc, Criterion, Db, EvalRecord, Experiment,
    ExperimentKind, ExperimentPurpose, Hypothesis, HypothesisKind, HypothesisOrigin, Id, ImplRole,
    Kind, Link, NoveltyKind, Phenomenon, PhenomenonLevel, Provenance, Question, QuestionKind, Role,
    RunRole, Solution, Store, Verdict, VerdictKind, FIVE_QUESTIONS,
};

/// Navigation restores selections and filters. Editing buffers stay live.
pub(crate) struct ResearchLocation {
    phen_tab: usize,
    idea_tab: usize,
    exp_tab: usize,
    tree_experiment: Option<Id>,
    tree_run: Option<Id>,
    claim_tab: usize,
    selected_phenomenon: Option<Id>,
    selected_hypothesis: Option<Id>,
    selected_question: Option<Id>,
    selected_solution: Option<Id>,
    selected_experiment: Option<Id>,
    selected_run: Option<Id>,
    selected_eval: Option<Id>,
    selected_verdict: Option<Id>,
    selected_claim: Option<Id>,
    evidence_filter: Id,
    evidence_hyp: Id,
    evidence_selected: Id,
    evidence_matrix_filter: Id,
    comparisons_selected: Option<Id>,
    comparisons_filter: Option<Id>,
    comparisons_query: String,
    evolution_selected: Id,
    evolution_filter: Id,
    context_selected: Id,
    context_dataset: Option<(Id,String)>,
    context_query: String,
}
impl ResearchState {
    pub(crate) fn location(&self)->ResearchLocation {
        ResearchLocation {
            phen_tab: self.phen_tab,
            idea_tab: self.idea_tab,
            exp_tab: self.exp_tab,
            tree_experiment: self.tree_experiment.clone(),
            tree_run: self.tree_run.clone(),
            claim_tab: self.claim_tab,
            selected_phenomenon: self.selected_phenomenon.clone(),
            selected_hypothesis: self.selected_hypothesis.clone(),
            selected_question: self.selected_question.clone(),
            selected_solution: self.selected_solution.clone(),
            selected_experiment: self.selected_experiment.clone(),
            selected_run: self.selected_run.clone(),
            selected_eval: self.selected_eval.clone(),
            selected_verdict: self.selected_verdict.clone(),
            selected_claim: self.selected_claim.clone(),
            evidence_filter: self.evidence.filter.clone(),
            evidence_hyp: self.evidence.hyp.clone(),
            evidence_selected: self.evidence.selected.clone(),
            evidence_matrix_filter: self.evidence.matrix_filter.clone(),
            comparisons_selected: self.comparisons.selected.clone(),
            comparisons_filter: self.comparisons.filter.clone(),
            comparisons_query: self.comparisons.query.clone(),
            evolution_selected: self.evolution.selected.clone(),
            evolution_filter: self.evolution.filter.clone(),
            context_selected: self.context.selected.clone(),
            context_dataset: self.context.dataset.clone(),
            context_query: self.context.query.clone(),
        }
    }
    pub(crate) fn restore(&mut self, pos: ResearchLocation) {
        self.phen_tab = pos.phen_tab;
        self.idea_tab = pos.idea_tab;
        self.exp_tab = pos.exp_tab;
        self.tree_experiment = pos.tree_experiment;
        self.tree_run = pos.tree_run;
        self.claim_tab = pos.claim_tab;
        self.selected_phenomenon = pos.selected_phenomenon;
        self.selected_hypothesis = pos.selected_hypothesis;
        self.selected_question = pos.selected_question;
        self.selected_solution = pos.selected_solution;
        self.selected_experiment = pos.selected_experiment;
        self.selected_run = pos.selected_run;
        self.selected_eval = pos.selected_eval;
        self.selected_verdict = pos.selected_verdict;
        self.selected_claim = pos.selected_claim;
        self.evidence.filter = pos.evidence_filter;
        self.evidence.hyp = pos.evidence_hyp;
        self.evidence.selected = pos.evidence_selected;
        self.evidence.matrix_filter = pos.evidence_matrix_filter;
        if pos.exp_tab == 1 && pos.comparisons_selected.is_none() {
            self.comparisons.open_draft_for(pos.comparisons_filter.clone());
        }
        self.comparisons.filter = pos.comparisons_filter;
        self.comparisons.selected = pos.comparisons_selected;
        self.comparisons.query = pos.comparisons_query;
        self.evolution.selected = pos.evolution_selected;
        self.evolution.filter = pos.evolution_filter;
        self.context.selected = pos.context_selected;
        self.context.dataset = pos.context_dataset;
        self.context.query = pos.context_query;
    }
}

#[derive(Default)]
struct VerdictDraft {
    failure_scopes: std::collections::BTreeMap<(Id, Id), String>,
    hypothesis: usize,
    kind: usize,
    note: String,
    conditions: String,
    evidence: Vec<Id>,
}

#[derive(Default)]
pub struct ResearchState {
    pub phen_tab: usize,
    error_images: super::image_anomaly::ImageAnomalyState,
    pub idea_tab: usize,
    pub exp_tab: usize,
    tree_experiment: Option<Id>,
    tree_run: Option<Id>,
    pub claim_tab: usize,
    pub evidence: super::observations::EvidenceState,
    pub comparisons: super::comparisons::ComparisonState,
    pub evolution: super::evolution::EvolutionState,
    pub context: super::run_context::ContextState,
    verdict_conditions: String,
    failure_scopes: std::collections::BTreeMap<(Id, Id), String>,
    new_phen_source: String,
    pub selected_phenomenon: Option<Id>,
    pub selected_hypothesis: Option<Id>,
    pub selected_question: Option<Id>,
    pub selected_solution: Option<Id>,
    pub selected_experiment: Option<Id>,
    pub selected_run: Option<Id>,
    pub selected_eval: Option<Id>,
    reveal_run: bool,
    pub selected_verdict: Option<Id>,
    pub selected_claim: Option<Id>,
    // 现象表单
    new_phen_title: String,
    new_phen_level: usize,
    new_phen_boundary: String,
    new_phen_refine_id: String,
    // 异常表单
    new_anom_sample: String,
    new_anom_desc: String,
    new_anom_run_idx: usize,
    // 语境化建假设/问题/方案
    new_hyp_stmt: String,
    new_hyp_challenge: String,
    new_q_title: String,
    new_sol_title: String,
    new_sol_mech: String,
    // 方案绑定版本
    bind_ver_idx: usize,
    bind_role_ablation: bool,
    // 实验/评测/判定表单
    new_exp_title: String,
    new_exp_open: bool,
    new_exp_plans: std::collections::BTreeSet<Id>,
    new_exp_purpose: usize,
    new_exp_hyp_idx: usize,
    eval_metric: String,
    eval_value: String,
    eval_slice: Id,
    eval_protocol: String,
    eval_script_version: String,
    eval_sample_count: String,
    run_root_input: String,
    relations: relations::Relations,
    draft_experiment: Option<Id>,
    pending_verdicts: std::collections::BTreeMap<Id, VerdictDraft>,
    verdict_hyp_idx: usize,
    verdict_kind: usize,
    verdict_note: String,
    verdict_selected_ev: Vec<Id>,
    // 结论与判据表单
    new_crit_title: String,
    new_crit_phen: String,
    new_crit_math: String,
    new_crit_abs: String,
    edit_crit_id: Option<Id>,
    edit_crit_math: String,
    contrib_draft: Option<ContributionDoc>,
    notice: Option<String>,
}

/// Group replications only within a role. Two runs of the same version can play different roles.
fn version_rows(db: &Db, eid: &str) -> Vec<(Id, &'static str, usize)> {
    let mut measured = std::collections::BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    for (rid, role) in db.links.runs_of(eid) {
        if let Some(run) = db.runs.get(rid) {
            *measured.entry((role, run.version_id.clone())).or_insert(0) += 1;
            seen.insert(run.version_id.clone());
        }
    }
    let mut rows = measured.into_iter().map(|((role, id), count)| {
        let label = super::experiment_scope::role_name(role);
        (id, label, count)
    }).collect::<Vec<_>>();
    for id in db.links.targets(eid, Role::Plans) {
        if !seen.contains(id) {
            rows.push((id.clone(), "仅计划", 0));
        }
    }
    rows
}

pub(super) fn version_summary(db: &Db, eid: &str) -> String {
    let rows = version_rows(db, eid);
    if rows.is_empty() {
        return "尚未关联版本".into();
    }
    rows.iter()
        .map(|(id, role, _)| format!("{role} · {}", version_name(db, id)))
        .collect::<Vec<_>>()
        .join("   /   ")
}

fn version_rows_ui(ui: &mut Ui, db: &Db, eid: &str, jump: &mut Option<JumpTarget>) {
    let p = Palette::from_ui(ui);
    let rows = version_rows(db, eid);
    if rows.is_empty() {
        ui.weak("尚未关联版本。可在下方关联运行或计划版本。");
    }
    for (id, role, count) in rows {
        ui.horizontal_wrapped(|ui| {
            if count == 0 {
                badge(ui, role, p.warn, p.warn_bg);
            } else {
                badge(ui, role, p.ink, p.bg);
            }
            let name = version_name(db, &id);
            let hint = if super::tree_names::is_model_root(db, &id) { "查看模型和版本树" } else { "查看版本详情与改动" };
            if ui.link(name).on_hover_text(hint).clicked() {
                *jump = Some(JumpTarget::VersionDetails(id));
            }
            if count > 1 {
                ui.small(format!("共 {count} 次运行"));
            }
        });
    }
}

fn eval_label(db: &Db, ev: &EvalRecord) -> String {
    let slice = db.slices.get(&ev.slice_id).map_or(ev.slice_id.as_str(), |s| s.name.as_str());
    format!("{slice} · {}", eval_text(ev))
}

fn evidence_label(db: &Db, id: &str) -> String {
    if let Some(o) = db.observations.get(id) {
        return format!("观察 · {}", o.text);
    }
    if let Some(cmp) = db.comparisons.get(id) {
        return cmp.title.clone();
    }
    if let Some((run, ev)) = db.find_eval(id) {
        return format!("{} · {}", super::experiment_scope::run_label(db, run), eval_label(db, ev));
    }
    db.runs.get(id).map_or_else(|| id.to_owned(), |r| super::experiment_scope::run_label(db, r))
}

impl ResearchState {
    pub fn focus_error_image(&mut self, id: &str) {
        self.phen_tab = 3;
        self.selected_phenomenon = None;
        self.error_images.focus(id);
    }

    pub fn focus_phenomenon(&mut self, id: &str) {
        self.phen_tab=0;
        self.selected_phenomenon = Some(id.to_owned());
    }
    pub fn focus_hypothesis(&mut self, id: &str) {
        self.idea_tab=0;
        self.selected_hypothesis = Some(id.to_owned());
    }
    pub fn focus_question(&mut self, id: &str) {
        self.idea_tab=0;
        self.selected_question = Some(id.to_owned());
    }
    pub fn focus_solution(&mut self, id: &str) {
        self.idea_tab=0;
        self.selected_solution = Some(id.to_owned());
    }
    /// Tree navigation constrains the displayed records, never the saved project.
    pub(crate) fn restrict_to(&mut self, experiment: Option<&str>, run: Option<&str>) {
        if self.tree_experiment.as_deref() == experiment && self.tree_run.as_deref() == run {
            return;
        }
        self.tree_experiment = experiment.map(str::to_owned);
        self.tree_run = run.map(str::to_owned);
        if let Some(id) = experiment {
            if self.selected_experiment.as_deref() != Some(id) {
                let tab = self.exp_tab;
                self.focus_experiment(id);
                self.exp_tab = tab;
            }
        } else if run.is_some() {
            self.selected_experiment = None;
        }
        if let Some(id) = run {
            self.context.focus(id);
        } else if experiment.is_some() {
            self.context.dataset = None;
            self.context.query.clear();
        }
    }

    pub fn open_relations(&mut self, eid: &str) {
        self.focus_experiment(eid);
        self.relations.open_for(eid);
    }
    pub fn open_new_experiment(&mut self) {
        self.exp_tab = 0;
        self.new_exp_open = true;
    }
    pub fn focus_experiment(&mut self, id: &str) {
        self.exp_tab = 0;
        self.new_exp_open = false;
        if self.selected_experiment.as_deref() != Some(id) {
            self.selected_run = None;
            self.selected_eval = None;
            self.selected_verdict = None;
            self.reveal_run = false;
            self.relations = relations::Relations::default();
        }
        self.selected_experiment = Some(id.to_owned());
    }
    pub fn focus_run_eval(&mut self, db: &Db, run_id: &str, eval_id: Option<&str>) -> bool {
        self.exp_tab=0;
        let mut experiments = db.links.sources(run_id, Role::Uses).filter(|id| db.experiments.contains_key(*id));
        self.new_exp_open = false;
        if self.selected_experiment.as_ref().is_none_or(|id| db.links.find(id, Role::Uses, run_id).is_none()) {
            if let Some(id) = experiments.next() {
                self.focus_experiment(id);
            } else {
                self.selected_experiment = None;
            }
        }
        self.selected_run = Some(run_id.to_owned());
        self.selected_eval = eval_id.map(str::to_owned);
        self.reveal_run = self.selected_experiment.is_some();
        self.selected_experiment.is_some()
    }
    pub fn focus_verdict(&mut self, id: &str) {
        self.exp_tab=0;
        self.selected_verdict = Some(id.to_owned());
    }
    pub fn focus_claim(&mut self, id: &str) {
        self.claim_tab=0;
        self.selected_claim = Some(id.to_owned());
    }
    pub fn after_replay(&mut self) {
        self.contrib_draft = None;
    }

    // ==================== 1. 现象与异常 ====================

    pub fn show_phenomena(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        submit: &mut Submit,
        db: &mut Db,
        space_db: &Db,
    ) -> Result<Option<JumpTarget>, String> {
        tabs(ui,&mut self.phen_tab,&["现象与样本","观察与出处","按版本看复测","错误图像"]);
        match self.phen_tab {
            1 => return self.evidence.observations(ui,submit,db),
            2 => return self.evidence.matrix(ui,db),
            3 => return self.error_images.show(ui, store, db, submit, self.selected_phenomenon.as_deref()),
            _ => {}
        }
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        if let Some(msg) = &self.notice {
            warn_box(ui, msg);
            ui.add_space(6.0);
        }

        ui.columns(2, |cols| -> Result<(), String> {
            let left = &mut cols[0];
            left.label(
                theme::text("现象分层（论文现象粗线索 → 自己的现象细化）", theme::TITLE).strong(),
            );
            left.add_space(6.0);

            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(8)
                .show(left, |ui| -> Result<(), String> {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_phen_title)
                                .hint_text("新现象标题")
                                .desired_width(180.0),
                        );
                        egui::ComboBox::from_id_salt("phen_lvl")
                            .selected_text(if self.new_phen_level == 0 {
                                "论文现象（粗）"
                            } else {
                                "自己现象（细）"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.new_phen_level, 0, "论文现象（粗）");
                                ui.selectable_value(&mut self.new_phen_level, 1, "自己现象（细）");
                            });
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_phen_boundary)
                            .hint_text("失效边界条件（如：实体与证据跨段落边界 > 1 段）")
                            .desired_width(f32::INFINITY),
                    );
                    if self.new_phen_level == 1 {
                        let paper_phens: Vec<Phenomenon> = db
                            .phenomena
                            .values()
                            .filter(|p| p.level == PhenomenonLevel::Paper)
                            .cloned()
                            .collect();
                        if !paper_phens.is_empty() {
                            egui::ComboBox::from_id_salt("phen_refine")
                                .selected_text(if self.new_phen_refine_id.is_empty() {
                                    "细化自论文现象（可选）"
                                } else {
                                    db.phenomena
                                        .get(&self.new_phen_refine_id)
                                        .map(|p| p.title.as_str())
                                        .unwrap_or(&self.new_phen_refine_id)
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.new_phen_refine_id,
                                        String::new(),
                                        "无",
                                    );
                                    for pp in &paper_phens {
                                        ui.selectable_value(
                                            &mut self.new_phen_refine_id,
                                            pp.id.clone(),
                                            &pp.title,
                                        );
                                    }
                                });
                        }
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.new_phen_source)
                        .hint_text("原文摘录、论文页码或观察出处（可稍后补充）").desired_width(f32::INFINITY));
                    if ui.small_button("＋ 记录现象").clicked()
                        && !self.new_phen_title.trim().is_empty()
                    {
                        let level = if self.new_phen_level == 0 {
                            PhenomenonLevel::Paper
                        } else {
                            PhenomenonLevel::Own
                        };
                        let title = self.new_phen_title.trim().to_owned();
                        let phen = Phenomenon {
                            id: new_id(Kind::Phenomenon),
                            title: title.clone(),
                            statement: title,
                            level,
                            novelty: if level == PhenomenonLevel::Paper {
                                NoveltyKind::Known
                            } else {
                                NoveltyKind::Unknown
                            },
                            novelty_basis: String::new(),
                            conditions: String::new(),
                            boundary: self.new_phen_boundary.trim().to_owned(),
                            source_quote: (!self.new_phen_source.trim().is_empty()).then(||self.new_phen_source.trim().to_owned()),
                            source_block_id: None,
                            source_ref: None,
                            created_at: now_ms(),
                        };
                        let pid = phen.id.clone();
                        let mut changes = vec![Change::put(db, phen)];
                        if !self.new_phen_refine_id.is_empty() {
                            let mut links = db.links.clone();
                            links
                                .insert(Link::new(
                                    &pid,
                                    Role::RefinesPhenomenon,
                                    &self.new_phen_refine_id,
                                ))
                                .map_err(|e| e.to_string())?;
                            changes.push(Change::Links {
                                before: db.links.clone(),
                                after: links,
                            });
                        }
                        submit(db, Command::new(db, "新增现象", changes))?;
                        self.selected_phenomenon = Some(pid);
                        self.new_phen_title.clear();
                        self.new_phen_source.clear();
                        self.new_phen_boundary.clear();
                        self.new_phen_refine_id.clear();
                    }
                    Ok(())
                })
                .inner?;

            left.add_space(8.0);

            let mut phens: Vec<Phenomenon> = db.phenomena.values().cloned().collect();
            phens.sort_by(|a, b| a.created_at.cmp(&b.created_at));
            if self
                .selected_phenomenon
                .as_ref()
                .is_none_or(|id| !db.phenomena.contains_key(id))
            {
                self.selected_phenomenon = phens.first().map(|p| p.id.clone());
            }

            egui::ScrollArea::vertical()
                .id_salt("phen_list")
                .auto_shrink([false, false])
                .show(left, |ui| {
                    for p in &phens {
                        let sel = self.selected_phenomenon.as_deref() == Some(p.id.as_str());
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, p.level.label(), palette.flow, palette.flow_bg);
                                    badge(ui, p.novelty.label(), palette.muted, palette.panel);
                                    if ui
                                        .selectable_label(sel, RichText::new(&p.title).strong())
                                        .clicked()
                                    {
                                        self.selected_phenomenon = Some(p.id.clone());
                                    }
                                });
                                if let Some(q)=&p.source_quote { ui.label(format!("原始出处 · {q}")); }
                                if let Some(r)=&p.source_ref { ui.small(format!("{} {}",r.path,r.locator.as_deref().unwrap_or(""))); }
                                super::observations::motivations(ui,db,&p.id,&mut jump);
                                for e in db.links.sources(&p.id, Role::Retests).filter_map(|id|db.experiments.get(id)){
                                    if ui.link(format!("计划复测 · {}",e.title)).clicked(){jump=Some(JumpTarget::Experiment(e.id.clone()));}
                                }
                                if ui.link("查看观察、反例和复测出处").clicked() {
                                    self.evidence.filter=p.id.clone();
                                    self.phen_tab=1;
                                }
                                if !p.boundary.is_empty() {
                                    ui.small(format!("边界：{}", p.boundary));
                                }
                                let refined: Vec<_> = db
                                    .links
                                    .targets(&p.id, Role::RefinesPhenomenon)
                                    .cloned()
                                    .collect();
                                if !refined.is_empty() {
                                    ui.weak(format!("细化自：{}", refined.join("、")));
                                }
                                let hyps: Vec<_> =
                                    db.links.sources(&p.id, Role::Explains).cloned().collect();
                                ui.horizontal_wrapped(|ui| {
                                    ui.weak(format!("解释成因 {} 个", hyps.len()));
                                    for hid in &hyps {
                                        if let Some(h) = db.hypotheses.get(hid) {
                                            if id_pill(ui, &format!("假设 {}", h.seq)).clicked() {
                                                jump = Some(JumpTarget::Hypothesis(h.id.clone()));
                                            }
                                        }
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                });

            // 右：选中现象的异常样本 + 语境化「提出成因假设」
            let right = &mut cols[1];
            let Some(pid) = self.selected_phenomenon.clone() else {
                right.weak("请选择左侧一条现象。");
                return Ok(());
            };
            let Some(phen) = db.phenomena.get(&pid).cloned() else {
                return Ok(());
            };

            right.label(theme::text(format!("现象详情：{}", phen.title), theme::TITLE).strong());
            if !phen.statement.is_empty() {
                right.label(&phen.statement);
            }
            if !phen.conditions.is_empty() {
                right.small(format!("触发条件：{}", phen.conditions));
            }
            right.add_space(6.0);

            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.line))
                .corner_radius(theme::CARD_RADIUS)
                .inner_margin(8)
                .show(right, |ui| -> Result<(), String> {
                    ui.strong("针对此现象提出成因假设（自动建立解释关系）");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_hyp_stmt)
                            .hint_text("如：固定窗口切断实体与证据指代，而非召回排序本身失效")
                            .desired_width(f32::INFINITY),
                    );
                    let space_assumps: Vec<(Id, String)> = space_db
                        .cards
                        .values()
                        .filter(|c| c.parent_id.is_some())
                        .map(|c| (c.id.clone(), format!("{} (r{})", c.title, c.rev)))
                        .collect();
                    if !space_assumps.is_empty() {
                        egui::ComboBox::from_id_salt("hyp_challenge_sel")
                            .selected_text(if self.new_hyp_challenge.is_empty() {
                                "可选：挑战某条空间领域假设"
                            } else {
                                space_assumps
                                    .iter()
                                    .find(|(id, _)| id == &self.new_hyp_challenge)
                                    .map(|(_, t)| t.as_str())
                                    .unwrap_or(&self.new_hyp_challenge)
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.new_hyp_challenge,
                                    String::new(),
                                    "暂不指定",
                                );
                                for (cid, label) in &space_assumps {
                                    ui.selectable_value(
                                        &mut self.new_hyp_challenge,
                                        cid.clone(),
                                        label,
                                    );
                                }
                            });
                    }
                    if ui.small_button("＋ 提出成因假设").clicked()
                        && !self.new_hyp_stmt.trim().is_empty()
                    {
                        let next_seq = db
                            .hypotheses
                            .values()
                            .map(|h| h.seq)
                            .max()
                            .unwrap_or(0)
                            + 1;
                        let h = Hypothesis {
                            id: new_id(Kind::Hypothesis),
                            seq: next_seq,
                            kind: HypothesisKind::Cause,
                            origin: HypothesisOrigin::Own,
                            statement: self.new_hyp_stmt.trim().to_owned(),
                            predictions: vec![],
                            created_at: now_ms(),
                        };
                        let hid = h.id.clone();
                        let mut links = db.links.clone();
                        links
                            .insert(Link::new(&hid, Role::Explains, &pid))
                            .map_err(|e| e.to_string())?;
                        let cmd = hypothesis_command(db, space_db, h, links, &self.new_hyp_challenge)?;
                        submit(db, cmd)?;
                        self.new_hyp_stmt.clear();
                        self.new_hyp_challenge.clear();
                        jump = Some(JumpTarget::Hypothesis(hid));
                    }
                    Ok(())
                })
                .inner?;

            right.add_space(8.0);
            right.horizontal_wrapped(|ui| {
                ui.strong("异常样本");
                if ui.button("导入错误图像").clicked() { self.phen_tab = 3; }
            });
            let anomalies: Vec<Anomaly> = db
                .links
                .sources(&pid, Role::Exhibits)
                .filter_map(|aid| db.anomalies.get(aid))
                .cloned()
                .collect();

            for a in &anomalies {
                Frame::new()
                    .fill(palette.panel)
                    .stroke(Stroke::new(1.0, palette.line))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(8)
                    .show(right, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, if a.is_sample() { &a.sample_key } else { a.issue_kind().label() }, palette.warn, palette.warn_bg);
                            ui.strong(&a.description);
                        });
                        if let Some(lin) = &a.observed_lineage_id {
                            ui.small(format!("观测组件：{lin}"));
                        }
                        if super::error_image_io::attachment_paths(&a.sample_ref).is_some()
                            && ui.button("查看图片与标注").clicked() {
                            self.error_images.focus(&a.id);
                            self.phen_tab = 3;
                        }
                        let origin = db.runs.get(&a.run_id).map(|r| super::experiment_scope::run_label(db, r))
                            .unwrap_or_else(|| "运行记录".to_owned());
                        if let Some(i) = &a.issue {
                            if ui.link("实验错误").clicked() { jump=Some(JumpTarget::ExperimentErrors(i.experiment_id.clone())); }
                        }
                        if !a.run_id.is_empty() && id_pill(ui, &format!("查看运行 · {origin}")).clicked() {
                            jump = Some(JumpTarget::RunEval {
                                run_id: a.run_id.clone(),
                                eval_id: None,
                            });
                        }
                    });
                right.add_space(4.0);
            }

            let runs: Vec<Id> = db.runs.keys().cloned().collect();
            if !runs.is_empty() {
                if self.new_anom_run_idx >= runs.len() {
                    self.new_anom_run_idx = 0;
                }
                right.add_space(6.0);
                let run_name = |id: &str| {
                    let r = &db.runs[id];
                    super::experiment_scope::run_summary(db, r)
                };
                egui::ComboBox::from_id_salt("sample_run").selected_text(run_name(&runs[self.new_anom_run_idx]))
                    .width(right.available_width()).truncate().show_ui(right, |ui| {
                        for (idx, id) in runs.iter().enumerate() {
                            ui.selectable_value(&mut self.new_anom_run_idx, idx, run_name(id));
                        }
                    });
                right.horizontal_wrapped(|ui| -> Result<(), String> {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_anom_sample)
                            .hint_text("样本编号如 sample_099")
                            .desired_width(120.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_anom_desc)
                            .hint_text("异常现象描述")
                            .desired_width(180.0),
                    );
                    if ui.small_button("＋ 记录异常样本").clicked()
                        && !self.new_anom_sample.trim().is_empty()
                    {
                        let a = Anomaly {
                            issue: None,
                            id: new_id(Kind::Anomaly),
                            run_id: runs[self.new_anom_run_idx].clone(),
                            sample_key: self.new_anom_sample.trim().to_owned(),
                            sample_ref: String::new(),
                            description: self.new_anom_desc.trim().to_owned(),
                            provenance: Provenance::default(),
                            observed_lineage_id: None,
                            observed_graph_node: None,
                            slice_id: None,
                            conditions: String::new(),
                        };
                        let aid = a.id.clone();
                        let mut links = db.links.clone();
                        links
                            .insert(Link::new(&aid, Role::Exhibits, &pid))
                            .map_err(|e| e.to_string())?;
                        submit(
                            db,
                            Command::new(
                                db,
                                "记录样本异常",
                                vec![
                                    Change::put(db, a),
                                    Change::Links {
                                        before: db.links.clone(),
                                        after: links,
                                    },
                                ],
                            ),
                        )?;
                        self.new_anom_sample.clear();
                        self.new_anom_desc.clear();
                    }
                    Ok(())
                })
                .inner?;
            }

            Ok(())
        })?;

        Ok(jump)
    }

    // ==================== 2. 问题 · 假设 · 方案 ====================

    pub fn show_research(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        _space_db: &Db,
    ) -> Result<Option<JumpTarget>, String> {
        tabs(ui,&mut self.idea_tab,&["问题、假设与方案","预测与实际观察","方案与代价"]);
        match self.idea_tab {
            1 => return self.evidence.predictions(ui,submit,db),
            2 => return super::solutions::show(ui,submit,db,_space_db),
            _ => {}
        }
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        ui.columns(3, |cols| -> Result<(), String> {
            // 列 1：成因与方案假设（按基线独立覆盖）
            let c0 = &mut cols[0];
            c0.label(
                theme::text("假设（竞争成因 & 方案假设 · 按基线独立覆盖）", theme::TITLE).strong(),
            );
            c0.add_space(6.0);

            let mut hyps: Vec<Hypothesis> = db.hypotheses.values().cloned().collect();
            hyps.sort_by_key(|h| (self.selected_hypothesis.as_ref()!=Some(&h.id),h.seq));

            egui::ScrollArea::vertical()
                .id_salt(("res_hyps",&self.selected_hypothesis))
                .auto_shrink([false, false])
                .show(c0, |ui| {
                    for h in &hyps {
                        let sel = self.selected_hypothesis.as_deref() == Some(h.id.as_str());
                        let st = hypothesis_status(db, &h.id);
                        let cov = hypothesis_baseline_coverage(db, &h.id);
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, h.kind.label(), palette.flow, palette.flow_bg);
                                    badge(ui, st.label(), palette.ink, palette.panel);
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(format!("假设 {} {}", h.seq, h.statement))
                                                .strong(),
                                        )
                                        .clicked()
                                    {
                                        self.selected_hypothesis = Some(h.id.clone());
                                    }
                                });
                                super::observations::motivations(ui,db,&h.id,&mut jump);
                                if ui.link("对照预测与实际观察").clicked() {
                                    self.evidence.hyp=h.id.clone();
                                    self.idea_tab=1;
                                }
                                for bc in &cov {
                                    let fg = match bc.status {
                                        BaselineCoverageStatus::Unverified => palette.muted,
                                        BaselineCoverageStatus::Judged(VerdictKind::Supports) => {
                                            palette.flow
                                        }
                                        BaselineCoverageStatus::Judged(VerdictKind::Weakens)
                                        | BaselineCoverageStatus::Contested => palette.warn,
                                        _ => palette.ink,
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "• {}",
                                            bc.status.label(&bc.baseline_name)
                                        ))
                                        .size(theme::META)
                                        .color(fg),
                                    );
                                }
                                let exps: Vec<_> =
                                    db.links.sources(&h.id, Role::Tests).cloned().collect();
                                if !exps.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for eid in &exps {
                                            if let Some(e) = db.experiments.get(eid) {
                                                if id_pill(ui, &format!("实验 {}", e.seq)).clicked() {
                                                    jump = Some(JumpTarget::Experiment(e.id.clone()));
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                        ui.add_space(6.0);
                    }
                });

            // 列 2：科学问题（含未排除竞争解释告警）
            let c1 = &mut cols[1];
            c1.label(theme::text("科学问题与探索问题", theme::TITLE).strong());
            c1.add_space(6.0);

            if let Some(sel_hid) = self.selected_hypothesis.clone() {
                if let Some(h) = db.hypotheses.get(&sel_hid).cloned() {
                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.line))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(8)
                        .show(c1, |ui| -> Result<(), String> {
                            ui.small(format!("从 假设 {} 提炼科学问题：", h.seq));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_q_title)
                                    .hint_text("科学问题表述")
                                    .desired_width(f32::INFINITY),
                            );
                            if ui.small_button("＋ 提炼科学问题").clicked()
                                && !self.new_q_title.trim().is_empty()
                            {
                                let next_seq = db
                                    .questions
                                    .values()
                                    .map(|q| q.seq)
                                    .max()
                                    .unwrap_or(0)
                                    + 1;
                                let q = Question {
                                    id: new_id(Kind::Question),
                                    seq: next_seq,
                                    parent_id: None,
                                    kind: QuestionKind::Scientific,
                                    title: self.new_q_title.trim().to_owned(),
                                    body: vec![],
                                    closed: false,
                                    created_at: now_ms(),
                                };
                                let qid = q.id.clone();
                                let mut links = db.links.clone();
                                links
                                    .insert(Link::new(&qid, Role::SourcedFrom, &sel_hid))
                                    .map_err(|e| e.to_string())?;
                                submit(
                                    db,
                                    Command::new(
                                        db,
                                        "提炼科学问题",
                                        vec![
                                            Change::put(db, q),
                                            Change::Links {
                                                before: db.links.clone(),
                                                after: links,
                                            },
                                        ],
                                    ),
                                )?;
                                self.selected_question = Some(qid);
                                self.new_q_title.clear();
                            }
                            Ok(())
                        })
                        .inner?;
                    c1.add_space(6.0);
                }
            }

            let mut qs: Vec<Question> = db.questions.values().cloned().collect();
            qs.sort_by_key(|q| (self.selected_question.as_ref()!=Some(&q.id),q.seq));

            egui::ScrollArea::vertical()
                .id_salt(("res_qs",&self.selected_question))
                .auto_shrink([false, false])
                .show(c1, |ui| {
                    for q in &qs {
                        let sel = self.selected_question.as_deref() == Some(q.id.as_str());
                        let supported = scientific_question_has_support(db, &q.id);
                        let unexcl = unexcluded_competing_hypotheses(db, &q.id);
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, q.kind.label(), palette.flow, palette.flow_bg);
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(format!("问题 {} {}", q.seq, q.title))
                                                .strong(),
                                        )
                                        .clicked()
                                    {
                                        self.selected_question = Some(q.id.clone());
                                    }
                                });
                                for blk in &q.body {
                                    if !blk.text.is_empty() {
                                        ui.small(&blk.text);
                                    }
                                }
                                if q.kind == QuestionKind::Scientific && !supported {
                                    warn_box(ui, "还没有实验判定支持这个成因");
                                }
                                for eid in db.links.sources(&q.id,Role::Addresses) {
                                    if let Some(e)=db.experiments.get(eid){
                                        if ui.link(format!("回应此问题 · {}",e.title)).clicked(){jump=Some(JumpTarget::Experiment(eid.clone()));}
                                    }
                                }
                                if !unexcl.is_empty() {
                                    let names = unexcl
                                        .iter()
                                        .map(|h| format!("假设 {} ({})", h.seq, h.statement))
                                        .collect::<Vec<_>>()
                                        .join("；");
                                    warn_box(
                                        ui,
                                        &format!("同现象下仍有未排除的竞争解释：{names}"),
                                    );
                                }
                            });
                        ui.add_space(6.0);
                    }
                });

            // 列 3：方案（区分完整实现 与消融变体）
            let c2 = &mut cols[2];
            c2.label(
                theme::text("方案及其完整实现和消融变体", theme::TITLE).strong(),
            );
            c2.add_space(6.0);

            if let Some(sel_qid) = self.selected_question.clone() {
                if let Some(q) = db.questions.get(&sel_qid).cloned() {
                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.line))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(8)
                        .show(c2, |ui| -> Result<(), String> {
                            ui.small(format!("为 问题 {} 提出方案：", q.seq));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_sol_title)
                                    .hint_text("方案名称")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_sol_mech)
                                    .hint_text("核心机制简述")
                                    .desired_width(f32::INFINITY),
                            );
                            if ui.small_button("＋ 新建方案").clicked()
                                && !self.new_sol_title.trim().is_empty()
                            {
                                let next_seq = db
                                    .solutions
                                    .values()
                                    .map(|s| s.seq)
                                    .max()
                                    .unwrap_or(0)
                                    + 1;
                                let s = Solution {
                                    id: new_id(Kind::Solution),
                                    seq: next_seq,
                                    title: self.new_sol_title.trim().to_owned(),
                                    intent: String::new(),
                                    mechanism: self.new_sol_mech.trim().to_owned(),
                                    expected_effect: String::new(),
                                    created_at: now_ms(),
                                };
                                let sid = s.id.clone();
                                let mut links = db.links.clone();
                                links
                                    .insert(Link::new(&sid, Role::Solves, &sel_qid))
                                    .map_err(|e| e.to_string())?;
                                submit(
                                    db,
                                    Command::new(
                                        db,
                                        "新增方案",
                                        vec![
                                            Change::put(db, s),
                                            Change::Links {
                                                before: db.links.clone(),
                                                after: links,
                                            },
                                        ],
                                    ),
                                )?;
                                self.selected_solution = Some(sid);
                                self.new_sol_title.clear();
                                self.new_sol_mech.clear();
                            }
                            Ok(())
                        })
                        .inner?;
                    c2.add_space(6.0);
                }
            }

            let mut sols: Vec<Solution> = db.solutions.values().cloned().collect();
            sols.sort_by_key(|s| (self.selected_solution.as_ref()!=Some(&s.id),s.seq));

            let versions: Vec<(Id, String)> = db
                .versions
                .values()
                .filter(|v| !super::evaluation_tools::is_tool(db, &v.id))
                .map(|v| (v.id.clone(), super::tree_names::version_title(db, &v.id)))
                .collect();
            if self.bind_ver_idx >= versions.len() {
                self.bind_ver_idx = 0;
            }

            egui::ScrollArea::vertical()
                .id_salt(("res_sols",&self.selected_solution))
                .auto_shrink([false, false])
                .show(c2, |ui| -> Result<(), String> {
                    for s in &sols {
                        let sel = self.selected_solution.as_deref() == Some(s.id.as_str());
                        let impls = solution_implementations(db, &s.id);
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(8)
                            .show(ui, |ui| -> Result<(), String> {
                                ui.set_min_width((ui.available_width() - 16.0).max(120.0));
                                super::observations::motivations(ui,db,&s.id,&mut jump);
                                if ui
                                    .selectable_label(
                                        sel,
                                        RichText::new(&s.title).strong(),
                                    )
                                    .clicked()
                                {
                                    self.selected_solution = Some(s.id.clone());
                                }
                                for h in db
                                    .links
                                    .targets(&s.id, Role::BasedOn)
                                    .filter_map(|id| db.hypotheses.get(id))
                                {
                                    if ui.link(format!("依据 · {}", h.statement)).clicked() {
                                        jump = Some(JumpTarget::Hypothesis(h.id.clone()));
                                    }
                                }
                                for h in db
                                    .links
                                    .sources(&s.id, Role::Concerns)
                                    .filter_map(|id| db.hypotheses.get(id))
                                    .filter(|h| h.kind == rc_core::HypothesisKind::Solution)
                                {
                                    if ui.link(format!("待验证的效果 · {}", h.statement)).clicked()
                                    {
                                        jump = Some(JumpTarget::Hypothesis(h.id.clone()));
                                    }
                                }
                                if sel {
                                    let mut links = db.links.clone();
                                    let mut changed = false;
                                    ui.push_id(&s.id, |ui| {
                                        ui.menu_button(
                                            "选择依据与预期效果 ▾",
                                            |ui| -> Result<(), String> {
                                                ui.set_max_width(380.);
                                                if db.hypotheses.is_empty() {
                                                    ui.weak("可以先保存方案，之后再选假设。");
                                                }
                                                for kind in [
                                                    rc_core::HypothesisKind::Cause,
                                                    rc_core::HypothesisKind::Solution,
                                                ] {
                                                    ui.strong(
                                                        if kind == rc_core::HypothesisKind::Cause {
                                                            "为什么提出这个方案"
                                                        } else {
                                                            "用哪个假设验证效果"
                                                        },
                                                    );
                                                    for h in db
                                                        .hypotheses
                                                        .values()
                                                        .filter(|h| h.kind == kind)
                                                    {
                                                        let (a, role, b) = if kind
                                                            == rc_core::HypothesisKind::Cause
                                                        {
                                                            (&s.id, Role::BasedOn, &h.id)
                                                        } else {
                                                            (&h.id, Role::Concerns, &s.id)
                                                        };
                                                        let mut on =
                                                            links.find(a, role, b).is_some();
                                                        if ui
                                                            .checkbox(&mut on, &h.statement)
                                                            .changed()
                                                        {
                                                            if on {
                                                                links
                                                                    .insert_checked(
                                                                        Link::new(a, role, b),
                                                                        rc_core::Layer::Project,
                                                                    )
                                                                    .map_err(|e| e.to_string())?;
                                                            } else {
                                                                links.remove(a, role, b);
                                                            }
                                                            changed = true;
                                                        }
                                                    }
                                                }
                                                Ok(())
                                            },
                                        )
                                        .inner
                                        .transpose()
                                    })
                                    .inner?;
                                    if changed {
                                        submit(
                                            db,
                                            Command::new(
                                                db,
                                                "更新方案依据与预期效果",
                                                vec![Change::Links {
                                                    before: db.links.clone(),
                                                    after: links,
                                                }],
                                            ),
                                        )?;
                                    }
                                }
                                if !s.mechanism.is_empty() {
                                    ui.small(&s.mechanism);
                                }
                                if !s.expected_effect.is_empty() {
                                    ui.weak(format!("预期效果：{}", s.expected_effect));
                                }
                                ui.add_space(4.0);
                                for im in &impls {
                                    ui.horizontal_wrapped(|ui| {
                                        let (lbl, fg, bg) = match im.role {
                                            ImplRole::Full => {
                                                ("完整实现", palette.flow, palette.flow_bg)
                                            }
                                            ImplRole::Ablation => {
                                                ("消融变体", palette.warn, palette.warn_bg)
                                            }
                                        };
                                        badge(ui, lbl, fg, bg);
                                        ui.small(format!(
                                            "{} · {}（{} 次运行）",
                                            im.baseline_name,
                                            im.version_id,
                                            im.run_ids.len()
                                        ));
                                        if let Some(bid) = &im.baseline_id {
                                            if id_pill(ui, "查看实现架构 →").clicked() {
                                                jump = Some(JumpTarget::BaselineComponent {
                                                    baseline_id: bid.clone(),
                                                    version_id: im.version_id.clone(),
                                                    lineage_id: None,
                                                });
                                            }
                                        }
                                    });
                                }
                                if sel && !versions.is_empty() {
                                    ui.separator();
                                    ui.horizontal_wrapped(|ui| -> Result<(), String> {
                                        egui::ComboBox::from_id_salt("sol_bind_ver")
                                            .selected_text(&versions[self.bind_ver_idx].1)
                                            .show_ui(ui, |ui| {
                                                for (i, (_, lbl)) in versions.iter().enumerate() {
                                                    ui.selectable_value(
                                                        &mut self.bind_ver_idx,
                                                        i,
                                                        lbl,
                                                    );
                                                }
                                            });
                                        ui.checkbox(&mut self.bind_role_ablation, "消融变体");
                                        if ui.small_button("绑定实现").clicked() {
                                            let vid = &versions[self.bind_ver_idx].0;
                                            let mut links = db.links.clone();
                                            let mut l = Link::new(vid, Role::ImplementedBy, &s.id);
                                            l.impl_role = Some(if self.bind_role_ablation {
                                                ImplRole::Ablation
                                            } else {
                                                ImplRole::Full
                                            });
                                            links.insert(l).map_err(|e| e.to_string())?;
                                            submit(
                                                db,
                                                Command::new(
                                                    db,
                                                    "绑定方案实现版本",
                                                    vec![Change::Links {
                                                        before: db.links.clone(),
                                                        after: links,
                                                    }],
                                                ),
                                            )?;
                                        }
                                        Ok(())
                                    })
                                    .inner?;
                                }
                                Ok(())
                            })
                            .inner?;
                        ui.add_space(6.0);
                    }
                    Ok(())
                })
                .inner?;

            Ok(())
        })?;

        Ok(jump)
    }

    // ==================== 3. 实验 · 运行 · 判定 ====================

    pub fn show_experiments(
        &mut self,
        ui: &mut Ui,
        store: &Store,
        submit: &mut Submit,
        db: &mut Db,
        space_db: &Db,
    ) -> Result<Option<JumpTarget>, String> {
        let experiment = self.tree_experiment.as_deref();
        let run = self.tree_run.as_deref();
        let restricted = experiment.is_some();
        if let Some(eid) = experiment {
            if !db.experiments.contains_key(eid) {
                ui.weak("找不到此实验，请返回项目总览重新选择。");
                return Ok(None);
            }
            if self.selected_experiment.as_deref() != Some(eid) {
                self.selected_experiment = Some(eid.to_owned());
            }
        } else if run.is_some() {
            return self.context.show(ui, submit, db, None, run);
        }
        let from_experiment = self.exp_tab == 0;
        tabs(ui,&mut self.exp_tab,&["实验与判定","比较评测结果","数据与运行条件"]);
        if !restricted && from_experiment && self.exp_tab == 1 {
            self.comparisons.select_experiment(db, self.selected_experiment.clone());
        }
        match self.exp_tab {
            1 => return self.comparisons.show(ui, submit, db, experiment),
            2 => {
                if !restricted {
                    super::solutions::dataset_editor(ui, submit, db)?;
                }
                return self.context.show(ui, submit, db, experiment, run);
            }
            _ => {}
        }
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        if let Some(msg) = self.notice.as_ref().filter(|_| !restricted) {
            warn_box(ui, msg);
            ui.add_space(6.0);
        }

        let mut experiments: Vec<_> = db.experiments.values()
            .filter(|e| experiment.is_none_or(|id| id == e.id))
            .collect();
        experiments.sort_by_key(|e| e.seq);
        if self.selected_experiment.as_ref().is_none_or(|id| !db.experiments.contains_key(id)) {
            self.selected_experiment = experiments.first().map(|e| e.id.clone());
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(eid) = self.selected_experiment.clone().filter(|_| !restricted) {
                ui.label(format!("切换实验（共 {} 项）", experiments.len()));
                let width = (ui.available_width() * 0.52).clamp(155., 440.);
                egui::ComboBox::from_id_salt("experiment_switcher")
                    .width(width)
                    .truncate()
                    .selected_text(experiment_name(db, &eid))
                    .show_ui(ui, |ui| {
                        ui.set_max_width(width);
                        for exp in &experiments {
                            let name = experiment_name(db, &exp.id);
                            let summary = version_summary(db, &exp.id);
                            if ui.selectable_label(eid == exp.id, format!("{name}\n{summary}")).clicked() {
                                self.focus_experiment(&exp.id);
                            }
                        }
                    });
            }
            if !restricted && !experiments.is_empty() && ui.button(if self.new_exp_open {
                "收起新实验"
            } else if !self.new_exp_title.is_empty() || !self.new_exp_plans.is_empty() {
                "继续新实验草稿"
            } else {
                "＋ 新建实验"
            }).clicked() {
                if self.new_exp_open { self.new_exp_open = false; }
                else { self.open_new_experiment(); }
            }
            if let Some(eid) = &self.selected_experiment {
                if ui.button("查看本实验结果").clicked() {
                    jump = Some(JumpTarget::ExperimentResults(eid.clone()));
                }
                if ui.button("＋ 新建比较").on_hover_text("只比较本实验实际关联的运行").clicked() {
                    jump = Some(JumpTarget::NewComparison(Some(eid.clone())));
                }
            }
        });
        if !restricted && (self.new_exp_open || experiments.is_empty()) {
            self.new_exp_plans.retain(|id| db.versions.contains_key(id));
            Frame::new().fill(palette.bg).corner_radius(theme::CARD_RADIUS).inner_margin(8).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| -> Result<(), String> {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_exp_title)
                            .hint_text("新实验标题")
                            .desired_width(180.0),
                    );
                    let purposes = [
                        (0, ExperimentPurpose::Distinguish, "区分实验"),
                        (1, ExperimentPurpose::Compare, "对比实验"),
                        (2, ExperimentPurpose::Ablation, "消融实验"),
                        (3, ExperimentPurpose::Robustness, "鲁棒性实验"),
                        (4, ExperimentPurpose::Measure, "测量现状"),
                        (5, ExperimentPurpose::Reproduce, "复现实验"),
                        (6, ExperimentPurpose::Diagnose, "诊断实验"),
                    ];
                    egui::ComboBox::from_id_salt("exp_purpose_sel")
                        .selected_text(purposes[self.new_exp_purpose].2)
                        .show_ui(ui, |ui| {
                            for (idx, _, lbl) in purposes {
                                ui.selectable_value(&mut self.new_exp_purpose, idx, lbl);
                            }
                        });
                    let hyps: Vec<Hypothesis> = db.hypotheses.values().cloned().collect();
                    if self.new_exp_hyp_idx>hyps.len() { self.new_exp_hyp_idx = 0; }
                    egui::ComboBox::from_id_salt("exp_hyp_sel")
                        .selected_text(self.new_exp_hyp_idx.checked_sub(1).and_then(|i|hyps.get(i))
                            .map(|h|format!("检验假设 {}",h.seq)).unwrap_or_else(||"暂不关联假设".to_owned()))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.new_exp_hyp_idx,0,"暂不关联假设");
                            for (i,h) in hyps.iter().enumerate(){
                                ui.selectable_value(&mut self.new_exp_hyp_idx,i+1,format!("假设 {} {}",h.seq,h.statement));
                            }
                        });
                    if !db.versions.is_empty() {
                        ui.menu_button(format!("计划版本（{}）", self.new_exp_plans.len()), |ui| {
                            ui.weak("可多选，关联运行后才计入实测");
                            egui::ScrollArea::vertical().max_height(245.).show(ui, |ui| {
                                for id in db.versions.keys().filter(|id| !super::evaluation_tools::is_tool(db, id)) {
                                    let mut on = self.new_exp_plans.contains(id);
                                    if ui.checkbox(&mut on, version_name(db, id)).changed() {
                                        if on { self.new_exp_plans.insert(id.clone()); }
                                        else { self.new_exp_plans.remove(id); }
                                    }
                                }
                            });
                        });
                    }
                    if ui.add_enabled(!self.new_exp_title.trim().is_empty(), egui::Button::new("保存实验")).clicked() {
                        let next_seq = db.experiments.values().map(|e| e.seq).max().unwrap_or(0) + 1;
                        let exp = Experiment {
                            id: new_id(Kind::Experiment),
                            seq: next_seq,
                            kind: ExperimentKind::Comparison,
                            title: self.new_exp_title.trim().to_owned(),
                            purpose: String::new(),
                            purpose_kind: purposes[self.new_exp_purpose].1,
                            design: vec![],
                            result: vec![],
                            figures: vec![],
                            updated_at: now_ms(),
                        };
                        let eid = exp.id.clone();
                        let mut changes = vec![Change::put(db, exp)];
                        let mut links = db.links.clone();
                        if let Some(h) = self.new_exp_hyp_idx.checked_sub(1).and_then(|i|hyps.get(i)) {
                            links.insert(Link::new(&eid, Role::Tests, &h.id)).map_err(|e| e.to_string())?;
                        }
                        for vid in &self.new_exp_plans {
                            links.insert(Link::new(&eid, Role::Plans, vid)).map_err(|e| e.to_string())?;
                        }
                        if self.new_exp_hyp_idx != 0 || !self.new_exp_plans.is_empty() {
                            changes.push(Change::Links { before: db.links.clone(), after: links });
                        }
                        submit(db, Command::new(db, "新建实验", changes))?;
                        self.focus_experiment(&eid);
                        self.new_exp_title.clear();
                        self.new_exp_plans.clear();
                        self.new_exp_hyp_idx = 0;
                    }
                    Ok(())
                }).inner
            }).inner?;
        }

        if !restricted {
            ui.horizontal_wrapped(|ui| -> Result<(), String> {
                if ui.button("导入实验运行记录").clicked() {
                    let imported = store.import_rc_runs(db).map_err(|e| e.to_string())?;
                    self.notice = Some(if imported.is_empty() {
                        "已扫描项目 runs/ 与登记目录，运行记录没有变化。".into()
                    } else {
                        format!(
                            "已导入或更新 {} 条运行记录：{}",
                            imported.len(),
                            imported.join("、")
                        )
                    });
                }
                Ok(())
            })
            .inner?;

            ui.collapsing("外部运行目录", |ui| -> Result<(), String> {
                ui.label(format!("默认目录：{}", store.root().join("runs").display()));
                if let Some(project) = &db.project {
                    let mut remove = None;
                    for root in &project.run_roots {
                        ui.horizontal(|ui| {
                            ui.label(root);
                            if ui.small_button("移除登记").clicked() { remove = Some(root.clone()); }
                        });
                    }
                    if let Some(root) = remove {
                        let mut updated = project.clone();
                        updated.run_roots.retain(|p| p != &root);
                        store.save_project(&updated).map_err(|e|e.to_string())?;
                        db.project = Some(updated);
                    }
                }
                ui.horizontal_wrapped(|ui| -> Result<(), String> {
                    ui.add(egui::TextEdit::singleline(&mut self.run_root_input).hint_text("目录路径"));
                    if ui.button("选择文件夹…").clicked() {
                        if let Some(p) = crate::settings::pick_folder() {
                            self.run_root_input = p.to_string_lossy().into_owned();
                        }
                    }
                    if ui.add_enabled(!self.run_root_input.trim().is_empty(), egui::Button::new("登记目录")).clicked() {
                        store.add_run_root(db, std::path::Path::new(self.run_root_input.trim())).map_err(|e| e.to_string())?;
                        self.run_root_input.clear();
                    }
                    Ok(())
                }).inner
            }).body_returned.transpose()?;
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        let selected = self.selected_experiment.as_ref().and_then(|id| db.experiments.get(id)).cloned();
        ui.columns(2, |cols| -> Result<(), String> {
            let left = &mut cols[0];
            egui::ScrollArea::vertical()
                .id_salt(("exp_left", &self.selected_experiment))
                .auto_shrink([false, false])
                .show(left, |ui| -> Result<(), String> {
                    if let Some(e) = &selected {
                        let st = experiment_status(db, &e.id);
                        Frame::new()
                            .fill(palette.panel)
                            .stroke(Stroke::new(1., palette.line))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(10)
                            .show(ui, |ui| -> Result<(), String> {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    badge(ui, e.purpose_kind.label(), palette.flow, palette.flow_bg);
                                    badge(ui, st.label(), palette.ink, palette.bg);
                                    ui.strong(experiment_name(db, &e.id));
                                });
                                ui.add_space(4.);
                                version_rows_ui(ui, db, &e.id, &mut jump);
                                ui.separator();
                                self.relations.show(ui, db, submit, &e.id, &mut jump)
                            }).inner?;
                        ui.add_space(6.0);
                    }

                    if let Some(eid) = self.selected_experiment.clone() {
                        ui.separator();
                        ui.strong("实验结果");
                        ui.small("勾选观察、比较或单条评测，作为右侧人工判定的证据。");
                        if self.draft_experiment.as_deref() != Some(&eid) {
                            if let Some(old) = self.draft_experiment.replace(eid.clone()) {
                                self.pending_verdicts.insert(old, VerdictDraft {
                                    hypothesis:self.verdict_hyp_idx,
                                    kind:self.verdict_kind,
                                    note:std::mem::take(&mut self.verdict_note),
                                    conditions:std::mem::take(&mut self.verdict_conditions),
                                    failure_scopes:std::mem::take(&mut self.failure_scopes),
                                    evidence:std::mem::take(&mut self.verdict_selected_ev),
                                });
                            }
                            let draft=self.pending_verdicts.remove(&eid).unwrap_or_default();
                            self.verdict_hyp_idx=draft.hypothesis;
                            self.verdict_kind=draft.kind;
                            self.verdict_note=draft.note;
                            self.verdict_conditions=draft.conditions;
                            self.failure_scopes=draft.failure_scopes;
                            self.verdict_selected_ev=draft.evidence;
                        }
                        super::observations::experiment(ui, db, &eid, &mut jump);
                        let obs:Vec<_>=rc_core::evidence::experiment_observations(db,&eid);
                        if !obs.is_empty(){
                            ui.collapsing("引用本实验的观察",|ui|{
                                for o in obs {
                                    let mut sel=self.verdict_selected_ev.contains(&o.id);
                                    if ui.checkbox(&mut sel,&o.text).changed() {
                                        if sel { self.verdict_selected_ev.push(o.id.clone()); }
                                        else { self.verdict_selected_ev.retain(|i|i!=&o.id); }
                                    }
                                }
                            });
                        }
                        for cmp in db.comparisons.values() {
                            let associated = owners(db, cmp);
                            if !associated.contains(&eid) {
                                continue;
                            }
                            ui.horizontal_wrapped(|ui|{
                                let mut sel = self.verdict_selected_ev.contains(&cmp.id);
                                if ui.checkbox(&mut sel, "").on_hover_text("同时引用比较和两组原始评测").changed() {
                                    if sel {
                                        rc_core::evidence::include_evidence(db,&mut self.verdict_selected_ev,&cmp.id);
                                    } else {
                                        self.verdict_selected_ev.retain(|id|id!=&cmp.id);
                                    }
                                }
                                if ui.link(&cmp.title).clicked() {
                                    jump = Some(JumpTarget::Comparison(cmp.id.clone()));
                                }
                                if !restricted && associated.len() > 1 {
                                    ui.weak("多实验共用").on_hover_text(
                                        associated.iter().map(|id| experiment_name(db, id)).collect::<Vec<_>>().join("\n")
                                    );
                                }
                                let result = cmp.analyze(db);
                                if let Some(delta) = result.delta {
                                    ui.strong(change_text(delta, &result.delta_unit));
                                } else {
                                    ui.colored_label(palette.warn, "不可直接比较")
                                        .on_hover_text(result.issues.join("、"));
                                }
                            });
                        }
                        let run_links: Vec<(Id, RunRole)> = db
                            .links
                            .runs_of(&eid)
                            .map(|(rid, r)| (rid.clone(), r))
                            .collect();
                        for (rid, rrole) in &run_links {
                            if let Some(run) = db.runs.get(rid).cloned() {
                                let is_sel = self.selected_run.as_deref() == Some(rid.as_str());
                                let v_lbl = super::experiment_scope::run_label(db, &run);
                                Frame::new()
                                    .fill(if is_sel { palette.flow_bg } else { palette.panel })
                                    .stroke(Stroke::new(1.0, palette.line))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(8)
                                    .show(ui, |ui| -> Result<(), String> {
                                        ui.horizontal_wrapped(|ui| {
                                            badge(
                                                ui,
                                                match rrole {
                                                    RunRole::Control => "对照",
                                                    RunRole::Treatment => "实验",
                                                    RunRole::Reference => "仅供参考",
                                                },
                                                palette.flow,
                                                palette.flow_bg,
                                            );
                                            let title = ui.selectable_label(is_sel, RichText::new(v_lbl).strong())
                                                .on_hover_text(format!("运行 {} · 选择后可追加评测", run.id));
                                            if is_sel && self.reveal_run && self.selected_eval.is_none() {
                                                title.scroll_to_me(Some(egui::Align::Center));
                                                self.reveal_run = false;
                                            }
                                            if title.clicked() {
                                                self.selected_run = Some(run.id.clone());
                                                self.selected_eval = None;
                                            }
                                            if ui.link("运行条件").clicked() {
                                                jump = Some(JumpTarget::RunContext(run.id.clone()));
                                            }
                                            if let Some(mv) = db.versions.get(&run.version_id) {
                                                if let Some(bid) = &mv.baseline_id {
                                                    if id_pill(ui, "实现架构 →").clicked() {
                                                        jump = Some(JumpTarget::BaselineComponent {
                                                            baseline_id: bid.clone(),
                                                            version_id: mv.id.clone(),
                                                            lineage_id: None,
                                                        });
                                                    }
                                                }
                                            }
                                        });
                                        if run.evals.is_empty() {
                                            ui.weak("暂无切片评测记录。");
                                        }
                                        for ev in &run.evals {
                                            let ev_hi = self.selected_eval.as_deref()
                                                == Some(ev.eval_id.as_str());
                                            let mut chosen =
                                                self.verdict_selected_ev.contains(&ev.eval_id);
                                            ui.horizontal_wrapped(|ui| {
                                                if ui
                                                    .checkbox(&mut chosen, "")
                                                    .on_hover_text("勾选作为右侧人工判定的精确证据")
                                                    .changed()
                                                {
                                                    if chosen {
                                                        self.verdict_selected_ev
                                                            .push(ev.eval_id.clone());
                                                    } else {
                                                        self.verdict_selected_ev
                                                            .retain(|x| x != &ev.eval_id && !db.comparisons.get(x).is_some_and(|c|c.eval_ids().any(|i|i==&ev.eval_id)));
                                                    }
                                                }
                                                let text = RichText::new(eval_label(db, ev));
                                                let line = ui.label(if ev_hi {
                                                    text.strong().color(palette.flow)
                                                } else {
                                                    text
                                                }).on_hover_text(format!(
                                                    "{} · 切片 v{} · {} = {}",
                                                    ev.eval_id, ev.slice_version, ev.metric, ev.value
                                                ));
                                                if ev_hi && self.reveal_run {
                                                    line.scroll_to_me(Some(egui::Align::Center));
                                                    self.reveal_run = false;
                                                }
                                            });
                                        }
                                        if is_sel {
                                            egui::CollapsingHeader::new("＋ 追加切片评测")
                                                .id_salt(("append_eval", &run.id))
                                                .show(ui, |ui| {
                                                    ui.horizontal_wrapped(|ui| -> Result<(), String> {
                                                        ui.add(
                                                            egui::TextEdit::singleline(
                                                                &mut self.eval_metric,
                                                            )
                                                            .hint_text("指标如 cross_f1")
                                                            .desired_width(90.0),
                                                        );
                                                        ui.add(
                                                            egui::TextEdit::singleline(
                                                                &mut self.eval_value,
                                                            )
                                                            .hint_text("数值")
                                                            .desired_width(60.0),
                                                        );
                                                        let slices: Vec<_> = db.slices.values().filter(|s| db.datasets.contains_key(&s.dataset_id)).collect();
                                                        if !slices.iter().any(|s| s.id == self.eval_slice) {
                                                            self.eval_slice = slices.first().map(|s| s.id.clone()).unwrap_or_default();
                                                        }
                                                        egui::ComboBox::from_id_salt(("append_slice",&run.id))
                                                            .selected_text(slices.iter().find(|s| s.id == self.eval_slice).map_or_else(|| "请选择切片".into(), |s| format!("{} v{}",s.name,s.version)))
                                                            .show_ui(ui,|ui| { for s in &slices { ui.selectable_value(&mut self.eval_slice,s.id.clone(),format!("{} v{}",s.name,s.version)); } });
                                                        ui.add(egui::TextEdit::singleline(&mut self.eval_protocol).hint_text("评测协议").desired_width(100.0));
                                                        ui.add(egui::TextEdit::singleline(&mut self.eval_script_version).hint_text("评测脚本版本").desired_width(95.0));
                                                        ui.add(egui::TextEdit::singleline(&mut self.eval_sample_count).hint_text("样本数").desired_width(65.0));
                                                        if ui.small_button("＋ 添加切片评测").clicked() {
                                                            let slice = db.slices.get(&self.eval_slice).ok_or("请先登记数据集和切片")?;
                                                            let value = self.eval_value.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or("请输入有限的评测数值")?;
                                                            let sample_count = self.eval_sample_count.trim().parse::<u32>().ok().filter(|n| *n>0).ok_or("请输入正整数样本数")?;
                                                            if self.eval_metric.trim().is_empty() || self.eval_protocol.trim().is_empty() || self.eval_script_version.trim().is_empty() {
                                                                return Err("请填写指标、评测协议与脚本版本".into());
                                                            }
                                                            let mut updated = run.clone();
                                                            let eval_id = new_id(Kind::Run).replacen("run_", "eval_", 1);
                                                            updated.evals.push(EvalRecord { eval_id:eval_id.clone(), dataset_id:slice.dataset_id.clone(),
                                                                dataset_version:slice.dataset_version.clone(), slice_id:slice.id.clone(), slice_version:slice.version,
                                                                metric:self.eval_metric.trim().into(), protocol:self.eval_protocol.trim().into(), value, sample_count,
                                                                eval_script_version:self.eval_script_version.trim().into(), created_at:now_ms() });
                                                            submit(db,Command::new(db,"添加切片评测",vec![Change::put(db, updated)]))?;
                                                            self.selected_eval=Some(eval_id);
                                                            self.eval_value.clear();
                                                        }
                                                        Ok(())
                                                    }).inner
                                                })
                                                .body_returned.transpose()?;
                                        }
                                        Ok(())
                                    })
                                    .inner?;
                                ui.add_space(4.0);
                            }
                        }
                    }
                    Ok(())
                })
                .inner?;

            // 右栏：人工判定列表 + 撰写新判定（自动内嵌 DomainCardPin）
            let right = &mut cols[1];
            let Some(eid) = self.selected_experiment.clone() else {
                right.weak("请选择左侧实验。");
                return Ok(());
            };
            egui::ScrollArea::vertical().id_salt(("exp_verdict_scroll", &eid)).show(right, |right| -> Result<(),String> {
            if let Some(exp) = db.experiments.get(&eid) {
                right.horizontal_wrapped(|ui|{
                    ui.label(theme::text(experiment_name(db, &eid), theme::TITLE).strong());
                    if ui.small_button("编辑记录").clicked(){
                        jump=Some(JumpTarget::EditTree(super::project_tree::Edit::Record(eid.clone())));
                    }
                });
                right.label(theme::text(version_summary(db, &eid), theme::BODY).color(palette.muted));
                right.add_space(6.);
                for block in &exp.result {
                    if block.kind == rc_core::BlockKind::Code {
                        egui::CollapsingHeader::new("查看代码")
                            .id_salt(("result_code", &block.id))
                            .show(right, |ui| ui.monospace(&block.text));
                    } else {
                        right.label(&block.text);
                    }
                }
                if !exp.design.is_empty() || !exp.purpose.is_empty() {
                    egui::CollapsingHeader::new("实验目的与设计")
                        .id_salt(("design", &eid))
                        .show(right, |ui| {
                            if !exp.purpose.is_empty() { ui.label(&exp.purpose); }
                            for block in &exp.design { ui.label(&block.text); }
                        });
                }
                right.separator();
            }
            right.strong("实验判定");
            right.add_space(6.0);

            let mut verdicts: Vec<Verdict> = db
                .verdicts
                .values()
                .filter(|v| v.experiment_id == eid)
                .cloned()
                .collect();
            verdicts.sort_by_key(|v| v.created_at);

            for v in &verdicts {
                let is_sel = self.selected_verdict.as_deref() == Some(v.id.as_str());
                let h_lbl = db
                    .hypotheses
                    .get(&v.hypothesis_id)
                    .map(|h| format!("假设 {} {}", h.seq, h.statement))
                    .unwrap_or_else(|| v.hypothesis_id.clone());
                Frame::new()
                    .fill(if is_sel { palette.flow_bg } else { palette.panel })
                    .stroke(Stroke::new(
                        if is_sel { 1.4 } else { 1.0 },
                        if is_sel { palette.flow } else { palette.line },
                    ))
                    .corner_radius(theme::CARD_RADIUS)
                    .inner_margin(8)
                    .show(right, |ui| {
                        ui.set_min_width((ui.available_width() - 16.0).max(140.0));
                        ui.horizontal_wrapped(|ui| {
                            badge(
                                ui,
                                v.verdict.label(),
                                if v.verdict == VerdictKind::Supports {
                                    palette.flow
                                } else {
                                    palette.warn
                                },
                                palette.panel,
                            );
                            ui.strong(h_lbl).on_hover_text(&v.id);
                        });
                        if !v.note.is_empty() {
                            ui.label(&v.note);
                        }
                        if !v.conditions.is_empty() {
                            ui.weak(format!("成立条件：{}", v.conditions));
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.small("证据：");
                            for ev in &v.evidence {
                                if ui.link(evidence_label(db, ev)).on_hover_text(ev).clicked() {
                                    if db.observations.contains_key(ev){
                                        jump=Some(JumpTarget::Observation(ev.clone()));
                                    } else if db.comparisons.contains_key(ev){
                                        jump=Some(JumpTarget::Comparison(ev.clone()));
                                    } else if let Some(run) = evidence_to_run(db, ev) {
                                        self.selected_run = Some(run.id.clone());
                                        self.reveal_run = true;
                                        self.selected_eval = if db.find_eval(ev).is_some() {
                                            Some(ev.clone())
                                        } else {
                                            None
                                        };
                                    }
                                }
                            }
                        });
                        if !v.domain_pins.is_empty() {
                            ui.separator();
                            for pin in &v.domain_pins {
                                ui.small(format!(
                                    "[摘录] 当时引用领域卡：{} (r{}) — {}",
                                    pin.title, pin.rev, pin.excerpt
                                ));
                                if let Some(scope) = &pin.failure_conditions {
                                    ui.label(format!("人工判定的失效条件 · {scope}"));
                                }
                            }
                        }
                    });
                right.add_space(6.0);
            }

            let hyp_pool: Vec<Hypothesis> = db
                .links
                .targets(&eid, Role::Tests)
                .filter_map(|hid| db.hypotheses.get(hid))
                .cloned()
                .collect();
            if self.verdict_hyp_idx >= hyp_pool.len() {
                self.verdict_hyp_idx = 0;
            }

            if hyp_pool.is_empty() {
                right.weak("在「实验关联 → ＋ 关联」添加检验假设后，即可记录判定。");
                return Ok(());
            }
            egui::CollapsingHeader::new("＋ 撰写人工判定")
                .id_salt(("new_verdict", &eid))
                .default_open(!self.verdict_note.is_empty() || !self.verdict_selected_ev.is_empty())
                .show(right, |ui| -> Result<(), String> {
                    if !hyp_pool.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt("vd_hyp")
                                .selected_text(format!("假设 {}", hyp_pool[self.verdict_hyp_idx].seq))
                                .show_ui(ui, |ui| {
                                    for (i, h) in hyp_pool.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut self.verdict_hyp_idx,
                                            i,
                                            format!("假设 {} {}", h.seq, h.statement),
                                        );
                                    }
                                });
                            let kinds = [
                                (0, VerdictKind::Supports, "支持"),
                                (1, VerdictKind::Weakens, "削弱"),
                                (2, VerdictKind::Indistinct, "暂时无法区分"),
                            ];
                            egui::ComboBox::from_id_salt("vd_kind")
                                .selected_text(kinds[self.verdict_kind].2)
                                .show_ui(ui, |ui| {
                                    for (i, _, lbl) in kinds {
                                        ui.selectable_value(&mut self.verdict_kind, i, lbl);
                                    }
                                });
                        });
                    }
                    ui.small(format!(
                        "已勾选左侧证据 ({})：{}",
                        self.verdict_selected_ev.len(),
                        if self.verdict_selected_ev.is_empty() {
                            "请勾选用来作出判定的运行或具体评测".into()
                        } else {
                            self.verdict_selected_ev.iter()
                                .map(|id| evidence_label(db, id))
                                .collect::<Vec<_>>().join("、")
                        }
                    ));
                    ui.add(
                        egui::TextEdit::multiline(&mut self.verdict_note)
                            .hint_text("写出支撑此判定的具体推理与对比观察…")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(egui::TextEdit::singleline(&mut self.verdict_conditions).desired_width(f32::INFINITY).hint_text("适用的基线、切片和成立条件"));
                    let mut pins = Vec::new();
                    if let Some(hyp) = hyp_pool.get(self.verdict_hyp_idx) {
                        pins = rc_core::evidence::challenged_cards(db, Some(space_db), &hyp.id);
                        if !pins.is_empty() {
                            ui.collapsing("领域假设失效条件（选填）", |ui| {
                                ui.weak("仅在证据能说明这条假设失效时填写。留空只保存引用。");
                                for pin in &pins {
                                    ui.label(&pin.title);
                                    let key = (hyp.id.clone(), pin.card_id.clone());
                                    let scope = self.failure_scopes.entry(key).or_default();
                                    ui.add(egui::TextEdit::singleline(scope).hint_text("在哪些数据、版本或情形下失效").desired_width(f32::INFINITY));
                                }
                            });
                        }
                    }
                    let evidence = self.verdict_selected_ev.clone();
                    let reason = if hyp_pool.is_empty() { Some("请先关联本实验检验的假设") }
                        else if evidence.is_empty() { Some("请在左侧勾选至少一条运行或具体评测") }
                        else if self.verdict_note.trim().is_empty() { Some("请填写人工判定说明") } else { None };
                    if let Some(message) = reason { ui.weak(message); }
                    if ui.add_enabled(reason.is_none(), egui::Button::new("提交人工判定")).clicked() {
                        let hyp = &hyp_pool[self.verdict_hyp_idx];
                        for pin in &mut pins {
                            let key=(hyp.id.clone(),pin.card_id.clone());
                            pin.failure_conditions=self.failure_scopes.get(&key)
                                .map(|s|s.trim().to_owned()).filter(|s|!s.is_empty());
                        }
                        let vd = Verdict {
                            id: new_id(Kind::Verdict),
                            experiment_id: eid.clone(),
                            hypothesis_id: hyp.id.clone(),
                            verdict: match self.verdict_kind {
                                0 => VerdictKind::Supports,
                                1 => VerdictKind::Weakens,
                                _ => VerdictKind::Indistinct,
                            },
                            evidence,
                            conditions: self.verdict_conditions.trim().to_owned(),
                            note: self.verdict_note.trim().to_owned(),
                            author: Author::Human,
                            domain_pins: pins,
                            created_at: now_ms(),
                        };
                        let issues = rc_core::validate::verdict_issues(db, &vd);
                        if let Some(issue) = issues.iter().find(|i| i.level == rc_core::Level::Error) {
                            return Err(issue.to_string());
                        }
                        let vid = vd.id.clone();
                        submit(
                            db,
                            Command::new(db, "提交人工判定", vec![Change::put(db, vd)]),
                        )?;
                        self.selected_verdict = Some(vid);
                        self.verdict_note.clear(); self.verdict_conditions.clear();
                        self.failure_scopes.clear();
                        self.verdict_selected_ev.clear();
                    }
                    Ok(())
                })
                .body_returned.transpose()?;

            Ok(())
            }).inner
        })?;

        Ok(jump)
    }

    // ==================== 4. 结论 · 判据 · 五问 ====================

    pub fn show_claims(
        &mut self,
        ui: &mut Ui,
        submit: &mut Submit,
        db: &mut Db,
        space_db: &Db,
    ) -> Result<Option<JumpTarget>, String> {
        tabs(ui,&mut self.claim_tab,&["结论与判据","结论修订与决策时间线"]);
        if self.claim_tab==1 { return self.evolution.show(ui,submit,db); }
        let mut jump = None;
        let palette = Palette::from_ui(ui);

        ui.columns(2, |cols| -> Result<(), String> {
            let left = &mut cols[0];
            left.label(
                theme::text(
                    "研究结论 · 查看判定、评测、运行与版本",
                    theme::TITLE,
                )
                .strong(),
            );
            left.add_space(6.0);

            if left.button("＋ 新建结论并选择判定").clicked(){
                self.evolution.new_claim();
                self.claim_tab=1;
            }
            left.add_space(8.0);

            let mut claims: Vec<Claim> = db.claims.values().cloned().collect();
            claims.sort_by_key(|c| (self.selected_claim.as_ref()!=Some(&c.id),c.seq));

            egui::ScrollArea::vertical()
                .id_salt(("claims_scroll",&self.selected_claim))
                .auto_shrink([false, false])
                .show(left, |ui| {
                    for clm in &claims {
                        let sel = self.selected_claim.as_deref() == Some(clm.id.as_str());
                        let runs = claim_evidence_runs(db, clm);
                        Frame::new()
                            .fill(if sel { palette.flow_bg } else { palette.panel })
                            .stroke(Stroke::new(
                                if sel { 1.4 } else { 1.0 },
                                if sel { palette.flow } else { palette.line },
                            ))
                            .corner_radius(theme::CARD_RADIUS)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 20.0).max(160.0));
                                ui.horizontal_wrapped(|ui| {
                                    badge(
                                        ui,
                                        &format!("结论 {}", clm.seq),
                                        palette.flow,
                                        palette.flow_bg,
                                    );
                                    if ui
                                        .selectable_label(sel, RichText::new(&clm.statement).strong())
                                        .clicked()
                                    {
                                        self.selected_claim = Some(clm.id.clone());
                                    }
                                });
                                if ui.link("查看修订、反例与相关决策").clicked(){jump=Some(JumpTarget::Revision(clm.id.clone()));}
                                if !clm.scope.is_empty() {
                                    ui.label(
                                        RichText::new(format!("适用范围：{}", clm.scope))
                                            .size(theme::META)
                                            .color(palette.muted),
                                    );
                                }
                                ui.small(format!(
                                    "引用 {} 条人工判定 · 反查去重 运行 {} 个",
                                    clm.verdict_ids.len(),
                                    runs.len()
                                ));
                                ui.separator();
                                ui.strong("反向证据链追踪：");
                                for vid in &clm.verdict_ids {
                                    if let Some(v) = db.verdicts.get(vid) {
                                        ui.horizontal_wrapped(|ui| {
                                            badge(
                                                ui,
                                                v.verdict.label(),
                                                palette.flow,
                                                palette.flow_bg,
                                            );
                                            if id_pill(ui, &v.id).clicked() {
                                                jump = Some(JumpTarget::Verdict(v.id.clone()));
                                            }
                                            if let Some(exp) = db.experiments.get(&v.experiment_id) {
                                                if id_pill(
                                                    ui,
                                                    &format!("实验 {} {}", exp.seq, exp.title),
                                                )
                                                .clicked()
                                                {
                                                    jump =
                                                        Some(JumpTarget::Experiment(exp.id.clone()));
                                                }
                                            }
                                        });
                                        if !v.note.is_empty() {
                                            ui.small(format!("  判定说明：{}", v.note));
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.small("  原始证据：");
                                            for ev in &v.evidence {
                                                if let Some(cmp) = db.comparisons.get(ev) {
                                                    if id_pill(ui,&cmp.title).clicked(){jump=Some(JumpTarget::Comparison(ev.clone()));}
                                                } else if let Some(o)=db.observations.get(ev) {
                                                    if ui.link(&o.text).clicked(){jump=Some(JumpTarget::Observation(ev.clone()));}
                                                } else if let Some((run, er)) = db.find_eval(ev) {
                                                    let lbl = format!(
                                                        "{} ({}: {:.2} · {})",
                                                        er.eval_id, er.metric, er.value, run.id
                                                    );
                                                    if id_pill(ui, &lbl).clicked() {
                                                        jump = Some(JumpTarget::RunEval {
                                                            run_id: run.id.clone(),
                                                            eval_id: Some(er.eval_id.clone()),
                                                        });
                                                    }
                                                } else if let Some(run) = db.runs.get(ev) {
                                                    if id_pill(ui, &format!("运行 {}", run.id))
                                                        .clicked()
                                                    {
                                                        jump = Some(JumpTarget::RunEval {
                                                            run_id: run.id.clone(),
                                                            eval_id: None,
                                                        });
                                                    }
                                                }
                                            }
                                        });
                                        for pin in &v.domain_pins {
                                            if let Some(scope) = &pin.failure_conditions {
                                                ui.label(format!("{} 的失效条件 · {scope}", pin.title));
                                            }
                                            let latest_note = space_db
                                                .cards
                                                .get(&pin.card_id)
                                                .map(|c| {
                                                    if c.rev > pin.rev {
                                                        format!("（空间已更新至 r{}）", c.rev)
                                                    } else {
                                                        "（与空间现版一致）".into()
                                                    }
                                                })
                                                .unwrap_or_else(|| {
                                                    "（离线独立模式·来自项目内嵌摘录）".into()
                                                });
                                            ui.label(
                                                RichText::new(format!(
                                                    "  [摘录] 领域卡 {} r{}{}：{}",
                                                    pin.title, pin.rev, latest_note, pin.excerpt
                                                ))
                                                .size(theme::META)
                                                .color(palette.flow),
                                            );
                                        }
                                        ui.add_space(4.0);
                                    }
                                }
                            });
                        ui.add_space(8.0);
                    }
                });

            // 右栏：三层研究判据（Criterion）+ 五问自检（ContributionDoc）
            let right = &mut cols[1];
            egui::ScrollArea::vertical()
                .id_salt("crit_contrib_scroll")
                .auto_shrink([false, false])
                .show(right, |ui| -> Result<(), String> {
                    ui.label(
                        theme::text("研究判据（现象层 / 数学关系层 / 抽象表述层）", theme::TITLE)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    let crits: Vec<Criterion> = db.criteria.values().cloned().collect();
                    let mut save_crit_edit: Option<(Criterion, String)> = None;
                    for c in &crits {
                        Frame::new()
                            .fill(palette.panel)
                            .stroke(Stroke::new(1.0, palette.line))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 16.0).max(140.0));
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(&c.title);
                                    ui.weak(&c.id);
                                    if self.edit_crit_id.as_deref() != Some(c.id.as_str())
                                        && ui.small_button("编辑公式").clicked()
                                    {
                                        self.edit_crit_id = Some(c.id.clone());
                                        self.edit_crit_math = c.math_layer.clone();
                                    }
                                });
                                if !c.phenomenon_layer.is_empty() {
                                    ui.small(format!("现象层：{}", c.phenomenon_layer));
                                }
                                if self.edit_crit_id.as_deref() == Some(c.id.as_str()) {
                                    ui.small("数学关系层（直接输入 LaTeX 表达式，如 \\frac{1}{N}\\sum_{i=1}^{N} x_i）：");
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.edit_crit_math)
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY),
                                    );
                                    if !self.edit_crit_math.trim().is_empty() {
                                        crate::math::show_math_preview(
                                            ui,
                                            &self.edit_crit_math,
                                            theme::TITLE,
                                            true,
                                        );
                                    }
                                    ui.horizontal(|ui| {
                                        if ui.small_button("保存公式（未写完也可保存）").clicked() {
                                            save_crit_edit =
                                                Some((c.clone(), self.edit_crit_math.clone()));
                                        }
                                        if ui.small_button("取消").clicked() {
                                            self.edit_crit_id = None;
                                        }
                                    });
                                } else if !c.math_layer.is_empty() {
                                    ui.small("数学关系层：");
                                    if crate::math::contains_math(&c.math_layer)
                                        || c.math_layer.contains('_')
                                        || c.math_layer.contains('^')
                                    {
                                        crate::math::show_math_preview(
                                            ui,
                                            &c.math_layer,
                                            theme::TITLE,
                                            true,
                                        );
                                    }
                                    ui.label(
                                        RichText::new(&c.math_layer)
                                            .monospace()
                                            .size(theme::CAPTION)
                                            .color(palette.muted),
                                    );
                                }
                                if !c.abstract_layer.is_empty() {
                                    ui.small(format!("抽象层：{}", c.abstract_layer));
                                }
                                if !c.applicable_conditions.is_empty() {
                                    ui.weak(format!("适用条件：{}", c.applicable_conditions));
                                }
                            });
                        ui.add_space(4.0);
                    }
                    if let Some((mut updated, new_math)) = save_crit_edit {
                        updated.math_layer = new_math;
                        submit(
                            db,
                            Command::new(db, "更新判据数学表达式", vec![Change::put(db, updated)]),
                        )?;
                        self.edit_crit_id = None;
                    }
                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.line))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(8)
                        .show(ui, |ui| -> Result<(), String> {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_crit_title)
                                    .hint_text("新判据标题")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_crit_phen)
                                    .hint_text("现象层描述")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_crit_math)
                                    .hint_text("数学关系层（直接写 LaTeX，如 \\frac{1}{N}\\sum_{i=1}^{N} x_i）")
                                    .desired_width(f32::INFINITY),
                            );
                            if !self.new_crit_math.trim().is_empty() {
                                crate::math::show_math_preview(
                                    ui,
                                    &self.new_crit_math,
                                    theme::TITLE,
                                    true,
                                );
                            }
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_crit_abs)
                                    .hint_text("抽象表述层（可选）")
                                    .desired_width(f32::INFINITY),
                            );
                            if ui.small_button("＋ 新增三层判据").clicked()
                                && !self.new_crit_title.trim().is_empty()
                            {
                                let cr = Criterion {
                                    id: new_id(Kind::Criterion),
                                    title: self.new_crit_title.trim().to_owned(),
                                    phenomenon_layer: self.new_crit_phen.trim().to_owned(),
                                    math_layer: self.new_crit_math.trim().to_owned(),
                                    abstract_layer: self.new_crit_abs.trim().to_owned(),
                                    variables: String::new(),
                                    applicable_conditions: String::new(),
                                    design_implication: String::new(),
                                    failure_prediction: String::new(),
                                    source_block_id: None,
                                    created_at: now_ms(),
                                };
                                submit(
                                    db,
                                    Command::new(db, "新增研究判据", vec![Change::put(db, cr)]),
                                )?;
                                self.new_crit_title.clear();
                                self.new_crit_phen.clear();
                                self.new_crit_math.clear();
                                self.new_crit_abs.clear();
                            }
                            Ok(())
                        })
                        .inner?;

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(theme::text("用五个问题自检研究贡献", theme::TITLE).strong());
                    ui.add_space(4.0);

                    if self.contrib_draft.is_none() {
                        self.contrib_draft = Some(db.contribution_doc.clone());
                    }
                    if let Some(draft) = &mut self.contrib_draft {
                        for (idx, q) in FIVE_QUESTIONS.iter().enumerate() {
                            ui.small(RichText::new(*q).strong());
                            ui.add(
                                egui::TextEdit::multiline(&mut draft.answers[idx].text)
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(4.0);
                        }
                        if ui.button("保存五问自检").clicked() {
                            let after = draft.clone();
                            let cmd = Command::new(
                                db,
                                "更新五问自检",
                                vec![Change::ContributionDoc {
                                    before: db.contribution_doc.clone(),
                                    after: after.clone(),
                                }],
                            );
                            submit(db, cmd)?;
                        }
                    }
                    Ok(())
                })
                .inner?;

            Ok(())
        })?;

        Ok(jump)
    }
}


fn tabs(ui:&mut Ui,current:&mut usize,labels:&[&str]){
    ui.horizontal(|ui|{
        crate::theme::segmented_bar(ui,|ui|{
            for (i,label) in labels.iter().enumerate(){
                if crate::theme::segment(ui,*current==i,*label).clicked(){*current=i;}
            }
        });
    });
    ui.add_space(6.0);
}

fn hypothesis_command(
    db: &Db, space: &Db, h: Hypothesis, links: rc_core::LinkSet, challenged: &str,
) -> Result<Command, String> {
    let mut cmd = Command::new(db, "针对现象提出成因假设", vec![
        Change::put(db, h.clone()),
        Change::Links { before: db.links.clone(), after: links },
    ]);
    if !challenged.is_empty() {
        let project = db.project.as_ref().ok_or("请打开项目")?;
        let card = space.cards.get(challenged).ok_or("引用的空间卡已不存在，请重新选择")?;
        let mut after = space.links.clone();
        let source = format!("{}/{}", project.id, h.id);
        let link = Link::new(source, Role::Challenges, challenged).with_target_rev(card.rev);
        after.insert_checked(link, rc_core::Layer::Space).map_err(|e| e.to_string())?;
        cmd = cmd.with_space_change(Change::Links { before: space.links.clone(), after });
    }
    Ok(cmd)
}

#[cfg(test)]
mod workflow_tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};

    #[test]
    fn shared_card_challenge_changes_both_layers_as_one_undoable_action() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "测试").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let (mut shared, _) = space.load().unwrap();
        let mut h = db.hypotheses["h_cause_boundary"].clone();
        h.id = "h_new_explanation".into();
        h.seq = 99;
        let mut links = db.links.clone();
        links.insert(Link::new(&h.id, Role::Explains, "phen_own")).unwrap();
        let card = "card_dom_assump_1";
        let qid = format!("{}/{}", db.project.as_ref().unwrap().id, h.id);
        let cmd = hypothesis_command(&db, &shared, h.clone(), links, card).unwrap();
        let mut history = crate::history::History::default();
        history.submit_with_space(&store, &mut db, cmd, Some((&space, &mut shared))).unwrap();
        for redo in [None, Some(false), Some(true)] {
            if let Some(redo) = redo {
                history.step_with_space(redo, &store, &mut db, Some((&space, &mut shared))).unwrap();
            }
            let (project, issues) = store.load().unwrap();
            let (outer, _) = space.load().unwrap();
            let present = redo != Some(false);
            assert!(issues.is_empty());
            assert_eq!(project.hypotheses.contains_key(&h.id), present);
            assert!(project.links.targets(&h.id, Role::Challenges).next().is_none());
            let link = outer.links.find(&qid, Role::Challenges, card);
            assert_eq!(link.and_then(|l| l.target_rev), present.then_some(outer.cards[card].rev));
            assert!(rc_core::validate::validate(&project).is_empty());
            assert!(rc_core::validate::validate(&outer).is_empty());
        }
    }

    #[test]
    fn tree_focus_scopes_experiment_results_drafts_and_shared_run_conditions() {
        let tmp = tempfile::tempdir().unwrap();
        let (space, shared) = Store::init_space(tmp.path(), "实验关联").unwrap();
        let (store, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let mut unlinked = db.runs["run_a0"].clone();
        unlinked.id = "run_standalone".into();
        unlinked.evals.clear();
        db.put(unlinked);
        let mut state = ResearchState::default();
        state.new_exp_title = "正在设计其他实验".into();
        let ctx = Context::default();
        let mut render = |state: &mut ResearchState| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1450., 920.))),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                state.show_experiments(ui, &store, &mut |_, _| panic!("只读查看"), &mut db, &shared).unwrap();
            });
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect::<Vec<_>>().join(" ")
        };
        let scope = Some("exp_distinguish");
        state.restrict_to(scope, None);
        let text = render(&mut state);
        assert!(text.contains("查看本实验结果") && text.contains("新建比较"));
        assert!(!text.contains("切换实验") && !text.contains("外部运行目录"));
        state.exp_tab = 1;
        state.comparisons.focus("cmp_full");
        let text = render(&mut state);
        assert_eq!(state.comparisons.selected.as_deref(), Some("cmp_budget"));
        assert!(!text.contains("完整方案相比") && !text.contains("全项目"));
        state.comparisons.open_draft_for(Some("exp_distinguish".into()));
        state.restrict_to(scope, None);
        let text = render(&mut state);
        assert!(text.contains("比较目的") && !text.contains("不限实验"));
        assert_eq!(state.exp_tab, 1);
        assert!(state.comparisons.selected.is_none());

        state.exp_tab = 2;
        state.restrict_to(scope, Some("run_a0"));
        let text = render(&mut state);
        assert_eq!(state.context.selected, "run_a0");
        assert!(text.contains("训练与推理条件") && !text.contains("从数据查运行"));
        state.restrict_to(scope, Some("run_a2"));
        assert!(render(&mut state).contains("解除关联"));
        state.restrict_to(None, Some("run_standalone"));
        let text = render(&mut state);
        assert!(text.contains("尚未关联实验") && !text.contains("实验与判定"));
        assert_eq!(state.context.selected, "run_standalone");
        state.restrict_to(None, None);
        state.exp_tab = 0;
        assert!(render(&mut state).contains("切换实验"));
        assert_eq!(state.new_exp_title, "正在设计其他实验");
    }

    #[test]
    fn project_tree_experiment_groups_roles_and_keeps_unrun_versions_separate() {
        let temp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(temp.path(), "测试").unwrap();
        let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
        let eid = "exp_scope_test";
        let a = db.runs["run_a0"].version_id.clone();
        let b = db.runs["run_a1"].version_id.clone();
        db.links.insert(Link::uses(eid, "run_a0", RunRole::Control)).unwrap();
        db.links.insert(Link::new(eid, Role::Plans, &a)).unwrap();
        db.links.insert(Link::new(eid, Role::Plans, &b)).unwrap();
        assert_eq!(version_rows(&db, eid), [(a.clone(), "用作对照", 1), (b.clone(), "仅计划", 0)]);
        db.links.insert(Link::uses(eid, "run_a1", RunRole::Treatment)).unwrap();
        assert_eq!(version_rows(&db, eid), [(a, "用作对照", 1), (b, "本次测试", 1)]);
        let mut state = ResearchState::default();
        state.focus_experiment(eid);
        state.open_relations(eid);
        state.selected_run = Some("run_a1".to_owned());
        state.open_new_experiment();
        assert!(state.new_exp_open);
        state.focus_experiment("another");
        assert!(!state.new_exp_open);
        assert!(state.selected_run.is_none());
    }

    #[test]
    fn following_a_run_selects_an_experiment_that_contains_it() {
        let (space, _) = Store::init_space(rc_core::testutil::tmpdir("run-navigation"), "space").unwrap();
        let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
        let experiment = db.experiments.values().find(|e| db.links.runs_of(&e.id).next().is_some()).unwrap();
        let (run, _) = db.links.runs_of(&experiment.id).next().unwrap();
        let mut state = ResearchState::default();
        state.focus_experiment("other");
        assert!(state.focus_run_eval(&db, run, None));
        assert!(db.links.find(state.selected_experiment.as_deref().unwrap(), Role::Uses, run).is_some());
        state.focus_experiment(&experiment.id);
        assert!(state.focus_run_eval(&db, run, Some("eval-selected")));
        assert_eq!(state.selected_experiment.as_ref(), Some(&experiment.id));
        assert_eq!(state.selected_eval.as_deref(), Some("eval-selected"));
        assert!(!state.focus_run_eval(&db, "unassigned", None));
    }

    #[test]
    fn submit_button_refuses_empty_or_foreign_evidence_and_accepts_local_evidence() {
        let (space,space_db)=Store::init_space(rc_core::testutil::tmpdir("verdict-button"),"space").unwrap();
        let (store, demo)=rc_core::workspace::create_demo(&space).unwrap();
        let original=demo.verdicts.values().find(|v|v.evidence.iter().any(|e|demo.find_eval(e).is_some())).unwrap();
        let eid=&original.experiment_id;
        let good=original.evidence.iter().find(|e|demo.find_eval(e).is_some()).unwrap();
        let foreign=demo.runs.values().find(|r|demo.links.find(eid,Role::Uses,&r.id).is_none() && !r.evals.is_empty()).unwrap().evals[0].eval_id.clone();
        for (selection, clear_runs, expected) in [(vec![],true,false),(vec![],false,false),(vec![foreign.clone()],false,false),(vec![good.clone()],false,true)] {
            let mut db=demo.clone();
            db.verdicts.clear();
            if clear_runs {
                let linked: Vec<_>=db.links.runs_of(eid).map(|(id,_)|id.clone()).collect();
                for id in linked { db.links.remove(eid,Role::Uses,&id); }
            }
            let expects_error = !clear_runs && !expected && !selection.is_empty();
            let mut state=ResearchState { selected_experiment:Some(eid.clone()), draft_experiment:Some(eid.clone()),
                verdict_note:"人工对照结果".into(), verdict_selected_ev:selection, ..Default::default() };
            let ctx=Context::default();
            let mut saved=0;
            let mut surfaced_error=false;
            let mut frame=|events:Vec<Event>| {
                let mut out=ctx.run_ui(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(1600.,1100.))),events,..Default::default()},|ui| {
                    if state.show_experiments(ui,&store,&mut |_,_|{saved+=1;Ok(())},&mut db,&space_db).is_err() {surfaced_error=true;}
                });
                out.textures_delta.clear();
                out.shapes.into_iter().find_map(|shape| match shape.shape {
                    Shape::Text(t) if t.galley.text()=="提交人工判定" => Some(t.visual_bounding_rect().center()), _=>None
                })
            };
            frame(vec![]);
            let pos=frame(vec![]).expect("判定按钮可见");
            frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true,false] {
                frame(vec![Event::PointerButton { pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::default() }]);
            }
            assert_eq!(saved,usize::from(expected));
            assert_eq!(surfaced_error,expects_error);
        }
    }
}
