#!/usr/bin/env python3
"""Build the compact word-bigram context models.

Each language stores exactly 20,000 `(previous, next)` pairs. The selection is
coverage-first: pairs mined from ambiguous typo cases by
`core/examples/context_mine.rs` get the first 15,000 slots, then the most
frequent corpus pairs fill the rest. Pairs are stored as 64-bit hashes plus
8-bit quantised probabilities, so the binary contains no strings.

Layout:

    magic      4 bytes   b"T1BG"
    version    1 byte    1
    reserved   3 bytes
    contexts   u32      number of context rows
    rows       contexts * (u64 hash, u32 continuation offset, u16 count)
    conts      (u64 next_hash, u8 quantised probability)

Invoked from the repository root:

    python scripts/build-context-models.py
"""

import struct
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "core/tests/data"
OUT = ROOT / "core/data/context"
TARGET_PAIRS = 20_000
MINED_BUDGET = 15_000
MAX_CONTINUATIONS = 64
START = "<s>"

LANGUAGES = {
    "en": DATA / "en_daily_sentences.tsv",
    "fr": DATA / "fr_daily_sentences.tsv",
    "es": DATA / "es_daily_sentences.tsv",
    "it": DATA / "it_daily_sentences.tsv",
}


def tokens(text):
    result = []
    current = []
    for char in text:
        if char.isalpha() or (char in "'’" and current):
            current.append(char.lower())
        else:
            if current:
                result.append("".join(current).replace("’", "'"))
                current = []
    if current:
        result.append("".join(current).replace("’", "'"))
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


def build(language, path):
    by_previous = defaultdict(Counter)
    for text in read_sentences(path, held_out=False):
        previous = START
        for word in tokens(text):
            by_previous[previous][word] += 1
            previous = word

    mined = read_mined(language)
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

    buffer = bytearray()
    buffer += b"T1BG"
    buffer += struct.pack("<B3xI", 1, len(rows))
    for context, offset, count in rows:
        buffer += struct.pack("<QIH", context, offset, count)
    for word, probability in continuations:
        buffer += struct.pack("<QB", word, probability)

    OUT.mkdir(parents=True, exist_ok=True)
    target = OUT / f"{language}.bin"
    target.write_bytes(buffer)
    distinct = sum(len(counts) for counts in by_previous.values())
    print(
        f"{language}: {pair_count} pairs, {len(rows)} contexts, "
        f"{mined_used} mined pairs, {distinct} available, "
        f"{len(buffer) / 1024:.0f} KiB"
    )


def main():
    for language, path in LANGUAGES.items():
        build(language, path)


if __name__ == "__main__":
    main()
