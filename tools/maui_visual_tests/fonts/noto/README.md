# Noto test fonts

English · [简体中文](https://github.com/rust-maui/maui/blob/main/tools/maui_visual_tests/fonts/noto/README-ZH.md)

The visual tests use these unmodified Regular faces for consistent text fallback.

| Scripts | Source |
| --- | --- |
| Arabic, Hebrew and Devanagari | [Noto hinted TrueType fonts](https://github.com/notofonts/notofonts.github.io) |
| Chinese, Japanese kana and Korean Hangul | [Noto Sans CJK SC](https://github.com/notofonts/noto-cjk) |

The [download script](https://github.com/rust-maui/maui/blob/main/tools/maui_visual_tests/fonts/fetch-cjk-font.sh) fetches the CJK file from a pinned revision and verifies its SHA-256 checksum.

All faces use the [SIL Open Font License 1.1](https://github.com/rust-maui/maui/blob/main/tools/maui_visual_tests/fonts/noto/OFL.txt).
