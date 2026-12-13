<div align="center">
  <img src="design/app-icon/yothertray-mark.svg" width="96" alt="yOtherTray">
  <h1>yOtherTray</h1>
  <p><strong>基于 GPUI 构建的 Windows 11 其他系统托盘图标管理工具</strong></p>
  <p><a href="./README.en.md">English</a> · 简体中文</p>
  <p>
    <img alt="Version" src="https://img.shields.io/badge/version-0.1.0-blue?style=flat-square">
    <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2011%20x64-0078D4?style=flat-square">
    <img alt="License" src="https://img.shields.io/badge/license-MIT-green?style=flat-square">
  </p>
</div>

<p align="center">
  <img src="docs/screenshot.png" alt="yOtherTray">
</p>

## 功能

- 列出全部托盘记录，显示可执行文件路径和失效标记。
- 每行开关控制图标显示在任务栏上，或收进溢出菜单。
- 批量操作：全部显示、全部隐藏、清理程序已不存在的记录。
- 支持按名称或路径搜索。
- 行内菜单：打开文件所在位置、删除该条记录。

## 下载

从 [Releases](../../releases/latest) 下载 `yOtherTray.exe`，双击运行即可。

## 命令行

```sh
yOtherTray.exe --dump    # 按名称、可见性、状态、路径列出全部条目
yOtherTray.exe --names   # 列出每个条目的候选名称来源
yOtherTray.exe --help
```

## 支持平台

| 系统 | 支持情况 |
| :--- | :--- |
| **Windows** | Windows 11，x64 |

## 构建

需要 Rust stable（MSVC 工具链）和 Windows SDK。

```sh
cargo build --release
cargo test
```

## 项目结构

```text
src/main.rs    应用入口、窗口、命令行
src/view.rs    托盘列表界面
src/data.rs    注册表读写、显示名称解析
src/i18n.rs    简体中文 / English 文案
src/theme.rs   Windows 强调色主题
assets/        exe 图标
design/        图标源文件
docs/          README 截图
```

## 许可证

[MIT](LICENSE)
