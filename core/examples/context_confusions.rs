//! Evaluate real-word confusions on held-out sentences.
//!
//! Unlike `context_eval`, the typed token here is a valid word from a curated
//! confusion set, so the baseline usually does not auto-apply. This measures
//! whether the intended word is already in the candidate list, and whether the
//! context reranker can put it first.
//!
//! Run from `core/`:
//!
//! ```text
//! cargo run --release --example context_confusions
//! ```

use std::fs;

use type1_core::correction::SuggestContext;
use type1_core::personal::PersonalLexicon;
use type1_core::Profile;

const EN: &[&[&str]] = &[
	&["their", "there"],
	&["your", "you"],
	&["its", "it"],
	&["to", "too", "two"],
	&["affect", "effect"],
	&["then", "than"],
];
const FR: &[&[&str]] = &[
	&["a", "à"],
	&["ou", "où"],
	&["ce", "se"],
	&["la", "là"],
	&["on", "ont"],
	&["son", "sont"],
	&["peu", "peux", "peut"],
];
const ES: &[&[&str]] = &[
	&["si", "sí"],
	&["el", "él"],
	&["mas", "más"],
	&["tu", "tú"],
	&["mi", "mí"],
	&["que", "qué"],
	&["como", "cómo"],
	&["donde", "dónde"],
	&["quien", "quién"],
	&["cual", "cuál"],
	&["cuando", "cuándo"],
	&["cuanto", "cuánto"],
	&["porque", "porqué"],
];
const IT: &[&[&str]] = &[
	&["e", "è"],
	&["ne", "né"],
	&["si", "sì"],
	&["la", "là"],
	&["ho", "o"],
	&["ai", "hai"],
];

struct Stats {
	cases: usize,
	baseline_candidate: usize,
	context_candidate: usize,
	added: usize,
	baseline_top1: usize,
	context_top1: usize,
	baseline_top3: usize,
	context_top3: usize,
	fixed: usize,
	regressed: usize,
}

impl Stats {
	fn new() -> Self {
		Stats {
			cases: 0,
			baseline_candidate: 0,
			context_candidate: 0,
			added: 0,
			baseline_top1: 0,
			context_top1: 0,
			baseline_top3: 0,
			context_top3: 0,
			fixed: 0,
			regressed: 0,
		}
	}
}

enum Token {
	Start,
	Clause(char),
	Word(String),
}

fn tokens(text: &str) -> Vec<Token> {
	let mut result = Vec::new();
	let mut current = String::new();
	for character in text.chars() {
		if character.is_alphabetic() || (character == '\'' && !current.is_empty()) {
			current.push(character);
		} else {
			if !current.is_empty() {
				result.push(Token::Word(std::mem::take(&mut current)));
			}
			match character {
				',' | ';' | ':' | '¿' | '¡' => result.push(Token::Clause(character)),
				'.' | '!' | '?' | '…' => result.push(Token::Start),
				_ => {}
			}
		}
	}
	if !current.is_empty() {
		result.push(Token::Word(current));
	}
	result
}

fn rank(candidates: &[type1_core::correction::Candidate], target: &str) -> Option<usize> {
	candidates
	.iter()
	.position(|candidate| candidate.text.eq_ignore_ascii_case(target))
}

fn evaluate(
	language: &str,
	layout_id: &str,
	path: &str,
	groups: &[&[&str]],
) -> Stats {
	let profile = Profile::from_ids(layout_id, &[language]).unwrap();
	let personal = PersonalLexicon::default();
	let source = fs::read_to_string(path).unwrap();
	let mut stats = Stats::new();
	let mut sentence_index = 0usize;
	for line in source.lines() {
		if line.starts_with('#') {
			continue;
		}
		let held_out = sentence_index % 10 == 9;
		sentence_index += 1;
		if !held_out {
			continue;
		}
		let text = line.split('\t').next_back().unwrap_or("");
		let mut recent: Vec<String> = Vec::new();
		let mut question = false;
		for token in tokens(text) {
			let token = match token {
				Token::Start => {
					recent.clear();
					question = false;
					continue;
				}
				Token::Clause(character) => {
					if matches!(character, '¿' | '¡') {
						question = true;
					}
					recent.push(character.to_string());
					if recent.len() > 2 {
						recent.remove(0);
					}
					continue;
				}
				Token::Word(word) => word,
			};
			let lower = token.to_lowercase();
			let previous = recent.clone();
			let sentence_start = previous.is_empty();
			recent.push(lower.clone());
			if recent.len() > 2 {
				recent.remove(0);
			}
			let Some(group) = groups.iter().find(|group| {
				group.iter().any(|word| word.to_lowercase() == lower)
			}) else {
				continue;
			};
			for &typed in group.iter() {
				if typed.to_lowercase() == lower {
					continue;
				}
				stats.cases += 1;
				let baseline = profile.suggest(typed);
				let baseline_rank = rank(&baseline.candidates, &token);
				if baseline_rank.is_some() {
					stats.baseline_candidate += 1;
				}
				let contextual = profile.suggest_with_context(
					typed,
					&personal,
					&SuggestContext {
						previous: &previous,
						sentence_start,
						question,
						rerank_apply: false,
					},
				);
				let context_rank = rank(&contextual.candidates, &token);
				if context_rank.is_some() {
					stats.context_candidate += 1;
					if baseline_rank.is_none() {
						stats.added += 1;
					}
				}
				if baseline_rank == Some(0) {
					stats.baseline_top1 += 1;
				}
				if context_rank == Some(0) {
					stats.context_top1 += 1;
				}
				if baseline_rank.is_some_and(|rank| rank < 3) {
					stats.baseline_top3 += 1;
				}
				if context_rank.is_some_and(|rank| rank < 3) {
					stats.context_top3 += 1;
				}
				match (baseline_rank, context_rank) {
					(Some(before), Some(after)) if after < before => stats.fixed += 1,
					(Some(before), Some(after)) if after > before => stats.regressed += 1,
					(None, Some(_)) => stats.fixed += 1,
					(Some(_), None) => stats.regressed += 1,
					_ => {}
				}
			}
		}
	}
	stats
}

fn main() {
	for (language, layout, file, groups) in [
		("en", "qwerty", "tests/data/en_uk_daily_sentences.tsv", EN),
		("fr", "azerty", "tests/data/fr_daily_sentences.tsv", FR),
		("es", "qwerty", "tests/data/es_daily_sentences.tsv", ES),
		("it", "qwerty", "tests/data/it_daily_sentences.tsv", IT),
	] {
		let stats = evaluate(language, layout, file, groups);
		println!(
			"{language}: cases {}, baseline candidates {}, context candidates {} (+{} added), baseline top1/top3 {}/{}, context top1/top3 {}/{}, fixed {}, regressed {}",
			stats.cases,
			stats.baseline_candidate,
			stats.context_candidate,
			stats.added,
			stats.baseline_top1,
			stats.baseline_top3,
			stats.context_top1,
			stats.context_top3,
			stats.fixed,
			stats.regressed
		);
	}
}
