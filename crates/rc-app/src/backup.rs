//! 手动备份空间，网络传输与压缩工作均在后台运行。
mod archive;
mod controls;
mod dav;
mod tables;

use crate::settings;
use dav::Server;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

type JobResult = Result<Completed, String>;

#[derive(Default, Serialize, Deserialize)]
struct Connection {
    address: String,
    username: String,
}

enum Completed {
    Listed(Vec<String>),
    Uploaded(String),
    Saved(PathBuf),
    Tables(PathBuf,usize,usize),
    Restored(PathBuf),
}

pub struct BackupPage {
    config: Connection,
    password: String,
    names: Vec<String>,
    selected: Option<String>,
    restored: Option<PathBuf>,
    note: String,
    output: Option<PathBuf>,
    busy: Option<Receiver<JobResult>>,
}

impl Default for BackupPage {
    fn default() -> Self {
        let config = fs::read(settings::data_dir().join("webdav.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            config,
            password: String::new(),
            names: Vec::new(),
            selected: None,
            restored: None,
            note: String::new(),
            output:None,
            busy: None,
        }
    }
}

impl BackupPage {
    fn start<F>(&mut self, ctx: &egui::Context, title: &str, job: F)
    where
        F: FnOnce(Server) -> Result<Completed, Box<dyn std::error::Error + Send + Sync>>
            + Send
            + 'static,
    {
        let server = match Server::new(&self.config.address, &self.config.username, &self.password)
        {
            Ok(s) => s,
            Err(e) => {
                self.note = e.to_string();
                return;
            }
        };
        // Only the validated address and username are serialized. Passwords stay in memory.
        let dir = settings::data_dir();
        let save = (|| -> Result<(), Box<dyn std::error::Error>> {
            fs::create_dir_all(&dir)?;
            let mut f = tempfile::NamedTempFile::new_in(&dir)?;
            serde_json::to_writer(f.as_file_mut(), &self.config)?;
            f.persist(dir.join("webdav.json"))?;
            Ok(())
        })();
        if let Err(e) = save {
            self.note = format!("连接设置保存失败：{e}");
            return;
        }
        self.launch(ctx,title,move ||job(server));
    }

    fn launch<F>(&mut self, ctx:&egui::Context, title:&str, job:F)
    where F:FnOnce()->Result<Completed,Box<dyn std::error::Error+Send+Sync>> +Send+'static {
        self.output=None;
        self.restored=None;
        let (tx, rx) = mpsc::channel();
        self.busy = Some(rx);
        self.note = title.to_string();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job().map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self) {
        let Some(rx) = &self.busy else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("后台任务意外中断，请重试。".into()),
        };
        self.busy = None;
        match result {
            Ok(Completed::Listed(names)) => {
                self.selected = names.first().cloned();
                self.names = names;
                self.note = if self.names.is_empty() {
                    "连接成功，这个目录还没有研脉备份。".into()
                } else {
                    format!("找到 {} 份备份。", self.names.len())
                };
            }
            Ok(Completed::Uploaded(name)) => {
                self.names.retain(|n| n != &name);
                self.names.insert(0, name.clone());
                self.selected = Some(name.clone());
                self.note = format!("备份已上传：{}", dav::display_name(&name));
            }
            Ok(Completed::Saved(path)) => {
                self.note = "备份已导出并通过恢复校验".into();
                self.output=Some(path);
            }
            Ok(Completed::Tables(path,experiments,rows)) => {
                self.note = format!("已导出 {experiments} 项实验和 {rows} 条评测");
                self.output=Some(path);
            }
            Ok(Completed::Restored(path)) => {
                self.note = format!("恢复完成：{}", path.display());
                self.restored = Some(path);
            }
            Err(reason) => self.note = format!("操作失败：{reason}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{workspace, Store};

    fn example(root: &Path) -> PathBuf {
        let space_dir = root.join("space");
        let (space, _) = Store::init_space(&space_dir, "研究与证据").unwrap();
        let (store, mut db) =
            workspace::create_project(&space, &root.join("one/project"), "第一个外部项目").unwrap();
        let external = root.join("linked-data");
        fs::create_dir(&external).unwrap();
        fs::write(external.join("raw-document.txt"), "external-only bytes").unwrap();
        rc_core::materials::link_folder_material(&store, &mut db, &external).unwrap();
        let zip = root.join("material.zip");
        rc_core::testutil::write_zip_from_dir(&external, &zip).unwrap();
        rc_core::materials::import_zip_material(&store, &mut db, &zip).unwrap();
        workspace::create_project(&space, &root.join("two/project"), "第二个外部项目").unwrap();
        let private = root.join("one/project");
        fs::create_dir_all(private.join(".git")).unwrap();
        fs::write(private.join(".git/private"), "私有仓库").unwrap();
        fs::write(private.join(".env"), "测试用的私有配置").unwrap();
        fs::create_dir_all(private.join("artifacts")).unwrap();
        fs::write(private.join("artifacts/weights.bin"), "模型权重").unwrap();
        space_dir
    }

    fn check_copy(path: &Path) {
        let (db, issues) = Store::new(path).load().unwrap();
        assert!(issues.is_empty());
        let space = db.space.unwrap();
        assert_eq!(space.projects.len(), 2);
        let mut names = Vec::new();
        for item in space.projects {
            let dir = path.join(&item.path);
            assert!(dir.starts_with(path));
            assert!(!dir.join(".git").exists());
            assert!(!dir.join(".env").exists());
            assert!(!dir.join("artifacts/weights.bin").exists());
            let store = Store::new(dir);
            let (db, issues) = store.load().unwrap();
            assert!(issues.is_empty());
            let project = db.project.unwrap();
            if project.name == "第一个外部项目" {
                assert_eq!(db.materials.len(), 2);
                for material in db.materials.values() {
                    assert!(rc_core::materials::load_manifest(&store, &material.id).is_some());
                    match material.kind {
                        rc_core::MaterialKind::Folder => {
                            assert_eq!(
                                Path::new(&material.path),
                                path.parent()
                                    .unwrap()
                                    .join("linked-data")
                                    .canonicalize()
                                    .unwrap()
                            );
                            assert!(!store.root().join("linked-data").exists());
                        }
                        rc_core::MaterialKind::Zip => {
                            let file = store.root().join(&material.path).join("raw-document.txt");
                            assert_eq!(fs::read_to_string(&file).unwrap(), "external-only bytes");
                            assert!(fs::metadata(file).unwrap().permissions().readonly());
                        }
                    }
                }
            }
            names.push(project.name);
        }
        names.sort();
        assert_eq!(names, ["第一个外部项目", "第二个外部项目"]);
    }

    #[test]
    fn portable_spaces_restore_without_touching_sources_and_reject_corruption() {
        let test = tempfile::tempdir().unwrap();
        let space = example(test.path());
        let arc = test.path().join("archive");
        assert_eq!(archive::pack(&space, &arc).unwrap(), "研究与证据");
        let original = fs::read(space.join("space.json")).unwrap();
        let copy = archive::restore(&arc, test.path(), "案例").unwrap();
        check_copy(&copy);
        assert!(space.join("space.json").exists());
        assert_eq!(original, fs::read(space.join("space.json")).unwrap());
        assert_ne!(copy, archive::restore(&arc, test.path(), "案例").unwrap());
        let f = fs::OpenOptions::new().write(true).open(&arc).unwrap();
        f.set_len(f.metadata().unwrap().len() - 7).unwrap();
        drop(f);
        let before = fs::read_dir(test.path()).unwrap().count();
        assert!(archive::restore(&arc, test.path(), "案例").is_err());
        assert_eq!(before, fs::read_dir(test.path()).unwrap().count());
    }

    #[test]
    fn progress19_restore_relationships_and_conditions() {
        use rc_core::{research::Conditions, Kind, Layer, Link, Role, RunContext};
        let tmp = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(tmp.path().join("origin"), "研究进展").unwrap();
        let (project, mut db) = workspace::create_demo(&space).unwrap();
        for link in [
            Link::new("sol_1", Role::BasedOn, "h_cause_boundary"),
            Link::new("obs_cross_0", Role::OnSlice, "sl_cross_boundary").with_target_rev(1),
        ] {
            db.links.insert_checked(link, Layer::Project).unwrap();
        }
        project.save_links(&db.links).unwrap();
        let ctx = RunContext {
            id: rc_core::new_id(Kind::RunContext),
            run_id: "run_a0".into(),
            conditions: Conditions {
                repeats: "同配置完整重跑".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        project.save(&ctx).unwrap();
        let (csv, _, _) = tables::export(space.root(), tmp.path()).unwrap();
        let rels = fs::read_to_string(csv.join("卡片联系.csv")).unwrap();
        assert!(rels.contains("方案依据") && rels.contains("适用切片"));
        let packed = archive::export_local(space.root(), tmp.path()).unwrap();
        let restored = archive::restore(&packed, tmp.path(), "恢复").unwrap();
        let member = Store::new(&restored)
            .load()
            .unwrap()
            .0
            .space
            .unwrap()
            .projects
            .remove(0);
        let recovered = Store::new(restored.join(member.path)).load().unwrap().0;
        assert_eq!(recovered.run_contexts[&ctx.id], ctx);
        assert_eq!(recovered.links.to_jsonl(), db.links.to_jsonl());
        assert_eq!(recovered.predictions, db.predictions);
    }

    #[test]
    fn studio_document_and_comparison_survive_backup_and_undo() {
        use rc_core::studio::{self,Content,Document,Scene,Edit,Point};
        let dir=tempfile::tempdir().unwrap();
        let (space,_)=Store::init_space(dir.path().join("canvas"),"画布").unwrap();
        let (store,mut db)=workspace::create_demo(&space).unwrap();

        let mut history=rc_core::history::History::default();
        let e="exp_verify".to_string();
        let f=studio::fresh();
        let mut bytes=std::io::Cursor::new(Vec::new());
        image::RgbImage::new(10,10).write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        let path=studio::import_image(store.root(),bytes.get_ref()).unwrap();
        let doc=Document{properties:vec![("评测".into(),"保留".into())],blocks:vec![
            Content::Paragraph("实验笔记".into()),Content::Heading("验证".into()),Content::Picture(path.clone()),
            Content::Formula("x^2".into()),Content::Table(vec![vec!["实测".into()]]),Content::Mention("exp_distinguish".into())]};
        let scene=Scene::Mixed;
        for op in [
            Edit::Place(e.clone(),Point{x:4.,y:10.}),
            Edit::New{id:f.clone(),title:"验证".into(),tool:Some(studio::Tool::Compare),inputs:vec![e.clone()],at:Point{x:356.,y:2.}},
            Edit::Connect{src:"exp_distinguish".into(),dst:f.clone(),add:true},
            Edit::Write{id:e.clone(),original:Document::default(),doc:doc.clone(),title:None},
            Edit::Remove(e.clone())
        ] {
            let st=&db.project.as_ref().unwrap().studio;
            let graph=rc_core::studio::Library::new(&db,&Default::default(),st);
            let cmd=st.apply(&db,&graph,scene,None,op).unwrap();
            history.submit(&store,&mut db,cmd).unwrap();
        }
        assert!(db.experiments.contains_key(&e));
        assert_eq!(db.project.as_ref().unwrap().studio.documents[&e],doc);
        history.step(false,&store,&mut db).unwrap();
        let mut from=db.project.as_ref().unwrap().studio.clone();
        assert!(from.board(scene).contains_key(&e));
        assert_eq!(from.functions[&f].len(),2);
        let outer=studio::fresh();
        let inner=studio::fresh();
        let second="exp_distinguish".to_string();
        let apply=|db:&mut rc_core::Db,history:&mut rc_core::history::History,parent:Option<&str>,op:Edit|{
            let st=&db.project.as_ref().unwrap().studio;
            let g=studio::Library::new(db,&Default::default(),st);
            let command=st.apply(db,&g,scene,parent,op)?;
            history.submit(&store,db,command)
        };
        assert!(from.board(scene).contains_key("exp_distinguish"));
        apply(&mut db,&mut history,None,Edit::Group{id:outer.clone(),title:"消融".into(),children:vec![e.clone(),second.clone()],from_lab:false}).unwrap();
        apply(&mut db,&mut history,Some(&outer),Edit::Group{id:inner.clone(),title:"第一组".into(),children:vec![e.clone(),second.clone()],from_lab:false}).unwrap();
        assert!(apply(&mut db,&mut history,Some(&inner),Edit::Place(outer.clone(),Point::default())).is_err());
        assert!(apply(&mut db,&mut history,Some(&inner),Edit::Place(inner.clone(),Point::default())).is_err());
        apply(&mut db,&mut history,Some(&outer),Edit::Spread(inner.clone())).unwrap();
        history.step(false,&store,&mut db).unwrap();
        from=db.project.as_ref().unwrap().studio.clone();
        let g=studio::Library::new(&db,&Default::default(),&from);
        assert_eq!(g.tree.children(&outer),std::slice::from_ref(&inner));
        assert!(g.tree.parents(&e).contains(&inner));
        assert!(g.tree.parents(&e).contains(&f));
        assert!(!from.board(scene).contains_key(&e));
        assert!(!g.tree.children(&e).contains(&second),"mention is not containment");
        assert_eq!(from.documents[&e],doc);
        let packed=archive::export_local(space.root(),dir.path()).unwrap();
        let restored=archive::restore(&packed,dir.path(),"副本").unwrap();
        let member=Store::new(&restored).load().unwrap().0.space.unwrap().projects.remove(0);
        let folder=restored.join(member.path);
        let live=Store::new(&folder).load().unwrap().0;
        assert_eq!(live.project.unwrap().studio,from);
        assert_eq!(fs::read(studio::image_path(&folder,&path).unwrap()).unwrap(),*bytes.get_ref());
    }

    #[test]
    fn complete_demo_retains_project_entities_and_evidence_after_restore() {
        let test = tempfile::tempdir().unwrap();
        let (space, _) = Store::init_space(test.path().join("full-demo"), "完整演示").unwrap();
        let (project, demo) = workspace::create_demo(&space).unwrap();
        let mut sample = demo.anomalies["an_cross_1"].clone();
        sample.sample_ref = format!("artifacts/error-images/{}/image.png", sample.id);
        let files = crate::views::error_image_io::attachment_paths(&sample.sample_ref).unwrap();
        fs::create_dir_all(project.root().join(&files[0]).parent().unwrap()).unwrap();
        image::RgbImage::new(16, 16).save(project.root().join(&files[0])).unwrap();
        fs::write(project.root().join(&files[1]), r#"{"name":"example.png","marks":[]}"#).unwrap();
        project.save(&sample).unwrap();
        let mut error=sample.clone();
        error.id=rc_core::new_id(rc_core::Kind::Anomaly);
        error.run_id.clear();
        error.sample_key.clear();
        error.sample_ref.clear();
        error.description="损失异常".into();
        let mut loss=rc_core::issues::ExperimentIssue::new("exp_verify",rc_core::issues::IssueKind::Loss);
        loss.actual="NaN".into();
        loss.step="epoch 5".into();
        loss.version_id="mv_a2".into();
        error.issue=Some(loss);
        project.save(&error).unwrap();
        let (csv,_,_)=tables::export(space.root(),test.path()).unwrap();
        let report=fs::read_to_string(csv.join("错误明细.csv")).unwrap();
        assert_eq!(report.matches("NaN").count(),1);
        assert_eq!(report.matches("image.png").count(),1);
        let folder=project.root().join("evidence");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("sources.json"),"[]").unwrap();
        fs::write(folder.join("validation.jsonl"),"{\"step\":1}").unwrap();
        fs::write(folder.join("private.json"),"unrelated").unwrap();
        let mut run=demo.runs["run_a1"].clone();
        run.curves_ref=Some("evidence/validation.jsonl".into());
        project.save(&run).unwrap();
        let layout=crate::views::reasoning::layout::PORTABLE_LAYOUT;
        fs::create_dir_all(project.root().join("presentation")).unwrap();
        fs::write(project.root().join(layout),r#"{"boards":{}}"#).unwrap();
        let archive=archive::export_local(space.root(),test.path()).unwrap();
        let restored = archive::restore(&archive, test.path(), "科研案例").unwrap();
        let (db, issues) = Store::new(&restored).load().unwrap();
        assert!(issues.is_empty());
        let member = db.space.unwrap().projects.into_iter().next().unwrap();
        let recovered = restored.join(member.path);
        let db = Store::new(&recovered).load().unwrap().0;
        assert_eq!(db.anomalies[&error.id],error);
        assert_eq!(rc_core::issues::for_experiment(&db,"exp_verify").len(),2);
        for file in ["evidence/validation.jsonl","evidence/sources.json",layout] {
            assert_eq!(fs::read(project.root().join(file)).unwrap(),fs::read(recovered.join(file)).unwrap());
        }
        assert!(!recovered.join("evidence/private.json").exists());
        for path in files {
            assert_eq!(fs::read(project.root().join(&path)).unwrap(), fs::read(recovered.join(&path)).unwrap());
        }
        // Compare original entity documents byte-for-byte, including evidence records and judgments.
        fn compare_dir(source: &Path, copy: &Path) {
            for entry in fs::read_dir(source).unwrap() {
                let entry = entry.unwrap();
                let peer = copy.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    compare_dir(&entry.path(), &peer);
                } else {
                    assert_eq!(fs::read(entry.path()).unwrap(), fs::read(peer).unwrap());
                }
            }
        }
        compare_dir(
            &project.root().join("entities"),
            &recovered.join("entities"),
        );
        assert_eq!(
            fs::read(project.root().join("links/links.jsonl")).unwrap(),
            fs::read(recovered.join("links/links.jsonl")).unwrap()
        );
        let (db, issues) = Store::new(recovered).load().unwrap();
        assert!(issues.is_empty());
        assert!(!db.runs.is_empty() && !db.verdicts.is_empty() && !db.claims.is_empty());
    }

    #[test]
    fn connection_rejects_embedded_credentials_and_never_serializes_password() {
        assert!(Server::new("https://user:secret@nas.test/dav/", "", "").is_err());
        assert!(Server::new("https://nas.test/dav/?token=secret", "", "").is_err());
        assert!(Server::new("http://192.168.1.42/dav/", "name", "pass").is_err());
        assert!(Server::new("http://127.0.0.1:65535/dav/", "name", "pass").is_ok());
        let config = Connection {
            address: "https://nas.test/dav/".into(),
            username: "user".into(),
        };
        let json = serde_json::to_string(&config).unwrap();
        assert!(!json.contains("password"));
        let name = dav::filename("研究空间");
        assert!(name.starts_with("evidweave-") && name.ends_with(".tar.gz"));
        let display = dav::display_name(&name);
        assert!(display.contains("研究空间") && display.contains("世界时"), "{display}");
    }

    #[test]
    #[ignore = "需设置 EVIDWEAVE_TEST_DAV 指向专用的本机 WebDAV 测试目录"]
    fn loopback_server_upload_list_download_restore() {
        let address = std::env::var("EVIDWEAVE_TEST_DAV").unwrap();
        assert_eq!(
            url::Url::parse(&address).unwrap().host_str(),
            Some("127.0.0.1")
        );
        let server = Server::new(&address, "test", "test-dav-pass").unwrap();
        // Reserve then close an ephemeral local port to exercise connection refusal as well as 401.
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let offline_address = format!("http://{}/", socket.local_addr().unwrap());
        drop(socket);
        let error = Server::new(&offline_address, "", "")
            .unwrap()
            .list()
            .unwrap_err()
            .to_string();
        assert!(error.contains("服务器"), "应显示中文连接失败原因：{error}");
        let bad = Server::new(&address, "test", "incorrect").unwrap();
        assert!(bad.list().is_err(), "测试端点必须要求认证");
        let temp = tempfile::tempdir().unwrap();
        let space = example(temp.path());
        let arc = temp.path().join("source");
        let name = dav::filename(&archive::pack(&space, &arc).unwrap());
        server.upload(&name, &arc).unwrap();
        assert!(server.list().unwrap().contains(&name));
        assert!(server.upload(&name, &arc).is_err(), "重试不能覆盖已有备份");
        let downloaded = temp.path().join("downloaded");
        server.download(&name, &downloaded).unwrap();
        assert_eq!(fs::read(&arc).unwrap(), fs::read(&downloaded).unwrap());
        check_copy(&archive::restore(&downloaded, temp.path(), "往返").unwrap());
    }
}
