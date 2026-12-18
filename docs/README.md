# MAUI documentation

English · [简体中文](https://github.com/rust-maui/maui/blob/main/docs/zh/README.md)

| I want to…                      | Start here                                                                                 |
| ------------------------------- | ------------------------------------------------------------------------------------------ |
| Create my first app             | [Quick start](https://github.com/rust-maui/maui/blob/main/docs/src/quick-start.md)         |
| Learn the view model            | [Core concepts](https://github.com/rust-maui/maui/blob/main/docs/src/concepts/overview.md) |
| Prepare a device or browser     | [Platform guides](https://github.com/rust-maui/maui/blob/main/docs/src/SUMMARY.md)         |
| Use native services             | [Platform plugins](https://github.com/rust-maui/maui/blob/main/docs/src/extensions.md)     |
| Call MAUI from another language | [C API and Python example](https://github.com/rust-maui/maui/blob/main/docs/src/ffi.md)    |

## Preview the site

The site uses Astro. Install Node.js 22.23.4+ and pnpm, then run from the repository root.

```sh
pnpm --dir docs install --frozen-lockfile
pnpm --dir docs dev
```

Open the address printed by Astro. The English guide is at `/docs/` and the Chinese guide is at `/docs/zh/`.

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

`build` writes the main site to `dist/`. `build:plugins` writes the plugin pages, JSON and search index to `dist-plugins/`. Set `MAUI_SITE_URL` before either build to change the site origin. Use `plugins:sync` without `--published` to scan crates.io directly.
