use super::*;
use crate::views::graph_canvas::{take_request, Inspect};

impl App {
    pub(in crate::shell) fn node_sheet(&mut self, ui: &mut Ui) {
        if self
            .sheet
            .as_ref()
            .is_some_and(|(page, _)| *page != self.page)
        {
            self.sheet = None;
            self.desk.sheet_stack.clear();
        }
        let request = take_request(ui);
        let opening = matches!(&request, Some(Inspect::Edit(_) | Inspect::Read(_)));
        if let Some(req) = request {
            self.desk.sheet_stack.clear();
            self.desk.sheet_version = None;
            self.desk.sheet_wide = false;
            match req {
                Inspect::Close => self.sheet = None,
                Inspect::Framework(key) => {
                    if let Some(jump) = self
                        .project
                        .as_ref()
                        .and_then(|(_, db)| crate::views::project_tree::architecture(db, &key))
                    {
                        self.sheet = None;
                        self.jump_from_tree(jump);
                    }
                    return;
                }
                Inspect::Explore(key) => {
                    self.sheet = None;
                    self.apply_jump(Jump::LibraryCard(key));
                    return;
                }
                Inspect::Place(id, scene) => {
                    self.sheet = None;
                    self.view_to_canvas(scene, Some(id), None);
                    return;
                }
                Inspect::Compare(ids) => {
                    self.sheet = None;
                    self.view_to_canvas(Scene::Lab, None, Some(ids));
                    return;
                }
                Inspect::Dive(id) => {
                    self.sheet = None;
                    let page = self.page;
                    self.remember_location();
                    self.desk.change(Mode::Mixed);
                    self.desk.origin_page = Some(page);
                    self.desk.descend(id);
                    self.enter_from_view();
                    return;
                }
                Inspect::Edit(id) => {
                    if let Some(project) = self
                        .project
                        .as_ref()
                        .and_then(|(_, db)| db.project.as_ref())
                    {
                        self.desk
                            .drafts
                            .entry(id.clone())
                            .or_insert_with(|| article::Draft::start(&project.studio, &id))
                            .begin_editing();
                    }
                    self.sheet = Some((self.page, id));
                }
                Inspect::Related(id, version) => {
                    self.desk.sheet_version = version;
                    self.sheet = Some((self.page, id));
                }
                Inspect::Read(id) => self.sheet = Some((self.page, id)),
            }
        }
        let Some((page, id)) = self.sheet.clone() else {
            return;
        };
        let active_canvas = self.in_studio() && self.desk.has_catalog();
        let Some((store, db)) = &mut self.project else {
            return;
        };
        let Some(project) = db.project.as_ref() else {
            return;
        };
        let st = &project.studio;
        let graph = Library::new(db, &self.space_db, st);
        if graph.find(&id).is_none() {
            self.sheet = None;
            return;
        }
        let desk = &mut self.desk;
        if opening && !graph.graph.computations.contains_key(&id) && !st.functions.contains_key(&id)
        {
            desk.drafts
                .entry(id.clone())
                .or_insert_with(|| article::Draft::start(st, &id))
                .focus_empty_note();
        }
        let rect = ui.ctx().content_rect().shrink2(vec2(12., 20.));
        let wide = desk.sheet_wide;
        let width = if wide {
            rect.width()
        } else {
            (rect.width() * 0.37).clamp(395., 590.).min(rect.width())
        };
        let height = (rect.height() - 25.).max(180.);
        let pos = pos2(rect.right() - width, rect.bottom() - height);
        // Use the layer underneath the sheet, including after following several references.
        let scene = desk.scene().filter(|_| active_canvas);
        let present =
            scene.is_some_and(|s| graph.tree.board(st, s, desk.parent()).contains_key(&id));
        let placement = if present {
            Some("定位到卡片")
        } else if scene.is_none() {
            Some("复制到实验画布")
        } else if desk
            .parent()
            .is_some_and(|p| graph.tree.would_cycle(p, &id))
        {
            None
        } else {
            Some("插入当前画布")
        };
        let mut insert = false;
        let old = desk.action.take();
        desk.docked = true;
        egui::Area::new(ui.make_persistent_id(("node-record", wide)))
            .fixed_pos(pos)
            .movable(false)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.set_max_size(vec2(width, height));
                egui::Frame::window(ui.style())
                    .inner_margin(15)
                    .show(ui, |ui| {
                        ui.set_width(width - 32.);
                        ui.set_height(height - 32.);
                        insert = desk.article(ui, db, store, &graph, st, &id, placement);
                    });
            });
        desk.docked = false;
        let action = std::mem::replace(&mut desk.action, old);
        if insert {
            ui.ctx().request_repaint();
            if let Err(err) = self.flush_articles(None) {
                self.error = Some(err);
                return;
            }
            let Some(scene) = scene else {
                self.view_to_canvas(Scene::Lab, Some(id), None);
                return;
            };
            let desk = &mut self.desk;
            if !present {
                // Saving the article can replace the studio. Place against its latest revision.
                let Some((store, db)) = &mut self.project else {
                    return;
                };
                let Some(st) = db.project.as_ref().map(|p| &p.studio) else {
                    return;
                };
                let g = Library::new(db, &self.space_db, st);
                let at = desk.free(st, &g, scene, st.functions.contains_key(&id));
                let cmd = st.apply(db, &g, scene, desk.parent(), Edit::Place(id.clone(), at));
                if let Err(err) = cmd.and_then(|cmd| self.history.submit(store, db, cmd)) {
                    self.error = Some(err);
                    return;
                }
                desk.notify(ui, "已插入当前画布");
            }
            self.sheet = None;
            desk.sheet_stack.clear();
            desk.sheet_version = None;
            desk.pending_title = None;
            desk.selection = vec![id.clone()];
            desk.reveal = Some(id);
            return;
        }
        if action.is_some() || wide != desk.sheet_wide {
            ui.ctx().request_repaint();
        }
        let next_version = match &action {
            Some(Go::Related(_, v)) => v.clone(),
            _ => None,
        };
        match action {
            Some(Go::Sample(key,v)) => {
                self.sheet=None;
                if !self.in_studio() {self.studio_mode(Mode::Lab);}
                if let Some(st)=self.project.as_ref().and_then(|(_,db)|db.project.as_ref()).map(|p|&p.studio){
                    self.desk.begin_sample(st,key,v);
                }
            }
            Some(Go::Back) => {
                self.sheet = desk.sheet_stack.pop().map(|(key, v)| {
                    desk.sheet_version = v;
                    (page, key)
                });
            }
            Some(Go::Related(other, _)) | Some(Go::Open(other)) => {
                desk.sheet_stack.push((id, desk.sheet_version.take()));
                desk.sheet_version = next_version;
                desk.sheet_wide = false;
                self.sheet = Some((page, other));
            }
            Some(Go::Dive(key)) => {
                self.sheet = None;
                desk.sheet_stack.clear();
                if self.page != Page::Overview
                    || self.tree.analysis
                    || !self.tree.progress.open
                    || desk.mode == Mode::Book
                {
                    desk.change(Mode::Mixed);
                    desk.origin_page = Some(page);
                }
                let here = desk.scene().is_some_and(|scene| {
                    graph
                        .tree
                        .board(st, scene, desk.parent())
                        .contains_key(&key)
                });
                if !graph.tree.children(&key).is_empty() {
                    desk.descend(key);
                } else {
                    if !here {
                        if graph.tree.board(st, Scene::Mixed, None).contains_key(&key) {
                            desk.change(Mode::Mixed);
                        } else if let [parent] = graph.tree.parents(&key) {
                            desk.descend(parent.clone());
                        } else {
                            desk.descend(key);
                            self.go_section(None);
                            return;
                        }
                    }
                    desk.selection = vec![key.clone()];
                    desk.reveal = Some(key);
                }
                self.go_section(None);
            }
            Some(Go::Jump(j)) => {
                self.sheet = None;
                self.jump_from_tree(j);
            }
            _ => {}
        }
    }
}
