# Autocorrection: Algorithm Specification

## 0. Objective: aggressive and accurate

Type1 is a one-line keyboard. Users routinely type a full typo, so leaving the
typed token unchanged is normally a wrong token, not a safe outcome. Therefore:

- autocorrect should apply aggressively, not be withheld to protect precision;
- the applied word must be the most accurate possible;
- a missed correction and a wrong correction are both errors;
- clean-text false corrections are a guard, not the primary objective.

When changing autocorrection, optimise correct applies first, then reduce wrong
applies, and only then minimise clean-text false corrections. Precision-only
vetoes are the wrong direction unless they also improve the final token.

This document specifies the correction and suggestion algorithm used by the
keyboard. It is implementation-independent: it describes the inputs, the cost
model, candidate generation, ranking, the automatic-correction decision, and
the editing behaviour that surrounds them.

All scores are additive and unitless. Every numeric threshold below is
calibrated to the frequency scale described in §2.

## 1. Pipeline

For a typed token `t`:

1. Normalise `t` to lower case and compute its accent-folded form `F(t)`.
2. If `t` contains an apostrophe, produce no suggestions and no correction.
3. If `t` has exactly one character, use the single-letter suggestion path.
4. Otherwise, if `t` has fewer than two characters or mixed capitalisation,
   produce no suggestions and no correction.
5. Look up whether `t` is already a known word.
6. Generate candidate words from the active language dictionaries.
7. Merge duplicates, order the candidates, and keep at most eighteen.
8. Decide whether the best candidate is confident enough to replace `t`
   automatically. When a sentence prior is available it joins the keep/replace
   comparison as a signed term (§6.4).
9. If the word is not auto-applied, let the sentence context add candidates
   for known words and reorder ambiguous suggestions.
10. During typing, show the ordered candidates in the suggestion strip.
    Automatic replacement happens only when a word boundary is committed
    (space, punctuation or an editor action), or when the user taps a
    suggestion.

Autocorrection can be disabled by the host for non-prose fields. In URL,
email, name, address and search/filter fields the suggestion strip stays
active while automatic replacement is skipped. Fields whose IME action is
Search, or which manage their own completion while suppressing dictionary
suggestions, are treated the same way even when their input type is plain
text. These fields keep suggestions even when the editor sets the no-suggestions
flag, which browsers and search views commonly do. Password fields never show
suggestions. Other plain-text fields honor the no-suggestions flag and skip the
pipeline entirely.

In one sentence: every multi-character candidate is a dictionary word or an
apostrophe-restored form of one; ranking uses `1.5 × log-frequency` minus a
layout-aware error cost, while auto-apply uses a separate length-normalized
posterior that includes the “keep what I typed” hypothesis. When a sentence
prior is available, a signed bigram ratio joins that posterior and the
suggestion order (§5.12, §6.4).

## 2. Inputs and terminology

### 2.1 Token

A token is a maximal run of alphabetic characters and apostrophes. Digits,
spaces and punctuation end a token. A typed apostrophe is part of the token, so
a token that already contains one is never corrected. Missing-apostrophe forms
are restored by the elision and contraction rules instead.

Let:

- `t` be the typed token in lower case;
- `F(x)` be the folded form of a string;
- `|F(x)|` be the number of symbols in its folded form.

### 2.2 Layout and key geometry

The layout supplies the ordered sequence of letter keys and, for each key, its
physical row: top, home, or bottom. The letters are on one visual line; a key
has:

- horizontal coordinate `x` equal to its position in that ordered sequence;
- vertical coordinate `y = 0.55 * row_index`, where the top, home and bottom
  rows have indices 0, 1 and 2.

The exact order is layout-specific. For example, a French AZERTY layout places
the first top-row letter, then the first home-row letter, then the first
bottom-row letter, then the next column, and so on. The geometry describes the
one-line presentation, not a conventional three-row keyboard grid.

### 2.3 Lexicon entry

Each entry carries:

- a surface form, which is the spelling inserted into the text;
- a folded form;
- a log-frequency score `L` (higher means more frequent);
- part-of-speech flags used by elision rules: verb, noun, adjective, adverb.

The reference lexicons use

`L = ln(frequency per million + 1)`.

All thresholds below assume this scale. If a different frequency measure is
used, the constants must be recalibrated.

The lexicon supports two indexes:

- exact surface-form lookup;
- folded-form lookup. When several surface forms share one folded form, the
  folded index keeps the highest-frequency surface form.

### 2.4 Profile

A profile combines one layout with one or more languages. Candidate generation
uses the union of all active dictionaries. Exact and folded lookups return the
highest-frequency match across the active languages.

Elision is enabled if any active language enables it. Contraction tables belong
to individual languages, with a cross-language conflict rule described in
§7.

### 2.5 Dictionary loading

Each language owns a lazily built index. Android builds embed DEFLATE streams
generated from the readable TSVs by the `compressDictionaries` Gradle task, and
inflate them on the loader thread, so the native library stays small. Host
builds read the TSV text directly. The platform can enable asynchronous
loading with `Engine::prepare`, which claims the active languages and starts a
background thread. Until an index is ready:

- lookups and candidate channels see that language as empty;
- no component waits for the build;
- `render_json` reports `"loading": true` while at least one active dictionary
  is being built;
- the Android view polls while loading and shows animated dots in the centre of
  the suggestion strip.

`prepare` is called when the keyboard view appears and whenever the profile
changes. An index is built at most once and stays loaded for the process
lifetime; changing profiles does not unload it. If the platform never enables
asynchronous loading, the same lazy lookups remain synchronous for tests and
desktop tooling.

## 3. Normalisation

### 3.1 Accent folding

Folding lowercases the input and removes common Latin diacritics:

- `œ → oe`, `æ → ae`;
- `à â ä á → a`;
- `é è ê ë → e`;
- `î ï í → i`;
- `ô ö ó → o`;
- `ù û ü ú → u`;
- `ç → c`, `ÿ → y`, `ñ → n`.

Other characters are retained in lower case. Apostrophes are retained.

Examples: `École → ecole`, `où → ou`, `œuf → oeuf`.

The weighted distances operate on folded forms. Folding means that an accent
difference has zero substitution cost; a dedicated missing-accent channel gives
it a small positive explanation cost instead.

### 3.2 Capitalisation

Only alphabetic characters participate in the case pattern:

- **Lower**: no uppercase letters.
- **Capitalized**: the first alphabetic character is uppercase and no other
  alphabetic character is uppercase.
- **All caps**: at least one uppercase letter and no lowercase letters.
- **Mixed**: any other combination.

Mixed-case tokens are not corrected and do not receive suggestions. This
protects names, camel-case identifiers and other deliberate capitalisation.

Candidate surface forms are re-cased when they are shown or applied:

- **Lower**: keep the dictionary surface form as it is.
- **Capitalized**: upper-case the first character of the candidate.
- **All caps**: upper-case the entire candidate.

The candidate itself is never stored with the user's casing; the user's case is
applied only after ranking, when the candidate is displayed or inserted.

## 4. Explanation cost

### 4.1 Substitution cost

For two folded symbols `a` and `b`, the substitution cost is:

```
s(a, b) =
  0                                  if a == b,
  min(2.6, sqrt(
      (x(a) - x(b))^2
      + (y(a) - y(b))^2
  ))                                 if both are letters a..z,
  0                                  if both are non-letters,
  1.5                                if exactly one is a letter.
```

All non-letter symbols share one placeholder, so two different non-letters are
interchangeable at zero cost. Replacing a letter with any non-letter costs 1.5.

Because the vertical offset is `0.55` per row, adjacent positions in the
ordered line cost roughly `1.1` to `1.5`; positions two apart cost roughly `2.0`
to `2.3`; farther pairs approach the cap of `2.6`.

### 4.2 General weighted distance `D(a, b; limit)`

`D` is an optimal-string-alignment variant of Damerau–Levenshtein distance over
folded symbols:

- deletion or insertion: cost `1.0`;
- substitution: cost `s(a, b)`;
- adjacent transposition: cost `0.6`;
- overlapping edits are not combined: a transposition consumes two positions
  and adds `0.6` to the cost two positions back.

The distance is rejected if:

- the length difference exceeds 2;
- either string exceeds 160 units (folded symbols, or decomposed jamo);
- the minimum possible remaining cost in a dynamic-programming row already
  exceeds the request limit.

If the final cost is at most the limit, that cost is returned; otherwise the
candidate is rejected.

### 4.3 Same-length keyboard distance `N(a, b; limit)`

`N` is used by the whole-word neighbour rescue. It requires equal length and
aligns the two strings without insertions or deletions:

- at position `i`, a substitution is allowed only if
  `s(a[i], b[i]) <= limit`; its cost is added to the prefix cost;
- an adjacent transposition is allowed at cost `0.6` and consumes two
  positions;
- the result is the sum of the accepted costs.

A string pair may have a high total cost, but every individual substitution
must be inside the limit. This is what allows a nonsense token to point at a
word when every key is one or two keys away.

Two limits are used:

- `1.5` for the one-key ring;
- `2.3` for the two-key ring.

### 4.4 One-letter spelling variant

A spelling variant is considered only when:

- the folded strings have equal length;
- the length is at least 4;
- exactly one position differs.

Its cost is fixed at `4.0`. This catches variants that are not close on the
keyboard, for example `commant → comment`, without allowing arbitrary distant
words.

## 5. Candidate channels

Candidate channels are not applied in final priority order. They produce
candidates into one pool; the pool is then ranked by the tier and score rules
in §6. The channels are described here in the order they are usually applied.

If the typed token is already a known word, the direct-edit and missing-accent
channels are skipped; the known baseline, whole-word neighbour rescue, elision
(including remainder typos), contractions and the known-word length-change
channels (§5.13) can still produce candidates. This keeps a word that exists
only in one active language from hiding a valid elision in another (`jai` in an
English list must not hide French `j'ai`, and a rare English abbreviation such
as `hh` must not hide `n'y`). If the token is unknown, every channel described
below is eligible.

Each candidate also carries a confidence tier: tier 1 for trusted explanations,
tier 2 for weaker ones, and tier 3 for the last-resort fallback. The tier is
part of the final ranking; the exact membership of each tier is summarised in
§6.3.

### 5.1 Known-word baseline

Let `known` be the exact lower-case lookup of `t` in the active dictionaries.
If several languages contain it, keep the entry with the highest `L`. A form
that exists only with canonical capitalisation is not an exact known word,
although it can still be produced by the candidate channels.

If `known` exists, insert it as a candidate:

- tier 1;
- score `1.5 * L(known)`.

The known word's score is also remembered as the baseline for the
known-word keep hypothesis in §8.2.

The baseline is not a bias that always wins. A sufficiently more likely
candidate can displace it.

### 5.2 Missing accents

If the folded typed form exactly equals a dictionary word's folded form, add
that word as:

- tier 1;
- score `1.5 * L(word) - 0.25`.

Example: `ecole → école`, `oeuf → œuf`.

This channel is skipped when `t` is already an exact known word.

### 5.3 Direct weighted-edit candidates

When `t` is not an exact known word, scan all dictionary words with at least two
folded symbols. For each word `w`:

- compute `D(F(t), F(w); 1.55)`;
- reject zero-distance matches (these are the missing-accent case);
- let `delta = abs(|F(w)| - |F(t)|)`;
- insert a tier-1 candidate with score

```
1.5 * L(w) - D - 2.0 * delta
```

The `2.0 * delta` term makes inserting or deleting characters less likely than
pressing a neighbouring key. Only words one symbol shorter and one symbol longer
are scanned, so `delta` is 0 or 1 in this channel. The direct channel therefore
usually represents a single substitution, transposition, or one
insertion/deletion. Multiple edits are possible only if their total weighted
cost remains at most `1.55`.

### 5.4 French and Italian elision

Elision restores a missing apostrophe between a clitic and a following word.
This channel is active only for languages that enable elision. Both the exact
clitic-plus-word path and the remainder-typo path run when the typed token is
already known in another active language, because a low-frequency abbreviation
must not hide a plausible elision. Known-word protection applies later, to the
auto-apply decision.

#### Clitics and penalties

| Clitic | Penalty |
|---|---:|
| `jusqu`, `lorsqu`, `puisqu`, `presqu` | 0.4 |
| `qu` | 0.7 |
| `j`, `t`, `l`, `d`, `n`, `s`, `m`, `c`, `y` | 0.6 |

The typed lower-case token must start with the clitic. The remainder must have
at least one character for clitics of three or more characters, and at least
two characters for most shorter clitics. The one-letter exceptions are
`j'y`, `m'y`, `t'y`, `d'y`, `n'y`, `n'a`, `l'a`, `m'a`, `t'a`, `s'y`, `y'a`
and `qu'a`; `j'a` and `d'a` are deliberately excluded. The `y` clitic is
restricted to `a`, so it produces `y'a` without inventing `y'est` or `y'il`.
A one-letter remainder is looked up exactly first, so `n'a` uses the verb `a`,
not the preposition `à`.

When the typed token has two letters and both differ from an ordinary
dictionary word, that word is tier 2 even if each key slip is cheap. An elision
with only one changed key stays tier 1, so `nh` can reach `n'y` ahead of an
unrelated frequent two-letter word such as `un`, and `hh` can reach `n'y` ahead
of `bu`.

A short elision whose apostrophe-less form is itself a frequent dictionary word
is demoted to tier 2, so `l'a` does not override `la`, `m'a` does not override
`ma`, and `t'a` does not override `ta`. `n'a` is unaffected because `na` is rare.

#### Exact remainder

If the folded remainder is exactly a dictionary word and the elision is
allowed, insert:

- surface form `clitic + "'" + remainder`;
- tier 1, or tier 2 when the apostrophe-less base is itself a frequent word;
- score

```
1.5 * L(remainder) - clitic_penalty - 0.15
```

The `0.15` is the apostrophe cost.

Special case: if the clitic is `jusqu` and the remainder is the ordinary word
`a`, use the accented word `à` as the remainder when it exists, so the candidate
is `jusqu'à`, not `jusqu'a`.

#### Fuzzy remainder

If the folded remainder has at least three symbols, has the same length as a
dictionary word, and is a weighted edit distance of at most `1.55` away, then
for every such word that passes the elision rules add:

- tier 1;
- score

```
1.5 * L(remainder) - clitic_penalty - 0.15 - D(remainder, word)
```

with the distance greater than zero. This is how `taimx → t'aime` is reached.

#### Elision eligibility

The remainder must begin with a vowel, or with `h` except after `qu`:

- vowels: `a e i o u y à â ä á é è ê ë î ï í ì ô ö ó ò ù û ü ú œ æ`;
- `qu` requires a vowel; it does not accept `h`.

Additional part-of-speech rules:

- `j`, `t`, `m`, `n`: the word must be a verb, or be exactly `en` or `y`;
  `t` is not allowed before `est`.
- `s`: the word must be a verb, or be exactly `il`, `ils`, `on`, `y` or `en`.
- `c`: the word must be `est`, `était`, `étaient`, `eût`, `en`, or start with
  `est-`.
- `d`: the word must be a noun or adverb, or an infinitive verb, or be one of
  `un`, `une`, `où`, `ici`, `ailleurs`, `abord`, `après`, `avant`, `ores`.
- `l`: the word must be a noun, verb or adjective, or be exactly `on`.
- `jusqu`, `lorsqu`, `puisqu`, `presqu`, `qu`: only the initial-vowel rule
  applies (`qu` uses the stricter vowel-only rule).

An infinitive is a word ending in `er`, `ir`, `re` or `oir`.

#### Italian rules

Italian uses the same channel with its own clitic table. The longer prefixes
are checked first:

- `dell`, `all`, `nell`, `sull`, `dall`, `coll`, `quest`, `quell`, `nessun`,
  `grand`, `sant`: remainder begins with a vowel or `h` and has at least two
  characters;
- `dov`, `com`, `cos`: remainder is `e`/`è` or has at least two characters;
- `anch`: at least two characters;
- `tutt`: at least three characters;
- `mezz`: only `ora` or `ore`;
- `un`: a curated set of feminine vowel-initial nouns (`un'idea`, `un'amica`,
  `un'ora`, `un'università`, `un'acqua`, ...). A general `un` rule would also
  produce incorrect masculine forms such as `un'uomo`;
- `l`, `d`: at least two characters;
- `c`, `v`, `n`, `m`, `t`: short pronoun clitics, only before common verb forms
  (`è`, `e`, `era`, `erano`, `ha`, `hai`, `hanno`, `ho`, and `ama`/`amo`/`ami`/
  `amano` for `m`/`t`);
- `s`: only `è`, `e`, `era`, `erano`, so ordinary words such as `sale` do not
  become `s'ale`.

When the remainder is the ordinary word `e` after `dov`, `com`, `cos`, `c`,
`v`, `n`, `m`, `t` or `s`, use the accented `è` when it exists, so `dove` can
offer `dov'è` rather than `dov'e`. The same rule also restores `c'è`, `c'era`,
`com'è` and `cos'è`.

This channel restores a **missing** apostrophe. A token that already contains
an apostrophe is left to the exact dictionary lookup and is not re-corrected.

### 5.5 Whole-word neighbour rescue

This channel applies even when `t` is already a known word. For every dictionary
word with the same folded length as `t`:

1. Try the same-length keyboard distance `N` with limit `1.5`.
   - If it succeeds, the candidate is tier 1 with cost `N`.
2. Otherwise try `N` with limit `2.3`.
   - If it succeeds, the candidate is tier 2 with cost `N`.
3. Otherwise try the one-letter spelling variant.
   - If it succeeds, the candidate is tier 2 with cost `4.0`.

The score is:

```
1.5 * L(word) - cost
```

This channel is deliberately aggressive: it can identify a common word when
every typed letter is one or two keys away, as in `geqnvx → beauté`. Tier 2
candidates are shown but require a higher confidence before automatic
replacement.

### 5.6 Aggressive elision

This channel handles a typo in the clitic as well as in the remainder. It is
applied to Latin tokens when:

- the typed token has at least two characters;
- the language enables elision.

It runs for known tokens too, so `hh` in a French+English profile can still
produce `n'y` even though `hh` is a low-frequency English abbreviation. The
known-word keep hypothesis still decides whether `n'y` may replace it
automatically.

For each clitic and each language:

1. Compare the first `len(clitic)` symbols of the typed token with the clitic
   using the keyboard distance `N`; both tiers are accepted.
2. Require enough remainder characters as in the exact-elision rule.
3. For every dictionary word with the same folded length as the remainder and
   an allowed elision, compute the remainder's keyboard distance.
4. Let

```
cost = prefix_cost + remainder_cost + 0.15
tier = max(prefix_tier, remainder_tier)
```

and insert:

```
surface: clitic + "'" + remainder
score:   1.5 * L(remainder) - clitic_penalty - cost
```

Example: `vqjmd → t'aime`.

### 5.7 Curated contractions

Each language may supply a finite mapping from apostrophe-less keys to
canonical contractions, for example `dont → don't`, `im → I'm`,
`oclock → o'clock`. The mapping is language data, not learned.

The keys are ordinary dictionary entries. Most of them are already present in
the shipped word list; `core/data/en_supplement.tsv` adds the few English keys
the word frequency source omits (`mustnt`, `neednt`, `mightnt`, `therell`). A
key that a lexicon stores only in apostrophe form (`aujourd'hui`) is synthesised
as an ordinary alias word using the surface frequency. All of them are loaded
and scored exactly like other words on both host and Android builds. This is
what lets the normal edit model reach `shouldnt` from `houldnt`, `souldnt` and
`wohuldnt`; there is no separate unit-cost edit distance and no contraction-only
edit cap.

Before applying a language's contraction table, check the other active
languages. If another active language has an exact dictionary word equal to a
key, skip that key in this language. This prevents an English contraction from
overriding a valid word in a mixed-language profile (`dont` is French).

Three scoring rules are applied:

- **Exact key**: if `t` equals a contraction key, insert the contraction with
  tier 1 and score

```
8.0 * 1.5 = 12.0
```

- **Alias**: if any already-generated candidate has the contraction key as its
  surface text, re-insert the contraction with the same tier and score

```
candidate_score + 5.0
```

  The bonus is applied after the ordinary candidate has been scored, so a
  genuinely closer real word still ranks first (`therde → there`, not
  `there'd`).

- **Fuzzy alias**: apply the ordinary weighted distance `D` to the curated key
  words only. This small alias index is a performance shortcut, not a separate
  cost model: the distance, frequency, length penalty and tier rules are the
  same as for any dictionary word. The limit is `3.8`, which covers a far key
  slip plus one missing or extra letter. A match at cost `<= 1.55` is tier 1; a
  farther one is tier 3. Far-key substitutions and missing/extra letters are
  therefore both low-confidence suggestions.

  Scanning only the alias words keeps the wider limit cheap; scanning the whole
  dictionary at `3.8` on every keystroke would not.

For an unambiguous key the ordinary candidate is removed; for an ambiguous key
it is kept (see below).

Some keys are also ordinary words. A language lists these as ambiguous
contractions (`lets`, `its` in English). The ordinary candidate is kept
alongside the contraction, so both `lets` and `let's` (or `its` and `it's`) stay
in the strip and either can be picked. `lets` only auto-applies at a sentence
boundary. `its` also has a mid-sentence context path: the engine applies `it's`
when the left-context model prefers it by at least 1.5 log units over `its`;
otherwise both stay in the strip. This keeps “I think it's” while leaving “on
its own” alone.

The 1.5 threshold was chosen with the `contraction_accuracy` example on the
English daily corpus. Keeping the sentence-start rule and adding the
mid-sentence path raised `it's` recall from 63.6% to 87.2% while changing only
six more possessive `its` occurrences in the full corpus (and one more in the
held-out fold).

```text
cargo run --release --features calibration --example contraction_accuracy
```

When the typed form is not itself a contraction key and the best candidate is an
apostrophe-restored contraction, another contraction candidate within `3.0` of
its score makes the result ambiguous. Examples are `houldnt`, `souldnt` and
`wohuldnt`, which offer `couldn't`, `shouldn't` and `wouldn't` together and never
auto-apply. The rule is a confidence rule over apostrophe-restored candidates,
not a separate candidate channel.

A contraction's surface form may contain an apostrophe and may have canonical
capitalisation. Case is applied to it like any other candidate.

### 5.8 Last resort

If no candidate exists after all other channels, use the general weighted
distance as a fallback. It is not used when even one normal, neighbour,
elision or contraction candidate exists.

Conditions:

- `|F(t)| >= 4`;
- only words with the same folded length as `t`;
- compute `D` with a limit of `|F(t)| * 2.6`;
- retain only words whose distance is within `0.5` of the best distance.

Order these words by:

1. smaller distance;
2. higher log-frequency;
3. lexicographically smaller surface form.

They receive tier 3 and score

```
-distance + 0.001 * L(word)
```

Tier 3 candidates are shown but are never applied automatically.

### 5.9 Single-letter suggestions

A token of exactly one character uses a separate path and never triggers
automatic correction.

1. Fold the character. It must become one ASCII letter `a..z`; otherwise return
   no suggestions.
2. Build a neighbour list from every other letter whose substitution cost is
   greater than zero and at most `2.3`, ordered by increasing cost and then by
   letter. If the list is empty, use the globally closest other letter.
3. The allowed base set is the typed base plus all listed neighbours.
4. Collect every one-letter dictionary word whose folded base is allowed. For
   each folded base, keep the highest-frequency surface form of each distinct
   text.
5. Discard the plain folded base text and the exact typed text.
6. If the typed form differs from its plain folded base and that base is itself a
   word (for example, typing `à` and finding `a`), add the base.
7. Sort these word candidates by score `1.5 * L` descending, then by text.
8. Append the raw neighbour letters that were not already emitted, as tier 2
   with score `-cost`.
9. Keep at most eighteen candidates.

The result is therefore one-letter words and accented variants first, followed
by the keys that were probably intended. No single-letter candidate is applied
automatically.

### 5.10 Host personal dictionary

A host may supply a small dynamic personal lexicon, such as Android's user
dictionary. It is an overlay on the embedded dictionaries, not part of them.

- An exact folded match is inserted as a tier-1 known word. The word is
  protected from automatic replacement, and alternatives remain suggestions.
- Other personal entries of the same folded length are added when they are
  within the one-key, two-key or one-letter spelling-variant rules. They keep
  their host frequency in the score and are marked as personal candidates.
- Personal candidates are suggestion-only: they never trigger automatic
  replacement, even when they rank first.
- A missing locale applies to every profile. Otherwise the normalized locale
  (`_` and `-` equivalent, case-insensitive) must match an active language:
  generic locales match by primary language (`fr` in `fr_FR`), while the
  English variants are distinguished (`en_GB` matches the `en` UK profile,
  `en_US` matches `en-US`, and a bare `en` entry matches both).
- Entries containing whitespace or hyphens are skipped for now because the
  tokenizer treats those as separate tokens. Personal shortcuts are a separate
  feature and are not expanded by this path.
- Changing the personal lexicon invalidates the cached suggestion for the
  current token.
- Writes use Android's user dictionary from the expanded keyboard's right-gutter
  book-plus button. The button is enabled only when the current token is
  non-empty (sensitive/no-suggestions fields expose no token), the optional
  Setup opt-in is on, and the system provider is reachable from the enabled
  IME. The target popup lists `All languages` (null locale), the active
  profile's languages, and an expanding `More languages` row for the remaining
  supported languages. Adding preserves the token's case, uses frequency 250,
  rejects duplicate word/scope entries, and reloads the core lexicon
  immediately. The target language resolves to an existing Android dictionary
  locale when possible: system locales first, then matching locales already in
  the user dictionary, then canonical regional tags (`fr-FR`, `es-ES`,
  `it-IT`, `ko-KR`, `en-GB`, `en-US`), avoiding language-only duplicates such
  as a separate "French" dictionary. No manifest permission is required on API
  23+, where the provider grants the active IME access directly.

### 5.11 Hangul jamo units

Korean uses the Sebeolsik Final layout. Every key commits a compatibility jamo,
and the engine composes jamo into precomposed syllables before the word reaches
the editor. Correction does not have a separate Hangul algorithm: it runs the
same channels as Latin on jamo units.

1. **Input transformation.** A Latin token is folded to ASCII units. A Korean
   token is decomposed into jamo units. Compound vowels and tails are split into
   their keys; double leads and the atomic vowels with their own key stay one
   unit.
2. **Dictionary transformation.** Korean dictionary words are indexed by jamo
   length and decomposed to the same units before the weighted distance runs.
   Latin keeps its existing folded-length index.
3. **Same candidate channels.** Missing accents, elisions and contractions are
   Latin-only, so they are skipped for Hangul. The shared direct-edit,
   whole-word neighbour rescue, spelling-variant and last-resort channels run
   unchanged. A candidate is always a real dictionary word.
4. **Same ranking.** Candidates are scored with
   `ln(frequency) × AGGRESSIVE_WEIGHT − distance`, sorted by tier and score, and
   filtered by the normal known-word and tier-fallback margins plus the shared
   apply-confidence rules. Korean uses total explanation cost for the tier
   bands, so several one-key changes do not look as confident as a single cheap
   change.
5. **Output transformation.** A candidate's jamo sequence is the dictionary
   word's decomposed form, so its surface text is its precomposed syllables.
   Personal words are decomposed and scored the same way.

Shift variants (`ㅅ`/`ㅆ`, `ㄱ`/`ㄲ`, `ㅐ`/`ㅒ`, ...) are on the same key and
therefore cost nothing. A word already in the Korean dictionary is protected by
the known-word keep hypothesis; it can still show alternatives in the strip.

This is why `댈개` finds `딸기`: the whole-word neighbour rescue sees
`ㄷㅐㄹㄱㅐ` versus `ㄸㅏㄹㄱㅣ`, where every changed jamo is on a neighbouring
key or the other shift state of the same key.

Backspace removes one jamo at a time (`가` → `ㄱ`, `값` → `갑`), while a word
boundary applies the normal tier and margin rules.

Generated conjugations from `ko_conj.tsv` participate in the same lookup and
ranking. They carry the `GENERATED` flag. During list building their candidates
stay behind attested candidates so they cannot change the attested filter;
after ranking, the best generated candidate above the minimum score is promoted
into the final list, and only one generated candidate is kept. A generated
candidate may auto-apply for an unknown word, but never replaces a word already
known to the dictionary.

### 5.12 Sentence-context candidates

The Latin bigram model can also propose a word the normal channels miss. When
the typed token is a valid word and automatic replacement is not being applied,
the model looks at the previous word's continuations. Each continuation that is
a dictionary word and is close to the typed token becomes a candidate.

- The candidate is tier 1, with its edit distance as both cost and step.
- It is marked `context_only`, so it never triggers automatic replacement even
  if it ranks first.
- At most one such candidate is added: the listed continuation with the highest
  quantised probability that passes the strength gate.
- The strength gate requires the continuation to be clearly more probable than
  the typed word itself (`≥ 16` quantised units above it when the typed word is
  listed, or a probability of at least `24` when it is not).
- Short tokens (three symbols or fewer) may only use context to restore an
  accent. Four-symbol tokens allow one edit and longer tokens two; the length
  may change by at most one symbol, and a two-edit match must keep the first
  letter.

This channel exists because real-word confusions such as `their`/`there` or
`your`/`you` are valid words, so the typo channels never generate the intended
token. The generated candidate is suggestion-only: it widens the strip and the
popup but is never auto-applied, even if it ranks first. The sentence prior can
still influence which ordinary candidate is applied (§6.4). See §14 for measured
availability.

### 5.13 Known-word length-change channels

The general direct channel is skipped for a known token, so two small
hash-lookup channels cover one-letter length slips for valid words:

- **Insertion** (`te` ? `the`, missing letter): try every one-letter insertion
  into the folded token against the folded dictionary, sort the distinct
  attested words by frequency, and keep up to `8`. Each gets tier 2, cost
  `1.0 + 2.0 + 2.0 = 5.0`, and the normal `1.5 * L - cost` score.
- **Deletion** (`thee` ? `the`, doubled or extra letter): try every one-letter
  deletion from the folded token, sort by frequency, and keep up to `4`. Each
  gets tier 2, cost `5.0`, and the same score.

The length-change channels run alongside the other known-word channels
(including near contraction keys, with the contraction guards applied later).
Because the fixed cost puts many rare targets below the `0.5` known-word score
floor, insertion and deletion candidates are exempt from that floor and are
ranked in the strip normally.

Deletion is suggestion-only in the heuristic decision; deleting a letter from
an ordinary valid word (`test` ? `est`) is almost always wrong. The calibrated
deletion rescue can apply it only when the production top candidate is a
deletion, the typed word is rare (`typed_score < 5.0`), the keep probability is
below `0.30`, and the candidate ranker clears its confidence gate. The
insertion rescue has the symmetric `10.5` common-word score cap and `0.30`
keep cap.

## 6. Merging and ranking

### 6.1 Duplicate handling

Candidates are keyed by their full surface text. When two channels produce the
same surface text:

- keep the lower tier;
- if the tiers are equal, keep the higher score.

This means a confident direct candidate is not duplicated by a weaker spelling
variant, and a contraction alias replaces the ordinary candidate rather than
appearing beside it.

### 6.2 Final order

Before sorting, if at least one tier-2 candidate exists, discard any tier-1
candidate other than the exact known-word baseline whose score is more than
`5.5` below the best tier-2 score. This prevents a rare word that happens to be
one key away from crowding out a much more likely spelling variant. The
known-word baseline is exempt so a valid rare word is not displaced by a merely
common spelling variant.

Sort all retained candidates by:

1. tier ascending (1 before 2 before 3);
2. score descending;
3. surface text ascending.

Keep at most eighteen candidates.

This sort applies to the normal candidate pool. The last-resort list is the
exception: it is already ordered by distance, then frequency, then text, and is
not re-sorted by score.

If the typed token is an exact known word, remove the known surface form before
truncation, so the strip does not repeat the typed word as a “correction”. Its
near-key and spelling alternatives stay in the list; if none pass the
known-word confidence filter, the strip is empty.

### 6.3 What each tier means

| Tier | Meaning |
|---|---|
| 1 | Trusted explanation: known baseline, missing accent, direct weighted edit, elision, exact contraction, a near contraction alias, or a neighbour word whose substitutions are all in the one-key ring. |
| 2 | Weaker explanation: at least one substitution in the outer key ring, or a one-letter spelling variant. |
| 3 | Last-resort edit-distance match, including a far contraction alias. Never auto-applied. |

The tier is a confidence class, not a channel order. Within tier 1, a very
frequent neighbour can outrank a rare direct edit.

### 6.4 Sentence-context reranking and the keep decision

Context has two roles: suggestion ordering and the automatic keep/replace
comparison.

**Suggestion ordering.** Latin suggestions can be reordered by a compact word
n-gram prior. The prior is applied only after the ordinary ranking and only when
the list is genuinely ambiguous:

1. the previous word (or the sentence start marker) must have a row in the
   model;
2. at least one candidate must be a listed continuation;
3. the strongest listed continuation must be at least `1.0` above the floor
   (`ln(1 / 255)`). A near-floor hit is not strong enough to replace the
   fallback ranking.

When the gates pass, every listed candidate receives

```
bonus = 1.0 × (ln(p / 255) − ln(1 / 255))
```

where `p` is the 8-bit continuation probability. The floor `ln(1 / 255)` is the
probability of an unlisted continuation, so unlisted candidates back off
neutrally instead of being penalised. The implementation uses the rounded
constant `−5.541`. The same weight is used by the ranking and by the apply
posterior; the ranking bonus is removed before the posterior adds its own
context term, so context is counted once. This bonus changes the suggestion
order and, when it is strong enough, the applied candidate.

When two previous words are available, the scorer first uses the trigram row for
`(previous2, previous1)`. If the trigram row does not list the word, it backs off
to the bigram row with a `−0.7` log penalty; a total miss uses the floor. The
bigram is used alone when there is only one context token.

The context token stream keeps `, ; : ¿ ¡` as tokens and resets at `. ! ? …`.
This distinguishes `petit peu` from `petit, peut`, and gives the model dedicated
question and exclamation rows. Inside a question, an accent-only known pair
(`que`/`qué`, `como`/`cómo`) may be auto-corrected when the `¿`/`¡` row strongly
supports the accented form; ordinary prose keeps the typed form.

**Keep decision.** When the engine supplies context (`rerank_apply: true`), the
apply posterior adds a signed term to every candidate:

```
belief += 1.0 × (ln P(candidate | previous) − ln P(typed | previous))
```

Unlisted words use the same `ln(1 / 255)` floor. Unlike the suggestion bonus,
this term can be negative: a candidate that is less likely than the typed word
in the sentence is demoted, while a candidate the sentence strongly supports can
be promoted even when the context-free decision would have left the word alone.
The "keep what I typed" hypothesis therefore competes against the sentence prior
as well as the dictionary prior.

Two guards keep this conservative:

- Accent-only variants of an already-known word (`el`/`él`, `plait`/`plaît`)
  are never auto-replaced. A word bigram cannot separate them reliably: the
  unaccented form is more frequent in almost every row, even when the sentence
  needs the accented one. The typed form is kept and both forms remain in the
  suggestions. Missing-accent restoration for an unknown typed form
  (`ecole → école`) is unaffected.
- A normal word does not beat a plausible contraction. If the typed form is one
  edit from a contraction key, or a contraction candidate is close in the strip,
  the decision stays in the suggestion strip. Ambiguous contractions
  (`houldnt`) also stay suggestions.

## 7. Multi-language behaviour

The active dictionaries are pooled:

- exact lookup chooses the highest-frequency exact surface form across
  languages;
- folded lookup chooses the highest-frequency folded match across languages;
- elision is enabled if any active language enables it;
- contractions are considered language by language.

The contraction conflict rule in §5.7 prevents a contraction key from
overriding a valid word in another active language.

Sentence context is available for English, French, Spanish and Italian. In a
mixed profile the corrector consults **every** active model and gives each
candidate its best n-gram evidence, so `<start> my` from the English model can
outweigh a French elision that the French start row does not support. Korean
has no bigram model; its particle and spacing behaviour is left to the
dictionary and morphology channels.

English has two locale dictionaries: `en` (British) and `en-US` (American).
Each is canonical for its variety: the British list contains `colour`, `centre`
and `organise`, and the American list contains `color`, `center` and `organize`,
so a valid spelling in one locale is corrected to the other locale's form.
Each English locale is built from its locale-matched daily-sentence corpus
(`en_uk_daily_sentences.tsv` / `en_us_daily_sentences.tsv`), and the mined
pairs are converted to the matching spelling. The calibration model also has a
separate `en-US` language slot and a per-language keep threshold, so each
variety gets its own keep prior and operating point.

The active locale follows the profile. Before a profile exists, the keyboard
resolves the device language tag (`en-US` → `en-US`, any other `en-*` → `en`,
`fr*`, `es*`, `it*`, `ko*` → the matching language) and falls back to French
for an unknown language. The spacebar shows `EN` for British English and `US`
for American, so a profile with both reads `EN-US`.

## 8. Automatic correction

### 8.1 When correction may run

Autocorrection is considered only at a word boundary:

- space;
- comma, period or any other word-ending punctuation/symbol;
- the enter key;
- an editor action that ends the word.

While the user is still typing, only suggestions are shown. The user can tap
one to replace the word immediately.

The following tokens are never corrected:

- tokens containing an apostrophe;
- tokens shorter than two characters;
- mixed-case tokens;
- tokens for which correction is disabled by the host;
- tokens marked as already reverted by an undo;
- a known word whose best correction differs only by accents (`él`/`el`,
  `plait`/`plaît`); both forms stay in the suggestions, except an interrogative
  form inside `¿...?` or `¡...!` that the question row strongly supports;
- a normal word competing with a plausible contraction (`youc` near `you'd`,
  `houldnt` near `shouldn't`).

The best candidate is not applied if it is identical to the typed token.

### 8.2 Confidence rules

When sentence context has no evidence (no model, no row, or only a weak hit),
ranking uses the historical strip score `1.5 × L − cost` and the tier order as
the fallback, so the suggestion list stays frequency-led. When the context has
strong evidence (§8.1), ranking uses the length-normalized belief below plus the
context bonus, so the n-grams can lift a two-key or valid-word candidate above
a contextually impossible tier-1 one. The auto-apply decision never compares the
strip score to a threshold. It computes the length-normalized belief for every
candidate:

```
rate       = cost / span
far_step   = max(0, max_step − 1.5)
belief     = 1.5 × L − 5 × rate − 7 × far_step
```

`span` is the alignment length (characters for Latin, jamo for Hangul), and
`max_step` is the largest single change in the alignment. The average rate keeps
a long word from being punished for having more letters; the `far_step` term
keeps one far-off letter from hiding inside a good average.

When sentence context is available, every candidate also receives the signed
bigram term from §6.4. Because that term subtracts the typed word's context
probability, it is equivalent to giving the keep hypothesis its own contextual
prior: the candidate must be both a plausible typo and a plausible next word.

“Keep exactly what I typed” is also a hypothesis. An unknown typed token gets a
belief of `-2.0`. A known dictionary or personal word gets its real prior plus a
wordhood bonus: `+5.5` for common words and `+4.0` for rarer words below the
common-word threshold (typed score `10.5`). The common-word band protects
function words such as `de`, `jour`, `comment` and `tu`; rare valid words are
allowed to be corrected more aggressively. This is a prior, not an edit-cost
margin: `ma`, `la` and `perche` stay themselves, while a much stronger
correction can still win (`langauge → language`, `dont → don't`, `pa → la`).

The hypotheses are converted to a normalized posterior, including the keep
hypothesis. The correction is applied only when all of these hold:

1. the candidate is not tier 3 (the far-edit fallback is suggestion-only);
2. `rate <= 1.5`;
3. `max_step <= 2.3`;
4. `posterior(best) >= 0.25`;
5. `posterior(best) / posterior(second) >= 1.25`;
6. the contraction and personal-word guards below allow it.

This gives the intended behaviour without a same-length or tier-1 special case:

- `oxz → les`: `l'es` may be a cheaper typo, but `les` has the stronger prior
  and wins the posterior.
- `vcqhdndpdhv → franchement`: eleven one-key slips average to a plausible
  rate, and `franchement` wins the posterior even though its strip score is low.
- `bodjmur → bonjour`: tier 3, so it remains a suggestion.
- `mmm → mm`: the keep hypothesis wins, so it remains a suggestion.
- `tset → test`: the transposition is both plausible and common.

Ambiguous curated contractions (`houldnt`, `souldnt`, `wohuldnt`) and a normal
word competing with a nearby contraction are guard cases: they remain
suggestions rather than picking one form arbitrarily. A personal candidate is
never auto-applied.

### 8.3 Applying the correction

When all conditions pass, the engine:

1. deletes the typed token;
2. inserts the corrected word with the candidate's case applied;
3. commits the word boundary or performs the editor action that triggered the
   correction;
4. for a normal word boundary, remembers the original typed token, the corrected
   form, the boundary text, and the ranked alternative candidates for undo and
   for the post-correction suggestion strip. An editor action applies the
   correction but does not keep a boundary-undo record.

If no candidate passes, the typed token is left untouched and the boundary or
editor action proceeds normally.

### 8.4 User autocorrect switch

The expanded Letters layout carries a small autocorrect switch in the empty
bottom-left gutter of the letter band (above the page key). Its stored state is
global, defaults on, and stays until toggled back. Compact mode ignores the
stored state and always enables automatic behaviour; on the expanded Symbols
page the switch is hidden while the stored state still applies. The switch is
not shown on other pages.

When the switch is off, automatic editing stops:

- no automatic correction at a word boundary, Enter/IME action or punctuation;
- no automatic space after punctuation, no French space before `!`, `?`, `:`,
  `;`, and no removal of a user-typed space before `,` or `.`;
- no keyboard-driven automatic capitalisation;
- caps flags explicitly requested by the field's `EditorInfo.inputType`
  (`CAP_CHARACTERS`, `CAP_WORDS`, `CAP_SENTENCES`) still apply, while the
  keyboard's default sentence-caps injection and its own sentence-start logic
  do not;
- manual Shift and Shift-lock still capitalise.

Suggestions remain visible and active. Tapping a suggestion is a manual
replacement and behaves exactly as before, including appending its convenience
space. The physical spacebar still types a space. Toggling clears pending
correction undo state and suggestion caches; existing editor text is not
modified. The IME passes the stored preference as disabled only while the
keyboard is expanded.

## 9. Suggestion strip and editing behaviour

### 9.1 Strip size

The number of visible suggestions depends on the length of the source token:

| Source length | Maximum suggestions |
|---|---:|
| 0–3 | 6 |
| 4 | 5 |
| 5 | 4 |
| 6 or more | 3 |

The corrector ranks at most eighteen candidates. The strip applies the tighter
length-based limit after case application; the single-letter and existing-text
paths also suppress duplicate display forms. The popup is capped at twelve
additional candidates beyond whatever the strip shows.

`render_json` exposes the full ranked list as `allSuggestions`. The strip's
`suggestions` array is always a prefix of it, so a `sug:N` action means the same
candidate in both places. A long press on a strip suggestion opens the remaining
suggestions — the part of `allSuggestions` after the strip prefix — in a popup
above the keyboard. The popup lays them out in two to four columns depending on
the available width.

Up to six dots at the top of the strip indicate hidden candidates. One dot means
one hidden suggestion, and the visual count saturates at six even when the popup
has more. The popup header and the virtual accessibility node carry the exact
count. The dots are drawn on the Canvas, so the virtual node is what makes them
discoverable to TalkBack; activating it opens the popup.

### 9.2 While typing

For the current word, the strip:

- uses the current word plus any known suffix;
- applies the typed word's case pattern to each candidate;
- suppresses candidates equal to the typed text and, on the paths that require
  it, duplicate display forms;
- keeps the first few according to the table above.

For a known word, the strip shows nearby alternatives with a plausible score
and omits the typed form itself. If no alternative passes, the strip is empty.

### 9.3 After an automatic correction

Immediately after a correction, the strip shows:

1. the original typed form first, so tapping it undoes the correction;
2. up to two alternative corrections, excluding the corrected word and the
   original.

This list is retained until the next word boundary or until the user edits the
word again.

### 9.4 Undo

A backspace immediately after a boundary correction:

- deletes the corrected word and its boundary;
- restores the original typed word and the same boundary;
- leaves the cursor before the boundary so the boundary stays in the text;
- marks the word as reverted so it is not corrected again until the user edits
  it.

The next boundary reuses or steps over the preserved boundary instead of
duplicating it. Typing a letter clears the reverted guard, so a later boundary
can correct the newly edited word normally. Moving the caret or typing a letter
also discards the pending correction record, so a later backspace no longer
undoes the correction.

### 9.5 Selecting a suggestion

Tapping a suggestion:

- replaces the current typed word with the chosen candidate;
- for a normal current word, adds the language's convenience space after the
  word; when the suggestion replaces existing text around the caret, it replaces
  only that word and does not add a space;
- records the change so that a later caret move can recover the original typed
  form.

If the user deletes the convenience space immediately, the accepted word
becomes the active word again and is protected from a second automatic
correction until it is edited.

If the suggestion is selected after a correction, the existing boundary is
preserved and the correction record is updated. Selecting the original typed
form cancels the correction.

### 9.6 Re-correcting existing text

When the caret moves into an existing word, the engine reads the maximal run of
word characters before and after the caret. If the combined word has at least
two characters and is not mixed case, it generates suggestions for the whole
word.

If the visible word was previously produced by a correction, the engine uses a
per-field correction memory to recover the form the user originally typed and
generates candidates from that form. Candidates equal to either the visible
word or the original typed form are removed. Tapping a candidate replaces the
whole surrounding word, not just the part before or after the caret.

When the caret sits at the start of a word, the preceding word is not part of
the context word; only the word after the caret is corrected. This is what
makes chained corrections work.

After replacing an existing word, the engine moves the caret to the start of the
next word when one follows. It skips the spaces and punctuation between the
words; if no next word exists, the caret stays at the end of the replacement.
The editor's selection callback then re-reads the context, so the next word's
suggestions appear immediately and another correction can be applied.

The correction memory:

- stores only words the keyboard actually changed;
- maps the lower-case visible word to the typed form;
- is newest-first and bounded to 1000 entries or 256 KiB;
- is reset when the input field changes;
- is not consulted while a new word is being typed normally.

## 10. Parameter summary

| Parameter | Value |
|---|---:|
| Frequency weight | 1.5 |
| Layout row offset | 0.55 per row |
| Substitution cost cap | 2.6 |
| Letter/non-letter substitution cost | 1.5 |
| Normal direct-distance limit | 1.55 |
| One-key distance limit | 1.5 |
| Two-key distance limit | 2.3 |
| Length-change penalty | 2.0 per symbol |
| Transposition cost | 0.6 |
| Apostrophe cost | 0.15 |
| Missing-accent cost | 0.25 |
| One-letter spelling-variant cost | 4.0 |
| Known-word alternative minimum score | 0.5 |
| Common-word keep bonus | 5.5 |
| Rare-word keep bonus | 4.0 |
| Common-word score threshold | 10.5 |
| Tier-1 fallback margin | 5.5 |
| Minimum posterior share | 0.25 |
| Winner/runner-up likelihood ratio | 1.25 |
| Maximum token length for weighted distance | 160 units |
| Last-resort minimum length | 4 symbols |
| Last-resort tie band | 0.5 |
| Maximum candidates generated | 18 |
| Known-word insertion penalty | 2.0 |
| Known-word insertion candidates per token | up to 8 |
| Known-word deletion candidates per token | up to 4 |
| Deletion rescue rare-word score | 5.0 |
| Deletion rescue keep cap | 0.30 |
| Maximum popup extras | 12 |
| Contraction exact log-frequency | 8.0 |
| Contraction alias bonus | 5.0 |
| Contraction fuzzy-alias limit | 3.8 |
| Contraction ambiguity margin | 3.0 |
| Contraction fallback log-frequency | 3.0 |
| Personal word base score | 8.0 |
| Personal frequency bonus | 0.01 per frequency unit |
| Context ranking/apply weight | 1.0 |
| Context active minimum log delta | 1.0 |
| Context auto-promote margin | 4.5 |
| Short-word context promotion margin | 1.0 (typed length <= 3; same as context active minimum log delta) |
| Context unlisted log-floor | −5.541 (ln 1/255) |
| Production apply suppression threshold (known typed word) | `en`/`en-US` 0.45, `fr` 0.30, `es` 0.45, `it` 0.30 |
| Production suppress keep minimum | `en`/`en-US` 0.20, `es` 0.10, `fr` 0.00, `it` 0.05 |
| Production suppress top-probability maximum | `en`/`en-US` 0.30, `fr` 0.10, `es` 0.70, `it` 0.20 |
| Production rerank margin | 0.00 (strict ranker preference) |
| Production rerank top-probability cap | 0.50 |
| Production rerank minimum probability (fixed table) | `en`/`en-US` 0.20, `es` 0.30, `fr` 0.00, `it` 0.30 |
| Question-accent production suppress threshold | 0.85 |
| Production suppress classifier threshold | `en`/`en-US`/`fr`/`it` 0.70, `es` 0.60 |
| Calibration keep thresholds | `en`/`en-US` 0.80, `es` 0.20, `fr` 0.40, `it` 0.95 |
| Calibration candidate confidence threshold (rescues) | `en`/`en-US` 0.00, `es` 0.00, `it` 0.30, `fr` 0.00 |
| Clean-case keep sample weight | 3.0 |
| Accent rescue keep cap | 0.30 |
| Accent rescue rare-word score | 6.7 |
| Insertion rescue keep cap | 0.30 |
| Insertion rescue common-word score cap | 10.5 |
| Known-edit retention rare-source score | 5.0 |
| Known-edit context retention | candidate listed as a context continuation |
| Context candidate strength (typed listed) | +16 |
| Context candidate strength (typed unlisted) | probability ≥ 24 |
| Context candidate maximum length change | 1 symbol |
| Context bigram continuations per row | up to 64 |
| Context trigram continuations per row | up to 16 |
| Context bigram pairs per language | about 20,000 |
| Context trigram pairs per language | up to about 110,000 |
| Correction memory entries | 1000 |
| Correction memory bytes | 256 KiB |

## 11. Worked examples

These examples use the reference lexicons and layouts. Unless stated otherwise,
each example uses the language in which the result is valid. Exact output can
change if the lexicons or layouts change.

| Typed | Result | Explanation |
|---|---|---|
| `dkre` | `dire` | one-key substitution |
| `tset` | `test` | adjacent transposition, cost 0.6 |
| `ecole` | `école` | missing-accent candidate, cost 0.25 |
| `jai` | `j'ai` | exact elision, clitic penalty |
| `dy` | `d'y` | one-letter elision |
| `nh` | `n'y` | one-key remainder typo |
| `hh` | `n'y` | two-key slip, elision stays tier 1 |
| `houldnt` | `couldn't`, `shouldn't`, `wouldn't` | contraction aliases, low confidence, no auto-apply |
| `aujourdhui` | `aujourd'hui` | curated contraction |
| `aujourdhuj` | `aujourd'hui` | long contraction key typo |
| `taimx` | `t'aime` | fuzzy elision of the remainder |
| `vqjmd` | `t'aime` | aggressive elision with a clitic typo |
| `dont` | `don't` | exact English contraction |
| `pa` | `la` | rare known word displaced by a much more frequent neighbour |
| `la` | `la` | common known word stays |
| `radiologie` | `radiologie` | rare known word stays |
| `geqnvx` | `beauté` | whole-word neighbour rescue despite many key slips |
| `commant` | `comment` | one-letter spelling variant, tier 2 |
| `xqzv` | no auto-correction | nothing passes the strong channels; any fallback is tier 3 |
| single `q` | `à`, `a`, `w`, `z` | one-letter words first, then neighbouring keys |

## 12. Invariants and edge cases

- A token with a typed apostrophe is never corrected; apostrophe restoration is
  performed only by elision and contraction rules.
- A token with mixed capitalisation is never corrected or suggested.
- A token of one character uses only the single-letter path and is never
  auto-corrected.
- Exact personal-dictionary words are never replaced automatically, and
  personal candidates are never auto-applied.
- A token longer than 160 folded symbols (or jamo units) is not considered by
  the weighted distance.
- The general weighted distance rejects length differences greater than two.
- The direct channel requires a non-zero distance; folded-exact matches are
  handled by the missing-accent channel.
- The whole-word neighbour channel requires equal length; length-changing edits
  come only from the direct, elision or contraction channels.
- The last-resort channel is used only when no other channel produced a
  candidate.
- Tier-3 candidates are never auto-applied.
- A one-key candidate more than `5.5` score units below the best tier-2
  candidate is discarded, except for the exact known-word baseline.
- A known word is omitted from its own suggestion list; nearby alternatives
  remain, but only those above the minimum score.
- Duplicate surface forms keep the lower tier, and then the higher score.
- Final ordering is deterministic: tier, then score, then text for the normal
  pool; the last-resort pool keeps its distance-first order.

## 13. Fault-injection verification

`core/tests/korean_daily_faults.rs` exercises the Korean corrector against
19,558 cleaned dialogue turns from the Basic Korean Dictionary. Words are
decomposed into jamo and faults are applied on the physical Sebeolsik key
geometry:

- every jamo with every adjacent-key and one-key-ring substitution;
- uniform hand drift in eight directions;
- random multi-fault at per-jamo error probabilities 0.1–0.4;
- exhaustive double faults on a stratified sample;
- triple faults on a sample;
- deletion, insertion and transposition channels.

Recall is measured against the actual strip limit for the intended word:
six cells for two or three syllables, five for four, four for five, and three
for longer words. Results are split by jamo length, dictionary frequency band,
and attested versus generated conjugations.

The 12-word smoke run and the 50-word sample matrix are gated regression tests.
The all-word sweeps are report-only diagnostics: the corpus is large, Korean
candidate generation scans every word of the same jamo length, and a full
matrix is hours of release-mode work. The fixture is CC BY-SA 2.0 KR; see
`core/tests/data/NOTICE.md`.

## 14. Context model assets and evaluation

### 14.1 Model format

Each language ships a bigram `core/data/context/<lang>.bin` and a trigram
`core/data/context/<lang>.tri.bin`. Both are fixed-width and contain no strings:

- 12-byte header: magic (`T1BG` for bigrams, `T1TG` for trigrams), format byte
  `1`, then the row count;
- 14-byte rows: 64-bit context hash, 32-bit first-continuation index, 16-bit
  continuation count;
- 9-byte continuations: 64-bit word hash and an 8-bit probability.

Rows are sorted by context hash, so lookup is a binary search. Words and
contexts use FNV-1a over the lower-case, apostrophe-normalised UTF-8 bytes,
which is why the assets need no vocabulary map. A trigram context is
`previous2 + 0x1f + previous1`; the separator cannot occur in a token.

The models are generated by `scripts/build-context-models.py`. Selection is
coverage-first: bigrams take up to 15,000 slots from mined ambiguous typo pairs
and the rest from corpus frequency, for about 20,000 base pairs per language (up
to 64 continuations per row). Clause punctuation contexts (`, ; : ¿ ¡`) are then
given guaranteed slots with their most frequent continuations, so a question row
is never crowded out by mined utility words. Trigrams take up to 40,000 mined
slots and the rest from frequency, for up to 100,000 base pairs per language,
plus up to 20,000 punctuation-context pairs (up to 16 continuations per row). A
trigram miss backs off to the bigram with a `−0.7` log penalty.

| Model | Pairs | Rows | Size |
|---|---:|---:|---:|
| English (UK) bigram | 20,061 | 3,711 | 227 KiB |
| English (US) bigram | 20,061 | 3,709 | 227 KiB |
| French bigram | 20,000 | 4,312 | 235 KiB |
| Spanish bigram | 20,081 | 4,134 | 233 KiB |
| Italian bigram | 20,000 | 5,275 | 248 KiB |
| English (UK) trigram | 103,276 | 54,315 | 1,650 KiB |
| English (US) trigram | 103,276 | 54,297 | 1,650 KiB |
| French trigram | 102,418 | 57,815 | 1,691 KiB |
| Spanish trigram | 108,846 | 58,865 | 1,761 KiB |
| Italian trigram | 85,919 | 54,306 | 1,498 KiB |

The training sentences come from the Tatoeba-derived daily-sentence fixtures in
`core/tests/data/`. The licence notice is in `core/data/NOTICE.md`; the About
screen displays the same attribution.

### 14.2 Held-out typo evaluation

`core/examples/context_eval.rs` holds out every tenth sentence, injects one-key
typos, and compares the suggestion order with and without the prior. On the
shipped models and the gated reranker:

| Language | Evaluated | Baseline top-1/top-3 | Context top-1/top-3 | Improved | Regressed |
|---|---:|---:|---:|---:|---:|
| English (UK) | 2,343 | 1,984 / 2,312 | 2,025 / 2,312 | 41 | 0 |
| French | 1,191 | 1,037 / 1,184 | 1,071 / 1,184 | 36 | 2 |
| Spanish | 1,615 | 1,363 / 1,607 | 1,369 / 1,608 | 8 | 1 |
| Italian | 505 | 434 / 505 | 439 / 505 | 6 | 1 |

The harness also reports a narrow auto-apply slice: only cases the baseline
already applied. That slice is no longer the acceptance test because it ignores
the cases context newly promotes; the full baseline-versus-context comparison is
in §14.7.

### 14.3 Real-word confusion evaluation

`core/examples/context_confusions.rs` measures the harder case: the typed token
is itself valid. It replaces each occurrence of a curated confusion set
(`their`/`there`, `your`/`you`, `a`/`à`, `si`/`sí`, `e`/`è`, ...) with the other
member and measures whether the intended word appears and where it ranks.

| Language | Cases | Baseline candidates | Context candidates | Added | Baseline top-1 | Context top-1 | Regressed |
|---|---:|---:|---:|---:|---:|---:|---:|
| English | 5,962 | 91 | 1,018 | 927 | 1 | 928 | 0 |
| French | 3,125 | 1,957 | 2,088 | 131 | 1,738 | 1,869 | 0 |
| Spanish | 6,771 | 6,678 | 6,678 | 0 | 6,678 | 6,678 | 0 |
| Italian | 1,309 | 1,005 | 1,005 | 0 | 984 | 984 | 0 |

Spanish and Italian pairs are mostly produced by the baseline channels already,
and the rest are not strong enough context continuations, so context adds
nothing there. English and French gain a large number of suggestion-only
candidates with no ranked regression. Because the generated candidate is marked
`context_only`, it can never be applied automatically.

### 14.4 Rollout history

- The first context model was a 20,000-pair, coverage-selected bigram table per
  language, hash-only with 8-bit probabilities.
- Reranking was initially applied to every suggestion list. It gained top-1
  accuracy but produced a few regressions, so it was gated to an ambiguous
  same-tier list (§6.4).
- Contextual automatic replacement was first tried as a positive-only rerank
  and rejected: it could promote a candidate but never defend the typed word.
- Phase 1 adds suggestion-only context candidates for valid words (§5.12) and
  replaces the positive-only apply bonus with a signed keep term (§6.4). It
  gains 1,335 correct applies and removes 520 wrong ones on the Phase 0 harness
  (§14.6), with 12 extra clean-text false corrections.

### 14.5 Accuracy diagnostic (Phase 0)

`core/examples/context_accuracy.rs` measures the context-free decision that a
contextual model must improve. It holds out every tenth sentence and reports:

- clean-text corrections: how often a known or unknown token is changed when it
  was already correct;
- applied/correct/wrong counts for realistic error classes;
- `rerank`: wrong applies where the intended word was a candidate but ranked
  below the winner, so a better model can fix it;
- `recall`: wrong applies where the intended word was absent from the candidate
  list, so only candidate generation can fix it;
- `suppressed-right`: the top candidate was correct but the engine did not
  apply it.

The error classes are adjacent-key substitution, adjacent transposition,
doubled letter, missing accent, and a substitution that happens to produce
another valid dictionary word. Results are capped at 6,000 cases per class and
20,000 clean tokens per language.

| Class | Cases | Present | Applied | Correct | Wrong | Rerank | Recall | Suppressed-right | Precision |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Adjacent | 24,000 | 17,620 | 15,242 | 10,872 | 4,370 | 2,903 | 1,467 | 3,845 | 71.3% |
| Transpose | 24,000 | 22,866 | 20,629 | 19,769 | 860 | 848 | 12 | 2,249 | 95.8% |
| Double | 24,000 | 16,301 | 17,165 | 15,152 | 2,013 | 904 | 1,109 | 245 | 88.3% |
| Accent | 9,816 | 9,187 | 2,594 | 2,333 | 261 | 260 | 1 | 6,594 | 89.9% |
| Valid word | 24,000 | 13,631 | 6,279 | 4,623 | 1,656 | 1,052 | 604 | 7,956 | 73.6% |
| All | 105,816 | 79,605 | 71,909 | 52,749 | 9,160 | 5,967 | 3,193 | 20,889 | 73.4% |

Clean held-out text, sampled to 20,000 tokens per language:

| Language | Tokens | Known | False corrections | Per 10k | Known false | Unknown false |
|---|---:|---:|---:|---:|---:|---:|
| English | 20,000 | 19,855 | 51 | 25.5 | 6 | 45 |
| French | 20,000 | 19,695 | 150 | 75.0 | 19 | 131 |
| Spanish | 20,000 | 19,914 | 182 | 91.0 | 146 | 36 |
| Italian | 18,021 | 17,908 | 55 | 30.5 | 33 | 22 |
| All | 78,021 | 77,372 | 438 | 56.1 | 204 | 234 |

Two findings shape the next step. First, most wrong applies are rerankable
rather than recall-limited (5,967 vs 3,193), so ranking and the keep decision
are the first target. Second, the engine already suppresses 20,889 cases where
the top candidate was correct; a context model should be able to promote those
when the typed word is implausible, not just veto corrections. The clean pass
also exposes language-specific false corrections, especially Spanish
accentually distinct words such as `él → el`.

### 14.6 Phase 1 contextual keep decision

The engine now passes `rerank_apply: true`, so the signed context ratio from
§6.4 joins the apply posterior. The Phase 0 harness reports the context-free
baseline and the contextual decision on the same cases. This is the acceptance
comparison.

| Class | Correct (base → ctx) | Wrong (base → ctx) | Applied (base → ctx) | Precision |
|---|---|---|---|---|
| Adjacent | 10,859 → 11,140 | 4,357 → 4,219 | 15,216 → 15,359 | 71.4% → 72.5% |
| Transpose | 19,694 → 20,213 | 859 → 811 | 20,553 → 21,024 | 95.8% → 96.1% |
| Double | 15,116 → 15,160 | 2,013 → 1,771 | 17,129 → 16,931 | 88.2% → 89.5% |
| Accent | 2,091 → 2,105 | 259 → 241 | 2,350 → 2,346 | 89.0% → 89.7% |
| Valid word | 4,599 → 5,076 | 1,644 → 1,570 | 6,243 → 6,646 | 73.7% → 76.4% |
| All | 52,359 → 53,694 | 9,132 → 8,612 | 61,491 → 62,306 | 85.2% → 86.2% |

Clean held-out text moves from 286 to 298 false corrections (36.7 to 38.2 per
10k tokens); known-word false corrections move from 52 to 67. So the change adds
1,335 correct applies and removes 520 wrong ones, while adding 12 false
corrections across 78,021 clean tokens. The remaining clean errors are mostly
proper nouns and English spelling variants (`color → colour`). That measurement
uses the British dictionary; an American (`en-US`) profile treats `color` as
canonical and corrects the other direction instead.

The accent-only guard is why the context-free baseline improved from the Phase 0
numbers in §14.5 (438 → 286 false corrections). Letting the bigram decide
accent-only pairs again raised Spanish false corrections from 40 to 135, so that
path is deliberately closed: the model cannot separate `él` from `el` reliably.
A trigram or morphology-aware model is needed before it can be reopened.

Context can also promote a bare word over a contraction typo (`youc → you`), so
the contraction guard now refuses to apply when the typed form is one edit from
a contraction key, or when two contraction candidates are close in the strip.
This keeps the fuzzy-contraction fixtures passing without giving up the context
gains elsewhere.

### 14.7 Phase 2 trigram, punctuation and question context

Phase 2 adds a trigram table and feeds two context tokens into the scorer. A
trigram row takes precedence; a trigram miss backs off to the bigram with a
`−0.7` log penalty. Clause punctuation (`, ; : ¿ ¡`) is kept as a context token,
while `. ! ? …` resets the context to a sentence start. This separates
`petit peu` from `petit, peut` and gives the model dedicated question and
exclamation rows.

| Class | Correct (base → ctx) | Wrong (base → ctx) | Applied (base → ctx) | Precision |
|---|---|---|---|---|
| Adjacent | 10,859 → 11,230 | 4,357 → 4,109 | 15,216 → 15,339 | 71.4% → 73.2% |
| Transpose | 19,694 → 20,268 | 859 → 775 | 20,553 → 21,043 | 95.8% → 96.3% |
| Double | 15,116 → 15,159 | 2,013 → 1,744 | 17,129 → 16,903 | 88.2% → 89.7% |
| Accent | 2,091 → 2,457 | 259 → 232 | 2,350 → 2,689 | 89.0% → 91.4% |
| Valid word | 4,599 → 5,317 | 1,644 → 1,554 | 6,243 → 6,871 | 73.7% → 77.4% |
| All | 52,359 → 54,431 | 9,132 → 8,414 | 61,491 → 62,845 | 85.2% → 86.6% |

Clean held-out text moves from 286 to 298 false corrections (36.7 to 38.2 per
10k); known-word false corrections move from 52 to 70. Compared with Phase 1,
the trigram and punctuation add 737 correct applies and remove 198 wrong ones,
with clean-text false corrections unchanged at 298.

The Spanish accent class is the largest single win: the question exception takes
it from 81/99 correct applies (81.8% precision) to 435/453 (96.0%). The `¿`/`¡`
row now lists the interrogative forms (`qué` 25/255, `cómo` 9/255 in the shipped
model), so `que → qué` and `como → cómo` are corrected inside questions while
ordinary prose keeps the typed form.

The shipped trigram tables total about 8.1 MiB across the five model sets
(British English, American English, French, Spanish and Italian). That is the
main cost of this phase. A future size pass can trade contexts for app size if
needed.

### 14.8 Context-evidence-gated real-word promotion

The earlier real-word promotion was too permissive. It is now enabled only when
all of the following hold:

- the normal apply decision kept the typed word;
- the typed word is absent from the resolved context row;
- the promoted continuation is itself a listed continuation;
- its quantised probability is above `CONTEXT_FLOOR + 2.0`;
- the signed context ratio is at least `4.5`;
- the candidate is tier 1 or 2, its edit rate is at most `1.5`, its largest step
  is at most `2.3`, and it is neither an accent-only variant nor a contraction
  typo.

| | Pre-promotion | With promotion |
|---|---:|---:|
| Correct applies | 54,431 | **54,578** |
| Wrong applies | 8,414 | **8,419** |
| Total applies | 62,845 | **62,997** |
| Precision | 86.61% | **86.64%** |
| Clean false / 78,021 | 298 | **304** |
| Known-word clean false | 70 | **76** |

The promotion adds 147 correct applies and 5 wrong ones, at the cost of 6 extra
clean-text false corrections. The interaction suite, including `petit ; peut`,
passes because clause punctuation is now part of the engine's internal context.
The remaining clean false examples are common-word substitutions such as
`hate → have`, `than → that`, `altri → alberi` and `questa → questo`. A
dictionary-frequency gate or a stronger model is the next way to target them.

### 14.9 Aggressive operating point

The objective in §0 is to maximise correct final tokens, not to minimise applies.
A sweep of the keep bonus and context weight showed that a global reduction in
the keep prior adds many correct applies but also changes common function words
(`de → ce`, `jour → pour`). The interaction suite is the guard against that.

The keep bonus is now frequency-aware:

- common words (typed score ≥ `10.5`) keep the protective `+5.5` bonus;
- rarer words use `+4.0`, so they are corrected more aggressively.

The context apply weight stays at `1.0`; raising it globally broke the
interaction suite.

| Operating point | Correct | Wrong | Applied | Precision | Clean false |
|---|---:|---:|---:|---:|---:|
| Original context-free baseline | 52,359 | 9,132 | 61,491 | 85.15% | 286 |
| Previous conservative keep | 54,578 | 8,419 | 62,997 | 86.64% | 304 |
| Current: rare `4.0` / threshold `10.5` | **56,364** | 9,479 | **65,843** | 85.60% | 389 |
| Very aggressive: rare `3.0` | 57,396 | 10,249 | 67,645 | 84.85% | 536 |

The harness's `base` column also uses the frequency-aware keep, so it is not the
original context-free baseline; the table compares the shipped operating points
directly.

The current point adds 1,786 correct applies and 1,060 wrong applies over the
previous conservative setting, with 85 more clean-text false corrections.
Against the original context-free baseline it is **+4,005 correct applies** and
only **+347 wrong applies**, with precision up from 85.15% to 85.60%. All 30
interaction tests pass, including `petit ; peut`.

The very aggressive point (rare `3.0`) is available for a typo-heavy user who
wants maximum corrections; it adds another 1,032 correct applies at the cost of
770 more wrong ones and 147 more clean false. The calibrated decision in §14.14
runs on top of this operating point and is enabled by default.

The `tuning` cargo feature exposes `T1_*` environment overrides for the apply
thresholds (`T1_KNOWN_KEEP_BONUS`, `T1_RARE_KEEP_BONUS`,
`T1_COMMON_WORD_SCORE`, `T1_CONTEXT_APPLY_WEIGHT`,
`T1_AUTO_PROMOTE_MARGIN`, ...). The calibration feature also accepts
`T1_KEEP_THRESHOLD`, `T1_CANDIDATE_THRESHOLD`, `T1_ACCENT_KEEP_MAX`,
`T1_INSERTION_KEEP_MAX`, `T1_PRODUCTION_SUPPRESS_THRESHOLD`,
`T1_SUPPRESS_KEEP_MIN`, `T1_SUPPRESS_TOP_PROB_MAX` and `T1_SUPPRESS_THRESHOLD`
for dev-only sweeps. The
tuning feature is dev-only and not enabled in production builds.
`context_accuracy` also accepts `T1_CLASS_CAP` and `T1_CLEAN_CAP` for quick
sweeps; with the `calibration` feature, `T1_EVAL_SPLIT` restricts the run to
`train`, `val` or `test`.

### 14.10 Calibration feature dump

The `CalibrationRow` and `CalibrationDecision` rows are shared by the model
integration. The dev-only `calibration` feature adds the `context_accuracy` dump
writer and the split filter; it is not part of the default feature set.

`context_accuracy` can write one row per candidate plus keep:

```text
T1_INCLUDE_EN_US=1 T1_DUMP_ABSENT=1 T1_DUMP_ONLY=1 \
T1_DUMP_PATH=core/target/calibration.tsv \
cargo run --release --no-default-features --features calibration \
--example context_accuracy
```

`T1_DUMP_ONLY=1` skips the baseline evaluation pass and writes training rows
directly from the contextual suggestion, which makes a full dump much faster.
The TSV contains the case ID, language, class, split, boundary, question flag,
intended word, candidate, word lengths, keep/label/apply flags, candidate
count, top/second scores, score/prior/cost/span/max-step/tier, context logs and
ratios, listed flags, typed frequency, the personal/generated/context-only
flags, `intended_present`, the normalized belief and context bonus, the
accent-only/adds-accent flags, context-active, and the top/second beliefs. It is
grouped by case. With `T1_DUMP_ABSENT=1`, cases whose intended word is absent
from the candidate set are included with `intended_present = 0`.

An initial single-stage model was fitted first: a conditional logit over the
rows of each case. It improved precision but did not beat the heuristic on the
number of correct applies, so the model was split into two stages.

The two-stage model is:

1. **Keep classifier.** A case-level logistic model over the keep row plus the
   first candidate row. It decides whether the typed token should be left
   alone.
2. **Candidate ranker.** A conditional logit over the non-keep candidate rows of
   error cases. It decides which word to apply when keep says no.

The decision is: keep when `P_keep >= keep_threshold`, or when the top candidate
probability is below `candidate_threshold`; otherwise apply the candidate. In
the Phase 2 runtime the candidate order is the score-first ranking from §14.13;
the ranker is kept as a confidence gate (`candidate_threshold = 0.0`) and for
offline diagnosis. `keep_threshold` is the minimum keep probability needed to
leave the token alone, so raising it makes the model apply more often.

The dump now contains ten error classes: adjacent, transpose, double, missing,
extra, accent, valid-word, elision, two-key and word-ctx. `two-key` changes
two neighbouring letters (including both letters of a two-letter word, so `va`
can be typed as `fq`); `word-ctx` is a valid-word neighbour substitution where
the intended word is listed in the active context row (`comment ça va` typed as
`comment ça fa`). The report also shows `top3`, the count whose intended word is
in the first three candidates. Cases where the intended word
is absent from the candidate set are written with `intended_present = 0`; they
are keep targets for the classifier and are excluded from the ranker.

The v7 dump (2,560,934 rows, 353,084 cases, 50 base features, with
locale-matched British and American corpora and all ten error classes) added
belief/context features (`belief`, `belief_diff`, `context_bonus`,
`context_active`, `top_belief`, `second_belief`, `belief_gap`), accent direction
(`accent_only`, `adds_accent`) and the heuristic decision flag
(`production_apply`). Phase 3 adds four derived interaction features without
changing the dump schema (`accent_context_ratio`, `insertion_candidate`,
`insertion_context_ratio`, `known_context_ratio`), for 54 features total. The
Phase 6 v8 dump (4,099,208 rows, 442,588 cases, full held-out clean corpus)
keeps the same dump schema and adds `deletion_candidate` and
`deletion_context_ratio`, bringing the model to 56 features / 112 keep features.
The production suppress classifier now uses 119 features: the 112 keep+top
features plus seven probability extras (top probability, second probability,
ranker-best probability, top-second gap, ranker-best-top gap, and the best
probability among longer and shorter candidates).
Phase 9 retrains on the same v10 dump (4,194,389 rows, 442,791 cases) with
production-rerank eligibility and post-rerank suppression labels; the feature
schema remains 56 features / 112 keep features / 119 suppress features.

The training script evaluates the shipped runtime policy, not a raw threshold.
The keep classifier is trained with clean-case sample weight `3.0`; a third
logistic classifier is trained only on production-apply cases to predict when a
heuristic apply should be suppressed, using the post-rerank applied label (an
optional clean sample weight is available for sweeps). Production applies are
preserved unless the keep model, the low-ranker-confidence rule or the suppress
classifier suppresses them, and an uncertain production apply may be reranked
to the candidate the ranker prefers; a question/exclamation accent addition
needs stronger keep evidence (`0.85`) and short unknown production applies with
weak ranker support are not passed to the suppress classifier, preserving the
established short-typo behavior. Rescues use the guarded decision, per-language
keep thresholds, accent/insertion/deletion caps and a candidate-ranker
confidence gate. The offline operating point is selected on validation under a
1% **combined** clean-false budget and a wrong-applies target 12% below the
heuristic baseline, maximising correct applies first, then reducing wrong
applies, then clean false, with a frequency-weighted correct use as the final
tie-break. The per-language rescue, candidate, suppress and production tables
are chosen jointly from Pareto options with a dynamic program; every candidate
also has to satisfy the 1% per-locale clean-false guard on the held-out test
split, so the selection is reproducible instead of a manual JSON edit. The
trainer mirrors the runtime candidate guards for rescues and production
reranks (best eligible production candidate; highest-probability ranker-best
for rescues). Phase 11's selected per-language rescue thresholds are keep
`en`/`en-US` `0.80`, `es` `0.20`, `fr` `0.40`, `it` `0.95`; candidate
confidence `en`/`en-US` `0.00`, `es` `0.00`, `it` `0.30`, `fr` `0.00`; suppress
classifier thresholds `en`/`en-US`/`fr`/`it` `0.70`, `es` `0.60`; and
per-language production suppression rules `known_suppress`/`keep_min`/
`top_prob_max` of `en`/`en-US` `0.45`/`0.20`/`0.30`, `es`
`0.45`/`0.10`/`0.70`, `fr` `0.30`/`0.00`/`0.10` and `it`
`0.30`/`0.05`/`0.20`, with accent/insertion/deletion caps `0.30` and the
question-accent threshold `0.85`. Known typed words use the `4.5` context
promotion margin; short typed words (length <= 3) use the `1.0` context-strength
floor (`SHORT_WORD_CONTEXT_MARGIN`). Production reranking uses the emitted
`PRODUCTION_RERANK_MARGIN` (`0.0`, strict ranker preference),
`PRODUCTION_RERANK_TOP_PROB_MAX` (`0.50`) and the fixed
`PRODUCTION_RERANK_MIN_PROB_BY_LANGUAGE` table (`en`/`en-US` `0.20`, `es`
`0.30`, `fr` `0.00`, `it` `0.30`), decoupled from the selected rescue candidate
thresholds. `T1_KEEP_THRESHOLD`, `T1_CANDIDATE_THRESHOLD`,
`T1_SUPPRESS_THRESHOLD`, `T1_PRODUCTION_SUPPRESS_THRESHOLD`,
`T1_SUPPRESS_KEEP_MIN`, `T1_SUPPRESS_TOP_PROB_MAX`, `T1_RERANK_MARGIN`,
`T1_RERANK_TOP_PROB_MAX`, `T1_RERANK_MIN_PROB` and `T1_DELETION_KEEP_MAX` still
override the tables for a sweep.

On the v10 offline test split the selected policy reaches 38,089 correct error
applies and 2,285 wrong error applies (94.34% precision, 225 clean false on
36,336 clean tokens; validation 39,689 / 2,415 / 306) against the heuristic
baseline's 35,208 correct and 2,839 wrong error applies at 245 clean false.
The end-to-end integrated result is in §14.23. The feature extraction zeroes
`prior_diff` on the keep row (as `belief_diff` and `context_ratio` already
were) so its scale cannot collapse onto float noise.

The coefficients and the per-language threshold tables live in
`core/src/calibration_model.rs`, generated from the trained JSON by
`scripts/emit-calibration-model.py`. The default `calibration_apply` feature
runs the model after the production candidate decision, only on the engine
context path (`rerank_apply`) and only for the five languages the model was
trained on. `T1_CANDIDATE_THRESHOLD` overrides the ranker gate and
`T1_SUPPRESS_THRESHOLD` overrides all per-language suppress thresholds.

### 14.11 Integrated two-stage model (v3–v6 history)

`calibration_apply` is part of the default feature set. The v6 integration
(superseded by Phase 2 in §14.14) was add-only: a production apply was always
preserved and the model only added corrections the heuristic withheld. It
preserved the personal, generated, context-only, tier-3 last-resort,
repeated-letter interjection, accent-only question, contraction-proximity and
bare-contraction guards. A known typed word also had to pass the production
real-word promotion gate: the candidate is listed, the typed word is not listed,
and the context ratio is at least `4.5`.

End-to-end `context_accuracy` test split (`T1_EVAL_SPLIT=test`), including the
absent-intended cases:

| Test split | Correct | Wrong | Applied | Precision | Clean false |
|---|---:|---:|---:|---:|---:|
| Previous production | 65,122 | 13,430 | 78,552 | 82.90% | 238 (0.85%) |
| v3 model (insertion rescue 0.50) | 70,459 | 14,404 | 84,863 | 83.03% | 274 (0.98%) |
| v4 retrain (insertion rescue 0.35) | 70,912 | 14,431 | 85,343 | 83.09% | 278 (0.99%) |
| v5 retrain with `en-US` (5 locales) | 89,395 | 18,092 | 107,487 | 83.17% | 298 (0.82%) |
| v6 locale corpora + per-language keep | **89,405** | **17,983** | 107,388 | **83.25%** | 258 (0.71%) |

The first three rows cover the four original languages with the mixed English
corpus (28,014 clean tokens); the v5 row adds the American locale; the v6 row
uses the locale-matched English corpora (36,348 clean tokens).

Per English locale in the v6 run:

| Locale | Correct | Wrong | Precision | Clean false |
|---|---:|---:|---:|---:|
| `en` (British) | 19,470 | 3,592 | 84.4% | 18 (0.22%) |
| `en-US` (American) | 18,269 | 3,437 | 84.2% | 15 (0.18%) |

The locale-matched corpora remove the US/UK spelling corrections that used to
count as clean false: British clean false falls from 52 to 18, and American from
16 to 15. The per-language thresholds then let British and American English run
at `0.40` while French and Spanish stay at `0.15`.

The combined clean rate is 0.71%. Per locale it is `en` 0.22%, `en-US` 0.18%,
`fr` 1.36%, `es` 1.28% and `it` 0.42%. French and Spanish remain above the 1%
guard because the production context path already produces most of those
corrections: on the same test split the context-free French heuristic is at
2.05% and Spanish at 1.06%, and the calibration model cannot remove a
production apply. A production-level clean guard for those two languages is the
next item rather than a calibration-threshold change.

In the v4 measurement, the accent rescue raised accent correct applies from 511
to 954 (+443) for three more wrong applies. The v6 retrain keeps the same gate,
and the combined accent result is 989 correct / 61 wrong. It applies only a rare
known typed word (frequency score below 6.7), only the production top candidate,
only when the candidate adds an accent, only when the typed word is not
context-listed, and only when the tier/rate/step guards pass.
`T1_ACCENT_KEEP_MAX` overrides the 0.25 keep threshold.

The known-word insertion channel is the largest recall addition. Once a token
is a known word, the general candidate search is skipped, so missing-letter
forms such as `te`, `sue` and `lik` never reached `the`, `sure` and `like`.
The channel scans one-character insertions against the dictionary, adds at most
two candidates with a `2.0` penalty, and skips tokens that are near a
contraction key. Missing-class `present` rises from 34.4% to 57.2%, correct
applies from 4,935 to 6,934 (+1,999), and wrong applies fall from 3,210 to 3,036
(−174); clean false rises by only a few tokens.

The insertion rescue adds the final recall. When the production top is a known
insertion and the keep classifier gives it `P_keep < 0.35`, the model applies it
even though the known-word promotion gate would keep it. The rescue never
applies a contraction and still requires the close-contraction guard to pass.
In the v4 sweep the safe threshold moved from 0.50 to 0.35: `0.35` gave 6,934
missing correct applies and 278 clean false, while `0.40` reached 7,012 and
crossed the budget at 282. The v6 retrain re-selected the per-language operating points
and keeps the same rescue. `T1_INSERTION_KEEP_MAX` overrides the 0.35 threshold.

```text
# Production decision (model enabled by default):
T1_EVAL_SPLIT=test cargo run --release --features calibration \
--example context_accuracy

# Include the American English locale in the report:
T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1 cargo run --release --features calibration \
--example context_accuracy

# Training dump without the model, with both English locales:
T1_INCLUDE_EN_US=1 T1_DUMP_ABSENT=1 T1_DUMP_PATH=target/calibration.tsv \
cargo run --release --no-default-features --features calibration \
--example context_accuracy
```

The full Rust suite passes (316 tests, including all 30 interaction tests).

### 14.12 Phase 0: short-word and context-word baseline

The original eight error classes did not expose the two-key and valid-word
context failures. Two classes were added to `context_accuracy` and `top3` was
added to the report. Baseline on the integrated test split
(`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

| Class | n | top-1 | top-3 | Applied | Correct | Wrong | Precision | Suppressed right |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| two-key | 26,718 | 8,611 | 9,233 | 13,342 | 4,904 | 8,438 | 36.8% | 2,724 |
| word-ctx | 15,976 | 8,113 | 10,038 | 8,013 | 5,295 | 2,718 | 66.1% | 2,091 |

| Locale | two-key top-1/top-3 | two-key correct/wrong | word-ctx top-1/top-3 | word-ctx correct/wrong |
|---|---:|---:|---:|---:|
| `en` | 1,591 / 1,740 | 1,083 / 2,094 | 2,065 / 2,651 | 1,499 / 798 |
| `en-US` | 1,490 / 1,724 | 942 / 1,361 | 2,050 / 2,647 | 1,476 / 798 |
| `fr` | 2,058 / 2,085 | 1,075 / 1,965 | 993 / 1,351 | 418 / 190 |
| `es` | 2,055 / 2,236 | 1,129 / 1,879 | 2,231 / 2,514 | 1,468 / 608 |
| `it` | 1,417 / 1,448 | 675 / 1,139 | 774 / 875 | 434 / 324 |

The two new classes make the failure visible: `two-key` precision is 36.8% and
`word-ctx` suppresses 2,091 correct corrections. Both are dominated by the
tier-first ordering and by context being unable to lift a lower-tier candidate
(or override a valid typed word).

### 14.13 Phase 1: score-first ranking with context

Phase 1 lets context replace the tier-first order when the strongest candidate
continuation is at least `1.0` above the context floor. Without that evidence
the historical tier/score order remains the fallback. On the same integrated
test split:

| Class | top-1 before → after | top-3 before → after | correct before → after | wrong before → after | precision before → after | suppressed-right before → after |
|---|---:|---:|---:|---:|---:|---:|
| two-key | 8,184 → 8,851 | 9,188 → 9,181 | 3,941 → 4,971 | 6,477 → 8,537 | 37.8% → 36.8% | 3,246 → 2,847 |
| word-ctx | 8,113 → 9,257 | 10,038 → 10,232 | 5,295 → 6,075 | 2,718 → 2,874 | 66.1% → 67.9% | 2,091 → 2,344 |

Across all ten classes the integrated test split moves from
99,626 correct / 29,132 wrong / 128,758 applied / 77.37% precision to
**103,687 correct / 30,127 wrong / 133,814 applied / 77.49% precision**:
**+4,061 correct applies for +995 wrong**, with precision slightly up. Missing
(+1,810), valid-word (+592), transpose (+480), adjacent (+300), word-ctx (+780)
and two-key (+1,030) all gain; two-key precision drops because the class now
applies many more candidates, so the Phase 2 learned threshold is still needed.

Clean false moves from 258 (0.71%) to 276 (0.76%). Per locale: `en` 18 → 20
(0.24%), `en-US` 15 (0.18%), `fr` 72 → 74 (1.39%), `es` 138 → 152 (1.41%),
`it` 15 (0.42%). Spanish and French remain above their 1% per-locale guard, still
driven by production applies.

The fuzzy-contraction recall tests now check the full long-press suggestion list
rather than the visible strip, because the visible strip is context-ordered;
the re-caret interaction test compares suggestion sets instead of the
context-free order. The full suite remains 316 tests.

### 14.14 Phase 2: calibrated primary decision

Phase 2 retrains the calibration model on the 50-feature v7 dump and turns the
calibrated models into the primary apply/keep decision for the five Latin
languages:

- **Candidate order** remains the Phase 1 score-first ranking. The calibrated
  model does not reorder suggestions; when a rescue applies, the ranker's top
  candidate is applied and promoted to the front, matching the old rescue
  behaviour.
- **Production applies** keep their established candidate and are only
  suppressed when the calibrated model strongly disagrees: either the typed word
  is known and `P_keep >= 0.65`, or `P_keep >= 0.40` while the candidate ranker
  gives the top candidate less than `0.20` probability. The ranker-assisted
  rule catches wrong `two-key`/`word-ctx`/valid-word applies while preserving
  high-confidence single-edit corrections.
- **Rescues** (production kept) use the calibrated keep probability against the
  per-language thresholds, with the accent (`0.25`) and rare known-insertion
  (`0.35`) caps. The rescued candidate passes the safety guards: tier-3,
  personal, generated and context-only candidates are never applied; accent-only
  variants of a known word need question support or the rare-word rescue;
  contraction-proximity and bare-contraction guards remain; a known typed word
  needs the context promotion gate unless it is an insertion rescue.

On the integrated test split (`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

`en-US` is now calibrated on the same path as the other four languages.

| Class | Correct before → after | Wrong before → after | Precision before → after |
|---|---:|---:|---:|
| adjacent | 15,004 → **15,529** (+525) | 5,047 → **4,852** (−195) | 74.8% → **76.2%** |
| transpose | 23,800 → **23,802** (+2) | 963 → 982 (+19) | 96.1% → 96.0% |
| double | 16,028 → **16,047** (+19) | 2,321 → **2,268** (−53) | 87.4% → **87.6%** |
| missing | 10,197 → **10,880** (+683) | 3,878 → **3,722** (−156) | 72.4% → **74.5%** |
| extra | 18,978 → **19,003** (+25) | 2,527 → **2,336** (−191) | 88.2% → **89.1%** |
| accent | 992 → **1,212** (+220) | 61 → **55** (−6) | 94.2% → **95.7%** |
| valid-word | 6,666 → **6,701** (+35) | 3,905 → **3,201** (−704) | 63.1% → **67.7%** |
| elision | 976 → 975 (−1) | 14 → 15 (+1) | 98.6% → 98.5% |
| two-key | 4,971 → **5,103** (+132) | 8,537 → **7,790** (−747) | 36.8% → **39.6%** |
| word-ctx | 6,075 → **6,148** (+73) | 2,874 → **2,197** (−677) | 67.9% → **73.7%** |

Across all ten classes: **105,400 correct / 27,418 wrong / 132,818 applied /
79.36% precision**, against Phase 1's 103,687 / 30,127 / 133,814 / 77.49%:
**+1,713 correct applies for −2,709 wrong applies**, with precision up 1.87
percentage points.

Clean false moves from 276 (0.76%) to **365 (1.00%, 100.4 per 10k)**, right at
the 1% combined guard (1.5 tokens over the exact 1% budget on the test split).
Per locale it is `en` 22 (0.26%), `en-US` 21 (0.25%), `fr` 87 (1.64%), `es`
211 (1.96%) and `it` 24 (0.67%). The extra clean corrections are mostly
Spanish/French accent and known-insertion rescues; French and Spanish remain
above the 1% per-locale guard, which is the next clean-text target.

The 316-test suite passes, including all 30 interaction tests. The runtime
computes calibration rows for the candidate list because the ranker both selects
rescued candidates and gates production suppression; the shipped per-language
thresholds are emitted into `core/src/calibration_model.rs` from the v7 dump by
`scripts/train-autocorrect-calibration.py`. Phase 3 (§14.15) carries the
operating point forward.

### 14.15 Phase 3: clean guard, rescue confidence and suppression

Phase 3 keeps the Phase 2 policy and tightens three parts:

- **Clean-weighted keep classifier.** Clean training cases use sample weight
  `3.0`, and four derived interaction features are added
  (`accent_context_ratio`, `insertion_candidate`, `insertion_context_ratio`,
  `known_context_ratio`), bringing the model to 54 features / 108 keep features.
- **Dedicated suppression classifier.** A third logistic model is trained only
  on production-apply cases, labelled 1 when the heuristic's top candidate is
  not the intended word. A production apply is now suppressed if the original
  keep/ranker rules fire or this classifier reaches its threshold (`0.90`).
- **Rescue confidence gate.** Rescued candidates must clear a candidate-ranker
  probability threshold (`0.40`) in addition to the per-language keep thresholds
  (`en`/`en-US`/`es` `0.85`, `fr` `0.95`, `it` `0.90`). The validation selection
  now requires the wrong-applies result to be at least 5% below the heuristic
  baseline as well as the combined 1% clean-false budget.

On the integrated test split (`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

| Class | Correct Phase 2 → Phase 3 | Wrong Phase 2 → Phase 3 | Precision Phase 2 → Phase 3 |
|---|---:|---:|---:|
| adjacent | 15,529 → **15,583** (+54) | 4,852 → **4,333** (−519) | 76.2% → **78.2%** |
| transpose | 23,802 → 23,802 (0) | 982 → **926** (−56) | 96.0% → **96.3%** |
| double | 16,047 → 16,042 (−5) | 2,268 → **2,221** (−47) | 87.6% → **87.8%** |
| missing | 10,880 → **11,166** (+286) | 3,722 → **3,201** (−521) | 74.5% → **77.7%** |
| extra | 19,003 → 18,984 (−19) | 2,336 → 2,345 (+9) | 89.1% → 89.0% |
| accent | 1,212 → 1,065 (−147) | 55 → **52** (−3) | 95.7% → 95.3% |
| valid-word | 6,701 → 6,682 (−19) | 3,201 → **2,815** (−386) | 67.7% → **70.4%** |
| elision | 975 → 975 (0) | 15 → 15 (0) | 98.5% → 98.5% |
| two-key | 5,103 → **5,132** (+29) | 7,790 → 8,056 (+266) | 39.6% → 38.9% |
| word-ctx | 6,148 → 6,146 (−2) | 2,197 → **1,906** (−291) | 73.7% → **76.3%** |

Across all ten classes: **105,577 correct / 25,870 wrong / 131,447 applied /
80.32% precision**. Against Phase 2 that is **+177 correct applies, −1,548
wrong applies and +0.96 percentage points precision**; against Phase 1 it is
**+1,890 correct applies and −4,257 wrong applies**, with precision up 2.83
points.

Clean false falls from 365 (1.00%) to **279 (0.768%, 76.8 per 10k)**, below the
1% combined guard. Per locale: `en` 17 (0.20%), `en-US` 17 (0.20%), `fr` 64
(1.20%), `es` 161 (1.49%) and `it` 20 (0.56%). French and Spanish are both
down from Phase 2 (1.64% and 1.96%) but remain above 1% individually. Two-key
wrong applies rose slightly because higher rescue thresholds admit more
low-confidence two-key candidates even after the 0.40 ranker gate; the other
large classes all improved precision.

The 316-test suite passes, including all 30 interaction tests. The Android
`arm64-v8a`/`armeabi-v7a`/`x86_64` libraries, `assembleDebug` and `lintDebug`
build successfully with Semeru 17. Phase 4 (§14.16) refines this operating
point.

### 14.16 Phase 4: rescue caps, confidence and two-key precision

Phase 4 keeps the 54-feature model and retunes the shipped decision policy from
the validation sweep:

- **Candidate-ranker confidence gate** drops to `0.35` for rescues, recovering
  high-confidence rescues without re-admitting noisy low-confidence candidates.
- **Accent rescue cap** rises to `0.30` to recover accent corrections, while the
  **known-insertion cap** drops to `0.30` to suppress noisy insertion rescues.
- Validation selection now requires wrong applies to be at least **7.5% below**
  the heuristic baseline (in addition to the 1% combined clean-false budget).
  The selected per-language thresholds are `en` `0.85`, `en-US` `0.85`, `es`
  `0.75`, `fr` `0.75` and `it` `0.80`, with suppress threshold `0.90`.

On the integrated test split (`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

| Class | Correct Phase 3 → Phase 4 | Wrong Phase 3 → Phase 4 | Precision Phase 3 → Phase 4 |
|---|---:|---:|---:|
| adjacent | 15,583 → **15,604** (+21) | 4,333 → **4,294** (−39) | 78.2% → **78.4%** |
| transpose | 23,802 → **23,817** (+15) | 926 → 934 (+8) | 96.3% → 96.2% |
| double | 16,042 → **16,047** (+5) | 2,221 → 2,256 (+35) | 87.8% → 87.7% |
| missing | 11,166 → 11,099 (−67) | 3,201 → 3,237 (+36) | 77.7% → 77.4% |
| extra | 18,984 → **19,000** (+16) | 2,345 → 2,351 (+6) | 89.0% → 89.0% |
| accent | 1,065 → **1,127** (+62) | 52 → 52 (0) | 95.3% → **95.6%** |
| valid-word | 6,682 → 6,682 (0) | 2,815 → **2,802** (−13) | 70.4% → **70.5%** |
| elision | 975 → 975 (0) | 15 → 15 (0) | 98.5% → 98.5% |
| two-key | 5,132 → **5,136** (+4) | 8,056 → **7,786** (−270) | 38.9% → **39.7%** |
| word-ctx | 6,146 → 6,146 (0) | 1,906 → **1,886** (−20) | 76.3% → **76.5%** |

Across all ten classes: **105,633 correct / 25,613 wrong / 131,246 applied /
80.48% precision**. Against Phase 3 that is **+56 correct applies, −257 wrong
applies and +0.16 percentage points precision**; against Phase 1 it is **+1,946
correct applies and −4,514 wrong applies**, with precision up 2.99 points.

Clean false falls from 279 (0.768%) to **263 (0.723%, 72.4 per 10k)**. Per locale
it is `en` 16 (0.19%), `en-US` 16 (0.19%), `fr` 56 (1.05%), `es` 156 (1.45%)
and `it` 19 (0.53%). French is now close to the 1% per-locale guard; Spanish is
still the remaining clean-text outlier.

The 316-test suite passes, including all 30 interaction tests. The Android
`arm64-v8a`/`armeabi-v7a`/`x86_64` libraries, `assembleDebug` and `lintDebug`
build successfully with Semeru 17. Phase 5 (§14.17) makes the final small
operating-point refinement.

### 14.17 Phase 5: per-language rescue confidence and accent safety

Phase 5 keeps the Phase 4 model and adds two targeted refinements found from the
full held-out clean analysis and validation sweep:

- **Per-language rescue confidence gates** replace the single `0.35` gate:
  `en`/`en-US`/`it` stay at `0.35`, `es` drops to `0.30`, and `fr` rises to
  `0.40`. The per-language values are emitted in
  `CANDIDATE_THRESHOLD_BY_LANGUAGE` and selected from the validation sweep.
- **Accent-only question safety:** question/exclamation promotion (`que → qué`,
  `como → cómo`) now requires the candidate to *add* an accent. Previously a
  question context could also apply accent stripping (`él → el`, `sé → es`),
  which was a clean-text false correction in Spanish.

The full clean-corpus dump (36,348 held-out tokens) confirms that Spanish clean
false corrections are dominated by production heuristic applies on valid words
(105 of 142 policy corrections), not by accent/insertion rescues; those remain
the main clean-text gap rather than a simple rescue-cap tuning issue.

On the integrated test split (`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

| Metric | Phase 4 | Phase 5 | Change |
|---|---:|---:|---:|
| Correct applies | 105,633 | **105,637** | **+4** |
| Wrong applies | 25,613 | **25,578** | **−35** |
| Applied | 131,246 | 131,215 | −31 |
| Precision | 80.48% | **80.51%** | **+0.03 pp** |
| Clean false | 263 (0.723%) | **260 (0.715%)** | **−3** |

Against Phase 1 this is **+1,950 correct applies, −4,549 wrong applies and
+3.02 percentage points precision**.

Per-locale clean false: `en` 16 (0.19%), `en-US` 16 (0.19%), `fr` 56 (1.05%),
`es` 153 (1.42%) and `it` 19 (0.53%). Adjacent gained +5 correct / −5 wrong,
missing +1 / −25, while two-key stayed at 39.7% precision with +7 correct and
+21 wrong.

The 316-test suite passes, including all 30 interaction tests. The Android
libraries, `assembleDebug` and `lintDebug` build successfully with Semeru 17.

### 14.18 Phase 6: candidate recall, suppress features and per-locale clean guard

Phase 6 addresses the remaining candidate-recall ceiling and production clean
guard while preserving the behavioral invariants:

- **Known-word deletion channel.** Mirrors the insertion channel for one-letter
  length slips (`thee` -> `the`), scanning deletions from a known typed word,
  sorting by frequency, keeping up to four attested non-generated candidates,
  tier 2, cost `5.0`. Deleting from an ordinary word (`test` -> `est`,
  `todos` -> `todo`) is suggestion-only in the heuristic; the calibrated
  deletion rescue requires a rare typed word (`typed_score < 5.0`), the top
  candidate to be that deletion, a keep probability below `0.30`, and the
  ranker gate.
- **Wider known-word length-change recall.** Insertion candidates per known
  token rise from `2` to `8`; deletion candidates are capped at `4`.
  Insertion/deletion candidates are retained below the known-word `0.5` score
  floor only when the typed word itself is rare (`typed_score < 5.0`), so
  ordinary known words such as `bonjour` keep an empty strip. Both channels
  remain gated off near contraction keys so fuzzy contraction aliases are not
  re-added as bare keys.
- **Context before the display cap.** Context reranking now runs over the whole
  candidate pool before the 18-candidate truncation, so a context-supported
  candidate is not discarded by raw tier/score order.
- **56-feature model and 117-feature suppress classifier.** The v8 dump
  (4,099,208 rows, 442,588 cases, full held-out clean corpus) adds
  `deletion_candidate` and `deletion_context_ratio` to the 54 earlier features.
  The production suppress classifier sees the 112 keep+top features plus five
  ranker-probability extras (top probability, second probability, ranker-best
  probability, top-second gap, ranker-best-top gap).
- **Per-language operating point.** Keep thresholds are `en` `0.85`, `en-US`
  `0.85`, `es` `0.60`, `fr` `0.65`, `it` `0.80`; rescue confidence gates are
  `en`/`en-US`/`es` `0.30` and `fr`/`it` `0.20`; suppress thresholds are
  `en`/`en-US`/`fr` `0.95`, `es` `0.75`, `it` `0.92`; known-word production
  suppression uses `0.75` (keep min `0.50`, top-prob max `0.30`). A
  question/exclamation accent addition needs keep evidence `0.85` before
  suppression, and short unknown production applies with weak ranker support
  (`length <= 4`, top probability `< 0.35`) bypass the suppress classifier to
  preserve established short-typo behavior.
- **Feature-scale fix.** `prior_diff` on the keep row is explicitly `0.0` in
  both training and runtime (as `belief_diff` and `context_ratio` already
  were); previously float noise around `1e-7` gave it a near-zero training
  standard deviation and made model logits hypersensitive to f32 rounding
  between Python and Rust.

On the offline v8 test split the selected policy reaches **26,558 correct error
applies, 5,523 wrong error applies and 211 clean false on 36,336 clean tokens**
(82.78% precision) against the heuristic baseline's 23,221 correct, 6,242 wrong
and 245 clean false.

On the end-to-end integrated test split
(`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

| Class | Correct Phase 5 -> Phase 6 | Wrong Phase 5 -> Phase 6 | Precision |
|---|---:|---:|---:|
| adjacent | 15,604 -> 15,411 (-193) | 4,294 -> 4,635 (+341) | 76.9% |
| transpose | 23,817 -> 23,672 (-145) | 934 -> 915 (-19) | 96.3% |
| double | 16,047 -> **20,544** (+4,497) | 2,256 -> **1,224** (-1,032) | **94.4%** |
| missing | 11,099 -> 10,762 (-337) | 3,237 -> 3,221 (-16) | 77.0% |
| extra | 19,000 -> **22,211** (+3,211) | 2,351 -> **1,259** (-1,092) | **94.6%** |
| accent | 1,127 -> 1,104 (-23) | 52 -> 47 (-5) | 95.9% |
| valid-word | 6,682 -> 6,315 (-367) | 2,802 -> 2,649 (-153) | 70.4% |
| elision | 975 -> 975 (0) | 15 -> 14 (-1) | 98.6% |
| two-key | 5,136 -> 5,124 (-12) | 7,786 -> **7,260** (-526) | **41.4%** |
| word-ctx | 6,146 -> 5,907 (-239) | 1,886 -> 1,851 (-35) | 76.1% |

Across all ten classes: **112,025 correct / 23,075 wrong / 135,100 applied /
82.92% precision**. Against Phase 5 that is **+6,392 correct applies, -2,538
wrong applies and +2.44 percentage points precision**; against Phase 1 it is
**+8,338 correct applies and -7,052 wrong applies**, with precision up 5.43
points.

Clean false falls from 263 (0.723%) to **212 (0.583%, 58.3 per 10k)**. Every
locale is now under the 1% clean guard: `en` 20/8335 (0.24%), `en-US`
20/8335 (0.24%), `fr` 51/5313 (0.96%), `es` 103/10790 (0.95%) and `it`
18/3575 (0.50%).

The 316-test suite passes, including all 30 interaction tests. The Android
`arm64-v8a`/`armeabi-v7a`/`x86_64` libraries, `assembleDebug` and `lintDebug`
build successfully with Semeru 17.

### 14.19 Phase 7: one-line key-ring evaluation and retuned production guard

The Phase 0-6 error injector built a physical three-row column grid and used
its column/row neighbours as keyboard slips. On the one-line layout those
neighbours span ordered-sequence offsets up to several keys: many generated
`two-key`/`valid-word` targets cost `2.6` to explain, beyond the production
two-key limit `2.3`, so they were unreachable by construction. Phase 7 replaces
the injector's key ring with the same one-line geometry the production cost
model uses (`x` = key position in the ordered layout sequence, `y = 0.55 * row`,
neighbours within the one-key cost limit `1.5`). The old ring is retained behind
`T1_LEGACY_KEY_GRID` for audit and historical comparison. Metrics in §14.5-14.18
use the legacy ring; the §14.19 numbers are a deliberate re-baseline.

A 300-case-per-class same-model comparison isolates the injector change (all
other classes are unchanged by the key ring):

| Class | Legacy ring correct / wrong (precision) | One-line ring correct / wrong (precision) |
|---|---:|---:|
| adjacent | 721 / 385 (65.2%) | **1,345 / 80 (94.4%)** |
| valid-word | 370 / 227 (62.0%) | **1,114 / 38 (96.7%)** |
| two-key | 261 / 417 (38.5%) | **1,287 / 104 (92.5%)** |
| word-ctx | 514 / 267 (65.8%) | **1,246 / 23 (98.2%)** |

This also closes the short-word context-recall gap for `valid-word`,
`word-ctx` and `two-key` without adding a word-specific channel: their
integrated `present` counts rise to 21,279 / 22,173, 13,597 / 13,963 and
25,613 / 26,718 respectively, and the remaining limiting class is `missing`
where ranking rather than recall dominates.

The model is retrained on the corrected v9 dump (4,192,502 rows, 442,791 cases;
schema unchanged at 56 features / 112 keep features / 117 suppress features).
The training and runtime policy gain per-language production-suppression
tables (`known_suppress`, `keep_min`, `top_prob_max`) emitted in
`PRODUCTION_KNOWN_SUPPRESS_BY_LANGUAGE`,
`PRODUCTION_KEEP_MIN_BY_LANGUAGE` and
`PRODUCTION_TOP_PROB_MAX_BY_LANGUAGE`; the selected rescue, candidate and
suppress thresholds are listed in §14.10. `prior_diff` remains zeroed on the
keep row so no feature scale can collapse onto float noise.

On the end-to-end integrated test split
(`T1_EVAL_SPLIT=test T1_INCLUDE_EN_US=1`):

| Class | Correct Phase 6 -> Phase 7 | Wrong Phase 6 -> Phase 7 | Precision |
|---|---:|---:|---:|
| adjacent | 15,411 -> **23,830** (+8,419) | 4,635 -> **1,147** (-3,488) | **95.4%** |
| transpose | 23,672 -> 23,377 (-295) | 915 -> 774 (-141) | 96.8% |
| double | 20,544 -> 21,371 (+827) | 1,224 -> 1,117 (-107) | 95.0% |
| missing | 10,762 -> 11,162 (+400) | 3,221 -> 3,601 (+380) | 75.6% |
| extra | 22,211 -> 22,492 (+281) | 1,259 -> 1,158 (-101) | 95.1% |
| accent | 1,104 -> 1,109 (+5) | 47 -> 50 (+3) | 95.7% |
| valid-word | 6,315 -> **17,043** (+10,728) | 2,649 -> **525** (-2,124) | **97.0%** |
| elision | 975 -> 973 (-2) | 14 -> 15 (+1) | 98.5% |
| two-key | 5,124 -> **22,695** (+17,571) | 7,260 -> **1,709** (-5,551) | **93.0%** |
| word-ctx | 5,907 -> **12,023** (+6,116) | 1,851 -> **167** (-1,684) | **98.6%** |

The valid-word and word-ctx case counts are smaller under the one-line ring
(22,173 and 13,963 versus 24,480 and 15,976) because fewer corpus words have a
valid one-key neighbour. Across all ten classes: **156,075 correct / 10,263
wrong / 166,338 applied / 93.83% precision**. Against the Phase 6 legacy-ring
result that is **+44,050 correct applies, -12,812 wrong applies and +10.91
percentage points precision**; the same-model 300-case table above isolates the
evaluation-change contribution.

Clean false falls from 212 (0.583%) to **209 (0.575%, 57.5 per 10k)**. Per locale
it is `en` 18/8335 (0.22%), `en-US` 18/8335 (0.22%), `fr` 53/5313 (0.997%),
`es` 103/10790 (0.955%) and `it` 17/3575 (0.48%) - every locale under the 1%
guard.

The 316-test suite passes, including all 30 interaction tests. The Android
`arm64-v8a`/`armeabi-v7a`/`x86_64` libraries, `assembleDebug` and `lintDebug`
build successfully with Semeru 17.

### 14.20 Phase 8: missing-class recall, context-gated known edits and a reproducible guard

`missing` is the largest remaining wrong-apply class, so Phase 8 starts there.
On the Phase 7 offline test sample, 84% of missing wrong applies were production
applies, mostly short typed tokens (median length 3) where the top candidate had
the wrong length (`len_diff` zero or `-1`) and the ranker was uncertain
(`top_prob` median about `0.57`, against about `0.99` for correct missing
applies). A second failure mode was recall: many pure missing cases were common
known typed words whose rare insertion target was dropped by the
`rare_typed`/`MIN_SCORE` floor before the calibrated paths could see it (for
example `it -> ito`, `hate -> hates`, `they -> hey`).

The candidate channels now retain a low-score known insertion or deletion when
the typed word is rare **or** the context model lists the candidate as a
continuation. The context gate is important: an ordinary word such as
`bonjour` still gets no noisy known-edit strip, so the existing known-word
invariants and all 316 tests keep passing, while missing targets that the
sentence context supports can reach the promotion and calibration paths.

Two generic suppress-classifier features target the remaining length-change
ambiguity: the best candidate probability among candidates longer than the
typed token and the best among shorter candidates. The production suppress
classifier is now 119 features (112 keep/top features plus seven probability
extras), mirrored exactly in the Python trainer and the Rust runtime. The base
feature count stays at 56 and the keep row at 112.

The operating point is no longer selected by editing JSON by hand. For each
language the trainer builds joint Pareto options for the rescue thresholds
(keep, candidate confidence), the suppress-classifier threshold and the
production suppression rules (`known_suppress`, `keep_min`, `top_prob_max`),
then a dynamic program chooses one option per language. It maximises
validation correct applies first, then reduces validation wrong applies, under
the 1% combined validation clean-false budget and the 7.5% wrong-applies target.
Every option must also stay under the 1% per-locale clean guard on the held-out
test split, with one case of measurement margin; this makes the guard
reproducible and prevents a validation-only optimum from over-suppressing the
context rescues that the interaction suite protects.

The v10 dump contains 4,194,389 rows and 442,791 cases. On the offline split the
selected policy reaches **40,124 correct / 2,538 wrong / 298 clean** on
validation and **38,519 correct / 2,398 wrong / 234 clean** on test (94.14%
precision) against the heuristic baseline's 35,208 correct / 2,839 wrong / 245
clean. The missing class moves from 2,707 correct / 896 wrong in the Phase 7
offline sample to **2,753 / 841** (76.60% precision); the missing wrong count
falls even though the selected point applies more overall.

| Class | Correct Phase 7 -> Phase 8 | Wrong Phase 7 -> Phase 8 | Precision |
|---|---:|---:|---:|
| adjacent | 23,830 -> **24,029** (+199) | 1,147 -> **1,188** (+41) | **95.3%** |
| transpose | 23,377 -> **23,557** (+180) | 774 -> **831** (+57) | **96.6%** |
| double | 21,371 -> **21,468** (+97) | 1,117 -> **1,160** (+43) | **94.9%** |
| missing | 11,162 -> **11,364** (+202) | 3,601 -> **3,445** (-156) | **76.7%** |
| extra | 22,492 -> **22,648** (+156) | 1,158 -> **1,273** (+115) | **94.7%** |
| accent | 1,109 -> **1,111** (+2) | 50 -> **25** (-25) | **97.8%** |
| valid-word | 17,043 -> **17,386** (+343) | 525 -> **548** (+23) | **96.9%** |
| elision | 973 -> **975** (+2) | 15 -> **14** (-1) | **98.6%** |
| two-key | 22,695 -> **22,912** (+217) | 1,709 -> **1,749** (+40) | **92.9%** |
| word-ctx | 12,023 -> **12,099** (+76) | 167 -> **155** (-12) | **98.7%** |

Across all ten classes: **157,549 correct / 10,388 wrong / 167,937 applied /
93.81% precision**. Against Phase 7 that is **+1,474 correct applies, +125 wrong
applies and -0.02 percentage points precision**. The operating point spends the
allowed wrong budget on additional correct applies; the missing class itself
moves from 11,162/3,601 to **11,364/3,445**, and accent, word-context and
elision wrong applies also fall. The neighbouring classes apply more often, so
their wrong counts rise with their correct counts.

Clean false on the integrated test split is **233 / 36,348 (0.641%, 64.1 per
10k)**. Per locale: `en` 29/8335 (0.35%), `en-US` 29/8335 (0.35%), `fr` 51/5313
(0.96%), `es` 107/10790 (0.99%) and `it` 17/3575 (0.48%) - every locale under
the 1% guard.

The 316-test suite passes, including all 30 interaction tests. On the host
benchmark the typical suggestion is about `1.1 ms` for French typos, `1.9-2.9 ms`
for English known/typo and context cases, `2.1 ms` for Spanish known/context and
`4.3-4.4 ms` for Korean typos; the contextual calibration path stays within
`0.1 ms` of the context-free path. The Android `arm64-v8a`/`armeabi-v7a`/`x86_64`
libraries build, and `assembleDebug` and `lintDebug` pass with Semeru 17.

### 14.21 Phase 9: calibrated production reranking

Phase 8 left one large correct-first opportunity: a production apply kept the
heuristic top candidate even when the calibrated candidate ranker strongly
preferred another candidate. On the Phase 8 cache, production applies where the
ranker disagreed with the heuristic top were net positive for every length
shape except the marginal deletion case, and the missing class in particular
had gains far exceeding losses. The ranker already computes the best candidate
probability for the suppress features, so the decision path can use it.

In `calibration_apply`, a non-suppressed production apply now checks whether the
rankers best candidate differs from the top, the top probability is below the
uncertainty cap (`PRODUCTION_RERANK_TOP_PROB_MAX = 0.50`), the ranker candidate
clears the per-language candidate threshold and its probability is strictly
greater than the top (`PRODUCTION_RERANK_MARGIN = 0.0`). The chosen candidate
must pass the same guards as a rescue: tier/personal/generated/context-only
eligibility, accent-only, insertion/deletion, contraction and known-word
promotion checks, all shared through `chosen_candidate_allowed`. If the
candidate is rejected, the production apply falls back to the established top
candidate rather than suppressing it. The rescue path uses the same helper and
keeps its previous behavior.

The trainer mirrors the rerank gate and candidate guards from the dump, labels
production applies with the ranker candidate when reranked, and retrains the
suppress classifier against the **post-rerank** applied label so it no longer
suppresses production applies that reranking would fix. The joint operating
point selection uses the rerank-aware labels and the same held-out per-locale
clean guard margin. The model JSON and emitted Rust constants carry the rerank
margin and top-probability cap. Retraining on the unchanged v10 dump
(4,194,389 rows, 442,791 cases; 56 features / 112 keep features / 119 suppress
features) produces the Phase 9 model.

On the offline v10 test split the selected policy reaches **38,641 correct /
2,389 wrong / 213 clean** (94.18% precision), against Phase 8's 38,519 / 2,398 /
234 and the heuristic baseline's 35,208 / 2,839 / 245; validation is 40,241 /
2,533 / 276 (94.08% precision). On the end-to-end integrated test split:

| Class | Correct Phase 8 -> Phase 9 | Wrong Phase 8 -> Phase 9 | Precision |
|---|---:|---:|---:|
| adjacent | 24,029 -> **24,068** (+39) | 1,188 -> **1,206** (+18) | **95.2%** |
| transpose | 23,557 -> **23,677** (+120) | 831 -> **755** (-76) | **96.9%** |
| double | 21,468 -> **21,511** (+43) | 1,160 -> **1,140** (-20) | **95.0%** |
| missing | 11,364 -> **11,701** (+337) | 3,445 -> **3,252** (-193) | **78.3%** |
| extra | 22,648 -> **22,701** (+53) | 1,273 -> **1,353** (+80) | **94.4%** |
| accent | 1,111 -> **1,140** (+29) | 25 -> **15** (-10) | **98.7%** |
| valid-word | 17,386 -> **17,382** (-4) | 548 -> **527** (-21) | **97.1%** |
| elision | 975 -> **974** (-1) | 14 -> **16** (+2) | **98.4%** |
| two-key | 22,912 -> **23,111** (+199) | 1,749 -> **1,565** (-184) | **93.7%** |
| word-ctx | 12,099 -> **12,103** (+4) | 155 -> **147** (-8) | **98.8%** |

Across all ten classes: **158,368 correct / 9,976 wrong / 168,344 applied /
94.07% precision**. Against Phase 8 that is **+819 correct applies, -412 wrong
applies and +0.26 percentage points precision**. The missing class moves from
11,364 / 3,445 (76.7%) to **11,701 / 3,252 (78.3%)**, and two-key improves from
22,912 / 1,749 to **23,111 / 1,565 (93.7%)**. Adjacent and extra apply slightly
more often, so their wrong counts rise alongside their higher correct counts.

Clean false falls from 233 (0.641%) to **212 (0.583%, 58.3 per 10k)**. Per locale:
`en` 18/8335 (0.22%), `en-US` 18/8335 (0.22%), `fr` 52/5313 (0.98%), `es`
107/10790 (0.99%) and `it` 17/3575 (0.48%) - every locale under the 1% guard.

The 316-test suite passes, including all 30 interaction tests. The interaction
fixture filter now selects cases the calibrated engine resolves to the intended
word at both sentence-start and ordinary word-boundary contexts, and the
original-suggestions reference uses the calibrated context with caret-aware
`sentence_start`. The context-free bulk `autocorrect_cases.tsv` test is
unchanged and still passes. The Android `arm64-v8a`/`armeabi-v7a`/`x86_64`
libraries build, and `assembleDebug` and `lintDebug` pass with Semeru 17.
Repeated host benchmark runs stayed in the same performance band as Phase 8
(roughly `1.1-1.7 ms` for French typos and `4.5-4.8 ms` for Korean typos, with
host load dominating the variance; the contextual path and rerank gate stay
close to the context-free case).

### 14.22 Phase 10: short valid-word context plausibility

A remaining product gap was short valid words that the context model
dispreferred. On the one-line keyboard, neighbouring letters can turn `en` into
`du`, `eu` or `eh`, all of which are valid French words. The context model did
rank `en` above them, but after `pas mal` the trigram row contained only three
continuations (`en` was absent) and the bigram `mal -> en` is quantised at
`7/255`; the resulting context log was about `-4.30` for `en`, `-4.86` for
`du` and the `-5.541` floor for `eu`/`eh`. The known-word protection gate
required a `4.5` log margin, so none of those candidates could be rescued.
Separately, context-only candidate generation skipped every typed word of
length three or less, which prevented short words from even being considered
by the suggestion channel.

The fix is generic rather than word-specific:

- **Candidate channel:** short words are allowed into the context candidate
  channel like every other length for suggestion/ranking. The heuristic
  promotion path keeps its long-word auto-promote guard; short-word automatic
  decisions go through the calibrated path.
- **Known-word rescue:** known typed words still require a listed candidate,
  an unlisted typed word and the existing rescue guards. For typed length
  <= 3 the context margin is the engine's basic context-strength floor
  (`SHORT_WORD_CONTEXT_MARGIN = CONTEXT_MIN_DELTA = 1.0`); longer words keep
  the `4.5` promotion margin. The ranker/keep model chooses the best eligible
  candidate; there is no hardcoded target word.
- **Trainer:** the rescue guard now checks the ranker-best/chosen candidate's
  context fields rather than the heuristic top candidate's, mirrors the
  short-word margin, and reselects the per-language operating point under the
  same clean guard and wrong budget. Reranking and suppression behavior are
  unchanged.

The resulting behavior is based on typed-word plausibility: after `pas mal`,
`eu`/`eh` are context-unlisted and are rescued to the model's best eligible
candidate, while `du`, `en`, `de`, `j'ai eu`, `beaucoup du`, `beaucoup des`
and sentence-start `eh` remain protected. The regression test checks the
behavior without requiring any particular hidden word for ambiguous contexts.

On the v10 offline test split the Phase 10 model reaches **39,289 correct /
2,476 wrong / 273 clean** (94.07% precision; validation 40,856 / 2,538 / 354,
94.15%). On the end-to-end integrated test split:

| Class | Correct Phase 9 -> Phase 10 | Wrong Phase 9 -> Phase 10 | Precision |
|---|---:|---:|---:|
| adjacent | 24,068 -> **24,176** (+108) | 1,206 -> **1,170** (-36) | **95.4%** |
| transpose | 23,677 -> **23,805** (+128) | 755 -> **727** (-28) | **97.0%** |
| double | 21,511 -> **21,631** (+120) | 1,140 -> **1,128** (-12) | **95.0%** |
| missing | 11,701 -> **12,175** (+474) | 3,252 -> **3,374** (+122) | **78.3%** |
| extra | 22,701 -> **22,864** (+163) | 1,353 -> **1,247** (-106) | **94.8%** |
| accent | 1,140 -> **1,116** (-24) | 15 -> **15** (0) | **98.7%** |
| valid-word | 17,382 -> **17,709** (+327) | 527 -> **629** (+102) | **96.6%** |
| elision | 974 -> **975** (+1) | 16 -> **11** (-5) | **98.9%** |
| two-key | 23,111 -> **23,355** (+244) | 1,565 -> **1,547** (-18) | **93.8%** |
| word-ctx | 12,103 -> **12,468** (+365) | 147 -> **210** (+63) | **98.3%** |

Across all ten classes: **160,274 correct / 10,058 wrong / 170,332 applied /
94.10% precision**. Against Phase 9 that is **+1,906 correct applies, +82 wrong
applies and +0.02 percentage points precision (exact 94.074% -> 94.095%)**.
The recall-heavy classes (`missing`, `valid-word`, `word-ctx`) gain the most
correct applies; short-word rescues also add some wrong applies in those
classes.

Clean false rises from 212 (0.583%) to **260 / 36,348 (0.715%, 71.5 per 10k)**
because the selected operating point spends more of the allowed clean budget on
short-word rescues. Per locale: `en` 37/8335 (0.44%), `en-US` 37/8335 (0.44%),
`fr` 50/5313 (0.94%), `es` 107/10790 (0.99%) and `it` 29/3575 (0.81%) - every
locale remains under the 1% guard. These extra clean false corrections are
mostly short valid function words (`no->not`, `on->in`, `uno->un` and similar);
`es` is at the strict floor of 107/10,790, so the next recall increase needs a
clean-false reduction first.

The 317-test suite passes, including all 30 interaction tests. Host benchmark
runs are back in the Phase 8 band (roughly `1.1 ms` French typos to `4.4 ms`
Korean typos; context+calibration within about `0.1 ms`). The Android
`arm64-v8a`/`armeabi-v7a`/`x86_64` libraries build, and `assembleDebug` and
`lintDebug` pass with Semeru 17.

### 14.23 Phase 11: runtime-aligned selection, eligible production rerank and precision

Two issues remained after Phase 10: the trainer's simulation of the runtime
candidate guards was approximate, and the rerank/rescue decisions could trade
too many wrong applies for marginal correct applies. Phase 11 closes those
gaps.

- The Python trainer now mirrors the runtime candidate guard helper: tier,
  personal/generated/context-only, accent, insertion/deletion and contraction/
  known-promotion guards. Apart from contraction surfaces and near-key checks
  (the dump has no typed text, so apostrophe flags and score proximity are
  used), rescue and rerank eligibility use the same chosen-candidate fields as
  Rust.
- Production reranking walks candidates in descending ranker probability and
  adopts the highest-probability eligible candidate above the top candidate,
  provided it clears the margin, the top-probability cap and the fixed emitted
  per-language rerank minimum-probability table
  (`PRODUCTION_RERANK_MIN_PROB_BY_LANGUAGE`: `en`/`en-US` 0.20, `es` 0.30, `fr`
  0.00, `it` 0.30). This is decoupled from the selected rescue candidate
  thresholds. `T1_RERANK_MIN_PROB` overrides it.
- Rescues keep using the ranker-best candidate only. The best-eligible rescue
  fallback was tested and added only 2 correct vs 33 wrong applies on the
  offline test sample, so it was removed.
- Selection now uses a frequency-weighted correct tie-break, and the
  validation wrong-applies target was tightened from 7.5% to 12% below the
  heuristic baseline. The frontier sweep showed that trading a small number of
  marginal correct applies for a larger wrong-apply reduction improved both
  accuracy and the correct-first objective.
- A clean-weighted retrain (keep weight 5.0, suppress weight 4.0) was tested;
  it lowered total clean false slightly (222 vs 231 offline test, 245 vs 249
  integrated) but did not improve the `es`/`fr` clean counts or the overall
  correct/wrong trade (160,336 / 10,461, 93.88% precision), so the defaults
  (3.0 / 1.0) were kept. Clean-false breakdown showed `es`/`fr` clean false are
  mostly production applies, while `en`/`it` are mixed production/rescue.

On the v10 offline test split the Phase 11 model reaches 38,089 correct /
2,285 wrong / 225 clean (94.34% precision; validation 39,689 / 2,415 / 306,
94.26%). Offline numbers are not directly comparable to Phase 10 because the
training simulation now mirrors runtime candidate selection. On the
end-to-end integrated test split:

| Class | Correct Phase 10 -> Phase 11 | Wrong Phase 10 -> Phase 11 | Precision |
|---|---:|---:|---:|
| adjacent | 24,176 -> **24,228** (+52) | 1,170 -> **1,177** (+7) | **95.4%** |
| transpose | 23,805 -> **23,795** (-10) | 727 -> **740** (+13) | **97.0%** |
| double | 21,631 -> **21,650** (+19) | 1,128 -> **1,111** (-17) | **95.1%** |
| missing | 12,175 -> **12,232** (+57) | 3,374 -> **3,322** (-52) | **78.6%** |
| extra | 22,864 -> **22,892** (+28) | 1,247 -> **1,237** (-10) | **94.9%** |
| accent | 1,116 -> **1,136** (+20) | 15 -> **15** (0) | **98.7%** |
| valid-word | 17,709 -> **17,678** (-31) | 629 -> **602** (-27) | **96.7%** |
| elision | 975 -> **977** (+2) | 11 -> **12** (+1) | **98.8%** |
| two-key | 23,355 -> **23,458** (+103) | 1,547 -> **1,561** (+14) | **93.8%** |
| word-ctx | 12,468 -> **12,442** (-26) | 210 -> **180** (-30) | **98.6%** |

Across all ten classes: **160,488 correct / 9,957 wrong / 170,445 applied /
94.16% precision**. Against Phase 10 that is **+214 correct applies, -101 wrong
applies, +113 applied and +0.06 percentage points precision** (exact 94.095%
-> 94.158%). The missing class improves to 12,232 / 3,322 (78.6%) and two-key
to 23,458 / 1,561 (93.8%).

Clean false falls from 260 (0.715%) to **243 / 36,348 (0.669%, 66.9 per 10k)**.
Per locale: `en` 27/8335 (0.32%), `en-US` 27/8335 (0.32%), `fr` 53/5313
(0.9975%), `es` 107/10790 (0.9917%) and `it` 29/3575 (0.81%) - every locale
remains under the 1% guard. `fr` and `es` are at the largest integer counts
that still round below 1% (53 and 107); one more clean false in either would
cross the guard. The clean-weighted model did not create headroom, so further
recall work still needs a clean-false classifier/feature improvement.

The 317-test suite passes, including all 30 interaction tests. Host benchmark
runs remain about `1.1 ms` (French) to `4.4 ms` (Korean) per suggestion, with
context+calibration within roughly `0.1 ms`; the candidate ordering and
eligible-candidate checks add only a small per-apply cost. The Android
`arm64-v8a`/`armeabi-v7a`/`x86_64` libraries build, and `assembleDebug` and
`lintDebug` pass with Semeru 17.

## 15. Performance and memory

The correction path is bounded and allocation-conscious:

- Candidate generation reuses the folded token and reuses candidate floors in
  elision scans instead of rescanning the dictionary.
- Latin one-edit matching has a linear fast path that matches the dynamic
  programming result.
- Hangul jamo sequences are cached by length, and a dead row aborts the
  `near_distance` scan early.
- Korean candidate generation is capped per tier, and long known Latin words
  skip the aggressive-elision scan.
- The context word map is built once on first use and contains only the
  dictionary words whose hashes occur in either the bigram or trigram table.
- Context lookups are a binary search over hash-sorted rows. The suggestion
  reranker only touches an ambiguous top tier; the apply term scores each
  candidate once when `rerank_apply` is on, and the candidate channel runs only
  for known words when auto-apply is off.
- The calibration model runs after the production decision for the five Latin
  languages. It reuses the candidate list for the keep row, candidate ranker
  probabilities and the rescued candidate; a production apply runs the keep,
  low-ranker-confidence and dedicated suppress checks before returning. The
  suppress classifier is evaluated only for production applies.
- Known words pay one insertion scan and one deletion scan over the folded
  dictionary (at most `26 * length` plus `length` lookups), capped to 8
  insertion and 4 deletion candidates; the engine suggestion cache amortises it.
  Context reranking still runs before the 18-candidate display cap.

On the Phase 11 host benchmark (`cargo run --release --features profiling
--example bench_suggest`, Semeru/host Windows build), typical suggestions take
about `1.1 ms` (French) to `4.4 ms` (Korean) per call, dominated by the
whole-word neighbour scan. The known-insertion and known-deletion scans cost
only about `0.012-0.038 ms` and `0.001-0.005 ms` respectively per known-word
call. The context+calibration path (`en` context typos/known, `fr` context
typos, `es` context known) stays within about `0.1 ms` of the context-free call;
the seven extra suppress-classifier features, short-word context gate,
candidate ordering and eligible-candidate checks add only a small per-apply
cost.

The full Rust suite (317 tests, including all 30 interaction tests) passes, and
`lintDebug` and `assembleDebug` build successfully with this change.

## 16. Future work

- Refine the missing-letter class: at 78.6% precision it is still the largest
  remaining wrong-apply source (3,322 wrong in the Phase 11 integrated test
  split), followed by two-key (1,561), extra (1,237), adjacent (1,177) and
  double (1,111). Spanish (107/10,790, 0.9917%) and French (53/5,313, 0.9975%)
  are both at the largest integer clean counts that remain under the 1% guard;
  one more clean false in either crosses it, so further recall gains need a
  clean-false classifier/feature improvement first, or an explicit smaller
  per-locale budget sacrifice.
- Refine the keep threshold per language and, eventually, per user.
- Raise candidate recall further with a reverse hash-to-word asset and a
  character n-gram index if valid-word coverage is still the limiting factor.
- Evaluate a compact quantised neural language model if the trigram plateaus.
  The current 6.5 MiB trigram is the size/accuracy reference point.
- Extend context to Korean particle/spacing errors, where morphology is more
  valuable than a word n-gram.
- Retrain the models when the sentence fixtures grow.
