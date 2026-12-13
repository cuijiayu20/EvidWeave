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
                         ("实验", Page::Experiments)] {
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
fn project_navigation_opens_the_experiment_desk_and_results() {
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
    app.desk.mode=super::studio::Mode::Book;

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
            |ui| {
                egui::Panel::left("rail").default_size(234.).show(ui,|ui|app.sidebar(ui));
                egui::CentralPanel::default().show(ui,|ui|app.content(ui));
            },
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
    for label in ["实验笔记","视图","版本树","推理画布","更多","复制汇报","观察记录"] {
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

    let experiment_list=row_action(&home,"固定切分");
    for pressed in [true,false] {
        frame(&mut app,vec![egui::Event::PointerMoved(experiment_list),egui::Event::PointerButton{
            pos:experiment_list,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::default()
        }]);
    }
    assert!(app.in_notebook());
    assert_eq!(app.book.selected.as_deref(), Some("exp_distinguish"));
    let desk=frame(&mut app,vec![]);
    let pos = row_action(&desk,"固定切分");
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

#[test]
fn version_scope_from_map_to_measured_cards_never_inherits_a_peer() {
    let root=tempfile::tempdir().unwrap();
    let ctx=egui::Context::default();
    let mut app=App::new(&ctx,Options{
        space:Some(root.path().to_owned()),demo:true,
        page:Some(crate::StartPage::Work(Page::Overview)),..Default::default()
    }).unwrap();
    let version="mv_a1".to_owned();
    let (id,experiment,expected)={
        let (_,db)=app.project.as_mut().unwrap();
        {
            let lin=db.snapshot_of_version(&version).unwrap().components[0].lineage_id.clone();
            db.links.insert(rc_core::Link::new("exp_verify",rc_core::Role::Investigates,&lin)).unwrap();
        }
        let focus=Focus::Version{id:version.clone(),lineage:None};
        let whole=Relations::for_menu(db,&app.space_db,&focus);
        let mut direct=crate::views::cards::experiments(db,&version);
        direct.sort();
        assert_eq!(whole.experiment_ids(),direct);
        assert_eq!(direct.len(),1);
        let experiment=direct[0].clone();
        let mut menu=whole;
        if let Some(mid)=db.versions[&version].method_map_id.clone() {
            menu=Relations::flow(db,&mid,None,Some(&version));
            assert_eq!(menu.experiment_ids(),direct);
            for m in &db.method_maps[&mid].mappings{
                if let rc_core::ImplTarget::Component{lineage_id}=&m.target {
                    let part=Relations::component(db,&version,lineage_id);
                    assert!(part.experiment_ids().iter().all(|e|direct.contains(e)));
                }
            }
        }
        let expected=db.links.runs_of(&experiment).filter_map(|(id,_)|db.runs.get(id))
            .filter(|r|r.version_id==version).flat_map(|r|&r.evals)
            .map(|ev|crate::views::cards::raw_value(db,ev)).collect::<Vec<_>>();
        assert!(!expected.is_empty());
        let target=menu.experiment_target(db,&experiment).unwrap();
        assert!(matches!(&target,JumpTarget::VersionExperiment{version:v,experiment:e} if v==&version && e==&experiment));
        (target,experiment,expected)
    };
    app.choices.metric=Some("stale".into());
    app.apply_jump(id);
    assert_eq!(app.page,Page::Experiments);
    assert_eq!(app.focus.as_ref().and_then(Focus::version),Some(version.as_str()));
    assert_eq!(app.choices.experiment.as_ref(),Some(&experiment));
    assert_eq!(app.choices.metric,None);
    let frame=|app:&mut App| {
        ctx.run_ui(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(1280.,1480.))),
            ..Default::default()
        },|ui|app.content(ui)).shapes.into_iter().filter_map(|s|match s.shape{
            egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None
        }).collect::<Vec<_>>()
    };
    let _=frame(&mut app);
    let shown=frame(&mut app);
    for value in &expected{assert!(shown.contains(value),"missing {value}: {shown:?}");}
    assert_eq!(shown.iter().filter(|s|s.as_str()=="原始记录 →").count(),expected.len());
    eprintln!("{} => {} · {} evaluations",version,experiment,expected.len());
}

#[test]
fn scoped_menu_click_to_cards() {
    let temp=tempfile::tempdir().unwrap();
    let ctx=egui::Context::default();
    let mut app=App::new(&ctx,Options{
        space:Some(temp.path().to_owned()),demo:true,
        page:Some(crate::StartPage::Work(Page::Overview)),..Default::default()
    }).unwrap();
    let version="mv_a1";
    let caption=crate::views::tree_names::version_caption(&app.project.as_ref().unwrap().1,version);
    app.tree.show_versions();
    let frame=|app:&mut App,events|ctx.run_ui(egui::RawInput {
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(1460.,1250.))),
        events,..Default::default()
    },|ui|app.content(ui));
    let labels=|out:egui::FullOutput|out.shapes.into_iter().filter_map(|s|{
        let egui::Shape::Text(t)=s.shape else{return None};
        let r=egui::Rect::from_min_size(t.pos,t.galley.size()).intersect(s.clip_rect);
        r.is_positive().then(||(t.galley.text().to_owned(),r.center()))
    }).collect::<Vec<_>>();
    let click=|app:&mut App,pos|{
        for pressed in [true,false] {
            frame(app,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::default()
            }]);
        }
        frame(app,vec![]);
        labels(frame(app,vec![]))
    };
    frame(&mut app,vec![]);
    let home=labels(frame(&mut app,vec![]));
    let y=home.iter().find(|(txt,_)|txt.contains(&caption)).unwrap_or_else(||panic!("{caption} not in {home:?}")).1.y;
    let pos=home.iter().find(|(txt,p)|txt=="···"&&(p.y-y).abs()<6.).expect("版本的更多菜单").1;
    let menu=click(&mut app,pos);
    let open=menu.iter().find(|(t,_)|t=="查看实验").expect("查看实验").1;
    let result=click(&mut app,open);
    assert_eq!(app.page,Page::Experiments);
    assert_eq!(app.focus.as_ref().and_then(Focus::version),Some(version));
    let db=&app.project.as_ref().unwrap().1;
    let exp=app.choices.experiment.as_deref().unwrap();
    let actual=crate::views::cards::metric_groups(db,exp,Some(version)).values().sum::<usize>();
    assert!(actual>0);
    assert_eq!(result.iter().filter(|(t,_)|t=="原始记录 →").count(),actual);
}

#[test]
fn compare_two_rows_without_visiting_the_editor() {
    let root=tempfile::tempdir().unwrap();
    let ctx=egui::Context::default();
    let mut app=App::new(&ctx,Options{
        space:Some(root.path().to_owned()),demo:true,
        page:Some(crate::StartPage::Work(Page::Overview)),tab:2,..Default::default()
    }).unwrap();
    let frame=|app:&mut App,mut events:Vec<egui::Event>,modifiers|{
        events.insert(0,egui::Event::ModifiersChanged(modifiers));
        let db=&app.project.as_ref().unwrap().1;
        let mut dest=None;
        let out=ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(1050.,750.))),
            events,..Default::default()
        },|ui|{dest=app.tree.show(ui,db);});
        (out,dest)
    };
    frame(&mut app,vec![],Modifiers::NONE);
    let mut click=|name,mods|{
        let (out,_)=frame(&mut app,vec![],mods);
        let pos=row_action(&out,name);
        let mut dest=None;
        for pressed in [true,false] {
            let events=vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
                pos,button:egui::PointerButton::Primary,pressed,modifiers:mods}];
            dest=frame(&mut app,events,mods).1;
        }
        dest
    };
    assert!(click("固定切分",Modifiers::COMMAND).is_none());
    assert!(matches!(click("方案 S1",Modifiers::NONE),Some(JumpTarget::CompareExperiments(ids)) if ids==["exp_distinguish","exp_verify"]));
}
