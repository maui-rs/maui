---
title: Windows
description: Set up MSVC and the Windows SDK to build and run a MAUI app on Windows.
---

# Windows

English · [简体中文](../../zh/platforms/windows.md)

Install the MSVC C++ build tools and Windows SDK to build your MAUI app.

## Supported versions {#supported-versions}

Use [Windows 10 or later](https://doc.rust-lang.org/rustc/platform-support.html) with MSVC and a GPU that supports Direct3D 11.

## System dependencies {#system-dependencies}

1. In the [Visual Studio Installer](https://visualstudio.microsoft.com/downloads/), select **Desktop development with C++** for Visual Studio or [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/). Include MSVC for your target architecture and the Windows 10 or 11 SDK.

   If you downloaded `vs_BuildTools.exe`, you can install the workload from the download folder in PowerShell.

   ```powershell
   .\vs_BuildTools.exe --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended
   ```

2. From the Start menu, open **Developer PowerShell** or **Native Tools Command Prompt** for your target architecture.
3. [Install or update Rust](../quick-start.md#create-a-project), then check the toolchain and linker.

   ```sh
   rustc -vV
   where.exe link.exe
   ```

   For a native build, `host` should be `x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`. The first `link.exe` should come from Visual Studio or Build Tools.

## `maui_platform` features {#maui-platform-features}

`maui_platform` uses Win32 for windows, Direct3D 11 for graphics, and DirectWrite for text. No extra features are required.

## Platform notes {#platform-notes}

On Windows, both debug and release builds use the Windows SDK’s `fxc.exe` to compile shaders by default. If MAUI can’t find it, set `MAUI_FXC_PATH` to the full path to `fxc.exe`.

## Build and package {#package}

Run `maui build windows --release` to build an EXE. For MSIX, customize `platforms/windows/AppxManifest.xml`, put Windows SDK MakeAppx and SignTool on PATH, set `MAUI_WINDOWS_CERT_SHA1` to a matching certificate thumbprint and add `--format msix`.
