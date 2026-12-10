//! Mine `(previous word, intended word)` and `(previous2, previous, intended)`
//! pairs from the training split of the daily sentence fixtures. These pairs
//! are the utility signal for the context-model selection: they are the
//! corrections that context actually has to choose between.
//!
//! Run from `core/`:
//!
//! ```text
//! cargo run --release --example context_mine -- en qwerty tests/data/en_daily_sentences.tsv data/context/mined-en.tsv
//! ```
//!
//! The bigram pairs go to the output path; the trigram pairs go to a sibling
//! `*-tri.tsv`. Pass an optional final `max_cases` argument to stop after a
//! sample.

use std::fs::File;
use std::io::{BufWriter, Write};

use type1_core::layout;
use type1_core::Profile;

const START: &str = "<s>";

fn tokens(text: &str) -> Vec<String> {
	let mut result = Vec::new();
	let mut current = String::new();
	for character in text.chars() {
		if character.is_alphabetic() || (character == '\'' && !current.is_empty()) {
			current.push(character);
		} else {
			if !current.is_empty() {
				result.push(std::mem::take(&mut current).to_lowercase().replace('’', "'"));
			}
			match character {
				',' | ';' | ':' | '¿' | '¡' => result.push(character.to_string()),
				'.' | '!' | '?' | '…' => result.push(START.to_string()),
				_ => {}
			}
		}
	}
	if !current.is_empty() {
		result.push(current.to_lowercase().replace('’', "'"));
	}
	result
}

fn target_word(token: &str) -> bool {
	token.chars().count() >= 4 && token.chars().all(|c| c.is_ascii_alphabetic())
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

fn main() {
	let args: Vec<String> = std::env::args().collect();
	if args.len() < 5 {
		eprintln!("usage: context_mine <lang> <layout> <sentences.tsv> <out.tsv> [max_cases]");
		std::process::exit(1);
	}
	let max_cases = args.get(5).and_then(|value| value.parse().ok()).unwrap_or(usize::MAX);
	let language = &args[1];
	let profile = Profile::from_ids(&args[2], &[language.as_str()]).unwrap();
	let letters: Vec<char> = (
		layout::find(&args[2])
		. unwrap()
		. letters
		. iter()
		. filter_map(|letter| letter.commit.chars().next())
		. collect()
	);
	let source = std::fs::read_to_string(&args[3]).unwrap();
	let output = File::create(&args[4]).unwrap();
	let mut writer = BufWriter::new(output);
	let tri_path = if let Some(stem) = args[4].strip_suffix(".tsv") {
		format!("{stem}-tri.tsv")
	} else {
		format!("{}-tri.tsv", args[4])
	};
	let tri_output = File::create(&tri_path).unwrap();
	let mut tri_writer = BufWriter::new(tri_output);
	let mut sentence_index = 0usize;
	let mut cases = 0usize;
	let mut trigram_cases = 0usize;
	for line in source.lines() {
		if line.starts_with('#') {
			continue;
		}
		let training = sentence_index % 10 != 9;
		sentence_index += 1;
		if !training {
			continue;
		}
		let text = line.split('\t').last().unwrap_or("");
		let tokens = tokens(text);
		for index in 0..tokens.len() {
			let target = &tokens[index];
			if !target_word(target) {
				continue;
			}
			let Some(previous1) = (
				index
				. checked_sub(1)
				. map(|previous| tokens[previous].as_str())
				. filter(|token| *token != START)
			) else {
				continue;
			};
			let previous2 = (
				index
				. checked_sub(2)
				. map(|previous| tokens[previous].as_str())
				. filter(|token| *token != START)
			);
			let Some(typo) = one_key_typo(target, &letters) else {
				continue;
			};
			let suggestion = profile.suggest(&typo);
			if suggestion.apply {
				continue;
			}
			if (
				!suggestion
				. candidates
				. iter()
				. any(|candidate| candidate.text.eq_ignore_ascii_case(target))
			) {
				continue;
			}
			writeln!(writer, "{}\t{}", previous1, target).unwrap();
			if let Some(previous2) = previous2 {
				writeln!(tri_writer, "{}\t{}\t{}", previous2, previous1, target).unwrap();
				trigram_cases += 1;
			}
			cases += 1;
			if cases >= max_cases {
				break;
			}
		}
		if cases >= max_cases {
			break;
		}
	}
	eprintln!("{language}: {cases} useful typo cases, {trigram_cases} trigram cases");
}
