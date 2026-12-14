use super::*;
use crate::{
    fingerprint::fingerprint, Anomaly, Author, Baseline, BaselineComponent, Block, BlockKind,
    BorrowRef, Card, CardRole, Claim, CodeRef, ContributionAnswer, ContributionDoc, Criterion, Dataset,
    Decision, DomainCardPin, Edge, EdgeStyle, EvalRecord, Experiment, ExperimentKind, ExperimentPurpose, Gap,
    GraphNode, Hypothesis, HypothesisKind, HypothesisOrigin, ImplMapping, ImplRole, ImplTarget,
    Layer, LineageMeta, Link, MethodEdge, MethodMap, MethodMapKind, MethodNode, MethodNodeKind,
    MetricCriterion, ModelKind, ModelVersion, NoveltyKind, Paper, Phenomenon, PhenomenonLevel,
    Port, PortDir, PortRef, Pos, Provenance, ProvenanceOrigin, Question, QuestionKind,
    ReportedMetric, Run, RunRole, Slice, SnapshotEdge, Solution, Sourced, StaticComputeGraph,
    StructureSnapshot, ThresholdDir, Trace, Verdict, VerdictKind,
};
use serde_json::json;
use std::collections::BTreeMap;

/// Creates one editable V5.2 demonstration without modifying an existing project on repeated calls.
pub fn create_demo(space: &Store) -> Result<(Store, Db), StoreError> {
    require_space(space)?;
    let (mut space_db, _) = space.load()?;
    let space_id = space_db
        .space
        .as_ref()
        .ok_or_else(|| invalid("请选择空间"))?
        .id
        .clone();
    let demo_id = format!("proj_demo_{}", space_id);
    let path = space.root().join("projects/long-context-demo");
    if path.join(PROJECT_FILE).is_file() {
        let store = Store::new(&path);
        let (db, _) = store.load()?;
        if db.project.as_ref().is_none_or(|p| p.id != demo_id) {
            return Err(StoreError::Exists(path));
        }
        register_project(space, &path)?;
        return Ok((store, db));
    }

    // 1. 空间级共享领域模型 + 文献卡（按引用留版）
    let sp_dom_model_id = space.ensure_space_domain(&mut space_db)?;
    let sp_dom_root = space_db.models[&sp_dom_model_id].root_card_id.clone();

    let assump_card = Card {
        id: "card_dom_assump_1".into(),
        model_id: sp_dom_model_id.clone(),
        parent_id: Some(sp_dom_root.clone()),
        title: "固定窗口局部语义自洽假设".into(),
        component_type: Some("假设".into()),
        ports: vec![],
        fields: BTreeMap::from([(
            "假设内容".into(),
            Sourced::confirmed("假定单条证据完整落在一个固定长度分块窗口内，不跨分块边界"),
        )]),
        body: vec![Block {
            id: "blk_dom_assump_1".into(),
            kind: BlockKind::Paragraph,
            text: "传统固定分块检索假定：支持一条结论的证据完整落在一个 512-token 窗口内，单段向量即可表征完整语义。".into(),
        }],
        compute_graph_id: None,
        pos: Pos::new(280., 36.),
        role: Some(CardRole::Assumption),
        rev: 1,
        origin: Some(ProvenanceOrigin::PaperExplicit),
        supplement: false,
        criterion_target: None,
        slice_id: None,
    };
    space.save(&assump_card)?;
    space_db.put(assump_card.clone());
    let _ = space.pin_domain_revision(&mut space_db, &assump_card)?;
    let assump_pin: DomainCardPin = assump_card.to_pin();

    let route_card = Card {
        id: "card_dom_route_1".into(),
        model_id: sp_dom_model_id,
        parent_id: Some(sp_dom_root),
        title: "检索增强长文本推理路线".into(),
        component_type: Some("检索".into()),
        ports: vec![],
        fields: BTreeMap::from([(
            "代表方法".into(),
            Sourced::confirmed("DenseRAG / HybridBM25"),
        )]),
        body: vec![Block {
            id: "blk_dom_route_1".into(),
            kind: BlockKind::Paragraph,
            text: "将长文档切块建库，再按查询召回 top-k 片段送入生成器回答。".into(),
        }],
        compute_graph_id: None,
        pos: Pos::new(36., 36.),
        role: Some(CardRole::Route),
        rev: 1,
        origin: Some(ProvenanceOrigin::PaperExplicit),
        supplement: false,
        criterion_target: None,
        slice_id: None,
    };
    space.save(&route_card)?;
    space_db.put(route_card.clone());
    let _ = space_db
        .links
        .insert_checked(Link::new("card_dom_route_1", crate::Role::ReliesOn, "card_dom_assump_1"), Layer::Space);

    let paper = Paper {
        id: "paper_rag2024".into(),
        title: "Long-Context Retrieval Benchmarks: Dense vs Hybrid Baselines".into(),
        authors: "Lin et al.".into(),
        year: Some(2025),
        venue: "ACL Findings".into(),
        inspiration: "单一窗口切分会切断跨段论证，召回指标不能只看整体均值。".into(),
        idea: "对比稠密向量检索与混合 BM25 检索在 32k 长文问答上的基线表现。".into(),
        explanation: "作者认为长文性能下降主要来自噪声片段增多导致上下文注意力分散。".into(),
        material_ids: vec![],
        source: None,
        created_at: 1_730_000_000_000,
    };
    space.save(&paper)?;
    space_db.put(paper);
    let _ = space_db.links.insert_checked(
        Link::new("paper_rag2024", crate::Role::Contributes, "card_dom_route_1"),
        Layer::Space,
    );
    let _ = space_db.links.insert_checked(
        Link::new("paper_rag2024", crate::Role::Contributes, "card_dom_assump_1"),
        Layer::Space,
    );

    let demo_id_for_space = demo_id.clone();
    let project = build_project(&path, "长文本推理", |db| {
        db.project.as_mut().unwrap().id = demo_id;
        let t0 = 1_730_000_010_000_i64;

        // 2. 数据集与切片词表
        db.put(Dataset {
            id: "ds_longqa".into(),
            name: "LongMultiHopQA".into(),
            version: "1.0".into(),
            path: "data/longqa_v1.jsonl".into(),
            hash: "a1b2c3d4e5f60708".into(),
        });
        db.put(Slice {
            id: "sl_cross_boundary".into(),
            name: "跨分块边界多跳样本".into(),
            dataset_id: "ds_longqa".into(),
            dataset_version: "1.0".into(),
            version: 1,
            rule: "evidence_spans >= 2 AND span_crosses_512_boundary == true".into(),
            description: "两条必要证据被固定 512-token 分块切开的高难切片".into(),
            previous_versions: vec![],
        });
        db.put(Slice {
            id: "sl_short_control".into(),
            name: "单块内常规对照组".into(),
            dataset_id: "ds_longqa".into(),
            dataset_version: "1.0".into(),
            version: 1,
            rule: "evidence_spans == 1 AND span_len <= 400".into(),
            description: "用于检验新方案不伤常规样本表现".into(),
            previous_versions: vec![],
        });

        // 3. 保留 M1 领域与理想卡片 ID（确保所有 M1 回归测试零破坏）并补充 V5.2 角色与标准
        let stages = [
            (
                ModelKind::Domain,
                "d",
                ["固定分块", "向量召回", "生成答案"],
                ["按固定窗口切分", "取相似度最高的片段", "直接整合检索结果"],
            ),
            (
                ModelKind::Ideal,
                "i",
                ["语义分段", "跨段检索", "证据校验"],
                ["沿论证边界切分", "保留跨段依赖", "生成前核对支持证据"],
            ),
        ];
        for (kind, prefix, titles, details) in stages {
            let model = db
                .model_of_kind(kind)
                .expect("new project owns both models")
                .clone();
            let mut previous = None;
            for (i, (title, detail)) in titles.iter().zip(details.iter()).enumerate() {
                let id = format!("card_{prefix}{}", i + 1);
                let role = match (kind, i) {
                    (ModelKind::Domain, 0) => Some(CardRole::Mechanism),
                    (ModelKind::Domain, _) => Some(CardRole::Route),
                    (ModelKind::Ideal, _) => Some(CardRole::Capability),
                };
                let criterion_target = if kind == ModelKind::Ideal && i == 0 {
                    Some(MetricCriterion {
                        metric: "recall@5".into(),
                        slice_id: "sl_cross_boundary".into(),
                        slice_version: 1,
                        target: 0.85,
                        direction: ThresholdDir::Ge,
                    })
                } else {
                    None
                };
                let card = Card {
                    id: id.clone(),
                    model_id: model.id.clone(),
                    parent_id: Some(model.root_card_id.clone()),
                    title: (*title).into(),
                    component_type: Some(
                        match (kind, i) {
                            (_, 0) => "切分",
                            (_, 1) => "检索",
                            (ModelKind::Domain, _) => "生成",
                            _ => "校验",
                        }
                        .into(),
                    ),
                    ports: vec![
                        Port {
                            id: "in".into(),
                            name: "输入".into(),
                            dir: PortDir::In,
                        },
                        Port {
                            id: "out".into(),
                            name: "输出".into(),
                            dir: PortDir::Out,
                        },
                    ],
                    body: vec![Block {
                        id: format!("blk_{prefix}{i}"),
                        kind: BlockKind::Paragraph,
                        text: (*detail).into(),
                    }],
                    fields: BTreeMap::from([("处理方式".into(), Sourced::confirmed(*detail))]),
                    compute_graph_id: None,
                    pos: Pos::new(24., 20. + 116. * i as f32),
                    role,
                    rev: 1,
                    origin: Some(ProvenanceOrigin::PaperExplicit),
                    supplement: kind == ModelKind::Domain,
                    criterion_target,
                    slice_id: None,
                };
                db.put(card);
                if let Some(from) = previous {
                    db.put(Edge {
                        id: format!("edge_{prefix}{i}"),
                        model_id: model.id.clone(),
                        from: PortRef {
                            card: from,
                            port: "out".into(),
                        },
                        to: PortRef {
                            card: id.clone(),
                            port: "in".into(),
                        },
                        style: EdgeStyle::Dataflow,
                        label: None,
                    });
                }
                previous = Some(id);
            }
        }

        // 理想模型的任务条件卡与现实约束卡（带结构化延迟阈值，用于检验约束越界警示！）
        let ideal_model = db.model_of_kind(ModelKind::Ideal).unwrap().clone();
        db.put(Card {
            id: "card_i_cond".into(),
            model_id: ideal_model.id.clone(),
            parent_id: Some(ideal_model.root_card_id.clone()),
            title: "32k 跨段多跳条件".into(),
            component_type: Some("条件".into()),
            ports: vec![],
            fields: BTreeMap::new(),
            body: vec![Block {
                id: "blk_i_cond".into(),
                kind: BlockKind::Paragraph,
                text: "输入长度 32k，必要证据跨越 512-token 分块边界。".into(),
            }],
            compute_graph_id: None,
            pos: Pos::new(240., 20.),
            role: Some(CardRole::Condition),
            rev: 1,
            origin: Some(ProvenanceOrigin::Inferred),
            supplement: false,
            criterion_target: None,
            slice_id: Some("sl_cross_boundary".into()),
        });
        db.put(Card {
            id: "card_i_constraint".into(),
            model_id: ideal_model.id.clone(),
            parent_id: Some(ideal_model.root_card_id.clone()),
            title: "单次检索延迟约束".into(),
            component_type: Some("约束".into()),
            ports: vec![],
            fields: BTreeMap::from([("预算".into(), Sourced::confirmed("单次检索 <= 220 ms"))]),
            body: vec![Block {
                id: "blk_i_constraint".into(),
                kind: BlockKind::Paragraph,
                text: "在线部署要求端到端检索延迟不超过 220 ms。".into(),
            }],
            compute_graph_id: None,
            pos: Pos::new(240., 136.),
            role: Some(CardRole::Constraint),
            rev: 1,
            origin: Some(ProvenanceOrigin::Inferred),
            supplement: false,
            criterion_target: Some(MetricCriterion {
                metric: "latency_ms".into(),
                slice_id: "sl_cross_boundary".into(),
                slice_version: 1,
                target: 220.0,
                direction: ThresholdDir::Le,
            }),
            slice_id: Some("sl_cross_boundary".into()),
        });
        db.links
            .insert(Link::new("card_i1", crate::Role::Under, "card_i_cond"))
            .unwrap();
        db.links
            .insert(Link::new("card_i1", crate::Role::Under, "card_i_constraint"))
            .unwrap();
        db.links
            .insert(Link::new("card_d1", crate::Role::Claims, "card_i1"))
            .unwrap();

        let observation = "固定窗口可能把论点和证据切到不同片段。理想模型应沿论证边界分段，并在检索时保留跨段依赖。";
        db.gap_doc.body.push(Block {
            id: "blk_boundaries".into(),
            kind: BlockKind::Paragraph,
            text: observation.into(),
        });
        db.put(Gap {
            id: "gap_boundaries".into(),
            block_id: "blk_boundaries".into(),
            title: "分段边界与证据完整性".into(),
            domain_cards: vec!["card_d1".into()],
            ideal_cards: vec!["card_i1".into()],
            domain_pins: vec![assump_pin.clone()],
        });

        // 4. M2a 独立基线 A（DenseRAG）与基线 B（HybridBM25）+ 只读快照 + lin_ 注记
        db.put(Baseline {
            id: "bl_dense".into(),
            name: "DenseRAG".into(),
            summary: "固定分块 + 稠密向量检索基线（论文方法一）".into(),
            paper_only: false,
            reported_metrics: vec![ReportedMetric {
                metric: "recall@5".into(),
                slice_label: "全量长文 (论文 Table 2)".into(),
                value: Sourced::confirmed(0.76),
            }],
            root_version_id: Some("mv_a0".into()),
            created_at: t0,
        });
        db.put(Baseline {
            id: "bl_hybrid".into(),
            name: "HybridBM25".into(),
            summary: "稀疏 BM25 + 稠密混合检索基线（论文方法二）".into(),
            paper_only: false,
            reported_metrics: vec![ReportedMetric {
                metric: "recall@5".into(),
                slice_label: "全量长文 (论文 Table 2)".into(),
                value: Sourced::confirmed(0.79),
            }],
            root_version_id: Some("mv_b0".into()),
            created_at: t0 + 1,
        });

        let snap_a0 = {
            let mut s = StructureSnapshot {
                id: "snap_a0".into(),
                baseline_id: "bl_dense".into(),
                hash: String::new(),
                components: vec![
                    BaselineComponent {
                        lineage_id: "lin_a_chunk".into(),
                        parent_lineage_id: None,
                        title: "固定分块器".into(),
                        component_type: Some("切分".into()),
                        ports: vec![Port { id: "out".into(), name: "片段".into(), dir: PortDir::Out }],
                        params: BTreeMap::from([("window_tokens".into(), Sourced::confirmed(512))]),
                        code_ref: Some(CodeRef {
                            repo: "long-ctx-rag".into(),
                            commit: "a100001".into(),
                            file: "rag/chunker.py".into(),
                            symbol: "fixed_window_split".into(),
                            line: 24,
                        }),
                        static_graph_id: None,
                        default_pos: Pos::new(28., 40.),
                    },
                    BaselineComponent {
                        lineage_id: "lin_a_ret".into(),
                        parent_lineage_id: None,
                        title: "稠密检索器".into(),
                        component_type: Some("检索".into()),
                        ports: vec![
                            Port { id: "in".into(), name: "片段".into(), dir: PortDir::In },
                            Port { id: "out".into(), name: "候选".into(), dir: PortDir::Out },
                        ],
                        params: BTreeMap::from([("top_k".into(), Sourced::confirmed(5))]),
                        code_ref: Some(CodeRef {
                            repo: "long-ctx-rag".into(),
                            commit: "a100001".into(),
                            file: "rag/retriever.py".into(),
                            symbol: "DenseRetriever.search".into(),
                            line: 58,
                        }),
                        static_graph_id: Some("cg_a_ret".into()),
                        default_pos: Pos::new(280., 40.),
                    },
                    BaselineComponent {
                        lineage_id: "lin_a_gen".into(),
                        parent_lineage_id: None,
                        title: "答案生成器".into(),
                        component_type: Some("生成".into()),
                        ports: vec![Port { id: "in".into(), name: "上下文".into(), dir: PortDir::In }],
                        params: BTreeMap::new(),
                        code_ref: Some(CodeRef {
                            repo: "long-ctx-rag".into(),
                            commit: "a100001".into(),
                            file: "rag/generator.py".into(),
                            symbol: "AnswerGenerator.forward".into(),
                            line: 31,
                        }),
                        static_graph_id: None,
                        default_pos: Pos::new(532., 40.),
                    },
                    BaselineComponent {
                        lineage_id: "lin_a_ret_enc".into(),
                        parent_lineage_id: Some("lin_a_ret".into()),
                        title: "双塔查询编码器".into(),
                        component_type: Some("子模块".into()),
                        ports: vec![Port { id: "out".into(), name: "查询向量".into(), dir: PortDir::Out }],
                        params: BTreeMap::from([("encoder".into(), Sourced::confirmed("bge-large"))]),
                        code_ref: Some(CodeRef {
                            repo: "long-ctx-rag".into(),
                            commit: "a100001".into(),
                            file: "rag/retriever.py".into(),
                            symbol: "encode_query".into(),
                            line: 61,
                        }),
                        static_graph_id: None,
                        default_pos: Pos::new(40., 60.),
                    },
                    BaselineComponent {
                        lineage_id: "lin_a_ret_dot".into(),
                        parent_lineage_id: Some("lin_a_ret".into()),
                        title: "余弦打分与 Top-K".into(),
                        component_type: Some("子模块".into()),
                        ports: vec![
                            Port { id: "in".into(), name: "查询向量".into(), dir: PortDir::In },
                            Port { id: "out".into(), name: "候选片段".into(), dir: PortDir::Out },
                        ],
                        params: BTreeMap::from([("top_k".into(), Sourced::confirmed(5))]),
                        code_ref: Some(CodeRef {
                            repo: "long-ctx-rag".into(),
                            commit: "a100001".into(),
                            file: "rag/retriever.py".into(),
                            symbol: "score_chunks".into(),
                            line: 74,
                        }),
                        static_graph_id: Some("cg_a_ret_dot".into()),
                        default_pos: Pos::new(280., 60.),
                    },
                ],
                edges: vec![
                    SnapshotEdge {
                        id: "se_a0_1".into(),
                        from_lin: "lin_a_chunk".into(),
                        from_port: "out".into(),
                        to_lin: "lin_a_ret".into(),
                        to_port: "in".into(),
                        style: EdgeStyle::Dataflow,
                        label: Some("chunks".into()),
                    },
                    SnapshotEdge {
                        id: "se_a0_2".into(),
                        from_lin: "lin_a_ret".into(),
                        from_port: "out".into(),
                        to_lin: "lin_a_gen".into(),
                        to_port: "in".into(),
                        style: EdgeStyle::Dataflow,
                        label: Some("top-k".into()),
                    },
                    SnapshotEdge {
                        id: "se_a0_sub1".into(),
                        from_lin: "lin_a_ret_enc".into(),
                        from_port: "out".into(),
                        to_lin: "lin_a_ret_dot".into(),
                        to_port: "in".into(),
                        style: EdgeStyle::Dataflow,
                        label: Some("q_vec".into()),
                    },
                ],
                graphs: vec![StaticComputeGraph {
                    id: "cg_a_ret".into(),
                    lineage_id: "lin_a_ret".into(),
                    commit: "a100001".into(),
                    nodes: vec![
                        GraphNode {
                            id: "gn_embed".into(),
                            op: "EncodeQuery(bge-large)".into(),
                            code_ref: Some(CodeRef {
                                repo: "long-ctx-rag".into(),
                                commit: "a100001".into(),
                                file: "rag/retriever.py".into(),
                                symbol: "encode_query".into(),
                                line: 61,
                            }),
                        },
                        GraphNode {
                            id: "gn_dot".into(),
                            op: "MatMul(Q, K^T) / Cosine".into(),
                            code_ref: Some(CodeRef {
                                repo: "long-ctx-rag".into(),
                                commit: "a100001".into(),
                                file: "rag/retriever.py".into(),
                                symbol: "score_chunks".into(),
                                line: 74,
                            }),
                        },
                        GraphNode {
                            id: "gn_topk".into(),
                            op: "TopK(k=5)".into(),
                            code_ref: Some(CodeRef {
                                repo: "long-ctx-rag".into(),
                                commit: "a100001".into(),
                                file: "rag/retriever.py".into(),
                                symbol: "select_topk".into(),
                                line: 89,
                            }),
                        },
                    ],
                    edges: vec![
                        ("gn_embed".into(), "gn_dot".into()),
                        ("gn_dot".into(), "gn_topk".into()),
                    ],
                },
                StaticComputeGraph {
                    id: "cg_a_ret_dot".into(),
                    lineage_id: "lin_a_ret_dot".into(),
                    commit: "a100001".into(),
                    nodes: vec![
                        GraphNode {
                            id: "gn_sub_dot".into(),
                            op: "MatMul(Q, K^T) / Cosine".into(),
                            code_ref: Some(CodeRef {
                                repo: "long-ctx-rag".into(),
                                commit: "a100001".into(),
                                file: "rag/retriever.py".into(),
                                symbol: "score_chunks".into(),
                                line: 74,
                            }),
                        },
                        GraphNode {
                            id: "gn_sub_topk".into(),
                            op: "TopK(k=5)".into(),
                            code_ref: Some(CodeRef {
                                repo: "long-ctx-rag".into(),
                                commit: "a100001".into(),
                                file: "rag/retriever.py".into(),
                                symbol: "select_topk".into(),
                                line: 89,
                            }),
                        },
                    ],
                    edges: vec![("gn_sub_dot".into(), "gn_sub_topk".into())],
                }],
                created_at: t0,
            };
            s.hash = s.compute_hash();
            s
        };

        let snap_a2 = {
            let mut s = snap_a0.clone();
            s.id = "snap_a2".into();
            s.created_at = t0 + 20;
            s.components[0].title = "语义边界分段器".into();
            s.components[0].params.insert("boundary_mode".into(), Sourced::confirmed("discourse_shift"));
            s.components[0].code_ref = Some(CodeRef {
                repo: "long-ctx-rag".into(),
                commit: "a200009".into(),
                file: "rag/semantic_chunker.py".into(),
                symbol: "DiscourseChunker.split".into(),
                line: 42,
            });
            s.components.push(BaselineComponent {
                lineage_id: "lin_a_rerank".into(),
                parent_lineage_id: None,
                title: "跨段证据重排器".into(),
                component_type: Some("重排".into()),
                ports: vec![
                    Port { id: "in".into(), name: "候选".into(), dir: PortDir::In },
                    Port { id: "out".into(), name: "证据链".into(), dir: PortDir::Out },
                ],
                params: BTreeMap::from([("rerank_window".into(), Sourced::confirmed(16))]),
                code_ref: Some(CodeRef {
                    repo: "long-ctx-rag".into(),
                    commit: "a200009".into(),
                    file: "rag/reranker.py".into(),
                    symbol: "CrossSpanReranker.rank".into(),
                    line: 19,
                }),
                static_graph_id: None,
                default_pos: Pos::new(350., 150.),
            });
            s.edges[1] = SnapshotEdge {
                id: "se_a2_2".into(),
                from_lin: "lin_a_ret".into(),
                from_port: "out".into(),
                to_lin: "lin_a_rerank".into(),
                to_port: "in".into(),
                style: EdgeStyle::Dataflow,
                label: Some("candidates".into()),
            };
            s.edges.push(SnapshotEdge {
                id: "se_a2_3".into(),
                from_lin: "lin_a_rerank".into(),
                from_port: "out".into(),
                to_lin: "lin_a_gen".into(),
                to_port: "in".into(),
                style: EdgeStyle::Dataflow,
                label: Some("evidence_chain".into()),
            });
            s.hash = s.compute_hash();
            s
        };

        let snap_a2_abl = {
            let mut s = snap_a2.clone();
            s.id = "snap_a2_abl".into();
            s.created_at = t0 + 25;
            s.components.retain(|c| c.lineage_id != "lin_a_rerank");
            s.edges.retain(|e| e.from_lin != "lin_a_rerank" && e.to_lin != "lin_a_rerank");
            s.edges.push(SnapshotEdge {
                id: "se_a2_abl".into(),
                from_lin: "lin_a_ret".into(),
                from_port: "out".into(),
                to_lin: "lin_a_gen".into(),
                to_port: "in".into(),
                style: EdgeStyle::Dataflow,
                label: Some("no_rerank".into()),
            });
            s.hash = s.compute_hash();
            s
        };

        let snap_b0 = {
            let mut s = StructureSnapshot {
                id: "snap_b0".into(),
                baseline_id: "bl_hybrid".into(),
                hash: String::new(),
                components: vec![
                    BaselineComponent {
                        lineage_id: "lin_b_chunk".into(),
                        parent_lineage_id: None,
                        title: "固定分块器".into(),
                        component_type: Some("切分".into()),
                        ports: vec![Port { id: "out".into(), name: "片段".into(), dir: PortDir::Out }],
                        params: BTreeMap::from([("window_tokens".into(), Sourced::confirmed(512))]),
                        code_ref: Some(CodeRef {
                            repo: "hybrid-rag".into(),
                            commit: "b100001".into(),
                            file: "hybrid/split.py".into(),
                            symbol: "chunk_text".into(),
                            line: 15,
                        }),
                        static_graph_id: None,
                        default_pos: Pos::new(28., 40.),
                    },
                    BaselineComponent {
                        lineage_id: "lin_b_bm25".into(),
                        parent_lineage_id: None,
                        title: "BM25+向量混合检索".into(),
                        component_type: Some("检索".into()),
                        ports: vec![
                            Port { id: "in".into(), name: "片段".into(), dir: PortDir::In },
                            Port { id: "out".into(), name: "候选".into(), dir: PortDir::Out },
                        ],
                        params: BTreeMap::from([("alpha".into(), Sourced::confirmed(0.5))]),
                        code_ref: Some(CodeRef {
                            repo: "hybrid-rag".into(),
                            commit: "b100001".into(),
                            file: "hybrid/search.py".into(),
                            symbol: "hybrid_retrieve".into(),
                            line: 44,
                        }),
                        static_graph_id: None,
                        default_pos: Pos::new(240., 40.),
                    },
                    BaselineComponent {
                        lineage_id: "lin_b_gen".into(),
                        parent_lineage_id: None,
                        title: "答案生成器".into(),
                        component_type: Some("生成".into()),
                        ports: vec![Port { id: "in".into(), name: "上下文".into(), dir: PortDir::In }],
                        params: BTreeMap::new(),
                        code_ref: None,
                        static_graph_id: None,
                        default_pos: Pos::new(452., 40.),
                    },
                ],
                edges: vec![
                    SnapshotEdge {
                        id: "se_b0_1".into(),
                        from_lin: "lin_b_chunk".into(),
                        from_port: "out".into(),
                        to_lin: "lin_b_bm25".into(),
                        to_port: "in".into(),
                        style: EdgeStyle::Dataflow,
                        label: None,
                    },
                    SnapshotEdge {
                        id: "se_b0_2".into(),
                        from_lin: "lin_b_bm25".into(),
                        from_port: "out".into(),
                        to_lin: "lin_b_gen".into(),
                        to_port: "in".into(),
                        style: EdgeStyle::Dataflow,
                        label: None,
                    },
                ],
                graphs: vec![],
                created_at: t0 + 2,
            };
            s.hash = s.compute_hash();
            s
        };

        let snap_b1 = {
            let mut s = snap_b0.clone();
            s.id = "snap_b1".into();
            s.created_at = t0 + 30;
            s.components[0].title = "语义边界分段器（移植）".into();
            s.hash = s.compute_hash();
            s
        };

        for snap in [snap_a0, snap_a2, snap_a2_abl, snap_b0, snap_b1] {
            for comp in &snap.components {
                if !db.lineages.contains_key(&comp.lineage_id) {
                    db.put(LineageMeta {
                        id: comp.lineage_id.clone(),
                        baseline_id: snap.baseline_id.clone(),
                        pos: comp.default_pos,
                        note: format!("组件 {} 的研究备注（独立于只读快照）", comp.title),
                        body: vec![],
                    });
                }
            }
            db.put(snap);
        }

        // 版本树
        let p_a0 = json!({"window_tokens": 512, "top_k": 5});
        let p_a1 = json!({"window_tokens": 512, "top_k": 10});
        let p_a2 = json!({"boundary": "discourse_shift", "top_k": 5, "rerank": true});
        let p_a2_abl = json!({"boundary": "discourse_shift", "top_k": 5, "rerank": false});
        let p_b0 = json!({"window_tokens": 512, "alpha": 0.5});
        let p_b1 = json!({"boundary": "discourse_shift", "alpha": 0.5, "rerank": true});

        db.put(ModelVersion {
            id: "mv_a0".into(),
            parent_id: None,
            label: Some("DenseRAG v0（基线）".into()),
            commit: "a100001".into(),
            params: p_a0.clone(),
            diff_hash: None,
            dirty: false,
            fingerprint: fingerprint("a100001", None, &p_a0),
            note: "复现原始 DenseRAG 基线".into(),
            created_at: t0,
            baseline_id: Some("bl_dense".into()),
            snapshot_id: Some("snap_a0".into()),
            method_map_id: Some("mm_retrieval_flow".into()),
            changes_summary: vec!["初始基线：512-token 固定分块 + bge-large 稠密检索 top_k=5".into()],
            borrows_from: vec![],
            planned_changes: vec![],
        });
        db.put(ModelVersion {
            id: "mv_a1".into(),
            parent_id: Some("mv_a0".into()),
            label: Some("DenseRAG v1（top_k=10 对照）".into()),
            commit: "a100001".into(),
            params: p_a1.clone(),
            diff_hash: None,
            dirty: false,
            fingerprint: fingerprint("a100001", None, &p_a1),
            note: "仅增大检索预算以检验竞争成因 H2；结构快照复用 snap_a0".into(),
            created_at: t0 + 3_600_000,
            baseline_id: Some("bl_dense".into()),
            snapshot_id: Some("snap_a0".into()),
            method_map_id: Some("mm_retrieval_flow".into()),
            changes_summary: vec!["参数改动：top_k 5 → 10（其余结构与代码完全不变）".into()],
            borrows_from: vec![],
            planned_changes: vec![],
        });
        db.put(ModelVersion {
            id: "mv_a2".into(),
            parent_id: Some("mv_a0".into()),
            label: Some("DenseRAG + S1（完整实现）".into()),
            commit: "a200009".into(),
            params: p_a2.clone(),
            diff_hash: None,
            dirty: false,
            fingerprint: fingerprint("a200009", None, &p_a2),
            note: "语义分段＋跨段证据重排完整实现".into(),
            created_at: t0 + 7_200_000,
            baseline_id: Some("bl_dense".into()),
            snapshot_id: Some("snap_a2".into()),
            method_map_id: Some("mm_retrieval_flow".into()),
            changes_summary: vec![
                "替换 lin_a_chunk 为语义边界分段器（rag/semantic_chunker.py:42）".into(),
                "新增 lin_a_rerank 跨段证据重排器（rag/reranker.py:19）".into(),
            ],
            borrows_from: vec![BorrowRef {
                baseline_id: "bl_hybrid".into(),
                version_id: "mv_b0".into(),
                lineage_ids: vec!["lin_b_bm25".into()],
                note: "借鉴混合检索词面打分特征用于重排".into(),
            }],
            planned_changes: vec![],
        });
        db.put(ModelVersion {
            id: "mv_a2_abl".into(),
            parent_id: Some("mv_a2".into()),
            label: Some("DenseRAG + S1（去重排消融）".into()),
            commit: "a200010".into(),
            params: p_a2_abl.clone(),
            diff_hash: None,
            dirty: false,
            fingerprint: fingerprint("a200010", None, &p_a2_abl),
            note: "移除跨段证据重排器（lin_a_rerank）验证其独立贡献".into(),
            created_at: t0 + 9_000_000,
            baseline_id: Some("bl_dense".into()),
            snapshot_id: Some("snap_a2_abl".into()),
            method_map_id: Some("mm_retrieval_flow".into()),
            changes_summary: vec!["消融移除 lin_a_rerank，保留语义边界分段器".into()],
            borrows_from: vec![],
            planned_changes: vec![],
        });
        db.put(ModelVersion {
            id: "mv_b0".into(),
            parent_id: None,
            label: Some("HybridBM25 v0（基线）".into()),
            commit: "b100001".into(),
            params: p_b0.clone(),
            diff_hash: None,
            dirty: false,
            fingerprint: fingerprint("b100001", None, &p_b0),
            note: "复现 HybridBM25 基线".into(),
            created_at: t0 + 1_800_000,
            baseline_id: Some("bl_hybrid".into()),
            snapshot_id: Some("snap_b0".into()),
            method_map_id: None,
            changes_summary: vec!["初始基线：BM25 + 向量混合检索（alpha=0.5）".into()],
            borrows_from: vec![],
            planned_changes: vec![],
        });
        db.put(ModelVersion {
            id: "mv_b1".into(),
            parent_id: Some("mv_b0".into()),
            label: Some("HybridBM25 + S1（跨基线移植）".into()),
            commit: "b200003".into(),
            params: p_b1.clone(),
            diff_hash: None,
            dirty: false,
            fingerprint: fingerprint("b200003", None, &p_b1),
            note: "在 HybridBM25 上移植方案 S1 检验跨基线泛化".into(),
            created_at: t0 + 10_800_000,
            baseline_id: Some("bl_hybrid".into()),
            snapshot_id: Some("snap_b1".into()),
            method_map_id: Some("mm_retrieval_flow".into()),
            changes_summary: vec!["跨基线移植语义分段与跨段重排至 HybridBM25".into()],
            borrows_from: vec![],
            planned_changes: vec![],
        });

        // 5. M2a 方法与流程（支持顶层流程 + 双击下钻子架构 + 代码定位）
        db.put(MethodMap {
            id: "mm_retrieval_flow".into(),
            title: "迭代证据检索流程与架构（论文抽象）".into(),
            kind: MethodMapKind::Hybrid,
            baseline_id: Some("bl_dense".into()),
            version_id: Some("mv_a0".into()),
            paper_ids: vec!["paper_rag2024".into()],
            solution_ids: vec!["sol_1".into()],
            nodes: vec![
                MethodNode {
                    id: "mn_start".into(),
                    parent_id: None,
                    title: "问题输入".into(),
                    kind: MethodNodeKind::Start,
                    summary: "接收用户多跳长文本问题".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: None,
                    exit_condition: None,
                    pos: Pos::new(30., 80.),
                },
                MethodNode {
                    id: "mn_retrieve".into(),
                    parent_id: None,
                    title: "检索候选片段".into(),
                    kind: MethodNodeKind::Module,
                    summary: "按查询召回 top-k 文档片段（双击下钻查看内部三段子架构与代码）".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: Some(CodeRef {
                        repo: "long-ctx-rag".into(),
                        commit: "a100001".into(),
                        file: "rag/retriever.py".into(),
                        symbol: "DenseRetriever.search".into(),
                        line: 55,
                    }),
                    exit_condition: None,
                    pos: Pos::new(260., 80.),
                },
                MethodNode {
                    id: "mn_ret_enc".into(),
                    parent_id: Some("mn_retrieve".into()),
                    title: "查询向量编码".into(),
                    kind: MethodNodeKind::Module,
                    summary: "用 bge-large 将多跳问句编码为 1024 维归一化向量".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: Some(CodeRef {
                        repo: "long-ctx-rag".into(),
                        commit: "a100001".into(),
                        file: "rag/retriever.py".into(),
                        symbol: "encode_query".into(),
                        line: 61,
                    }),
                    exit_condition: None,
                    pos: Pos::new(40., 80.),
                },
                MethodNode {
                    id: "mn_ret_ann".into(),
                    parent_id: Some("mn_retrieve".into()),
                    title: "向量相似度打分".into(),
                    kind: MethodNodeKind::Step,
                    summary: "计算查询向量与文档块向量的余弦相似度".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: Some(CodeRef {
                        repo: "long-ctx-rag".into(),
                        commit: "a100001".into(),
                        file: "rag/retriever.py".into(),
                        symbol: "score_chunks".into(),
                        line: 74,
                    }),
                    exit_condition: None,
                    pos: Pos::new(260., 80.),
                },
                MethodNode {
                    id: "mn_ret_topk".into(),
                    parent_id: Some("mn_retrieve".into()),
                    title: "Top-K 截断返回".into(),
                    kind: MethodNodeKind::Step,
                    summary: "按得分取前 k 个片段送入后续判断与生成".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: Some(CodeRef {
                        repo: "long-ctx-rag".into(),
                        commit: "a100001".into(),
                        file: "rag/retriever.py".into(),
                        symbol: "select_topk".into(),
                        line: 89,
                    }),
                    exit_condition: None,
                    pos: Pos::new(480., 80.),
                },
                MethodNode {
                    id: "mn_judge".into(),
                    parent_id: None,
                    title: "证据是否足够？".into(),
                    kind: MethodNodeKind::Decision,
                    summary: "检查召回片段是否覆盖多跳推理所需证据".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: None,
                    exit_condition: None,
                    pos: Pos::new(490., 80.),
                },
                MethodNode {
                    id: "mn_generate".into(),
                    parent_id: None,
                    title: "生成回答".into(),
                    kind: MethodNodeKind::Module,
                    summary: "整合证据生成带引用答案".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: Some(CodeRef {
                        repo: "long-ctx-rag".into(),
                        commit: "a100001".into(),
                        file: "rag/generator.py".into(),
                        symbol: "AnswerGenerator.forward".into(),
                        line: 31,
                    }),
                    exit_condition: None,
                    pos: Pos::new(750., 30.),
                },
                MethodNode {
                    id: "mn_end".into(),
                    parent_id: None,
                    title: "结束".into(),
                    kind: MethodNodeKind::End,
                    summary: "返回最终回答".into(),
                    origin: ProvenanceOrigin::PaperExplicit,
                    source_ref: None,
                    code_ref: None,
                    exit_condition: None,
                    pos: Pos::new(980., 30.),
                },
                MethodNode {
                    id: "mn_rewrite".into(),
                    parent_id: None,
                    title: "改写查询".into(),
                    kind: MethodNodeKind::Step,
                    summary: "依据缺失线索改写检索问句并重试".into(),
                    origin: ProvenanceOrigin::Inferred,
                    source_ref: None,
                    code_ref: None,
                    exit_condition: None,
                    pos: Pos::new(490., 225.),
                },
            ],
            edges: vec![
                MethodEdge {
                    id: "me_sub_1".into(),
                    from: "mn_ret_enc".into(),
                    to: "mn_ret_ann".into(),
                    label: Some("q_vec".into()),
                    condition: None,
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_sub_2".into(),
                    from: "mn_ret_ann".into(),
                    to: "mn_ret_topk".into(),
                    label: Some("scores".into()),
                    condition: None,
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_1".into(),
                    from: "mn_start".into(),
                    to: "mn_retrieve".into(),
                    label: None,
                    condition: None,
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_2".into(),
                    from: "mn_retrieve".into(),
                    to: "mn_judge".into(),
                    label: None,
                    condition: None,
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_3".into(),
                    from: "mn_judge".into(),
                    to: "mn_generate".into(),
                    label: Some("足够".into()),
                    condition: Some("evidence_sufficient == true".into()),
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_4".into(),
                    from: "mn_generate".into(),
                    to: "mn_end".into(),
                    label: None,
                    condition: None,
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_5".into(),
                    from: "mn_judge".into(),
                    to: "mn_rewrite".into(),
                    label: Some("不足".into()),
                    condition: Some("evidence_sufficient == false".into()),
                    is_loop: false,
                    exit_condition: None,
                    origin: ProvenanceOrigin::PaperExplicit,
                },
                MethodEdge {
                    id: "me_loop".into(),
                    from: "mn_rewrite".into(),
                    to: "mn_retrieve".into(),
                    label: Some("返回检索（回路）".into()),
                    condition: None,
                    is_loop: true,
                    exit_condition: None, // 刻意留空，演示「退出条件未说明」自动警示！
                    origin: ProvenanceOrigin::Unspecified,
                },
            ],
            mappings: vec![
                ImplMapping {
                    id: "map_1".into(),
                    node_id: "mn_retrieve".into(),
                    baseline_id: "bl_dense".into(),
                    version_id: "mv_a0".into(),
                    target: ImplTarget::Component {
                        lineage_id: "lin_a_ret".into(),
                    },
                    note: "对应 DenseRAG v0 稠密检索器模块".into(),
                },
                ImplMapping {
                    id: "map_2".into(),
                    node_id: "mn_judge".into(),
                    baseline_id: "bl_dense".into(),
                    version_id: "mv_a0".into(),
                    target: ImplTarget::Script {
                        path: "scripts/eval_evidence.py".into(),
                        detail: "check_evidence_coverage()".into(),
                    },
                    note: "证据覆盖检查在评测脚本条件中完成".into(),
                },
                ImplMapping {
                    id: "map_3".into(),
                    node_id: "mn_generate".into(),
                    baseline_id: "bl_dense".into(),
                    version_id: "mv_a0".into(),
                    target: ImplTarget::Component {
                        lineage_id: "lin_a_gen".into(),
                    },
                    note: "对应答案生成器".into(),
                },
            ],
            created_at: t0,
            updated_at: t0 + 30,
        });

        // 6. M2b 完整推理链：论文现象 → 自己现象 → 竞争成因 → 区分实验 → 科学问题 → 方案 → 验证 → 结论
        db.put(Phenomenon {
            id: "phen_paper".into(),
            title: "长文多跳问答召回率随长度下降".into(),
            statement: "当输入文档超过 16k token 时，标准 RAG 的多跳召回率显著下降。".into(),
            level: PhenomenonLevel::Paper,
            novelty: NoveltyKind::Known,
            novelty_basis: "Lin et al. (2025) Table 2 已报告该粗粒度趋势".into(),
            conditions: "LongMultiHopQA 16k–32k".into(),
            boundary: "文档长度 > 16k".into(),
            source_quote: Some("Recall@5 drops sharply beyond 16k tokens.".into()),
            source_block_id: None,
            source_ref: None,
            created_at: t0 + 3,
        });
        db.put(Phenomenon {
            id: "phen_own".into(),
            title: "跨 512-token 分块边界时首跳召回骤降 38%".into(),
            statement: "在相同 32k 长度下，按证据是否跨分块边界切片后，失效几乎全部集中在跨界切片（recall@5 从 0.89 跌至 0.51）。".into(),
            level: PhenomenonLevel::Own,
            novelty: NoveltyKind::Unknown,
            novelty_basis: "按边界切片后发现常规单块内样本未明显下降，说明下降并非单纯由文档长度引起".into(),
            conditions: "sl_cross_boundary (v1), DenseRAG v0".into(),
            boundary: "必要证据跨越 512-token 固定窗口边界".into(),
            source_quote: Some(observation.into()),
            source_block_id: Some("blk_boundaries".into()),
            source_ref: None,
            created_at: t0 + 5,
        });
        db.links
            .insert(Link::new("phen_own", crate::Role::RefinesPhenomenon, "phen_paper"))
            .unwrap();
        db.links
            .insert(Link::new("phen_own", crate::Role::Affects, "card_i1"))
            .unwrap();

        // 运行、切片评测（eval_id）、异常与 Trace
        db.put(Run {
            recorded_code: None,
            id: "run_a0".into(),
            version_id: "mv_a0".into(),
            seed: 42,
            params: p_a0,
            metrics: BTreeMap::from([("recall@5".into(), 0.51), ("latency_ms".into(), 140.0)]),
            curves_ref: None,
            artifacts: vec![],
            provenance: Provenance::Rc,
            finished: true,
            started_at: t0 + 4,
            evals: vec![
                EvalRecord {
                    eval_id: "eval_a0_v1".into(),
                    dataset_id: "ds_longqa".into(),
                    dataset_version: "1.0".into(),
                    slice_id: "sl_cross_boundary".into(),
                    slice_version: 1,
                    metric: "recall@5".into(),
                    protocol: "exact_span_match".into(),
                    value: 0.51,
                    sample_count: 200,
                    eval_script_version: "eval-v1.0".into(),
                    created_at: t0 + 4,
                },
                EvalRecord {
                    eval_id: "eval_a0_lat".into(),
                    dataset_id: "ds_longqa".into(),
                    dataset_version: "1.0".into(),
                    slice_id: "sl_cross_boundary".into(),
                    slice_version: 1,
                    metric: "latency_ms".into(),
                    protocol: "p95_cpu_gpu".into(),
                    value: 140.0,
                    sample_count: 200,
                    eval_script_version: "eval-v1.0".into(),
                    created_at: t0 + 4,
                },
            ],
            parent_run_id: None,
            rerun_scope: None,
        });
        db.put(Run {
            recorded_code: None,
            id: "run_a1".into(),
            version_id: "mv_a1".into(),
            seed: 42,
            params: p_a1,
            metrics: BTreeMap::from([("recall@5".into(), 0.54), ("latency_ms".into(), 168.0)]),
            curves_ref: None,
            artifacts: vec![],
            provenance: Provenance::Rc,
            finished: true,
            started_at: t0 + 11,
            evals: vec![EvalRecord {
                eval_id: "eval_a1_v1".into(),
                dataset_id: "ds_longqa".into(),
                dataset_version: "1.0".into(),
                slice_id: "sl_cross_boundary".into(),
                slice_version: 1,
                metric: "recall@5".into(),
                protocol: "exact_span_match".into(),
                value: 0.54,
                sample_count: 200,
                eval_script_version: "eval-v1.0".into(),
                created_at: t0 + 11,
            }],
            parent_run_id: None,
            rerun_scope: None,
        });
        db.put(Run {
            recorded_code: None,
            id: "run_a2".into(),
            version_id: "mv_a2".into(),
            seed: 42,
            params: p_a2,
            metrics: BTreeMap::from([("recall@5".into(), 0.88), ("latency_ms".into(), 268.0)]),
            curves_ref: None,
            artifacts: vec![],
            provenance: Provenance::Rc,
            finished: true,
            started_at: t0 + 21,
            evals: vec![
                EvalRecord {
                    eval_id: "eval_a2_v1".into(),
                    dataset_id: "ds_longqa".into(),
                    dataset_version: "1.0".into(),
                    slice_id: "sl_cross_boundary".into(),
                    slice_version: 1,
                    metric: "recall@5".into(),
                    protocol: "exact_span_match".into(),
                    value: 0.88,
                    sample_count: 200,
                    eval_script_version: "eval-v1.0".into(),
                    created_at: t0 + 21,
                },
                EvalRecord {
                    eval_id: "eval_a2_lat".into(),
                    dataset_id: "ds_longqa".into(),
                    dataset_version: "1.0".into(),
                    slice_id: "sl_cross_boundary".into(),
                    slice_version: 1,
                    metric: "latency_ms".into(),
                    protocol: "p95_cpu_gpu".into(),
                    value: 268.0, // 超出 220ms 现实约束阈值，演示约束越界告警！
                    sample_count: 200,
                    eval_script_version: "eval-v1.0".into(),
                    created_at: t0 + 21,
                },
            ],
            parent_run_id: None,
            rerun_scope: None,
        });
        db.put(Run {
            recorded_code: None,
            id: "run_a2_abl".into(),
            version_id: "mv_a2_abl".into(),
            seed: 42,
            params: p_a2_abl,
            metrics: BTreeMap::from([("recall@5".into(), 0.71), ("latency_ms".into(), 155.0)]),
            curves_ref: None,
            artifacts: vec![],
            provenance: Provenance::Rc,
            finished: true,
            started_at: t0 + 26,
            evals: vec![EvalRecord {
                eval_id: "eval_a2_abl_v1".into(),
                dataset_id: "ds_longqa".into(),
                dataset_version: "1.0".into(),
                slice_id: "sl_cross_boundary".into(),
                slice_version: 1,
                metric: "recall@5".into(),
                protocol: "exact_span_match".into(),
                value: 0.71,
                sample_count: 200,
                eval_script_version: "eval-v1.0".into(),
                created_at: t0 + 26,
            }],
            parent_run_id: None,
            rerun_scope: None,
        });
        db.put(Run {
            recorded_code: None,
            id: "run_b1".into(),
            version_id: "mv_b1".into(),
            seed: 42,
            params: p_b1,
            metrics: BTreeMap::from([("recall@5".into(), 0.86), ("latency_ms".into(), 198.0)]),
            curves_ref: None,
            artifacts: vec![],
            provenance: Provenance::Rc,
            finished: true,
            started_at: t0 + 31,
            evals: vec![
                EvalRecord {
                    eval_id: "eval_b1_v1".into(),
                    dataset_id: "ds_longqa".into(),
                    dataset_version: "1.0".into(),
                    slice_id: "sl_cross_boundary".into(),
                    slice_version: 1,
                    metric: "recall@5".into(),
                    protocol: "exact_span_match".into(),
                    value: 0.86,
                    sample_count: 200,
                    eval_script_version: "eval-v1.0".into(),
                    created_at: t0 + 31,
                },
                EvalRecord {
                    eval_id: "eval_b1_lat".into(),
                    dataset_id: "ds_longqa".into(),
                    dataset_version: "1.0".into(),
                    slice_id: "sl_cross_boundary".into(),
                    slice_version: 1,
                    metric: "latency_ms".into(),
                    protocol: "p95_cpu_gpu".into(),
                    value: 198.0,
                    sample_count: 200,
                    eval_script_version: "eval-v1.0".into(),
                    created_at: t0 + 31,
                },
            ],
            parent_run_id: None,
            rerun_scope: None,
        });

        db.put(Anomaly {
            issue: None,
            id: "an_cross_1".into(),
            run_id: "run_a0".into(),
            sample_key: "longqa/042".into(),
            sample_ref: "doc_042:chunk_7..8".into(),
            description: "前提句与结论句被 512 边界切断，chunk_7 相似度排名跌出 top-5".into(),
            provenance: Provenance::Manual,
            observed_lineage_id: Some("lin_a_chunk".into()),
            observed_graph_node: Some("gn_dot".into()),
            slice_id: Some("sl_cross_boundary".into()),
            conditions: "32k 跨界双证据样本".into(),
        });
        db.links
            .insert(Link::new("an_cross_1", crate::Role::Exhibits, "phen_own"))
            .unwrap();
        db.put(Trace {
            id: "tr_a0_042".into(),
            run_id: "run_a0".into(),
            sample_key: "longqa/042".into(),
            target: "evidence_chunk_7_rank_loss".into(),
            graph_id: "cg_a_ret".into(),
            summary: "chunk_7 余弦得分 0.31（阈值需 >0.62），语义被截断导致向量偏移".into(),
            node_stats: BTreeMap::from([
                ("gn_embed".into(), json!({"shape": [1, 1024], "norm": 1.0, "grad_norm": 0.42})),
                ("gn_dot".into(), json!({"chunk_7_score": 0.31, "top5_min": 0.62, "grad_norm": 1.85})),
                ("gn_topk".into(), json!({"selected_ids": [2, 5, 11, 14, 19], "hit_rank": 11})),
            ]),
            created_at: t0 + 5,
        });
        db.put(Trace {
            id: "tr_a0_099".into(),
            run_id: "run_a0".into(),
            sample_key: "longqa/099".into(),
            target: "evidence_chunk_12_rank_loss".into(),
            graph_id: "cg_a_ret".into(),
            summary: "样本 099 在 512 边界后出现实体指代漂移，chunk_12 得分仅 0.24（排名第 16）".into(),
            node_stats: BTreeMap::from([
                ("gn_embed".into(), json!({"shape": [1, 1024], "norm": 0.98, "grad_norm": 0.51})),
                ("gn_dot".into(), json!({"chunk_12_score": 0.24, "top5_min": 0.66, "grad_norm": 2.34})),
                ("gn_topk".into(), json!({"selected_ids": [1, 4, 9, 13, 21], "hit_rank": 16})),
            ]),
            created_at: t0 + 6,
        });
        db.put(Trace {
            id: "tr_a2_042".into(),
            run_id: "run_a2".into(),
            sample_key: "longqa/042".into(),
            target: "evidence_chunk_7_recovered".into(),
            graph_id: "cg_a_ret".into(),
            summary: "语义边界切分后 chunk_7 余弦得分跃升至 0.87（排名第 1），跨段证据完整召回".into(),
            node_stats: BTreeMap::from([
                ("gn_embed".into(), json!({"shape": [1, 1024], "norm": 1.0, "grad_norm": 0.18})),
                ("gn_dot".into(), json!({"chunk_7_score": 0.87, "top5_min": 0.64, "grad_norm": 0.31})),
                ("gn_topk".into(), json!({"selected_ids": [7, 2, 5, 11, 14], "hit_rank": 1})),
            ]),
            created_at: t0 + 22,
        });

        // 三个竞争成因假设（H1 支持，H2 削弱，H3 尚未检验 → 触发“仍有竞争解释未排除”提示）
        db.put(Hypothesis {
            id: "h_cause_boundary".into(),
            seq: 1,
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Own,
            statement: "固定 512-token 切分截断论证边界，导致跨段证据无法同时进入表征".into(),
            predictions: vec!["仅放大 top_k 不改分块边界时，跨界切片 recall@5 提升幅度 < 0.05".into()],
            created_at: t0 + 6,
        });
        db.put(Hypothesis {
            id: "h_cause_budget".into(),
            seq: 2,
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Prior,
            statement: "检索预算 top_k=5 过小，直接放宽召回数量即可恢复跨段证据".into(),
            predictions: vec!["将 top_k 从 5 增至 10 后，跨界切片 recall@5 应跃升 >= 0.20".into()],
            created_at: t0 + 7,
        });
        db.put(Hypothesis {
            id: "h_cause_prompt".into(),
            seq: 3,
            kind: HypothesisKind::Cause,
            origin: HypothesisOrigin::Own,
            statement: "生成提示未要求显式拼接跨段引用，导致后端忽略已召回片段".into(),
            predictions: vec!["强制链式引用提示可显著改善跨界回答准确率".into()],
            created_at: t0 + 8,
        });
        db.links
            .insert(Link::new("h_cause_boundary", crate::Role::Explains, "phen_own"))
            .unwrap();
        db.links
            .insert(Link::new("h_cause_budget", crate::Role::Explains, "phen_own"))
            .unwrap();
        db.links
            .insert(Link::new("h_cause_prompt", crate::Role::Explains, "phen_own"))
            .unwrap();
        db.links
            .insert(Link::new("h_cause_boundary", crate::Role::Concerns, "lin_a_chunk"))
            .unwrap();
        db.links
            .insert(Link::new("h_cause_budget", crate::Role::Concerns, "lin_a_ret"))
            .unwrap();

        for rival in ["h_cause_budget", "h_cause_prompt"] {
            db.links.insert(Link::new("h_cause_boundary", crate::Role::CompetesWith, rival)).unwrap();
        }

        // 区分实验 E1（仅在基线 A 上区分 H1 与 H2，基线 B 显示未验证）
        db.put(Experiment {
            id: "exp_distinguish".into(),
            seq: 1,
            kind: ExperimentKind::Comparison,
            title: "固定切分 vs 扩大 top_k 预算区分实验".into(),
            purpose: "区分边界语义破坏（H1）与召回预算不足（H2）".into(),
            purpose_kind: ExperimentPurpose::Distinguish,
            design: vec![Block {
                id: "blk_e1_d".into(),
                kind: BlockKind::Paragraph,
                text: "固定 DenseRAG 基线与跨界切片 v1，仅将 top_k 从 5 增至 10，观察 recall@5 变化。".into(),
            }],
            result: vec![Block {
                id: "blk_e1_r".into(),
                kind: BlockKind::Paragraph,
                text: "top_k 翻倍后跨界切片 recall@5 仅由 0.51 增至 0.54（+0.03），削弱 H2 并支持继续针对 H1 改造分段机制。".into(),
            }],
            figures: vec![],
            updated_at: t0 + 12,
        });
        db.links
            .insert(Link::new("exp_distinguish", crate::Role::Tests, "h_cause_boundary"))
            .unwrap();
        db.links
            .insert(Link::new("exp_distinguish", crate::Role::Tests, "h_cause_budget"))
            .unwrap();
        db.links
            .insert(Link::new("exp_distinguish", crate::Role::Measures, "card_i1"))
            .unwrap();
        db.links
            .insert(Link::uses("exp_distinguish", "run_a0", RunRole::Control))
            .unwrap();
        db.links
            .insert(Link::uses("exp_distinguish", "run_a1", RunRole::Treatment))
            .unwrap();
        db.links
            .insert(Link::new("exp_distinguish", crate::Role::Plans, "mv_b0"))
            .unwrap();

        db.put(Verdict {
            id: "vd_h1".into(),
            experiment_id: "exp_distinguish".into(),
            hypothesis_id: "h_cause_boundary".into(),
            verdict: VerdictKind::Supports,
            evidence: vec!["eval_a0_v1".into(), "eval_a1_v1".into()],
            conditions: "DenseRAG 基线，LongMultiHopQA v1.0 跨界切片 v1 (n=200)".into(),
            note: "预算翻倍仍无法找回被截断的跨段证据，支持“固定窗口假设在跨界样本失效”。".into(),
            author: Author::Human,
            domain_pins: vec![assump_pin.clone()],
            created_at: t0 + 13,
        });
        db.put(Verdict {
            id: "vd_h2".into(),
            experiment_id: "exp_distinguish".into(),
            hypothesis_id: "h_cause_budget".into(),
            verdict: VerdictKind::Weakens,
            evidence: vec!["eval_a1_v1".into()],
            conditions: "DenseRAG top_k 5→10，跨界切片 v1".into(),
            note: "仅提升 0.03，远低于预算假设预期的 >=0.20 恢复幅度。".into(),
            author: Author::Human,
            domain_pins: vec![],
            created_at: t0 + 14,
        });

        // 科学问题 Q1（仅从已验证的成因 H1 / vd_h1 提炼）
        db.put(Question {
            id: "q_sci_1".into(),
            seq: 1,
            parent_id: None,
            kind: QuestionKind::Scientific,
            title: "如何在固定上下文预算下保留跨段论证边界并重排证据链？".into(),
            body: vec![Block {
                id: "blk_q1".into(),
                kind: BlockKind::Paragraph,
                text: "在分段阶段避免截断多跳证据对，并在检索后显式建模跨段依赖。".into(),
            }],
            closed: false,
            created_at: t0 + 15,
        });
        db.links
            .insert(Link::new("q_sci_1", crate::Role::SourcedFrom, "vd_h1"))
            .unwrap();
        db.links
            .insert(Link::new("q_sci_1", crate::Role::SourcedFrom, "h_cause_boundary"))
            .unwrap();
        db.links
            .insert(Link::new("q_sci_1", crate::Role::SourcedFrom, "gap_boundaries"))
            .unwrap();
        db.links
            .insert(Link::new("q_sci_1", crate::Role::Targets, "card_i1"))
            .unwrap();

        // 方案 S1 + 方案假设 H4 + 完整实现与消融变体
        db.put(Solution {
            id: "sol_1".into(),
            seq: 1,
            title: "语义边界分段＋跨段证据重排".into(),
            intent: "打破固定窗口切分限制，保留跨段证据完整性".into(),
            mechanism: "先按语义偏移切分论证单元，再以跨段重排器聚合互补证据链".into(),
            expected_effect: "跨界切片 recall@5 >= 0.85，同时需关注重排延迟开销".into(),
            created_at: t0 + 18,
        });
        db.links
            .insert(Link::new("sol_1", crate::Role::Solves, "q_sci_1"))
            .unwrap();
        db.links
            .insert(Link::new("sol_1", crate::Role::Realizes, "card_i1"))
            .unwrap();
        db.links
            .insert(Link::implemented_by("mv_a2", "sol_1", ImplRole::Full, vec![]))
            .unwrap();
        db.links
            .insert(Link::implemented_by(
                "mv_a2_abl",
                "sol_1",
                ImplRole::Ablation,
                vec!["lin_a_rerank".into()],
            ))
            .unwrap();
        db.links
            .insert(Link::implemented_by("mv_b1", "sol_1", ImplRole::Full, vec![]))
            .unwrap();

        db.put(Hypothesis {
            id: "h_sol_1".into(),
            seq: 4,
            kind: HypothesisKind::Solution,
            origin: HypothesisOrigin::Own,
            statement: "方案 S1（语义分段＋跨段重排）可在跨界切片将 recall@5 提升至 >= 0.85，且移除重排器后增益显著回落".into(),
            predictions: vec![
                "DenseRAG 与 HybridBM25 上完整实现 recall@5 >= 0.85".into(),
                "去重排消融版本 recall@5 较完整实现下降 > 0.10".into(),
            ],
            created_at: t0 + 19,
        });
        db.links
            .insert(Link::new("h_sol_1", crate::Role::Addresses, "q_sci_1"))
            .unwrap();
        db.links
            .insert(Link::new("h_sol_1", crate::Role::Concerns, "sol_1"))
            .unwrap();

        // 对比＋消融验证实验 E2（跨 DenseRAG 与 HybridBM25 两个基线）
        db.put(Experiment {
            id: "exp_verify".into(),
            seq: 2,
            kind: ExperimentKind::Comparison,
            title: "方案 S1 跨基线对比与去重排消融验证".into(),
            purpose: "在 DenseRAG 与 HybridBM25 两个基线上验证 S1 完整效果、重排器消融贡献及延迟约束".into(),
            purpose_kind: ExperimentPurpose::Compare,
            design: vec![Block {
                id: "blk_e2_d".into(),
                kind: BlockKind::Paragraph,
                text: "同一切片 sl_cross_boundary v1 上比较 DenseRAG v0、DenseRAG+S1(Full)、DenseRAG+S1(w/o Rerank) 与 HybridBM25+S1(Full)。".into(),
            }],
            result: vec![Block {
                id: "blk_e2_r".into(),
                kind: BlockKind::Paragraph,
                text: "DenseRAG+S1 达 0.88（去重排降至 0.71），但延迟 268ms 超出 220ms 约束；HybridBM25+S1 达 0.86 且延迟 198ms 满足约束。".into(),
            }],
            figures: vec![],
            updated_at: t0 + 32,
        });
        db.links
            .insert(Link::new("exp_verify", crate::Role::Tests, "h_sol_1"))
            .unwrap();
        db.links
            .insert(Link::new("exp_verify", crate::Role::Measures, "card_i1"))
            .unwrap();
        db.links
            .insert(Link::new("exp_verify", crate::Role::Measures, "card_i_constraint"))
            .unwrap();
        db.links
            .insert(Link::uses("exp_verify", "run_a0", RunRole::Control))
            .unwrap();
        db.links
            .insert(Link::uses("exp_verify", "run_a2", RunRole::Treatment))
            .unwrap();
        db.links
            .insert(Link::uses("exp_verify", "run_a2_abl", RunRole::Treatment))
            .unwrap();
        db.links
            .insert(Link::uses("exp_verify", "run_b1", RunRole::Treatment))
            .unwrap();

        db.put(Verdict {
            id: "vd_sol_a".into(),
            experiment_id: "exp_verify".into(),
            hypothesis_id: "h_sol_1".into(),
            verdict: VerdictKind::Supports,
            evidence: vec!["eval_a2_v1".into(), "eval_a2_abl_v1".into(), "eval_a2_lat".into()],
            conditions: "DenseRAG 基线，跨界切片 v1；注意延迟 268ms 超出 220ms 约束".into(),
            note: "完整版 0.88 达标且消融证实重排器贡献 +0.17；延迟越界需后续剪枝优化。".into(),
            author: Author::Human,
            domain_pins: vec![assump_pin.clone()],
            created_at: t0 + 33,
        });
        db.put(Verdict {
            id: "vd_sol_b".into(),
            experiment_id: "exp_verify".into(),
            hypothesis_id: "h_sol_1".into(),
            verdict: VerdictKind::Supports,
            evidence: vec!["eval_b1_v1".into(), "eval_b1_lat".into()],
            conditions: "HybridBM25 基线，跨界切片 v1，延迟 198ms 满足约束".into(),
            note: "跨基线移植同样达到 0.86 且满足 220ms 约束。".into(),
            author: Author::Human,
            domain_pins: vec![assump_pin],
            created_at: t0 + 34,
        });

        // 判据卡（三层表述）+ 结论 + 项目贡献五问
        db.put(Criterion {
            id: "crit_1".into(),
            title: "跨界证据截断失真判据".into(),
            phenomenon_layer: "必要证据被固定分块窗口切断时，DenseRAG 首跳 recall@5 跌至 0.51。".into(),
            math_layer: "设证据对 (e1, e2) 被切入不同块概率为 P_cut = L_span / W；当 P_cut > 0.5 且缺少跨块重排项时，单块余弦得分期望下降 Δs ∝ 1 - cos(e1, e1+e2)。".into(),
            abstract_layer: "检索切分必须与论证语义边界对齐，否则仅扩大召回预算无法补偿表征截断误差。".into(),
            variables: "W=窗口长度, L_span=证据跨度, Δs=余弦得分退化量".into(),
            applicable_conditions: "多跳跨段问答，长度 >= 16k".into(),
            design_implication: "优先改分段边界与跨块重排，而非盲目堆大 top_k。".into(),
            failure_prediction: "任意固定窗口分块基线在 P_cut > 0.5 切片上增大 top_k 收益均 < 0.05。".into(),
            source_block_id: Some("blk_boundaries".into()),
            created_at: t0 + 35,
        });
        db.links
            .insert(Link::new("crit_1", crate::Role::Formalizes, "h_cause_boundary"))
            .unwrap();

        db.put(Claim {
            figure_ids: vec![],
            id: "clm_1".into(),
            seq: 1,
            statement: "语义边界分段配合跨段证据重排可在跨界切片将 recall@5 提升至 0.86–0.88（较固定分块提升 +0.35 以上），其中重排器独立贡献 +0.17。".into(),
            scope: "适用：LongMultiHopQA v1.0 跨界切片 v1，已在 DenseRAG 与 HybridBM25 验证；代价：DenseRAG 延迟 268ms 超出 220ms 约束，HybridBM25 为 198ms。".into(),
            verdict_ids: vec!["vd_sol_a".into(), "vd_sol_b".into()],
            created_at: t0 + 36,
        });
        db.links
            .insert(Link::new("clm_1", crate::Role::Answers, "q_sci_1"))
            .unwrap();

        db.contribution_doc = ContributionDoc {
            answers: [
                ContributionAnswer {
                    text: "问题：长文多跳问答在跨 512-token 分块边界切片召回骤降；根因：固定窗口假设破坏跨段语义完整性（已用 E1 排除单纯 top_k 预算不足）。".into(),
                    claim_ids: vec![],
                    verdict_ids: vec!["vd_h1".into(), "vd_h2".into()],
                },
                ContributionAnswer {
                    text: "与现有固定分块 RAG 的差别在于语义边界切分与跨段重排；优势为 recall@5 +0.35 以上，代价为 DenseRAG 下延迟升至 268ms。".into(),
                    claim_ids: vec!["clm_1".into()],
                    verdict_ids: vec!["vd_sol_a".into(), "vd_sol_b".into()],
                },
                ContributionAnswer {
                    text: "挑战了「固定窗口内局部语义自洽假设」（card_dom_assump_1 r1），由此提出方案 S1。".into(),
                    claim_ids: vec![],
                    verdict_ids: vec!["vd_h1".into()],
                },
                ContributionAnswer {
                    text: "消融实验（mv_a2_abl）证明去掉重排器后 recall@5 从 0.88 跌至 0.71，确认分段与重排各自有效。".into(),
                    claim_ids: vec!["clm_1".into()],
                    verdict_ids: vec!["vd_sol_a".into()],
                },
                ContributionAnswer {
                    text: "跨界截断失真判据（crit_1）给出何时单纯扩预算无效的边界条件，已在两套基线上验证。".into(),
                    claim_ids: vec!["clm_1".into()],
                    verdict_ids: vec!["vd_sol_a".into(), "vd_sol_b".into()],
                },
            ],
        };
        db.put(Decision {
            review: None,
            id: "dec_1".into(),
            chose: "保留方案 S1 的语义边界分段与跨段重排主线，并优先对 DenseRAG 重排阶段做剪枝降延迟".into(),
            rejected: vec![
                "仅将固定分块 top_k 放宽至 10（E1 已证仅 +0.03）".into(),
                "去掉重排器以换取低延迟（消融 mv_a2_abl 召回跌至 0.71）".into(),
            ],
            reason: "跨界切片 recall@5 已达 0.88，但 268ms 越过 220ms 现实约束；需在保住重排收益的同时压缩候选窗口。".into(),
            created_at: t0 + 37,
        });
        db.links
            .insert(Link::new("dec_1", crate::Role::About, "sol_1"))
            .unwrap();
        db.links
            .insert(Link::new("dec_1", crate::Role::About, "exp_verify"))
            .unwrap();

        // Only seed projects being created. The early return above preserves user edits.
        crate::evidence::seed_demo(db, t0);
        // 为运行对照准备曲线引用
        if let Some(r) = db.runs.get_mut("run_a0") {
            r.curves_ref = Some("artifacts/curves_a0.json".into());
        }
        if let Some(r) = db.runs.get_mut("run_a2") {
            r.curves_ref = Some("artifacts/curves_a2.json".into());
        }
        if let Some(r) = db.runs.get_mut("run_b1") {
            r.curves_ref = Some("artifacts/curves_b1.json".into());
        }
        Ok(())
    })?;

    // 写入演示运行曲线文件（供运行对照折线图读取）
    let art_dir = project.0.root().join("artifacts");
    let _ = std::fs::create_dir_all(&art_dir);
    for (fname, pts) in [
        (
            "curves_a0.json",
            json!({"recall@5": [[1, 0.32], [2, 0.41], [3, 0.47], [4, 0.50], [5, 0.51]]}),
        ),
        (
            "curves_a2.json",
            json!({"recall@5": [[1, 0.48], [2, 0.65], [3, 0.77], [4, 0.84], [5, 0.88]]}),
        ),
        (
            "curves_b1.json",
            json!({"recall@5": [[1, 0.45], [2, 0.62], [3, 0.74], [4, 0.82], [5, 0.86]]}),
        ),
    ] {
        let _ = std::fs::write(
            art_dir.join(fname),
            serde_json::to_vec_pretty(&pts).unwrap(),
        );
    }

    register_project(space, &path)?;
    // 写入空间跨层关系（项目基线 from_paper 文献卡、组件 implements 空间路线、假设 challenges 空间基本假设、异常 suspects）
    let mut space_db = space.load()?.0;
    for link in [
        Link::new(format!("{demo_id_for_space}/bl_dense"), crate::Role::FromPaper, "paper_rag2024"),
        Link::new(format!("{demo_id_for_space}/bl_hybrid"), crate::Role::FromPaper, "paper_rag2024"),
        Link::new(format!("{demo_id_for_space}/lin_a_ret"), crate::Role::Implements, "card_dom_route_1"),
        Link::new(format!("{demo_id_for_space}/lin_b_bm25"), crate::Role::Implements, "card_dom_route_1"),
        Link::new(format!("{demo_id_for_space}/h_cause_boundary"), crate::Role::Challenges, "card_dom_assump_1").with_target_rev(1),
        Link::new(format!("{demo_id_for_space}/an_cross_1"), crate::Role::Suspects, "card_dom_assump_1"),
        Link::new("card_dom_route_1", crate::Role::Claims, format!("{demo_id_for_space}/card_i1")),
    ] {
        space_db.links.insert_checked(link, Layer::Space).map_err(|e| invalid(e.to_string()))?;
    }
    space.save_links(&space_db.links)?;
    Ok(project)
}
