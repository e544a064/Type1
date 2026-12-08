# Store screenshots

The seven F-Droid/store screenshots per locale are composed from real emulator
captures. This file records the design rules; `scripts/make-store-screenshots.py`
is the executable source of truth and must be kept in step with it.

## Output

- 1080 × 1920 PNG, seven per locale.
- `fastlane/metadata/android/en-US/images/phoneScreenshots/1.png` … `7.png`
- `fastlane/metadata/android/fr-FR/images/phoneScreenshots/1.png` … `7.png`
- Every keyboard, suggestion strip and profiles page is a real app capture.
  Headlines, benefit rows, sentence cards and the spell-check underline are
  drawn by the composer.

Rebuild with:

```
python scripts/make-store-screenshots.py
```

It needs Pillow and the Segoe UI + Malgun Gothic fonts. On another OS point
`TYPE1_STORE_FONTS` at a directory containing `segoeui.ttf`, `segoeuib.ttf`
and `malgun.ttf`. To check reproducibility, run it twice and confirm
`git status` shows no image changes.

## Inputs

Raw captures live in `scripts/store-captures/`; their device setup, prefs
injection, typing coordinates and crop notes are in
[the captures README](../scripts/store-captures/README.md). If the keyboard UI
changes, recapture the affected raw files first, then rerun the composer.

## Canvas and palette

| Token        | Value       | Use |
|--------------|-------------|-----|
| `W`, `H`     | 1080 × 1920 | output |
| background   | `#090C12` → `#111723` | vertical gradient |
| `BRAND`      | `#4C6FFF`   | checks, dots, keyboard accents |
| `AMBER`      | `#FFC857`   | mistyped-token highlight |
| `TEXT`       | `#F0F4FC`   | headlines and body |
| `MUTED`      | `#9CA8BC`   | subheads and secondary labels |
| `CARD`       | `#181F2D`   | sentence cards, theme cards |
| `CARD_LIGHT` | `#EEF1F8`   | light half of the theme cards |
| `RED`        | `#FF5C5C`   | spell-check squiggle |

Two soft glows (brand top-left, amber top-right, blur 130) sit on the gradient.
Cards use 26 px radius.

## Type scale

Segoe UI throughout; Korean strings use Malgun Gothic.

| Token        | Size | Use |
|--------------|------|-----|
| `HEAD`       | 70   | shot headlines (default) |
| `HEAD_SMALL` | 64   | expanded-keyboard headline |
| `SUB`        | 40   | subheads |
| `BRAND_TXT`  | 34   | `Type1` wordmark |
| `HERO_CHIP`  | 36   | hero benefit rows, semibold |
| `CHIP`       | 28   | `One-line keyboard` badge |
| `CARD_TXT`   | 42   | sentence cards |
| `LABEL`      | 33   | card labels and language pills |
| `SMALL`      | 28   | DARK/LIGHT legend |
| `KO_CARD`    | 36   | Korean sentence cards |
| `KO_LABEL`   | 33   | Korean labels |

Headlines wrap at 968 px with line height `size + 12`; subheads wrap at 940 px
with `size + 10`. Left margin is 56 px.

## Shared elements

**Brand row.** 56 px icon at `(56, 54)`, `Type1` at `(128, 63)`. The locale
badge is a 44 px pill, right-aligned with a 56 px margin, vertically centred on
the icon (y = 82). Its label is centred on both axes with `textbbox`; the pill
uses a translucent white fill through an alpha-composited layer.

**Keyboard.** Compact captures are cropped from y = 1664 (1080 × 556) and
pasted at the bottom; expanded captures start at y = 1406 (1080 × 814). A
26 px shade fades into the keyboard top. The language cards use the top 281 px
of a compact capture.

**Hero benefits.** Three uniform-width rows under the subhead: 68 px tall,
12 px gap, 18 px radius, 36 px semibold near-white text, a 30 px brand circle
with a drawn white check. Row width is widest label + icon + padding. Fills
are drawn on a transparent layer and composited, so alpha is real.

## Shots

Copy keys refer to the `EN` and `FR` dictionaries in the composer; edit copy
there, not in this table.

| # | Shot | Copy keys | Visual | Raw captures | Layout |
|---|------|-----------|--------|--------------|--------|
| 1 | Hero | `hero_head`, `hero_sub`, `hero_chips` | compact one-line keyboard + three benefit rows | `theme_blue_dark`, `theme_fr_blue_dark` | headline at y 160; benefits start below the subhead + 30 |
| 2 | Expanded | `expanded_head`, `expanded_sub` | three-row keyboard | `expanded_en`, `expanded_fr` | headline at y 140 with `HEAD_SMALL` |
| 3 | Autocorrect | `auto_head`, `auto_sub`, `auto_text` | mistyped token (amber) above the matching suggestion strip | `auto_typo_en`, `auto_typo_fr` | 170 px sentence card 46 px above the compact keyboard |
| 4 | Languages | `lang_head`, `lang_sub` | four cards: FR, EN, ES, KO | `compact_fr`, `auto_en`, `compact_es`, `ko_test` | cards 338 px tall, 14 px gap; keyboard slice scaled to 932 × 242 |
| 5 | Profiles | `profiles_head`, `profiles_sub` | three profiles: Korean, French + English (active), Italian | `profiles3_en`, `profiles3_fr` | page crop `(50, 540)–(1030, 1120)`, scaled to 940 × 557 in a 577 px card |
| 6 | Themes | `themes_head`, `themes_sub` | Ocean, Jade, Amber split dark/light | `theme_{blue,teal,amber}_{dark,light}` and `theme_fr_*` | cards at `(90, 560)`, `(140, 880)`, `(60, 1200)`, 900 × 300; diagonal `x = 250 + (y - 500) × 0.42` |
| 7 | Spell check | `spell_head`, `spell_sub`, `spell_text` | red squiggle under the misspelling, suggestions below | `spell_en`, `spell_fr` | same card/keyboard geometry as shot 3 |

The language-card sentences are hard-coded in the `cards` list inside
`shot_languages`; the spell-check word is `spell_text` in the locale
dictionaries. The raw captures supply only the keyboard and suggestion strip.

## When something changes

| Change | Work |
|--------|------|
| Copy, type scale, colours, card/row layout | Edit the composer; rerun. No device. |
| Keyboard key layout, labels, suggestion strip | Recapture the affected raw files, update crop constants if the band moved, rerun. |
| Profiles page content or theme palettes | Recapture the profiles/theme raw files, rerun. |
| New store locale | Add a copy dictionary and output folder, add it to `main()`, rerun. |
| Different store image size | Change `W`/`H`, the keyboard crops and the card geometry, then rerun. |
| New screenshot | Add a `shot_*` function and `EN`/`FR` keys, insert it into `SHOTS`, rerun. |

After a rebuild, verify that both locales have exactly seven 1080 × 1920 PNGs
and commit the updated images together with the composer or capture changes.
