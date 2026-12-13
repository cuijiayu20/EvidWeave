//! One reversible edit removes the selected cards, detaches their local references
//! and moves surviving children up the tree. Historical evidence stays in place.
use crate::history::{Change, Command};
use crate::theme;
use egui::{Context, Id};
use rc_core::{Db, Kind, Level, Store};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) struct DeleteRequest {
    kind: Kind,
    ids: BTreeSet<String>,
    description: String,
}

impl DeleteRequest {
    pub(crate) fn new(
        db: &Db,
        kind: Kind,
        ids: &[String],
        space: Option<&Db>,
    ) -> Result<Self, String> {
        let ids: BTreeSet<_> = ids.iter().cloned().collect();
        if ids.is_empty() {
            return Err("请先选择要删除的卡片。".into());
        }
        let mut request = Self {
            kind,
            ids,
            description: String::new(),
        };
        let (_, summary) = request.changes(db, space)?;
        request.description = summary;
        Ok(request)
    }

    pub(crate) fn confirm(&self, ctx: &Context) -> Option<bool> {
        let modal =
            theme::modal(ctx, Id::unique("delete_selected_research_cards")).show(ctx, |ui| {
                theme::dialog_body(ui, 420.);
                theme::dialog_heading(
                    ui,
                    "删除所选卡片？",
                    &format!("请核对受影响的内容。删除后可按 {} 撤销。", theme::shortcut("Z")),
                );
                let p = theme::Palette::from_ui(ui);
                egui::ScrollArea::vertical()
                    .max_height(theme::dialog_height(ctx, 216.))
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(12)
                            .corner_radius(9)
                            .fill(p.bg)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(&self.description);
                            });
                    });
                theme::dialog_actions(ui, "确认删除", true, true)
            });
        if modal.should_close() {
            Some(false)
        } else {
            modal.inner
        }
    }

    pub(crate) fn command(&self, db: &Db, space: Option<&Db>) -> Result<Command, String> {
        let (changes, _) = self.changes(db, space)?;
        Ok(Command::new(db, "删除卡片", changes))
    }

    fn changes(&self, db: &Db, space: Option<&Db>) -> Result<(Vec<Change>, String), String> {
        let selected = &self.ids;
        let mut changes = vec![];
        let mut names = vec![];
        let mut promoted = 0;
        let mut detached_anchors = 0;
        let mut removed_edges = 0;
        let mut removed_links = 0;
        for id in selected {
            match self.kind {
                Kind::Card => {
                    let card = db.cards.get(id).ok_or("所选卡片已不存在，请刷新。")?;
                    if card.parent_id.is_none() || db.models.values().any(|m| m.root_card_id == *id)
                    {
                        return Err(
                            "这是画布的根卡片，用来容纳整张画布。请选择其中的普通卡片。".into()
                        );
                    }
                    if db.graphs.values().any(|g| g.card_id == *id) {
                        return Err(format!(
                            "「{}」仍保存着计算图。请先处理关联计算图，以便保留实现记录。",
                            card.title
                        ));
                    }
                    if card.body.iter().any(|b| {
                        db.phenomena
                            .values()
                            .any(|p| p.source_block_id.as_deref() == Some(&b.id))
                            || db
                                .criteria
                                .values()
                                .any(|c| c.source_block_id.as_deref() == Some(&b.id))
                    }) {
                        return Err(format!(
                            "「{}」的正文被现象或研究判据作为来源使用，请先调整来源引用。",
                            card.title
                        ));
                    }
                    names.push(card.title.clone());
                }
                Kind::Paper => {
                    let paper = db.papers.get(id).ok_or("所选文献卡已不存在，请刷新。")?;
                    if db.method_maps.values().any(|m| m.paper_ids.contains(id)) {
                        return Err(format!(
                            "「{}」仍是方法流程的文献出处，请先调整该图引用。",
                            paper.title
                        ));
                    }
                    names.push(paper.title.clone());
                }
                _ => return Err("请选择领域卡、能力卡或文献卡。".into()),
            }
            if let (Some(space), Some(project)) = (space, db.project.as_ref()) {
                let qualified = format!("{}/{}", project.id, id);
                if let Some(link) = space.links.iter().find(|l| l.touches(&qualified)) {
                    return Err(format!(
                        "「{}」还有空间级关联（{}）。请先在相关研究记录中解除该关联。",
                        names.last().unwrap(),
                        link.role.label()
                    ));
                }
            }
        }
        if self.kind == Kind::Card {
            for child in db.cards.values().filter(|c| {
                !selected.contains(&c.id)
                    && c.parent_id.as_ref().is_some_and(|p| selected.contains(p))
            }) {
                let mut next = child.clone();
                let mut seen = BTreeSet::new();
                while let Some(id) = next.parent_id.clone().filter(|p| selected.contains(p)) {
                    if !seen.insert(id.clone()) {
                        return Err("卡片存在循环嵌套，请先校验项目。".into());
                    }
                    let parent = &db.cards[&id];
                    next.pos.x += parent.pos.x;
                    next.pos.y += parent.pos.y;
                    next.parent_id = parent.parent_id.clone();
                }
                changes.push(Change::put(db, next));
                promoted += 1;
            }
            for edge in db
                .edges
                .values()
                .filter(|e| selected.contains(&e.from.card) || selected.contains(&e.to.card))
            {
                changes.push(Change::remove(edge));
                removed_edges += 1;
            }
            for gap in db.gaps.values().filter(|g| {
                g.domain_cards
                    .iter()
                    .chain(&g.ideal_cards)
                    .any(|id| selected.contains(id))
            }) {
                let mut next = gap.clone();
                next.domain_cards.retain(|id| !selected.contains(id));
                next.ideal_cards.retain(|id| !selected.contains(id));
                changes.push(Change::put(db, next));
                detached_anchors += 1;
            }
        }
        let selected_endpoint = |id: &str| {
            selected.contains(id)
                || db.space.is_some()
                    && id
                        .strip_prefix("space/")
                        .is_some_and(|x| selected.contains(x))
        };
        let mut links = db.links.clone();
        for link in db
            .links
            .iter()
            .filter(|l| selected_endpoint(&l.from) || selected_endpoint(&l.to))
        {
            // Relations to project records span stores and are part of the research trail.
            if db.space.is_some()
                && [link.from.as_str(), link.to.as_str()]
                    .iter()
                    .any(|s| s.contains('/') && !s.starts_with("space/"))
            {
                return Err(format!(
                    "这张共享卡仍被项目引用（{}）。请先在相关项目中调整引用。",
                    link.role.label()
                ));
            }
            links.remove(&link.from, link.role, &link.to);
            removed_links += 1;
        }
        if removed_links > 0 {
            changes.push(Change::Links {
                before: db.links.clone(),
                after: links,
            });
        }
        for id in selected {
            changes.push(if self.kind == Kind::Card {
                Change::remove(&db.cards[id])
            } else {
                Change::remove(&db.papers[id])
            });
        }
        let mut summary = if names.len() == 1 {
            format!("将删除「{}」。", names[0])
        } else {
            format!("将删除 {} 张卡片（{}）。", names.len(), names.join("、"))
        };
        if promoted > 0 {
            summary += &format!("\n{promoted} 张子卡片保留，并移到上一层。");
        }
        if removed_edges + removed_links > 0 {
            summary +=
                &format!("\n同时移除 {removed_edges} 条画布连线、{removed_links} 条与其他记录的联系。");
        }
        if detached_anchors > 0 {
            summary += &format!("\n{detached_anchors} 段对照记录会解绑此卡，正文和历史摘录保留。");
        }
        Ok((changes, summary))
    }

    /// A shared card can be the source of a method in any registered project.
    /// Check persisted projects only when the user actually confirms a deletion.
    pub(crate) fn check_projects(
        &self,
        space: &Store,
        projects: &[rc_core::ProjectRef],
    ) -> Result<(), String> {
        for project in projects {
            let (p, issues) = Store::new(space.root().join(&project.path))
                .load()
                .map_err(|_| {
                    format!(
                        "无法打开已登记项目「{}」来核对引用。请先恢复项目位置。",
                        project.path
                    )
                })?;
            if issues.iter().any(|i| i.level == Level::Error)
                || p.project.as_ref().map(|h| &h.id) != Some(&project.id)
            {
                return Err(format!(
                    "无法完整核对项目「{}」的引用，请先校验该项目。",
                    project.path
                ));
            }
            for id in &self.ids {
                let qualified = format!("space/{id}");
                let linked = p
                    .links
                    .iter()
                    .any(|l| l.touches(&qualified) || (!p.contains(id) && l.touches(id)));
                let source = p
                    .method_maps
                    .values()
                    .any(|m| m.paper_ids.iter().any(|i| i == id || i == &qualified));
                let anchor = p.gaps.values().any(|g| {
                    g.domain_cards
                        .iter()
                        .chain(&g.ideal_cards)
                        .any(|i| i == id || i == &qualified)
                        && !g
                            .domain_pins
                            .iter()
                            .any(|pin| pin.card_id == *id || pin.card_id == qualified)
                });
                if linked || source || anchor {
                    return Err(format!(
                        "「{}」仍引用这张共享卡。请先在该项目调整关联或出处，再删除。",
                        p.project.as_ref().unwrap().name
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::data, history::History};
    use rc_core::{new_id, Block, BlockKind, EdgeStyle, Gap, Link, ModelKind, PortRef, Pos, Role};

    #[test]
    fn deletion_moves_children_and_can_be_undone_and_redone_on_disk() {
        let dir = rc_core::testutil::tmpdir("delete-project-cards");
        let (store, mut db) = Store::init_project(&dir, "研究").unwrap();
        let root = db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        let group = data::card(&root, "方法", Pos::new(100., 30.));
        let branch = data::card(&group, "步骤", Pos::new(20., 10.));
        let leaf = data::card(&branch, "笔记", Pos::new(5., 2.));
        let sibling = data::card(&root, "独立记录", Pos::default());
        let mut history = History::default();
        let submit = &mut |db: &mut Db, cmd| history.submit(&store, db, cmd);
        for c in [&group, &branch, &leaf, &sibling] {
            data::write(submit, &mut db, c.clone(), "新建卡").unwrap();
        }
        data::connect(
            submit,
            &mut db,
            PortRef {
                card: group.id.clone(),
                port: group.ports[1].id.clone(),
            },
            PortRef {
                card: sibling.id.clone(),
                port: sibling.ports[0].id.clone(),
            },
            EdgeStyle::Dataflow,
            String::new(),
        )
        .unwrap();
        let block = Block {
            id: "blk_gap".into(),
            kind: BlockKind::Paragraph,
            text: "跨段时仍有错误".into(),
        };
        db.gap_doc.body.push(block.clone());
        store.save_gap_doc(&db.gap_doc).unwrap();
        let gap = Gap {
            id: new_id(Kind::Gap),
            block_id: block.id.clone(),
            title: "跨段失败".into(),
            domain_cards: vec![branch.id.clone(), sibling.id.clone()],
            ideal_cards: vec![],
            domain_pins: vec![branch.to_pin()],
        };
        data::write(submit, &mut db, gap.clone(), "差距").unwrap();
        let before = db.clone();
        let ids = [group.id.clone(), branch.id.clone(), group.id.clone()];
        let request = DeleteRequest::new(&db, Kind::Card, &ids, None).unwrap();
        let cmd = request.command(&db, None).unwrap();
        history.submit(&store, &mut db, cmd).unwrap();
        let persisted = store.load().unwrap().0;
        assert_eq!(persisted.cards, db.cards);
        assert_eq!(
            persisted.cards[&leaf.id].parent_id.as_deref(),
            Some(root.id.as_str())
        );
        assert_eq!(persisted.cards[&leaf.id].pos, Pos::new(125., 42.));
        assert!(!persisted.contains(&group.id) && !persisted.contains(&branch.id));
        assert!(persisted.edges.is_empty());
        assert_eq!(persisted.gaps[&gap.id].domain_cards, [sibling.id]);
        assert_eq!(persisted.gaps[&gap.id].domain_pins, gap.domain_pins);
        assert_eq!(persisted.gap_doc, before.gap_doc);
        assert!(rc_core::validate::validate(&persisted).is_empty());
        history.step(false, &store, &mut db).unwrap();
        let restored = store.load().unwrap().0;
        assert_eq!(restored.cards, before.cards);
        assert_eq!(restored.gaps, before.gaps);
        assert_eq!(restored.edges, before.edges);
        history.step(true, &store, &mut db).unwrap();
        assert_eq!(store.load().unwrap().0.cards, persisted.cards);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn root_and_cross_project_references_remain_intact() {
        let dir = rc_core::testutil::tmpdir("delete-shared-card");
        let (space, _) = Store::init_space(&dir, "空间").unwrap();
        let (project, mut db) =
            rc_core::workspace::create_project(&space, &dir.join("项目"), "项目").unwrap();
        let mut space_db = space.load().unwrap().0;
        let domain = space.ensure_space_domain(&mut space_db).unwrap();
        let root = &space_db.cards[&space_db.models[&domain].root_card_id];
        assert!(
            DeleteRequest::new(&space_db, Kind::Card, std::slice::from_ref(&root.id), None)
                .is_err()
        );
        let shared = data::card(root, "共享路线", Pos::default());
        let mut history = History::default();
        let cmd = Command::new(
            &space_db,
            "写入共享卡",
            vec![Change::put(&space_db, shared.clone())],
        );
        history.submit(&space, &mut space_db, cmd).unwrap();
        let request = DeleteRequest::new(
            &space_db,
            Kind::Card,
            std::slice::from_ref(&shared.id),
            None,
        )
        .unwrap();
        request
            .check_projects(&space, &space_db.space.as_ref().unwrap().projects)
            .unwrap();
        let project_root =
            db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        let local = data::card(&project_root, "本地卡", Pos::default());
        db.put(local.clone());
        let project_id = &db.project.as_ref().unwrap().id;
        let local_id = format!("{project_id}/{}", local.id);
        space_db
            .links
            .insert(Link::new(&local_id, Role::Similar, &shared.id))
            .unwrap();
        assert!(DeleteRequest::new(
            &db,
            Kind::Card,
            std::slice::from_ref(&local.id),
            Some(&space_db)
        )
        .is_err());
        assert!(request.command(&space_db, None).is_err());
        assert!(space_db.contains(&shared.id) && db.contains(&local.id));

        db.links
            .insert(Link::new(
                "q_note",
                Role::Concerns,
                format!("space/{}", shared.id),
            ))
            .unwrap();
        project.save_links(&db.links).unwrap();
        assert!(request
            .check_projects(&space, &space_db.space.as_ref().unwrap().projects)
            .is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
