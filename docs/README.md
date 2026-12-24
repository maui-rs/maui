# MAUI documentation

English · [简体中文](https://github.com/maui-rs/maui/blob/main/docs/zh/README.md)

| I want to…                      | Start here                                              |
| ------------------------------- | ------------------------------------------------------- |
| Create my first app             | [Quick start](https://maui.rs/docs)                     |
| Learn the view model            | [Core concepts](https://maui.rs/docs/concepts/overview) |
| Prepare a device or browser     | [Platform guides](https://maui.rs#platforms)            |
| Use native services             | [Platform plugins](https://maui.rs/docs/extensions)     |
| Call MAUI from another language | [C API and Python example](https://maui.rs/docs/ffi)    |

## Preview the site

The site uses Astro. Install Node.js 22.23.4+ and pnpm, then run from the repository root.

```sh
pnpm --dir docs install --frozen-lockfile
pnpm --dir docs dev
```

Open the address printed by Astro. The English guide is at `/docs/` and the Chinese guide is at `/docs/zh/`.

Each deployment builds [Material UI](https://github.com/maui-rs/material_ui/tree/main/example) and keeps the existing [Liquid UI](https://github.com/maui-rs/liquid_ui) gallery until its `main` branch is available. Subsequent deployments build both galleries. To preview both locally, check out `material_ui` and `liquid_ui` alongside `maui`, then run these commands from the MAUI repository.

```sh
cargo build --locked -p maui_cli
pnpm --dir docs build
PATH="$PWD/target/debug:$PATH" pnpm --dir docs gallery:build
pnpm --dir docs preview
```

Open `/examples` for Material UI or `/examples#liquid_ui` for Liquid UI. The gallery switches in place and supports browser history.

## Edit a guide

Keep matching paths and heading IDs in `docs/src/` and `docs/zh/`. Add new chapters
to both `SUMMARY.md` files. Run the site checks before submitting changes.

```sh
pnpm --dir docs test:docs
pnpm --dir docs typecheck
```

## Preview plugins and search

The guides and plugin directory build independently. Run these commands to preview both search indexes with the current plugin catalog. Python 3.11+ is required to fetch the catalog.

```sh
pnpm --dir docs plugins:sync --published
pnpm --dir docs test:plugins
pnpm --dir docs preview
```

`build` writes the main site to `dist/`. `build:plugins` writes the plugin pages, JSON and search index to `dist-plugins/`. Set `MAUI_SITE_URL` before either build to change the site origin. Run `plugins:sync` without `--published` to scan crates.io for dependents of `maui` and `maui_plugin` and crates with the `maui` keyword. See the [directory rules](https://maui.rs/docs/extensions#libraries).

## Refresh package details

Run `pnpm --dir docs plugins:serve` in a second terminal after building the plugin site. Both preview and dev forward `/plugin-api/` to the local service on port 4381. Without the service, the site displays the last static build.

The daily scan updates the directory and search index. Opening a package refreshes its data at most once an hour. If a request fails, the site keeps the last successful data.

The keyword filter combines crates.io categories and keywords, listing categories first and removing duplicates. The directory reads keyword and platform updates from the same cache as the README, changelog and example.

For Caddy and systemd, see `docs/deploy/plugins/README.md`.
