# Daily-life sentence fixtures

The `*_daily_sentences.tsv` files contain one sentence per line with four
tab-separated columns:

```
source	id	author	text
```

`source` names the corpus, `id` is the source-local sentence identifier and
`author` is the Tatoeba username or the corpus speaker code. The text is the
last column, so it may contain spaces but never tabs or newlines. The files are
test fixtures only; they are not compiled into the application.

Regenerate them with:

```bash
python scripts/build-daily-corpora.py
```

The generated fixtures remain under the licences of their sources and are not
relicensed as GPL-3.0.

## Korean: `korean_daily_sentences.txt`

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
normalised, and duplicate turns were dropped.

Regenerate it with:

```bash
python scripts/build-korean-dialogue-corpus.py
```

## Tatoeba: `en`, `es`, `fr`, `it`

The four non-Korean fixtures include a 30,000-sentence sample of the Tatoeba
per-language detailed exports:

- <https://tatoeba.org/en/downloads>
- <https://downloads.tatoeba.org/exports/per_language/>
- English `eng_sentences_detailed.tsv.bz2`
- Spanish `spa_sentences_detailed.tsv.bz2`
- French `fra_sentences_detailed.tsv.bz2`
- Italian `ita_sentences_detailed.tsv.bz2`
- Licence: Creative Commons Attribution 2.0 France (CC BY 2.0 FR),
  <https://creativecommons.org/licenses/by/2.0/fr/>

Each Tatoeba line keeps its sentence ID and username. The corresponding
sentence page is <https://tatoeba.org/en/sentences/show/ID>.

Modifications: lines containing URLs were removed; the remaining sentences were
whitespace-normalised, exact duplicate texts were dropped, and a deterministic
uniform sample of 30,000 lines per language was taken. No other content
filtering (quotes, proverbs, register, length, etc.) was applied.

## Multilingual AAC: English

- Dataset: Vertanen, Keith (2025), *Multilingual Datasets for Augmentative and
  Alternative Communication (AAC)*,
  <https://zenodo.org/records/23565608>
- Files used: `comm2.zip`, `turk.zip`, `imagine.zip`
- Licence: Creative Commons Attribution 4.0 International (CC BY 4.0),
  <https://creativecommons.org/licenses/by/4.0/>
- Only the English data is used. The non-English machine translations and the
  NC-licensed DailyDialog subset are not used.

Modifications: JSON records were flattened to one utterance per line; dialogue
turns were given source-local IDs; whitespace was normalised; exact duplicate
texts were dropped.

## PersonaChat: English

- Dataset: `bavard/personachat_truecased`, validation split,
  <https://huggingface.co/datasets/bavard/personachat_truecased>
- Original data: Zhang et al., *Personalizing Dialogue Agents: I have a dog, do
  you have pets too?* (2018), <https://arxiv.org/abs/1801.07243>
- Licence: Creative Commons Attribution 4.0 International (CC BY 4.0),
  <https://creativecommons.org/licenses/by/4.0/>

Modifications: conversation history and the true final candidate of each
utterance were extracted; IDs were assigned from the validation split,
conversation index and turn index; exact duplicate texts were dropped.

## CORMA: Spanish

- Dataset: Enghels, De Latte, Roels and Van Den Driessche (2025),
  *Transcriptions of CORMA: Corpus Oral de Madrid*,
  <https://zenodo.org/records/17455998>
- Licence: Creative Commons Attribution 4.0 International (CC BY 4.0),
  <https://creativecommons.org/licenses/by/4.0/>

Modifications: transcript headers, speaker metadata, background-noise turns and
unintelligible/paralinguistic parenthetical annotations were removed;
anonymisation markers were stripped; whitespace was normalised; IDs are
`file:line`; exact duplicate texts were dropped. The transcription style and
spoken-language forms are otherwise preserved.

## Claire French dialogue subset: French

- Dataset: `OpenLLM-France/Claire-Dialogue-French-CC-BY-SA`,
  <https://huggingface.co/datasets/OpenLLM-France/Claire-Dialogue-French-CC-BY-SA>
- Subsets used: `FR/ParisStories`, `FR/LINAGORA_free`, `FR/ACSYNT`
- Licences: the CC-BY-SA subset is released under CC BY-SA 4.0; the individual
  sources keep their listed terms. `OTG` and `SUMM-RE` were not used.
- Paris Stories: <https://universaldependencies.org/treebanks/fr_parisstories/>
- LinTO and ACSYNT are distributed in the Claire CC-BY-SA subset linked above.

Modifications: speaker labels and bracketed annotation tags were removed;
whitespace was normalised; IDs are `file:line`; exact duplicate texts were
dropped.

## gest-IT and TWITTIRÒ: Italian

- gest-IT: <https://github.com/LaboratorioSperimentale/gest-IT>
- gest-IT licence: Creative Commons Zero 1.0 Universal (CC0 1.0),
  <https://creativecommons.org/publicdomain/zero/1.0/>
- TWITTIRÒ-UD: <https://github.com/UniversalDependencies/UD_Italian-TWITTIRO>
- TWITTIRÒ-UD licence: Creative Commons Attribution-ShareAlike 4.0
  International (CC BY-SA 4.0),
  <https://creativecommons.org/licenses/by-sa/4.0/>

Modifications: CoNLL-U `# text` lines were extracted; `EMPTY` units and bracketed
annotations were removed; URLs were removed; whitespace was normalised; IDs are
the CoNLL-U sentence IDs; exact duplicate texts were dropped.
