//! Latin-script daily-life fault-injection tests.
//!
//! Each fixture is a `source, id, author, text` TSV built by
//! `scripts/build-daily-corpora.py`. Corpus words are not filtered against the
//! shipped dictionary: known words go through the keyboard fault matrix, while
//! unknown words are kept for the dictionary-gap report.
//!
//! Run a language smoke test with:
//!
//! ```text
//! cargo test --release --test daily_faults english_daily_smoke -- --nocapture
//! ```
//!
//! Print the words the keyboard fails to correct or suggest with:
//!
//! ```text
//! cargo test --release --test daily_faults -- --ignored --exact daily_failure_report --nocapture
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use type1_core::dictionary::{self, Dictionary};
use type1_core::engine::suggestion_limit;
use type1_core::layout::{Layout, AZERTY, QWERTY};
use type1_core::lexicon::fold;
use type1_core::Profile;

const EN_CORPUS: &str = include_str!("data/en_daily_sentences.tsv");
const ES_CORPUS: &str = include_str!("data/es_daily_sentences.tsv");
const FR_CORPUS: &str = include_str!("data/fr_daily_sentences.tsv");
const IT_CORPUS: &str = include_str!("data/it_daily_sentences.tsv");

const SAMPLE_WORDS: usize = 120;
const REPORT_WORDS: usize = 200;
const REPORT_KNOWN_WORDS: usize = 1_000;
const RANDOM_SEEDS: usize = 3;

#[derive(Clone, Copy)]
struct Lang {
	id: &'static str,
	layout_id: &'static str,
	corpus: &'static str,
	elisions: bool,
	contractions: bool,
}

static LANGS: [Lang; 4] = [
	Lang {
		id: "en",
		layout_id: "qwerty",
		corpus: EN_CORPUS,
		elisions: false,
		contractions: true,
	},
	Lang {
		id: "es",
		layout_id: "qwerty",
		corpus: ES_CORPUS,
		elisions: false,
		contractions: false,
	},
	Lang {
		id: "fr",
		layout_id: "azerty",
		corpus: FR_CORPUS,
		elisions: true,
		contractions: false,
	},
	Lang {
		id: "it",
		layout_id: "qwerty",
		corpus: IT_CORPUS,
		elisions: true,
		contractions: false,
	},
];

fn languages() -> &'static [Lang] {
	&LANGS
}

fn language(id: &str) -> &'static Lang {
	languages()
		. iter()
		.find(|language| language.id == id)
		.unwrap_or_else(|| panic!("unknown language {id}"))
}

fn dictionary(id: &str) -> &'static Dictionary {
	match id {
		"en" => &dictionary::ENGLISH,
		"es" => &dictionary::SPANISH,
		"fr" => &dictionary::FRENCH,
		"it" => &dictionary::ITALIAN,
		_ => panic!("unknown language {id}"),
	}
}

#[derive(Debug)]
struct KnownCase {
	text: String,
	log_freq: f32,
	count: usize,
	sample: String,
}

#[derive(Debug)]
struct UnknownCase {
	text: String,
	count: usize,
	capitalized: bool,
	sample: String,
}

struct KnownAgg {
	count: usize,
	sample: String,
	log_freq: f32,
	faultable: bool,
}

struct UnknownAgg {
	count: usize,
	sample: String,
	capitalized: bool,
}

#[derive(Default)]
struct Corpus {
	known: Vec<KnownCase>,
	unknown: Vec<UnknownCase>,
	sentences: usize,
	tokens: usize,
	known_tokens: usize,
	elision_tokens: usize,
	contraction_tokens: usize,
	unknown_tokens: usize,
}

fn words(text: &str) -> Vec<String> {
	let mut out = Vec::new();
	let mut current = String::new();
	for c in text.chars() {
		if c.is_alphabetic() || c == '\'' || c == '’' {
			current.push(c);
		} else if !current.is_empty() {
			push_word(&mut out, &mut current);
		}
	}
	if !current.is_empty() {
		push_word(&mut out, &mut current);
	}
	out
}

fn push_word(out: &mut Vec<String>, current: &mut String) {
	let trimmed = current.trim_matches(|c| c == '\'' || c == '’');
	if !trimmed.is_empty() {
		out.push(trimmed.to_string());
	}
	current.clear();
}

fn build_corpus(lang: &Lang) -> Corpus {
	let dict = dictionary(lang.id);
	let mut known: BTreeMap<String, KnownAgg> = BTreeMap::new();
	let mut unknown: BTreeMap<String, UnknownAgg> = BTreeMap::new();
	let mut corpus = Corpus::default();

	for line in lang.corpus.lines() {
		if line.starts_with('#') {
			continue;
		}
		let mut parts = line.splitn(4, '\t');
		let _source = parts.next();
		let _id = parts.next();
		let _author = parts.next();
		let Some(text) = parts.next() else {
			continue;
		};
		corpus.sentences += 1;
		for token in words(text) {
			corpus.tokens += 1;
			let lower = token.to_lowercase().replace('’', "'");
			if lower.is_empty() {
				continue;
			}
			if let Some(entry) = dict.folded(&fold(&lower)) {
				let key = entry.text.to_string();
				let agg = known.entry(key).or_insert_with(|| KnownAgg {
					count: 0,
					sample: text.to_string(),
					log_freq: entry.log_freq,
					faultable: entry.text.chars().count() >= 2,
				});
				agg.count += 1;
				corpus.known_tokens += 1;
				continue;
			}
			if lang.elisions {
				if let Some((_, rest)) = lower.rsplit_once('\'') {
					if let Some(entry) = dict.folded(&fold(rest)) {
						let key = entry.text.to_string();
						let agg = known.entry(key).or_insert_with(|| KnownAgg {
							count: 0,
							sample: text.to_string(),
							log_freq: entry.log_freq,
							faultable: entry.text.chars().count() >= 2,
						});
						agg.count += 1;
						corpus.known_tokens += 1;
						corpus.elision_tokens += 1;
						continue;
					}
				}
			}
			if lang.contractions {
				let stripped = lower.replace('\'', "");
				if stripped != lower && dict.folded(&fold(&stripped)).is_some() {
					corpus.contraction_tokens += 1;
					continue;
				}
			}
			let agg = unknown.entry(lower.clone()).or_insert_with(|| UnknownAgg {
				count: 0,
				sample: text.to_string(),
				capitalized: false,
			});
			agg.count += 1;
			agg.capitalized |= token
				. chars()
				.next()
				. is_some_and(|c| c.is_uppercase());
			corpus.unknown_tokens += 1;
		}
	}

	corpus.known = known
		. into_iter()
		.filter(|(_, agg)| agg.faultable)
		.map(|(text, agg)| KnownCase {
			text,
			log_freq: agg.log_freq,
			count: agg.count,
			sample: agg.sample,
		})
		.collect();
	corpus.unknown = unknown
		. into_iter()
		.map(|(text, agg)| UnknownCase {
			text,
			count: agg.count,
			capitalized: agg.capitalized,
			sample: agg.sample,
		})
		.collect();
	corpus
}

fn corpora() -> &'static [Corpus] {
	static CORPORA: OnceLock<Vec<Corpus>> = OnceLock::new();
	CORPORA.get_or_init(|| languages().iter().map(build_corpus).collect())
}

fn corpus(id: &str) -> &'static Corpus {
	let index = languages()
		. iter()
		.position(|language| language.id == id)
		.unwrap();
	&corpora()[index]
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

#[derive(Clone, Copy)]
struct Key {
	x: f32,
	y: f32,
}

struct KeyLayout {
	ring_a: BTreeMap<char, Vec<char>>,
	ring_b: BTreeMap<char, Vec<char>>,
}

fn build_key_layout(layout: &Layout) -> KeyLayout {
	let mut keys = BTreeMap::new();
	for (index, letter) in layout.letters.iter().enumerate() {
		let Some(ch) = letter.commit.chars().next() else {
			continue;
		};
		if !ch.is_alphabetic() {
			continue;
		}
		keys.insert(
			ch.to_ascii_lowercase(),
			Key {
				x: (index / 3) as f32,
				y: letter.row as f32 * 0.55,
			},
		);
	}

	let mut ring_a = BTreeMap::new();
	let mut ring_b = BTreeMap::new();
	for (&ch, key) in &keys {
		let mut near = Vec::new();
		let mut far = Vec::new();
		for (&other, other_key) in &keys {
			if other == ch {
				continue;
			}
			let distance =
				((key.x - other_key.x).powi(2) + (key.y - other_key.y).powi(2)).sqrt();
			if distance <= 1.0 + 0.001 {
				near.push(other);
			}
			if distance <= 1.5 + 0.001 {
				far.push(other);
			}
		}
		near.sort_unstable();
		far.sort_unstable();
		ring_a.insert(ch, near);
		ring_b.insert(ch, far);
	}
	KeyLayout { ring_a, ring_b }
}

fn key_layout(id: &str) -> &'static KeyLayout {
	static QWERTY_KEYS: OnceLock<KeyLayout> = OnceLock::new();
	static AZERTY_KEYS: OnceLock<KeyLayout> = OnceLock::new();
	match id {
		"azerty" => AZERTY_KEYS.get_or_init(|| build_key_layout(&AZERTY)),
		"qwerty" => QWERTY_KEYS.get_or_init(|| build_key_layout(&QWERTY)),
		_ => panic!("unknown layout {id}"),
	}
}

impl KeyLayout {
	fn base(&self, c: char) -> Option<char> {
		if c.is_ascii_alphabetic() {
			return Some(c.to_ascii_lowercase());
		}
		let folded = fold(&c.to_string());
		let mut chars = folded.chars();
		match (chars.next(), chars.next()) {
			(Some(ch), None) if ch.is_alphabetic() => Some(ch),
			_ => None,
		}
	}

	fn neighbors(&self, c: char, ring: Ring) -> &[char] {
		let Some(base) = self.base(c) else {
			return &[];
		};
		let map = match ring {
			Ring::A => &self.ring_a,
			Ring::B => &self.ring_b,
		};
		map.get(&base).map(Vec::as_slice).unwrap_or(&[])
	}

}

#[derive(Clone, Copy)]
enum Ring {
	A,
	B,
}

fn replace_char(chars: &[char], index: usize, replacement: char) -> String {
	let mut copy = chars.to_vec();
	copy[index] = replacement;
	copy.into_iter().collect()
}

fn single_faults(keys: &KeyLayout, case: &KnownCase, ring: Ring) -> Vec<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut out = BTreeSet::new();
	for (index, &ch) in chars.iter().enumerate() {
		if !ch.is_alphabetic() {
			continue;
		}
		for &neighbor in keys.neighbors(ch, ring) {
			out.insert(replace_char(&chars, index, neighbor));
		}
	}
	out.into_iter().collect()
}

fn double_faults(keys: &KeyLayout, case: &KnownCase) -> Vec<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut out = BTreeSet::new();
	for i in 0..chars.len() {
		if !chars[i].is_alphabetic() {
			continue;
		}
		for j in i + 1..chars.len() {
			if !chars[j].is_alphabetic() {
				continue;
			}
			for &first in keys.neighbors(chars[i], Ring::A) {
				for &second in keys.neighbors(chars[j], Ring::A) {
					let mut copy = chars.clone();
					copy[i] = first;
					copy[j] = second;
					out.insert(copy.into_iter().collect());
				}
			}
		}
	}
	out.into_iter().collect()
}

fn deletion_faults(case: &KnownCase) -> Vec<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut out = BTreeSet::new();
	for index in 0..chars.len() {
		if !chars[index].is_alphabetic() {
			continue;
		}
		let mut copy = chars.clone();
		copy.remove(index);
		out.insert(copy.into_iter().collect());
	}
	out.into_iter().collect()
}

fn insertion_faults(keys: &KeyLayout, case: &KnownCase) -> Vec<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut out = BTreeSet::new();
	for (index, &ch) in chars.iter().enumerate() {
		if !ch.is_alphabetic() {
			continue;
		}
		for &neighbor in keys.neighbors(ch, Ring::A) {
			let mut copy = chars.clone();
			copy.insert(index + 1, neighbor);
			out.insert(copy.into_iter().collect());
		}
	}
	out.into_iter().collect()
}

fn transposition_faults(case: &KnownCase) -> Vec<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut out = BTreeSet::new();
	for index in 0..chars.len().saturating_sub(1) {
		if !chars[index].is_alphabetic() || !chars[index + 1].is_alphabetic() {
			continue;
		}
		let mut copy = chars.clone();
		copy.swap(index, index + 1);
		out.insert(copy.into_iter().collect());
	}
	out.into_iter().collect()
}

fn accent_faults(case: &KnownCase) -> Vec<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut out = BTreeSet::new();
	let folded = fold(&case.text);
	if folded != case.text.to_lowercase() {
		out.insert(folded);
	}
	for (index, &ch) in chars.iter().enumerate() {
		let folded_char = fold(&ch.to_string());
		if folded_char != ch.to_lowercase().to_string() && folded_char.chars().count() == 1 {
			out.insert(replace_char(
				&chars,
				index,
				folded_char.chars().next().unwrap(),
			));
		}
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

fn seed_for(case: &KnownCase, salt: u64, iteration: usize) -> u64 {
	let mut hash = 0xcbf2_9ce4_8422_2325u64;
	for byte in case.text.as_bytes() {
		hash ^= u64::from(*byte);
		hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
	}
	hash ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ iteration as u64
}

fn random_fault(
	keys: &KeyLayout,
	case: &KnownCase,
	probability: f32,
	seed: u64,
) -> Option<String> {
	let chars: Vec<char> = case.text.chars().collect();
	let mut rng = Rng::new(seed);
	let mut copy = chars.clone();
	let mut count = 0usize;
	for (index, &ch) in chars.iter().enumerate() {
		if !ch.is_alphabetic() || rng.chance() >= probability {
			continue;
		}
		let neighbors = keys.neighbors(ch, Ring::A);
		if neighbors.is_empty() {
			continue;
		}
		copy[index] = neighbors[rng.below(neighbors.len())];
		count += 1;
	}
	(count > 0).then(|| copy.into_iter().collect())
}

fn is_typed_text(text: &str) -> bool {
	!text.is_empty()
		&& text
			. chars()
			.all(|c| c.is_alphabetic() || c == '\'' || c == '’')
}

#[derive(Default)]
struct BandCount {
	total: usize,
	hits: usize,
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
}

impl Stats {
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
			if self.total == 0 {
				0.0
			} else {
				self.hits as f64 * 100.0 / self.total as f64
			},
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
				count.hits as f64 * 100.0 / count.total as f64
			};
			println!("  {}: {}/{} ({rate:.1}%)", band.label(), count.hits, count.total);
		}
		for example in self.examples.iter().take(8) {
			println!("  {example}");
		}
	}

	fn assert_rate(&self, label: &str, minimum: f64) {
		assert!(self.total > 0, "{label}: no valid fault cases");
		let rate = self.hits as f64 / self.total as f64;
		assert!(
			rate >= minimum,
			"{label}: {:.1}% is below the {:.1}% floor ({} / {}); examples: {:?}",
			rate * 100.0,
			minimum * 100.0,
			self.hits,
			self.total,
			self.examples
		);
	}

	fn assert_band_rate(&self, band: Band, minimum: f64) {
		let count = self.by_band.get(&band).expect("band has no cases");
		assert!(count.total > 0, "{}: no valid fault cases", band.label());
		let rate = count.hits as f64 / count.total as f64;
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
}

fn check_variant(
	profile: &Profile,
	dict: &Dictionary,
	case: &KnownCase,
	typed: String,
	stats: &mut Stats,
) {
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
	if dict.folded(&fold(&typed)).is_some() {
		stats.known_typos += 1;
		return;
	}

	let suggestion = profile.suggest(&typed);
	let limit = suggestion_limit(&case.text);
	let rank = suggestion
		. candidates
		.iter()
		.position(|candidate| candidate.text == case.text);
	stats.total += 1;
	let band = Band::of(case.log_freq);
	stats.by_band.entry(band).or_default().total += 1;
	if let Some(rank) = rank {
		stats.rank_sum += rank;
	}
	if rank.is_some_and(|rank| rank < limit) {
		stats.hits += 1;
		stats.by_band.entry(band).or_default().hits += 1;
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

fn run<F>(
	profile: &Profile,
	dict: &Dictionary,
	cases: &[&KnownCase],
	mut variants: F,
) -> Stats
where
	F: FnMut(&KnownCase) -> Vec<String>,
{
	let mut stats = Stats::default();
	for case in cases {
		for typed in variants(case) {
			check_variant(profile, dict, case, typed, &mut stats);
		}
	}
	stats
}

fn run_random(
	profile: &Profile,
	dict: &Dictionary,
	keys: &KeyLayout,
	cases: &[&KnownCase],
	probability: f32,
	salt: u64,
) -> Stats {
	let mut stats = Stats::default();
	for case in cases {
		for iteration in 0..RANDOM_SEEDS {
			let seed = seed_for(case, salt, iteration);
			let Some(typed) = random_fault(keys, case, probability, seed) else {
				continue;
			};
			check_variant(profile, dict, case, typed, &mut stats);
		}
	}
	stats
}

fn sample_in_band(corpus: &Corpus, count: usize, band: Band) -> Vec<&KnownCase> {
	let mut cases: Vec<&KnownCase> = corpus
		. known
		.iter()
		.filter(|case| Band::of(case.log_freq) == band)
		.collect();
	cases.sort_by(|a, b| {
		a.text
		. chars()
		.count()
		.cmp(&b.text.chars().count())
		.then_with(|| a.text.cmp(&b.text))
	});
	if cases.len() <= count {
		return cases;
	}
	let step = cases.len() as f64 / count as f64;
	(0..count)
		.map(|index| cases[(index as f64 * step) as usize])
		.collect()
}

fn sample_by_band(corpus: &Corpus, total: usize) -> Vec<&KnownCase> {
	let common = total * 2 / 5;
	let mid = total * 7 / 20;
	let rare = total.saturating_sub(common + mid);
	let mut out = Vec::new();
	out.extend(sample_in_band(corpus, common, Band::Common));
	out.extend(sample_in_band(corpus, mid, Band::Mid));
	out.extend(sample_in_band(corpus, rare, Band::Rare));
	out
}

fn smoke(lang_id: &str) {
	let lang = language(lang_id);
	let corpus = corpus(lang_id);
	let dict = dictionary(lang_id);
	let keys = key_layout(lang.layout_id);
	let profile = Profile::from_ids(lang.layout_id, &[lang.id]).unwrap();
	let cases = sample_by_band(corpus, SAMPLE_WORDS);
	let stats = run(&profile, dict, &cases, |case| single_faults(keys, case, Ring::A));
	let label = format!("{lang_id} single-key ring A");
	stats.report(&label);
	stats.assert_rate(&label, 0.85);
	stats.assert_band_rate(Band::Common, 0.90);
	stats.assert_band_rate(Band::Mid, 0.85);
	stats.assert_band_rate(Band::Rare, 0.85);
}

fn report_known_words() -> usize {
	std::env::var("DAILY_REPORT_KNOWN")
		. ok()
		. and_then(|value| value.parse().ok())
		.unwrap_or(REPORT_KNOWN_WORDS)
}

#[test]
fn daily_corpora_are_classified() {
	for lang in languages() {
		for line in lang.corpus.lines() {
			if line.starts_with('#') {
				continue;
			}
			let columns: Vec<&str> = line.split('\t').collect();
			assert_eq!(columns.len(), 4, "{}: malformed fixture line", lang.id);
			assert!(!columns[3].is_empty(), "{}: empty sentence", lang.id);
			if columns[0] == "tatoeba" {
				assert!(!columns[1].is_empty(), "{}: Tatoeba id missing", lang.id);
				assert!(!columns[2].is_empty(), "{}: Tatoeba author missing", lang.id);
			}
		}
		let corpus = corpus(lang.id);
		assert!(corpus.sentences > 0, "{}: empty corpus", lang.id);
		assert!(corpus.known.len() > 1_000, "{}: too few known words", lang.id);
		assert!(!corpus.unknown.is_empty(), "{}: no unknown words", lang.id);
		assert_eq!(
			corpus.known_tokens + corpus.contraction_tokens + corpus.unknown_tokens,
			corpus.tokens,
			"{}: token buckets do not add up",
			lang.id
		);
		println!(
			"{}: {} sentences, {} word tokens ({} known, {} elisions, {} contractions, {} unknown), {} known types, {} unknown types",
			lang.id,
			corpus.sentences,
			corpus.tokens,
			corpus.known_tokens,
			corpus.elision_tokens,
			corpus.contraction_tokens,
			corpus.unknown_tokens,
			corpus.known.len(),
			corpus.unknown.len()
		);
	}
}

#[test]
fn english_daily_smoke() {
	smoke("en");
}

#[test]
fn spanish_daily_smoke() {
	smoke("es");
}

#[test]
fn french_daily_smoke() {
	smoke("fr");
}

#[test]
fn italian_daily_smoke() {
	smoke("it");
}

#[test]
#[ignore = "hours: exhaustive daily ring-A matrix for all four languages"]
fn exhaustive_daily_ring_a() {
	for lang in languages() {
		let corpus = corpus(lang.id);
		let dict = dictionary(lang.id);
		let keys = key_layout(lang.layout_id);
		let profile = Profile::from_ids(lang.layout_id, &[lang.id]).unwrap();
		let cases: Vec<&KnownCase> = corpus.known.iter().collect();
		let stats = run(&profile, dict, &cases, |case| single_faults(keys, case, Ring::A));
		stats.report(&format!("{} exhaustive ring A", lang.id));
		stats.assert_rate(&format!("{} exhaustive ring A", lang.id), 0.0);
	}
}

#[test]
#[ignore = "hours: exhaustive daily ring-B matrix for all four languages"]
fn exhaustive_daily_ring_b() {
	for lang in languages() {
		let corpus = corpus(lang.id);
		let dict = dictionary(lang.id);
		let keys = key_layout(lang.layout_id);
		let profile = Profile::from_ids(lang.layout_id, &[lang.id]).unwrap();
		let cases: Vec<&KnownCase> = corpus.known.iter().collect();
		let stats = run(&profile, dict, &cases, |case| single_faults(keys, case, Ring::B));
		stats.report(&format!("{} exhaustive ring B", lang.id));
		stats.assert_rate(&format!("{} exhaustive ring B", lang.id), 0.0);
	}
}

#[test]
#[ignore = "hours: exhaustive daily other fault classes on a sample"]
fn exhaustive_daily_other_faults() {
	for lang in languages() {
		let corpus = corpus(lang.id);
		let dict = dictionary(lang.id);
		let keys = key_layout(lang.layout_id);
		let profile = Profile::from_ids(lang.layout_id, &[lang.id]).unwrap();
		let cases = sample_by_band(corpus, 500);
		for (label, stats) in [
			("double", run(&profile, dict, &cases, |case| double_faults(keys, case))),
			("deletions", run(&profile, dict, &cases, deletion_faults)),
			("insertions", run(&profile, dict, &cases, |case| insertion_faults(keys, case))),
			("transpositions", run(&profile, dict, &cases, transposition_faults)),
		] {
			stats.report(&format!("{} {label}", lang.id));
			stats.assert_rate(&format!("{} {label}", lang.id), 0.0);
		}
		if lang.id != "en" {
			let stats = run(&profile, dict, &cases, accent_faults);
			stats.report(&format!("{} accents", lang.id));
			stats.assert_rate(&format!("{} accents", lang.id), 0.0);
		}
		for (index, probability) in [0.2f32, 0.3].iter().enumerate() {
			let stats = run_random(&profile, dict, keys, &cases, *probability, 300 + index as u64);
			stats.report(&format!("{} random p={probability:.1}", lang.id));
			stats.assert_rate(&format!("{} random p={probability:.1}", lang.id), 0.0);
		}
	}
}

#[test]
#[ignore = "report: prints words the keyboard fails to correct or suggest"]
fn daily_failure_report() {
	for lang in languages() {
		let corpus = corpus(lang.id);
		let dict = dictionary(lang.id);
		let keys = key_layout(lang.layout_id);
		let profile = Profile::from_ids(lang.layout_id, &[lang.id]).unwrap();
		println!("\n== {} ==", lang.id);
		println!(
			"{} sentences, {} word tokens, {} known tokens ({} elisions), {} contractions, {} unknown tokens, {} known types, {} unknown types",
			corpus.sentences,
			corpus.tokens,
			corpus.known_tokens,
			corpus.elision_tokens,
			corpus.contraction_tokens,
			corpus.unknown_tokens,
			corpus.known.len(),
			corpus.unknown.len()
		);

		let mut unknown: Vec<&UnknownCase> = corpus.unknown.iter().collect();
		unknown.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.text.cmp(&b.text)));
		println!("-- unknown words (top {}) --", REPORT_WORDS.min(unknown.len()));
		for case in unknown.iter().take(REPORT_WORDS) {
			let suggestion = profile.suggest(&case.text);
			let top = suggestion
				. candidates
				.first()
				.map(|candidate| candidate.text.as_str())
				.unwrap_or("-");
			let false_correction = suggestion.apply && top != case.text;
			println!(
				"UNKNOWN\t{}\tcount={}\tcapitalized={}\tapply={}\ttop={}\tfalse_correction={}\tsample={}",
				case.text,
				case.count,
				case.capitalized,
				suggestion.apply,
				top,
				false_correction,
				case.sample
			);
		}

		let cases = sample_by_band(corpus, report_known_words());
		let mut misses = Vec::new();
		for case in cases {
			let mut attempts = 0usize;
			let mut hits = 0usize;
			let mut best_rank: Option<usize> = None;
			for typed in single_faults(keys, case, Ring::A) {
				if typed == case.text || !is_typed_text(&typed) || typed.chars().count() < 2 {
					continue;
				}
				if dict.folded(&fold(&typed)).is_some() {
					continue;
				}
				attempts += 1;
				let suggestion = profile.suggest(&typed);
				let limit = suggestion_limit(&case.text);
				let rank = suggestion
					. candidates
					.iter()
					.position(|candidate| candidate.text == case.text);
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
		println!("-- known words with missed single-key typos: {} --", misses.len());
		for (case, attempts, hits, best_rank) in misses.iter().take(REPORT_WORDS) {
			println!(
				"KNOWN_MISS\t{}\tcount={}\tattempts={}\thits={}\tbest_rank={:?}\tsample={}",
				case.text, case.count, attempts, hits, best_rank, case.sample
			);
		}
	}
}
