#!/usr/bin/env python3
"""Build the compact word-bigram context models from the daily sentence fixtures.

The model is intentionally tiny: it keeps the most frequent previous words and
at most eight continuations for each. Words are stored as 64-bit FNV-1a hashes
so the binary contains no strings and no vocabulary table.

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

LANGUAGES = {
    "en": DATA / "en_daily_sentences.tsv",
    "fr": DATA / "fr_daily_sentences.tsv",
    "es": DATA / "es_daily_sentences.tsv",
    "it": DATA / "it_daily_sentences.tsv",
}

MAX_CONTEXTS = 5000
MAX_CONTINUATIONS = 16
MIN_PAIR_COUNT = 2
START = "<s>"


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


def build(language, path):
    by_previous = defaultdict(Counter)
    context_counts = Counter()
    for text in read_sentences(path, held_out=False):
        previous = START
        for word in tokens(text):
            by_previous[previous][word] += 1
            context_counts[previous] += 1
            previous = word

    contexts = [START] + [
        word
        for word, _ in context_counts.most_common(MAX_CONTEXTS)
        if word != START
    ][:MAX_CONTEXTS - 1]

    rows = []
    continuations = []
    total_pairs = 0
    for context in contexts:
        counts = [
            (count, word)
            for word, count in by_previous[context].items()
            if count >= MIN_PAIR_COUNT
        ]
        if not counts:
            continue
        counts.sort(key=lambda item: (-item[0], item[1]))
        counts = counts[:MAX_CONTINUATIONS]
        total = sum(count for count, _ in counts)
        offset = len(continuations)
        for count, word in counts:
            probability = max(1, round(255 * count / total))
            continuations.append((fnv1a(word), probability))
            total_pairs += 1
        rows.append((fnv1a(context), offset, len(counts)))

    rows.sort(key=lambda row: row[0])

    buffer = bytearray()
    buffer += b"T1BG"
    buffer += struct.pack("<B3xI", 1, len(rows))
    for trace, offset, count in rows:
        buffer += struct.pack("<QIH", trace, offset, count)
    for trace, probability in continuations:
        buffer += struct.pack("<QB", trace, probability)

    OUT.mkdir(parents=True, exist_ok=True)
    target = OUT / f"{language}.bin"
    target.write_bytes(buffer)
    print(
        f"{language}: {len(rows)} contexts, {total_pairs} continuations, "
        f"{len(buffer) / 1024:.0f} KiB"
    )


def main():
    for language, path in LANGUAGES.items():
        build(language, path)


if __name__ == "__main__":
    main()
