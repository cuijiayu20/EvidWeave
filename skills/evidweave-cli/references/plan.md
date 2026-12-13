# 计划格式与合并

```sh
rc-cli ai "$P" list --json
rc-cli ai "$P" get "$ID" --json
rc-cli ai "$P" overview --json
rc-cli ai "$P" preview @plan.json --json
rc-cli ai "$P" apply @plan.json --json
```

全部命令可加 `--space "$S"` 校验归属。同一批使用同一个项目和空间。计划只含 `revision` 和按顺序执行的 `steps`。用本次读取的 revision，创建时生成 `note_` 加随机 UUID。先创建再引用。任一步非法则整批不提交。

## 新建并置顶

下面展示最小完整结构。实际更新总览时，把 pinned 加入已读到的 config，保留原有区块、标题和顺序。只需要卡片就省去 overview。

```json
{
  "revision": "替换为本次读取值",
  "steps": [
    {"op":"card","id":"note_example","title":"低照度样本复核"},
    {"op":"record","id":"note_example","doc":{
      "properties":[["卡片类型","复核"],["状态","待核对"]],
      "blocks":[{"paragraph":"等待研究者确认样本范围。"}]
    }},
    {"op":"overview","config":{"title":"本周复核","panels":[
      {"kind":"stats"},{"kind":"pinned","title":"关注","ids":["note_example"]},
      {"kind":"pending","limit":5},{"kind":"computations"}
    ]}}
  ]
}
```

## 修改已有卡

把 get 返回的 `doc` 原样放入 `original`，深拷贝后修改指定位置得到新的 `doc`。既有卡已有内容时不得省略 original。仅重命名自定义卡时才传 `title`。字段实例为 `["评测协议","同一测试集"]`。正文块逐一使用 `{"paragraph":"…" }`、`{"heading":"…"}`、`{"formula":"x^2"}`、`{"table":[["条件","值"],["示例","待测"]]}`、`{"mention":"已有卡片ID"}` 或 `{"picture":"项目中已有的托管相对路径"}`。表格每行列数相同。避免自引用、重复引用和外部图片路径。已有图片优先原样保留。

## 修改总览

只编辑读取结果中的 config。stats 为研究计数，progress 为实验进度，recent 为最近实验，observations 为最近观察，pending 为尚未实测的实验，computations 为计算图，pinned 为指定卡片。每个区块可设置 title，列表可设置 limit（1–48）。仅 pinned 可以带 ids，按顺序列出 1–48 张不同的有效卡片。总览标题最多 48 字，区块数 1–24。计数、播放数据、resolved 和 stats 来自后端，不能写回。恢复默认用 `{"op":"reset_overview"}`。

## 画布操作

同一个计划也支持编排画布，具体字段与组卡例子见[画布编排](canvas.md)。

## 补充执行记录

以下片段只示范属性合并。写整篇实验必须遵循[实验文章模板](experiment-report.md)，不以这个片段交付。

读取版本卡或实验卡的 `traceability` 核对来源，写入时只提交合并后的 `doc`。以下为演示用的一步，假设此前正文和属性均为空，编号为虚构示例。

```json
{"op":"record","id":"exp_distinguish","original":{"properties":[],"blocks":[]},"doc":{"properties":[["代码仓库","example/retrieval"],["Git 提交号","abc0123（基础提交）"],["GitHub 编号","example/retrieval#42（PR）"],["改动说明","固定切片，top_k 从 5 调至 10"],["配置与权重","沿用原权重"],["溯源依据","演示实验日志 · 设置"]],"blocks":[{"paragraph":"这组比较共用同一批跨段题。"}]}}
```
