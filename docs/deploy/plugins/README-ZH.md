# 部署插件缓存

[English](https://github.com/maui-rs/maui) · 简体中文

服务需要 Python 3.11+ 和 `/usr/bin/gunicorn`。确保 `caddy` 组可读取 `/home/server/caddy/maui-plugins/public/plugin-data`。在服务器上的仓库根目录执行以下命令。

```sh
sudo install -d /opt/maui-plugin-cache/scripts
sudo install -m 644 docs/scripts/{sync_plugins.py,cache_plugins.py,plugin-platforms.json} /opt/maui-plugin-cache/scripts/
sudo install -m 644 docs/deploy/plugins/maui-plugin-cache.service /etc/systemd/system/
sudo install -m 644 docs/deploy/{maui.caddy,plugins/plugin-api.caddy} /etc/caddy/
sudo systemctl daemon-reload
sudo systemctl enable --now maui-plugin-cache
```

将 `maui.rs` 站点块的内容设为 `import /etc/caddy/maui.caddy`，统一处理文档、插件页和接口。保留 `disable_canonical_uris`，让 Caddy 直接返回目录中的 `index.html`，避免在网址末尾添加 `/`。

```sh
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
curl -fsS https://maui.rs/plugin-api/catalog.json
curl -fsS https://maui.rs/plugin-api/packages/material_ui.json
```

服务通过单个工作进程限制中英文页面对 crates.io 的请求频率。列表接口只返回每日构建后的更新，返回 `[]` 属于正常情况。SQLite 缓存存放在 `/var/lib/maui-plugin-cache`，静态站点部署不会覆盖该目录。

更新 Python 模块或平台列表后，重新安装这三个文件并执行 `sudo systemctl restart maui-plugin-cache`。发布时确保服务与目录的数据格式版本一致。重启期间仍可访问静态页面。
