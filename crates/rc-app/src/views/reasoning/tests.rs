use super::*;
use crate::history::History;
use egui::{Context, Event, Modifiers, PointerButton, Pos2};
use rc_core::{workspace, Store};

#[test]
fn center_is_not_an_implicit_selection_and_background_clears_a_click() {
    let temp = tempfile::tempdir().unwrap();
    let (space, space_db) = Store::init_space(temp.path(), "卡片选择").unwrap();
    let (store, mut db) = workspace::create_demo(&space).unwrap();
    let mut history = History::default();
    let mut canvas = Canvas::default();
    canvas.focus("exp_verify");
    let ctx = Context::default();
    let mut time = 0.;
    let mut frame = |canvas: &mut Canvas, events| {
        time += 0.12;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1050., 730.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                canvas
                    .show(ui, &mut db, &space_db, &mut |db, c| {
                        history.submit(&store, db, c)
                    })
                    .unwrap();
            },
        )
    };
    let _ = frame(&mut canvas, vec![]);
    let out = frame(&mut canvas, vec![]);
    assert!(!canvas.picked);
    let center = out
        .shapes
        .iter()
        .find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            (text.galley.text() == "实验").then(|| text.pos + text.galley.size() * 0.5)
        })
        .unwrap();
    for (pos, expected) in [(center, true), (egui::pos2(11., 80.), false)] {
        for pressed in [true, false] {
            let _ = frame(
                &mut canvas,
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
        let _ = frame(&mut canvas, vec![]);
        assert_eq!(canvas.picked, expected);
        assert_eq!(canvas.center, "exp_verify");
    }
}

#[test]
fn library_drop_reuses_cards_in_both_themes_and_never_writes_to_project() {
    for (width, height, dark) in [(1360., 850., false), (920., 610., true)] {
        let tmp = tempfile::tempdir().unwrap();
        let (space, outer) = Store::init_space(tmp.path(), "拖入").unwrap();
        let (store, mut db) = workspace::create_demo(&space).unwrap();
        let mut board = Canvas::default();
        let root = store.root().to_owned();
        board.load_layouts(tmp.path(), &root, "project").unwrap();
        let graph = Graph::build(&db);
        let ctx = Context::default();
        crate::theme::install(&ctx);
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let mut t = 0.;
        let mut frame = |board: &mut Canvas, events| {
            t += 0.06;
            let out = ctx.run_ui(
                egui::RawInput {
                    time: Some(t),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::left("lib")
                        .default_size(264.)
                        .show(ui, |ui| board.sidebar(ui, &db, &outer));
                    egui::CentralPanel::default().show(ui, |ui| {
                        board
                            .show(ui, &mut db, &outer, &mut |_, _| {
                                panic!("layout must not mutate records")
                            })
                            .unwrap();
                    });
                },
            );
            out.shapes
                .iter()
                .filter_map(|s| {
                    let egui::Shape::Text(txt) = &s.shape else {
                        return None;
                    };
                    let r = Rect::from_min_size(txt.pos, txt.galley.size()).intersect(s.clip_rect);
                    r.is_positive()
                        .then_some((txt.galley.text().to_string(), r))
                })
                .collect::<Vec<_>>()
        };
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let target = egui::pos2(width * 0.68, height * 0.37);
        for pass in 0..3 {
            for _ in 0..3 {
                frame(&mut board, vec![]);
            }
            let rows = frame(&mut board, vec![]);
            assert!(!rows.iter().any(|(s, _)| s.contains("exp_verify")
                || s.contains("回应问题")
                || s.contains("张关联卡片")));
            let start = rows
                .iter()
                .find(|(s, r)| s == library::title(&graph.nodes["exp_verify"]) && r.right() < 270.)
                .unwrap()
                .1
                .center();
            frame(&mut board, vec![Event::PointerMoved(start)]);
            frame(&mut board, vec![press(start, true)]);
            let end = if pass == 0 {
                start + vec2(35., 6.)
            } else {
                target
            };
            if pass != 2 {
                frame(&mut board, vec![Event::PointerMoved(start + vec2(22., 3.))]);
                assert!(egui::DragAndDrop::has_payload_of_type::<library::Drag>(
                    &ctx
                ));
                frame(&mut board, vec![Event::PointerMoved(end)]);
                frame(&mut board, vec![press(end, false)]);
            } else {
                frame(&mut board, vec![press(start, false)]);
            }
            frame(&mut board, vec![]);
            if pass == 0 {
                assert!(board.members(&graph).is_empty());
                continue;
            }
            assert_eq!(board.members(&graph), BTreeSet::from(["exp_verify".into()]));
            assert!(board.picked);
            assert_eq!(board.selected, "exp_verify");
            assert!(!board.show_lines);
        }
        let mut loaded = Canvas::default();
        loaded.load_layouts(tmp.path(), &root, "project").unwrap();
        assert_eq!(
            board.board().unwrap().placed,
            loaded.board().unwrap().placed
        );
        assert_eq!(loaded.members(&graph).len(), 1);
        let mut other = Canvas::default();
        other.load_layouts(tmp.path(), &root, "other").unwrap();
        assert!(other.members(&graph).is_empty());
        let blank = egui::pos2(283., 110.);
        frame(&mut board, vec![Event::PointerMoved(blank)]);
        for state in [true, false] {
            frame(&mut board, vec![press(blank, state)]);
        }
        assert!(!board.picked);
        board.select("exp_verify");
        board.remove(&graph);
        frame(&mut board, vec![]);
        assert!(board.members(&graph).is_empty());
        assert!(store
            .load()
            .unwrap()
            .0
            .experiments
            .contains_key("exp_verify"));
    }
}

#[test]
fn folding_round_trip_preserves_members_positions_and_project_isolation() {
    use rc_core::Pos;
    let temp = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(temp.path(), "保存折叠").unwrap();
    let (store, db) = workspace::create_demo(&space).unwrap();
    let graph = Graph::build(&db);
    let mut board = Canvas::default();
    board
        .load_layouts(temp.path(), store.root(), "first")
        .unwrap();
    board.place("exp_verify", Pos::new(48., 70.));
    board.place("exp_distinguish", Pos::new(365., 70.));
    let before = board.members(&graph);
    board.layouts.fold(Kind::Question, true);
    board.fold_cards(board.stackable(&graph));
    assert!(!board.picked);
    assert_eq!(board.members(&graph), before);
    board.layouts.save().unwrap();
    let mut loaded = Canvas::default();
    loaded
        .load_layouts(temp.path(), store.root(), "first")
        .unwrap();
    assert!(loaded.layouts.folded.contains(&Kind::Question));
    assert!(loaded.board().unwrap().stacked.contains(&Kind::Experiment));
    loaded.unfold_kind(Kind::Experiment);
    assert!(loaded.board().unwrap().stacked.is_empty());
    assert_eq!(
        board.board().unwrap().placed,
        loaded.board().unwrap().placed
    );
    let mut other = Canvas::default();
    other
        .load_layouts(temp.path(), store.root(), "second")
        .unwrap();
    assert!(other.layouts.folded.is_empty() && other.board().is_none());
    loaded.explore("exp_verify");
    assert!(loaded.members(&graph).contains("q_sci_1"));
    loaded.select("q_sci_1");
    loaded.remove(&graph);
    assert!(!loaded.members(&graph).contains("q_sci_1"));
    assert!(graph.neighbours["exp_verify"].contains("q_sci_1"));
    loaded.focus("");
    assert_eq!(loaded.members(&graph), before);
}

#[test]
fn compare_order_and_navigation_are_presentation_only() {
    let tmp = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(tmp.path(), "比较顺序").unwrap();
    let (_, db) = workspace::create_demo(&space).unwrap();
    let graph = Graph::build(&db);
    let mut board = Canvas::default();
    let a = "exp_verify";
    let b = "exp_distinguish";
    assert!(board.comparison(&graph).is_none());
    board.place(a, rc_core::Pos::new(330., 10.));
    board.place(b, rc_core::Pos::new(0., 10.));
    board.place(a, rc_core::Pos::new(360., 15.));
    assert_eq!(board.comparison(&graph).unwrap(), [a, b]);
    board.arrange(&graph);
    board.select(b);
    board.camera.zoom = 1.31;
    board.explore(b);
    board.explore("q_sci_1");
    board.back();
    assert_eq!(board.center, b);
    assert!(board.expanded);
    board.back();
    assert!(board.center.is_empty() && !board.expanded && !board.show_lines);
    assert!(board.picked && board.selected == b);
    assert_eq!(board.camera.zoom, 1.31);
    board.select(a);
    board.remove(&graph);
    assert!(board.comparison(&graph).is_none());
    board.place(a, rc_core::Pos::new(0., 10.));
    assert_eq!(board.comparison(&graph).unwrap(), [b, a]);
    assert!(!graph.neighbours[a].contains(b));
}

#[test]
fn combined_search_respects_category_and_covers_purpose() {
    let tmp = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(tmp.path(), "搜索").unwrap();
    let (_, mut db) = workspace::create_demo(&space).unwrap();
    let id = "exp_verify".to_string();
    let exp = db.experiments.get_mut(&id).unwrap();
    exp.title = "06 · 变体消融".into();
    exp.purpose = "检验校正作用".into();
    let graph = Graph::build(&db);
    let any = library::Filter::default();
    assert!(any.matches(&graph, &id, "实验06 校正 消融"));
    assert!(!any.matches(&graph, &id, "实验07 校正"));
    assert!(!any.matches(&graph, &"q_sci_1".into(), "实验06"));
}

#[test]
fn restored_layout_is_a_starting_point_not_shared_state() {
    use super::layout::{layout_source, PORTABLE_LAYOUT};
    let tmp = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(tmp.path().join("space"), "布局").unwrap();
    let (project, db) = workspace::create_demo(&space).unwrap();
    let graph = Graph::build(&db);
    let dir = tmp.path().join("preferences");
    let id = &db.project.as_ref().unwrap().id;
    let mut original = Canvas::default();
    original.load_layouts(&dir, project.root(), id).unwrap();
    original.place("exp_verify", rc_core::Pos::new(100., 80.));
    original.place("exp_distinguish", rc_core::Pos::new(390., 80.));
    original.fold_cards(original.stackable(&graph));
    original.layouts.save().unwrap();
    let file = layout_source(&dir, project.root(), id).unwrap().unwrap();
    let new = tmp.path().join("restored");
    std::fs::create_dir_all(new.join("presentation")).unwrap();
    std::fs::copy(&file, new.join(PORTABLE_LAYOUT)).unwrap();
    let mut opened = Canvas::default();
    opened.load_layouts(&dir, &new, id).unwrap();
    assert_eq!(opened.comparison(&graph), original.comparison(&graph));
    assert_eq!(
        opened.board().unwrap().placed,
        original.board().unwrap().placed
    );
    assert!(opened.board().unwrap().stacked.contains(&Kind::Experiment));
    opened.unfold_kind(Kind::Experiment);
    opened.layouts.save().unwrap();
    let mut reopened = Canvas::default();
    reopened.load_layouts(&dir, &new, id).unwrap();
    assert!(reopened.board().unwrap().stacked.is_empty());
    assert_eq!(
        std::fs::read(file).unwrap(),
        std::fs::read(new.join(PORTABLE_LAYOUT)).unwrap()
    );
}

#[test]
fn searching_a_step_opens_its_framework_without_changing_the_source_map() {
    let temp = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(temp.path(), "框架目录").unwrap();
    let (_, db) = workspace::create_demo(&space).unwrap();
    let outer = space.load().unwrap().0;
    let graph = Graph::build_in(&db, &outer);
    let map = &db.method_maps["mm_retrieval_flow"];
    let step = map.nodes.iter().find(|n| n.id == "mn_retrieve").unwrap();
    let (id, group) = graph
        .frameworks
        .iter()
        .find(|(_, f)| f.maps.contains(&map.id))
        .unwrap();
    let mut board = Canvas::default();
    board.methods(&db, &outer);
    board.query = step.title.clone();
    assert!(board
        .filter
        .matches(&graph, id, &board.query.to_lowercase()));
    let target = board.open(&db, &graph, id).unwrap();
    assert!(
        matches!(target,JumpTarget::MethodFramework{framework,map, ..} if &framework==id && map==group.main)
    );
    for (sid, loc) in &graph.locations {
        if let rc_core::card_library::Location::Step { map, node } = loc {
            assert!(!graph.library_ids().contains(&sid));
            assert_eq!(
                board.open(&db, &graph, sid),
                Some(JumpTarget::MethodNode {
                    map_id: map.clone(),
                    node_id: node.clone()
                })
            );
        }
    }
}
