# Noto 测试字体

[English](https://github.com/maui-rs/maui) · 简体中文

视觉测试使用以下未经修改的 Regular 字体，让不同设备使用相同的回退字体。[阿拉伯文和希伯来文字体](https://github.com/maui-rs/maui/tree/main/crates/core/maui/test_fonts/noto)与文本排版测试共用。

| 文字 | 来源 |
| --- | --- |
| 阿拉伯文、希伯来文和天城文 | [Noto TrueType 字体](https://github.com/notofonts/notofonts.github.io) |
| 中文、日文假名和韩文 | [Noto Sans CJK SC](https://github.com/notofonts/noto-cjk) |

[下载脚本](https://github.com/maui-rs/maui/blob/main/tools/maui_visual_tests/fonts/fetch-cjk-font.sh)从指定版本获取 CJK 字体，并校验 SHA-256。

所有字体均采用 [SIL Open Font License 1.1](https://github.com/maui-rs/maui/blob/main/tools/maui_visual_tests/fonts/noto/OFL.txt)。
