# Type1 — a one-line Android keyboard

Every letter sits on **one horizontal line**, between a suggestion strip and a
row of utility keys: ~154 dp of screen instead of the usual ~250 dp. The typing
logic is written in **Rust** and shared through a tiny JNI bridge; Android draws
the three bands, applies editor actions, and supplies editor metadata plus the
system personal dictionary. That split is deliberate: an iOS port later only
needs a new UI + FFI shim.

<p align="center">
  <img src="docs/type1-keyboard.png" alt="Type1 keyboard" width="540">
</p>

The middle band has **no key boxes and no groups**: 26 evenly spaced letters in
physical column order (AZERTY `A Q W`, `Z S X`, ...; QWERTY `Q A Z`, `W S X`,
...). All glyphs share one size and one case. Each letter is shifted vertically
according to its physical row — top-row letters higher, bottom-row letters
lower — so the original layout stays legible.
The row is lowercase normally and uppercase while shift (or auto-capitalisation)
is active. Hangul jamo have no case, so shift selects the tense consonant or
`ㅒ`/`ㅖ` instead. Taps resolve by horizontal position; you can drag along the
strip and release on the letter you want.

## Status: MVP

- AZERTY and QWERTY layouts, all 26 letters on one line in physical column
  order with row-based vertical offsets, uniform size and case (uppercase while
  shift/auto-caps is active). AZERTY is the default. A Sebeolsik Final layout
  puts the Korean jamo on the same line; shift types the tense consonants and
  `ㅒ`/`ㅖ`, which are also available from the base key's long-press popup.
  Drag up on the grip next to shift (or on shift itself) to expand the letter
  band into the standard three rows; drag down to return to the one-line band.
  This applies to Sebeolsik as well.
- Profiles pair a layout with one or more languages. They are created in
  **Keyboard profiles** (main settings → Keyboard profiles; *Profils de clavier*
  in French): the layout comes from a dropdown and the languages are toggles
  (Français, English (UK), English (US), Español, Italiano, 한국어). The list
  starts empty, and until a profile exists the keyboard follows the device
  language (`QWERTY · English (US)` on an `en-US` device, `AZERTY · Français`
  on a French or unknown one). The new-profile dialog preselects the same
  locale. The spacebar shows `EN` for British English and `US` for American;
  a profile with both shows `EN-US`.
- Settings are split into a main page and five sub-pages, each with a sticky
  title and a test field:
  - **Setup** — enable Type1 and choose it as the current keyboard.
  - **Keyboard profiles** — create, edit, select and delete profiles.
  - **Behaviour** — spacebar drag, long-press backspace and swipe sensitivity.
  - **Appearance** — suggestion, compact/expanded letter and space row heights.
  - **About** — dictionary credits and clickable GPL/CC BY-SA notices.

  A final **Personal dictionary** row opens Android’s system user-dictionary
  settings.
- The settings screens have English, French and Spanish resources, with English
  as the default and French/Spanish in `values-fr` and `values-es`. Android 13+
  lists all three in the system's per-app language setting.
- The settings activities are resizeable for split-screen, freeform/desktop
  windows and keyboard-driven resizing.
- Long-press `,` to open a small shortcut bubble. It offers the emoji panel,
  the settings gear, and—when at least two profiles exist—a globe that cycles
  to the next profile. The emoji panel itself has a scrollable grid with a
  category strip (recent emoji first, then smileys, people, activities, objects,
  travel, sports, symbols, signs, flags and text emoticons).
- The spacebar shows the active profile's language codes (`FR`, `FR-EN`, ...)
  instead of the word “espace”. The layout itself is visible on the keys.
- Predictive back gestures are enabled for the settings pages (Android 13+),
  including the system cross-activity animation.
- The symbols page replaces the letter line with currency, brackets and extra
  symbols; its suggestion strip holds `0`–`9` and hides the unused shift key.
- Dictionaries are indexed lazily. The keyboard starts loading the active
  profile's dictionaries in the background when it appears and when the profile
  changes; until they are ready the strip shows an animated loading indicator,
  then refreshes automatically. A French-only profile never builds the English,
  Spanish, Italian or Korean indexes. Once built, an index stays loaded for the process
  lifetime.
- Autocorrection at word boundaries from frequency-ranked dictionaries (all
  typable Lexique 3.83 French forms, full wordfreq British and American English,
  Spanish, Italian and Korean lists), with a layout-aware touch model:
  neighbouring-key slips, transpositions, missing accents (`ecole` → `école`,
  `manana` → `mañana`) and French elision
  (`jai` → `j'ai`, `dy` → `d'y`, `uy` → `n'y`, `nh` → `n'y`,
  `hh` → `n'y`, `aujourdhui` → `aujourd'hui`, `taimx` → `t'aime`,
  `taipe` → `t'aime`).
- English autocorrection is locale-specific: the British profile prefers
  `colour`, `centre`, `organise`, `favourite`, `behaviour`, while the American
  profile prefers `color`, `center`, `organize`, `favorite`, `behavior`
  (`langauge` → `language` and `recieve` → `receive` are common to both).
- Spanish autocorrection from the full wordfreq Spanish list, including accents
  and ñ (`manana` → `mañana`, `nino` → `niño`, `espanol` → `español`).
- Italian autocorrection from the full wordfreq Italian list, including accents
  (`perche` → `perché`, `citta` → `città`, `piu` → `più`, `cosi` → `così`,
  `pero` → `però`) and missing apostrophes (`lamore` → `l'amore`,
  `unidea` → `un'idea`, `daccordo` → `d'accordo`, `dellacqua` → `dell'acqua`,
  `alluniversita` → `all'università`).
- Korean typing with Sebeolsik Final: jamo compose into syllables as you type
  (`ㄱ` then `ㅏ` → `가`), a trailing consonant moves to the next syllable
  (`가나`), and backspace removes one jamo at a time. Autocorrection uses the
  same dictionary search as the other languages, with the typed word and each
  dictionary word decomposed into jamo units. Neighbouring-key and shift-variant
  changes such as `댈개` → `딸기` are therefore found by the normal whole-word
  rescue, then ranked by frequency. Shift variants have equal correction
  priority, so a tense consonant is never penalised as a typo. A known but rare
  forms still gets suggestions: `달기` offers `딸기` without being replaced
  automatically. The dictionary also includes generated conjugations
  (`있어요`, `먹었어요`, `했어요`, `이에요`, `공부했어요`) built from KoParadigm
  and Kiwi. The best generated candidate can be promoted into the strip, but at
  most one is shown, so generated paradigms do not crowd out attested words.
- English contractions are restored (`dont` → `don't`, `cant` → `can't`,
  `isnt` → `isn't`, `youre` → `you're`, `oclock` → `o'clock`). Any ordinary
  candidate that equals a contraction key is shown as the contraction, so
  `douv` and `eont` also become `don't` the same way French elisions work.
  A strong ordinary correction still wins when clearly better
  (`therde` → `there`). Contraction keys are ordinary dictionary words scored by
  the normal edit model, including a far/missing-letter fallback over the small
  alias set; ambiguous cases such as `houldnt` suggest `couldn't`, `shouldn't`
  and `wouldn't` together and are never auto-applied. Ambiguous forms such as
  `its`/`it's`, `well`/`we'll` and `ill`/`I'll` are left alone. `lets` keeps
  `lets` and `let's` side by side in the strip; it autocorrects to `let's` only
  at the start of a sentence, and stays `lets` mid-sentence unless `let's` is
  picked.
- Narrow-key rescue: when every typed key is one or two keys away from a
  word, the most frequent such word is offered (`geqnvx` → `beauté`,
  `vqjmd` → `t'aime`, `bknjpur` → `bonjour`). One-key candidates always rank
  first: `emps` shows `temps` before the two-key `elle`.
- Sentence-context n-gram reranking (British and American English, French,
  Spanish and Italian) uses the previous two context tokens, including clause
  punctuation (`petit, peut` is not treated as `petit peu`), with a trigram
  table that backs off to the bigram. In a mixed-language profile every active
  model is consulted and each candidate takes its best evidence, so an English
  sentence start can prefer `my` over a French elision that the French model
  does not support there. Question and exclamation openers (`¿`, `¡`) get their own rows, so
  Spanish interrogative accents (`que → qué`, `como → cómo`) are corrected in
  questions. The same prior joins the automatic keep/replace decision as a
  signed term, can add a suggestion-only alternative for valid words
  (`there`/`their`), and can promote a real-word correction when the typed word
  is absent from the context and the continuation is strongly supported.
- Autocorrect is tuned to be **aggressive and accurate**: on a one-line
  keyboard, not correcting is also a wrong token. Common function words keep a
  protective prior (`+5.5`), while rarer words use a lower keep bonus (`+4.0`)
  so they can be corrected more readily. See `docs/AUTOCORRECT.md` §0 and §14.9.
- One-letter spelling variants are considered even when the letter is far from
  the key pressed: `commant` offers `comment` (frequency) and `collant`
  (two-key slip), both in the strip.
- Very last resort: when nothing is one or two keys away and no spelling
  variant fits, the closest same-length dictionary word is offered
  (`bodjmur` → `bonjour`). That tier is suggestion-only, never auto-applied.
- The suggestion strip ranks by word frequency as well as key distance, so
  `ne` comes before `eu` for `ue`, and `t'aime` before the rare `tapie`.
- Short tokens fill the strip with more candidates: up to six for two or three
  letters, five for four, four for five, and three for longer words. The
  corrector ranks up to eighteen, so the strip is the most likely prefix and the
  popup can add up to twelve more.
- Long-press any suggestion in the strip to open the suggestions that did not
  fit, in a compact multi-column popup. Up to six dots at the top of the strip
  show how many are hidden; the dots saturate at six, while the popup header and
  screen readers get the exact number. Picking a popup item applies it like a
  strip tap.
- Single-letter tokens get suggestions too: one-letter words and accents first,
  then the neighbouring keys, including the second ring. In French, `q` offers
  `à`, `a`, then `w` and `z`; an English neighbour of `I` offers `I` first, then
  both `i` and the other nearby letters. Single letters are suggestion-only,
  never auto-corrected.
- A word that is already a dictionary word still gets nearby alternatives in
  the strip (`falk` → `talk`, `to` → `go`); it is replaced automatically only
  when the normalized belief clearly beats the known-word keep hypothesis.
- Android's personal dictionary is loaded while the keyboard is enabled. Exact
  entries are protected from autocorrection, close typos are offered as
  suggestions, and entries follow their language. Only single-token entries are
  used for now; whitespace/hyphen entries and personal shortcuts are ignored.
- Short words are corrected too, to the most likely candidate: `pq` → `la`
  (with `ma` offered next in the strip). Rare dictionary words are corrected
  the same way (`pa` → `la`), while common words stay put.
- Overlapping fast taps are supported: keys are sent in the order they went
  down, even when several fingers are still held (`x` then `d` → `xd`).
- The suggestion strip shows correction candidates while typing and the
  original + alternatives after a correction; the first backspace undoes the
  correction, keeps the boundary you typed and reopens the word.
- Words the keyboard changes are remembered for the current field. Move the
  caret back into one and the suggestions for the form you actually typed are
  offered again. The memory is capped at 1,000 words / 256 KB and cleared on a
  new or sensitive field.
- An accepted suggestion is not corrected again: backspacing over its automatic
  space keeps the chosen word when the next comma, space or symbol is typed.
- Move the caret back into an existing word and the strip re-suggests
  corrections for it; tapping one replaces the whole word in place
  (`Roppxjf` → `Comment`) and moves the caret to the start of the next word
  when there is one, so corrections can be chained. Backspacing over a finished
  word's boundary brings its corrections back too, without moving the caret.
  Typing in the middle of a word keeps the text after the caret in the
  correction token, so the suggestions still cover the whole word.
- Conservative application: a confidence margin (stricter for two-letter
  tokens), mixed-case words are left alone, and all-caps words are corrected
  while keeping their capitals (`LANGAUGE` → `LANGUAGE`, `JAI` → `J'AI`). No
  autocorrection in email, URI, name, address or search fields (including
  plain-text fields that use the Search action), though the strip still offers
  suggestions there, even when the app sets the no-suggestions flag. Password
  fields always hide the strip; other plain-text fields honor that flag.
- French, Spanish and Italian accents on long-press (`á é í ó ú ü ñ è ê ë à â ç ù û î ï ô ö œ ÿ ì ò`), plus `’`.
- Shift (tap once = one capital, twice = caps lock), auto-capitalisation from
  `inputType` (`CAP_SENTENCES`, `CAP_WORDS`, `CAP_CHARACTERS`), with sentence
  case as the default for plain text. Caps lock adds a bar under the shift
  arrow so it is distinct from one-shot shift. The caret's real position is
  re-read on start, selection changes and after backspace, so a new sentence is
  capitalised even when the space after the period was deleted.
- French spacing: space before `? ! : ;`, automatic space after `. , ; : ! ?`
  when a new word starts. A stray space before `.` or `,` is removed, including
  the convenience space added by tapping a suggestion. Applying a suggestion or
  correction never stacks a second space on an existing one. Profiles without
  French use Latin spacing instead.
- Backspace with a configurable long-press (repeat, swipe to size a selection,
  or nothing); enter adapts to the editor action (`→`, `✓`, `🔍`, `➤`).
  An explicit action wins even in multiline fields; a newline is used only when
  the editor has no action or sets `IME_FLAG_NO_ENTER_ACTION`.
- Drag along the letter line to correct a press before releasing.
- Drag horizontally on the spacebar to move the caret without leaving the
  current field; the setup screen has a switch to turn this off.
- Swipe sensitivity (8–40 dp per character) is adjustable with a slider and
  shared by the spacebar caret drag and the backspace selection.
- Suggestion, letter and space row heights are adjustable (28–56, 44–80 and
  36–72 dp; defaults 38, 56 and 48 dp).
- Colour themes follow Material You on Android 12+, a two-colour custom pair,
  or the foreground app's theme colour when available. Keyboard surfaces are
  tinted from the primary colour and the enter key from the second accent.
  Dark-mode keys are as bright as white labels allow, with the space and
  suggestion bars stepping down toward the dark background. Light mode keeps
  the letter-key tone but lifts those bars above the background and gives the
  strip-end keys the same tone as the spacebar, so they read as lighter panels
  instead of a mirrored darker one. Both keyboard and settings can follow
  system light/dark or be forced.
- Shift and backspace sit at the ends of the suggestion strip; the bottom row is
  page, comma, space, period and enter. The symbols page moves `0`–`9` into the
  strip, hides the unused shift key, and keeps backspace. Long-press the period
  for the common symbol set (`& % + " - : ' @ ; / ( ) # ! ?`); the symbols page
  holds currency, brackets, `=` and `*`. Long-press the page key for a popup
  with `0`–`9` and slide to type one digit without switching page.
- Vector icons for shift, backspace and enter (the enter icon follows the editor
  action: return, arrow, search, send, check).
- Sounds, haptics, pressed-letter highlight.

Not in the MVP: next-word prediction, an in-app
personal-dictionary editor, dictionary imports, glide typing, clipboard
manager, voice input, physical keyboard.

## Why one line?

26 letters on a 360 dp phone give each letter ~11 dp of width. That is far below
the 48 dp accessibility guideline, and it is the central trade-off of the
design: one line saves ~100 dp of height, and the suggestion strip is what makes
it workable. Three things compensate:

- nearest-letter hit testing (the whole strip is one target area),
- drag-to-correct: press, slide, release on the right letter,
- autocorrection with layout-aware candidates (`dkre` → `dire`,
  `ecole` → `école`). The apply decision uses a length-normalized typo belief,
  so a long word is not penalised for having more letters to get wrong:
  `vcqhdndpdhv` → `franchement` applies, while `bodjmur` → `bonjour` remains a
  suggestion.

For names, URLs and other strings that autocorrect cannot rescue, the letter
band can be expanded into the standard three rows by dragging up on the grip
beside shift (or on shift itself). Dragging down returns to one line. The mode
stays until it is toggled again; the expanded row height is set separately in
**Appearance**.

Layout and language are data, not code: `core/src/layout.rs` lists the AZERTY,
QWERTY and Sebeolsik letters in physical column order with a `row` index (0 top,
1 home, 2 bottom), each language owns its dictionary in `core/src/language.rs`,
and `core/src/profile.rs` combines one layout with a set of languages at
runtime. `core/src/hangul.rs` composes and decomposes Korean jamo for layouts
whose script is Hangul; Latin layouts never enter that path.
The core exposes layouts and languages separately; the user's profiles are
stored in preferences, so no combination list is hard-coded.

## Sizing

The three bands are 38 dp (suggestions), 56 dp (compact letters) and 36–72 dp
(utilities, 48 dp by default),
plus 3 dp gaps: **154 dp** total by default. On a 411 dp-wide phone a letter is
~12.5 dp wide; on 360 dp it is ~11 dp.

The expanded layout keeps the suggestion and utility bands and replaces the
letter band with three rows. At the default 48 dp row height it is about
**248 dp** tall, with ~38 dp-wide keys on a 411 dp phone. Tuning knobs:

- the default row heights and their ranges in `KeyboardView.kt` and `Prefs.kt`
  (compact 44–80 dp, expanded 36–64 dp),
- the `rowOffset` values (±7 dp) for the compact label offsets in
  `KeyboardView.kt`,
- letter order, row indices and utility weights in `core/src/layout.rs`,
- the active languages and layout in `core/src/profile.rs`,
- `MIN_SCORE`, `RATE_WEIGHT`, `STEP_WEIGHT`, `KNOWN_KEEP_BONUS`,
  `APPLY_POSTERIOR`, `APPLY_RATIO`, `TIER1_FALLBACK_MARGIN` and
  `CONTEXT_WEIGHT` in `core/src/correction.rs`,
- the dictionaries and context models in `core/data/` (see
  `core/data/NOTICE.md`).

## Repository layout

```
core/                     Rust crate (no Android dependency)
  src/layout.rs           layouts and their letter/number/symbol pages
  src/language.rs         language definitions and dictionaries
  src/dictionary.rs       lazily loaded per-language word lists
  src/correction.rs       profile-scoped candidates and scoring
  src/hangul.rs           Hangul jamo composition and decomposition
  src/profile.rs          runtime layout + language configuration
  src/script.rs           Latin vs Hangul script behaviour
  src/personal.rs         dynamic host personal-word overlay
  src/lexicon.rs          accent folding
  src/json.rs             tiny JSON writer for the render payload
  src/engine.rs           shift, caps, spacing, word buffer, correction, undo
  src/action.rs           actions emitted to the platform (commit/delete/ime)
  src/ffi.rs              JNI surface (create/render/key/inputType/personalWords/layouts/languages/profile)
  data/fr.tsv             derived Lexique 3.83 list (all typable French forms)
  data/en.tsv             derived wordfreq list (British English forms)
  data/en_us.tsv          derived wordfreq list (American English forms)
  data/en_supplement.tsv  curated English contraction keys omitted by wordfreq
  data/es.tsv             derived wordfreq list (Spanish forms with accents)
  data/it.tsv             derived wordfreq list (Italian forms with accents)
  data/ko.tsv             derived wordfreq list (Korean Hangul syllables)
  data/ko_conj.tsv        generated Korean conjugation forms
  data/context/           per-language bigram and trigram context models
  data/generated/         Android-only DEFLATE streams (gitignored build output)
  data/NOTICE.md          dictionary licences and attribution
  examples/evaluate.rs    dev-only correction evaluation
  examples/context_eval.rs  context reranking evaluation
  examples/context_confusions.rs  real-word confusion coverage
  examples/context_accuracy.rs  auto-apply accuracy and clean-text false corrections
  examples/make_autocorrect_cases.rs  regenerate the typo fixtures
  examples/make_all_caps_cases.rs  regenerate the caps-lock fixture
  examples/make_fuzzy_contraction_cases.rs  regenerate contraction typos
  examples/make_fuzzy_contraction_extra_cases.rs  wider contraction typos
  tests/engine_tests.rs   keyboard-engine behaviour tests
  tests/interaction_tests.rs  full editing sessions through a small editor model
  tests/english_bulk_tests.rs  contractions, caps-lock and single letters
  tests/autocorrect_tests.rs  bulk autocorrect regressions
  tests/korean_tests.rs   Hangul composition, jamo correction and backspace
  tests/french_elisions_tests.rs  short French elisions and aujourd'hui
  tests/italian_tests.rs  Italian accents, spelling suggestions and key popup
  tests/korean_daily_faults.rs  Korean daily-life corpus fault injection
  tests/daily_faults.rs  English/Spanish/French/Italian daily-life fault injection
  tests/async_loading_tests.rs  background dictionary loading and loading state
  tests/data/korean_daily_sentences.txt  cleaned Basic Korean Dictionary turns
  tests/data/*_daily_sentences.tsv  Tatoeba and native daily-life sentences
  tests/data/NOTICE.md  corpus attribution and licences
  tests/data/autocorrect_cases.tsv  2,500 mixed typo cases
  tests/data/two_key_cases.tsv  2,000 two-key-slip cases
  tests/data/spelling_cases.tsv  2,000 spelling-variant cases
  tests/data/all_caps_cases.tsv  2,000 all-caps typo cases
  tests/data/fuzzy_contraction_cases.tsv  4,695 contraction typos
  tests/data/fuzzy_contraction_extra_cases.tsv  3,000 wider contraction typos
app/                      Android app (Kotlin, no AndroidX needed)
  src/main/java/fr/type1/keyboard/
    Type1Ime.kt           InputMethodService
    KeyboardView.kt       three bands + touch handling
    EmojiPickerPopup.kt   emoji panel opened from the comma
    EmojiData.kt          emoji categories and recent-emoji tab
    SettingsPageActivity.kt  sticky title + test-field scaffold
    SettingsActivity.kt   main settings hub
    SetupActivity.kt      setup page: enable/pick the keyboard
    ProfilesActivity.kt   create/edit/delete and select profiles
    BehaviourActivity.kt  space drag, backspace hold, swipe sensitivity
    AppearanceActivity.kt suggestion, letter and space row heights
    AboutActivity.kt      licences and dictionary credits
    core/NativeBridge.kt  external fun declarations
    core/KeyboardController.kt
    core/PersonalDictionary.kt  reads Android's user dictionary
    model/RowModel.kt     JSON model (suggestions, letters, keys)
    model/KeyAction.kt    JSON action model
    model/KeyboardProfile.kt  user profile and its JSON storage
    model/Json.kt         shared string-array parsing
  src/main/res/layout/settings_header.xml  shared sticky header
  src/main/res/raw/license_*.txt  licence notices shown on the About page
scripts/build-rust.ps1    cross-compile the core into jniLibs
scripts/build-dictionary.ps1  regenerate core/data/fr.tsv from Lexique 3.83
scripts/build-english-dictionary.py  regenerate core/data/en.tsv and en_us.tsv from wordfreq
scripts/test-build-english-dictionary.py  check the -or/-our spelling table in both varieties
scripts/build-spanish-dictionary.py  regenerate core/data/es.tsv from wordfreq
scripts/build-italian-dictionary.py  regenerate core/data/it.tsv from wordfreq
scripts/build-korean-dictionary.py  regenerate core/data/ko.tsv from wordfreq
scripts/build-korean-conjugations.py  generate core/data/ko_conj.tsv
scripts/build-korean-dialogue-corpus.py  rebuild the Korean daily-life fixture
scripts/build-daily-corpora.py  rebuild the English/Spanish/French/Italian fixtures
scripts/build-english-locale-corpora.py  derive the British and American English fixtures
scripts/build-context-models.py  rebuild the compact context bigram and trigram models
scripts/test-build-context-models.py  check the US/UK spelling normalization
scripts/korean_sequences.tsv  ending sequences for the conjugation generator
scripts/export-wordfreq.py  export the full English wordfreq list
scripts/make-store-screenshots.py  compose the Fastlane screenshots from captures
scripts/store-captures/    raw emulator captures and the capture notes
tools/jni-smoke/          JVM smoke test for the JNI contract (no device)
.github/workflows/release.yml  tag-triggered signed APK release
docs/AUTOCORRECT.md       correction, ranking and auto-apply specification
docs/STORE_SCREENSHOTS.md  store screenshot dimensions, tokens and shot map
docs/type1-keyboard.png   keyboard screenshot used above
docs/FDROID.md            F-Droid submission checklist and notes
fastlane/metadata/android/  F-Droid/store descriptions, icon and screenshots
fdroid/fr.type1.keyboard.yml  ready-to-copy fdroiddata build recipe
version.properties        default version name/code for local and F-Droid builds
```

## Dictionary

`core/data/fr.tsv` is derived from [Lexique 3.83](http://www.lexique.org)
(CC BY-SA 4.0): all single-token forms the keyboard can type — lowercase
letters and inner apostrophes, with no spaces, hyphens or other punctuation —
with film and book frequencies summed per form, stored as hundredths of
`ln(freq + 1)` plus a part-of-speech flag used to validate elisions (`j'aime`
but not `t'est`). The resulting list has about 121,000 forms (1.85 MB) and
includes inflected forms. The setup screen shows the attribution and
`core/data/NOTICE.md` carries the full notice. `cargo run --release --example
evaluate` reports top-1 accuracy on synthetic typos and the random-string
false-positive rate. `scripts/build-dictionary.ps1` regenerates the list from
an extracted `Lexique383.tsv`; `-MinFreq` can apply a frequency floor and
`-Count` can cap the list.

`core/data/en.tsv` (British) and `core/data/en_us.tsv` (American) are derived
from [wordfreq](https://github.com/rspeer/wordfreq) (CC BY-SA 4.0). They keep
every single alphabetic token up to 31 characters with a positive wordfreq
probability, including names, places, brands and modern terms such as `nike`,
`covid` and `sncf`. The British list converts the common American spellings
(`colour`, `centre`, `organise`, `favourite`); the American list mirrors that
(`color`, `center`, `organize`, `favorite`) and drops British-only variants.
Words valid in both varieties (`meter`/`metre`, `program`/`programme`,
`tire`/`tyre`) are kept in both. The `-or`/`-our` families use an explicit base
and suffix table, so words such as `more`, `morning`, `doctor` and `error` are
never rewritten. Double-l verbs (`traveled`/`travelled`,
`canceled`/`cancelled`) use a curated stem list rather than a suffix rule, so
distinct words such as `filed`/`filled` and `ruling`/`rulling` are not paired.
The pronoun `I` is kept capitalised. Each list has about 287,600 forms (3.6 MB).
Scores use the same hundredths of `ln(frequency per million + 1)` scale as
French.
`scripts/export-wordfreq.py` exports the full package list (it requires the
`wordfreq` Python package) and `scripts/build-english-dictionary.py` regenerates
`en.tsv` and, with `--variety us`, `en_us.tsv`;
`scripts/test-build-english-dictionary.py` checks the spelling conversion table
in both varieties.

`core/data/es.tsv` is also derived from [wordfreq](https://github.com/rspeer/wordfreq)
(CC BY-SA 4.0). It keeps every single Spanish token up to 31 characters made of
letters including `á é í ó ú ü ñ`, with a positive wordfreq probability. The
resulting list has about 334,000 forms (4.5 MB) and uses the same frequency
scale as the other dictionaries. Regenerate it with
`scripts/build-spanish-dictionary.py`.

`core/data/it.tsv` is derived from [wordfreq](https://github.com/rspeer/wordfreq)
(CC BY-SA 4.0). It keeps every single Italian alphabetic token up to 31
characters, including `à è é ì ò ù` and the foreign letters that occur in names
and loanwords, with a positive wordfreq probability. The resulting list has
about 304,000 forms (4.2 MB) and uses the same frequency scale. Apostrophe
elisions are rebuilt by the corrector from their apostrophe-less forms rather
than stored as dictionary entries. Regenerate it with
`scripts/build-italian-dictionary.py`.

`core/data/ko.tsv` is derived from [wordfreq](https://github.com/rspeer/wordfreq)
(CC BY-SA 4.0). It keeps every single Korean token up to 31 precomposed Hangul
syllables, about 26,800 forms (0.37 MB), with the same frequency scale.
Regenerate it with `scripts/build-korean-dictionary.py`.

`core/data/ko_conj.tsv` adds generated Korean conjugations such as `있어요`,
`먹었어요`, `했어요`, `이에요` and `공부했어요`. It is produced at build time by
`scripts/build-korean-conjugations.py`, using KoParadigm for the verb/ending
inventory and Kiwi for surface-form joining and irregular allomorphs. Generated
forms inherit the stem's wordfreq prior with a small penalty and are marked as
generated. They are kept out of the attested-candidate filtering and at most the
best generated candidate is promoted into the strip. The current build has about
579,000 forms (12.5 MB) from roughly 10,100 frequency-covered stems. The ending
list is in `scripts/korean_sequences.tsv`; both build tools are documented in
`core/data/NOTICE.md` and the in-app Korean licence notice.

The complete correction, ranking and auto-apply specification is in
[docs/AUTOCORRECT.md](docs/AUTOCORRECT.md).

The core embeds DEFLATE-compressed copies of the dictionaries in Android builds.
They are generated from the readable TSVs by the `compressDictionaries` Gradle
task (part of `buildRust`), then inflated on the background loader thread, after
which the index is cached for the process lifetime. The five streams total about
6.9 MB instead of 27 MB, which keeps each ABI's native library (and the APK)
small. The repository keeps only the TSV text and ignores the generated
`core/data/generated/` directory; host `cargo test` reads the TSVs directly.
`ko.deflate` concatenates `ko.tsv` and `ko_conj.tsv`, so both are covered by the
same build step.

The row/action contract between the two halves is JSON over JNI; input type and
personal words use primitive JNI values and string arrays.

```jsonc
// render(handle) -> the three bands
{ "page": "letters", "shift": 0, "caps": false,
  "suggestions": ["Écouter", "Écrire", "École"],
  "allSuggestions": ["Écouter", "Écrire", "École", "Écossais"],
  "stripChars": [],
  "letters": [ { "id": "a", "label": "A", "letter": true,
                 "row": 0, "alts": ["à","â","ä"] }, ... ],
  "strip":   [ { "id": "shift", "label": "⇧", "kind": "shift", "on": false },
               { "id": "backspace", "label": "⌫", "kind": "backspace", "on": false } ],
  "keys":    [ { "id": "page", "label": "*123", "kind": "page",
                 "w": 1.0, "on": false }, ... ] }

// key(handle, "a") -> actions to apply
[ { "t": "commit", "v": "A" } ]

// key(handle, "sug:0") -> replace the word being typed
[ { "t": "delete", "n": 2 }, { "t": "commit", "v": "Écouter " } ]
```

## Build

### 1. Rust core

```bash
cargo test                 # core logic, runs on the host
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk
export ANDROID_NDK_HOME=/path/to/ndk      # PowerShell: $env:ANDROID_NDK_HOME
./scripts/build-rust.ps1                  # writes app/src/main/jniLibs/<abi>/*.so
```

`./gradlew buildRust` runs the same step and is wired to `preBuild`. It first
runs `compressDictionaries`, which writes the Android-only DEFLATE streams into
`core/data/generated/`; `scripts/build-rust.ps1` compresses the same streams
itself before `cargo-ndk`. A direct `cargo ndk build` without either path needs
`./gradlew compressDictionaries` first, because the Android crate embeds those
streams. For normal local builds `buildRust` warns and continues when the
toolchain is missing, so Kotlin errors stay readable. The F-Droid recipe passes
`-PrequireRust=true`, making a missing Rust toolchain a hard build failure
instead of publishing an APK without native libraries.

The default `versionName` / `versionCode` come from `version.properties`.
Tagged GitHub release builds still override them from the tag and CI run number.

### 2. APK

Requirements: **JDK 17 or 21**. JDK 24+ breaks Gradle 8.11 (its embedded Kotlin
parser rejects version strings such as `27.0.1.0.3`, which is all the error
message says). `gradle/gradle-daemon-jvm.properties` pins the daemon to a JDK 21
toolchain, so the wrapper works even when `JAVA_HOME` points elsewhere.

Open the project in Android Studio (JDK 17 or 21) or:

```bash
./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

If toolchain auto-detection does not find a JDK 21, run Gradle through the
helper, which searches `JAVA_HOME`, Android Studio's JBR, `~/.jdks` and
`Program Files\Java` and picks the newest 17-21:

```powershell
./scripts/gradle.ps1 assembleDebug
```

Then launch **Type1**, enable it in the system settings, and pick it with the
keyboard switcher.

### 3. Test without a device

```powershell
# core logic: 316 tests, over 200,000 daily-life sentences across five
# languages (with separate British and American English), 16,195
# typo/contraction fixture rows, ~30,000 full interaction
# sessions, 1,836 exact contraction cases, 7,695 fuzzy contraction executions
# and 1,488 single-letter checks
cd core; cargo test

# JNI contract: real JVM -> Rust -> JSON (uses the host build of the core)
./tools/jni-smoke/run.ps1
```

`core/tests/interaction_tests.rs` drives complete editing sessions through the
engine and a small editor model: typing, autocorrect, suggestion taps,
punctuation spacing, undo, backspace, recorrections, page switches, digits and
selection deletion. The cases are generated deterministically, so a failure
prints the exact key sequence and the expected/actual text.

The bulk fixtures are regenerated after tuning the corrector:

```powershell
cd core; cargo run --release --example make_autocorrect_cases
cd core; cargo run --release --example make_all_caps_cases
cd core; cargo run --release --example make_fuzzy_contraction_cases
cd core; cargo run --release --example make_fuzzy_contraction_extra_cases
```

`run.ps1` prints the row model and the actions for a few key presses. The Java
class mirrors the Kotlin `NativeBridge` so a broken symbol name or signature
fails immediately, without installing an APK.

### 4. Korean daily-life fault injection

`core/tests/korean_daily_faults.rs` uses 19,558 cleaned dialogue turns from the
Basic Korean Dictionary. It decomposes each in-dictionary word into jamo and
injects faults on the real Sebeolsik geometry: adjacent-key and one-key-ring
substitutions, uniform hand drift, multi-fault combinations, deletions,
insertions and transpositions. Results are split by jamo length, frequency band,
and attested vs generated forms.

The gated regression test is a 12-word smoke run:

```powershell
cd core
cargo test --release --test korean_daily_faults -- --ignored --exact daily_fault_smoke --nocapture
```

The larger layers print detailed diagnostics. The 50-word `sample_matrix` has
conservative gates; the all-word sweeps are report-only and take hours:

```powershell
# 50-word sample, all layers; override with KOREAN_FAULT_SAMPLE
$env:KOREAN_FAULT_SAMPLE=50
cargo test --release --test korean_daily_faults -- --ignored --exact sample_matrix --nocapture
Remove-Item Env:KOREAN_FAULT_SAMPLE

# exhaustive single-fault rings, drift or random sweep
cargo test --release --test korean_daily_faults -- --ignored --exact exhaustive_single_ring_a --nocapture
cargo test --release --test korean_daily_faults -- --ignored --exact exhaustive_single_ring_b --nocapture
cargo test --release --test korean_daily_faults -- --ignored --exact exhaustive_drift --nocapture
cargo test --release --test korean_daily_faults -- --ignored --exact exhaustive_random --nocapture
```

The fixture is CC BY-SA 2.0 KR, not GPL-3.0; see
`core/tests/data/NOTICE.md`. Regenerate it with
`python scripts/build-korean-dialogue-corpus.py`.

### 5. English, Spanish, French and Italian daily-life fault injection

`core/tests/daily_faults.rs` reads 30,000 Tatoeba sentences per language plus a
native layer: AAC and PersonaChat for English, CORMA for Spanish, Paris Stories,
LinTO and ACSYNT for French, gest-IT and TWITTIRÒ for Italian. Words are not
filtered against the shipped dictionary. Known words are tested with adjacent
key, transposition, deletion, insertion, accent and multi-key faults on QWERTY
or AZERTY; unknown words stay in the corpus for the dictionary-gap report.

The four gated smoke tests run as part of the normal `cargo test` suite. The
report prints unknown words, false auto-corrections and known words whose typos
were missed:

```powershell
cd core
cargo test --release --test daily_faults -- --ignored --exact daily_failure_report --nocapture
```

Override the 1,000-word known sample with `DAILY_REPORT_KNOWN`. The exhaustive
ring and other-fault sweeps are report-only and ignored:

```powershell
cargo test --release --test daily_faults -- --ignored --exact exhaustive_daily_ring_a --nocapture
cargo test --release --test daily_faults -- --ignored --exact exhaustive_daily_other_faults --nocapture
```

The fixtures keep their source licences (Tatoeba CC BY 2.0 FR, AAC and
PersonaChat CC BY 4.0, CORMA CC BY 4.0, Claire CC BY-SA 4.0/3.0, gest-IT CC0,
TWITTIRÒ CC BY-SA 4.0); see `core/tests/data/NOTICE.md`. Regenerate them with
`python scripts/build-daily-corpora.py`.

## Releases

Pushing a tag that starts with `v` runs `.github/workflows/release.yml`, which
tests the core, builds a signed release APK, and publishes it with a SHA-256
checksum:

```bash
git tag v1.0.0
git push origin v1.0.0
```

The tag becomes the Android `versionName` (without the leading `v`), while the
`versionCode` is the GitHub Actions run number. Tags containing a hyphen, such
as `v1.1.0-beta.1`, are published as prereleases.

### Signing secrets

Add these repository secrets under **Settings → Secrets and variables →
Actions**:

| Secret | Value |
| --- | --- |
| `TYPE1_KEYSTORE_BASE64` | Base64 of the release keystore |
| `TYPE1_KEYSTORE_PASSWORD` | Keystore password |
| `TYPE1_KEY_ALIAS` | Key alias |
| `TYPE1_KEY_PASSWORD` | Key password |

PowerShell:

```powershell
[Convert]::ToBase64String([IO.File]::ReadAllBytes("release.jks"))
```

Linux/macOS:

```bash
base64 -w0 release.jks
```

The workflow fails early with a clear message if a secret is missing. Local
release builds are signed when `TYPE1_KEYSTORE_FILE`,
`TYPE1_KEYSTORE_PASSWORD`, `TYPE1_KEY_ALIAS` and `TYPE1_KEY_PASSWORD` are set;
otherwise `assembleRelease` produces an unsigned APK.

## Verified

This snapshot was built and linted on Windows with:

- Rust 1.101 (nightly), `cargo test`: 316 tests, 14 ignored slow/report layers,
  over 200,000 daily-life sentences across five languages (with separate British
  and American English), plus
  the 16,195 typo/contraction fixture rows, ~30,000 generated interaction
  sessions, 1,836 exact contraction cases, 7,695 fuzzy contraction executions
  and 1,488 single-letter checks.
- JDK 21 (Temurin), Gradle 8.11.1, AGP 8.7.2, Kotlin 2.0.21.
- NDK 27.0.12077973 + cargo-ndk 4.1.2: `arm64-v8a`, `armeabi-v7a`, `x86_64`.
- `./gradlew assembleDebug` / `assembleRelease`: debug APK 40 MB, release APK 32.3 MB, each containing the three `.so` files.
- `./gradlew lintDebug`: 0 errors, 13 warnings (8 “Type1” typo false positives and 5 launcher-icon shape warnings).
- JNI smoke test: autocorrect and undo round-trip correctly through the host JVM.

No device was attached, so on-device behaviour (touch, IME lifecycle, sound) is
untested.

## Interaction notes

| Gesture | Result |
| --- | --- |
| Tap a letter | Type it (respects shift / auto-caps) |
| Drag along the letter line | Move the highlight, release to type |
| Drag on the spacebar | Move the cursor left/right without leaving the field (disable in the app) |
| Move the caret into an existing word | Re-suggests corrections for that word; tap one to replace it and move to the next word |
| Long-press a letter | Popup above the key with its own and neighbouring accents; slide and release |
| Long-press `.` | Popup with `& % + " - : ' @ ; / ( ) # ! ?`; slide and release |
| Long-press the page key | Popup with `0`–`9`; slide and release to type a digit without changing page |
| Long-press `,` | Shortcut bubble with the emoji panel, the settings gear and (with 2+ profiles) the profile globe; release on the emoji to open the panel |
| Gear in the comma bubble | Open the keyboard settings |
| Globe in the comma bubble (2+ profiles) | Release on the globe to cycle to the next profile |
| Tap a suggestion | Replace the typed or corrected word with the candidate |
| ⌫ right after a correction | Undo the correction, restore the typed word and keep the space or punctuation |
| Hold ⌫ | Depends on the setting: repeat delete, swipe left to size a selection then delete, or nothing. In Select mode a clear leftward swipe starts selecting immediately. |
| Page key (`*123` / `ABC`) | Letters → symbols → letters; digits live in the strip on the symbols page |
| Tap ⇧ once / twice | One capital / caps lock |

## Roadmap

1. **Prediction** — next-word prediction and a wider context model, so the strip
   earns its space.
2. **Typing comfort** — magnification popup above the strip, per-letter touch
   model, haptic strength setting.
3. **French details** — smart accents on double-tap, proper-noun
   capitalisation.
4. **Text tools** — clipboard panel, cursor arrows, word delete on long-press
   ⌫, double-space period.
5. **Personalisation** — an in-app personal-dictionary editor, themes, per-app
   page memory.
6. **Later** — voice input hand-off, glide typing adapted
   to one line, iOS UI on the same core.

## AI use disclosure

This project was done entirely by an agent, under my supervision for the results but I've never read the code.
The reason behind this decision is the following. I would never have the time to make this project "the right way",
which is writing the code myself, nice code, well-tested, well-commented, all the features I want, etc.
So I'm left with two options. Wrong way 1, do it myself but spend so little time that the project would be terrible.
Wrong way 2, this way.

## Licence

GPL-3.0 — see [LICENSE](LICENSE).
