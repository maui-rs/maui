---
title: "Windows"
description: "配置 MSVC、Windows SDK 和 Direct3D 11。"
---

# Windows

[English](../../src/platforms/windows.md) · 简体中文

安装 MSVC C++ 生成工具和 Windows SDK 以构建 MAUI 应用。

## 支持的版本 {#supported-versions}

使用 [Windows 10 或更高版本](https://doc.rust-lang.org/rustc/platform-support.html)、MSVC 工具链和支持 Direct3D 11 的显卡。

## 系统依赖 {#system-dependencies}

1. 在 [Visual Studio Installer](https://visualstudio.microsoft.com/downloads/) 中，为 Visual Studio 或 [Visual Studio 生成工具](https://visualstudio.microsoft.com/visual-cpp-build-tools/) 选择“使用 C++ 的桌面开发”。勾选目标架构的 MSVC 和 Windows 10 或 11 SDK。

   如果已下载 `vs_BuildTools.exe`，也可以在下载目录中打开 PowerShell，运行以下命令安装该工作负载。

   ```powershell
   .\vs_BuildTools.exe --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended
   ```

2. 从开始菜单打开与目标架构匹配的 **Developer PowerShell** 或 **Native Tools Command Prompt**。
3. [安装或更新 Rust](../quick-start.md#create-a-project)，然后检查工具链和链接器。

   ```sh
   rustc -vV
   where.exe link.exe
   ```

   在本机编译时，`host` 应为 `x86_64-pc-windows-msvc` 或 `aarch64-pc-windows-msvc`。首个 `link.exe` 应来自 Visual Studio 或生成工具。

## `maui_platform` 功能 {#maui-platform-features}

`maui_platform` 使用 Win32 创建窗口、Direct3D 11 绘制图形、DirectWrite 渲染文字，无需启用额外功能。

## 平台说明 {#platform-notes}

在 Windows 上，调试和发布构建默认都使用 Windows SDK 中的 `fxc.exe` 编译着色器。如果 MAUI 找不到该工具，请将 `MAUI_FXC_PATH` 设为 `fxc.exe` 的完整路径。

## 构建与打包 {#package}

使用 `maui build windows --release` 生成 EXE。打包 MSIX 时编辑 `platforms/windows/AppxManifest.xml`，把 Windows SDK 的 MakeAppx 和 SignTool 加入 PATH，将 `MAUI_WINDOWS_CERT_SHA1` 设为匹配的证书指纹，增加 `--format msix`。
