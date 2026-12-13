//! Compare measured outcomes, not the improvements against two unrelated baselines.
//! A shared, validated reference can connect two saved comparisons. Identical
//! counts, titles or model IDs alone never establish common sample coverage.
use super::*;


#[derive(Clone)]
struct Outcome {
    key:Card,
    name:String,
    condition:String,
    side:String,
    context:String,
    value:Option<f64>,
    unit:String,
    reference:BTreeSet<Id>,
    measured:BTreeSet<Id>,
    direction:String,
}

fn context(db:&Db,ev:&rc_core::EvalRecord)->String {
    let name=db.datasets.get(&ev.dataset_id).map_or(&ev.dataset_id,|ds|&ds.name);
    format!("{}   ·   {}   ·   {}",name,ev.protocol,results::samples(ev.sample_count))
}

fn saved(db:&Db,c:&Comparison)->Option<Outcome>{
    let (_,ev)=c.right.first().and_then(|e|db.find_eval(e))?;
    let a=c.analyze(db);
    a.delta?;
    Some(Outcome{
        key:Card::Metric(c.id.clone()),name:c.title.clone(),
        condition:results::condition(db,ev),side:results::side_title(db,&c.right),
        context:context(db,ev),value:a.right_mean,unit:c.unit.clone(),
        reference:c.left.iter().cloned().collect(),
        measured:c.right.iter().cloned().collect(),direction:c.direction.clone(),
    })
}

#[cfg(test)]
fn outcomes(db:&Db,id:&str)->Vec<Outcome>{scoped_outcomes(db,id,None)}

fn scoped_outcomes(db:&Db,id:&str,version:Option<&str>)->Vec<Outcome>{
    let mut options=Vec::new();
    let mut covered=BTreeSet::new();
    for c in metrics(db,id,version) {
        if version.is_some_and(|v| !c.right.iter().all(|i|rc_core::card_library::relations::owns_eval(db,v,id,i))) {continue;}
        if let Some(row)=saved(db,c) {
            if c.right.len()==1 {covered.insert(c.right[0].clone());}
            options.push(row);
        }
    }
    // Uncompared experiments can be read and placed on the same canvas too.
    for r in rc_core::card_library::relations::comparison_runs(db,id,version){
        for ev in &r.evals{
            if covered.contains(&ev.eval_id){continue;}
            let side=results::short_run(db,r);
            let condition=results::condition(db,ev);
            options.push(Outcome{
                key:Card::Evaluation(r.id.clone(),ev.eval_id.clone()),
                name:format!("{condition} · {side}"),side,condition,context:context(db,ev),
                value:ev.value.is_finite().then_some(ev.value),
                unit:results::raw_unit(db,ev).unwrap_or_default().into(),reference:BTreeSet::new(),
                measured:BTreeSet::from([ev.eval_id.clone()]),direction:String::new(),
            });
        }
    }
    options
}

#[derive(Debug,PartialEq)]
enum Match {
    Difference(f64,String),
    Shared,
    Separate(&'static str),
}

fn compare(a:&Outcome,b:&Outcome)->Match{
    use Match::*;
    if a.measured==b.measured { return Shared; }
    if !a.measured.is_disjoint(&b.measured){return Separate("两组结果共用了部分评测");}
    if a.reference.is_empty() || b.reference.is_empty(){return Separate("原始评测尚未确认共同样本范围");}
    if a.condition!=b.condition {return Separate("指标或测试范围不同");}
    if a.unit.is_empty() || a.unit!=b.unit {return Separate("结果单位缺失或不同");}
    if a.reference!=b.reference{return Separate("两项结果没有共同的参照评测");}
    let (Some(x),Some(y))=(a.value,b.value) else {return Separate("缺少有效实测值")};
    let d=(y-x)*if a.unit=="fraction"{100.}else{1.};
    if !d.is_finite(){return Separate("差值超出显示范围");}
    Difference(d,if matches!(a.unit.as_str(),"fraction"|"percent"){"个百分点".into()}else{a.unit.clone()})
}

fn difference_label(d:f64,unit:&str)->String{
    if d==0. { return "A 和 B 的实测值相同".into(); }
    let word=if d>0. {"高"}else{"低"};
    let amount=difference(d.abs(),unit);
    format!("B 比 A {word} {}",amount.trim_start_matches('+'))
}

// Suggest experiments based on the selected measurement, in project order.
// Never recommend an experiment just because it reused the same data.
fn suggestions(db:&Db,source:&Outcome)->BTreeSet<Id>{
    let mut ids=BTreeSet::new();
    if source.reference.is_empty(){return ids;}
    for c in db.comparisons.values() {
        if c.left.len()!=source.reference.len() || !c.left.iter().all(|id|source.reference.contains(id)){continue;}
        if saved(db,c).is_some_and(|row|matches!(compare(source,&row),Match::Difference(..))){
            ids.extend(owners(db,c));
        }
    }
    ids
}

#[derive(Default)]
struct Slot {
    experiment:Option<Id>,
    version:Option<Id>,
    choice:Option<Card>,
    manual:bool,
    query:String,
    result_query:String,
}

impl Slot{
    fn index(&self,options:&[Outcome])->Option<usize>{
        self.choice.as_ref().and_then(|key|options.iter().position(|o|&o.key==key))
    }
}

// A manual choice is sticky. Prefer the first compatible documented pair in
// record order. Never choose a pair on the basis of the size of its effect.
fn align(slots:&mut[Slot],data:&[Vec<Outcome>]){
    for (slot,rows) in slots.iter_mut().zip(data){
        if slot.index(rows).is_none(){slot.choice=rows.first().map(|r|r.key.clone());slot.manual=false;}
    }
    let [a,b,..]=slots else{return};
    if a.manual && b.manual {return;}
    let ai=a.index(&data[0]);let bi=b.index(&data[1]);
    let mut fallback=None;
    // Do not cross-join two large lists of raw evaluations.
    let mut raw=std::collections::BTreeMap::new();
    for (j,y) in data[1].iter().enumerate(){
        if !b.manual || Some(j)==bi {raw.entry((&y.condition,&y.unit,&y.context)).or_insert(j);}
    }
    for (i,x) in data[0].iter().enumerate(){
        if a.manual && Some(i)!=ai{continue;}
        if fallback.is_none(){
            if let Some(j)=raw.get(&(&x.condition,&x.unit,&x.context)){fallback=Some((i,*j));}
        }
        if x.reference.is_empty(){continue;}
        for (j,y) in data[1].iter().take_while(|o|!o.reference.is_empty()).enumerate(){
            if b.manual && Some(j)!=bi{continue;}
            if matches!(compare(x,y),Match::Difference(..)){
                a.choice=Some(x.key.clone());b.choice=Some(y.key.clone());return;
            }
        }
    }
    if let Some((i,j))=fallback {
        a.choice=Some(data[0][i].key.clone());b.choice=Some(data[1][j].key.clone());
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn sample()->Db{
        let dir=tempfile::tempdir().unwrap();
        let (space,_)=Store::init_space(dir.path(),"实验结果").unwrap();
        rc_core::workspace::create_demo(&space).unwrap().1
    }
    #[test]
    fn only_validated_results_with_shared_reference_have_a_difference(){
        let db=sample();
        let mut a=outcomes(&db,"exp_distinguish").into_iter().find(|o|o.key.id()=="cmp_budget").unwrap();
        let mut b=a.clone();
        assert_eq!(compare(&a,&b),Match::Shared);
        b.measured=BTreeSet::from(["other".into()]);
        a.value=Some(0.4);b.value=Some(0.5);
        assert!(matches!(compare(&a,&b),Match::Difference(d,u) if (d-10.).abs()<1e-8 && u=="个百分点"));
        assert!(matches!(compare(&b,&a),Match::Difference(d,_) if (d+10.).abs()<1e-8));
        b.unit="percent".into();
        assert!(matches!(compare(&a,&b),Match::Separate(_)));
        b.unit=a.unit.clone();b.reference=BTreeSet::from(["different".into()]);
        assert!(matches!(compare(&a,&b),Match::Separate(_)));
        b.reference.clear();
        assert!(matches!(compare(&a,&b),Match::Separate(_)));
    }
    #[test]
    fn suggested_pairs_have_evidence_and_the_label_uses_the_right_sign(){
        let mut db=sample();
        let a=saved(&db,&db.comparisons["cmp_budget"]).unwrap();
        let b=saved(&db,&db.comparisons["cmp_full"]).unwrap();
        assert!(matches!(compare(&a,&b),Match::Difference(..)));
        let before=suggestions(&db,&a);
        let owners=db.comparisons["cmp_full"].experiment_ids(&db);
        assert!(!owners.is_empty() && owners.iter().all(|e|before.contains(e)));
        db.comparisons.get_mut("cmp_full").unwrap().coverage.clear();
        assert!(saved(&db,&db.comparisons["cmp_full"]).is_none());
        assert_eq!(difference_label(-0.0482,"个百分点"),"B 比 A 低 0.0482 个百分点");
        assert_eq!(difference_label(0.0482,"个百分点"),"B 比 A 高 0.0482 个百分点");
        assert_eq!(difference_label(0.0,"次"),"A 和 B 的实测值相同");
    }
    #[test]
    fn manual_selection_and_raw_results_survive_without_saved_comparisons(){
        let mut db=sample();
        db.comparisons.clear();
        let data=[outcomes(&db,"exp_verify"),outcomes(&db,"exp_distinguish")];
        assert!(!data[0].is_empty() && !data[1].is_empty());
        let mut slots=vec![Slot::default(),Slot::default()];
        let key=data[0].last().unwrap().key.clone();
        slots[0].choice=Some(key.clone());slots[0].manual=true;
        align(&mut slots,&data);
        assert_eq!(slots[0].choice,Some(key));
        assert!(data.iter().flatten().all(|o|o.reference.is_empty()));
    }
}
