# Noto test fonts

English · [简体中文](https://github.com/maui-rs/maui/blob/main/tools/maui_visual_tests/fonts/noto/README-ZH.md)

The visual tests use unmodified Regular faces for consistent text fallback. The [Arabic and Hebrew fonts](https://github.com/maui-rs/maui/tree/main/crates/core/maui/test_fonts/noto) are shared with the text layout tests.

| Scripts | Source |
| --- | --- |
| Arabic, Hebrew and Devanagari | [Noto hinted TrueType fonts](https://github.com/notofonts/notofonts.github.io) |
| Chinese, Japanese kana and Korean Hangul | [Noto Sans CJK SC](https://github.com/notofonts/noto-cjk) |

The [download script](https://github.com/maui-rs/maui/blob/main/tools/maui_visual_tests/fonts/fetch-cjk-font.sh) fetches the CJK file from a pinned revision and verifies its SHA-256 checksum.

All faces use the [SIL Open Font License 1.1](https://github.com/maui-rs/maui/blob/main/tools/maui_visual_tests/fonts/noto/OFL.txt).
