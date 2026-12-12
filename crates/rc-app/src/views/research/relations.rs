//! Manual links at the experiment. Versions and runs retain separate roles.
use super::{
    badge, version_name, Change, Command, Db, Id, JumpTarget, Link, Palette, Role, RunRole, Submit,
    Ui,
};
use crate::views::experiment_scope::components;
use rc_core::{CardRole, Layer, ModelKind};

const GROUPS: [(Role, &str); 7] = [
    (Role::Addresses, "回应问题"),
    (Role::Tests, "检验假设"),
    (Role::Retests, "复测现象"),
    (Role::Measures, "测量能力"),
    (Role::Investigates, "关注组件"),
    (Role::Plans, "计划版本"),
    (Role::Uses, "实际运行"),
];

#[derive(Default)]
pub(super) struct Relations {
    experiment: Id,
    open: bool,
    reveal: bool,
    category: Option<Role>,
    query: String,
    run_role: Option<RunRole>,
}

type Entry = (Id, String, JumpTarget);
fn entries(db: &Db, eid: &str, role: Role) -> Vec<Entry> {
    match role {
        Role::Addresses => db
            .questions
            .values()
            .map(|q| {
                (
                    q.id.clone(),
                    q.title.clone(),
                    JumpTarget::Question(q.id.clone()),
                )
            })
            .collect(),
        Role::Tests => db
            .hypotheses
            .values()
            .map(|h| {
                (
                    h.id.clone(),
                    format!("假设 {} · {}", h.seq, h.statement),
                    JumpTarget::Hypothesis(h.id.clone()),
                )
            })
            .collect(),
        Role::Retests => db
            .phenomena
            .values()
            .map(|p| {
                (
                    p.id.clone(),
                    p.title.clone(),
                    JumpTarget::Phenomenon(p.id.clone()),
                )
            })
            .collect(),
        Role::Measures => {
            let ideal = db.model_of_kind(ModelKind::Ideal).map(|m| m.id.as_str());
            db.cards
                .values()
                .filter(|c| {
                    Some(c.model_id.as_str()) == ideal
                        && c.parent_id.is_some()
                        && matches!(c.role, Some(CardRole::Capability) | None)
                })
                .map(|c| {
                    (
                        c.id.clone(),
                        c.title.clone(),
                        JumpTarget::CapabilityDiagnostics(c.id.clone()),
                    )
                })
                .collect()
        }
        Role::Investigates => components(db, eid),
        Role::Plans => db
            .versions
            .values()
            .filter(|v| !crate::views::evaluation_tools::is_tool(db, &v.id))
            .filter_map(|v| {
                let baseline = rc_core::derive::baseline_of_version(db, &v.id)?;
                Some((
                    v.id.clone(),
                    version_name(db, &v.id),
                    JumpTarget::BaselineComponent {
                        baseline_id: baseline.id.clone(),
                        version_id: v.id.clone(),
                        lineage_id: None,
                    },
                ))
            })
            .collect(),
        Role::Uses => db
            .runs
            .values()
            .map(|r| {
                let group = match db
                    .links
                    .find(eid, Role::Uses, &r.id)
                    .and_then(|l| l.run_role)
                {
                    Some(RunRole::Control) => "用作对照 · ",
                    Some(RunRole::Treatment) => "本次测试 · ",
                    Some(RunRole::Reference) => "仅供参考 · ",
                    None => "",
                };
                (
                    r.id.clone(),
                    format!("{group}{} · {}", crate::views::experiment_scope::run_summary(db, r),
                        crate::views::experiment_scope::seed_label(r)),
                    JumpTarget::RunContext(r.id.clone()),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn question_components(db: &Db, eid: &str) -> Vec<Entry> {
    let affected: std::collections::BTreeSet<_> = db
        .links
        .targets(eid, Role::Addresses)
        .flat_map(|qid| db.links.targets(qid, Role::Concerns))
        .cloned()
        .collect();
    if affected.is_empty() {
        return Vec::new();
    }
    components(db, eid)
        .into_iter()
        .filter(|(id, _, _)| affected.contains(id))
        .collect()
}

fn locked(db: &Db, eid: &str, role: Role, to: &str) -> Option<&'static str> {
    if role == Role::Tests
        && db
            .verdicts
            .values()
            .any(|v| v.experiment_id == eid && v.hypothesis_id == to)
    {
        return Some("已有判定依赖这项假设，不能解除");
    }
    if role == Role::Uses {
        let cites = |id: &str| id == to || db.find_eval(id).is_some_and(|(run, _)| run.id == to);
        if db
            .comparisons
            .values()
            .any(|c| c.experiment_id.as_deref() == Some(eid) && c.eval_ids().any(|id| cites(id)))
        {
            return Some("本实验的比较依赖这次运行，不能解除");
        }
        if db.verdicts.values().any(|v| {
            v.experiment_id == eid
                && v.evidence.iter().any(|id| {
                    cites(id)
                        || db
                            .comparisons
                            .get(id)
                            .is_some_and(|c| c.eval_ids().any(|ev| cites(ev)))
                })
        }) {
            return Some("已有判定依赖这次运行，不能解除");
        }
    }
    None
}

fn change(db: &mut Db, submit: &mut Submit, link: Link, adding: bool) -> Result<(), String> {
    let mut after = db.links.clone();
    let label = if adding {
        if !after
            .insert_checked(link, Layer::Project)
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        "添加实验关联"
    } else {
        if let Some(reason) = locked(db, &link.from, link.role, &link.to) {
            return Err(reason.into());
        }
        if after.remove(&link.from, link.role, &link.to).is_none() {
            return Ok(());
        }
        "解除实验关联"
    };
    submit(
        db,
        Command::new(
            db,
            label,
            vec![Change::Links {
                before: db.links.clone(),
                after,
            }],
        ),
    )
}

impl Relations {
    pub(super) fn open_for(&mut self, eid: &str) {
        *self = Self {
            experiment: eid.into(),
            open: true,
            reveal: true,
            ..Self::default()
        };
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        db: &mut Db,
        submit: &mut Submit,
        eid: &str,
        jump: &mut Option<JumpTarget>,
    ) -> Result<(), String> {
        if self.experiment != eid {
            *self = Self {
                experiment: eid.into(),
                ..Default::default()
            };
        }
        let palette = Palette::from_ui(ui);
        ui.horizontal_wrapped(|ui| {
            let header = ui.strong("实验关联");
            if self.reveal {
                header.scroll_to_me(Some(egui::Align::Min));
                self.reveal = false;
            }
            if ui
                .button(if self.open {
                    "收起关联编辑"
                } else {
                    "＋ 关联"
                })
                .clicked()
            {
                self.open = !self.open;
            }
        });
        if self.open {
            self.editor(ui, db, submit, eid, jump)?;
        }
        let mut any = false;
        for (role, label) in GROUPS {
            if matches!(role, Role::Uses | Role::Plans)
                || db.links.targets(eid, role).next().is_none()
            {
                continue;
            }
            let candidates = entries(db, eid, role);
            for target in db.links.targets(eid, role) {
                any = true;
                ui.horizontal_wrapped(|ui| {
                    badge(ui, label, palette.muted, palette.bg);
                    if let Some((_, name, dest)) = candidates.iter().find(|(id, _, _)| id == target)
                    {
                        if ui.link(name).clicked() {
                            *jump = Some(dest.clone());
                        }
                    } else {
                        ui.weak("来源暂不可用").on_hover_text(target);
                    }
                });
            }
        }
        let indirect = question_components(db, eid);
        if !indirect.is_empty() {
            any = true;
            ui.small("问题涉及的组件 · 间接线索");
            for (_, label, dest) in indirect {
                if ui
                    .link(label)
                    .on_hover_text("沿实验回应的问题找到的组件，不代表实验已经验证")
                    .clicked()
                {
                    *jump = Some(dest);
                }
            }
        }
        if !self.open && !any {
            ui.weak("可关联问题、假设、现象、能力、组件、计划版本和运行。");
        }
        Ok(())
    }

    fn editor(
        &mut self,
        ui: &mut Ui,
        db: &mut Db,
        submit: &mut Submit,
        eid: &str,
        jump: &mut Option<JumpTarget>,
    ) -> Result<(), String> {
        let mut pending = None;
        ui.add_space(4.);
        let mut category = self.category.unwrap_or_else(|| {
            if db.links.runs_of(eid).next().is_some() {
                Role::Uses
            } else {
                Role::Plans
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (role, label) in GROUPS {
                let count = db.links.targets(eid, role).count();
                let text = if count > 0 {
                    format!("{label} {count}")
                } else {
                    label.to_owned()
                };
                if ui.selectable_value(&mut category, role, text).changed() {
                    self.query.clear();
                    self.run_role = None;
                }
            }
        });
        self.category = Some(category);
        if category == Role::Uses {
            let roles = [
                (RunRole::Control, "用作对照"),
                (RunRole::Treatment, "本次测试"),
                (RunRole::Reference, "仅供参考"),
            ];
            ui.horizontal_wrapped(|ui| {
                ui.label("添加为");
                for (role, label) in roles {
                    ui.selectable_value(&mut self.run_role, Some(role), label);
                }
            });
            if let Some((_, label)) = roles.into_iter().find(|(r, _)| Some(*r) == self.run_role) {
                ui.small(format!("已选「{label}」，点击「关联」添加这次运行。"));
            } else {
                ui.small("先选择运行用途，再点击「关联」。");
            }
        } else if category == Role::Investigates {
            ui.small("同源组件只关联一次。关注组件不代表已运行或验证。");
        } else if category == Role::Plans {
            ui.small("计划与实测分开记录。要纳入已完成的实验结果，请关联实际运行。");
        }
        ui.small("关联或解除后立即保存，可撤销。");
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("搜索名称或版本")
                .desired_width(ui.available_width()),
        );
        let q = self.query.trim().to_lowercase();
        let mut options = entries(db, eid, category);
        for id in db.links.targets(eid, category) {
            if !options.iter().any(|(key, _, _)| key == id) {
                options.push((
                    id.clone(),
                    "来源暂不可用".into(),
                    JumpTarget::Experiment(eid.into()),
                ));
            }
        }
        options.sort_by_key(|(id, _, _)| db.links.find(eid, category, id).is_none());
        egui::ScrollArea::vertical()
            .id_salt(("exp_associate", eid, category, &q))
            .max_height(208.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut found = false;
                for (id, name, dest) in options {
                    if !q.is_empty()
                        && !name.to_lowercase().contains(&q)
                        && !id.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    found = true;
                    ui.horizontal_wrapped(|ui| {
                        if let Some(link) = db.links.find(eid, category, &id) {
                            let reason = locked(db, eid, category, &id);
                            if ui
                                .add_enabled(reason.is_none(), egui::Button::new("解除").small())
                                .on_hover_text("只解除联系，保留原记录，可撤销")
                                .on_disabled_hover_text(reason.unwrap_or_default())
                                .clicked()
                            {
                                pending = Some((link.clone(), false));
                            }
                        } else {
                            let can_add = category != Role::Uses || self.run_role.is_some();
                            if ui
                                .add_enabled(can_add, egui::Button::new("关联").small())
                                .on_disabled_hover_text("先选择这次运行在实验中的用途")
                                .clicked()
                            {
                                let link = match (category, self.run_role) {
                                    (Role::Uses, Some(r)) => Link::uses(eid, &id, r),
                                    _ => Link::new(eid, category, &id),
                                };
                                pending = Some((link, true));
                            }
                        }
                        if matches!(dest, JumpTarget::Experiment(_)) {
                            ui.weak(name).on_hover_text(id);
                        } else if ui.link(name).on_hover_text(id).clicked() {
                            *jump = Some(dest);
                        }
                    });
                }
                if !found {
                    ui.weak(if q.is_empty() {
                        "项目里还没有此类记录。"
                    } else {
                        "没有匹配的记录。"
                    });
                }
            });
        if let Some((link, adding)) = pending {
            change(db, submit, link, adding)?;
            if category == Role::Uses {
                self.run_role = None;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use rc_core::{workspace, Store};

    #[test]
    fn project_tree_manual_links_preserve_indirect_components_and_required_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(dir.path(), "实验联系").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let eid = "exp_distinguish";
        let (lin, _, _) = components(&db, eid).into_iter().next().unwrap();
        let qid = db.questions.keys().next().unwrap().clone();
        db.links
            .insert(Link::new(eid, Role::Addresses, &qid))
            .unwrap();
        db.links
            .insert(Link::new(&qid, Role::Concerns, &lin))
            .unwrap();
        let direct = Link::new(eid, Role::Investigates, &lin);
        db.links.remove(eid, Role::Investigates, &lin);
        let mut history = History::default();
        change(
            &mut db,
            &mut |d, c| history.submit(&store, d, c),
            direct.clone(),
            true,
        )
        .unwrap();
        assert!(db.links.find(eid, Role::Investigates, &lin).is_some());
        change(
            &mut db,
            &mut |d, c| history.submit(&store, d, c),
            direct,
            false,
        )
        .unwrap();
        assert!(db.links.find(eid, Role::Investigates, &lin).is_none());
        assert!(question_components(&db, eid)
            .iter()
            .any(|(id, _, _)| id == &lin));
        history.step(false, &store, &mut db).unwrap();
        assert!(db.links.find(eid, Role::Investigates, &lin).is_some());
        let verdict = db.verdicts.values().next().unwrap();
        assert!(locked(
            &db,
            &verdict.experiment_id,
            Role::Tests,
            &verdict.hypothesis_id
        )
        .is_some());
        db.verdicts.clear();
        db.comparisons.get_mut("cmp_budget").unwrap().experiment_id = Some(eid.into());
        assert!(locked(&db, eid, Role::Uses, "run_a0").is_some());
        assert!(locked(&db, eid, Role::Uses, "run_a1").is_some());
    }
}
