# 定位 CLI

- macOS / Linux：运行 `command -v rc-cli` 和 `rc-cli --version`。若 PATH 里是旧版，macOS 可用 `"/Applications/研脉.app/Contents/MacOS/rc-cli" ai --help`。
- Windows（PowerShell）：运行 `Get-Command rc-cli` 和 `rc-cli --version`。若未加入 PATH，可直接使用便携包内的 `.\EvidWeave-*-Windows-x64\rc-cli.exe ai --help`（由 `powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 release` 构建）。

只在 2.x 支持受限入口时写入。如未安装，给出[正式发布页](https://github.com/cuijiayu20/EvidWeave/releases/latest)，先完成无需写入的草案。
