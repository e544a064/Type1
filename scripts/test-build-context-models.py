#!/usr/bin/env python3
"""Regression checks for the context-model spelling normalization."""

import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_CONTEXT = ROOT / "scripts" / "build-context-models.py"


def load_builder():
	spec = importlib.util.spec_from_file_location(
		"build_context_models", BUILD_CONTEXT
	)
	module = importlib.util.module_from_spec(spec)
	spec.loader.exec_module(module)
	return module


def main() -> int:
	module = load_builder()
	cases = {
		"colour": "color",
		"colours": "colors",
		"favourite": "favorite",
		"realise": "realize",
		"realisation": "realization",
		"analyse": "analyze",
		"apologise": "apologize",
		"travelled": "traveled",
		"travelling": "traveling",
		"traveller": "traveler",
		"travellers": "travelers",
		"centre": "center",
		"theatre": "theater",
		"defence": "defense",
		# Keep-both and genuinely shared spellings must not be rewritten.
		"grey": "grey",
		"programme": "programme",
		"advertise": "advertise",
		"promise": "promise",
		"called": "called",
		"controlled": "controlled",
	}
	for word, expected in cases.items():
		actual = module.to_american(word)
		assert actual == expected, f"{word}: expected {expected}, got {actual}"
	assert module.american_token("favourite's") == "favorite's"
	assert module.american_token("doctor's") == "doctor's"
	uk_cases = {
		"color": "colour",
		"favorite": "favourite",
		"traveled": "travelled",
		"canceled": "cancelled",
		"realize": "realise",
		"analyze": "analyse",
		"center": "centre",
		"organize": "organise",
		"apologize": "apologise",
		"defense": "defence",
		"gray": "gray",
		"program": "program",
		"advertise": "advertise",
		"promise": "promise",
		"called": "called",
	}
	for word, expected in uk_cases.items():
		actual = module.to_british(word)
		assert actual == expected, f"{word}: expected {expected}, got {actual}"
	assert module.british_token("favorite's") == "favourite's"
	print(
		f"context spelling normalization: {len(cases)} US, "
		f"{len(uk_cases)} UK cases"
	)
	return 0


if __name__ == "__main__":
	raise SystemExit(main())
