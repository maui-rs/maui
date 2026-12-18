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

1. Use the [Visual Studio Installer](https://visualstudio.microsoft.com/downloads/)
   to install **Desktop development with C++** in Visual Studio or
   [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/).
   Select the MSVC C++ tools for your target architecture and a Windows 10 or
   Windows 11 SDK.

   If you downloaded `vs_BuildTools.exe`, select the workload by running this
   command from your download folder in PowerShell:

   ```powershell
   .\vs_BuildTools.exe --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended
   ```

2. Open the matching **Developer PowerShell** or **Native Tools Command Prompt**
   from the Start menu so the MSVC tools are available.
3. [Install or update stable Rust](../quick-start.md#create-a-project), then check
   the active toolchain and linker in your developer shell:

   ```sh
   rustc -vV
   where.exe link.exe
   ```

   The `host` line should show `x86_64-pc-windows-msvc` or
   `aarch64-pc-windows-msvc` for a native build. Check that the first `link.exe`
   result is under your Visual Studio or Build Tools installation, not a Git or
   MSYS folder. These steps don't cover the GNU toolchain.

## `maui_platform` features {#maui-platform-features}

Use `maui_platform` without extra features for Win32 windows, Direct3D 11
graphics, and DirectWrite text. `font-kit` has no effect on Windows.

## Platform notes {#platform-notes}

Use a GPU and driver that support Direct3D 11. For a native `--release` build,
MAUI uses the Windows SDK's `fxc.exe` to compile and embed shaders. A default
debug build does not use `fxc.exe` at build time.

## Build and package {#package}

Run `maui build windows --release` to build an EXE. For MSIX, customize `platforms/windows/AppxManifest.xml`, put Windows SDK MakeAppx and SignTool on PATH, set `MAUI_WINDOWS_CERT_SHA1` to a matching certificate thumbprint and add `--format msix`.
