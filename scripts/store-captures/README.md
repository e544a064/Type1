# Store screenshot captures

The PNGs here are the raw device captures the composer
(`scripts/make-store-screenshots.py`) turns into the Fastlane screenshots.
They are kept so the marketing images can be rebuilt without a device.

## Device

- AVD `Pixel_3a_API_36_x86_64`: 1080 × 2220, density 2.75, gesture navigation.
- System dark mode on (`adb shell cmd uimode night yes`).
- Debug APK installed, Type1 enabled and selected, and the soft keyboard
  forced on for hardware keyboards:
  `adb shell settings put secure show_ime_with_hard_keyboard 1`.

## Profiles

The app's preferences were injected before each run so the profile list and
theme are deterministic: write the XML below, then

```
adb push type1.xml /data/local/tmp/type1_prefs.xml
adb shell am force-stop fr.type1.keyboard
adb shell run-as fr.type1.keyboard cp /data/local/tmp/type1_prefs.xml shared_prefs/type1.xml
adb shell ime set fr.type1.keyboard/.Type1Ime
```

```xml
<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="profiles">[{"id":"fr","layout":"azerty","languages":["fr"]},{"id":"en","layout":"qwerty","languages":["en"]},{"id":"es","layout":"qwerty","languages":["es"]},{"id":"it","layout":"qwerty","languages":["it"]},{"id":"ko","layout":"sebeolsik","languages":["ko"]},{"id":"fren","layout":"azerty","languages":["fr","en"]}]</string>
    <string name="active_profile">en</string>
    <string name="appearance_mode">DARK</string>
    <string name="theme_mode">STATIC</string>
    <int name="theme_primary" value="5009407" />
    <int name="theme_accent" value="16762967" />
    <boolean name="follow_host_app" value="false" />
</map>
```

The colour ints are decimal: Android's preference parser rejects `0x…`
literals and then drops the whole file.

The profile screenshot uses a shorter list (Korean alone, French + English
active, Italian) so the page shows exactly the three examples:

```xml
<string name="profiles">[{"id":"ko","layout":"sebeolsik","languages":["ko"]},{"id":"fren","layout":"azerty","languages":["fr","en"]},{"id":"it","layout":"qwerty","languages":["it"]}]</string>
<string name="active_profile">fren</string>
```

The app parses the same profiles from its Keyboard profiles page; switching
there also works and applies live.

## Typing

A prefix is typed through the focused text field (the Contacts search field
was used), then the garbled last token is typed by tapping the letter line so
the suggestion strip sees it:

```
adb shell input text "The%sview%sis%s"   # %s is a space
```

Letter keys are evenly spaced across the screen width (1080 / 26), at
`x = 41.5 * (index + 0.5)`, `y = 1862` for the compact band on this device.

- QWERTY order: `q a z w s x e d c r f v t g b y h n u j m i k o l p`
- AZERTY order: `a q w z s x e d c r f v t g b y h n u j i k o l p m`
- Sebeolsik order: `ㅂ ㅁ ㅋ ㅈ ㄴ ㅌ ㄷ ㅇ ㅊ ㄱ ㄹ ㅍ ㅅ ㅎ ㅠ ㅛ ㅗ ㅜ ㅕ ㅓ ㅡ ㅑ ㅏ ㅐ ㅣ ㅔ`

The Korean shot types `저는 한굴` entirely with taps: indices 3 19 4 20 4,
space (x 540, y 2012), then 13 22 4 9 17 10.

The autocorrect shots type a garbled word whose letters are each one key off
in the single-line order, so the model has to forgive every letter:

- English: prefix `I just wanted to say ` (spaces as `%s`), then indices
  17 7 25 25 24 (`n d p p l` for `hello`).
- French: prefix `Je voulais juste dire `, then indices
  15 23 18 20 23 19 10 (`y l u i l j f` for `bonjour`).

To expand, drag the grip next to shift:
`adb shell input swipe 137 1725 137 1370 600`.

## Theme cards

The three tints are static palettes (primary / accent):

| Name  | Primary   | Accent    |
|-------|-----------|-----------|
| Ocean | `#4C6FFF` | `#FFC857` |
| Jade  | `#0E9F8A` | `#FFCE5C` |
| Amber | `#E0912F` | `#FFE08A` |

Each was captured once with `appearance_mode=DARK` and once with `LIGHT`,
for the English profile and for the French profile.

## Captures

```
adb shell screencap -p /sdcard/shot.png
adb pull /sdcard/shot.png
```

The composer crops the keyboard from the bottom of the screenshot: the top is
1664 for the compact band (1080 × 556) and 1406 for the expanded band
(1080 × 814). The language cards use the top 281 px of a compact capture.
The profiles page is cropped at x 50–1030, y 540–1120 and scaled to 940 px
wide; that window holds the intro line and all three rows.

The profiles pages were captured from Settings → Keyboard profiles, with the
app locale set per set:

```
adb shell cmd locale set-app-locales fr.type1.keyboard --user 0 --locales fr
```

The sentence cards and the spell-check underline in the composed images are
drawn by the composer; every keyboard and suggestion strip is the real app.

## Rebuild

```
python scripts/make-store-screenshots.py
```

This rewrites `fastlane/metadata/android/{en-US,fr-FR}/images/phoneScreenshots/`.
The composed layout, palette, type scale and shot map are specified in
[`docs/STORE_SCREENSHOTS.md`](../../docs/STORE_SCREENSHOTS.md).
