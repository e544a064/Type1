#!/usr/bin/env python3
"""Build the compact word-bigram and word-trigram context models.

Each language stores about 20,000 `(previous, next)` bigram pairs and a pruned
trigram table. Selection is coverage-first: pairs mined from ambiguous typo
cases by `core/examples/context_mine.rs` get the first slots, then the most
frequent corpus pairs fill the rest. Pairs are stored as 64-bit hashes plus
8-bit quantised probabilities, so the binary contains no strings.

British and American English are built from their locale-matched daily-sentence
fixtures (`en_uk_daily_sentences.tsv` and `en_us_daily_sentences.tsv`); the
mined pairs are normalized to the matching spelling. The other language models
are unchanged.

The token stream keeps `, ; : ¿ ¡` as context tokens and resets at
`. ! ? …`. Clause contexts are guaranteed a slot with their most frequent
continuations so question rows are never crowded out by mined utility words.

Bigram layout:

    magic      4 bytes   b"T1BG"
    version    1 byte    1
    reserved   3 bytes
    contexts   u32      number of context rows
    rows       contexts * (u64 hash, u32 continuation offset, u16 count)
    conts      (u64 next_hash, u8 quantised probability)

The trigram file uses the same layout with magic `T1TG`. Its context hash is
FNV-1a over `previous2 + "\\x1f" + previous1`.

Invoked from the repository root:

    python scripts/build-context-models.py
"""

import importlib.util
import struct
from collections import Counter, defaultdict
from functools import lru_cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "core/tests/data"
OUT = ROOT / "core/data/context"
TARGET_PAIRS = 20_000
MINED_BUDGET = 15_000
MAX_CONTINUATIONS = 64
TRIGRAM_TARGET_PAIRS = 100_000
TRIGRAM_MINED_BUDGET = 40_000
TRIGRAM_MAX_CONTINUATIONS = 16
PUNCTUATION_BUDGET = 4_000
TRIGRAM_PUNCTUATION_BUDGET = 20_000
START = "<s>"

LANGUAGES = {
    "en": DATA / "en_uk_daily_sentences.tsv",
    "en-US": DATA / "en_us_daily_sentences.tsv",
    "fr": DATA / "fr_daily_sentences.tsv",
    "es": DATA / "es_daily_sentences.tsv",
    "it": DATA / "it_daily_sentences.tsv",
}


CLAUSE_PUNCTUATION = set(",;:¿¡")
SENTENCE_PUNCTUATION = set(".!?…")


def load_builder():
    spec = importlib.util.spec_from_file_location(
        "build_english_dictionary", ROOT / "scripts" / "build-english-dictionary.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def read_dictionary_words(path):
    words = set()
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            word = line.split("\t", 1)[0].strip().lower()
            if word:
                words.add(word)
    return words


BUILDER = load_builder()
US_WORDS = read_dictionary_words(ROOT / "core/data/en_us.tsv")
UK_WORDS = read_dictionary_words(ROOT / "core/data/en.tsv")

# Exact British -> American pairs the dictionary builder knows about.
UK_TO_US = {}
for _american, _british in BUILDER.CURATED:
    UK_TO_US[_british] = _american
for _american, _british in BUILDER.OR_BASES.items():
    for _suffix in BUILDER.OR_SUFFIXES:
        UK_TO_US[_british + _suffix] = _american + _suffix

# The mirror, American -> British.
US_TO_UK = {}
for _american, _british in BUILDER.CURATED:
    US_TO_UK[_american] = _british
for _american, _british in BUILDER.OR_BASES.items():
    for _suffix in BUILDER.OR_SUFFIXES:
        US_TO_UK[_american + _suffix] = _british + _suffix
for _american, _british in BUILDER.DOUBLE_L:
    US_TO_UK[_american] = _british

IZE_ENDINGS = (
    ("isations", "izations"),
    ("isation", "ization"),
    ("ising", "izing"),
    ("ised", "ized"),
    ("isers", "izers"),
    ("iser", "izer"),
    ("ises", "izes"),
    ("ise", "ize"),
)
YZE_ENDINGS = (
    ("ysing", "yzing"),
    ("ysed", "yzed"),
    ("yses", "yzes"),
    ("yse", "yze"),
)
ENCE_ENDINGS = (("ences", "enses"), ("ence", "ense"))
L_ENDINGS = ("llings", "lling", "llers", "ller", "lled")

ISE_ENDINGS = (
    ("izations", "isations"),
    ("ization", "isation"),
    ("izing", "ising"),
    ("ized", "ised"),
    ("izers", "isers"),
    ("izer", "iser"),
    ("izes", "ises"),
    ("ize", "ise"),
)
YSE_ENDINGS = (
    ("yzing", "ysing"),
    ("yzed", "ysed"),
    ("yzes", "yses"),
    ("yze", "yse"),
)
ENCE_UK_ENDINGS = (("enses", "ences"), ("ense", "ence"))


@lru_cache(maxsize=None)
def to_american(word):
    """Map a British surface form to the American form the en-US list uses."""
    if word in US_WORDS:
        return word
    mapped = UK_TO_US.get(word)
    if mapped is not None and mapped in US_WORDS:
        return mapped
    candidates = []
    for ending, replacement in IZE_ENDINGS:
        if word.endswith(ending):
            candidates.append(word[: -len(ending)] + replacement)
    for ending, replacement in YZE_ENDINGS:
        if word.endswith(ending):
            candidates.append(word[: -len(ending)] + replacement)
    if word.startswith(("defen", "offen", "preten")):
        for ending, replacement in ENCE_ENDINGS:
            if word.endswith(ending):
                candidates.append(word[: -len(ending)] + replacement)
    for ending in L_ENDINGS:
        if word.endswith(ending):
            candidates.append(word[: -len(ending)] + ending[1:])
    for candidate in candidates:
        if candidate in US_WORDS:
            return candidate
    return word


def american_token(token):
    if not token.replace("'", "").isalpha():
        return token
    base, apostrophe, rest = token.partition("'")
    return to_american(base) + apostrophe + rest


@lru_cache(maxsize=None)
def to_british(word):
    """Map an American surface form to the British form the en list uses."""
    if word in UK_WORDS:
        return word
    mapped = US_TO_UK.get(word)
    if mapped is not None and mapped in UK_WORDS:
        return mapped
    candidates = []
    for ending, replacement in ISE_ENDINGS:
        if word.endswith(ending):
            candidates.append(word[: -len(ending)] + replacement)
    for ending, replacement in YSE_ENDINGS:
        if word.endswith(ending):
            candidates.append(word[: -len(ending)] + replacement)
    if word.startswith(("defen", "offen", "preten")):
        for ending, replacement in ENCE_UK_ENDINGS:
            if word.endswith(ending):
                candidates.append(word[: -len(ending)] + replacement)
    for candidate in candidates:
        if candidate in UK_WORDS:
            return candidate
    return word


def british_token(token):
    if not token.replace("'", "").isalpha():
        return token
    base, apostrophe, rest = token.partition("'")
    return to_british(base) + apostrophe + rest


def tokens(text, normalize=None):
    result = []
    current = []
    for char in text:
        if char.isalpha() or (char in "'’" and current):
            current.append(char.lower())
        else:
            if current:
                word = "".join(current).replace("’", "'")
                result.append(normalize(word) if normalize else word)
                current = []
            if char in CLAUSE_PUNCTUATION:
                result.append(char)
            elif char in SENTENCE_PUNCTUATION:
                result.append(START)
    if current:
        word = "".join(current).replace("’", "'")
        result.append(normalize(word) if normalize else word)
    return result


def fnv1a(text):
    value = 0xCBF29CE484222325
    for byte in text.encode("utf-8"):
        value ^= byte
        value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return value


def read_sentences(path, held_out):
    index = 0
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            if line.startswith("#"):
                continue
            text = line.rstrip("\n").split("\t")[-1]
            if (index % 10 == 9) == held_out:
                yield text
            index += 1


def read_mined(language):
    path = OUT / f"mined-{language}.tsv"
    counts = Counter()
    if not path.exists():
        return counts
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            parts = line.rstrip("\n").split("\t")
            if len(parts) == 2:
                counts[(parts[0], parts[1])] += 1
    return counts


def read_mined_trigrams(language):
    path = OUT / f"mined-{language}-tri.tsv"
    counts = Counter()
    if not path.exists():
        return counts
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            parts = line.rstrip("\n").split("\t")
            if len(parts) == 3:
                counts[(parts[0], parts[1], parts[2])] += 1
    return counts


def write_table(path, magic, rows, continuations):
    buffer = bytearray()
    buffer += magic
    buffer += struct.pack("<B3xI", 1, len(rows))
    for context, offset, count in rows:
        buffer += struct.pack("<QIH", context, offset, count)
    for word, probability in continuations:
        buffer += struct.pack("<QB", word, probability)
    path.write_bytes(buffer)
    return len(buffer)


def build(language, path, mined_language=None, normalize=None):
    by_previous = defaultdict(Counter)
    for text in read_sentences(path, held_out=False):
        previous = START
        for token in tokens(text, normalize):
            if token == START:
                previous = START
                continue
            if token in CLAUSE_PUNCTUATION:
                previous = token
                continue
            by_previous[previous][token] += 1
            previous = token

    mined = read_mined(mined_language or language)
    selected = {}
    per_context = Counter()

    def add(context, word):
        counts = by_previous.get(context)
        if not counts or word not in counts:
            return False
        if per_context[context] >= MAX_CONTINUATIONS:
            return False
        words = selected.setdefault(context, set())
        if word in words:
            return False
        words.add(word)
        per_context[context] += 1
        return True

    mined_used = 0
    selected_count = 0
    for (context, word), _ in mined.most_common(MINED_BUDGET):
        if selected_count >= MINED_BUDGET:
            break
        if normalize:
            context = normalize(context)
            word = normalize(word)
        if add(context, word):
            mined_used += 1
            selected_count += 1

    frequency = []
    for context, counts in by_previous.items():
        for word, count in counts.items():
            frequency.append((count, context, word))
    frequency.sort(key=lambda item: (-item[0], item[1], item[2]))

    for _, context, word in frequency:
        if selected_count >= TARGET_PAIRS:
            break
        if add(context, word):
            selected_count += 1

    punctuation_used = 0
    for context in sorted(CLAUSE_PUNCTUATION):
        counts = by_previous.get(context)
        if not counts:
            continue
        selected[context] = set()
        per_context[context] = 0
        for word, _ in counts.most_common(MAX_CONTINUATIONS):
            if punctuation_used >= PUNCTUATION_BUDGET:
                break
            if add(context, word):
                punctuation_used += 1

    rows = []
    continuations = []
    pair_count = 0
    for context in sorted(selected):
        words = selected[context]
        counts = by_previous.get(context)
        if not counts:
            continue
        total = sum(counts.values())
        if total == 0:
            continue
        entries = sorted(
            ((counts[word], word) for word in words if word in counts),
            key=lambda item: (-item[0], item[1]),
        )
        if not entries:
            continue
        offset = len(continuations)
        for count, word in entries:
            probability = max(1, round(255 * count / total))
            continuations.append((fnv1a(word), probability))
            pair_count += 1
        rows.append((fnv1a(context), offset, len(entries)))

    rows.sort(key=lambda row: row[0])
    OUT.mkdir(parents=True, exist_ok=True)
    size = write_table(OUT / f"{language}.bin", b"T1BG", rows, continuations)
    distinct = sum(len(counts) for counts in by_previous.values())
    print(
        f"{language}: {pair_count} bigram pairs, {len(rows)} contexts, "
        f"{mined_used} mined pairs, {distinct} available, {size / 1024:.0f} KiB"
    )


def build_trigram(language, path, mined_language=None, normalize=None):
    by_context = defaultdict(Counter)
    for text in read_sentences(path, held_out=False):
        previous2 = START
        previous1 = START
        for token in tokens(text, normalize):
            if token == START:
                previous2 = START
                previous1 = START
                continue
            if token in CLAUSE_PUNCTUATION:
                previous2 = previous1
                previous1 = token
                continue
            if previous2 != START and previous1 != START:
                by_context[(previous2, previous1)][token] += 1
            previous2 = previous1
            previous1 = token

    mined = read_mined_trigrams(mined_language or language)
    selected = {}
    per_context = Counter()

    def add(context, word):
        counts = by_context.get(context)
        if not counts or word not in counts:
            return False
        if per_context[context] >= TRIGRAM_MAX_CONTINUATIONS:
            return False
        words = selected.setdefault(context, set())
        if word in words:
            return False
        words.add(word)
        per_context[context] += 1
        return True

    mined_used = 0
    selected_count = 0
    for (previous2, previous1, word), _ in mined.most_common(TRIGRAM_MINED_BUDGET):
        if selected_count >= TRIGRAM_MINED_BUDGET:
            break
        if normalize:
            previous2 = normalize(previous2)
            previous1 = normalize(previous1)
            word = normalize(word)
        if add((previous2, previous1), word):
            mined_used += 1
            selected_count += 1

    frequency = []
    for context, counts in by_context.items():
        for word, count in counts.items():
            frequency.append((count, context[0], context[1], word))
    frequency.sort(key=lambda item: (-item[0], item[1], item[2], item[3]))

    for _, previous2, previous1, word in frequency:
        if selected_count >= TRIGRAM_TARGET_PAIRS:
            break
        if add((previous2, previous1), word):
            selected_count += 1

    punctuation_contexts = [
        (sum(counts.values()), context)
        for context, counts in by_context.items()
        if any(token in CLAUSE_PUNCTUATION for token in context)
    ]
    punctuation_contexts.sort(key=lambda item: (-item[0], item[1]))
    punctuation_used = 0
    for _, context in punctuation_contexts:
        if punctuation_used >= TRIGRAM_PUNCTUATION_BUDGET:
            break
        counts = by_context[context]
        selected[context] = set()
        per_context[context] = 0
        for word, _ in counts.most_common(TRIGRAM_MAX_CONTINUATIONS):
            if punctuation_used >= TRIGRAM_PUNCTUATION_BUDGET:
                break
            if add(context, word):
                punctuation_used += 1

    rows = []
    continuations = []
    pair_count = 0
    for context in sorted(selected):
        words = selected[context]
        counts = by_context.get(context)
        if not counts:
            continue
        total = sum(counts.values())
        if total == 0:
            continue
        entries = sorted(
            ((counts[word], word) for word in words if word in counts),
            key=lambda item: (-item[0], item[1]),
        )
        if not entries:
            continue
        offset = len(continuations)
        for count, word in entries:
            probability = max(1, round(255 * count / total))
            continuations.append((fnv1a(word), probability))
            pair_count += 1
        rows.append((fnv1a(f"{context[0]}\x1f{context[1]}"), offset, len(entries)))

    rows.sort(key=lambda row: row[0])
    OUT.mkdir(parents=True, exist_ok=True)
    size = write_table(
        OUT / f"{language}.tri.bin", b"T1TG", rows, continuations
    )
    distinct = sum(len(counts) for counts in by_context.values())
    print(
        f"{language}: {pair_count} trigram pairs, {len(rows)} contexts, "
        f"{mined_used} mined pairs, {distinct} available, {size / 1024:.0f} KiB"
    )


def main():
    for language, path in LANGUAGES.items():
        if language in ("en", "en-US"):
            continue
        build(language, path)
        build_trigram(language, path)
    # English locales use their own canonical corpus; the mined pairs are
    # converted to the matching spelling.
    build("en", LANGUAGES["en"], "en", british_token)
    build_trigram("en", LANGUAGES["en"], "en", british_token)
    build("en-US", LANGUAGES["en-US"], "en", american_token)
    build_trigram("en-US", LANGUAGES["en-US"], "en", american_token)


if __name__ == "__main__":
    main()
