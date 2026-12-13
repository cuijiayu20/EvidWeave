use super::*;
use rc_core::Link;

#[test]
fn a_planned_version_does_not_inherit_a_participants_results() {
    let dir = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(dir.path(), "版本实验").unwrap();
    let (_, mut db) = rc_core::workspace::create_demo(&space).unwrap();
    let mut v = db.versions["mv_a0"].clone();
    v.id = "mv_plan_only".into();
    db.put(v);
    assert!(experiments(&db,"mv_plan_only").is_empty());
    db.links.insert(Link::new("exp_distinguish", Role::Plans, "mv_plan_only")).unwrap();
    assert_eq!(experiments(&db,"mv_plan_only"), ["exp_distinguish"]);
    assert_eq!(participation(&db,"mv_plan_only","exp_distinguish").as_deref(),Some("仅计划"));
    assert!(metrics(&db, "exp_distinguish", Some("mv_plan_only")).is_empty());
    assert!(!metrics(&db, "exp_distinguish", None).is_empty());
}

#[test]
fn metric_cards_remain_in_their_own_experiment_and_keep_precision() {
    let dir = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(dir.path(), "证据").unwrap();
    let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
    let mut state = Workspace::default();
    let ids = vec!["cmp_budget".into(), "cmp_budget".into(), "absent".into()];
    state.open_metrics(&db, Some("exp_verify"), &ids);
    assert!(state.popup.is_none());
    state.open_metrics(&db, Some("exp_distinguish"), &ids);
    let board = state.popup.unwrap();
    assert_eq!(board.cards, [Card::Metric("cmp_budget".into())]);
    assert_eq!(board.stack, board.cards);
    assert_eq!(difference(0.0044, "个百分点"), "+0.0044 个百分点");
    assert_eq!(difference(-0.6052, "个百分点"), "-0.6052 个百分点");
}

#[test]
fn click_drag_and_double_click_do_not_mutate_project_records() {
    use egui::{Event, PointerButton, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(dir.path(), "卡片").unwrap();
    let (_, db) = rc_core::workspace::create_demo(&space).unwrap();
    let before = db.experiments.clone();
    let ctx = Context::default();
    let mut state = Workspace::default();
    state.open_metrics(&db,None,&["cmp_full".into(),"cmp_budget".into()]);
    let mut board = state.popup.take().unwrap();
    let first = board.cards[0].clone();
    let second = board.cards[1].clone();
    let render = |b: &mut Board, t, events| {
        let _ = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1260., 760.))),
            time: Some(t), events, ..Default::default()
        }, |ui| b.arranged(ui, &db,&db,None));
    };
    let a = pos2(144., 75.);
    let b = pos2(932., 75.);
    let hit = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    render(&mut board, 0., vec![]);
    render(&mut board, 0.5, vec![Event::PointerMoved(b), hit(b, true)]);
    render(&mut board, 0.6, vec![hit(b, false)]);
    assert_eq!(board.selected.as_ref(), Some(&second));
    assert!(board.stack.is_empty());
    render(&mut board, 1., vec![Event::PointerMoved(a), hit(a, true)]);
    render(&mut board, 1.1, vec![Event::PointerMoved(b)]);
    render(&mut board, 1.2, vec![hit(b, false)]);
    assert_eq!(board.cards, [first.clone(),second]);
    for t in [2., 2.12] {
        render(&mut board, t, vec![Event::PointerMoved(a),hit(a,true)]);
        render(&mut board, t+0.04, vec![hit(a,false)]);
    }
    assert!(board.stack.is_empty());
    assert_eq!(board.selected.as_ref(),Some(&first));
    assert!(matches!(ctx.data(|d|d.get_temp::<crate::views::graph_canvas::Inspect>(egui::Id::unique("graph-article"))),Some(crate::views::graph_canvas::Inspect::Dive(id)) if id==first.id()));
    assert_eq!(db.experiments, before);
}

#[test]
fn right_click_result_and_enter_stay_on_one_evaluation() {
    let dir=tempfile::tempdir().unwrap();
    let (space,_)=Store::init_space(dir.path(),"卡片").unwrap();
    let (_,db)=rc_core::workspace::create_demo(&space).unwrap();
    let ctx=egui::Context::default();
    let exact=Card::Evaluation("run_a0".into(),"eval_a0_v1".into());
    let mut board=Board{cards:vec![exact.clone(),Card::Evaluation("run_a0".into(),"eval_a0_lat".into())],..Default::default()};
    let frame=|board:&mut Board,events|ctx.run_ui(egui::RawInput{
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(900.,560.))),
        events,..Default::default()
    },|ui|board.arranged(ui,&db,&db,None));
    frame(&mut board,vec![]);
    let pos=pos2(110.,67.);
    for pressed in [true,false]{
        frame(&mut board,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
            pos,button:egui::PointerButton::Secondary,pressed,modifiers:egui::Modifiers::NONE}]);
    }
    let out=frame(&mut board,vec![]);
    assert_eq!(board.selected.as_ref(),Some(&exact));
    assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="复制数值")));
    let key=|key|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE};
    frame(&mut board,vec![key(egui::Key::Escape)]);
    assert_eq!(board.selected.as_ref(),Some(&exact));
    frame(&mut board,vec![]);
    assert!(!egui::Popup::is_any_open(&ctx));
    frame(&mut board,vec![key(egui::Key::Enter)]);
    assert!(matches!(ctx.data(|d|d.get_temp::<crate::views::graph_canvas::Inspect>(egui::Id::unique("graph-article"))),Some(crate::views::graph_canvas::Inspect::Dive(id)) if id==exact.id()));
}
