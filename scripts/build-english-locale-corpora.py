#!/usr/bin/env python3
"""Derive locale-matched American and British daily-sentence fixtures.

The source fixture is a mixed English corpus (mostly American). Each line is
`source<TAB>id<TAB>author<TAB>text`; only the text field is rewritten. Both
outputs keep the same sentence IDs and order, so the accuracy harness measures
each locale on the same sentences with different spelling.

Invoked from the repository root:

    python scripts/build-english-locale-corpora.py
"""

import importlib.util
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "core/tests/data/en_daily_sentences.tsv"
OUTPUTS = {
	"uk": ROOT / "core/tests/data/en_uk_daily_sentences.tsv",
	"us": ROOT / "core/tests/data/en_us_daily_sentences.tsv",
}

WORD = re.compile(r"[A-Za-z]+(?:['’][A-Za-z]+)?")


def load_context():
	spec = importlib.util.spec_from_file_location(
		"build_context_models", ROOT / "scripts" / "build-context-models.py"
	)
	module = importlib.util.module_from_spec(spec)
	spec.loader.exec_module(module)
	return module


def match_case(source, replacement):
	if source.isupper():
		return replacement.upper()
	if source[:1].isupper():
		return replacement[:1].upper() + replacement[1:]
	return replacement.lower()


def convert_word(word, normalize):
	base, apostrophe, rest = word.replace("’", "'").partition("'")
	converted = normalize(base.lower())
	return match_case(base, converted) + apostrophe + rest


def convert_text(text, normalize):
	return WORD.sub(lambda match: convert_word(match.group(0), normalize), text)


def main() -> int:
	context = load_context()
	lines = SOURCE.read_text(encoding="utf-8").splitlines()
	for variety, normalize in (
		("uk", context.to_british),
		("us", context.to_american),
	):
		output = []
		changed = 0
		for line in lines:
			if line.startswith("#") or "\t" not in line:
				output.append(line)
				continue
			parts = line.split("\t")
			converted = convert_text(parts[-1], normalize)
			if converted != parts[-1]:
				changed += 1
			parts[-1] = converted
			output.append("\t".join(parts))
		path = OUTPUTS[variety]
		path.write_text("\n".join(output) + "\n", encoding="utf-8", newline="\n")
		print(f"{variety}: {len(output)} lines, {changed} rewritten, {path.stat().st_size} bytes")
	return 0


if __name__ == "__main__":
	raise SystemExit(main())
