# Bundled fonts

All under the SIL Open Font License 1.1 (`OFL-*.txt` here), compiled into the binary.

| Files | From | Changed |
|---|---|---|
| `NotoSans*` | notofonts.github.io | `NotoSansMono` cut down to Latin, Greek and Cyrillic |
| `NotoSansCJK-Subset.otf` | notofonts/noto-cjk 2.004, Simplified Chinese build | cut down with `subset-cjk.py` to GB 2312, Big5 level 1, JIS X 0208 with the IBM name characters, KS X 1001 and every Hangul syllable; Japanese, Korean and Traditional shapes kept |
| `NotoEmoji-Regular.ttf`, `Caveat-SemiBold.ttf` | google/fonts | one weight taken from the variable font |

Rarer Chinese characters: put a complete Noto Sans CJK in a folder and call `add_fonts`. `missing_glyphs` says which characters can't be printed.
