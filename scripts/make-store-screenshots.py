#!/usr/bin/env python3
"""Compose the Fastlane store screenshots from the raw emulator captures.

The keyboards in the images are real screenshots of the app; the headlines,
sentence cards and the layout around them are drawn here. Run from anywhere:

    python scripts/make-store-screenshots.py

It reads `scripts/store-captures/` (see the README there for how the captures
were taken) and rewrites the seven screenshots in both Fastlane locales.
Requires Pillow and the Segoe UI + Malgun Gothic fonts; on another OS set
TYPE1_STORE_FONTS to a directory containing those files.
"""

import os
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


HEAD = font('segoeuib.ttf', 66)
HEAD_SMALL = font('segoeuib.ttf', 56)
SUB = font('segoeui.ttf', 30)
BRAND_TXT = font('segoeuib.ttf', 33)
CHIP = font('segoeui.ttf', 23)
CARD_TXT = font('segoeui.ttf', 37)
LABEL = font('segoeuib.ttf', 27)
SMALL = font('segoeui.ttf', 23)
KO_CARD = font('malgun.ttf', 33)
KO_LABEL = font('malgun.ttf', 27)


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
    pill_w = draw.textlength(chip, font=CHIP) + 40
    x = W - 56 - pill_w
    draw.rounded_rectangle((x, 62, x + pill_w, 102), radius=20, fill=(255, 255, 255, 14), outline=BORDER)
    draw.text((x + 20, 71), chip, font=CHIP, fill=MUTED)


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
    height = 150
    draw.rounded_rectangle((50, y, 50 + width, y + height), radius=26, fill=CARD, outline=BORDER)
    body = text
    last = ''
    head = body
    if highlight_last or underline_last:
        index = body.rfind(' ')
        head = body[:index + 1]
        last = body[index + 1:]
    x = 88
    ty = y + 47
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
    draw = ImageDraw.Draw(canvas)
    y += 22
    x = 56
    for label in t['hero_chips']:
        w = draw.textlength(label, font=CHIP) + 36
        draw.rounded_rectangle((x, y, x + w, y + 46), radius=16, fill=(255, 255, 255, 12), outline=BORDER)
        draw.text((x + 18, y + 9), label, font=CHIP, fill=MUTED)
        x += w + 14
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
    text_card(canvas, kb_y - 46 - 150, t['auto_text'], highlight_last=True)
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
    top = max(430, y + 18)
    crop = Image.open(RAW / t['profiles_raw']).convert('RGB').crop((50, 690, 1030, 1600))
    crop = crop.resize((940, 855), Image.LANCZOS)
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle((50, top, 1030, top + 875), radius=26, fill=CARD, outline=BORDER)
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
    text_card(canvas, kb_y - 46 - 150, t['spell_text'], underline_last=True)
    paste_keyboard(canvas, t['spell_kb'])
    return canvas


EN = {
    'hero_head': 'A full keyboard on one line.',
    'hero_sub': 'Every letter on a single row: about 154 dp of screen instead of 250.',
    'hero_chips': ['154 dp tall', 'AZERTY · QWERTY · Sebeolsik', 'on-device'],
    'hero_kb': 'theme_blue_dark.png',
    'theme_prefix': 'theme',
    'expanded_head': 'Drag for three rows.',
    'expanded_sub': 'More room when you need it. The suggestion strip and the utility row stay put.',
    'expanded_kb': 'expanded_en.png',
    'auto_head': 'Typos fixed before you notice.',
    'auto_sub': 'A layout-aware model that knows the keys under your fingers.',
    'auto_text': 'The view is breathtakng',
    'auto_kb': 'auto_en.png',
    'lang_head': 'Four languages, one line.',
    'lang_sub': 'AZERTY, QWERTY and Sebeolsik, each with its own dictionary and correction rules.',
    'profiles_head': 'One profile per language pair.',
    'profiles_sub': 'Pick a layout, add dictionaries, switch from the comma bubble.',
    'profiles_raw': 'profiles_en_fren.png',
    'themes_head': 'Dark, light, or your app\u2019s colours.',
    'themes_sub': 'Material You, a custom pair, or the palette of the app you are typing in.',
    'spell_head': 'Spell checking everywhere.',
    'spell_sub': 'Typos are underlined in any app, with Type1\u2019s corrections one tap away.',
    'spell_text': 'This is definately',
    'spell_kb': 'spell_en.png',
}

FR = {
    'hero_head': 'Un clavier complet sur une ligne.',
    'hero_sub': 'Chaque lettre sur une seule rang\u00e9e : environ 154 dp d\u2019\u00e9cran au lieu de 250.',
    'hero_chips': ['154 dp', 'AZERTY · QWERTY · Sebeolsik', 'hors ligne'],
    'hero_kb': 'theme_fr_blue_dark.png',
    'theme_prefix': 'theme_fr',
    'expanded_head': 'Tirez pour trois rang\u00e9es.',
    'expanded_sub': 'Plus de place au besoin. La bande de suggestions et la rang\u00e9e utilitaire restent en place.',
    'expanded_kb': 'expanded_fr.png',
    'auto_head': 'Les fautes corrig\u00e9es sans y penser.',
    'auto_sub': 'Un mod\u00e8le qui conna\u00eet les touches sous vos doigts.',
    'auto_text': 'Le ciel sera magnifiqe',
    'auto_kb': 'compact_fr.png',
    'lang_head': 'Quatre langues, une ligne.',
    'lang_sub': 'AZERTY, QWERTY et Sebeolsik, chacun avec son dictionnaire et ses r\u00e8gles.',
    'profiles_head': 'Un profil par paire de langues.',
    'profiles_sub': 'Choisissez une disposition, ajoutez des dictionnaires, changez depuis la bulle de la virgule.',
    'profiles_raw': 'profiles_fr_fren.png',
    'themes_head': 'Sombre, clair, ou les couleurs de l\u2019app.',
    'themes_sub': 'Material You, une paire personnalis\u00e9e, ou la palette de l\u2019app dans laquelle vous tapez.',
    'spell_head': 'La correction partout.',
    'spell_sub': 'Les fautes sont soulign\u00e9es dans toutes les apps, avec les corrections Type1 \u00e0 port\u00e9e.',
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


def main():
    for out in (OUT_EN, OUT_FR):
        out.mkdir(parents=True, exist_ok=True)
    for locale, texts in (('en', EN), ('fr', FR)):
        out = OUT_EN if locale == 'en' else OUT_FR
        for index, shot in enumerate(SHOTS, start=1):
            image = shot(locale, texts)
            image.convert('RGB').save(out / f'{index}.png', optimize=True)
        print('wrote', out)


if __name__ == '__main__':
    main()
