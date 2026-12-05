//! Korean daily-life fault-injection tests.
//!
//! The corpus is a set of cleaned dialogue turns from the Basic Korean
//! Dictionary (see `data/NOTICE.md`). Every corpus word is decomposed into its
//! jamo; words that are known to the dictionary and typeable on the layout go
//! through fault injection on the actual Sebeolsik key geometry.
//!
//! Words are deliberately not filtered against the dictionary or the layout.
//! Unknown words and untypeable words stay in the corpus data and are reported
//! by `word_failure_report`, alongside known words whose typos were not brought
//! back into the suggestion window:
//!
//! ```text
//! cargo test --release --test korean_daily_faults -- --ignored --exact word_failure_report --nocapture
//! ```
//!
//! The exhaustive layers are intentionally `#[ignore]`d. Run the fast smoke
//! test with:
//!
//! ```text
//! cargo test --release --test korean_daily_faults -- --ignored --exact daily_fault_smoke --nocapture
//! ```
//!
//! Run one exhaustive layer by naming it explicitly. The complete matrix is
//! hours of release-mode work and should be sharded.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use type1_core::dictionary;
use type1_core::engine::suggestion_limit;
use type1_core::hangul;
use type1_core::layout;
use type1_core::Profile;

const CORPUS: &str = include_str!("data/korean_daily_sentences.txt");
const RING_A: f32 = 1.0;
const RING_B: f32 = 1.5;
const RANDOM_PROBABILITIES: [f32; 4] = [0.1, 0.2, 0.3, 0.4];
const RANDOM_SEEDS: usize = 5;

const SAMPLE_WORDS: usize = 50;
const DOUBLE_WORDS: usize = 300;
const TRIPLE_WORDS: usize = 200;
const OTHER_WORDS: usize = 100;

/// Words printed per section by `word_failure_report`.
const REPORT_WORDS: usize = 200;
/// Known words sampled for the correction-miss part of the report.
const REPORT_KNOWN_WORDS: usize = 1_000;
/// Maximum sentence context stored per corpus word.
const REPORT_SAMPLE_CHARS: usize = 140;

#[derive(Debug)]
struct WordCase {
	text: String,
	jamo: Vec<char>,
	log_freq: f32,
	generated: bool,
	/// The word has an entry in the shipped dictionary.
	known: bool,
	/// Every jamo can be produced on the Sebeolsik layout.
	typeable: bool,
	/// Jamo with no key on the layout, sorted and deduplicated.
	missing_jamo: Vec<char>,
	/// Number of occurrences in the corpus.
	count: usize,
	/// First corpus line containing the word, truncated for the report.
	sample: String,
}

#[derive(Default)]
struct CorpusSummary {
	lines: usize,
	tokens: usize,
	hangul_tokens: usize,
	non_hangul_tokens: usize,
	distinct_words: usize,
	known: usize,
	unknown: usize,
	typeable: usize,
	untypeable: usize,
	short: usize,
	fault_cases: usize,
}

struct CorpusData {
	cases: Vec<WordCase>,
	summary: CorpusSummary,
}

static CORPUS_DATA: OnceLock<CorpusData> = OnceLock::new();

fn corpus_data() -> &'static CorpusData {
	CORPUS_DATA.get_or_init(|| {
		let mut summary = CorpusSummary::default();
		let mut words: BTreeMap<String, (usize, String)> = BTreeMap::new();

		for line in CORPUS.lines() {
			summary.lines += 1;
			let sample: String = line.trim().chars().take(REPORT_SAMPLE_CHARS).collect();
			for token in line.split_whitespace() {
				summary.tokens += 1;
				match clean_token(token) {
					Some(word) => {
						summary.hangul_tokens += 1;
						let entry = (
							words
							. entry(word.to_string())
							. or_insert_with(|| (0, sample.clone()))
						);
						entry.0 += 1;
					}
					None => summary.non_hangul_tokens += 1,
				}
			}
		}

		let layout = layout_model();
		let mut cases = Vec::with_capacity(words.len());
		for (word, (count, sample)) in words {
			let entry = dictionary::KOREAN.exact(&word);
			let jamo = hangul::decompose_keystrokes(&word);
			let mut missing_jamo: Vec<char> = (
				jamo
				. iter()
				. copied()
				. filter(|jamo| !layout.by_jamo.contains_key(jamo))
				. collect()
			);
			missing_jamo.sort_unstable();
			missing_jamo.dedup();
			let typeable = !jamo.is_empty() && missing_jamo.is_empty();
			let known = entry.is_some();
			let log_freq = entry.map(|entry| entry.log_freq).unwrap_or(0.0);
			let generated = (
				entry
				. is_some_and(|entry| entry.flags & dictionary::GENERATED != 0)
			);

			summary.distinct_words += 1;
			if known {
				summary.known += 1;
			} else {
				summary.unknown += 1;
			}
			if typeable {
				summary.typeable += 1;
			} else {
				summary.untypeable += 1;
			}
			if word.chars().count() < 2 {
				summary.short += 1;
			}

			cases.push(WordCase {
				text: word,
				jamo,
				log_freq,
				generated,
				known,
				typeable,
				missing_jamo,
				count,
				sample,
			});
		}
		summary.fault_cases = (
			cases
			. iter()
			. filter(|case| case.known && case.typeable && case.text.chars().count() >= 2)
			. count()
		);

		CorpusData { cases, summary }
	})
}

fn all_cases() -> &'static [WordCase] {
	&corpus_data().cases
}

fn corpus_summary() -> &'static CorpusSummary {
	&corpus_data().summary
}

fn fault_cases() -> Vec<&'static WordCase> {
	all_cases()
	. iter()
	. filter(|case| case.known && case.typeable && case.text.chars().count() >= 2)
	. collect()
}

fn is_hangul_word(text: &str) -> bool {
	text.chars().all(hangul::is_syllable)
}

fn is_typed_text(text: &str) -> bool {
	text.chars()
	. all(|c| hangul::is_syllable(c) || hangul::is_jamo(c))
}

fn clean_token(token: &str) -> Option<&str> {
	let token = token.trim_matches(|c: char| {
		matches!(
			c,
			| '.' | ',' | '!' | '?' | ':' | ';'
			| '~' | '…' | '·'
			| '"' | '“' | '”' | '‘' | '’' | '\''
			| '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'
		)
	});
	if token.is_empty() {
		return None;
	}
	is_hangul_word(token).then_some(token)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Band {
	Common,
	Mid,
	Rare,
}

impl Band {
	fn of(log_freq: f32) -> Self {
		if log_freq >= 5.0 {
			Band::Common
		} else if log_freq >= 3.0 {
			Band::Mid
		} else {
			Band::Rare
		}
	}

	fn label(self) -> &'static str {
		match self {
			Band::Common => "common",
			Band::Mid => "mid",
			Band::Rare => "rare",
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Form {
	Attested,
	Generated,
}

impl Form {
	fn of(generated: bool) -> Self {
		if generated {
			Form::Generated
		} else {
			Form::Attested
		}
	}

	fn label(self) -> &'static str {
		match self {
			Form::Attested => "attested",
			Form::Generated => "generated",
		}
	}
}

#[derive(Default)]
struct BandCount {
	total: usize,
	hits: usize,
}

fn sample_in_band_form(
	count: usize,
	band: Band,
	generated: bool,
) -> Vec<&'static WordCase> {
	let mut cases: Vec<&WordCase> = all_cases()
		. iter()
		. filter(|case| {
			case.known
			&& case.typeable
			&& case.text.chars().count() >= 2
			&& Band::of(case.log_freq) == band
			&& case.generated == generated
		})
		. collect();
	cases.sort_by(|a, b| {
		a.jamo
		. len()
		. cmp(&b.jamo.len())
		. then_with(|| a.text.cmp(&b.text))
	});
	if cases.len() <= count {
		return cases;
	}
	let step = cases.len() as f64 / count as f64;
	(0..count)
	. map(|index| cases[(index as f64 * step) as usize])
	. collect()
}

fn sample_by_band(total: usize) -> Vec<&'static WordCase> {
	let common = total * 2 / 5;
	let mid = total * 7 / 20;
	let rare = total.saturating_sub(common + mid);
	let mut out = Vec::new();
	for (band, count) in [
		(Band::Common, common),
		(Band::Mid, mid),
		(Band::Rare, rare),
	] {
		let attested = count / 2;
		let generated = count - attested;
		out.extend(sample_in_band_form(attested, band, false));
		out.extend(sample_in_band_form(generated, band, true));
	}
	out
}

#[derive(Clone, Copy, Debug)]
struct Key {
	jamo: char,
	x: f32,
	y: f32,
}

#[derive(Clone, Copy)]
enum Ring {
	A,
	B,
}

struct FaultLayout {
	by_jamo: BTreeMap<char, Key>,
	positions: BTreeMap<(i32, i32), char>,
	ring_a: BTreeMap<char, Vec<char>>,
	ring_b: BTreeMap<char, Vec<char>>,
}

const DRIFTS: [(f32, f32); 8] = [
	(-1.0, 0.0),
	(1.0, 0.0),
	(0.0, -1.0),
	(0.0, 1.0),
	(-1.0, -1.0),
	(1.0, -1.0),
	(-1.0, 1.0),
	(1.0, 1.0),
];

fn layout_model() -> &'static FaultLayout {
	static LAYOUT: OnceLock<FaultLayout> = OnceLock::new();
	LAYOUT.get_or_init(|| {
		let mut keys = Vec::new();
		let mut positions = BTreeMap::new();
		for letter in layout::SEBEOLSIK_LETTERS {
			let x = key_column(letter.id);
			let y = letter.row as f32 * 0.55;
			if let Some(jamo) = letter.commit.chars().next() {
				keys.push(Key { jamo, x, y });
				positions.insert((quantize(x), quantize(y)), jamo);
			}
			if let Some(jamo) = letter.shift_commit.chars().next() {
				keys.push(Key { jamo, x, y });
			}
		}
		keys.sort_by_key(|key| key.jamo as u32);
		keys.dedup_by_key(|key| key.jamo);

		let mut ring_a = BTreeMap::new();
		let mut ring_b = BTreeMap::new();
		for key in &keys {
			let mut near = Vec::new();
			let mut far = Vec::new();
			for other in &keys {
				if other.jamo == key.jamo {
					continue;
				}
				let distance = ((key.x - other.x).powi(2) + (key.y - other.y).powi(2)).sqrt();
				// Base and shift jamo share a key position. A shift mistake is
				// not a key-distance mistake, so keep it out of both rings.
				if distance <= 0.001 {
					continue;
				}
				if distance <= RING_A + 0.001 {
					near.push(other.jamo);
				}
				if distance <= RING_B + 0.001 {
					far.push(other.jamo);
				}
			}
			near.sort_unstable();
			near.dedup();
			far.sort_unstable();
			far.dedup();
			ring_a.insert(key.jamo, near);
			ring_b.insert(key.jamo, far);
		}

		FaultLayout {
			by_jamo: keys.into_iter().map(|key| (key.jamo, key)).collect(),
			positions,
			ring_a,
			ring_b,
		}
	})
}

fn quantize(value: f32) -> i32 {
	(value * 1000.0).round() as i32
}

/// Physical QWERTY column, matching the corrector's key geometry.
fn key_column(id: &str) -> f32 {
	match id.chars().last() {
		Some('q' | 'a' | 'z') => 0.0,
		Some('w' | 's' | 'x') => 1.0,
		Some('c'..='e') => 2.0,
		Some('r' | 'f' | 'v') => 3.0,
		Some('t' | 'g' | 'b') => 4.0,
		Some('y' | 'h' | 'n') => 5.0,
		Some('u' | 'j' | 'm') => 6.0,
		Some('i' | 'k') => 7.0,
		Some('o' | 'l') => 8.0,
		Some('p') => 9.0,
		_ => 0.0,
	}
}

impl FaultLayout {
	fn neighbors(&self, jamo: char, ring: Ring) -> &[char] {
		let map = match ring {
			Ring::A => &self.ring_a,
			Ring::B => &self.ring_b,
		};
		map.get(&jamo).map(Vec::as_slice).unwrap_or(&[])
	}

	fn key(&self, jamo: char) -> Option<&Key> {
		self.by_jamo.get(&jamo)
	}

	fn drift(&self, case: &WordCase) -> Vec<String> {
		let mut out = BTreeSet::new();
		for (dx, dy) in DRIFTS {
			let mut jamo = Vec::with_capacity(case.jamo.len());
			let mut complete = true;
			for &current in &case.jamo {
				let Some(key) = self.key(current) else {
					complete = false;
					break;
				};
				let target = (quantize(key.x + dx), quantize(key.y + dy * 0.55));
				let Some(&next) = self.positions.get(&target) else {
					complete = false;
					break;
				};
				jamo.push(next);
			}
			if complete && !jamo.is_empty() {
				out.insert(hangul::compose_jamo(&jamo));
			}
		}
		out.into_iter().collect()
	}
}

fn single_faults(case: &WordCase, ring: Ring) -> Vec<String> {
	let layout = layout_model();
	let mut out = BTreeSet::new();
	for (index, &jamo) in case.jamo.iter().enumerate() {
		for &neighbor in layout.neighbors(jamo, ring) {
			let mut faulted = case.jamo.clone();
			faulted[index] = neighbor;
			out.insert(hangul::compose_jamo(&faulted));
		}
	}
	out.into_iter().collect()
}

fn double_faults(case: &WordCase) -> Vec<String> {
	let layout = layout_model();
	if case.jamo.len() < 2 {
		return Vec::new();
	}
	let mut out = BTreeSet::new();
	for i in 0..case.jamo.len() {
		for j in i + 1..case.jamo.len() {
			for &first in layout.neighbors(case.jamo[i], Ring::A) {
				for &second in layout.neighbors(case.jamo[j], Ring::A) {
					let mut faulted = case.jamo.clone();
					faulted[i] = first;
					faulted[j] = second;
					out.insert(hangul::compose_jamo(&faulted));
				}
			}
		}
	}
	out.into_iter().collect()
}

/// Every triple of jamo positions, with a rotating choice of neighbouring
/// keys. This covers the position space without the full N^3 Cartesian
/// product.
fn triple_faults(case: &WordCase) -> Vec<String> {
	let layout = layout_model();
	if case.jamo.len() < 3 {
		return Vec::new();
	}
	let mut out = BTreeSet::new();
	for i in 0..case.jamo.len() {
		for j in i + 1..case.jamo.len() {
			for k in j + 1..case.jamo.len() {
				let first = layout.neighbors(case.jamo[i], Ring::A);
				let second = layout.neighbors(case.jamo[j], Ring::A);
				let third = layout.neighbors(case.jamo[k], Ring::A);
				if first.is_empty() || second.is_empty() || third.is_empty() {
					continue;
				}
				let rotations = 3.min(first.len().min(second.len()).min(third.len()));
				for rotation in 0..rotations {
					let mut faulted = case.jamo.clone();
					faulted[i] = first[rotation % first.len()];
					faulted[j] = second[(rotation + 1) % second.len()];
					faulted[k] = third[(rotation + 2) % third.len()];
					out.insert(hangul::compose_jamo(&faulted));
				}
			}
		}
	}
	out.into_iter().collect()
}

fn deletion_faults(case: &WordCase) -> Vec<String> {
	let mut out = BTreeSet::new();
	for index in 0..case.jamo.len() {
		let mut faulted = case.jamo.clone();
		faulted.remove(index);
		if !faulted.is_empty() {
			out.insert(hangul::compose_jamo(&faulted));
		}
	}
	out.into_iter().collect()
}

fn insertion_faults(case: &WordCase) -> Vec<String> {
	let layout = layout_model();
	let mut out = BTreeSet::new();
	for (index, &jamo) in case.jamo.iter().enumerate() {
		for &neighbor in layout.neighbors(jamo, Ring::A) {
			let mut faulted = case.jamo.clone();
			faulted.insert(index + 1, neighbor);
			out.insert(hangul::compose_jamo(&faulted));
		}
	}
	out.into_iter().collect()
}

fn transposition_faults(case: &WordCase) -> Vec<String> {
	let mut out = BTreeSet::new();
	for index in 0..case.jamo.len().saturating_sub(1) {
		let mut faulted = case.jamo.clone();
		faulted.swap(index, index + 1);
		out.insert(hangul::compose_jamo(&faulted));
	}
	out.into_iter().collect()
}

struct Rng(u64);

impl Rng {
	fn new(seed: u64) -> Self {
		Rng(seed | 1)
	}

	fn next(&mut self) -> u64 {
		let mut value = self.0;
		value ^= value << 13;
		value ^= value >> 7;
		value ^= value << 17;
		self.0 = value;
		value
	}

	fn below(&mut self, limit: usize) -> usize {
		(self.next() % limit as u64) as usize
	}

	fn chance(&mut self) -> f32 {
		(self.next() >> 40) as f32 / (1u64 << 24) as f32
	}
}

fn seed_for(case: &WordCase, salt: u64, iteration: usize) -> u64 {
	let mut hash = 0xcbf2_9ce4_8422_2325u64;
	for byte in case.text.as_bytes() {
		hash ^= u64::from(*byte);
		hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
	}
	hash ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ iteration as u64
}

fn random_fault(case: &WordCase, probability: f32, seed: u64) -> Option<String> {
	let layout = layout_model();
	let mut rng = Rng::new(seed);
	let mut faulted = case.jamo.clone();
	let mut count = 0usize;
	for (index, &jamo) in case.jamo.iter().enumerate() {
		if rng.chance() >= probability {
			continue;
		}
		let neighbors = layout.neighbors(jamo, Ring::A);
		if neighbors.is_empty() {
			continue;
		}
		faulted[index] = neighbors[rng.below(neighbors.len())];
		count += 1;
	}
	(count > 0).then(|| hangul::compose_jamo(&faulted))
}

#[derive(Default)]
struct Stats {
	total: usize,
	hits: usize,
	known_typos: usize,
	invalid: usize,
	short: usize,
	misses: usize,
	rank_sum: usize,
	examples: Vec<String>,
	by_band: BTreeMap<Band, BandCount>,
	by_form: BTreeMap<Form, BandCount>,
}

impl Stats {
	fn rate(&self) -> f64 {
		if self.total == 0 {
			0.0
		} else {
			self.hits as f64 / self.total as f64
		}
	}

	fn report(&self, label: &str) {
		let average_rank = if self.total == 0 {
			0.0
		} else {
			self.rank_sum as f64 / self.total as f64
		};
		println!(
			"{label}: {}/{} hits ({:.1}%), known typos {}, invalid {}, short {}, misses {}, avg rank {:.2}",
			self.hits,
			self.total,
			self.rate() * 100.0,
			self.known_typos,
			self.invalid,
			self.short,
			self.misses,
			average_rank
		);
		for (band, count) in &self.by_band {
			let rate = if count.total == 0 {
				0.0
			} else {
				count.hits as f64 / count.total as f64
			};
			println!(
				"  {}: {}/{} ({:.1}%)",
				band.label(),
				count.hits,
				count.total,
				rate * 100.0
			);
		}
		for (form, count) in &self.by_form {
			let rate = if count.total == 0 {
				0.0
			} else {
				count.hits as f64 / count.total as f64
			};
			println!(
				"  {}: {}/{} ({:.1}%)",
				form.label(),
				count.hits,
				count.total,
				rate * 100.0
			);
		}
		for example in self.examples.iter().take(8) {
			println!("  {example}");
		}
	}

	fn assert_rate(&self, label: &str, minimum: f64) {
		assert!(self.total > 0, "{label}: no valid fault cases");
		assert!(
			self.rate() >= minimum,
			"{label}: {:.1}% is below the {:.1}% floor ({} / {}); examples: {:?}",
			self.rate() * 100.0,
			minimum * 100.0,
			self.hits,
			self.total,
			self.examples
		);
	}

	fn assert_band_rate(&self, band: Band, minimum: f64) {
		let count = self.by_band.get(&band).expect("band has no cases");
		let rate = if count.total == 0 {
			0.0
		} else {
			count.hits as f64 / count.total as f64
		};
		assert!(
			count.total > 0,
			"{}: no valid fault cases",
			band.label()
		);
		assert!(
			rate >= minimum,
			"{}: {:.1}% is below the {:.1}% floor ({} / {})",
			band.label(),
			rate * 100.0,
			minimum * 100.0,
			count.hits,
			count.total
		);
	}

	fn assert_form_rate(&self, form: Form, minimum: f64) {
		let count = self.by_form.get(&form).expect("form has no cases");
		let rate = if count.total == 0 {
			0.0
		} else {
			count.hits as f64 / count.total as f64
		};
		assert!(
			count.total > 0,
			"{}: no valid fault cases",
			form.label()
		);
		assert!(
			rate >= minimum,
			"{}: {:.1}% is below the {:.1}% floor ({} / {})",
			form.label(),
			rate * 100.0,
			minimum * 100.0,
			count.hits,
			count.total
		);
	}
}

fn check_variant(profile: &Profile, case: &WordCase, typed: String, stats: &mut Stats) {
	if typed == case.text {
		return;
	}
	if !is_typed_text(&typed) {
		stats.invalid += 1;
		return;
	}
	if typed.chars().count() < 2 {
		stats.short += 1;
		return;
	}
	if dictionary::KOREAN.exact(&typed).is_some() {
		stats.known_typos += 1;
		return;
	}

	let suggestion = profile.suggest(&typed);
	let limit = suggestion_limit(&case.text);
	let rank = (
		suggestion
		. candidates
		. iter()
		. position(|candidate| candidate.text == case.text)
	);
	stats.total += 1;
	let band = Band::of(case.log_freq);
	let form = Form::of(case.generated);
	stats.by_band.entry(band).or_default().total += 1;
	stats.by_form.entry(form).or_default().total += 1;
	if let Some(rank) = rank {
		stats.rank_sum += rank;
	}
	if rank.is_some_and(|rank| rank < limit) {
		stats.hits += 1;
		stats.by_band.entry(band).or_default().hits += 1;
		stats.by_form.entry(form).or_default().hits += 1;
	} else {
		stats.misses += 1;
		if stats.examples.len() < 8 {
			stats.examples.push(format!(
				"{} -> {} (rank {:?}, limit {}, {} candidates)",
				case.text,
				typed,
				rank,
				limit,
				suggestion.candidates.len()
			));
		}
	}
}

fn run<F>(profile: &Profile, cases: &[&WordCase], mut variants: F) -> Stats
where
	F: FnMut(&WordCase) -> Vec<String>,
{
	let mut stats = Stats::default();
	for case in cases {
		for typed in variants(case) {
			check_variant(profile, case, typed, &mut stats);
		}
	}
	stats
}

fn run_random(
	profile: &Profile,
	cases: &[&WordCase],
	probability: f32,
	salt: u64,
) -> Stats {
	let mut stats = Stats::default();
	for case in cases {
		for iteration in 0..RANDOM_SEEDS {
			let seed = seed_for(case, salt, iteration);
			let Some(typed) = random_fault(case, probability, seed) else {
				continue;
			};
			check_variant(profile, case, typed, &mut stats);
		}
	}
	stats
}

#[test]
fn corpus_and_fault_model_are_complete() {
	let summary = corpus_summary();
	let cases = all_cases();
	let fault_cases = fault_cases();
	assert!(
		CORPUS.lines().count() >= 19_000,
		"corpus has only {} lines",
		CORPUS.lines().count()
	);
	assert_eq!(summary.distinct_words, cases.len());
	assert_eq!(summary.known + summary.unknown, summary.distinct_words);
	assert_eq!(summary.typeable + summary.untypeable, summary.distinct_words);
	assert_eq!(
		summary.hangul_tokens + summary.non_hangul_tokens,
		summary.tokens,
		"corpus tokens must be either Hangul words or counted as non-Hangul"
	);
	assert!(
		fault_cases.len() >= 10_000,
		"only {} known, typeable words",
		fault_cases.len()
	);
	assert_eq!(summary.fault_cases, fault_cases.len());
	assert!(cases.len() >= fault_cases.len());
	let jamo: usize = fault_cases.iter().map(|case| case.jamo.len()).sum();
	assert!(jamo >= 75_000, "only {jamo} jamo");

	println!(
		"corpus: {} lines, {} tokens ({} Hangul, {} non-Hangul), {} distinct words ({} known, {} unknown), {} typeable, {} untypeable, {} fault cases",
		summary.lines,
		summary.tokens,
		summary.hangul_tokens,
		summary.non_hangul_tokens,
		summary.distinct_words,
		summary.known,
		summary.unknown,
		summary.typeable,
		summary.untypeable,
		summary.fault_cases
	);

	let layout = layout_model();
	assert_eq!(layout.ring_a.len(), layout.by_jamo.len());
	assert_eq!(layout.ring_b.len(), layout.by_jamo.len());
	assert!(layout.by_jamo.len() >= 26, "only {} keys", layout.by_jamo.len());
	for (jamo, neighbors) in &layout.ring_a {
		assert!(!neighbors.is_empty(), "{jamo:?} has no adjacent key");
	}
	for case in fault_cases.iter().take(1_000) {
		for jamo in &case.jamo {
			assert!(
				layout.by_jamo.contains_key(jamo),
				"{:?} is missing from the layout",
				jamo
			);
		}
	}
}

#[test]
fn single_fault_matrix_covers_every_jamo() {
	let layout = layout_model();
	for case in sample_by_band(5) {
		for &jamo in &case.jamo {
			assert!(
				!layout.neighbors(jamo, Ring::A).is_empty(),
				"{jamo:?} has no adjacent key"
			);
		}
		let variants = single_faults(case, Ring::A);
		assert!(
			variants.len() >= case.jamo.len(),
			"{}: only {} variants for {} jamo",
			case.text,
			variants.len(),
			case.jamo.len()
		);
		assert!(
			variants.iter().all(|variant| variant != &case.text),
			"{} produced the original word",
			case.text
		);
	}
}

#[test]
#[ignore = "slow: release-mode multi-layer fault smoke test"]
fn daily_fault_smoke() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let mut cases = sample_in_band_form(6, Band::Common, false);
	cases.extend(sample_in_band_form(3, Band::Mid, false));
	cases.extend(sample_in_band_form(3, Band::Common, true));

	let single = run(&profile, &cases, |case| single_faults(case, Ring::A));
	single.report("single-key ring A");
	single.assert_band_rate(Band::Common, 0.60);
	single.assert_band_rate(Band::Mid, 0.75);
	single.assert_form_rate(Form::Attested, 0.85);
	single.assert_form_rate(Form::Generated, 0.25);

	let drift = run(&profile, &cases, |case| layout_model().drift(case));
	drift.report("uniform drift");
	drift.assert_rate("uniform drift", 0.0);

	for probability in [0.2, 0.3] {
		let stats = run_random(&profile, &cases, probability, 7);
		stats.report(&format!("random p={probability:.1}"));
		stats.assert_form_rate(
			Form::Attested,
			if probability == 0.2 { 0.80 } else { 0.65 },
		);
		stats.assert_form_rate(Form::Generated, 0.20);
	}
}

fn sample_matrix_words() -> usize {
	std::env::var("KOREAN_FAULT_SAMPLE")
	. ok()
	. and_then(|value| value.parse().ok())
	. unwrap_or(SAMPLE_WORDS)
}

#[test]
#[ignore = "slow: multi-layer sample matrix"]
fn sample_matrix() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = sample_by_band(sample_matrix_words());

	for (label, stats) in [
		(
			"single-key ring A",
			run(&profile, &cases, |case| single_faults(case, Ring::A)),
		),
		(
			"single-key ring B",
			run(&profile, &cases, |case| single_faults(case, Ring::B)),
		),
		(
			"uniform drift",
			run(&profile, &cases, |case| layout_model().drift(case)),
		),
		(
			"double faults",
			run(&profile, &cases, double_faults),
		),
		(
			"triple faults",
			run(&profile, &cases, triple_faults),
		),
		(
			"deletions",
			run(&profile, &cases, deletion_faults),
		),
		(
			"insertions",
			run(&profile, &cases, insertion_faults),
		),
		(
			"transpositions",
			run(&profile, &cases, transposition_faults),
		),
	] {
		stats.report(label);
		stats.assert_rate(label, 0.0);
		match label {
			"single-key ring A" => {
				stats.assert_band_rate(Band::Common, 0.85);
				stats.assert_band_rate(Band::Mid, 0.55);
				stats.assert_form_rate(Form::Attested, 0.70);
				stats.assert_form_rate(Form::Generated, 0.30);
			}
			"single-key ring B" => {
				stats.assert_band_rate(Band::Common, 0.80);
				stats.assert_band_rate(Band::Mid, 0.55);
				stats.assert_form_rate(Form::Attested, 0.70);
				stats.assert_form_rate(Form::Generated, 0.30);
			}
			"double faults" => {
				stats.assert_band_rate(Band::Common, 0.65);
				stats.assert_band_rate(Band::Mid, 0.35);
				stats.assert_form_rate(Form::Attested, 0.40);
				stats.assert_form_rate(Form::Generated, 0.25);
			}
			"triple faults" => {
				stats.assert_band_rate(Band::Common, 0.60);
				stats.assert_band_rate(Band::Mid, 0.30);
				stats.assert_form_rate(Form::Attested, 0.15);
				stats.assert_form_rate(Form::Generated, 0.30);
			}
			"deletions" => {
				stats.assert_band_rate(Band::Common, 0.35);
				stats.assert_band_rate(Band::Mid, 0.20);
				stats.assert_form_rate(Form::Attested, 0.35);
				stats.assert_form_rate(Form::Generated, 0.10);
			}
			"insertions" => {
				stats.assert_band_rate(Band::Common, 0.65);
				stats.assert_band_rate(Band::Mid, 0.50);
				stats.assert_form_rate(Form::Attested, 0.75);
				stats.assert_form_rate(Form::Generated, 0.25);
			}
			"transpositions" => {
				stats.assert_band_rate(Band::Common, 0.50);
				stats.assert_band_rate(Band::Mid, 0.35);
				stats.assert_form_rate(Form::Attested, 0.35);
				stats.assert_form_rate(Form::Generated, 0.25);
			}
			_ => {}
		}
	}

	for (index, probability) in RANDOM_PROBABILITIES.iter().enumerate() {
		let stats = run_random(&profile, &cases, *probability, 100 + index as u64);
		stats.report(&format!("random p={probability:.1}"));
		stats.assert_rate(&format!("random p={probability:.1}"), 0.0);
		stats.assert_band_rate(Band::Common, 0.50);
		stats.assert_band_rate(Band::Mid, 0.25);
		stats.assert_form_rate(Form::Attested, 0.25);
		stats.assert_form_rate(Form::Generated, 0.20);
	}
}

#[test]
#[ignore = "hours: exhaustive single-key matrix, ring A"]
fn exhaustive_single_ring_a() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = fault_cases();
	let stats = run(&profile, &cases, |case| single_faults(case, Ring::A));
	stats.report("exhaustive single-key ring A");
	// Report-only: the full sweep sets the baseline for a future gate.
	stats.assert_rate("exhaustive single-key ring A", 0.0);
}

#[test]
#[ignore = "hours: exhaustive single-key matrix, ring B"]
fn exhaustive_single_ring_b() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = fault_cases();
	let stats = run(&profile, &cases, |case| single_faults(case, Ring::B));
	stats.report("exhaustive single-key ring B");
	// Report-only: the full sweep sets the baseline for a future gate.
	stats.assert_rate("exhaustive single-key ring B", 0.0);
}

#[test]
#[ignore = "hours: exhaustive uniform drift"]
fn exhaustive_drift() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = fault_cases();
	let stats = run(&profile, &cases, |case| layout_model().drift(case));
	stats.report("exhaustive uniform drift");
	// Report-only: uniform drift is a stress test, not a gate.
	stats.assert_rate("exhaustive uniform drift", 0.0);
}

#[test]
#[ignore = "hours: exhaustive random multi-fault sweep"]
fn exhaustive_random() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = fault_cases();
	for (index, probability) in RANDOM_PROBABILITIES.iter().enumerate() {
		let stats = run_random(&profile, &cases, *probability, 200 + index as u64);
		stats.report(&format!("exhaustive random p={probability:.1}"));
		stats.assert_rate(&format!("exhaustive random p={probability:.1}"), 0.0);
	}
}

#[test]
#[ignore = "hours: exhaustive double faults on a stratified sample"]
fn exhaustive_double_sample() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = sample_by_band(DOUBLE_WORDS);
	let stats = run(&profile, &cases, double_faults);
	stats.report("double faults sample");
	// Report-only: multi-fault rates are a diagnostic baseline.
	stats.assert_rate("double faults sample", 0.0);
}

#[test]
#[ignore = "hours: triple faults on a stratified sample"]
fn exhaustive_triple_sample() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = sample_by_band(TRIPLE_WORDS);
	let stats = run(&profile, &cases, triple_faults);
	stats.report("triple faults sample");
	// Report-only: multi-fault rates are a diagnostic baseline.
	stats.assert_rate("triple faults sample", 0.0);
}

#[test]
#[ignore = "hours: deletion, insertion and transposition sample"]
fn exhaustive_other_faults() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let cases = sample_by_band(OTHER_WORDS);
	for (label, stats) in [
		("deletions", run(&profile, &cases, deletion_faults)),
		("insertions", run(&profile, &cases, insertion_faults)),
		("transpositions", run(&profile, &cases, transposition_faults)),
	] {
		stats.report(label);
		// Report-only: these channels set the baseline for a future gate.
		stats.assert_rate(label, 0.0);
	}
}

fn report_known_words() -> usize {
	std::env::var("KOREAN_REPORT_KNOWN")
	. ok()
	. and_then(|value| value.parse().ok())
	. unwrap_or(REPORT_KNOWN_WORDS)
}

/// Print the words behind the pass/fail statistics: unknown dictionary
/// candidates, untypeable words, and known words whose single-key typos never
/// reached the suggestion window.
#[test]
#[ignore = "report: prints corpus words the keyboard fails to correct or suggest"]
fn word_failure_report() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let summary = corpus_summary();
	let cases = all_cases();

	println!("corpus lines: {}", summary.lines);
	println!(
		"tokens: {} ({} Hangul, {} non-Hangul)",
		summary.tokens, summary.hangul_tokens, summary.non_hangul_tokens
	);
	println!(
		"distinct words: {} ({} known, {} unknown)",
		summary.distinct_words, summary.known, summary.unknown
	);
	println!(
		"typeable: {} ({} untypeable), one syllable: {}",
		summary.typeable, summary.untypeable, summary.short
	);
	println!(
		"fault cases (known, typeable, at least two syllables): {}",
		summary.fault_cases
	);

	let mut unknown: Vec<&WordCase> = (
		cases
		. iter()
		. filter(|case| !case.known && case.typeable)
		. collect()
	);
	unknown.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.text.cmp(&b.text)));
	println!("\n== unknown typeable words: {} ==", unknown.len());
	for case in unknown.iter().take(REPORT_WORDS) {
		let suggestion = profile.suggest(&case.text);
		let top = (
			suggestion
			. candidates
			. first()
			. map(|candidate| candidate.text.as_str())
			. unwrap_or("-")
		);
		let false_correction = suggestion.apply && top != case.text.as_str();
		println!(
			"UNKNOWN\t{}\tcount={}\tapply={}\ttop={}\tfalse_correction={}\tsample={}",
			case.text, case.count, suggestion.apply, top, false_correction, case.sample
		);
	}

	let mut untypeable: Vec<&WordCase> = (
		cases
		. iter()
		. filter(|case| !case.typeable)
		. collect()
	);
	untypeable.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.text.cmp(&b.text)));
	println!("\n== untypeable words: {} ==", untypeable.len());
	for case in untypeable.iter().take(REPORT_WORDS) {
		let suggestion = profile.suggest(&case.text);
		let top = (
			suggestion
			. candidates
			. first()
			. map(|candidate| candidate.text.as_str())
			. unwrap_or("-")
		);
		println!(
			"UNTYPEABLE\t{}\tcount={}\tknown={}\tmissing={:?}\tapply={}\ttop={}\tsample={}",
			case.text, case.count, case.known, case.missing_jamo, suggestion.apply, top, case.sample
		);
	}

	let mut known = sample_by_band(report_known_words());
	let short_known: Vec<&WordCase> = (
		cases
		. iter()
		. filter(|case| {
			case.known && case.typeable && case.text.chars().count() < 2
		})
		. collect()
	);
	if !short_known.is_empty() {
		println!(
			"\nknown one-syllable words added to the correction sample: {}",
			short_known.len()
		);
		known.extend(short_known);
	}
	println!(
		"known words in correction sample: {} (set KOREAN_REPORT_KNOWN to change the banded sample)",
		known.len()
	);
	let mut misses = Vec::new();
	for case in known {
		let mut attempts = 0usize;
		let mut hits = 0usize;
		let mut best_rank: Option<usize> = None;
		for typed in single_faults(case, Ring::A) {
			if typed == case.text || !is_typed_text(&typed) || typed.chars().count() < 2 {
				continue;
			}
			if dictionary::KOREAN.exact(&typed).is_some() {
				continue;
			}
			attempts += 1;
			let suggestion = profile.suggest(&typed);
			let limit = suggestion_limit(&case.text);
			let rank = (
				suggestion
				. candidates
				. iter()
				. position(|candidate| candidate.text == case.text)
			);
			if rank.is_some_and(|rank| rank < limit) {
				hits += 1;
			}
			if let Some(rank) = rank {
				best_rank = Some(best_rank.map_or(rank, |best| best.min(rank)));
			}
		}
		if attempts > 0 && hits < attempts {
			misses.push((case, attempts, hits, best_rank));
		}
	}
	misses.sort_by(|a, b| b.0.count.cmp(&a.0.count).then_with(|| a.0.text.cmp(&b.0.text)));
	println!(
		"\n== known words with missed single-key typos: {} ==",
		misses.len()
	);
	for (case, attempts, hits, best_rank) in misses.iter().take(REPORT_WORDS) {
		println!(
			"KNOWN_MISS\t{}\tcount={}\tattempts={}\thits={}\tbest_rank={:?}\tsample={}",
			case.text, case.count, attempts, hits, best_rank, case.sample
		);
	}
}
