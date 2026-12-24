# MAUI 文档

[English](https://github.com/maui-rs/maui) · 简体中文

| 我想做什么          | 从这里开始                                            |
| ------------------- | ----------------------------------------------------- |
| 创建第一个应用      | [快速入门](https://maui.rs/docs/zh)                   |
| 学习如何编写视图    | [核心概念](https://maui.rs/docs/zh/concepts/overview) |
| 配置设备或浏览器    | [各平台指南](https://maui.rs/zh#platforms)            |
| 调用系统服务        | [平台插件](https://maui.rs/docs/zh/extensions)        |
| 从其他语言调用 MAUI | [C 接口与 Python 示例](https://maui.rs/docs/zh/ffi)   |

## 预览文档站

文档站使用 Astro。安装 Node.js 22.23.4 或更高版本和 pnpm 后，在仓库根目录执行以下命令。

```sh
pnpm --dir docs install --frozen-lockfile
pnpm --dir docs dev
```

打开 Astro 输出的地址。中文指南位于 `/docs/zh/`，英文指南位于 `/docs/`。

官网部署时会构建 [Material UI](https://github.com/maui-rs/material_ui/tree/main/example) 示例，并保留线上已有的 [Liquid UI](https://github.com/maui-rs/liquid_ui) 示例。Liquid UI 仓库有了 `main` 分支后，每次部署都会构建两个示例。本地预览时，将 `material_ui` 和 `liquid_ui` 与 `maui` 放在同一目录下，在 MAUI 仓库中执行以下命令。

```sh
cargo build --locked -p maui_cli
pnpm --dir docs build
PATH="$PWD/target/debug:$PATH" pnpm --dir docs gallery:build
pnpm --dir docs preview
```

打开 `/zh/examples` 默认展示 Material UI，打开 `/zh/examples#liquid_ui` 可直接选中 Liquid UI。切换示例时支持浏览器前进和后退。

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

`build` 将主站写入 `dist/`，`build:plugins` 将插件页面、JSON 和搜索索引写入 `dist-plugins/`。两者都可以通过 `MAUI_SITE_URL` 设置网站地址。省略 `--published` 时，`plugins:sync` 扫描 crates.io 上直接依赖 `maui` 或 `maui_plugin` 的包，以及带有 `maui` 关键词的包。详见[收录规则](https://maui.rs/docs/zh/extensions#libraries)。

## 刷新插件详情

构建插件站后，在另一个终端运行 `pnpm --dir docs plugins:serve`。开发和预览服务器会把 `/plugin-api/` 转发到本机 4381 端口。未启动服务时，页面显示上次静态构建的内容。

每日扫描更新收录名单和搜索索引。打开详情页时，每个包每小时最多刷新一次。请求失败时保留上次成功获取的数据。

列表支持按关键词和平台筛选。关键词合并了 crates.io 的分类和关键词，分类在前，重复项只显示一次。筛选信息与 README、更新日志和示例一起更新。

Caddy 和 systemd 配置见`docs/deploy/plugins/README-ZH.md`。
