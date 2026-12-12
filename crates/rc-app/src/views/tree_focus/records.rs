//! Context menus have a smaller scope than navigation. Never traverse an entire
//! version, experiment or paper just because it owns the selected card.
use super::*;
use crate::views::reasoning::model::Graph;
use rc_core::ImplTarget;

impl Relations {
    fn complete(&mut self, db: &Db) {
        for run in self.whole_runs.iter().filter_map(|id|db.runs.get(id)) {
            self.evaluations.extend(run.evals.iter().map(|e|e.eval_id.clone()));
        }
        self.comparisons.sort();
        self.comparisons.dedup();
        self.research.retain(|id,_|research_item(db,id).is_some());
    }

    fn record(&mut self, db: &Db, id: &Id) {
        if db.experiments.contains_key(id) {
            add(&mut self.experiments,id,"关联实验");
        } else if db.versions.contains_key(id) {
            add(&mut self.versions,id,"关联版本");
        } else if research_item(db,id).is_some() {
            add(&mut self.research,id,"直接关联");
        }
    }

    pub(crate) fn research_cards(db: &Db, graph: &Graph, anchors: &[Id]) -> Self {
        let mut out = Self::default();
        let ids = anchors.iter().collect::<BTreeSet<_>>();
        for ((a,b),_) in &graph.edges {
            if ids.contains(a) { out.record(db,b); }
            if ids.contains(b) { out.record(db,a); }
        }
        for l in db.links.iter() {
            let other = if ids.contains(&l.from) { &l.to }
                else if ids.contains(&l.to) { &l.from } else { continue };
            out.record(db,other);
            if rc_core::Kind::of_id(other) == Some(rc_core::Kind::Lineage) {
                for v in db.versions.keys().filter(|v|component_title(db,v,other).is_some()) {
                    out.components.insert((v.clone(),other.clone()),l.role.label());
                }
            }
            if db.runs.contains_key(other) {
                out.evidence(db,std::slice::from_ref(other),false);
            }
        }
        for id in anchors {
            if let Some(o) = db.observations.get(id) { out.evidence(db,&o.evidence,false); }
            if let Some(v) = db.verdicts.get(id) { out.evidence(db,&v.evidence,false); }
            if db.experiments.contains_key(id) {
                out.comparisons.extend(db.comparisons.values()
                    .filter(|c| c.experiment_ids(db).contains(id)).map(|c|c.id.clone()));
            }
        }
        if let [only] = anchors {
            out.experiments.remove(only);
            out.research.remove(only);
        }
        out.complete(db);
        out
    }

    pub(crate) fn results(db: &Db, evidence: &[Id], origin: Option<&str>) -> Self {
        let mut out = Self::default();
        if let Some(e) = origin { add(&mut out.experiments,e,"所属实验"); }
        out.evidence(db,evidence,origin.is_none());
        out.complete(db);
        let cited = |refs: &[Id]| refs.iter().any(|r|
            evidence.contains(r) || out.evaluations.contains(r));
        for o in db.observations.values() {
            if cited(&o.evidence) && origin.is_none_or(|e|o.experiment_ids.is_empty()
                || o.experiment_ids.iter().any(|owned|owned==e)) {
                add(&mut out.research,&o.id,"引用此结果");
            }
        }
        for v in db.verdicts.values() {
            if cited(&v.evidence) && origin.is_none_or(|e|e == v.experiment_id) {
                add(&mut out.research,&v.id,"引用此结果");
            }
        }
        for c in db.comparisons.values() {
            if !evidence.contains(&c.id) && c.eval_ids().any(|ev|evidence.contains(ev)
                || db.find_eval(ev).is_some_and(|(r,_)|out.whole_runs.contains(&r.id)))
                && origin.is_none_or(|e|c.experiment_ids(db).iter().any(|id|id == e)) {
                out.comparisons.push(c.id.clone());
            }
        }
        if evidence.len()==1 { out.comparisons.retain(|id| !evidence.contains(id)); }
        out
    }

    pub(crate) fn component(db: &Db, vid: &Id, lin: &Id) -> Self {
        let mut out = Self::default();
        let Some(snap) = db.snapshot_of_version(vid) else { return out; };
        if !snap.components.iter().any(|c| c.lineage_id == *lin) { return out; }
        add(&mut out.versions,vid,"所在版本");
        for eid in db.links.sources(lin,Role::Investigates) {
            add(&mut out.experiments,eid,"直接研究此组件");
        }
        for id in db.links.sources(lin,Role::Concerns) {
            add(&mut out.research,id,"涉及组件");
        }
        for id in db.links.targets(lin,Role::RelatedComponent) {
            for v in db.versions.keys().filter(|v|component_title(db,v,id).is_some()) {
                out.components.insert((v.clone(),id.clone()),"手动关联");
            }
        }
        for edge in &snap.edges {
            let other = if edge.from_lin == *lin { &edge.to_lin }
                else if edge.to_lin == *lin { &edge.from_lin } else { continue };
            out.components.insert((vid.clone(),other.clone()),"相连组件");
        }
        for m in db.method_maps.values() {
            for item in &m.mappings {
                if item.version_id == *vid && matches!(&item.target,
                    ImplTarget::Component{lineage_id} if lineage_id==lin) {
                    out.nodes.insert((m.id.clone(),item.node_id.clone()));
                }
            }
        }
        for a in db.anomalies.values().filter(|a|a.observed_lineage_id.as_ref()==Some(lin)) {
            if db.runs.get(&a.run_id).is_some_and(|r|r.version_id==*vid) {
                out.runs.insert(a.run_id.clone());
                for ph in db.links.targets(&a.id,Role::Exhibits) {
                    add(&mut out.research,ph,"组件上的现象");
                }
            }
        }
        out
    }

    pub(crate) fn operator(db: &Db, vid: &Id, lin: &Id, graph: &Id, node: &Id) -> Self {
        let mut out = Self::default();
        out.components.insert((vid.clone(),lin.clone()),"所属组件");
        let on_version = |r: &str| db.runs.get(r).is_some_and(|run|run.version_id == *vid);
        for trace in db.traces.values() {
            if trace.graph_id == *graph && trace.node_stats.contains_key(node) && on_version(&trace.run_id) {
                out.runs.insert(trace.run_id.clone());
            }
        }
        for a in db.anomalies.values() {
            if a.observed_graph_node.as_ref()==Some(node) && a.observed_lineage_id.as_ref()==Some(lin)
                && on_version(&a.run_id) { out.runs.insert(a.run_id.clone()); }
        }
        out
    }

    pub(crate) fn step(db: &Db, mid: &Id, nid: &Id) -> Self {
        let mut out = Self::default();
        let Some(map) = db.method_maps.get(mid) else { return out; };
        for edge in &map.edges {
            if edge.from == *nid { out.nodes.insert((mid.clone(),edge.to.clone())); }
            if edge.to == *nid { out.nodes.insert((mid.clone(),edge.from.clone())); }
        }
        for m in map.mappings.iter().filter(|m| m.node_id == *nid) {
            add(&mut out.versions,&m.version_id,"步骤映射");
            if let ImplTarget::Component{lineage_id} = &m.target {
                out.components.insert((m.version_id.clone(),lineage_id.clone()),"步骤实现");
                for eid in db.links.sources(lineage_id,Role::Investigates) {
                    add(&mut out.experiments,eid,"直接研究此步骤的组件");
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Db {
        let dir = tempfile::tempdir().unwrap();
        let (space,_) = rc_core::Store::init_space(dir.path(),"关联记录").unwrap();
        rc_core::workspace::create_demo(&space).unwrap().1
    }

    #[test]
    fn one_card_does_not_inherit_its_neighbours_other_links() {
        let db = demo();
        let graph = Graph::build(&db);
        let records = Relations::research_cards(&db,&graph,&["h_sol_1".into()]);
        assert!(records.experiments.contains_key("exp_verify"));
        assert!(records.research.contains_key("q_sci_1"));
        assert!(!records.research.contains_key("gap_boundaries"));
        assert!(records.runs.is_empty() && records.comparisons.is_empty());
        let whole = Relations::research_cards(&db,&graph,&["h_sol_1".into(),"q_sci_1".into(),"exp_verify".into()]);
        assert!(whole.research.contains_key("gap_boundaries"));
        assert!(whole.runs.contains("run_a2"));
    }

    #[test]
    fn result_card_keeps_only_cited_evaluations() {
        let db = demo();
        let card = Relations::results(&db,&["cmp_budget".into()],Some("exp_distinguish"));
        assert_eq!(card.evaluations,db.comparisons["cmp_budget"].eval_ids().cloned().collect());
        assert_eq!(card.experiment_ids(),["exp_distinguish"]);
        assert!(!card.comparisons.contains(&"cmp_full".into()));
        let record = Relations::results(&db,&["eval_a2_lat".into()],Some("exp_verify"));
        assert_eq!(record.evaluations.len(),1);
        assert!(!record.research.contains_key("vd_sol_b"));
        assert!(record.research.contains_key("vd_sol_a"));
    }

    #[test]
    fn step_and_component_do_not_import_every_run_of_the_model_version() {
        let db = demo();
        let lin = "lin_a_ret".to_owned();
        let version = "mv_a0".to_owned();
        let component = Relations::component(&db,&version,&lin);
        assert!(!component.experiments.contains_key("exp_verify"));
        assert!(component.research.contains_key("h_cause_budget"));
        assert!(!component.research.contains_key("h_cause_boundary"));
        let map = &db.method_maps["mm_retrieval_flow"];
        let step = Relations::step(&db,&map.id,&"mn_retrieve".into());
        assert!(step.runs.is_empty());
        assert!(step.comparisons.is_empty());
        assert!(!step.nodes.iter().any(|(_,n)|n=="mn_retrieve"));
    }
}
