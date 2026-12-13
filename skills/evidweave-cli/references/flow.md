# 可播放的计算图

用 `rc-cli ai "$P" example --json` 获取带当前 revision 的完整计划。示例是教学算例，禁止冒充真实实验。复用已有卡时去掉 card 步骤，用 get 中的 computation.graph 做底稿。只要图时去掉 overview。要关联来源，把 graph.targets 设成经过核对的其他卡片 ID。系统生成双向查询，不要手动再写反向边。

```json
{"op":"computation","id":"note_example","graph":{
  "nodes":[
    {"id":"x","label":"输入","op":"input","value":3},
    {"id":"y","label":"平方","op":"mul","inputs":["x","x"]}
  ],
  "loss":"y","targets":[],
  "animation":{"step_ms":850,"captions":{"y":"输入与自身相乘。"},"reverse_captions":{"x":"两条路径累加，梯度为 6。"}}
}}
```

- 仅知道结构时全部节点省略 op 和 value，inputs 写上游节点 ID。支持指定 loss 回溯，也可从所有末端回溯。只显示依赖方向，不填造梯度。
- 已知标量算例时，每个节点都指定 op。input 指定有限数值且没有输入；add 至少两个输入；mul 两个；neg、relu、tanh、stop 一个。stop 阻断梯度。必须指定 loss。重复输入保留重数。
- 生成有向无环图，循环按实际时间步展开。每个节点要有唯一 id 和可读 label。最多 2048 个节点、8192 条输入边。step_ms 为 100–10000。两个说明字典只用本图节点 ID。绘制与求导由研脉执行，不嵌入脚本。
- preview 结果中的 playback.forward 和 reverse 为节点下标顺序。values 和 gradients 按 nodes 原顺序排列。上例应得到 y=9、输入梯度 6。结构快照和真实运行轨迹保持只读。
