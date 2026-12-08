#!/usr/bin/env python3
"""Compose the Fastlane store screenshots from the raw emulator captures.

The keyboards in the images are real screenshots of the app; the headlines,
sentence cards and the layout around them are drawn here. Run from anywhere:

    python scripts/make-store-screenshots.py

It reads `scripts/store-captures/` (see the README there for how the captures
were taken) and rewrites the seven screenshots in both Fastlane locales.
The layout rules and design tokens are documented in
`docs/STORE_SCREENSHOTS.md`. Requires Pillow and the Segoe UI + Malgun Gothic
fonts; on another OS set TYPE1_STORE_FONTS to a directory containing those
files.
"""

import os
import time
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
RAW = Path(__file__).resolve().parent / 'store-captures'
OUT_EN = ROOT / 'fastlane/metadata/android/en-US/images/phoneScreenshots'
OUT_FR = ROOT / 'fastlane/metadata/android/fr-FR/images/phoneScreenshots'
ICON = ROOT / 'fastlane/metadata/android/en-US/images/icon.png'
FONTS = Path(os.environ.get('TYPE1_STORE_FONTS', r'C:\Windows\Fonts'))

W, H = 1080, 1920
BRAND = (76, 111, 255)
AMBER = (255, 200, 87)
TEXT = (240, 244, 252)
MUTED = (156, 168, 188)
CARD = (24, 31, 45)
CARD_LIGHT = (238, 241, 248)
BORDER = (255, 255, 255, 26)
RED = (255, 92, 92)


def font(name, size):
    return ImageFont.truetype(str(FONTS / name), size)


HEAD = font('segoeuib.ttf', 70)
HEAD_SMALL = font('segoeuib.ttf', 64)
SUB = font('segoeui.ttf', 40)
BRAND_TXT = font('segoeuib.ttf', 34)
CHIP = font('segoeui.ttf', 28)
HERO_CHIP = font('segoeuib.ttf', 36)
CARD_TXT = font('segoeui.ttf', 42)
LABEL = font('segoeuib.ttf', 33)
SMALL = font('segoeui.ttf', 28)
KO_CARD = font('malgun.ttf', 36)
KO_LABEL = font('malgun.ttf', 33)


def background():
    img = Image.new('RGB', (W, H))
    draw = ImageDraw.Draw(img)
    top = (9, 12, 18)
    bottom = (17, 23, 35)
    for y in range(H):
        t = y / (H - 1)
        draw.line(
            [(0, y), (W, y)],
            fill=(
                int(top[0] + (bottom[0] - top[0]) * t),
                int(top[1] + (bottom[1] - top[1]) * t),
                int(top[2] + (bottom[2] - top[2]) * t),
            ),
        )
    glow = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    g = ImageDraw.Draw(glow)
    g.ellipse((-260, -420, 760, 560), fill=(76, 111, 255, 34))
    g.ellipse((620, -520, 1380, 220), fill=(255, 200, 87, 16))
    glow = glow.filter(ImageFilter.GaussianBlur(130))
    return Image.alpha_composite(img.convert('RGBA'), glow)


def wrap(draw, text, face, max_width):
    words = text.split(' ')
    lines = []
    line = ''
    for word in words:
        attempt = word if not line else f'{line} {word}'
        if draw.textlength(attempt, font=face) <= max_width or not line:
            line = attempt
        else:
            lines.append(line)
            line = word
    if line:
        lines.append(line)
    return lines


def draw_lines(draw, lines, face, x, y, width, fill, line_height):
    for line in lines:
        draw.text((x, y), line, font=face, fill=fill)
        y += line_height
    return y


def brand_row(img, locale):
    draw = ImageDraw.Draw(img)
    icon = Image.open(ICON).convert('RGBA').resize((56, 56), Image.LANCZOS)
    mask = Image.new('L', (56, 56), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, 55, 55), radius=14, fill=255)
    img.paste(icon, (56, 54), mask)
    draw.text((128, 63), 'Type1', font=BRAND_TXT, fill=TEXT)
    chip = 'One-line keyboard' if locale == 'en' else 'Clavier une ligne'
    bounds = draw.textbbox((0, 0), chip, font=CHIP)
    text_w = bounds[2] - bounds[0]
    text_h = bounds[3] - bounds[1]
    pill_h = 44
    pill_w = text_w + 44
    x = W - 56 - pill_w
    top = 82 - pill_h // 2
    layer = Image.new('RGBA', img.size, (0, 0, 0, 0))
    chip_draw = ImageDraw.Draw(layer)
    chip_draw.rounded_rectangle(
        (x, top, x + pill_w, top + pill_h),
        radius=18,
        fill=(255, 255, 255, 30),
        outline=(255, 255, 255, 80),
    )
    chip_draw.text(
        (x + (pill_w - text_w) / 2 - bounds[0], top + (pill_h - text_h) / 2 - bounds[1]),
        chip,
        font=CHIP,
        fill=(214, 223, 238),
    )
    img.alpha_composite(layer)


def headline(img, text, y=160, face=HEAD):
    draw = ImageDraw.Draw(img)
    lines = wrap(draw, text, face, 968)
    return draw_lines(draw, lines, face, 56, y, 968, TEXT, face.size + 12)


def subhead(img, text, y):
    draw = ImageDraw.Draw(img)
    lines = wrap(draw, text, SUB, 940)
    return draw_lines(draw, lines, SUB, 56, y, 940, MUTED, SUB.size + 10)


def keyboard(raw_name, expanded=False):
    img = Image.open(RAW / raw_name).convert('RGB')
    top = 1406 if expanded else 1664
    return img.crop((0, top, W, 2220))


def slice_of(compact):
    return compact.crop((0, 0, W, 281))


def paste_keyboard(canvas, raw_name, expanded=False):
    kb = keyboard(raw_name, expanded)
    y = H - kb.height
    shade = Image.new('RGBA', (W, 26), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shade)
    for i in range(26):
        sd.line([(0, i), (W, i)], fill=(0, 0, 0, 60 - i * 2))
    canvas.alpha_composite(shade, (0, y - 26))
    canvas.paste(kb, (0, y))
    return y


def text_card(canvas, y, text, highlight_last=False, underline_last=False, width=980):
    draw = ImageDraw.Draw(canvas)
    height = 170
    draw.rounded_rectangle((50, y, 50 + width, y + height), radius=26, fill=CARD, outline=BORDER)
    body = text
    last = ''
    head = body
    if highlight_last or underline_last:
        index = body.rfind(' ')
        head = body[:index + 1]
        last = body[index + 1:]
    x = 88
    ty = y + 54
    draw.text((x, ty), head, font=CARD_TXT, fill=TEXT)
    x += draw.textlength(head, font=CARD_TXT)
    if last:
        if underline_last:
            draw.text((x, ty), last, font=CARD_TXT, fill=TEXT)
            w = draw.textlength(last, font=CARD_TXT)
            baseline = ty + CARD_TXT.size + 6
            step = 7
            for i in range(int(w) // step):
                sx = x + i * step
                draw.line(
                    [(sx, baseline + (2 if i % 2 else -2)), (sx + step, baseline + (-2 if i % 2 else 2))],
                    fill=RED,
                    width=3,
                )
        else:
            draw.text(((x, ty)), last, font=CARD_TXT, fill=AMBER)
    return y + height


def shot_hero(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['hero_head'])
    y = subhead(canvas, t['hero_sub'], y + 24)
    layer = Image.new('RGBA', canvas.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    y += 30
    rows = t['hero_chips']
    bounds = [draw.textbbox((0, 0), label, font=HERO_CHIP) for label in rows]
    text_w = max(b[2] - b[0] for b in bounds)
    row_h = 68
    gap = 12
    pad = 26
    icon_r = 15
    icon_gap = 18
    row_w = pad + icon_r * 2 + icon_gap + text_w + pad
    for label, b in zip(rows, bounds):
        draw.rounded_rectangle(
            (56, y, 56 + row_w, y + row_h),
            radius=18,
            fill=(255, 255, 255, 28),
            outline=(255, 255, 255, 80),
        )
        cx = 56 + pad + icon_r
        cy = y + row_h // 2
        draw.ellipse((cx - icon_r, cy - icon_r, cx + icon_r, cy + icon_r), fill=BRAND)
        draw.line(
            [(cx - 7, cy), (cx - 2, cy + 6), (cx + 8, cy - 7)],
            fill=(255, 255, 255, 255),
            width=4,
            joint='curve',
        )
        text_x = 56 + pad + icon_r * 2 + icon_gap - b[0]
        text_y = y + (row_h - (b[3] - b[1])) / 2 - b[1]
        draw.text((text_x, text_y), label, font=HERO_CHIP, fill=TEXT)
        y += row_h + gap
    canvas = Image.alpha_composite(canvas, layer)
    paste_keyboard(canvas, t['hero_kb'])
    return canvas


def shot_expanded(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['expanded_head'], y=140, face=HEAD_SMALL)
    subhead(canvas, t['expanded_sub'], y + 24)
    paste_keyboard(canvas, t['expanded_kb'], expanded=True)
    return canvas


def shot_autocorrect(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['auto_head'])
    subhead(canvas, t['auto_sub'], y + 24)
    kb_y = H - 556
    text_card(canvas, kb_y - 46 - 170, t['auto_text'], highlight_last=True)
    paste_keyboard(canvas, t['auto_kb'])
    return canvas


def shot_languages(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['lang_head'], y=150)
    y = subhead(canvas, t['lang_sub'], y + 20)
    draw = ImageDraw.Draw(canvas)
    cards = [
        ('FR', 'fr', 'compact_fr.png', 'Le ciel sera magnifiqe'),
        ('EN', 'en', 'auto_en.png', 'The view is breathtakng'),
        ('ES', 'es', 'compact_es.png', 'El cielo era increible'),
        ('KO', 'ko', 'ko_test.png', '저는 한굴'),
    ]
    y = max(428, y + 16)
    for code, lang, raw, sentence in cards:
        h = 338
        draw.rounded_rectangle((50, y, 1030, y + h), radius=26, fill=CARD, outline=BORDER)
        pill_w = 78
        draw.rounded_rectangle((74, y + 22, 74 + pill_w, y + 58), radius=12, fill=(76, 111, 255, 90))
        draw.text((86, y + 28), code, font=LABEL, fill=TEXT)
        face = KO_LABEL if lang == 'ko' else LABEL
        draw.text((74 + pill_w + 20, y + 26), sentence, font=face, fill=TEXT)
        kb = keyboard(raw)
        piece = slice_of(kb).resize((932, 242), Image.LANCZOS)
        canvas.paste(piece, (74, y + 72))
        y += h + 14
    return canvas


def shot_profiles(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['profiles_head'], y=150)
    y = subhead(canvas, t['profiles_sub'], y + 20)
    crop = Image.open(RAW / t['profiles_raw']).convert('RGB').crop((50, 540, 1030, 1120))
    crop = crop.resize((940, 557), Image.LANCZOS)
    card_h = 577
    kb_top = H - 556
    top = max(y + 40, (y + 20 + kb_top) // 2 - card_h // 2)
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle((50, top, 1030, top + card_h), radius=26, fill=CARD, outline=BORDER)
    canvas.paste(crop, (70, top + 10))
    paste_keyboard(canvas, 'compact_fren.png')
    return canvas


def draw_cards(layer, mode, tints, prefix):
    draw = ImageDraw.Draw(layer)
    positions = [(90, 560), (140, 880), (60, 1200)]
    names = ['Ocean', 'Jade', 'Amber']
    for (x, y), tint, name in zip(positions, tints, names):
        fill = CARD if mode == 'dark' else CARD_LIGHT
        fg = TEXT if mode == 'dark' else (22, 28, 40)
        draw.rounded_rectangle((x, y, x + 900, y + 300), radius=26, fill=fill, outline=BORDER)
        kb = keyboard(f'{prefix}_{tint}_{mode}.png')
        piece = slice_of(kb).resize((868, 226), Image.LANCZOS)
        layer.paste(piece, (x + 16, y + 58))
        draw.text((x + 18, y + 18), name, font=LABEL, fill=fg)
    return layer


def shot_themes(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['themes_head'], y=150)
    subhead(canvas, t['themes_sub'], y + 20)
    dark = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    light = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    tints = ['blue', 'teal', 'amber']
    draw_cards(dark, 'dark', tints, t['theme_prefix'])
    draw_cards(light, 'light', tints, t['theme_prefix'])
    mask = Image.new('L', (W, H), 0)
    md = ImageDraw.Draw(mask)

    def line_x(y):
        return 250 + (y - 500) * 0.42

    md.polygon(
        [(line_x(500), 500), (W, 500), (W, H), (line_x(H), H)],
        fill=255,
    )
    region = Image.composite(light, dark, mask)
    canvas = Image.alpha_composite(canvas, region)

    draw = ImageDraw.Draw(canvas)
    draw.text((56, H - 52), 'DARK', font=SMALL, fill=MUTED)
    right = draw.textlength('LIGHT', font=SMALL)
    draw.text((W - 56 - right, H - 52), 'LIGHT', font=SMALL, fill=MUTED)
    return canvas


def shot_spell(locale, t):
    canvas = background()
    brand_row(canvas, locale)
    y = headline(canvas, t['spell_head'])
    subhead(canvas, t['spell_sub'], y + 24)
    kb_y = H - 556
    text_card(canvas, kb_y - 46 - 170, t['spell_text'], underline_last=True)
    paste_keyboard(canvas, t['spell_kb'])
    return canvas


EN = {
    'hero_head': 'A full keyboard on one line.',
    'hero_sub': 'The layout you already know, in a row that leaves more room for your apps.',
    'hero_chips': ['Nothing to relearn', 'More screen for your apps', 'On-device'],
    'hero_kb': 'theme_blue_dark.png',
    'theme_prefix': 'theme',
    'expanded_head': 'Drag for three rows.',
    'expanded_sub': 'More room when you need it — the suggestions and the bottom row stay put.',
    'expanded_kb': 'expanded_en.png',
    'auto_head': 'Even when every key is off.',
    'auto_sub': 'One key away on every letter, and the right word still comes first.',
    'auto_text': 'I just wanted to say ndppl',
    'auto_kb': 'auto_typo_en.png',
    'lang_head': 'Every language, one line.',
    'lang_sub': 'AZERTY, QWERTY and Sebeolsik — each with its own dictionary and correction rules.',
    'profiles_head': 'A profile for every language.',
    'profiles_sub': 'Pick a layout, add the languages you need, and switch from the comma bubble.',
    'profiles_raw': 'profiles3_en.png',
    'themes_head': 'Dark, light, or your app’s colours.',
    'themes_sub': 'Material You, your own colours, or the palette of the app you are typing in.',
    'spell_head': 'Spell checking everywhere.',
    'spell_sub': 'Typos are underlined in any app, with Type1’s corrections one tap away.',
    'spell_text': 'This is definately',
    'spell_kb': 'spell_en.png',
}

FR = {
    'hero_head': 'Un clavier complet sur une ligne.',
    'hero_sub': 'La disposition que vous connaissez déjà, sur une rangée qui laisse plus de place à vos apps.',
    'hero_chips': ['Rien à réapprendre', 'Plus de place pour vos apps', 'Sur l’appareil'],
    'hero_kb': 'theme_fr_blue_dark.png',
    'theme_prefix': 'theme_fr',
    'expanded_head': 'Tirez pour trois rangées.',
    'expanded_sub': 'Plus de place au besoin — les suggestions et la rangée du bas restent en place.',
    'expanded_kb': 'expanded_fr.png',
    'auto_head': 'Même quand toutes les touches sont à côté.',
    'auto_sub': 'Une touche d’écart sur chaque lettre, et le bon mot arrive quand même en premier.',
    'auto_text': 'Je voulais juste dire yluiljf',
    'auto_kb': 'auto_typo_fr.png',
    'lang_head': 'Chaque langue, une ligne.',
    'lang_sub': 'AZERTY, QWERTY et Sebeolsik — chacun avec son dictionnaire et ses règles.',
    'profiles_head': 'Un profil pour chaque langue.',
    'profiles_sub': 'Choisissez une disposition, ajoutez les langues voulues, et changez depuis la bulle de la virgule.',
    'profiles_raw': 'profiles3_fr.png',
    'themes_head': 'Sombre, clair, ou les couleurs de l’app.',
    'themes_sub': 'Material You, vos propres couleurs, ou la palette de l’app dans laquelle vous tapez.',
    'spell_head': 'La correction partout.',
    'spell_sub': 'Les fautes sont soulignées dans toutes les apps, avec les corrections Type1 à portée.',
    'spell_text': 'La porte est fermee',
    'spell_kb': 'spell_fr.png',
}

SHOTS = [
    shot_hero,
    shot_expanded,
    shot_autocorrect,
    shot_languages,
    shot_profiles,
    shot_themes,
    shot_spell,
]


def save_png(image, path):
    # Windows can briefly lock a freshly written image while it is scanned.
    for attempt in range(5):
        try:
            image.save(path, optimize=True)
            return
        except OSError:
            if attempt == 4:
                raise
            time.sleep(0.25)


def main():
    for out in (OUT_EN, OUT_FR):
        out.mkdir(parents=True, exist_ok=True)
    for locale, texts in (('en', EN), ('fr', FR)):
        out = OUT_EN if locale == 'en' else OUT_FR
        for index, shot in enumerate(SHOTS, start=1):
            image = shot(locale, texts)
            save_png(image.convert('RGB'), out / f'{index}.png')
        print('wrote', out)


if __name__ == '__main__':
    main()
