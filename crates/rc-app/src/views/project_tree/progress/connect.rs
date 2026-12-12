//! Explicit verbs avoid guessing whether an experiment is a cause, replication or follow-up.
use super::*;
use crate::history::{Change, Command};
use rc_core::{Kind, Layer, Link};
const PAIRS: &[(Role, &str)] = &[
    (Role::BasedOn, "方案依据了哪条成因假设"),
    (Role::Concerns, "方案假设检验哪个方案"),
    (Role::TriggeredBy, "什么促成了这次实验"),
    (Role::Replicates, "这次实验复现了哪项实验"),
    (Role::Extends, "这次实验延续了哪项实验"),
    (Role::Retests, "计划复测哪个现象"),
    (Role::Anticipates, "预测针对哪个现象"),
    (Role::OnSlice, "适用哪个切片"),
    (Role::ObservedAt, "在哪个组件看到这个现象"),
    (Role::Cites, "这篇论文引用了哪篇论文"),
    (Role::ComparesWith, "这篇论文和哪篇工作比较"),
    (Role::ImprovesOn, "这篇论文改进了哪篇工作"),
    (Role::Introduces, "这篇论文提出了什么问题"),
    (Role::Inspires, "这篇论文启发了哪个方案"),
];
fn accepts(role: Role, k: Kind) -> bool {
    if role == Role::Concerns {
        k == Kind::Hypothesis
    } else {
        role.from_kinds().contains(&k)
    }
}
pub(super) fn supported(k: Kind) -> bool {
    PAIRS.iter().any(|(r, _)| accepts(*r, k))
}
pub(super) struct Editor {
    role: Role,
    from: Id,
    to: Id,
    pub(super) error: String,
    query: String,
}
impl Editor {
    pub(super) fn new(source: Option<(&str, Kind)>) -> Self {
        let role = PAIRS
            .iter()
            .find(|(r, _)| source.is_none_or(|(_, k)| accepts(*r, k)))
            .unwrap()
            .0;
        Self {
            role,
            from: source.map_or(String::new(), |(s, _)| s.into()),
            to: String::new(),
            error: String::new(),
            query: String::new(),
        }
    }
    fn make(&self, db: &Db, space: &Db) -> Result<(bool, Command), String> {
        let shared = self.role.allowed_in(Layer::Space);
        let owner = if shared { space } else { db };
        let mut to = self.to.clone();
        if shared {
            if !space.papers.contains_key(&self.from) {
                return Err("找不到来源论文".into());
            }
            if !space.papers.contains_key(&to) {
                if !db.contains(&to) {
                    return Err("找不到项目卡片".into());
                }
                to = format!("{}/{}", db.project.as_ref().ok_or("请选择项目")?.id, to);
            }
        } else if !db.contains(&self.from) || !db.contains(&to) {
            return Err("请确认两张卡片仍然存在".into());
        }
        let mut l = Link::new(&self.from, self.role, to);
        if self.role == Role::OnSlice {
            l.target_rev = db.slices.get(&self.to).map(|s| s.version);
        }
        rc_core::research::check_link(owner, &l)?;
        let mut after = owner.links.clone();
        if !after
            .insert_checked(l, owner.layer())
            .map_err(|e| e.to_string())?
        {
            return Err("这两张卡片已有这条联系".into());
        }
        Ok((
            shared,
            Command::new(
                owner,
                "关联卡片",
                vec![Change::Links {
                    before: owner.links.clone(),
                    after,
                }],
            ),
        ))
    }
    pub(super) fn show(
        &mut self,
        ui: &Ui,
        db: &Db,
        space: &Db,
        g: &CardLibrary,
    ) -> Option<Result<Option<(bool, Command)>, String>> {
        let mut result = None;
        let resp =
            theme::modal(ui.ctx(), ui.scope_id().with("connect_research")).show(ui.ctx(), |ui| {
                theme::dialog_body(ui, 535.);
                ui.heading("关联已有卡片");
                ui.add_space(8.);
                let role = self.role;
                ComboBox::from_id_salt("action")
                    .width(ui.available_width())
                    .selected_text(PAIRS.iter().find(|(r, _)| *r == role).unwrap().1)
                    .show_ui(ui, |ui| {
                        for (r, caption) in PAIRS {
                            ui.selectable_value(&mut self.role, *r, *caption);
                        }
                    });
                if self.role != role {
                    if g.nodes
                        .get(&self.from)
                        .is_none_or(|n| !accepts(self.role, n.kind))
                    {
                        self.from.clear();
                    }
                    self.to.clear();
                    self.error.clear();
                    self.query.clear();
                }
                let r = self.role;
                let sources: Vec<_> =
                    g.ordered()
                        .into_iter()
                        .filter(|i| {
                            accepts(r, g.nodes[*i].kind)
                                && (r != Role::Concerns
                                    || db.hypotheses.get(*i).is_some_and(|h| {
                                        h.kind == rc_core::HypothesisKind::Solution
                                    }))
                        })
                        .collect();
                if !sources.contains(&&self.from) {
                    self.from.clear();
                }
                ui.label("来源卡片");
                ComboBox::from_id_salt("from")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(if self.from.is_empty() {
                        "选择一张卡片"
                    } else {
                        name(g, &self.from)
                    })
                    .show_ui(ui, |ui| {
                        ui.set_max_width(490.);
                        for id in &sources {
                            if ui
                                .selectable_value(
                                    &mut self.from,
                                    (*id).clone(),
                                    format!("{} · {}", g.nodes[*id].label, name(g, id)),
                                )
                                .changed()
                            {
                                self.to.clear();
                                self.error.clear();
                            }
                        }
                    });
                if sources.is_empty() {
                    ui.weak("还没有该类型的来源，请先建立卡片。");
                }
                if !self.from.is_empty() {
                    ui.add_space(5.);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text("搜索目标卡片")
                            .desired_width(f32::INFINITY),
                    );
                    let q = self.query.trim().to_lowercase();
                    let choices: Vec<_> = g
                        .ordered()
                        .into_iter()
                        .filter(|i| {
                            let n = &g.nodes[*i];
                            if i.as_str() == self.from
                                || !r.to_kinds().contains(&n.kind)
                                || (r == Role::Concerns && n.kind != Kind::Solution)
                                || !n.title.to_lowercase().contains(&q)
                            {
                                return false;
                            }
                            if matches!(r, Role::BasedOn | Role::ObservedAt) {
                                return rc_core::research::check_link(
                                    db,
                                    &Link::new(&self.from, r, *i),
                                )
                                .is_ok();
                            }
                            true
                        })
                        .collect();
                    ScrollArea::vertical()
                        .max_height(theme::dialog_height(ui.ctx(), 320.).min(280.))
                        .show(ui, |ui| {
                            if choices.is_empty() {
                                ui.weak(if r == Role::ObservedAt {
                                    "请先为观察关联能够定位到同一版本的实测，再选择该版的组件。"
                                } else {
                                    "没有符合条件的目标卡片"
                                });
                            }
                            for id in choices {
                                let n = &g.nodes[id];
                                let title = if let Some(s) = db.slices.get(id) {
                                    format!("{} · 第 {} 版", s.name, s.version)
                                } else {
                                    n.title.clone()
                                };
                                if ui
                                    .selectable_value(
                                        &mut self.to,
                                        id.clone(),
                                        format!("{}   {}", n.label, title),
                                    )
                                    .changed()
                                {
                                    self.error.clear();
                                }
                            }
                        });
                }
                if !self.error.is_empty() {
                    ui.colored_label(Palette::from_ui(ui).warn, &self.error);
                }
                if let Some(yes) = theme::dialog_actions(
                    ui,
                    "保存联系",
                    !self.to.is_empty() && !self.from.is_empty(),
                    false,
                ) {
                    result = Some(if yes {
                        self.make(db, space).map(Some)
                    } else {
                        Ok(None)
                    });
                }
            });
        if resp.should_close() && result.is_none() {
            result = Some(Ok(None))
        }
        result
    }
}
