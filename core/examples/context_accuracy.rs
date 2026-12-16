//! Phase 0/1/2 accuracy diagnostic for automatic correction.
//!
//! This measures the context-free decision against the contextual keep
//! decision on the same held-out data. The contextual pass carries two
//! previous words, so the trigram/backoff model is exercised exactly as the
//! engine uses it. It answers:
//!
//! * On clean held-out text, how often does the engine change a word that was
//!   already right?
//! * For realistic typing errors, when it auto-applies, is the intended word
//!   in the list at all? `rerank` can be fixed by a better model, `recall`
//!   needs candidate generation.
//! * How many correct corrections are suppressed because the engine decides
//!   not to apply them?
//!
//! Run from `core/`:
//!
//! ```text
//! cargo run --release --example context_accuracy
//! ```

use std::fs;

#[cfg(feature = "calibration")]
use std::fs::File;
#[cfg(feature = "calibration")]
use std::io::{BufWriter, Write};

use type1_core::context;
use type1_core::correction::{Candidate, SuggestContext, Suggestion};
#[cfg(feature = "calibration")]
use type1_core::correction::{CalibrationDecision, CalibrationRow};
use type1_core::layout::Layout;
use type1_core::personal::PersonalLexicon;
use type1_core::Profile;

#[cfg(feature = "calibration")]
struct Dump {
	writer: BufWriter<File>,
	max_candidates: usize,
}

#[cfg(feature = "calibration")]
impl Dump {
	fn new(path: &str, max_candidates: usize) -> Self {
		let file = File::create(path).expect("calibration dump path");
		let mut writer = BufWriter::new(file);
		writeln!(
			writer,
			"case_id\tlanguage\tclass\tsplit\tboundary\tquestion\tintended\tcandidate\tcandidate_len\ttyped_len\tis_keep\tlabel\tapply\tcandidate_count\ttop_score\tsecond_score\tscore\tprior\tcost\tspan\tmax_step\ttier\tcontext_log\ttyped_context_log\tcontext_ratio\ttyped_listed\tcandidate_listed\ttyped_known\ttyped_log_freq\tpersonal\tgenerated\tcontext_only\tintended_present\tbelief\tcontext_bonus\taccent_only\tadds_accent\tcontext_active\ttop_belief\tsecond_belief"
		)
		. expect("dump header");
		Dump {
			writer,
			max_candidates,
		}
	}

	#[allow(clippy::too_many_arguments)]
	fn write_case(
		&mut self,
		case_id: &str,
		language: &str,
		class: &str,
		split: &str,
		boundary: &str,
		question: bool,
		intended: &str,
		decision: &CalibrationDecision,
	) {
		let keep = decision.rows.iter().find(|row| row.is_keep).cloned();
		let mut rows: Vec<&CalibrationRow> = (
			decision
			. rows
			. iter()
			. filter(|row| !row.is_keep)
			. take(self.max_candidates)
			. collect()
		);
		let intended_present = (
			rows
			. iter()
			. any(|row| row.candidate.eq_ignore_ascii_case(intended))
			|| (
				keep
				. as_ref()
				. is_some_and(|row| row.candidate.eq_ignore_ascii_case(intended))
			)
		);
		if !intended_present && !dump_absent() {
			return;
		}
		if let Some(keep) = &keep {
			rows.push(keep);
		}
		for row in rows {
			let label = row.candidate.eq_ignore_ascii_case(intended);
			let context_ratio = if row.is_keep {
				0.0
			} else {
				row.context_log - row.typed_context_log
			};
			writeln!(
				self.writer,
				"{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
				case_id,
				language,
				class,
				split,
				boundary,
				question as u8,
				intended,
				row.candidate,
				row.candidate_len,
				row.typed_len,
				row.is_keep as u8,
				label as u8,
				decision.apply as u8,
				decision.candidate_count,
				decision.top_score,
				decision.second_score,
				row.score,
				row.prior,
				row.cost,
				row.span,
				row.max_step,
				row.tier,
				row.context_log,
				row.typed_context_log,
				context_ratio,
				row.typed_listed as u8,
				row.candidate_listed as u8,
				row.typed_known as u8,
				row.typed_log_freq,
				row.personal as u8,
				row.generated as u8,
				row.context_only as u8,
				intended_present as u8,
				row.belief,
				row.context_bonus,
				row.accent_only as u8,
				row.adds_accent as u8,
				decision.context_active as u8,
				decision.top_belief,
				decision.second_belief,
			)
			.expect("dump row");
		}
	}
}

#[cfg(feature = "calibration")]
fn dump_only() -> bool {
	static ONLY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ONLY.get_or_init(|| std::env::var_os("T1_DUMP_ONLY").is_some())
}

#[cfg(not(feature = "calibration"))]
fn dump_only() -> bool {
	false
}

#[cfg(feature = "calibration")]
fn dump_absent() -> bool {
	static ABSENT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ABSENT.get_or_init(|| std::env::var_os("T1_DUMP_ABSENT").is_some())
}

/// Include the American English locale in the evaluation. Disabled by default
/// so the historical report keeps the same language mix; the calibration dump
/// enables it with `T1_INCLUDE_EN_US=1`.
fn include_en_us() -> bool {
	static INCLUDE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*INCLUDE.get_or_init(|| std::env::var_os("T1_INCLUDE_EN_US").is_some())
}

#[cfg(not(feature = "calibration"))]
struct Dump;


/// Maximum evaluated cases per error class per language. `T1_CLASS_CAP` can
/// lower this for a quick tuning sweep.
fn class_cap() -> usize {
	std::env::var("T1_CLASS_CAP")
	. ok()
	. and_then(|value| value.parse().ok())
	. unwrap_or(6_000)
}

/// Maximum clean tokens per language. `T1_CLEAN_CAP` can lower this for a
/// quick tuning sweep.
fn clean_cap() -> usize {
	std::env::var("T1_CLEAN_CAP")
	. ok()
	. and_then(|value| value.parse().ok())
	. unwrap_or(20_000)
}

/// Optional split filter for the calibration case numbering. `T1_EVAL_SPLIT`
/// can be `train`, `val`, or `test`, so the integration can be compared with
/// the offline evaluation on the same held-out split.
#[cfg(feature = "calibration")]
fn eval_split_filter() -> Option<&'static str> {
	static FILTER: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
	FILTER
	. get_or_init(|| std::env::var("T1_EVAL_SPLIT").ok())
	. as_deref()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
	Adjacent,
	Transpose,
	Double,
	Missing,
	Extra,
	Accent,
	ValidWord,
	Elision,
	TwoKey,
	ValidWordContext,
}

const KINDS: [Kind; 10] = [
	Kind::Adjacent,
	Kind::Transpose,
	Kind::Double,
	Kind::Missing,
	Kind::Extra,
	Kind::Accent,
	Kind::ValidWord,
	Kind::Elision,
	Kind::TwoKey,
	Kind::ValidWordContext,
];

const KIND_COUNT: usize = KINDS.len();

impl Kind {
	fn name(self) -> &'static str {
		match self {
			Kind::Adjacent => "adjacent",
			Kind::Transpose => "transpose",
			Kind::Double => "double",
			Kind::Missing => "missing",
			Kind::Extra => "extra",
			Kind::Accent => "accent",
			Kind::ValidWord => "valid-word",
			Kind::Elision => "elision",
			Kind::TwoKey => "two-key",
			Kind::ValidWordContext => "word-ctx",
		}
	}
}

#[derive(Clone, Copy)]
struct Stats {
	cases: usize,
	applied: usize,
	correct: usize,
	wrong_present: usize,
	wrong_absent: usize,
	suppressed_right: usize,
	suppressed_wrong: usize,
	top3: usize,
}

impl Stats {
	const fn new() -> Self {
		Stats {
			cases: 0,
			applied: 0,
			correct: 0,
			wrong_present: 0,
			wrong_absent: 0,
			suppressed_right: 0,
			suppressed_wrong: 0,
			top3: 0,
		}
	}

	fn record(&mut self, suggestion: &Suggestion, target: &str) {
		let rank = rank(&suggestion.candidates, target);
		self.cases += 1;
		if rank.is_some_and(|index| index < 3) {
			self.top3 += 1;
		}
		if suggestion.apply {
			self.applied += 1;
			match rank {
				Some(0) => self.correct += 1,
				Some(_) => self.wrong_present += 1,
				None => self.wrong_absent += 1,
			}
		} else if rank == Some(0) {
			self.suppressed_right += 1;
		} else {
			self.suppressed_wrong += 1;
		}
	}

	fn present(&self) -> usize {
		self.correct + self.wrong_present + self.suppressed_right
	}

	fn wrong(&self) -> usize {
		self.wrong_present + self.wrong_absent
	}

	fn add(&mut self, other: &Stats) {
		self.cases += other.cases;
		self.applied += other.applied;
		self.correct += other.correct;
		self.wrong_present += other.wrong_present;
		self.wrong_absent += other.wrong_absent;
		self.suppressed_right += other.suppressed_right;
		self.suppressed_wrong += other.suppressed_wrong;
		self.top3 += other.top3;
	}
}

struct CleanStats {
	tokens: usize,
	known: usize,
	applied: usize,
	applied_known: usize,
	applied_unknown: usize,
	examples: Vec<String>,
}

impl CleanStats {
	fn new() -> Self {
		CleanStats {
			tokens: 0,
			known: 0,
			applied: 0,
			applied_known: 0,
			applied_unknown: 0,
			examples: Vec::new(),
		}
	}

	fn record(&mut self, lower: &str, known: bool, suggestion: &Suggestion) {
		self.tokens += 1;
		if known {
			self.known += 1;
		}
		if !suggestion.apply {
			return;
		}
		let Some(best) = suggestion.candidates.first() else {
			return;
		};
		if best.text.to_lowercase() == lower {
			return;
		}
		self.applied += 1;
		if known {
			self.applied_known += 1;
		} else {
			self.applied_unknown += 1;
		}
		if self.examples.len() < 8 {
			self.examples.push(format!("{lower}->{}", best.text));
		}
	}

	fn add(&mut self, other: &CleanStats) {
		self.tokens += other.tokens;
		self.known += other.known;
		self.applied += other.applied;
		self.applied_known += other.applied_known;
		self.applied_unknown += other.applied_unknown;
		for example in &other.examples {
			if self.examples.len() >= 8 {
				break;
			}
			self.examples.push(example.clone());
		}
	}

	fn report(&self, language: &str, label: &str, show_examples: bool) {
		let per_ten_thousand = if self.tokens == 0 {
			0.0
		} else {
			self.applied as f64 * 10_000.0 / self.tokens as f64
		};
		if show_examples {
			println!(
				"{language:<3} clean {label:<4} tokens={} known={} false={} ({per_ten_thousand:.1}/10k) known={} unknown={} examples={:?}",
				self.tokens,
				self.known,
				self.applied,
				self.applied_known,
				self.applied_unknown,
				self.examples
			);
		} else {
			println!(
				"{language:<3} clean {label:<4} tokens={} known={} false={} ({per_ten_thousand:.1}/10k) known={} unknown={}",
				self.tokens,
				self.known,
				self.applied,
				self.applied_known,
				self.applied_unknown
			);
		}
	}
}

/// One-key neighbour ring for the active layout, using the same one-line key
/// geometry as the production substitution cost: horizontal coordinate is the
/// key's position in the ordered layout sequence and vertical coordinate is
/// `0.55 * row`. Keys within the one-key cost limit (`1.5`) are neighbours.
struct Keys {
	keys: Vec<(char, f32, f32)>,
	legacy: bool,
	legacy_grid: Vec<[Option<char>; 3]>,
}

const ONE_KEY_COST: f32 = 1.5;

impl Keys {
	fn new(layout: &Layout) -> Self {
		let legacy = std::env::var_os("T1_LEGACY_KEY_GRID").is_some();
		let mut keys = Vec::new();
		let mut legacy_grid: Vec<[Option<char>; 3]> = Vec::new();
		for (index, letter) in layout.letters.iter().enumerate() {
			if !letter.letter {
				continue;
			}
			let Some(character) = letter.commit.chars().next() else {
				continue;
			};
			if !character.is_ascii_alphabetic() {
				continue;
			}
			let lower = character.to_ascii_lowercase();
			if legacy {
				let row = letter.row as usize;
				if row < 3 {
					if row == 0 || legacy_grid.is_empty() {
						legacy_grid.push([None; 3]);
					}
					let column = legacy_grid.len() - 1;
					legacy_grid[column][row] = Some(lower);
				}
			}
			keys.push((
				lower,
				index as f32,
				letter.row as f32 * 0.55,
			));
		}
		Keys {
			keys,
			legacy,
			legacy_grid,
		}
	}

	fn locate(&self, character: char) -> Option<(f32, f32)> {
		let lower = character.to_ascii_lowercase();
		self.keys
		. iter()
		. find(|(key, _, _)| *key == lower)
		. map(|(_, x, y)| (*x, *y))
	}

	fn legacy_neighbours(&self, character: char) -> Vec<char> {
		let lower = character.to_ascii_lowercase();
		for (column, keys) in self.legacy_grid.iter().enumerate() {
			for (row, key) in keys.iter().enumerate() {
				if *key != Some(lower) {
					continue;
				}
				let mut result = Vec::new();
				for delta_column in -1i32..=1 {
					for delta_row in -1i32..=1 {
						if delta_column == 0 && delta_row == 0 {
							continue;
						}
						let next_column = column as i32 + delta_column;
						let next_row = row as i32 + delta_row;
						if next_column < 0 || next_row < 0 {
							continue;
						}
						let Some(keys) = self.legacy_grid.get(next_column as usize) else {
							continue;
						};
						let Some(Some(key)) = keys.get(next_row as usize) else {
							continue;
						};
						result.push(*key);
					}
				}
				return result;
			}
		}
		Vec::new()
	}

	fn neighbours(&self, character: char) -> Vec<char> {
		if self.legacy {
			return self.legacy_neighbours(character);
		}
		let Some((x, y)) = self.locate(character) else {
			return Vec::new();
		};
		let lower = character.to_ascii_lowercase();
		self.keys
		. iter()
		. filter_map(|&(key, key_x, key_y)| {
			if key == lower {
				return None;
			}
			let cost = (
				((key_x - x) * (key_x - x) + (key_y - y) * (key_y - y)).sqrt()
			).min(2.6);
			(cost <= ONE_KEY_COST).then_some(key)
		})
		. collect()
	}
}

enum Token {
	Start,
	Clause(char),
	Word(String),
}

/// Context token stream. Clause punctuation is kept as a token; sentence-end
/// punctuation resets the context to a start marker.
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

fn eval_token(lower: &str) -> bool {
	lower.chars().count() >= 2 && lower.chars().all(char::is_alphabetic)
}

fn is_known(profile: &Profile, word: &str) -> bool {
	let lower = word.to_lowercase();
	profile
	.languages
	.iter()
	.any(|language| language.dictionary.exact(&lower).is_some())
}

/// True when the active language's n-gram model lists `word` for the context
/// before the current token. Used to isolate context-supported valid-word
/// errors (`comment ?a va` typed as `comment ?a fa`).
fn context_supports(
	language: &str,
	previous: &[String],
	sentence_start: bool,
	word: &str,
) -> bool {
	let hash = context::hash_word(word);
	if let (Some(key), Some(model)) = (
		context::trigram_key(previous),
		context::trigram_for_language(language),
	) {
		if model.has_context(key) && model.probability(key, hash).is_some() {
			return true;
		}
	}
	let bigram_key = if let Some(last) = previous.last() {
		Some(context::hash_word(last))
	} else if sentence_start {
		Some(context::start_hash())
	} else {
		None
	};
	if let (Some(key), Some(model)) = (bigram_key, context::for_language(language)) {
		if model.has_context(key) && model.probability(key, hash).is_some() {
			return true;
		}
	}
	false
}

fn rank(candidates: &[Candidate], target: &str) -> Option<usize> {
	candidates
	.iter()
	.position(|candidate| candidate.text.eq_ignore_ascii_case(target))
}

fn seed(word: &str, kind: Kind) -> u64 {
	let mut value = 0xCBF29CE484222325u64 ^ (kind as u64);
	for byte in word.as_bytes() {
		value ^= *byte as u64;
		value = value.wrapping_mul(0x100000001B3);
	}
	value
}

fn pick(seed: u64, length: usize) -> usize {
	if length == 0 {
		return 0;
	}
	let mut value = seed;
	value ^= value >> 33;
	value = value.wrapping_mul(0xFF51AFD7ED558CCD);
	value ^= value >> 33;
	(value % length as u64) as usize
}

fn base_letter(character: char) -> Option<char> {
	match character {
		'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => Some('a'),
		'ç' => Some('c'),
		'è' | 'é' | 'ê' | 'ë' => Some('e'),
		'ì' | 'í' | 'î' | 'ï' => Some('i'),
		'ñ' => Some('n'),
		'ò' | 'ó' | 'ô' | 'ö' | 'õ' => Some('o'),
		'ù' | 'ú' | 'û' | 'ü' => Some('u'),
		'ý' | 'ÿ' => Some('y'),
		_ => None,
	}
}

/// Build one error for `word`. Returns `None` when the class does not apply.
fn generate(kind: Kind, word: &str, keys: &Keys, profile: &Profile) -> Option<String> {
	let characters: Vec<char> = word.chars().collect();
	let value = seed(
		word,
		if kind == Kind::ValidWordContext {
			Kind::ValidWord
		} else {
			kind
		},
	);
	match kind {
		Kind::Adjacent => {
			let positions: Vec<usize> = (
				(0..characters.len())
				. filter(|&index| {
					characters[index].is_ascii_lowercase()
					&& !keys.neighbours(characters[index]).is_empty()
				})
				. collect()
			);
			let index = *positions.get(pick(value, positions.len()))?;
			let neighbours = keys.neighbours(characters[index]);
			let replacement = *neighbours.get(pick(value ^ 0x9E3779B97F4A7C15, neighbours.len()))?;
			let mut result = characters;
			result[index] = replacement;
			Some(result.into_iter().collect())
		}
		Kind::Transpose => {
			let positions: Vec<usize> = (
				(0..characters.len().saturating_sub(1))
				. filter(|&index| {
					characters[index] != characters[index + 1]
					&& characters[index].is_ascii_lowercase()
					&& characters[index + 1].is_ascii_lowercase()
				})
				. collect()
			);
			let index = *positions.get(pick(value, positions.len()))?;
			let mut result = characters;
			result.swap(index, index + 1);
			Some(result.into_iter().collect())
		}
		Kind::Double => {
			let positions: Vec<usize> = (
				(0..characters.len())
				. filter(|&index| characters[index].is_ascii_lowercase())
				. collect()
			);
			let index = *positions.get(pick(value, positions.len()))?;
			let mut result = characters;
			let character = result[index];
			result.insert(index, character);
			Some(result.into_iter().collect())
		}
		Kind::Missing => {
			if characters.len() < 3 {
				return None;
			}
			let positions: Vec<usize> = (
				(0..characters.len())
				. filter(|&index| characters[index].is_ascii_lowercase())
				. collect()
			);
			let index = *positions.get(pick(value, positions.len()))?;
			let mut result = characters;
			result.remove(index);
			Some(result.into_iter().collect())
		}
		Kind::Extra => {
			let alphabet = [
				'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p',
				'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
			];
			let index = pick(value, characters.len() + 1);
			let mut letter = alphabet[pick(value ^ 0x9E3779B97F4A7C15, alphabet.len())];
			let left = index.checked_sub(1).and_then(|index| characters.get(index));
			let right = characters.get(index);
			if left == Some(&letter) || right == Some(&letter) {
				let start = alphabet.iter().position(|item| *item == letter)?;
				letter = alphabet[(start + 1) % alphabet.len()];
			}
			let mut result = characters;
			result.insert(index, letter);
			Some(result.into_iter().collect())
		}
		Kind::Accent => {
			let positions: Vec<usize> = (0..characters.len())
			.filter(|&index| base_letter(characters[index]).is_some())
			.collect();
			let index = *positions.get(pick(value, positions.len()))?;
			let mut result = characters;
			let base = base_letter(result[index])?;
			result[index] = base;
			Some(result.into_iter().collect())
		}
		Kind::ValidWord | Kind::ValidWordContext => {
			let mut options = Vec::new();
			for index in 0..characters.len() {
				if !characters[index].is_ascii_lowercase() {
					continue;
				}
				for neighbour in keys.neighbours(characters[index]) {
					let mut result = characters.clone();
					result[index] = neighbour;
					let candidate: String = result.into_iter().collect();
					if candidate != word && is_known(profile, &candidate) {
						options.push(candidate);
					}
				}
			}
			options.get(pick(value, options.len())).cloned()
		}
		Kind::TwoKey => {
			let positions: Vec<usize> = (
				(0..characters.len())
				. filter(|&index| {
					characters[index].is_ascii_lowercase()
					&& !keys.neighbours(characters[index]).is_empty()
				})
				. collect()
			);
			if positions.len() < 2 {
				return None;
			}
			let first = positions[pick(value, positions.len())];
			let remaining: Vec<usize> = (
				positions
				. iter()
				. copied()
				. filter(|&index| index != first)
				. collect()
			);
			let second = *remaining.get(pick(value ^ 0x243F6A8885A308D3, remaining.len()))?;
			let first_neighbours = keys.neighbours(characters[first]);
			let first_replacement = *first_neighbours.get(
				pick(value ^ 0x9E3779B97F4A7C15, first_neighbours.len()),
			)?;
			let second_neighbours = keys.neighbours(characters[second]);
			let second_replacement = *second_neighbours.get(
				pick(value ^ 0x243F6A8885A308D3, second_neighbours.len()),
			)?;
			let mut result = characters;
			result[first] = first_replacement;
			result[second] = second_replacement;
			Some(result.into_iter().collect())
		}
		Kind::Elision => None,
	}
}

fn report(language: &str, kind: Kind, label: &str, stats: &Stats) {
	let precision = if stats.applied == 0 {
		0.0
	} else {
		100.0 * stats.correct as f64 / stats.applied as f64
	};
	println!(
		"{language:<3} {:<10} {label:<4} n={:<6} present={:<6} top3={:<6} applied={:<6} correct={:<6} wrong={:<5} rerank={:<5} recall={:<5} suppressed-right={:<5} precision={precision:.1}%",
		kind.name(),
		stats.cases,
		stats.present(),
		stats.top3,
		stats.applied,
		stats.correct,
		stats.wrong(),
		stats.wrong_present,
		stats.wrong_absent,
		stats.suppressed_right
	);
}

#[allow(clippy::too_many_arguments)]
fn evaluate(
	language: &str,
	layout: &str,
	path: &str,
	baseline_totals: &mut [Stats; KIND_COUNT],
	context_totals: &mut [Stats; KIND_COUNT],
	baseline_clean_totals: &mut CleanStats,
	context_clean_totals: &mut CleanStats,
	dump: &mut Option<Dump>,
) {
	#[cfg(not(feature = "calibration"))]
	let _ = dump;
	let profile = Profile::from_ids(layout, &[language]).unwrap();
	let keys = Keys::new(profile.layout);
	let personal = PersonalLexicon::default();
	let source = fs::read_to_string(path).unwrap();
	let mut baseline: [Stats; KIND_COUNT] = [Stats::new(); KIND_COUNT];
	let mut contextual: [Stats; KIND_COUNT] = [Stats::new(); KIND_COUNT];
	let mut clean_baseline = CleanStats::new();
	let mut clean_context = CleanStats::new();
	let mut recent: Vec<String> = Vec::new();
	let mut question = false;
	let class_cap = class_cap();
	let clean_cap = clean_cap();
	let mut sentence_index = 0usize;
	#[cfg(feature = "calibration")]
	let mut held_index = 0usize;
	for line in source.lines() {
		if line.starts_with('#') {
			continue;
		}
		let held_out = sentence_index % 10 == 9;
		sentence_index += 1;
		if !held_out {
			continue;
		}
		#[cfg(feature = "calibration")]
		let split = match held_index % 10 {
			0..=5 => "train",
			6..=7 => "val",
			_ => "test",
		};
		#[cfg(feature = "calibration")]
		{
			held_index += 1;
		}
		let text = line.split('\t').next_back().unwrap_or("");
		#[cfg(feature = "calibration")]
		if eval_split_filter().is_some_and(|only| split != only) {
			continue;
		}
		for (token_index, token) in tokens(text).into_iter().enumerate() {
			#[cfg(not(feature = "calibration"))]
			let _ = token_index;
			let lower = match token {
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
				Token::Word(word) => word.to_lowercase(),
			};
			let previous = recent.clone();
			let sentence_start = previous.is_empty();
			#[cfg(feature = "calibration")]
			let boundary = if sentence_start {
				"start"
			} else if let Some(last) = previous.last() {
				if matches!(last.as_str(), "," | ";" | ":" | "¿" | "¡") {
					last.as_str()
				} else {
					"space"
				}
			} else {
				"space"
			};
			recent.push(lower.clone());
			if recent.len() > 2 {
				recent.remove(0);
			}
			// Apostrophe words are not ordinary clean tokens, but they are the
			// intended target for the elision class: `j'ai` is typed as `jai`.
			if lower.contains('\'') {
				let error = lower.replace('\'', "");
				let error_ok = (
					error.chars().count() >= 2
					&& error.chars().all(char::is_alphabetic)
				);
				if error_ok {
					let index = KINDS
					.iter()
					.position(|kind| *kind == Kind::Elision)
					.expect("elision kind");
					if baseline[index].cases < class_cap {
						let suggestion_context = SuggestContext {
							previous: &previous,
							sentence_start,
							question,
							rerank_apply: true,
						};
						let suggestion = profile.suggest_with_context(
							&error,
							&personal,
							&suggestion_context,
						);
						// Train only elisions the corrector can actually offer.
						if rank(&suggestion.candidates, &lower).is_some() {
							if dump_only() {
								baseline[index].cases += 1;
							} else {
								let baseline_suggestion = profile.suggest(&error);
								baseline[index].record(&baseline_suggestion, &lower);
							}
							contextual[index].record(&suggestion, &lower);
							#[cfg(feature = "calibration")]
							if let Some(dump) = dump.as_mut() {
								let decision = profile.calibration_decision_from(
									&error,
									&suggestion_context,
									&suggestion,
								);
								let case_id = format!(
									"{language}:elision:{sentence_index}:{token_index}"
								);
								dump.write_case(
									&case_id,
									language,
									"elision",
									split,
									boundary,
									question,
									&lower,
									&decision,
								);
							}
						}
					}
				}
				continue;
			}
			if !eval_token(&lower) {
				continue;
			}
			let known = is_known(&profile, &lower);
			if clean_baseline.tokens < clean_cap {
				let suggestion_context = SuggestContext {
					previous: &previous,
					sentence_start,
					question,
					rerank_apply: true,
				};
				let suggestion = profile.suggest_with_context(
					&lower,
					&personal,
					&suggestion_context,
				);
				clean_context.record(&lower, known, &suggestion);
				if dump_only() {
					clean_baseline.tokens += 1;
					if known {
						clean_baseline.known += 1;
					}
				} else {
					let baseline_suggestion = profile.suggest(&lower);
					clean_baseline.record(&lower, known, &baseline_suggestion);
				}
				#[cfg(feature = "calibration")]
				if let Some(dump) = dump.as_mut() {
					let decision = profile.calibration_decision_from(
						&lower,
						&suggestion_context,
						&suggestion,
					);
					let case_id =
						format!("{language}:clean:{sentence_index}:{token_index}");
					dump.write_case(
						&case_id,
						language,
						"clean",
						split,
						boundary,
						question,
						&lower,
						&decision,
					);
				}
			}
			if !known {
				continue;
			}
			for (index, kind) in KINDS.iter().enumerate() {
				if baseline[index].cases >= class_cap {
					continue;
				}
				let Some(error) = generate(*kind, &lower, &keys, &profile) else {
					continue;
				};
				if *kind == Kind::ValidWordContext
					&& !context_supports(language, &previous, sentence_start, &lower)
				{
					continue;
				}
				let suggestion_context = SuggestContext {
					previous: &previous,
					sentence_start,
					question,
					rerank_apply: true,
				};
				let suggestion = profile.suggest_with_context(
					&error,
					&personal,
					&suggestion_context,
				);
				contextual[index].record(&suggestion, &lower);
				if dump_only() {
					baseline[index].cases += 1;
				} else {
					let baseline_suggestion = profile.suggest(&error);
					baseline[index].record(&baseline_suggestion, &lower);
				}
				#[cfg(feature = "calibration")]
				if let Some(dump) = dump.as_mut() {
					let decision = profile.calibration_decision_from(
						&error,
						&suggestion_context,
						&suggestion,
					);
					let case_id =
						format!("{language}:{}:{sentence_index}:{token_index}", kind.name());
					dump.write_case(
						&case_id,
						language,
						kind.name(),
						split,
						boundary,
						question,
						&lower,
						&decision,
					);
				}
			}
		}
	}
	for (index, kind) in KINDS.iter().enumerate() {
		report(language, *kind, "base", &baseline[index]);
		report(language, *kind, "ctx", &contextual[index]);
		baseline_totals[index].add(&baseline[index]);
		context_totals[index].add(&contextual[index]);
	}
	clean_baseline.report(language, "base", false);
	clean_context.report(language, "ctx", true);
	baseline_clean_totals.add(&clean_baseline);
	context_clean_totals.add(&clean_context);
}

/// The TSV files use one sentence per line; the held-out counter is a loop
/// index rather than the file line number so comment lines do not shift it.
fn main() {
	let mut baseline_totals: [Stats; KIND_COUNT] = [Stats::new(); KIND_COUNT];
	let mut context_totals: [Stats; KIND_COUNT] = [Stats::new(); KIND_COUNT];
	let mut baseline_clean_totals = CleanStats::new();
	let mut context_clean_totals = CleanStats::new();
	let mut dump: Option<Dump> = None;
	#[cfg(feature = "calibration")]
	{
		if let Ok(path) = std::env::var("T1_DUMP_PATH") {
			let max_candidates = (
				std::env::var("T1_DUMP_CANDIDATES")
				. ok()
				. and_then(|value| value.parse().ok())
				. unwrap_or(18)
			);
			dump = Some(Dump::new(&path, max_candidates));
		}
	}
	let mut cases: Vec<(&str, &str, &str)> = vec![
		("en", "qwerty", "tests/data/en_uk_daily_sentences.tsv"),
		("fr", "azerty", "tests/data/fr_daily_sentences.tsv"),
		("es", "qwerty", "tests/data/es_daily_sentences.tsv"),
		("it", "qwerty", "tests/data/it_daily_sentences.tsv"),
	];
	if include_en_us() {
		cases.push(("en-US", "qwerty", "tests/data/en_us_daily_sentences.tsv"));
	}
	for (language, layout, file) in cases {
		evaluate(
			language,
			layout,
			file,
			&mut baseline_totals,
			&mut context_totals,
			&mut baseline_clean_totals,
			&mut context_clean_totals,
			&mut dump,
		);
	}
	println!();
	for (index, kind) in KINDS.iter().enumerate() {
		report("ALL", *kind, "base", &baseline_totals[index]);
		report("ALL", *kind, "ctx", &context_totals[index]);
	}
	baseline_clean_totals.report("ALL", "base", false);
	context_clean_totals.report("ALL", "ctx", true);
}
