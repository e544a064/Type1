# Feature inventory & status

Baseline of what mainstream Android keyboards offer, and where Type1 stands.
`[x]` MVP, `[ ]` roadmap, `[~]` partially there.

## 1. Core typing & layout
- [x] Letters, digits, punctuation, space, enter, backspace
- [x] Shift, caps lock (tap twice; a bar under the arrow marks the lock)
- [x] Multi-touch rollover: overlapping presses are committed in down order
- [x] AZERTY and QWERTY, all 26 letters on one line (column order, row-based vertical offsets)
- [x] Drag the grip beside shift (or shift itself) up/down to expand the letter band into three rows and back; separate compact and expanded row-height settings
- [x] Sebeolsik Final for Korean, with jamo composition and shift for tense consonants
- [x] Long-press popup for Korean shift variants (`ㅅ` → `ㅆ`, `ㄱ` → `ㄲ`, ...)
- [x] Alternates via long-press (accents, the period's symbol set, `0`–`9` on the page key)
- [x] Period key opens `& % + " - : ' @ ; / ( ) # ! ?`; a `…` hint marks the long list
- [x] Page key long-press popup for a single digit without leaving the page
- [x] Symbols replace the letter line; digits `0`–`9` live in the suggestion strip on the symbols page
- [x] Contextual enter key (`⏎`, `→`, `✓`, `🔍`, `➤`); an explicit action
      wins over multiline, newline only without an action or with
      `IME_FLAG_NO_ENTER_ACTION`
- [x] Shift and backspace pinned to the suggestion strip
- [x] Hold-to-repeat backspace
- [x] Comma left of the spacebar, period on its right with its full symbol set on long-press
- [ ] Key preview bubble
- [~] Other layouts: AZERTY, QWERTY and Sebeolsik data; more layouts pending
- [ ] Landscape-specific tuning

## 2. Modes & switching (critical for a one-row keyboard)
- [x] Page key: letters → symbols → letters, with `0`–`9` in the symbols page's strip
- [x] Expanded layout: the letter band grows from one line into three rows
      (AZERTY, QWERTY and Sebeolsik) while the suggestion strip and utility
      row stay put; the drag on the grip beside shift tracks the finger 1:1,
      rubber-bands past both ends, and settles on release; the chosen mode is
      kept by the IME across fields
- [x] Shift and backspace occupy the suggestion strip's ends (shift is hidden on the symbols page); the bottom row is page, comma, space, period, enter
- [x] Profiles page: create, edit, delete and select profiles from a layout
      dropdown and language toggles
- [x] Long-press comma opens the emoji keyboard (integrated mode with
      ABC/*123 exits, category tabs, 5 portrait / 3 landscape rows and recents);
      with 2+ profiles the popup also cycles to the next profile
- [x] Spacebar shows the active language codes (`FR`, `FR-EN`, ...)
- [ ] Remember last page per app
- [ ] IME picker key (globe)

## 3. Text editing
- [x] Backspace with a configurable long-press (repeat, swipe-to-size selection, nothing)
- [x] Word delete in the core (not bound to a gesture yet)
- [x] Swipe on the spacebar to move the cursor within the current field (switch in the setup screen)
- [x] Configurable swipe sensitivity for the spacebar cursor and backspace selection
- [x] Configurable spacebar row height (36–72 dp)
- [ ] Select word / line / all
- [ ] Clipboard history panel
- [ ] Undo / redo

## 4. Suggestions & correction
- [x] Suggestion strip above the letters showing correction candidates
- [x] Short tokens show more candidates (up to six for two or three letters)
- [x] Long-press a suggestion to open the suggestions that did not fit in the
      strip, in a compact two-to-four-column popup above the keyboard
- [x] Up to six dots at the top of the strip show hidden suggestions; the exact
      count is in the popup header and the accessibility label
- [x] Single-letter suggestions: one-letter words and accents first, then the
      neighbouring keys (one and two keys away). `q` → `à`, `a`, `w`, `z`; an
      English neighbour of `I` → `I`, plus the raw letter `i` and further keys
- [x] Per-field correction memory: moving back into a changed word re-opens
      the original suggestions, capped and cleared on a new or sensitive field
- [x] Accent-insensitive matching (`ecole` → `école`) and one-tap replacement
- [x] Per-language dictionaries (French, English UK, Spanish, Italian and
      Korean) with a profile-scoped corrector
- [x] Background dictionary loading with a spinner in the suggestion strip;
      preload on keyboard show and profile change, without blocking typing
- [x] DEFLATE-compressed dictionary streams, generated from the TSVs by the
      Android build and inflated on the loader thread
- [x] Daily-life Korean fault-injection corpus: every jamo position, adjacent
      and one-key-ring slips, uniform drift, multi-fault samples, and
      attested/generated plus unknown/untypeable-word reporting
- [x] Daily-life English, Spanish, French and Italian corpora with QWERTY/AZERTY
      adjacent-key, transposition, deletion, insertion, accent and multi-key
      faults, plus an unknown-word dictionary-gap report
- [x] Autocorrect at word boundaries with revert (`jai` → `j'ai`)
- [x] Autocorrect with caps lock: all-caps words keep their capitals
      (`LANGAUGE` → `LANGUAGE`, `JAI` → `J'AI`)
- [x] British English autocorrect with British spelling preference
      (`langauge` → `language`, `colour`, `centre`, `organise`)
- [x] Spanish autocorrect with accents and ñ
      (`manana` → `mañana`, `nino` → `niño`, `espanol` → `español`)
- [x] Italian autocorrect with accents (`perche` → `perché`, `citta` → `città`,
      `piu` → `più`, `cosi` → `così`, `pero` → `però`) and missing apostrophes
      (`lamore` → `l'amore`, `unidea` → `un'idea`, `daccordo` → `d'accordo`)
- [x] Korean jamo composition (`ㄱ` + `ㅏ` → `가`, `가` + `ㄴ` + `ㅏ` → `가나`)
      and the shared correction pipeline on jamo units, including multi-slip
      words such as `댈개` → `딸기`
- [x] Generated Korean conjugations (`있어요`, `먹었어요`, `했어요`, `이에요`,
      `공부했어요`) from KoParadigm/Kiwi, with at most one generated candidate
      promoted into the strip so attested words remain visible
- [x] Shift variants (`ㅅ`/`ㅆ`, `ㄱ`/`ㄲ`, `ㅐ`/`ㅒ`, ...) have equal
      correction cost and are available from the base key's long-press popup
- [x] English contractions restored (`dont` → `don't`, `cant` → `can't`,
      `isnt` → `isn't`, `youre` → `you're`, `oclock` → `o'clock`), with nearby
      key slips corrected too (`douv` → `don't`)
- [x] Ambiguous contraction hypotheses (`houldnt` → `couldn't`, `shouldn't`,
      `wouldn't`) are suggested together and never auto-applied
- [x] Elision (`jai`, `taime`, `lhomme`, `daccord`, `quil`, `jusqua`, `dy`,
      `n'y`, `j'y`, `n'a`, `aujourdhui`) with typos inside the elided word
      (`taimx` → `t'aime`) and grammar-aware validation (`j'aime`, not `t'est`)
- [x] Narrow-key rescue for fully garbled tokens (`geqnvx` → `beauté`),
      elisions with a mistyped clitic (`vqjmd` → `t'aime`), two-key slips
      (`bknjpur` → `bonjour`), spelling variants (`commant` → `comment`) and
      a last-resort closest-word suggestion (`bodjmur` → `bonjour`)
- [x] Sentence-context n-gram reranking for English, French, Spanish and
      Italian suggestion order, using two context tokens with clause punctuation
      and trigram backoff, plus question/exclamation rows (`¿`/`¡`) that correct
      Spanish interrogative accents; context-generated suggestion-only
      candidates for real-word confusions (`their`/`there`); and a
      context-evidence gate that promotes a strongly supported real-word
      correction when the typed word is absent from the context
- [x] Aggressive-but-accurate autocorrect tuning: a missed correction is also a
      wrong token on a one-line keyboard, so common function words keep a
      protective `+5.5` keep bonus while rarer words use `+4.0`
- [x] Re-suggest corrections when the caret moves back into an existing word
- [x] Full-word suggestions and replacement when typing inside a word
- [ ] Next-word prediction
- [x] Autocorrect switch in the expanded Letters band: off disables automatic
      correction, automatic spacing and keyboard-default caps while keeping
      suggestions and manual suggestion taps; state persists globally and is
      ignored in compact mode
- [x] Auto-capitalisation (sentences / words / characters), including plain-text
      fields that do not request a cap flag, and after caret moves or backspace
- [x] Automatic spacing around French punctuation, including removing a stray
      space before `.`/`,` (also after a suggestion tap)
- [ ] Spell checking
- [x] Personal dictionary (Android user dictionary, read/write): the Setup
      page has an optional opt-in and the expanded keyboard has a right-gutter
      book-plus button with an All languages / active languages / More
      languages target popup
- [~] Multilingual typing: profiles can list several languages and combine
      their dictionaries; mixed-language ranking is still pending
- [ ] Double-space period
- [ ] Grammar/style hints

## 5. Gestures
- [x] Drag along the letter line to pick a letter before releasing
- [x] Long-press accent popup above the key, merging the pressed key and its neighbours (slide to pick)
- [ ] Glide typing adapted to one line
- [ ] Swipe-up utilities panel

## 6. Emoji & rich content
- [~] Emoji keyboard mode with recents, a scrollable category strip and 5
      portrait / 3 landscape emoji rows, entered by a long press on the comma;
      skin tones are pending
- [ ] Kaomoji
- [ ] GIF / sticker insertion
- [ ] Extended symbol pages

## 7. Voice & other input
- [ ] Voice dictation hand-off
- [ ] Handwriting

## 8. Appearance
- [x] Light, dark and system-following appearance modes
- [x] Haptics and key sounds
- [x] Theme picker / dynamic colour
- [x] Per-app colour: "follow host app" themes the keyboard with the foreground
      app's own colours, falling back to Material You or the static pair when
      the app exposes none
- [~] Key heights: the suggestion strip, the letter band (compact and expanded)
      and the utility row have height sliders in Appearance; key font size is
      pending

## 9. Productivity
- [ ] Text expansion / snippets
- [ ] Smart clipboard actions (OTP, URLs)
- [ ] Per-app behaviour
- [ ] Number row toggle

## 10. Privacy & security
- [x] Everything on device, no network code
- [ ] Incognito mode (disable learning)
- [x] Sensitive-field handling: password and other private fields get no
      suggestions, no correction and nothing is remembered
- [ ] Clear learned data

## 11. Accessibility & localisation
- [ ] TalkBack descriptions for keys
- [ ] Large-text / high-contrast mode
- [ ] Configurable touch timing
- [ ] RTL / complex scripts
- [x] English, French and Spanish UI strings

## 12. System integration
- [x] Correct `inputType` handling (caps, numeric, multiline)
- [x] Editor actions from `imeOptions`
- [x] No fullscreen extraction
- [x] Predictive back gestures in the setup and profiles activities
- [ ] Physical keyboard passthrough
- [x] Settings hub: setup, profiles, behaviour, appearance and about pages

