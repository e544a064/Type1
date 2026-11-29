# Korean daily-life sentence fixture

`korean_daily_sentences.txt` contains dialogue turns extracted from the
National Institute of Korean Language's **한국어기초사전** (Basic Korean
Dictionary) example dialogues.

- Dictionary: National Institute of Korean Language,
  <https://krdict.korean.go.kr>
- Extraction: `songys/single_turn_dialogue`,
  <https://github.com/songys/single_turn_dialogue>
- Licence: Creative Commons Attribution-ShareAlike 2.0 Korea
  (CC BY-SA 2.0 KR),
  <https://creativecommons.org/licenses/by-sa/2.0/kr/>

Modifications: the `가:` / `나:` speaker prefixes were removed, whitespace was
normalised, and duplicate turns were dropped. The fixture remains under
CC BY-SA 2.0 KR; it is not relicensed as GPL-3.0.

Regenerate it with:

```bash
python scripts/build-korean-dialogue-corpus.py
```
