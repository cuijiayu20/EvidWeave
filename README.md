<p align="center">
  <img src="crates/rc-app/assets/app-icon.png" width="88" alt="研脉应用图标">
</p>

<h1 align="center">研脉 · EvidWeave</h1>

<p align="center"><strong>给机器学习研究者的本地实验工作台</strong><br>
并排比较实验，从结果追到模型版本、源码和当时的判断。</p>

<p align="center">
  <a href="CHANGELOG.md"><img alt="版本 0.4.17" src="https://img.shields.io/badge/version-0.4.17-4055CE"></a>
  <a href="#安装"><img alt="macOS 源码安装" src="https://img.shields.io/badge/macOS-build_from_source-333D50?logo=apple"></a>
  <a href="LICENSE"><img alt="MIT 许可证" src="https://img.shields.io/badge/license-MIT-137864"></a>
</p>

<p align="center">
  <a href="#安装"><strong>安装</strong></a> ·
  <a href="#试用示例">试用示例</a> ·
  <a href="docs/guide.md">使用手册</a> ·
  <a href="CHANGELOG.md">更新记录</a> ·
  <a href="https://github.com/cuijiayu20/EvidWeave/issues">反馈问题</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/compare-dark.png">
  <img alt="比较画布中，两张实验卡并排展示相同样本上的召回率、模型版本与差值" src="docs/images/compare.png" width="100%">
</picture>

<p align="center"><sub>内置合成示例 · 在同一组 200 个样本上比较两次实验，点击任意一侧可查看原始评测。</sub></p>

## 用研脉做研究

| 你想知道 | 从哪里开始 |
| --- | --- |
| 这次改动带来了多少提升？ | 在实验树点「对比」，选择另一项实验。两张卡分别显示结果、版本和评测条件，支持交换 A 和 B。 |
| 哪个版本引入了这个模块？ | 从版本树沿分支回看改动，或在方法框架中跨版本查找模块，进入实现架构核对源码。 |
| 哪些证据支持或削弱了假设？ | 把问题、假设、预测和观察拖到推理画布。选中卡片查看直接关联，点空白处查看整张画布的关联。 |
| 写论文时能找到原始依据吗？ | 从指标回到评测和运行，导出实验清单、评测明细、论文表格与证据附录。 |

<table>
<tr>
<td width="50%"><a href="docs/images/reasoning.png"><img src="docs/images/reasoning.png" alt="围绕科学问题展开假设、方案、实验和结论"></a></td>
<td width="50%"><a href="docs/images/method.png"><img src="docs/images/method.png" alt="检索框架中的条件分支、回路和子模块"></a></td>
</tr>
<tr>
<td><strong>推理画布</strong> · 同一张卡可以在多个画布中引用。</td>
<td><strong>方法框架</strong> · 一套框架一张卡，双击逐层查看模块。</td>
</tr>
</table>

## 安装

目前提供 **macOS 源码安装**。仓库尚未发布预编译的 DMG 或 Homebrew 安装包。以下步骤在 Apple Silicon Mac 上用 Rust 1.100.1 验证。打包脚本会为当前 Mac 的架构构建应用并在本机签名。

### 1. 准备编译工具

打开「终端」，运行下面的命令。若弹出安装提示，等待安装完成。已安装命令行工具的用户可跳过这一步。

```sh
xcode-select --install
```

如果还没有 Rust，运行 [Rustup 官方安装命令](https://rustup.rs/)，按提示选择默认配置。

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

重新打开终端，确认以下三条命令都能输出版本号。

```sh
git --version
rustc --version
cargo --version
```

### 2. 获取源码并构建

在想存放源码的目录运行。首次构建需要联网下载依赖，完成后会打印应用路径。

```sh
git clone https://github.com/cuijiayu20/EvidWeave.git
cd EvidWeave
scripts/package-macos.sh release
```

### 3. 放进「应用程序」

在同一个终端窗口校验应用，查看版本，然后在访达中定位它。

```sh
app="${CARGO_TARGET_DIR:-target}/release/EvidWeave.app"
codesign --verify --deep --strict "$app"
"$app/Contents/MacOS/rc-cli" --version
open -R "$app"
```

签名校验成功时通常没有输出。确认下一行显示 `rc-cli 0.4.17` 后，在访达中按住 ⌘，把选中的应用拖到「应用程序」，再双击打开。应用显示名称为「研脉」。已有旧版请先看[升级说明](#升级与备份)。

首次使用可从「项目 → 管理空间」创建空间，再点「项目 → 新建项目」。想先看一套完整记录，可以直接运行下面的示例。

## 试用示例

退出正在运行的研脉，在仓库根目录执行。这里用打包时一同生成的命令行工具创建独立的「长文本推理」演示空间，所有数据均为合成数据。

```sh
bin="${CARGO_TARGET_DIR:-target}/release"
demo="$HOME/EvidWeave-Demo"
"$bin/rc-cli" demo "$demo"
"$bin/rc-cli" validate "$demo"
"$bin/rc-app" --space "$demo"
```

首次创建时请选择新目录。下次可在研脉的「项目 → 管理空间」中打开主目录下的 `EvidWeave-Demo`，无需再创建。

1. **看结果**。打开「方案 S1 跨基线对比与去重排消融验证」，看完整方案相对原版、去掉重排后分别相差多少。
2. **做比较**。点「比较实验」，在另一张卡选择「固定切分 vs 扩大 top_k 预算区分实验」。核对两边的指标、样本范围和参照评测。
3. **查依据**。打开「研究推理 → 方法框架」，双击方法卡，进入「检索候选片段」查看子模块。

## 升级与备份

先在「设置 → 备份与恢复」导出空间备份，确认成功后退出研脉。在原仓库根目录运行下面的命令。

```sh
git pull --ff-only
scripts/package-macos.sh release
open -R "${CARGO_TARGET_DIR:-target}/release/EvidWeave.app"
```

在访达中用新应用替换原来的应用，保持原文件名和安装位置。若旧包叫「研脉.app」，先将新包改成相同的名字，避免出现两个启动图标。

**恢复空间需要保留 `.tar.gz` 备份包。** CSV 用于分析。外部源码、模型权重和原始训练目录需要分别保存。详见[备份与恢复](docs/guide.md#备份与恢复)。

<details>
<summary>安装遇到问题？</summary>

| 现象 | 处理方法 |
| --- | --- |
| 找不到 `cargo` | 完成 Rustup 安装后重开终端，运行 `cargo --version`。用 Rustup 管理的工具链过旧时可运行 `rustup update stable`。 |
| 找不到打包脚本 | 确认终端位于含有 `Cargo.toml` 和 `scripts/` 的仓库根目录。 |
| 找不到应用包 | 先检查构建是否成功。若设置了 `CARGO_TARGET_DIR`，应用在该目录的 `release/` 下。 |
| 签名校验报错 | 先不要替换现有应用。检查打包日志，重新构建并校验。 |

仍无法解决时，请在 [Issues](https://github.com/cuijiayu20/EvidWeave/issues) 附上 macOS 版本、芯片型号、Rust 版本和报错片段。提交前请移除私人路径与实验数据。

</details>

## 文档与开发

- [使用手册](docs/guide.md) · [设计与数据关系](设计.md) · [更新记录](CHANGELOG.md)
- [命令行与 Codex 技能](docs/guide.md#使用研脉-cli-和-codex-技能) · [Python 记录器与导出](docs/guide.md#记录与导出) · [开发与测试](docs/guide.md#开发与测试)

研脉采用 [MIT 许可证](LICENSE)。
