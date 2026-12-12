//! Evaluate `its` vs `it's` with the production context model.
//!
//! ```text
//! cargo run --release --features calibration --example contraction_accuracy
//! ```

use std::fs;

use type1_core::correction::SuggestContext;
use type1_core::{PersonalLexicon, Profile};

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
				result.push(Token::Word(std::mem::take(&mut current).to_lowercase()));
			}
			match character {
				',' | ';' | ':' | '¿' | '¡' => result.push(Token::Clause(character)),
				'.' | '!' | '?' | '…' => result.push(Token::Start),
				_ => {}
			}
		}
	}
	if !current.is_empty() {
		result.push(Token::Word(current.to_lowercase()));
	}
	result
}

#[derive(Clone, Copy, Default)]
struct Stats {
	correct: usize,
	missed: usize,
	its_kept: usize,
	its_changed: usize,
}

impl Stats {
	fn record(&mut self, actual: &str, choice: &str) {
		if actual == "it's" {
			if choice == "it's" {
				self.correct += 1;
			} else {
				self.missed += 1;
			}
		} else if choice == "its" {
			self.its_kept += 1;
		} else {
			self.its_changed += 1;
		}
	}

	fn precision(&self) -> f64 {
		let applied = self.correct + self.its_changed;
		if applied == 0 {
			0.0
		} else {
			100.0 * self.correct as f64 / applied as f64
		}
	}

	fn recall(&self) -> f64 {
		let actual = self.correct + self.missed;
		if actual == 0 {
			0.0
		} else {
			100.0 * self.correct as f64 / actual as f64
		}
	}
}

fn report(name: &str, stats: &Stats) {
	println!(
		"{name:<28} it's={:<5} missed={:<5} its_kept={:<5} its_changed={:<5} precision={:.1}% recall={:.1}%",
		stats.correct,
		stats.missed,
		stats.its_kept,
		stats.its_changed,
		stats.precision(),
		stats.recall()
	);
}

fn last_word(previous: &[String]) -> Option<&str> {
	previous
	. iter()
	. rev()
	. find(|word| !matches!(word.as_str(), "," | ";" | ":" | "¿" | "¡"))
	. map(String::as_str)
}

fn possessive_cue(word: &str) -> bool {
	matches!(
		word,
		"of" | "in" | "for" | "with" | "on" | "at" | "by" | "from" | "than" | "to" | "has"
		| "is" | "had" | "as"
	)
}

fn contraction_cue(word: &str) -> bool {
	matches!(
		word,
		"think" | "know" | "hope" | "believe" | "say" | "says" | "said" | "guess" | "sure"
		| "if" | "that" | "when" | "but" | "whether" | "maybe" | "course" | "now"
	)
}

fn main() {
	let profile = Profile::from_ids("qwerty", &["en"]).unwrap();
	let source = fs::read_to_string("tests/data/en_daily_sentences.tsv").unwrap();
	let mut recent: Vec<String> = Vec::new();
	let mut rows: Vec<(Vec<String>, String, usize)> = Vec::new();
	let mut sentence_index = 0usize;
	for line in source.lines() {
		if line.starts_with('#') {
			continue;
		}
		let text = line.split('\t').next_back().unwrap_or("");
		let fold = sentence_index % 10;
		sentence_index += 1;
		for token in tokens(text) {
			match token {
				Token::Start => recent.clear(),
				Token::Clause(character) => {
					recent.push(character.to_string());
					if recent.len() > 2 {
						recent.remove(0);
					}
				}
				Token::Word(word) => {
					let lower = word.to_lowercase();
					if matches!(lower.as_str(), "its" | "it's") {
						rows.push((recent.clone(), lower.clone(), fold));
					}
					recent.push(lower);
					if recent.len() > 2 {
						recent.remove(0);
					}
				}
			}
		}
	}

	let mut current = Stats::default();
	let mut current_test = Stats::default();
	let mut top = Stats::default();
	let mut top_test = Stats::default();
	let mut thresholds = Vec::new();
	let mut all_stats = Vec::new();
	let mut test_stats = Vec::new();
	let mut listed_stats = Vec::new();
	let mut listed_test_stats = Vec::new();
	let mut gap_stats = Vec::new();
	let mut gap_test_stats = Vec::new();
	let mut cue_stats = Vec::new();
	let mut cue_test_stats = Vec::new();
	let mut hybrid_stats = Vec::new();
	let mut hybrid_test_stats = Vec::new();
	let mut threshold = 0.0f32;
	while threshold <= 6.0 {
		thresholds.push(threshold);
		all_stats.push(Stats::default());
		test_stats.push(Stats::default());
		listed_stats.push(Stats::default());
		listed_test_stats.push(Stats::default());
		gap_stats.push(Stats::default());
		gap_test_stats.push(Stats::default());
		cue_stats.push(Stats::default());
		cue_test_stats.push(Stats::default());
		hybrid_stats.push(Stats::default());
		hybrid_test_stats.push(Stats::default());
		threshold += 0.25;
	}
	let personal = PersonalLexicon::default();

	for (previous, actual, fold) in &rows {
		let context = SuggestContext {
			previous,
			sentence_start: previous.is_empty(),
			question: false,
			rerank_apply: true,
		};
		let its_log = profile.context_log(&context, "its");
		let it_log = profile.context_log(&context, "it's");
		let it_listed = profile.context_listed(&context, "it's");
		let margin = it_log - its_log;

		let current_choice = if previous.is_empty() { "it's" } else { "its" };
		current.record(actual, current_choice);
		if *fold == 9 {
			current_test.record(actual, current_choice);
		}

		for (index, threshold) in thresholds.iter().enumerate() {
			let choice = if margin >= *threshold { "it's" } else { "its" };
			all_stats[index].record(actual, choice);
			listed_stats[index].record(actual, if it_listed { choice } else { "its" });
			if *fold == 9 {
				test_stats[index].record(actual, choice);
				listed_test_stats[index].record(actual, if it_listed { choice } else { "its" });
			}
			let cue_choice = if previous.is_empty() {
				"it's"
			} else if let Some(word) = last_word(previous) {
				if possessive_cue(word) {
					"its"
				} else if contraction_cue(word) {
					"it's"
				} else if margin >= *threshold {
					"it's"
				} else {
					"its"
				}
			} else {
				"its"
			};
			cue_stats[index].record(actual, cue_choice);
			if *fold == 9 {
				cue_test_stats[index].record(actual, cue_choice);
			}
			let hybrid_choice = if previous.is_empty() || margin >= *threshold {
				"it's"
			} else {
				"its"
			};
			hybrid_stats[index].record(actual, hybrid_choice);
			if *fold == 9 {
				hybrid_test_stats[index].record(actual, hybrid_choice);
			}
		}

		let suggestion = profile.suggest_with_context("its", &personal, &context);
		let top_choice = if (
			suggestion.candidates
			. first()
			. is_some_and(|candidate| candidate.text == "it's")
		) {
			"it's"
		} else {
			"its"
		};
		top.record(actual, top_choice);
		if *fold == 9 {
			top_test.record(actual, top_choice);
		}
		let its_score = (
			suggestion.candidates
			. iter()
			. find(|candidate| candidate.text == "its")
			. map(|candidate| candidate.score)
			. unwrap_or(f32::NEG_INFINITY)
		);
		let it_score = (
			suggestion.candidates
			. iter()
			. find(|candidate| candidate.text == "it's")
			. map(|candidate| candidate.score)
			. unwrap_or(f32::NEG_INFINITY)
		);
		let gap = it_score - its_score;
		for (index, threshold) in thresholds.iter().enumerate() {
			let choice = if gap >= *threshold { "it's" } else { "its" };
			gap_stats[index].record(actual, choice);
			if *fold == 9 {
				gap_test_stats[index].record(actual, choice);
			}
		}
	}

	let actual_its = rows.iter().filter(|row| row.1 == "its").count();
	let actual_it = rows.len() - actual_its;
	println!(
		"occurrences={} its={} it's={}",
		rows.len(),
		actual_its,
		actual_it
	);
	report("current rule (all)", &current);
	report("current rule (test fold)", &current_test);
	println!();
	println!("threshold\tprecision\tall_recall\tall_its_changed\ttest_precision\ttest_recall\ttest_its_changed");
	for (index, threshold) in thresholds.iter().enumerate() {
		let all = &all_stats[index];
		let test = &test_stats[index];
		println!(
			"{threshold:.2}\t{:.1}%\t{:.1}%\t{}\t{:.1}%\t{:.1}%\t{}",
			all.precision(),
			all.recall(),
			all.its_changed,
			test.precision(),
			test.recall(),
			test.its_changed
		);
	}
	println!();
	println!("listed-only variants:");
	for (index, threshold) in thresholds.iter().enumerate() {
		let all = &listed_stats[index];
		let test = &listed_test_stats[index];
		if all.correct + all.its_changed == 0 {
			continue;
		}
		println!(
			"{threshold:.2}\tall precision={:.1}% recall={:.1}% its_changed={}\ttest precision={:.1}% recall={:.1}% its_changed={}",
			all.precision(),
			all.recall(),
			all.its_changed,
			test.precision(),
			test.recall(),
			test.its_changed
		);
	}
	println!();
	report("top-candidate (all)", &top);
	report("top-candidate (test fold)", &top_test);
	println!();
	println!("score-gap variants (it's score - its score):");
	for (index, threshold) in thresholds.iter().enumerate() {
		let all = &gap_stats[index];
		let test = &gap_test_stats[index];
		if all.correct + all.its_changed == 0 {
			continue;
		}
		println!(
			"{threshold:.2}\tall precision={:.1}% recall={:.1}% its_changed={}\ttest precision={:.1}% recall={:.1}% its_changed={}",
			all.precision(),
			all.recall(),
			all.its_changed,
			test.precision(),
			test.recall(),
			test.its_changed
		);
	}
	println!();
	println!("cue + margin variants:");
	for (index, threshold) in thresholds.iter().enumerate() {
		let all = &cue_stats[index];
		let test = &cue_test_stats[index];
		println!(
			"{threshold:.2}\tall precision={:.1}% recall={:.1}% its_changed={}\ttest precision={:.1}% recall={:.1}% its_changed={}",
			all.precision(),
			all.recall(),
			all.its_changed,
			test.precision(),
			test.recall(),
			test.its_changed
		);
	}
	println!();
	println!("sentence-start + mid-sentence margin variants:");
	for (index, threshold) in thresholds.iter().enumerate() {
		let all = &hybrid_stats[index];
		let test = &hybrid_test_stats[index];
		println!(
			"{threshold:.2}\tall precision={:.1}% recall={:.1}% its_changed={}\ttest precision={:.1}% recall={:.1}% its_changed={}",
			all.precision(),
			all.recall(),
			all.its_changed,
			test.precision(),
			test.recall(),
			test.its_changed
		);
	}
}
