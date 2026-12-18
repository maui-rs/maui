# MAUI 文档

[English](https://github.com/rust-maui/maui) · 简体中文

| 我想做什么          | 从这里开始                                                                           |
| ------------------- | ------------------------------------------------------------------------------------ |
| 创建第一个应用      | [快速入门](https://github.com/rust-maui/maui/blob/main/docs/zh/quick-start.md)       |
| 学习如何编写视图    | [核心概念](https://github.com/rust-maui/maui/blob/main/docs/zh/concepts/overview.md) |
| 配置设备或浏览器    | [各平台指南](https://github.com/rust-maui/maui/blob/main/docs/zh/SUMMARY.md)         |
| 调用系统服务        | [平台插件](https://github.com/rust-maui/maui/blob/main/docs/zh/extensions.md)        |
| 从其他语言调用 MAUI | [C 接口与 Python 示例](https://github.com/rust-maui/maui/blob/main/docs/zh/ffi.md)   |

## 预览文档站

文档站使用 Astro。安装 Node.js 22.23.4 或更高版本和 pnpm 后，在仓库根目录执行以下命令。

```sh
pnpm --dir docs install --frozen-lockfile
pnpm --dir docs dev
```

打开 Astro 输出的地址。中文指南位于 `/docs/zh/`，英文指南位于 `/docs/`。

## 修改指南

在 `docs/src/` 和 `docs/zh/` 中使用相同的相对路径和标题 ID。新增章节时更新两份 `SUMMARY.md`，提交前执行以下检查。

```sh
pnpm --dir docs test:docs
pnpm --dir docs typecheck
```

## 预览插件和搜索

文档与插件目录独立构建。完成文档检查后，执行以下命令即可用线上插件数据预览两套搜索索引。下载插件数据需要 Python 3.11 或更高版本。

```sh
pnpm --dir docs plugins:sync --published
pnpm --dir docs test:plugins
pnpm --dir docs preview
```

`build` 将主站写入 `dist/`，`build:plugins` 将插件页面、JSON 和搜索索引写入 `dist-plugins/`。两者都可以通过 `MAUI_SITE_URL` 设置网站地址。如需直接扫描 crates.io，请执行 `plugins:sync` 并省略 `--published`。
