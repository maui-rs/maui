---
title: "Windows"
description: "配置 MSVC、Windows SDK 和 Direct3D 11。"
---

# Windows

[English](../../src/platforms/windows.md) · 简体中文

通过 Visual Studio 或独立生成工具安装 C++ 工具链。

## 支持的版本 {#supported-versions}

使用 [Windows 10 或更高版本](https://doc.rust-lang.org/rustc/platform-support.html)、MSVC 工具链和支持 Direct3D 11 的显卡。

## 系统依赖 {#system-dependencies}

在 [Visual Studio Installer](https://visualstudio.microsoft.com/downloads/) 中安装“使用 C++ 的桌面开发”、目标架构的 MSVC 和 Windows 10 或 11 SDK。也可在下载目录的 PowerShell 执行安装命令。

```powershell
.\vs_BuildTools.exe --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended
```

打开匹配的开发人员终端，[安装 Rust](../quick-start.md#create-a-project)，再检查工具链和链接器。

```sh
rustc -vV
where.exe link.exe
```

主机目标应为 `x86_64-pc-windows-msvc` 或 `aarch64-pc-windows-msvc`。首个 `link.exe` 应来自 Visual Studio 或 Build Tools。

## `maui_platform` 功能 {#maui-platform-features}

使用默认 Win32、DirectWrite 和 Direct3D 11 支持，无需额外特性。

## 平台说明 {#platform-notes}

GPU 和驱动需支持 Direct3D 11。原生发布构建使用 Windows SDK 的 `fxc.exe` 编译着色器。

## 构建与打包 {#package}

使用 `maui build windows --release` 生成 EXE。打包 MSIX 时编辑 `platforms/windows/AppxManifest.xml`，把 Windows SDK 的 MakeAppx 和 SignTool 加入 PATH，将 `MAUI_WINDOWS_CERT_SHA1` 设为匹配的证书指纹，增加 `--format msix`。
