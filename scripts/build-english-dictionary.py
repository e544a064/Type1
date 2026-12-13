#!/usr/bin/env python3
"""Regenerate the English dictionaries from the full wordfreq list (CC BY-SA 4.0).

The full wordfreq list is exported by ``scripts/export-wordfreq.py``:

     python scripts/export-wordfreq.py path\\to\\wf.json
     python scripts/build-english-dictionary.py path\\to\\wf.json

By default the list is converted to British spellings into
``core/data/en.tsv``: common American variants are dropped in favour of their
British form, while words that are valid in both varieties (meter/metre,
program/programme, ...) are kept. ``--variety us`` mirrors the same rules to
produce ``core/data/en_us.tsv``: British variants are dropped in favour of
their American form, and the ``KEEP_BOTH`` concepts remain valid in both.
The American -or families are handled by an explicit base/suffix table, never
by a substring rule, so words such as more, morning, doctor and error are left
alone.
"""

import argparse
import json
import math
import os
import re
from pathlib import Path

WORD_RE = re.compile(r"^[a-z]{1,31}$")
DEFAULT_COUNT = 0

KEEP_BOTH = {
	"meter", "meters", "program", "programs", "tire", "tires", "draft",
	"drafts", "check", "checks", "license", "licenses", "practice",
	"practices", "curb", "curbs", "gray", "grays", "aging", "ax", "axe",
	"mom", "moms", "math", "rigor", "rigors",
}

CURATED = [
	("center", "centre"),
	("centers", "centres"),
	("centered", "centred"),
	("centering", "centring"),
	("theater", "theatre"),
	("theaters", "theatres"),
	("amphitheater", "amphitheatre"),
	("amphitheaters", "amphitheatres"),
	("liter", "litre"),
	("liters", "litres"),
	("fiber", "fibre"),
	("fibers", "fibres"),
	("somber", "sombre"),
	("caliber", "calibre"),
	("calibers", "calibres"),
	("saber", "sabre"),
	("sabers", "sabres"),
	("scepter", "sceptre"),
	("scepters", "sceptres"),
	("specter", "spectre"),
	("specters", "spectres"),
	("meager", "meagre"),
	("sepulcher", "sepulchre"),
	("sepulchers", "sepulchres"),
	("louver", "louvre"),
	("louvers", "louvres"),
	("maneuver", "manoeuvre"),
	("maneuvers", "manoeuvres"),
	("maneuvered", "manoeuvred"),
	("maneuvering", "manoeuvring"),
	("maneuverable", "manoeuvrable"),
	("dialog", "dialogue"),
	("dialogs", "dialogues"),
	("catalog", "catalogue"),
	("catalogs", "catalogues"),
	("analog", "analogue"),
	("analogs", "analogues"),
	("monolog", "monologue"),
	("monologs", "monologues"),
	("travelog", "travelogue"),
	("travelogs", "travelogues"),
	("epilog", "epilogue"),
	("epilogs", "epilogues"),
	("prolog", "prologue"),
	("prologs", "prologues"),
	("demagog", "demagogue"),
	("pedagog", "pedagogue"),
	("synagog", "synagogue"),
	("aluminum", "aluminium"),
	("jewelry", "jewellery"),
	("pajamas", "pyjamas"),
	("omelet", "omelette"),
	("omelets", "omelettes"),
	("mustache", "moustache"),
	("mustaches", "moustaches"),
	("skeptic", "sceptic"),
	("skeptics", "sceptics"),
	("skeptical", "sceptical"),
	("skepticism", "scepticism"),
	("plow", "plough"),
	("plows", "ploughs"),
	("plowed", "ploughed"),
	("plowing", "ploughing"),
	("mold", "mould"),
	("molds", "moulds"),
	("molded", "moulded"),
	("molding", "moulding"),
	("smolder", "smoulder"),
	("smolders", "smoulders"),
	("smoldered", "smouldered"),
	("smoldering", "smouldering"),
	("behoove", "behove"),
	("behooves", "behoves"),
	("behooved", "behoved"),
	("fulfill", "fulfil"),
	("fulfills", "fulfils"),
	("fulfillment", "fulfilment"),
	("enroll", "enrol"),
	("enrolls", "enrols"),
	("enrollment", "enrolment"),
	("enrollments", "enrolments"),
	("skillful", "skilful"),
	("skillfully", "skilfully"),
	("skillfulness", "skilfulness"),
	("willful", "wilful"),
	("willfully", "wilfully"),
	("willfulness", "wilfulness"),
	("installment", "instalment"),
	("installments", "instalments"),
	("marvelous", "marvellous"),
	("marvelously", "marvellously"),
	("license", "licence"),
	("licenses", "licences"),
	("practice", "practise"),
	("practices", "practises"),
	("program", "programme"),
	("programs", "programmes"),
	("meter", "metre"),
	("meters", "metres"),
	("tire", "tyre"),
	("tires", "tyres"),
	("draft", "draught"),
	("drafts", "draughts"),
	("check", "cheque"),
	("checks", "cheques"),
	("curb", "kerb"),
	("curbs", "kerbs"),
	("gray", "grey"),
	("aging", "ageing"),
	("ax", "axe"),
	("mom", "mum"),
	("math", "maths"),
	("rigor", "rigour"),
]

# American -or spellings that become British -our. The base must be listed
# explicitly: a substring check would also rewrite doctor, error, motor, more,
# morning, horse and born.
OR_BASES = {
	"color": "colour",
	"favor": "favour",
	"honor": "honour",
	"labor": "labour",
	"neighbor": "neighbour",
	"behavior": "behaviour",
	"flavor": "flavour",
	"harbor": "harbour",
	"armor": "armour",
	"rumor": "rumour",
	"vapor": "vapour",
	"vigor": "vigour",
	"odor": "odour",
	"humor": "humour",
	"savior": "saviour",
	"savor": "savour",
	"tumor": "tumour",
	"valor": "valour",
	"candor": "candour",
	"ardor": "ardour",
	"clamor": "clamour",
	"demeanor": "demeanour",
	"fervor": "fervour",
	"rancor": "rancour",
	"splendor": "splendour",
	"succor": "succour",
	"endeavor": "endeavour",
	"parlor": "parlour",
	"glamor": "glamour",
	"rigor": "rigour",
}

# Only suffixes that produce correct British forms across the bases above.
# In particular, keep humorous, vigorous, glamorous, honorary, laboratory,
# laborious and honorific out of this table.
OR_SUFFIXES = (
	"",
	"s",
	"ed",
	"ing",
	"ings",
	"er",
	"ers",
	"ant",
	"ants",
	"ful",
	"fully",
	"fulness",
	"less",
	"lessly",
	"lessness",
	"ite",
	"ites",
	"itism",
	"itisms",
	"able",
	"ably",
	"ability",
	"abilities",
	"ation",
	"ations",
	"ative",
	"atively",
	"hood",
	"hoods",
	"ly",
	"liness",
	"al",
	"ally",
	"ism",
	"isms",
	"ist",
	"ists",
	"istic",
	"y",
	"ies",
)

IZE_SUFFIXES = (
	"izations",
	"ization",
	"izable",
	"izers",
	"izer",
	"izing",
	"ized",
	"izes",
	"ize",
)
YZE_SUFFIXES = ("yzed", "yzing", "yzes", "yze")
L_SUFFIXES = ("ed", "ing", "er", "ers")

# Verbs whose final -l is doubled in British but single in American spelling.
# The rule is curated rather than a generic suffix pass: a generic pass also
# pairs distinct words such as filed/filled, ruling/rulling and piled/pilled.
DOUBLE_L_STEMS = (
	"travel", "cancel", "model", "label", "signal", "level", "fuel",
	"total", "tunnel", "channel", "dial", "shovel", "jewel", "counsel",
	"quarrel", "spiral", "unravel", "refuel", "remodel", "duel", "gruel",
	"marvel", "enamel", "marshal", "pedal", "bevel", "carol", "chisel",
	"devil", "gambol", "grovel", "imperil", "initial", "panel", "revel",
	"shrivel", "snivel", "stencil", "swivel", "trammel", "trowel",
	"victual", "yodel",
)
DOUBLE_L = tuple(
	(stem + suffix, stem + "l" + suffix)
	for stem in DOUBLE_L_STEMS
	for suffix in L_SUFFIXES
)


def load_frequencies(path: Path) -> dict[str, float]:
	freq: dict[str, float] = {}
	with path.open(encoding="utf-8") as source:
		rows = json.load(source)
	for row in rows:
		word = str(row[0]).lower()
		if not WORD_RE.match(word):
			continue
		log_freq = float(row[1])
		if log_freq >= 0:
			continue
		if word not in freq or freq[word] < log_freq:
			freq[word] = log_freq
	return freq


def build(freq: dict[str, float], variety: str = "uk") -> dict[str, float]:
	drop: set[str] = set()
	boost: dict[str, float] = {}

	def promote(
		american: str, british: str, *, add: bool = False, choose_frequent: bool = False
	) -> None:
		if variety == "us":
			keep, source = american, british
			# The source also contains rare -ize/-yse variants such as
			# `advertize`; keep the more frequent form so the standard
			# American spelling is not displaced by the rare one.
			if choose_frequent and (
				freq.get(british, float("-inf")) > freq.get(american, float("-inf"))
			):
				keep, source = british, american
		else:
			keep, source = british, american
		if source not in freq:
			return
		if keep not in freq:
			if not add:
				return
			freq[keep] = freq[source]
		elif freq[keep] < freq[source]:
			freq[keep] = freq[source]
		# Keep both spellings for concepts the American form already covers in
		# British English (meter/metre, program/programme, ...).
		if american not in KEEP_BOTH:
			drop.add(source)

	for american, british in OR_BASES.items():
		promote(american, british, add=True)
		for suffix in OR_SUFFIXES:
			if suffix:
				promote(american + suffix, british + suffix)

	for word in list(freq):
		for suffix in IZE_SUFFIXES:
			if word.endswith(suffix) and len(word) >= len(suffix) + 3:
				stem = word[: -len(suffix)]
				promote(word, stem + suffix.replace("z", "s"), choose_frequent=True)
		for suffix in YZE_SUFFIXES:
			if word.endswith(suffix) and len(word) >= len(suffix) + 3:
				stem = word[: -len(suffix)]
				promote(word, stem + suffix.replace("z", "s"), choose_frequent=True)
		if re.match(r"^(defen|offen|preten)se(s)?$", word):
			promote(word, word[:-2] + "ce", choose_frequent=True)
		if variety == "uk":
			for suffix in L_SUFFIXES:
				if word.endswith(suffix):
					stem = word[: -len(suffix)]
					if len(stem) >= 3 and stem.endswith("l") and not stem.endswith("ll"):
						promote(word, stem + "l" + suffix)

	for word in drop:
		freq.pop(word, None)
	for word, value in boost.items():
		if word not in freq or freq[word] < value:
			freq[word] = value

	drop.clear()
	for american, british in CURATED:
		promote(american, british, add=True)
	if variety == "us":
		# The American list drops the British double-l forms only for the
		# curated verbs; everything else keeps both spellings.
		for american, british in DOUBLE_L:
			promote(american, british, add=True)
	for word in drop:
		freq.pop(word, None)
	return freq


def write_dictionary(freq: dict[str, float], path: Path, count: int) -> int:
	ranked = sorted(freq.items(), key=lambda item: (-item[1], item[0]))
	selected = ranked[:count] if count > 0 else ranked
	lines = []
	for word, log_freq in selected:
		per_million = math.exp(log_freq) * 1_000_000
		score = round(math.log(per_million + 1) * 100)
		# English always capitalises the pronoun.
		display = "I" if word == "i" else word
		lines.append(f"{display}\t{score}\t0")
	path.parent.mkdir(parents=True, exist_ok=True)
	path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
	return len(selected)


def main() -> int:
	root = Path(__file__).resolve().parent.parent
	default_source = (
		Path(os.environ.get("TEMP", "."))
		/ "opencode"
		/ "wordfreq"
		/ "wf.json"
	)
	parser = argparse.ArgumentParser(description="Build the English dictionaries.")
	parser.add_argument("source", nargs="?", default=str(default_source))
	parser.add_argument("count", nargs="?", type=int, default=DEFAULT_COUNT)
	parser.add_argument("--variety", choices=("uk", "us"), default="uk")
	parser.add_argument("--output")
	args = parser.parse_args()
	output = (
		Path(args.output)
		if args.output
		else root / "core" / "data" / ("en.tsv" if args.variety == "uk" else "en_us.tsv")
	)
	freq = build(load_frequencies(Path(args.source)), args.variety)
	written = write_dictionary(freq, output, args.count)
	print(f"entries: {written}")
	print(f"size: {output.stat().st_size} bytes")
	return 0


if __name__ == "__main__":
	raise SystemExit(main())
