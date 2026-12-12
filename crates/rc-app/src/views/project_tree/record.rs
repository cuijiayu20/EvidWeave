//! Edit narrative fields only. Block identities, code, figures, links and
//! measured values must survive an edit to an imported experiment.
use crate::history::{Change, Command};
use rc_core::{now_ms, new_id, Block, BlockKind, Db, Experiment, Kind};

pub(super) struct Draft {
    original: Experiment,
    record: Experiment,
    design: String,
    result: String,
}
impl Draft {
    pub fn new(e:&Experiment)->Self{
        Self{original:e.clone(),record:e.clone(),design:String::new(),result:String::new()}
    }
    pub fn fields(&mut self,ui:&mut egui::Ui){
        ui.label("实验名称");
        ui.add(egui::TextEdit::singleline(&mut self.record.title).desired_width(f32::INFINITY));
        ui.label("目的");
        ui.add(egui::TextEdit::multiline(&mut self.record.purpose).desired_width(f32::INFINITY).desired_rows(2));
        for (heading,blocks,extra) in [
            ("实验设计",&mut self.record.design,&mut self.design),
            ("结果记录",&mut self.record.result,&mut self.result)
        ]{
            ui.push_id(heading,|ui|{
                ui.strong(heading);
                for block in blocks.iter_mut(){
                    ui.push_id(&block.id,|ui|{
                        if block.kind==BlockKind::Code{
                            ui.collapsing("查看已有代码",|ui|{ui.monospace(&block.text);});
                        }else{
                            ui.add(egui::TextEdit::multiline(&mut block.text).desired_rows(2).desired_width(f32::INFINITY));
                        }
                    });
                }
                ui.add(egui::TextEdit::multiline(extra).hint_text(if blocks.is_empty(){"在这里填写"}else{"追加一段（可选）"})
                    .desired_rows(if blocks.is_empty(){2}else{1}).desired_width(f32::INFINITY));
            });
        }
        ui.weak("只修改文字记录。运行、原始评测和比较数值保持不变。");
    }
    pub fn command(&self,db:&Db)->Result<Command,&'static str>{
        if db.experiments.get(&self.original.id)!=Some(&self.original){return Err("实验已更新，请重新打开后再编辑。");}
        let mut e=self.record.clone();
        e.title=e.title.trim().to_owned();
        if e.title.is_empty(){return Err("请填写实验名称。");}
        for (blocks,text) in [(&mut e.design,&self.design),(&mut e.result,&self.result)]{
            if !text.trim().is_empty(){
                blocks.push(Block{id:format!("blk_{}",new_id(Kind::Experiment)),kind:BlockKind::Paragraph,text:text.trim().to_owned()});
            }
        }
        if self.original==e{return Err("尚未修改记录。");}
        e.updated_at=now_ms();
        Ok(Command::new(db,"编辑实验记录",vec![Change::put(db,e)]))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn edits_preserve_existing_blocks_and_undo_all_text_changes(){
        let dir=tempfile::tempdir().unwrap();
        let (space,_)=rc_core::Store::init_space(dir.path(),"实验记录").unwrap();
        let (store,mut db)=rc_core::workspace::create_demo(&space).unwrap();
        let base=db.experiments["exp_verify"].clone();
        let runs=db.runs.clone();
        let mut d=Draft::new(&base);
        d.result="追加说明".into();
        d.record.purpose="待验证".into();
        let mut h=crate::history::History::default();
        let cmd=d.command(&db).unwrap();
        h.submit(&store,&mut db,cmd).unwrap();
        let saved=&store.load().unwrap().0.experiments["exp_verify"];
        assert_eq!(&saved.result[..base.result.len()],base.result.as_slice());
        assert_eq!(saved.result.last().unwrap().text,"追加说明");
        assert_eq!(saved.design,base.design);
        assert_eq!(saved.figures,base.figures);
        assert_eq!(db.runs,runs);
        assert!(d.command(&db).is_err());
        h.step(false,&store,&mut db).unwrap();
        assert_eq!(db.experiments["exp_verify"],base);
    }
}
