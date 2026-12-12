//! 手动备份空间，网络传输与压缩工作均在后台运行。
mod archive;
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

    pub fn show(&mut self, ui: &mut egui::Ui, space: &Path, info: Option<&rc_core::Space>) -> Option<PathBuf> {
        self.receive();
        let mut open = None;
        egui::ScrollArea::vertical().show(ui,|ui|{
            ui.add_enabled_ui(self.busy.is_none(),|ui|{
                let p = crate::theme::Palette::from_ui(ui);
                ui.set_max_width(ui.available_width().min(730.));
                let card=||egui::Frame::new().fill(p.panel).corner_radius(12)
                    .stroke(egui::Stroke::new(1.,p.line)).inner_margin(16);
                if let Some(space)=info {
                    ui.horizontal_wrapped(|ui|{
                        ui.strong(&space.name);
                        ui.weak(format!("{} 个项目",space.projects.len()));
                    });
                    ui.add_space(6.);
                }
                card().show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    ui.strong(crate::theme::text("空间备份",16.));
                    ui.label("保存整个空间的研究记录、卡片与连线、推理画布布局、历史和托管证据。恢复时新建独立空间，保留原件。");
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui|{
                        if ui.add(egui::Button::new(crate::theme::text("导出空间备份…",14.).color(egui::Color32::WHITE)).fill(crate::theme::BLUE).min_size(egui::vec2(138.,32.))).on_hover_text("选择保存文件夹，自动打包并校验").clicked() {
                            if let Some(parent)=settings::pick_folder(){
                                let root=space.to_owned();
                                self.launch(ui.ctx(),"正在打包并校验备份…",move || Ok(Completed::Saved(archive::export_local(&root,&parent)?)));
                            }
                        }
                        if ui.add(egui::Button::new("从文件恢复…").min_size(egui::vec2(126.,32.))).on_hover_text("先选择备份文件，再选择新空间的存放目录").clicked(){
                            if let Some(file)=settings::pick_file("选择研脉空间备份（.tar.gz），再选择恢复位置"){
                                if let Some(parent)=settings::pick_folder(){
                                    self.launch(ui.ctx(),"正在校验并恢复到新空间…",move ||Ok(Completed::Restored(archive::restore(&file,&parent,"空间")?)));
                                }
                            }
                        }
                    });
                    ui.add_space(6.);
                    ui.weak("外链材料、代码仓库、原始运行目录和模型权重需另行保存。");
                });
                ui.add_space(8.);
                card().show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    ui.strong(crate::theme::text("实验数据",16.));
                    ui.label("导出实验清单、评测明细和错误明细三张 CSV 表。共享评测只列一次，保留实验角色和评测条件。");
                    ui.add_space(6.);
                    if ui.add(egui::Button::new(crate::theme::text("导出评测表…",14.).color(p.flow)).fill(p.flow_bg).min_size(egui::vec2(126.,32.))).on_hover_text("用 Excel 或 WPS 打开。恢复空间请选择上方的备份文件").clicked(){
                        if let Some(parent)=settings::pick_folder(){
                            let root=space.to_owned();
                            self.launch(ui.ctx(),"正在导出表格…",move ||{
                                let (path,n,m)=tables::export(&root,&parent)?;
                                Ok(Completed::Tables(path,n,m))
                            });
                        }
                    }
                });
                ui.add_space(10.);
                ui.collapsing("WebDAV 服务器备份与恢复", |ui| {
                ui.strong("连接服务器");
                let mut changed=false;
                egui::Grid::new("backup-connection").num_columns(2).spacing([14.0,8.0]).show(ui,|ui|{
                    ui.label("已有备份目录的网址");
                    changed|=ui.add(egui::TextEdit::singleline(&mut self.config.address).hint_text("https://nas.example/dav/backup/").desired_width(360.0)).changed();
                    ui.end_row();
                    ui.label("账号");changed|=ui.text_edit_singleline(&mut self.config.username).changed();ui.end_row();
                    ui.label("密码");ui.add(egui::TextEdit::singleline(&mut self.password).password(true).hint_text("仅用于此次打开应用期间"));ui.end_row();
                });
                if changed {
                    self.names.clear();
                    self.selected = None;
                    self.password.clear();
                    self.note.clear();
                }
                ui.small("远程连接须使用 HTTPS。密码仅保存在本次应用会话内。");
                ui.add_space(10.0);
                ui.strong("备份当前空间");
                ui.label("包含空间内外所有登记项目的卡片、实验记录、关系、审阅历史、材料快照，以及项目引用的图表、错误图像和标注。外链目录、原始运行目录、代码仓库及模型权重保留路径。");
                if ui.button("立即备份到服务器").clicked(){
                    let root=space.to_owned();
                    self.start(ui.ctx(),"正在打包并上传当前空间…",move|server|{
                        let file=tempfile::NamedTempFile::new()?;
                        let space_name=archive::pack(&root,file.path())?;
                        let name=dav::filename(&space_name);
                        server.upload(&name,file.path())?;
                        Ok(Completed::Uploaded(name))
                    });
                }
                ui.separator();
                ui.strong("从服务器恢复");
                ui.label("先列出备份，选中一个版本，再选择保存位置。恢复会创建一个独立的新空间。");
                if ui.button("连接并列出备份").clicked(){self.start(ui.ctx(),"正在读取远端备份列表…",|server|Ok(Completed::Listed(server.list()?)));}
                for name in &self.names {
                    let label = dav::display_name(name);
                    ui.radio_value(&mut self.selected, Some(name.clone()), label).on_hover_text(name);
                }
                if ui.add_enabled(self.selected.is_some(),egui::Button::new("选择保存位置并恢复…")).clicked(){
                    if let (Some(name),Some(parent))=(self.selected.clone(),settings::pick_folder()){
                        self.start(ui.ctx(),"正在下载、校验并恢复备份…",move|server|{
                            let file=tempfile::NamedTempFile::new()?;
                            server.download(&name,file.path())?;
                            let path=archive::restore(file.path(),&parent,"空间")?;
                            Ok(Completed::Restored(path))
                        });
                    }
                }
                });
            });
            ui.add_space(10.0);
            if self.busy.is_some(){ui.spinner();}
            if !self.note.is_empty(){ui.label(&self.note);}
            if let Some(path)=&self.output {
                ui.weak(path.display().to_string());
                #[cfg(target_os="macos")]
                if ui.link("在访达中显示").clicked(){
                    if let Err(e)=std::process::Command::new("open").arg("-R").arg(path).spawn() {
                        self.note=format!("无法在访达中显示文件。{e}");
                    }
                }
            }
            if let Some(path)=&self.restored {
                if ui.button("打开已恢复的空间").clicked(){open=Some(path.clone());}
            }
        });
        open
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
        assert!(std::process::Command::new("zip")
            .current_dir(&external)
            .arg("-q")
            .arg(&zip)
            .arg("raw-document.txt")
            .status()
            .unwrap()
            .success());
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
