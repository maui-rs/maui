# Deploy the plugin cache

English · [简体中文](https://github.com/maui-rs/maui/blob/main/docs/deploy/plugins/README-ZH.md)

The unit expects Python 3.11+, Gunicorn at `/usr/bin/gunicorn` and the `caddy` group to have read access to `/home/server/caddy/maui-plugins/public/plugin-data`. Run the following commands from the repository root on the host.

```sh
sudo install -d /opt/maui-plugin-cache/scripts
sudo install -m 644 docs/scripts/{sync_plugins.py,cache_plugins.py,plugin-platforms.json} /opt/maui-plugin-cache/scripts/
sudo install -m 644 docs/deploy/plugins/maui-plugin-cache.service /etc/systemd/system/
sudo install -m 644 docs/deploy/{maui.caddy,plugins/plugin-api.caddy} /etc/caddy/
sudo systemctl daemon-reload
sudo systemctl enable --now maui-plugin-cache
```

Use `import /etc/caddy/maui.caddy` as the body of the `maui.rs` site block. It serves the guides, plugin pages and API. Keep `disable_canonical_uris` enabled so Caddy serves each directory’s `index.html` without adding a trailing slash to the URL.

```sh
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
curl -fsS https://maui.rs/plugin-api/catalog.json
curl -fsS https://maui.rs/plugin-api/packages/material_ui.json
```

The service uses one worker to limit registry traffic across both languages. The list endpoint returns only updates since the daily build and may return `[]`. The SQLite cache lives in `/var/lib/maui-plugin-cache`, outside the directory replaced on deploy.

After changing either module or the platform list, reinstall all three files and run `sudo systemctl restart maui-plugin-cache`. Match the service and catalog schema when releasing changes. Static content remains available during restarts.
