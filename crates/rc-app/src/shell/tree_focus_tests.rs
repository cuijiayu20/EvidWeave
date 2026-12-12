use super::*;

// An experiment title is now the result action.
fn row_action(out:&egui::FullOutput,prefix:&str)->egui::Pos2{
    out.shapes.iter().find_map(|s|{
        let egui::Shape::Text(t)=&s.shape else{return None};
        let r=egui::Rect::from_min_size(t.pos,t.galley.size()).intersect(s.clip_rect);
        (r.is_positive() && t.galley.text().contains(prefix)).then_some(r.center())
    }).expect("实验标题")
}

#[test]
fn nav47_click_version_goes_straight_to_the_drawing_and_footer_stays_put() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, Options {
        space: Some(root.path().to_owned()), demo: true,
        page: Some(crate::StartPage::Work(Page::Overview)), ..Default::default()
    }).unwrap();
    let jump = crate::views::project_tree::architecture(&app.project.as_ref().unwrap().1, "mv_a0").unwrap();
    app.jump_from_tree(jump);
    assert_eq!(app.page, Page::MethodMaps);
    let frame = |app: &mut App, events| {
        ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(246., 805.))),
            events, ..Default::default()
        }, |ui| app.sidebar(ui))
    };
    let mut row = None;
    for (name, page) in [("模型", Page::VersionDetails), ("方法流程", Page::MethodMaps),
                         ("实验", Page::Experiments), ("结果", Page::RunsCompare)] {
        frame(&mut app, vec![]);
        let output = frame(&mut app, vec![]);
        let pos = output.shapes.iter().filter_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {return None};
            let r = egui::Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
            (r.is_positive() && t.galley.text() == name).then(|| r.center())
        }).last().unwrap_or_else(|| panic!("缺少 {name}"));
        assert!((pos.y - *row.get_or_insert(pos.y)).abs() < 2.);
        for pressed in [true,false] {
            frame(&mut app, vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::default()
            }]);
        }
        assert_eq!(app.page, page);
        assert_eq!(app.focus.as_ref().and_then(Focus::version), Some("mv_a0"));
    }
}

#[test]
fn version46_two_tree_routes_open_details_and_both_drawings_then_return() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, Options {
        space: Some(root.path().to_owned()), demo: true,
        page: Some(crate::StartPage::Work(Page::Overview)), ..Default::default()
    }).unwrap();
    let model = app.project.as_ref().unwrap().1.versions["mv_a0"].baseline_id.clone().unwrap();
    let frame = |app: &mut App| {
        ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1440., 1000.))),
            ..Default::default()
        }, |ui| app.content(ui)).shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()), _ => None
        }).collect::<Vec<_>>().join(" ")
    };
    app.jump_from_tree(JumpTarget::ModelTree(model.clone()));
    assert_eq!(app.page, Page::VersionDetails);
    assert!(app.current_is_model());
    assert!(frame(&mut app).contains("实验  ·"));
    app.jump_from_tree(JumpTarget::VersionDetails("mv_a0".into()));
    assert_eq!(app.page, Page::VersionDetails);
    let detail = frame(&mut app);
    for label in ["模型详情", "方法流程", "实现架构", "实验  ·", "修改关系"] {
        assert!(detail.contains(label), "{label}");
    }
    app.jump_from_tree(JumpTarget::VersionMap { version: "mv_a0".into(), map: "mm_retrieval_flow".into() });
    assert!(frame(&mut app).contains("方法流程"));
    assert_eq!(app.page, Page::MethodMaps);
    app.return_to_previous();
    assert_eq!(app.page, Page::VersionDetails);
    app.jump_from_tree(JumpTarget::BaselineComponent { baseline_id: model, version_id: "mv_a0".into(), lineage_id: None });
    assert!(frame(&mut app).contains("实现架构"));
    assert_eq!(app.page, Page::Baselines);
    app.return_to_previous();
    assert_eq!(app.page, Page::VersionDetails);
    app.jump_from_tree(JumpTarget::EditExperimentLinks("exp_verify".into()));
    assert_eq!(app.page, Page::Experiments);
    assert!(frame(&mut app).contains("实际运行"));
    assert_eq!(app.research.selected_experiment.as_deref(), Some("exp_verify"));
}

#[test]
fn tree_focus_navigation_survives_windows_and_back_but_not_project_changes() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = App::new(
        &ctx,
        Options {
            space: Some(root.path().to_owned()),
            demo: true,
            page: Some(crate::StartPage::Work(Page::Overview)),
            ..Default::default()
        },
    )
    .unwrap();
    let (_, other) =
        workspace::create_project(&app.space, &root.path().join("other"), "另一项目").unwrap();
    app.refresh_space().unwrap();

    let db = &app.project.as_ref().unwrap().1;
    let version = tree_focus::destination(db, "mv_a2").unwrap();
    let unrelated = db.hypotheses["h_cause_boundary"].statement.clone();
    app.apply_jump(version.clone());
    assert_eq!(app.page, Page::VersionDetails);
    assert_eq!(app.focus.as_ref().and_then(Focus::version), Some("mv_a2"));

    app.apply_jump(JumpTarget::Experiment("exp_verify".into()));
    assert_eq!(app.page, Page::Experiments);
    let before = (app.page, app.focus.clone(), app.trail.len());
    app.dispatch(Action::Jump(JumpTarget::CompareWindows(vec![
        "cmp_full".into(),
        "cmp_rerank".into(),
    ])));
    assert_eq!((app.page, app.focus.clone(), app.trail.len()), before);

    // The hypothesis belongs to another experiment and remains visible in research.
    app.dispatch(Action::Page(Page::Research));
    let frame = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1800., 1400.),
            )),
            ..Default::default()
        },
        |ui| app.content(ui),
    );
    assert!(frame.shapes.iter().any(|s| matches!(
        &s.shape, egui::Shape::Text(t) if t.galley.text().contains(&unrelated)
    )));
    app.return_to_previous();
    assert_eq!(app.page, Page::Experiments);
    assert_eq!(
        app.focus.as_ref().and_then(Focus::experiment),
        Some("exp_verify")
    );
    app.return_to_previous();
    assert_eq!(app.page, Page::VersionDetails);
    assert_eq!(app.focus.as_ref().and_then(Focus::version), Some("mv_a2"));
    app.return_to_previous();
    assert_eq!(app.page, Page::Overview);
    assert!(app.focus.is_none());

    app.apply_jump(version);
    app.dispatch(Action::Project(other.project.unwrap().id));
    assert_eq!(app.page, Page::Overview);
    assert!(app.focus.is_none() && app.trail.is_empty());
}

#[test]
fn navigator44_startup_and_mini_tree_switch_from_shared_pages() {
    let root = tempfile::tempdir().unwrap();
    let (space, _) = Store::init_space(root.path(), "项目树验收").unwrap();
    let ctx = egui::Context::default();
    let launch = || {
        App::new(
            &ctx,
            Options {
                space: Some(root.path().to_owned()),
                appearance: Some(Appearance::Light),
                ..Default::default()
            },
        )
        .unwrap()
    };
    assert_eq!(launch().page, Page::Board);
    let _ = workspace::create_demo(&space).unwrap();
    let mut app = launch();
    assert_eq!(app.page, Page::Overview);
    let first = app
        .project
        .as_ref()
        .unwrap()
        .1
        .project
        .as_ref()
        .unwrap()
        .id
        .clone();
    let (_, other) =
        workspace::create_project(&space, &root.path().join("other"), "另一项目").unwrap();
    let second = other.project.unwrap().id;
    app.refresh_space().unwrap();
    app.prefs
        .recent_projects
        .insert(space.root().to_owned(), second.clone());
    app.open_recent_project();
    assert_eq!(
        app.project.as_ref().unwrap().1.project.as_ref().unwrap().id,
        second
    );
    app.run(Action::Project(first)).unwrap();
    app.jump_from_tree(JumpTarget::ExperimentResults("exp_verify".into()));
    app.run(Action::Page(Page::Research)).unwrap();

    // Exercise a real pointer press/release on the compact tree from a shared page.
    let frame = |app: &mut App, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(285., 1030.),
                )),
                events,
                ..Default::default()
            },
            |ui| app.sidebar(ui),
        )
    };
    frame(&mut app, vec![]);
    let show = frame(&mut app, vec![]);
    let pos = row_action(&show, "固定切分");
    for pressed in [true, false] {
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
    }
    assert_eq!(
        app.focus.as_ref().and_then(Focus::experiment),
        Some("exp_distinguish")
    );
    assert_eq!(app.page, Page::RunsCompare);
    app.jump_from_tree(JumpTarget::RunEval {
        run_id: "run_a0".into(),
        eval_id: None,
    });
    assert_eq!(
        app.focus.as_ref().and_then(Focus::experiment),
        Some("exp_distinguish")
    );
    app.return_to_previous();
    app.return_to_previous();
    assert_eq!(app.page, Page::Research);
    assert_eq!(
        app.focus.as_ref().and_then(Focus::experiment),
        Some("exp_verify")
    );
    app.run(Action::Page(Page::Overview)).unwrap();
    assert!(app.focus.is_none());
}

#[test]
fn home45_overview_shows_only_tree_and_shared_navigation_then_opens_experiment_results() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = App::new(
        &ctx,
        Options {
            space: Some(root.path().to_owned()),
            appearance: Some(Appearance::Light),
            demo: true,
            page: Some(crate::StartPage::Work(Page::Overview)),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(app.page, Page::Overview);
    assert!(app.on_tree_home());

    let frame = |app: &mut App, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(1500., 1050.),
                )),
                events,
                ..Default::default()
            },
            |ui| app.content(ui),
        )
    };
    frame(&mut app, vec![]);
    let home = frame(&mut app, vec![]);
    let labels: Vec<_> = home
        .shapes
        .iter()
        .filter_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            let rect = egui::Rect::from_min_size(t.pos, t.galley.size()).intersect(s.clip_rect);
            rect.is_positive().then(|| (t.galley.text(), rect))
        })
        .collect();
    for label in ["总览", "统计", "研究推理", "设置", "实验", "版本树", "研究问题", "＋ 新建实验"] {
        assert!(
            labels.iter().any(|(text, _)| text.trim().starts_with(label)),
            "首页缺少入口「{label}」"
        );
    }
    for label in [
        "项目命令",
        "研究导航",
        "管理模型版本",
        "做实验与判定",
        "＋ 关联",
        "＋ 比较",
    ] {
        assert!(
            !labels.iter().any(|(text, _)| text.contains(label)),
            "首页不应显示「{label}」"
        );
    }

    let pos = row_action(&home,"固定切分");
    for pressed in [true, false] {
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
    }
    assert_eq!(app.page, Page::RunsCompare);
    assert!(!app.on_tree_home());
    assert_eq!(
        app.focus.as_ref().and_then(Focus::experiment),
        Some("exp_distinguish")
    );
}
