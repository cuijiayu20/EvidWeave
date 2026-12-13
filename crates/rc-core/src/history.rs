//! A submitted edit and its inverse share one persistence path. Roll back
//! already-applied changes when a later write fails, including space links.
use crate::*;
pub type Submit<'a> = dyn FnMut(&mut Db, Command) -> Result<(), String> + 'a;

macro_rules! entities {
    ($($ty:ident),+ $(,)?) => {
        #[derive(Clone, PartialEq)]
        pub enum AnyEntity { $($ty($ty)),+ }
        $(impl From<$ty> for AnyEntity {
            fn from(value: $ty) -> Self { Self::$ty(value) }
        })+
        impl AnyEntity {
            fn preview(&self, db: &mut Db) {
                match self { $(Self::$ty(value) => {db.put(value.clone());})+ }
            }
            fn save(&self, store: &Store, db: &mut Db) -> Result<(), StoreError> {
                match self {
                    $(Self::$ty(value) => { store.save(value)?; db.put(value.clone()); })+
                }
                Ok(())
            }
            pub(crate) fn removal(db:&Db,kind:Kind,id:&str)->Option<Change>{
                match kind {
                    $(<$ty as Entity>::KIND => db.get::<$ty>(id).map(Change::remove),)+
                    _=>None
                }
            }
            pub(crate) fn forget(kind:Kind,id:&str,db:&mut Db) {
                match kind {
                    $(<$ty as Entity>::KIND => { db.take::<$ty>(id); })+
                    _=>{}
                }
            }
            fn remove(kind: Kind, id: &str, store: &Store, db: &mut Db) -> Result<(), StoreError> {
                match kind {
                    $(<$ty as Entity>::KIND => { store.delete(kind, id)?; db.take::<$ty>(id); })+
                    _ => return Err(StoreError::Invalid(format!("不能删除实体：{id}"))),
                }
                Ok(())
            }
        }
    };
}

entities!(
    Model,
    Card,
    Edge,
    ComputeGraph,
    Gap,
    ModelVersion,
    Run,
    Experiment,
    Verdict,
    Claim,
    Question,
    Hypothesis,
    Anomaly,
    ErrorPattern,
    Decision,
    InboxItem,
    Material,
    MethodMap,
    Baseline,
    StructureSnapshot,
    LineageMeta,
    Trace,
    Paper,
    DomainRevision,
    Phenomenon,
    Solution,
    Criterion,
    Dataset,
    Slice,
    Comparison,
    Observation,
    Prediction,
    RunContext,
    Revision
);

pub enum Change {
    Studio { before:studio::Studio, after:studio::Studio },
    Entity {
        kind: Kind,
        id: Id,
        before: Option<AnyEntity>,
        after: Option<AnyEntity>,
    },
    Links {
        before: LinkSet,
        after: LinkSet,
    },
    GapDoc {
        before: GapDoc,
        after: GapDoc,
    },
    ContributionDoc {
        before: ContributionDoc,
        after: ContributionDoc,
    },
    Space {
        before: Space,
        after: Space,
    },
}

impl Change {
    pub fn put<T: Tabled + Into<AnyEntity>>(db: &Db, value: T) -> Self {
        let id = value.id().to_owned();
        Self::Entity {
            kind: T::KIND,
            before: db.get::<T>(&id).cloned().map(Into::into),
            after: Some(value.into()),
            id,
        }
    }
    pub fn remove<T: Tabled + Into<AnyEntity>>(value: &T) -> Self {
        Self::Entity {
            kind: T::KIND,
            id: value.id().to_owned(),
            before: Some(value.clone().into()),
            after: None,
        }
    }
    fn changed(&self) -> bool {
        match self {
            Self::Entity { before, after, .. } => before != after,
            Self::Links { before, after } => before != after,
            Self::GapDoc { before, after } => before != after,
            Self::ContributionDoc { before, after } => before != after,
            Self::Studio {before,after}=>before!=after,
            Self::Space { before, after } => before != after,
        }
    }
    fn write(&self, forward: bool, store: &Store, db: &mut Db) -> Result<(), StoreError> {
        match self {
            Self::Entity {
                kind,
                id,
                before,
                after,
            } => match if forward { after } else { before } {
                Some(value) => value.save(store, db)?,
                None => AnyEntity::remove(*kind, id, store, db)?,
            },
            Self::Links { before, after } => {
                let links = if forward { after } else { before };
                store.save_links(links)?;
                db.links = links.clone();
            }
            Self::GapDoc { before, after } => {
                let doc = if forward { after } else { before };
                store.save_gap_doc(doc)?;
                db.gap_doc = doc.clone();
            }
            Self::ContributionDoc { before, after } => {
                let doc = if forward { after } else { before };
                store.save_contribution_doc(doc)?;
                db.contribution_doc = doc.clone();
            }
            Self::Studio{before,after}=>{
                let (from,to)=if forward{(before,after)}else{(after,before)};
                studio::persist(store,db,from,to)?;
            }
            Self::Space { before, after } => {
                let (from, to) = if forward {
                    (before, after)
                } else {
                    (after, before)
                };
                db.space = Some(workspace::apply_board_layout(store, from, to)?);
            }
        }
        Ok(())
    }
}

pub struct Command {
    pub label: String,
    pub changes: Vec<Change>,
    layer: Layer,
    space_change: Option<Box<Change>>,
}

impl Command {
    pub fn new(db: &Db, label: &str, changes: Vec<Change>) -> Self {
        Self {
            label: label.to_owned(),
            changes,
            layer: db.layer(),
            space_change: None,
        }
    }
    pub fn with_space_change(mut self, change: Change) -> Self {
        self.space_change = Some(Box::new(change));
        self
    }

    // Validate the final state, including cards created in this very command.
    // Only new or changed links are checked. Old projects keep read-only legacy links.
    fn check_links(db: &Db, changes: &[Change]) -> Result<(), String> {
        if !changes.iter().any(|c| matches!(c, Change::Links { .. })) {
            return Ok(());
        }
        let mut next = db.clone();
        for c in changes {
            match c {
                Change::Entity {
                    after: Some(row), ..
                } => row.preview(&mut next),
                Change::Entity {
                    kind,
                    id,
                    after: None,
                    ..
                } => AnyEntity::forget(*kind, id, &mut next),
                Change::Links { before, after } => {
                    if before != &next.links {
                        return Err("关联记录已改变，请重新打开后核对。".into());
                    }
                    next.links = after.clone();
                }
                _ => {}
            }
        }
        for link in next.links.iter() {
            if db.links.find(&link.from, link.role, &link.to) == Some(link) {
                continue;
            }
            crate::card_library::edit::validate_new(&next, link)?;
        }
        Ok(())
    }

    fn replay(
        &self,
        forward: bool,
        store: &Store,
        db: &mut Db,
        mut space: Option<(&Store, &mut Db)>,
    ) -> Result<(), (String, bool)> {
        if self.space_change.is_some() && space.is_none() {
            return Err(("请打开原工作空间后重试。".into(), false));
        }
        let count = self.changes.len() + usize::from(self.space_change.is_some());
        let write =
            |step: usize, direction: bool, db: &mut Db, space: &mut Option<(&Store, &mut Db)>| {
                let index = if forward { step } else { count - 1 - step };
                if let Some(change) = self.changes.get(index) {
                    change.write(direction, store, db)
                } else {
                    let (s, d) = space.as_mut().expect("已检查空间");
                    self.space_change
                        .as_ref()
                        .expect("空间变更")
                        .write(direction, s, d)
                }
            };
        for step in 0..count {
            if let Err(err) = write(step, forward, db, &mut space) {
                for done in (0..step).rev() {
                    if let Err(restore) = write(done, !forward, db, &mut space) {
                        let reload =
                            |s: &Store, d: &mut Db| s.load().map(|(loaded, _)| *d = loaded);
                        let mut result = reload(store, db);
                        if let Some((s, d)) = space {
                            result = result.and(reload(s, d));
                        }
                        let status = match result {
                            Ok(()) => "已重新读取磁盘".to_owned(),
                            Err(read) => format!("重新读取磁盘失败：{read}"),
                        };
                        return Err((
                            format!(
                                "{}失败：{err}。恢复失败：{restore}。{status}，已清空历史。",
                                self.label
                            ),
                            true,
                        ));
                    }
                }
                return Err((format!("{}失败：{err}", self.label), false));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Command>,
    redo: Vec<Command>,
}

impl History {
    fn check_command(command: &Command, db: &Db, space: Option<&Db>) -> Result<(), String> {
        Command::check_links(db, &command.changes)?;
        if let (Some(change), Some(space)) = (command.space_change.as_deref(), space) {
            Command::check_links(space, std::slice::from_ref(change))?;
        }
        Ok(())
    }
    pub fn submit(&mut self, store: &Store, db: &mut Db, command: Command) -> Result<(), String> {
        self.submit_with_space(store, db, command, None)
    }
    pub fn submit_with_space(
        &mut self,
        store: &Store,
        db: &mut Db,
        mut command: Command,
        space: Option<(&Store, &mut Db)>,
    ) -> Result<(), String> {
        command.changes.retain(Change::changed);
        if command.changes.is_empty() && command.space_change.is_none() {
            return Ok(());
        }
        Self::check_command(&command, db, space.as_ref().map(|(_, db)| &**db))?;
        match command.replay(true, store, db, space) {
            Ok(()) => {
                self.undo.push(command);
                self.redo.clear();
                Ok(())
            }
            Err(failure) => Err(self.recover(failure)),
        }
    }
    pub fn layer(&self, redo: bool) -> Option<Layer> {
        (if redo { &self.redo } else { &self.undo })
            .last()
            .map(|c| c.layer)
    }
    pub fn step(&mut self, redo: bool, store: &Store, db: &mut Db) -> Result<(), String> {
        self.step_with_space(redo, store, db, None)
    }
    pub fn step_with_space(
        &mut self,
        redo: bool,
        store: &Store,
        db: &mut Db,
        space: Option<(&Store, &mut Db)>,
    ) -> Result<(), String> {
        let source = if redo { &mut self.redo } else { &mut self.undo };
        let Some(command) = source.last() else {
            return Ok(());
        };
        if command.layer != db.layer() {
            return Err("历史记录和当前存储不匹配".into());
        }
        if let Err(failure) = command.replay(redo, store, db, space) {
            return Err(self.recover(failure));
        }
        let command = source.pop().expect("已检查栈顶命令");
        if redo {
            self.undo.push(command);
        } else {
            self.redo.push(command);
        }
        Ok(())
    }
    fn recover(&mut self, (message, invalidate): (String, bool)) -> String {
        if invalidate {
            *self = Self::default();
        }
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::tmpdir;
    use std::fs;

    fn new_card(db: &Db, title: &str) -> Card {
        let mut card = db.cards[&db.model_of_kind(ModelKind::Domain).unwrap().root_card_id].clone();
        card.parent_id = Some(card.id);
        card.id = new_id(Kind::Card);
        card.title = title.into();
        card
    }

    #[test]
    fn create_undo_redo_and_replace_redo_branch() {
        let dir = tmpdir("history-card");
        let (store, mut db) = Store::init_project(&dir, "示例").unwrap();
        let card = new_card(&db, "语义分段");
        let id = &card.id;
        let mut h = History::default();
        let command = Command::new(&db, "写入卡片", vec![Change::put(&db, card.clone())]);
        h.submit(&store, &mut db, command).unwrap();
        assert_eq!(store.load().unwrap().0.cards.get(id), Some(&card));
        h.step(false, &store, &mut db).unwrap();
        assert!(!db.cards.contains_key(id));
        assert!(!store.entity_path(Kind::Card, id).exists());
        h.step(true, &store, &mut db).unwrap();
        assert_eq!(db.cards.get(id), Some(&card));
        assert_eq!(store.load().unwrap().0.cards.get(id), Some(&card));
        h.step(false, &store, &mut db).unwrap();
        let next = new_card(&db, "新的分支");
        let command = Command::new(&db, "另一张卡片", vec![Change::put(&db, next)]);
        h.submit(&store, &mut db, command).unwrap();
        assert!(h.redo.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn partial_batch_failure_restores_previous_state_and_keeps_stack_for_retry() {
        let dir = tmpdir("history-batch-io");
        let (store, mut db) = Store::init_project(&dir, "示例").unwrap();
        let a = new_card(&db, "第一张");
        let b = new_card(&db, "第二张");
        let path_a = store.entity_path(Kind::Card, &a.id);
        let path_b = store.entity_path(Kind::Card, &b.id);
        let command = |db: &Db| {
            Command::new(
                db,
                "批量添加",
                vec![Change::put(db, a.clone()), Change::put(db, b.clone())],
            )
        };
        let mut h = History::default();
        // 用同名目录阻止第二次 rename；第一次写入应随之回滚。
        fs::create_dir(&path_b).unwrap();
        let batch = command(&db);
        assert!(h.submit(&store, &mut db, batch).is_err());
        assert!(!path_a.exists() && !db.contains(&a.id) && !db.contains(&b.id));
        assert!(h.undo.is_empty() && h.redo.is_empty());
        fs::remove_dir(&path_b).unwrap();
        let batch = command(&db);
        h.submit(&store, &mut db, batch).unwrap();

        // 撤销按相反顺序执行，第二次删除失败时恢复已经删除的 b。
        let backup = dir.join("a-backup");
        fs::rename(&path_a, &backup).unwrap();
        fs::create_dir(&path_a).unwrap();
        assert!(h.step(false, &store, &mut db).is_err());
        assert!(path_b.is_file() && db.contains(&b.id));
        assert_eq!(h.undo.len(), 1);
        fs::remove_dir(&path_a).unwrap();
        fs::rename(&backup, &path_a).unwrap();
        h.step(false, &store, &mut db).unwrap();

        fs::create_dir(&path_b).unwrap();
        assert!(h.step(true, &store, &mut db).is_err());
        assert!(!path_a.exists() && !db.contains(&a.id));
        assert_eq!(h.redo.len(), 1);
        fs::remove_dir(&path_b).unwrap();
        h.step(true, &store, &mut db).unwrap();
        assert_eq!(db.cards, store.load().unwrap().0.cards);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn board_layout_undo_preserves_other_registered_projects_and_positions() {
        let dir = tmpdir("history-board");
        let (store, mut db) = Store::init_space(&dir, "空间").unwrap();
        let before = db.space.clone().unwrap();
        let mut after = before.clone();
        after.board_layout.insert("first".into(), Pos::new(1., 2.));
        let command = Command::new(&db, "移动", vec![Change::Space { before, after }]);
        let mut h = History::default();
        h.submit(&store, &mut db, command).unwrap();
        workspace::create_project(&store, &dir.join("new"), "新项目").unwrap();
        workspace::set_board_position(&store, "second", Pos::new(3., 4.)).unwrap();
        h.step(false, &store, &mut db).unwrap();
        let space = db.space.as_ref().unwrap();
        assert!(!space.board_layout.contains_key("first"));
        assert_eq!(space.projects.len(), 1);
        assert_eq!(space.board_layout["second"], Pos::new(3., 4.));
        assert_eq!(Some(space), store.load().unwrap().0.space.as_ref());
        fs::remove_dir_all(dir).unwrap();
    }
}
