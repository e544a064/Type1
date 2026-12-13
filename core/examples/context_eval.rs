//! Measure whether sentence bigrams improve suggestion order on held-out
//! sentences. Run from `core/` with:
//!
//! ```text
//! cargo run --release --example context_eval
//! ```

use std::fs;

use type1_core::context;
use type1_core::correction::SuggestContext;
use type1_core::layout;
use type1_core::personal::PersonalLexicon;
use type1_core::Profile;

struct Stats {
	eligible: usize,
	rows_present: usize,
	rows_missing: usize,
	targets_present: usize,
	targets_missing: usize,
	auto_applied: usize,
	auto_correct: usize,
	auto_wrong: usize,
	auto_kept: usize,
	auto_lost: usize,
	auto_fixed: usize,
	auto_still_wrong: usize,
	evaluated: usize,
	baseline_top1: usize,
	context_top1: usize,
	baseline_top3: usize,
	context_top3: usize,
	reordered: usize,
	improved: usize,
	regressed: usize,
}

impl Stats {
	fn new() -> Self {
		Stats {
			eligible: 0,
			rows_present: 0,
			rows_missing: 0,
			targets_present: 0,
			targets_missing: 0,
			auto_applied: 0,
			auto_correct: 0,
			auto_wrong: 0,
			auto_kept: 0,
			auto_lost: 0,
			auto_fixed: 0,
			auto_still_wrong: 0,
			evaluated: 0,
			baseline_top1: 0,
			context_top1: 0,
			baseline_top3: 0,
			context_top3: 0,
			reordered: 0,
			improved: 0,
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

fn one_key_typo(word: &str, letters: &[char]) -> Option<String> {
	let mut chars: Vec<char> = word.chars().collect();
	let index = chars.iter().position(|c| c.is_ascii_lowercase())?;
	let key = letters.iter().position(|c| *c == chars[index])?;
	let mut target = key + 1;
	while target < letters.len() && letters[target] == chars[index] {
		target += 1;
	}
	if target >= letters.len() {
		target = key.saturating_sub(1);
	}
	if target == key {
		return None;
	}
	chars[index] = letters[target];
	Some(chars.into_iter().collect())
}

fn rank(candidates: &[type1_core::correction::Candidate], target: &str) -> Option<usize> {
	candidates
	. iter()
	. position(|candidate| candidate.text.eq_ignore_ascii_case(target))
}

fn evaluate(language: &str, layout_id: &str, path: &str) -> Stats {
	let profile = Profile::from_ids(layout_id, &[language]).unwrap();
	let personal = PersonalLexicon::default();
	let letters: Vec<char> = (
		layout::find(layout_id)
		. unwrap()
		. letters
		. iter()
		. filter_map(|letter| letter.commit.chars().next())
		. collect()
	);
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
		let text = line.split('\t').last().unwrap_or("");
		let mut recent: Vec<String> = Vec::new();
		let mut question = false;
		for token in tokens(text) {
			let target = match token {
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
			let previous = recent.clone();
			let sentence_start = previous.is_empty();
			recent.push(target.clone());
			if recent.len() > 2 {
				recent.remove(0);
			}
			if target.chars().count() < 4 || !target.chars().all(|c| c.is_ascii_alphabetic()) {
				continue;
			}
			let Some(typo) = one_key_typo(&target, &letters) else {
				continue;
			};
			let baseline = profile.suggest(&typo);
			let Some(baseline_rank) = rank(&baseline.candidates, &target) else {
				continue;
			};
			stats.eligible += 1;
			let model = context::for_language(language).expect("context model");
			if let Some(last) = previous.last() {
				let previous_hash = context::hash_word(last);
				if model.has_context(previous_hash) {
					stats.rows_present += 1;
					if (
						model
						. probability(previous_hash, context::hash_word(&target))
						. is_some()
					) {
						stats.targets_present += 1;
					} else {
						stats.targets_missing += 1;
					}
				} else {
					stats.rows_missing += 1;
				}
			} else {
				stats.rows_missing += 1;
			}
			if baseline.apply {
				stats.auto_applied += 1;
				if baseline_rank == 0 {
					stats.auto_correct += 1;
				} else {
					stats.auto_wrong += 1;
				}
				let applied = profile.suggest_with_context(
					&typo,
					&personal,
					&SuggestContext {
						previous: &previous,
						sentence_start,
						question,
						rerank_apply: true,
					},
				);
				let applied_rank = if applied.apply {
					rank(&applied.candidates, &target)
				} else {
					None
				};
				if baseline_rank == 0 {
					if applied_rank == Some(0) {
						stats.auto_kept += 1;
					} else {
						stats.auto_lost += 1;
					}
				} else if applied_rank == Some(0) {
					stats.auto_fixed += 1;
				} else {
					stats.auto_still_wrong += 1;
				}
				continue;
			}
			let contextual = profile.suggest_with_context(
				&typo,
				&personal,
				&SuggestContext {
					previous: &previous,
					sentence_start,
					question,
					rerank_apply: false,
				},
			);
			let Some(context_rank) = rank(&contextual.candidates, &target) else {
				continue;
			};
			stats.evaluated += 1;
			if baseline_rank == 0 {
				stats.baseline_top1 += 1;
			}
			if context_rank == 0 {
				stats.context_top1 += 1;
			}
			if baseline_rank < 3 {
				stats.baseline_top3 += 1;
			}
			if context_rank < 3 {
				stats.context_top3 += 1;
			}
			if baseline_rank == context_rank {
				continue;
			}
			stats.reordered += 1;
			if context_rank < baseline_rank {
				stats.improved += 1;
			} else {
				stats.regressed += 1;
			}
		}
	}
	stats
}

fn main() {
	for (language, layout_id, file) in [
		("en", "qwerty", "tests/data/en_uk_daily_sentences.tsv"),
		("fr", "azerty", "tests/data/fr_daily_sentences.tsv"),
		("es", "qwerty", "tests/data/es_daily_sentences.tsv"),
		("it", "qwerty", "tests/data/it_daily_sentences.tsv"),
	] {
		let stats = evaluate(language, layout_id, file);
		println!(
			"{language}: eligible {}, row {}/{}, target {}/{}; auto {}/{} wrong, auto apply: kept {}, lost {}, fixed {}, still wrong {}; evaluated {}, baseline top1/top3 {}/{}, context top1/top3 {}/{}, reordered {}, improved {}, regressed {}",
			stats.eligible,
			stats.rows_present,
			stats.rows_present + stats.rows_missing,
			stats.targets_present,
			stats.targets_present + stats.targets_missing,
			stats.auto_correct,
			stats.auto_applied,
			stats.auto_kept,
			stats.auto_lost,
			stats.auto_fixed,
			stats.auto_still_wrong,
			stats.evaluated,
			stats.baseline_top1,
			stats.baseline_top3,
			stats.context_top1,
			stats.context_top3,
			stats.reordered,
			stats.improved,
			stats.regressed
		);
	}
}
