#!/usr/bin/env python3
"""Build the Korean daily-life sentence fixture.

The source is the single-turn dialogue extraction of the National Institute of
Korean Language's Basic Korean Dictionary (한국어기초사전):

    https://github.com/songys/single_turn_dialogue

The fixture keeps one cleaned dialogue turn per line. The dictionary and the
extraction are CC BY-SA 2.0 KR; see `core/tests/data/NOTICE.md`.

Usage:

    python scripts/build-korean-dialogue-corpus.py [source.csv]
"""

import csv
import io
import re
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "core" / "tests" / "data" / "korean_daily_sentences.txt"
SOURCE = (
	"https://raw.githubusercontent.com/songys/single_turn_dialogue/main/"
	"single_turn_dialogue10141.csv"
)

PREFIX = re.compile(r"^\s*[가나A-Z]\s*[:：]\s*")


def read_source(source: str) -> bytes:
	if source.startswith(("http://", "https://")):
		with urllib.request.urlopen(source) as response:
			return response.read()
	return Path(source).read_bytes()


def main() -> int:
	source = sys.argv[1] if len(sys.argv) > 1 else SOURCE
	text = read_source(source).decode("utf-8-sig")
	rows = list(csv.reader(io.StringIO(text)))

	seen = set()
	lines = []
	for row in rows[1:]:
		if len(row) < 3 or not row[1].strip() or not row[2].strip():
			continue
		for turn in row[1:3]:
			turn = PREFIX.sub("", turn.strip())
			turn = " ".join(turn.split())
			if turn and turn not in seen:
				seen.add(turn)
				lines.append(turn)

	OUT.parent.mkdir(parents=True, exist_ok=True)
	OUT.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
	print(f"{OUT.relative_to(ROOT)}: {len(lines)} sentences")
	return 0


if __name__ == "__main__":
	raise SystemExit(main())
