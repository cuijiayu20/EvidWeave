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
        if let Some(req) = take_request(ui) {
            self.desk.sheet_stack.clear();
            match req {
                Inspect::Close => self.sheet = None,
                Inspect::Dive(id) => {
                    self.sheet = None;
                    let page = self.page;
                    self.desk.change(Mode::Mixed);
                    self.desk.origin_page = Some(page);
                    self.desk.descend(id);
                    self.go_section(None);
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
                Inspect::Read(id) => self.sheet = Some((self.page, id)),
            }
        }
        let Some((page, id)) = self.sheet.clone() else {
            return;
        };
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
        let rect = ui.ctx().content_rect().shrink2(vec2(12., 20.));
        let wide = desk.sheet_wide;
        let width = if wide {
            rect.width()
        } else {
            (rect.width() * 0.37).clamp(395., 590.).min(rect.width())
        };
        let height = (rect.height() - 25.).max(180.);
        let pos = pos2(rect.right() - width, rect.bottom() - height);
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
                        desk.article(ui, db, store, &graph, st, &id);
                    });
            });
        desk.docked = false;
        let action = std::mem::replace(&mut desk.action, old);
        if action.is_some() || wide != desk.sheet_wide {
            ui.ctx().request_repaint();
        }
        match action {
            Some(Go::Back) => self.sheet = desk.sheet_stack.pop().map(|key| (page, key)),
            Some(Go::Open(other)) => {
                desk.sheet_stack.push(id);
                self.sheet = Some((page, other));
            }
            Some(Go::Jump(j)) => {
                self.sheet = None;
                self.jump_from_tree(j);
            }
            Some(Go::Book(e)) => {
                self.sheet = None;
                self.jump_from_tree(Jump::ExperimentResults(e));
            }
            _ => {}
        }
    }
}
