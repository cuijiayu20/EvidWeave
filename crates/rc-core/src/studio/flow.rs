//! Computation cards are data. Only the scalar vocabulary below has derivatives.
//! Snapshot operators may have arbitrary names and are always shown as topology.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub targets: Vec<Id>,
    #[serde(default)]
    pub loss: Option<Id>,
    #[serde(default)]
    pub animation: Animation,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Animation {
    pub step_ms: Option<u32>,
    pub captions: BTreeMap<Id, String>,
    pub reverse_captions: BTreeMap<Id, String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: Id,
    pub label: String,
    #[serde(default)]
    pub inputs: Vec<Id>,
    #[serde(default)]
    pub op: Op,
    pub value: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    #[default]
    Structural,
    Input,
    Add,
    Mul,
    Neg,
    Tanh,
    Relu,
    Stop,
}
#[derive(Debug, Serialize)]
pub struct Tape {
    pub forward: Vec<usize>,
    pub reverse: Vec<usize>,
    pub levels: Vec<usize>,
    pub parents: Vec<Vec<usize>>,
    pub values: Option<Vec<f64>>,
    pub gradients: Option<Vec<f64>>,
}
impl Flow {
    pub fn snapshot(nodes: &[crate::GraphNode], edges: &[(Id, Id)]) -> Self {
        let mut inputs = BTreeMap::<_, Vec<_>>::new();
        for (a, b) in edges {
            inputs.entry(b).or_default().push(a.clone());
        }
        let nodes = nodes
            .iter()
            .map(|n| Node {
                id: n.id.clone(),
                label: n.op.clone(),
                inputs: inputs.remove(&n.id).unwrap_or_default(),
                op: Op::Structural,
                value: None,
            })
            .collect();
        Self {
            nodes,
            targets: vec![],
            loss: None,
            animation: Animation::default(),
        }
    }
    pub fn compile(&self) -> Result<Tape, String> {
        let count = self.nodes.len();
        if count == 0
            || count > 2048
            || self.nodes.iter().map(|n| n.inputs.len()).sum::<usize>() > 8192
        {
            return Err("计算图需要 1–2048 个节点，最多 8192 条边".into());
        }
        let mut ids = BTreeMap::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if n.id.trim().is_empty()
                || n.label.trim().is_empty()
                || ids.insert(n.id.as_str(), i).is_some()
            {
                return Err("节点编号须唯一，名称不能为空".into());
            }
        }
        if self
            .animation
            .step_ms
            .is_some_and(|n| !(100..=10000).contains(&n))
            || self
                .animation
                .captions
                .keys()
                .chain(self.animation.reverse_captions.keys())
                .any(|id| !ids.contains_key(id.as_str()))
        {
            return Err("动画每步需要 100–10000 毫秒，说明须引用图中的节点".into());
        }
        let numeric = self.nodes.iter().any(|n| n.op != Op::Structural);
        let mut children = vec![vec![]; count];
        let mut parents = vec![vec![]; count];
        let mut pending = vec![0; count];
        let mut levels = vec![0; count];
        let mut ready = std::collections::VecDeque::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if (n.op == Op::Input) != n.value.is_some() || n.value.is_some_and(|v| !v.is_finite()) {
                return Err(format!("只有输入节点可指定有限数值，请检查「{}」", n.label));
            }
            let arity = n.inputs.len();
            let valid = match n.op {
                Op::Structural => !numeric,
                Op::Input => arity == 0,
                Op::Add => arity >= 2,
                Op::Mul => arity == 2,
                _ => arity == 1,
            };
            if !valid {
                return Err(format!(
                    "「{}」输入数量不符，或在算例中混用了结构节点",
                    n.label
                ));
            }
            for k in &n.inputs {
                let &j = ids
                    .get(k.as_str())
                    .ok_or_else(|| format!("「{}」的输入不存在", n.label))?;
                parents[i].push(j);
                children[j].push(i);
            }
            pending[i] = arity;
            if arity == 0 {
                ready.push_back(i);
            }
        }
        let mut forward = Vec::new();
        while let Some(i) = ready.pop_front() {
            forward.push(i);
            for &j in &children[i] {
                levels[j] = levels[j].max(levels[i] + 1);
                pending[j] -= 1;
                if pending[j] == 0 {
                    ready.push_back(j);
                }
            }
        }
        if forward.len() != count {
            return Err("计算图包含环，请先按时间步展开循环".into());
        }
        let mut active = vec![false; count];
        if let Some(loss) = &self.loss {
            let &out = ids.get(loss.as_str()).ok_or("求导目标不存在")?;
            active[out] = true;
        } else if numeric {
            return Err("标量算例需要指定求导目标 loss".into());
        } else {
            for (i, c) in children.iter().enumerate() {
                active[i] = c.is_empty();
            }
        }
        let mut reverse = vec![];
        for &i in forward.iter().rev() {
            if !active[i] {
                continue;
            }
            reverse.push(i);
            if self.nodes[i].op != Op::Stop {
                for &j in &parents[i] {
                    active[j] = true;
                }
            }
        }
        let mut tape = Tape {
            forward,
            reverse,
            levels,
            parents,
            values: None,
            gradients: None,
        };
        if !numeric {
            return Ok(tape);
        }
        let mut v = vec![0f64; count];
        for &i in &tape.forward {
            let n = &self.nodes[i];
            let p = &tape.parents[i];
            v[i] = match n.op {
                Op::Input => n.value.unwrap(),
                Op::Add => p.iter().map(|&j| v[j]).sum(),
                Op::Mul => v[p[0]] * v[p[1]],
                Op::Neg => -v[p[0]],
                Op::Relu => v[p[0]].max(0.),
                Op::Tanh => v[p[0]].tanh(),
                Op::Stop => v[p[0]],
                Op::Structural => unreachable!(),
            };
            if !v[i].is_finite() {
                return Err("前向数值溢出".into());
            }
        }
        let mut grad = vec![0f64; count];
        grad[tape.reverse[0]] = 1.;
        for &i in &tape.reverse {
            let dy = grad[i];
            let p = &tape.parents[i];
            match self.nodes[i].op {
                Op::Add => {
                    for &j in p {
                        grad[j] += dy;
                    }
                }
                Op::Mul => {
                    grad[p[0]] += dy * v[p[1]];
                    grad[p[1]] += dy * v[p[0]];
                }
                Op::Neg => grad[p[0]] -= dy,
                Op::Relu if v[i] > 0. => grad[p[0]] += dy,
                Op::Tanh => grad[p[0]] += dy * (1. - v[i] * v[i]),
                _ => {}
            }
        }
        if grad.iter().any(|v| !v.is_finite()) {
            return Err("梯度数值溢出".into());
        }
        tape.values = Some(v);
        tape.gradients = Some(grad);
        Ok(tape)
    }
}
