//! Layout-aware spelling correction.
//!
//! Candidates are generated from the shipped dictionary and scored with a
//! noisy-channel model: `P(typed | intended)` comes from the distance between
//! the physical keys, `P(intended)` from the word frequency.

use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::context::{self, BigramModel, TrigramModel};
use crate::dictionary::{self, Word};
use crate::hangul;
use crate::language::{ElisionStyle, Language};
use crate::layout;
use crate::lexicon::fold;
use crate::personal::PersonalLexicon;
use crate::profile::Profile;
use crate::script::Script;

#[cfg(feature = "profiling")]
macro_rules! phase {
	($phase:ident, $body:expr) => {{
		let started = std::time::Instant::now();
		let value = $body;
		crate::profiling::record(crate::profiling::Phase::$phase, started.elapsed());
		value
	}};
}

#[cfg(not(feature = "profiling"))]
macro_rules! phase {
	($phase:ident, $body:expr) => {
		$body
	};
}

/// Minimum score a candidate needs before it may replace the typed word.
const MIN_SCORE: f32 = 0.5;
const MAX_COST: f32 = 1.55;
/// A farther edit is still offered as a low-confidence suggestion. One far key
/// slip plus one missing/extra letter costs at most `2.6 + 1.0`.
const FUZZY_COST: f32 = 3.8;
/// The word-frequency prior is multiplied by this before ranking. It stays a
/// weak prior: plausibility is the primary signal, frequency breaks near-ties.
const AGGRESSIVE_WEIGHT: f32 = 1.5;
/// How strongly a unit of average edit cost counts against a candidate. The
/// cost is divided by the alignment span first, so a long word is not punished
/// for having more letters to get wrong.
const RATE_WEIGHT: f32 = 5.0;
/// A single change farther than the one-key radius is penalized separately:
/// one far letter must not hide inside a good average.
const STEP_WEIGHT: f32 = 7.0;
/// The best candidate must be at least this plausible on average before it may
/// replace the typed token. One-key substitutions sit around 1.1–1.3.
const MAX_APPLY_RATE: f32 = 1.5;
/// No single aligned change may be farther than the two-key radius. This keeps
/// a candidate with a few far-off letters from looking good on average.
const MAX_APPLY_STEP: f32 = 2.3;
/// Minimum share of the posterior belief the winner needs before auto-apply.
const APPLY_POSTERIOR: f32 = 0.25;
/// The winner must beat the runner-up by this likelihood ratio.
const APPLY_RATIO: f32 = 1.25;
/// Contractions that are this close in belief are semantically ambiguous.
const CONTRACTION_APPLY_MARGIN: f32 = 3.0;
/// Context-log margin required to apply `it's` mid-sentence. This keeps
/// possessive `its` unless the left context strongly prefers the contraction.
const CONTRACTION_CONTEXT_MARGIN: f32 = 1.5;
/// Accent-only variants of a known word are only rescued when the typed word
/// is rare and the model keep probability is below this value.
const ACCENT_KEEP_MAX: f32 = 0.30;
/// Only rare typed words take the accent rescue. Common known words such as
/// Italian `perche` or French `sur` keep their unaccented form.
const ACCENT_RARE_SCORE: f32 = 6.7;
/// Belief score of keeping the typed token when it is not a known word.
const UNKNOWN_KEEP_SCORE: f32 = -2.0;
/// A known typed word gets this prior bonus. It is not an edit-cost margin:
/// it only makes the keyboard reluctant to replace a word that is already
/// valid, while a much more plausible or frequent correction can still win.
const KNOWN_KEEP_BONUS: f32 = 5.5;
/// Keep bonus for known words below the common-word threshold. Defaults to the
/// common bonus; the tuning sweep lowers it to be more aggressive on rare
/// valid words.
const RARE_KEEP_BONUS: f32 = 4.0;
/// Typed-score threshold (log-frequency x 1.5) above which a known word uses
/// the protective common bonus.
const COMMON_WORD_SCORE: f32 = 10.5;
/// A low-confidence one-key candidate is discarded when the best two-key
/// candidate is this much more likely. This is a ranking guard, not an apply
/// threshold: it stops a rare one-key match from hiding a much stronger word.
const TIER1_FALLBACK_MARGIN: f32 = 5.5;
/// Changing the word length is less likely than pressing a neighbouring key.
const LENGTH_PENALTY: f32 = 2.0;
/// Maximum number of known-word insertion candidates added per token.
const INSERTION_CANDIDATE_CAP: usize = 8;
/// Maximum number of known-word deletion candidates added per token.
const DELETION_CANDIDATE_CAP: usize = 4;
/// Known-word insertions are suggestions first; keep them below strong
/// contraction and neighbour hypotheses.
const INSERTION_PENALTY: f32 = 2.0;
/// Cost of a known-word insertion: one insertion, the length change, and the
/// insertion priority penalty.
const INSERTION_COST: f32 = 1.0 + LENGTH_PENALTY + INSERTION_PENALTY;
/// A known-word insertion top candidate may be applied below this keep
/// probability.
const INSERTION_KEEP_MAX: f32 = 0.30;
/// A known-word deletion top candidate must start from a rare typed word.
/// Deleting a letter from an ordinary valid word (`test` -> `est`) is almost
/// always wrong, while doubled/extra-letter typos surface as rare valid forms.
const DELETION_RARE_SCORE: f32 = 5.0;
/// A known-word deletion top candidate may be applied below this keep
/// probability.
const DELETION_KEEP_MAX: f32 = 0.30;
/// A known-word production apply is only suppressed when the calibrated keep
/// model is at least this confident; milder keep probabilities leave the
/// heuristic's established correction in place.
const PRODUCTION_SUPPRESS_THRESHOLD: f32 = 0.75;
/// A production apply is also suppressed when the keep model is confident and
/// the candidate ranker gives the top candidate low probability.
const PRODUCTION_SUPPRESS_KEEP_MIN: f32 = 0.50;
const PRODUCTION_SUPPRESS_TOP_PROB_MAX: f32 = 0.30;
/// A question/exclamation accent addition is a deliberate grammatical
/// correction; require stronger keep evidence (and let the ranker/suppress
/// checks still run) before suppressing it.
const QUESTION_ACCENT_SUPPRESS_THRESHOLD: f32 = 0.85;
/// A substituted letter must be this close to count as a neighbouring key.
const NEIGHBOUR_COST: f32 = 1.5;
/// A second ring around the intended key, used when nothing closer exists.
const TWO_KEY_COST: f32 = 2.3;
/// A same-length one-letter spelling variant, not a keyboard slip.
const SPELLING_COST: f32 = 4.0;
/// Spelling variants are real corrections, but less certain than a one-key
/// slip. Treat their single change as a two-key-class step for confidence.
const SPELLING_STEP: f32 = 2.1;
const TRANSPOSE_COST: f32 = 0.6;
/// Cost of inserting the elision apostrophe.
const APOSTROPHE_COST: f32 = 0.15;
/// Hangul confidence bands use the total explanation cost across all jamo
/// changes, not just the worst single change. A word whose whole path is cheap
/// ranks above a merely frequent word with many changes.
const HANGUL_TIER1_COST: f32 = 1.75;
const HANGUL_TIER2_COST: f32 = 4.0;
/// Very last resort: closest same-length word by weighted edit distance.
const LAST_RESORT_MIN_LEN: usize = 4;
const LAST_RESORT_TIE: f32 = 0.5;
/// The corrector ranks up to eighteen candidates: the strip's 3–6 cells plus
/// up to twelve extras for the popup. The engine applies the dynamic cap.
const MAX_RESULTS: usize = 18;
/// Confidence for a curated contraction (`dont` -> `don't`). It must beat the
/// apostrophe-less form that web-derived dictionaries sometimes list as a word.
const CONTRACTION_LOG_FREQ: f32 = 8.0;
/// Frequency used for a contraction key that the lexicon does not store at all
/// and whose apostrophe surface is also absent.
const CONTRACTION_FALLBACK_LOG_FREQ: f32 = 3.0;
/// Log-probability used when the context row exists but the candidate is not a
/// listed continuation.
const CONTEXT_FLOOR: f32 = -5.541;
/// Minimum log-probability above the floor before context is considered strong
/// enough to switch ranking from the tier/score fallback to the belief order.
const CONTEXT_MIN_DELTA: f32 = 1.0;
/// Short known words use the basic context-strength floor instead of the
/// long-word promotion margin because their quantised n-gram probabilities
/// cannot reach the 4.5 ratio.
const SHORT_WORD_CONTEXT_MARGIN: f32 = CONTEXT_MIN_DELTA;
/// Log-space penalty when a trigram row exists but backs off to the bigram.
const TRIGRAM_BACKOFF_PENALTY: f32 = -0.7;
/// Weight of the sentence-context log-probability in ranking and in the
/// automatic-apply belief. It can be negative, so context may defend the
/// typed word instead of only promoting candidates.
const CONTEXT_APPLY_WEIGHT: f32 = 1.0;
/// Minimum context log-ratio before a strongly supported continuation may be
/// promoted from suggestion-only to an automatic real-word correction.
const CONTEXT_AUTO_PROMOTE_MARGIN: f32 = 4.5;
/// Minimum context log-ratio before an accent-only interrogative form may
/// replace a known typed word inside a `¿...?` or `¡...!` clause.
const ACCENT_QUESTION_MARGIN: f32 = 1.5;

/// Runtime-tunable copy of the apply thresholds. The `tuning` feature reads
/// `T1_*` environment variables for offline sweeps; production builds use the
/// defaults.
#[derive(Clone, Copy, Debug)]
struct Tuning {
	known_keep_bonus: f32,
	rare_keep_bonus: f32,
	common_word_score: f32,
	unknown_keep_score: f32,
	apply_posterior: f32,
	apply_ratio: f32,
	context_apply_weight: f32,
	context_auto_promote_margin: f32,
	accent_question_margin: f32,
	max_apply_rate: f32,
	max_apply_step: f32,
}

impl Default for Tuning {
	fn default() -> Self {
		Tuning {
			known_keep_bonus: KNOWN_KEEP_BONUS,
			rare_keep_bonus: RARE_KEEP_BONUS,
			common_word_score: COMMON_WORD_SCORE,
			unknown_keep_score: UNKNOWN_KEEP_SCORE,
			apply_posterior: APPLY_POSTERIOR,
			apply_ratio: APPLY_RATIO,
			context_apply_weight: CONTEXT_APPLY_WEIGHT,
			context_auto_promote_margin: CONTEXT_AUTO_PROMOTE_MARGIN,
			accent_question_margin: ACCENT_QUESTION_MARGIN,
			max_apply_rate: MAX_APPLY_RATE,
			max_apply_step: MAX_APPLY_STEP,
		}
	}
}

fn tuning() -> &'static Tuning {
	static TUNING: OnceLock<Tuning> = OnceLock::new();
	TUNING.get_or_init(|| {
		#[cfg(feature = "tuning")]
		{
			Tuning::from_env()
		}
		#[cfg(not(feature = "tuning"))]
		{
			Tuning::default()
		}
	})
}

#[cfg(feature = "tuning")]
impl Tuning {
	fn from_env() -> Self {
		let mut tuning = Self::default();
		tuning.known_keep_bonus = env_f32("T1_KNOWN_KEEP_BONUS", tuning.known_keep_bonus);
		tuning.rare_keep_bonus = env_f32("T1_RARE_KEEP_BONUS", tuning.rare_keep_bonus);
		tuning.common_word_score = env_f32("T1_COMMON_WORD_SCORE", tuning.common_word_score);
		tuning.unknown_keep_score = env_f32("T1_UNKNOWN_KEEP_SCORE", tuning.unknown_keep_score);
		tuning.apply_posterior = env_f32("T1_APPLY_POSTERIOR", tuning.apply_posterior);
		tuning.apply_ratio = env_f32("T1_APPLY_RATIO", tuning.apply_ratio);
		tuning.context_apply_weight = env_f32(
			"T1_CONTEXT_APPLY_WEIGHT", tuning.context_apply_weight
		);
		tuning.context_auto_promote_margin = env_f32(
			"T1_AUTO_PROMOTE_MARGIN", tuning.context_auto_promote_margin
		);
		tuning.accent_question_margin = env_f32(
			"T1_ACCENT_QUESTION_MARGIN", tuning.accent_question_margin
		);
		tuning
	}
}

#[cfg(feature = "tuning")]
fn env_f32(name: &str, fallback: f32) -> f32 {
	std::env::var(name)
	. ok()
	. and_then(|value| value.parse().ok())
	. unwrap_or(fallback)
}

/// A contraction alias is more likely than the bare key that produced it
/// (`dont` is usually a misspelling of `don't`). The bonus applies after the
/// ordinary candidate has been scored, so a genuinely closer word still wins.
const CONTRACTION_ALIAS_BONUS: f32 = 5.0;
/// Longest unit sequence the weighted distance will consider. Latin tokens are
/// at most 31 folded bytes; Korean words are at most 31 syllables, which can
/// decompose to roughly 150 jamo.
const MAX_CHARS: usize = 160;
/// `a`–`z` use 0–25, everything else (apostrophes, stray letters) shares 26.
const OTHER: usize = 26;
/// Compatibility jamo use U+3131–U+318E, i.e. 94 possible unit codes.
const UNIT_COUNT: usize = 94;

#[derive(Clone, Debug)]
pub struct Candidate {
	pub text: String,
	/// Belief score: frequency prior minus length-normalized edit cost.
	pub score: f32,
	/// 1 for a one-key slip, 2 for a farther slip or spelling variant,
	/// 3 for the closest word by edit distance when nothing else matches.
	pub tier: u8,
	/// True for a host personal-dictionary candidate. Such candidates are
	/// suggestions only and never trigger automatic replacement.
	pub personal: bool,
	/// True for a generated conjugation rather than an attested dictionary form.
	pub generated: bool,
	/// Frequency prior used for the belief score.
	pub prior: f32,
	/// Total weighted edit cost, before length normalization.
	pub cost: f32,
	/// Alignment span in the same units as `cost`.
	pub span: u32,
	/// Largest single per-unit cost in the alignment.
	pub max_step: f32,
	/// Sentence-context bonus added after generation (0 when unused).
	pub context_bonus: f32,
	/// True for a word added only by the context model. These are never
	/// auto-applied.
	pub context_only: bool,
}

impl Candidate {
	fn rank_score(prior: f32, cost: f32) -> f32 {
		prior - cost
	}

	fn apply_belief(&self) -> f32 {
		let rate = self.cost / self.span.max(1) as f32;
		let far_step = (self.max_step - NEIGHBOUR_COST).max(0.0);
		self.prior - RATE_WEIGHT * rate - STEP_WEIGHT * far_step + self.context_bonus
	}

	pub fn rate(&self) -> f32 {
		self.cost / self.span.max(1) as f32
	}

	fn normal(
		text: impl Into<String>,
		prior: f32,
		tier: u8,
		cost: f32,
		span: u32,
		max_step: f32,
	) -> Self {
		Candidate {
			text: text.into(),
			score: Self::rank_score(prior, cost),
			tier,
			personal: false,
			generated: false,
			prior,
			cost,
			span,
			max_step,
			context_bonus: 0.0,
			context_only: false,
		}
	}

	fn from_word(
		word: &Word,
		tier: u8,
		cost: f32,
		span: u32,
		max_step: f32,
	) -> Self {
		let prior = word.log_freq * AGGRESSIVE_WEIGHT;
		Candidate {
			text: word.text.to_string(),
			score: Self::rank_score(prior, cost),
			tier,
			personal: false,
			generated: word.flags & dictionary::GENERATED != 0,
			prior,
			cost,
			span,
			max_step,
			context_bonus: 0.0,
			context_only: false,
		}
	}

	fn personal(
		text: impl Into<String>,
		prior: f32,
		tier: u8,
		cost: f32,
		span: u32,
		max_step: f32,
	) -> Self {
		Candidate {
			text: text.into(),
			score: Self::rank_score(prior, cost),
			tier,
			personal: true,
			generated: false,
			prior,
			cost,
			span,
			max_step,
			context_bonus: 0.0,
			context_only: false,
		}
	}
}

/// A weighted distance and the largest single change in its best path.
#[derive(Clone, Copy, Debug)]
struct Match {
	cost: f32,
	max_step: f32,
}

/// The candidates to show for a typed token, and whether the best one is
/// trustworthy enough to replace the token automatically.
#[derive(Clone, Debug)]
pub struct Suggestion {
	pub candidates: Vec<Candidate>,
	pub apply: bool,
}

impl Suggestion {
	pub fn empty() -> Self {
		Suggestion {
			candidates: Vec::new(),
			apply: false,
		}
	}
}

/// Sentence context used to rerank the generated candidates.
#[derive(Default)]
pub struct SuggestContext<'a> {
	/// Context tokens before the current one, oldest first. Clause punctuation
	/// (` , ; : ¿ ¡ `) is included; a sentence boundary clears the slice.
	pub previous: &'a [String],
	pub sentence_start: bool,
	/// True inside a `¿...?` or `¡...!` clause. Used to allow accent-only
	/// interrogative forms to be corrected.
	pub question: bool,
	/// Let the context prior influence automatic replacement as well as the
	/// suggestion order.
	pub rerank_apply: bool,
}

/// One candidate row for the calibration model. The fields are the features the
/// decision model can use; they are produced by the same code that ranks and
/// applies the candidate.
#[derive(Clone, Debug)]
pub struct CalibrationRow {
	pub candidate: String,
	pub candidate_len: u32,
	pub typed_len: u32,
	pub is_keep: bool,
	pub score: f32,
	pub prior: f32,
	pub cost: f32,
	pub span: u32,
	pub max_step: f32,
	pub tier: u8,
	pub context_log: f32,
	pub typed_context_log: f32,
	pub typed_listed: bool,
	pub candidate_listed: bool,
	pub typed_known: bool,
	pub typed_log_freq: f32,
	pub personal: bool,
	pub generated: bool,
	pub context_only: bool,
	pub belief: f32,
	pub context_bonus: f32,
	pub accent_only: bool,
	pub adds_accent: bool,
}

/// Candidate rows plus the current decision, for calibration.
#[derive(Clone, Debug)]
pub struct CalibrationDecision {
	pub rows: Vec<CalibrationRow>,
	pub apply: bool,
	pub candidate_count: usize,
	pub top_score: f32,
	pub second_score: f32,
	pub context_active: bool,
	pub top_belief: f32,
	pub second_belief: f32,
}

fn char_index(byte: u8) -> usize {
	match byte {
		b'a'..=b'z' => (byte - b'a') as usize,
		_ => OTHER,
	}
}

/// Pack a compatibility jamo into the unit byte used by the distance code.
fn jamo_unit(c: char) -> u8 {
	debug_assert!(hangul::is_jamo(c), "{c} is not a jamo");
	(c as u32 - 0x3131) as u8
}

type CostTable = [[f32; UNIT_COUNT]; UNIT_COUNT];

/// A jamo key on the layout, used to build the substitution cost table.
#[derive(Clone, Debug)]
struct JamoKey {
	code: usize,
	x: f32,
	y: f32,
}

/// One jamo-length bucket: the words plus their packed jamo sequences in a
/// flat arena. `offsets[i]..offsets[i + 1]` is word `i`'s slice.
#[derive(Debug)]
struct HangulBucket {
	words: Vec<&'static Word>,
	units: Vec<u8>,
	offsets: Vec<u32>,
}

impl HangulBucket {
	fn new() -> Self {
		HangulBucket {
			words: Vec::new(),
			units: Vec::new(),
			offsets: vec![0],
		}
	}
}

/// Korean dictionary indexed by decomposed jamo length, built on first use.
/// Retaining the decomposition costs about 9 MiB for the shipped dictionary but
/// avoids decomposing every candidate word again in each scan.
#[derive(Debug, Default)]
struct HangulIndex {
	buckets: Vec<HangulBucket>,
}

/// N-gram tables of one active language. A profile can activate several
/// languages, and each may ship its own model.
#[derive(Clone, Copy, Debug)]
struct ContextModel {
	language: &'static Language,
	bigram: Option<&'static BigramModel>,
	trigram: Option<&'static TrigramModel>,
}

#[derive(Clone, Copy)]
struct ContextRow {
	bigram: Option<&'static BigramModel>,
	trigram: Option<&'static TrigramModel>,
	trigram_key: Option<u64>,
	bigram_key: Option<u64>,
}

/// Resolved n-gram rows for one suggestion, one per active model. A trigram
/// row takes precedence and backs off to the bigram row for unlisted words.
struct ContextKeys {
	rows: Vec<ContextRow>,
}

/// Correction model for one keyboard profile: its key geometry and all of its
/// language dictionaries.
#[derive(Debug)]
pub struct Corrector {
	costs: CostTable,
	hangul: bool,
	async_loading: bool,
	languages: Vec<&'static Language>,
	hangul_languages: Vec<&'static Language>,
	elisions: bool,
	/// N-gram models of every active language that ships one.
	context_models: Vec<ContextModel>,
	/// First language with a context model; used for the calibration slot and
	/// the suggestion-only next-word channel.
	#[cfg_attr(not(feature = "calibration_apply"), allow(dead_code))]
	context_language: Option<&'static Language>,
	/// Words whose hashes appear in the context model, built on first use.
	context_words: OnceLock<HashMap<u64, &'static Word>>,
	/// Korean words grouped by decomposed jamo length, built on first use.
	hangul_index: OnceLock<HangulIndex>,
}

impl Corrector {
	pub fn new(profile: &Profile) -> Self {
		let hangul = profile.layout.script == Script::Hangul;
		let costs = if hangul {
			let mut keys = Vec::new();
			for letter in profile.layout.letters.iter() {
				let x = key_column(letter.id);
				let y = letter.row as f32 * 0.55;
				if let Some(jamo) = letter.commit.chars().next() {
					let code = jamo_unit(jamo) as usize;
					keys.push(JamoKey { code, x, y });
				}
				if let Some(jamo) = letter.shift_commit.chars().next() {
					let code = jamo_unit(jamo) as usize;
					keys.push(JamoKey { code, x, y });
				}
			}
			jamo_cost_table(&keys)
		} else {
			cost_table(profile.layout.letters)
		};
		let hangul_languages = if hangul {
			profile
			. languages
			. iter()
			. copied()
			. filter(|language| language.script == Script::Hangul)
			. collect()
		} else {
			Vec::new()
		};
		let context_models: Vec<ContextModel> = profile
		. languages
		. iter()
		. copied()
		. filter_map(|language| {
			let bigram = context::for_language(language.id);
			let trigram = context::trigram_for_language(language.id);
			if bigram.is_none() && trigram.is_none() {
				return None;
			}
			Some(ContextModel {
				language,
				bigram,
				trigram,
			})
		})
		. collect();
		let context_language = context_models.first().map(|model| model.language);
		Corrector {
			costs,
			hangul,
			async_loading: profile.async_loading(),
			languages: profile.languages.clone(),
			hangul_languages,
			elisions: (
				profile
				. languages
				. iter()
				. any(|language| language.elisions.is_some())
			),
			context_models,
			context_language,
			context_words: OnceLock::new(),
			hangul_index: OnceLock::new(),
		}
	}

	/// Typed units: folded ASCII bytes for Latin, packed jamo codes for Hangul.
	fn units(&self, text: &str) -> Vec<u8> {
		if self.hangul {
			hangul::decompose_keystrokes(text)
			. into_iter()
			. map(jamo_unit)
			. collect()
		} else {
			fold(text).into_bytes()
		}
	}

	fn word_units<'a>(&self, word: &'a Word) -> Cow<'a, [u8]> {
		if self.hangul {
			Cow::Owned(self.units(word.text))
		} else {
			Cow::Borrowed(word.folded.as_bytes())
		}
	}

	fn hangul_index(&self) -> &HangulIndex {
		self.hangul_index.get_or_init(|| {
			let mut index = HangulIndex::default();
			for language in &self.hangul_languages {
				let words = if self.async_loading {
					language.dictionary.words_ready()
				} else {
					language.dictionary.words()
				};
				for word in words {
					let jamo = hangul::decompose_keystrokes(word.text);
					let length = jamo.len();
					if index.buckets.len() <= length {
						index.buckets.resize_with(length + 1, HangulBucket::new);
					}
					let bucket = &mut index.buckets[length];
					bucket.words.push(word);
					for unit in jamo {
						bucket.units.push(jamo_unit(unit));
					}
					bucket.offsets.push(bucket.units.len() as u32);
				}
			}
			for bucket in &mut index.buckets {
				bucket.words.shrink_to_fit();
				bucket.units.shrink_to_fit();
				bucket.offsets.shrink_to_fit();
			}
			index
		})
	}

	fn words_of_units_len(
		&self,
		length: usize,
	) -> Box<dyn Iterator<Item = &'static Word> + '_> {
		if self.hangul {
			if self.async_loading && (
				!self
				. hangul_languages
				. iter()
				. all(|language| language.dictionary.is_ready())
			) {
				return Box::new(std::iter::empty());
			}
			let index = self.hangul_index();
			Box::new(
				index
				. buckets
				. get(length)
				. into_iter()
				. flat_map(|bucket| bucket.words.iter().copied()),
			)
		} else if self.async_loading {
			Box::new(
				self.languages
				. iter()
				. flat_map(move |language| language.dictionary.words_of_len_ready(length)),
			)
		} else {
			Box::new(
				self.languages
				. iter()
				. flat_map(move |language| language.dictionary.words_of_len(length)),
			)
		}
	}

	/// Dictionary words of one unit length together with their units. Latin
	/// words borrow the folded form; Korean words borrow the cached jamo slice.
	fn words_with_units_of_len(
		&self,
		length: usize,
	) -> Box<dyn Iterator<Item = (&'static Word, Cow<'_, [u8]>)> + '_> {
		if self.hangul {
			if self.async_loading && (
				!self
				. hangul_languages
				. iter()
				. all(|language| language.dictionary.is_ready())
			) {
				return Box::new(std::iter::empty());
			}
			let index = self.hangul_index();
			let Some(bucket) = index.buckets.get(length) else {
				return Box::new(std::iter::empty());
			};
			let words = &bucket.words;
			let units = &bucket.units;
			let offsets = &bucket.offsets;
			Box::new((0..words.len()).map(move |index| {
				let start = offsets[index] as usize;
				let end = offsets[index + 1] as usize;
				(words[index], Cow::Borrowed(&units[start..end]))
			}))
		} else if self.async_loading {
			Box::new(
				self
				. languages
				. iter()
				. flat_map(move |language| language.dictionary.words_of_len_ready(length))
				. map(|word| (word, Cow::Borrowed(word.folded.as_bytes()))),
			)
		} else {
			Box::new(
				self
				. languages
				. iter()
				. flat_map(move |language| language.dictionary.words_of_len(length))
				. map(|word| (word, Cow::Borrowed(word.folded.as_bytes()))),
			)
		}
	}
	fn exact(&self, word: &str) -> Option<&'static Word> {
		self.languages
		. iter()
		. filter_map(|language| self.exact_in(language.dictionary, word))
		. max_by(|a, b| a.log_freq.total_cmp(&b.log_freq))
	}

	/// Folded lookup across the active languages, highest frequency first.
	fn folded(&self, form: &str) -> Option<&'static Word> {
		self.languages
		. iter()
		. filter_map(|language| self.folded_in(language.dictionary, form))
		. max_by(|a, b| a.log_freq.total_cmp(&b.log_freq))
	}

	/// True when `lower` is an exact dictionary word in the active languages.
	pub(crate) fn is_known(&self, lower: &str) -> bool {
		self.exact(lower).is_some()
	}

	/// Exact lookup in one language. While an index is still loading, it reads
	/// as empty instead of building itself on the input thread.
	fn exact_in<'a>(
		&self,
		dictionary: &'a dictionary::Dictionary,
		word: &str,
	) -> Option<&'a Word> {
		if self.async_loading {
			dictionary.exact_ready(word)
		} else {
			dictionary.exact(word)
		}
	}

	/// Folded lookup in one language, with the same non-blocking rule.
	fn folded_in<'a>(
		&self,
		dictionary: &'a dictionary::Dictionary,
		form: &str,
	) -> Option<&'a Word> {
		if self.async_loading {
			dictionary.folded_ready(form)
		} else {
			dictionary.folded(form)
		}
	}

	/// Words of one folded length in one language, with the same rule.
	fn words_of_len_in<'a>(
		&self,
		dictionary: &'a dictionary::Dictionary,
		length: usize,
	) -> Box<dyn Iterator<Item = &'a Word> + 'a> {
		if self.async_loading {
			Box::new(dictionary.words_of_len_ready(length))
		} else {
			Box::new(dictionary.words_of_len(length))
		}
	}

	/// Index of a folded unit in the cost table: the packed jamo code, or the
	/// `a`–`z`/`OTHER` column for Latin.
	fn unit_index(&self, unit: u8) -> usize {
		if self.hangul {
			unit as usize
		} else {
			char_index(unit)
		}
	}

	/// Substitution cost of two folded units from this profile's layout.
	fn substitution_cost(&self, a: u8, b: u8) -> f32 {
		self.costs[self.unit_index(a)][self.unit_index(b)]
	}

	/// Weighted Damerau-Levenshtein distance, abandoned as soon as every path is
	/// more expensive than `max`. Operates on folded ASCII bytes or packed jamo
	/// units, depending on the profile script.
	///
	/// For a Latin layout and the tighter confidence limits, at most one edit is
	/// possible: every distinct key pair costs at least one unit, while a
	/// transposition costs 0.6 and an insertion/deletion one. Dispatch those
	/// cases to a linear scan.
	fn distance_match(&self, a: &[u8], b: &[u8], max: f32) -> Option<Match> {
		if !self.hangul && max <= MAX_COST {
			return self.latin_distance_match(a, b, max);
		}
		self.distance_match_dp(a, b, max)
	}

	fn latin_distance_match(&self, a: &[u8], b: &[u8], max: f32) -> Option<Match> {
		if a.len() > MAX_CHARS || b.len() > MAX_CHARS {
			return None;
		}
		if a.len() == b.len() {
			return self.latin_same_length_match(a, b, max);
		}
		if max < 1.0 || a.len().abs_diff(b.len()) != 1 {
			return None;
		}
		let (longer, shorter) = if a.len() > b.len() { (a, b) } else { (b, a) };
		let mut index = 0;
		while index < shorter.len() && longer[index] == shorter[index] {
			index += 1;
		}
		if shorter[index..] == longer[index + 1..] {
			Some(Match {
				cost: 1.0,
				max_step: 1.0,
			})
		} else {
			None
		}
	}

	/// Same-length Latin match under a limit that only allows one substitution,
	/// or one adjacent transposition.
	fn latin_same_length_match(&self, a: &[u8], b: &[u8], limit: f32) -> Option<Match> {
		if a.len() != b.len() || a.len() > MAX_CHARS {
			return None;
		}
		let mut first = None;
		let mut mismatches = 0;
		for (index, (&left, &right)) in a.iter().zip(b).enumerate() {
			if left == right {
				continue;
			}
			mismatches += 1;
			if mismatches > 2 {
				return None;
			}
			if first.is_none() {
				first = Some(index);
			}
		}
		match mismatches {
			0 => Some(Match {
				cost: 0.0,
				max_step: 0.0,
			}),
			1 => {
				let index = first?;
				let step = self.substitution_cost(a[index], b[index]);
				(step <= limit).then_some(Match {
					cost: step,
					max_step: step,
				})
			}
			2 => {
				let index = first?;
				if index + 1 < a.len()
					&& a[index] == b[index + 1]
					&& a[index + 1] == b[index]
					&& TRANSPOSE_COST <= limit
				{
					Some(Match {
						cost: TRANSPOSE_COST,
						max_step: TRANSPOSE_COST,
					})
				} else {
					None
				}
			}
			_ => None,
		}
	}

	fn distance_match_dp(&self, a: &[u8], b: &[u8], max: f32) -> Option<Match> {
		let n = a.len();
		let m = b.len();
		if n.abs_diff(m) > 2 || n > MAX_CHARS || m > MAX_CHARS {
			return None;
		}

		// Three rotating rows: `prev2` is the row two edits back, which the
		// transposition rule reads. Rotating indices avoids copying the rows
		// after every step.
		let mut costs_rows = [[0.0f32; MAX_CHARS + 1]; 3];
		let mut steps_rows = [[0.0f32; MAX_CHARS + 1]; 3];
		for (j, slot) in costs_rows[0].iter_mut().enumerate().take(m + 1) {
			*slot = j as f32;
			steps_rows[0][j] = if j == 0 { 0.0 } else { 1.0 };
		}

		for i in 1..=n {
			let cur = i % 3;
			let prev = (i + 2) % 3;
			let prev2 = (i + 1) % 3;
			costs_rows[cur][0] = i as f32;
			steps_rows[cur][0] = 1.0;
			let mut row_min = costs_rows[cur][0];
			for j in 1..=m {
				let step = self.substitution_cost(a[i - 1], b[j - 1]);
				let mut best = costs_rows[prev][j - 1] + step;
				let mut best_step = steps_rows[prev][j - 1].max(step);
				let delete = costs_rows[prev][j] + 1.0;
				if delete < best {
					best = delete;
					best_step = steps_rows[prev][j].max(1.0);
				}
				let insert = costs_rows[cur][j - 1] + 1.0;
				if insert < best {
					best = insert;
					best_step = steps_rows[cur][j - 1].max(1.0);
				}
				if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
					let transposed = costs_rows[prev2][j - 2] + 0.6;
					if transposed < best {
						best = transposed;
						best_step = steps_rows[prev2][j - 2].max(0.6);
					}
				}
				costs_rows[cur][j] = best;
				steps_rows[cur][j] = best_step;
				if best < row_min {
					row_min = best;
				}
			}
			if row_min > max {
				return None;
			}
		}
		let last = n % 3;
		if costs_rows[last][m] <= max {
			Some(Match {
				cost: costs_rows[last][m],
				max_step: steps_rows[last][m],
			})
		} else {
			None
		}
	}

	/// Demote a short elision whose apostrophe-less base is itself a frequent
	/// word (`l'a` vs `la`). `base` is a scratch buffer so the lookup does not
	/// allocate once per candidate.
	fn elision_tier(
		&self,
		language: &Language,
		clitic: &str,
		remainder: &str,
		tier: u8,
		base: &mut String,
	) -> u8 {
		if tier != 1 {
			return tier;
		}
		base.clear();
		base.push_str(clitic);
		base.push_str(remainder);
		if self
			. exact_in(language.dictionary, base)
			.is_some_and(|word| word.log_freq >= ELISION_AMBIGUOUS_BASE_LOG_FREQ)
		{
			2
		} else {
			tier
		}
	}

	/// `jusqua` -> `jusqu'à`: the remainder folds to the verb `a`, not `à`.
	fn elision_remainder(
		&self,
		clitic: &str,
		word: &dictionary::Word,
		dictionary: &dictionary::Dictionary,
		style: ElisionStyle,
	) -> (&'static str, f32) {
		if style == ElisionStyle::French && clitic == "jusqu" && word.text == "a" {
			if let Some(grave) = self.exact_in(dictionary, "à") {
				return (grave.text, grave.log_freq);
			}
		}
		if (
			style == ElisionStyle::Italian
			&& matches!(clitic, "dov" | "com" | "cos" | "c" | "v" | "n" | "m" | "t" | "s")
			&& word.text == "e"
		) {
			if let Some(grave) = self.exact_in(dictionary, "è") {
				return (grave.text, grave.log_freq);
			}
		}
		(word.text, word.log_freq)
	}

	#[cfg(test)]
	fn candidates(&self, typed: &str) -> Vec<Candidate> {
		let lower = typed.to_lowercase();
		if lower.chars().count() < 2 || lower.contains('\'') || self.exact(&lower).is_some() {
			return Vec::new();
		}
		let typed_units = self.units(&lower);
		let folded = if self.hangul { String::new() } else { fold(&lower) };
		self.candidates_inner(&lower, &typed_units, &folded)
	}

	fn add_elisions(
		&self,
		lower: &str,
		found: &mut HashMap<String, Candidate>,
		include_remainder_typos: bool,
	) {
		if !self.elisions {
			return;
		}
		let mut caps = TierCaps::new();
		caps.refresh(found);
		let mut next_refresh = found.len().saturating_add(ACCUMULATION_REFRESH);
		let mut refresh_step = ACCUMULATION_REFRESH;
		for (language, style) in (
			self
			. languages
			. iter()
			. copied()
			. filter_map(|language| language.elisions.map(|style| (language, style)))
		) {
			for &(clitic, penalty) in clitics_for(style) {
				if !lower.starts_with(clitic) {
					continue;
				}
				let rest = &lower[clitic.len()..];
				let shortest = shortest_remainder(style, clitic);
				if rest.chars().count() < shortest {
					continue;
				}

				let mut base = String::new();
				let folded_rest = fold(rest);
				let word = if folded_rest.chars().count() == 1 {
					self
					. exact_in(language.dictionary, &folded_rest)
					. or_else(|| self.folded_in(language.dictionary, &folded_rest))
				} else {
					self.folded_in(language.dictionary, &folded_rest)
				};
				if let Some(word) = word {
					if elision_allowed(clitic, word, style) {
						let (remainder, log_freq) = (
							self.elision_remainder(clitic, word, language.dictionary, style)
						);
						let tier = self.elision_tier(language, clitic, remainder, 1, &mut base);
						insert_elision(
							found,
							clitic,
							remainder,
							log_freq,
							penalty + APOSTROPHE_COST,
							tier,
							APOSTROPHE_COST,
							lower.chars().count(),
						);
						caps.checkpoint(
							found,
							&mut next_refresh,
							&mut refresh_step,
						);
					}
				}

				// Short remainders are covered by the exact lookup above; scanning
				// them for typos only invents forms like `j'air`.
				if !include_remainder_typos || folded_rest.len() < 3 {
					continue;
				}
				for word in self.words_of_len_in(language.dictionary, folded_rest.len()) {
					if !elision_allowed(clitic, word, style) {
						continue;
					}
					let (remainder, log_freq) = (
						self.elision_remainder(clitic, word, language.dictionary, style)
					);
					let prior = log_freq * AGGRESSIVE_WEIGHT;
					if caps.blocks_two(prior, 1, 2) {
						continue;
					}
					let Some(distance) = self.distance_match(
						folded_rest.as_bytes(),
						word.folded.as_bytes(),
						MAX_COST,
					) else {
						continue;
					};
					if distance.cost == 0.0 {
						continue;
					}
					let tier = self.elision_tier(language, clitic, remainder, 1, &mut base);
					insert_elision(
						found,
						clitic,
						remainder,
						log_freq,
						penalty + APOSTROPHE_COST + distance.cost,
						tier,
						distance.max_step.max(APOSTROPHE_COST),
						lower.chars().count(),
					);
					caps.checkpoint(found, &mut next_refresh, &mut refresh_step);
				}
			}
		}
	}
	fn candidates_inner(
		&self,
		lower: &str,
		typed_units: &[u8],
		folded_typed: &str,
	) -> Vec<Candidate> {
		debug_assert!(!typed_units.is_empty() && !lower.contains('\''));
		let mut found: HashMap<String, Candidate> = HashMap::new();

		if !self.hangul {
			// Missing accents only (`ecole` -> `école`).
			if let Some(word) = self.folded(folded_typed) {
				let cost = 0.25;
				insert(
					&mut found,
					Candidate::from_word(
						word,
						word_tier(word, 1),
						cost,
						typed_units.len().max(word.folded.len()) as u32,
						cost,
					),
				);
			}

			// Elision: `jai` -> `j'ai`, `taime` -> `t'aime`. The remainder may
			// itself contain a typo, so `taimx` and `taipe` can still reach
			// `t'aime`.
			self.add_elisions(lower, &mut found, true);
		}

		// Typographical and neighbouring-key errors.
		let typed_len = typed_units.len();
		let mut caps = TierCaps::new();
		let mut next_refresh = ACCUMULATION_REFRESH;
		let mut refresh_step = ACCUMULATION_REFRESH;
		for length in typed_len.saturating_sub(1)..=typed_len.saturating_add(1) {
			for (word, word_units) in self.words_with_units_of_len(length) {
				let tier = word_tier(word, 1);
				if self.hangul {
					let prior = word.log_freq * AGGRESSIVE_WEIGHT;
					if caps.blocks(prior, tier) {
						continue;
					}
				}
				if word_units.len() < 2 {
					continue;
				}
				if let Some(distance) = self.distance_match(
					&typed_units,
					word_units.as_ref(),
					MAX_COST,
				) {
					if distance.cost == 0.0 {
						continue;
					}
					let length_diff = word_units.len().abs_diff(typed_units.len()) as f32;
					insert(
						&mut found,
						Candidate::from_word(
							word,
							tier,
							distance.cost + LENGTH_PENALTY * length_diff,
							typed_units.len().max(word_units.len()) as u32,
							distance.max_step,
						),
					);
					if self.hangul && found.len() >= next_refresh {
						caps.refresh(&found);
						next_refresh = found.len().saturating_add(refresh_step);
						refresh_step = refresh_step.saturating_mul(2);
					}
				}
			}
			if self.hangul {
				caps.refresh(&found);
				next_refresh = found.len().saturating_add(refresh_step);
			}
		}

		let mut list: Vec<Candidate> = into_candidate_list(found);
		sort_candidates(&mut list);
		list.truncate(MAX_RESULTS);
		list
	}

	/// Same-length distance where every substituted letter has to be within
	/// `limit` of the intended key (or an adjacent pair swapped). Returns `None`
	/// when the input cannot be explained that way.
	fn near_distance(&self, a: &[u8], b: &[u8], limit: f32) -> Option<Match> {
		let n = a.len();
		if n != b.len() || n > MAX_CHARS {
			return None;
		}
		let mut dp = [f32::INFINITY; MAX_CHARS + 1];
		let mut peak = [0.0f32; MAX_CHARS + 1];
		dp[0] = 0.0;
		for i in 1..=n {
			let step = self.substitution_cost(a[i - 1], b[i - 1]);
			if step <= limit {
				dp[i] = dp[i - 1] + step;
				peak[i] = peak[i - 1].max(step);
			}
			if i >= 2 && a[i - 1] == b[i - 2] && a[i - 2] == b[i - 1] {
				let swapped = dp[i - 2] + TRANSPOSE_COST;
				if swapped < dp[i] {
					dp[i] = swapped;
					peak[i] = peak[i - 2].max(TRANSPOSE_COST);
				}
			}
			// The next cell can only reach back one (substitution) or two
			// (transposition) positions. With both rows dead, every remaining
			// cell is unreachable, so the word cannot be explained.
			if dp[i].is_infinite() && dp[i - 1].is_infinite() {
				return None;
			}
		}
		if dp[n].is_finite() {
			Some(Match {
				cost: dp[n],
				max_step: peak[n],
			})
		} else {
			None
		}
	}

	/// One arbitrary letter changed, with the rest identical. Covers spelling
	/// variants that are nowhere near on the keyboard (`commant` -> `comment`).
	fn spelling_distance(a: &[u8], b: &[u8]) -> Option<f32> {
		if a.len() != b.len() || a.len() < 4 {
			return None;
		}
		let mut differences = 0;
		for (&x, &y) in a.iter().zip(b) {
			if x != y {
				differences += 1;
				if differences > 1 {
					return None;
				}
			}
		}
		if differences == 1 {
			Some(SPELLING_COST)
		} else {
			None
		}
	}

	/// Key-slip distance only: one-key ring, then the two-key ring.
	fn keyboard_distance(&self, a: &[u8], b: &[u8]) -> Option<(Match, u8)> {
		if let Some(distance) = self.near_distance(a, b, NEIGHBOUR_COST) {
			// In a two-letter word, changing both letters is a two-error
			// explanation even when each slip is cheap; do not let it outrank
			// a one-letter correction such as `nh` -> `n'y`.
			let tier = if (
				!self.hangul
				&& a.len() == 2
				&& a.iter().zip(b).filter(|(left, right)| left != right).count() > 1
			) {
				2
			} else {
				1
			};
			return Some((distance, tier));
		}
		self.near_distance(a, b, TWO_KEY_COST)
		. map(|distance| (distance, 2))
	}

	/// Closest explanation, with a tier: 1 for one-key slips, 2 for the second
	/// key ring or a one-letter spelling variant.
	fn candidate_distance(&self, a: &[u8], b: &[u8]) -> Option<(Match, u8)> {
		let result = (
			self
			. keyboard_distance(a, b)
			. or_else(|| {
				Self::spelling_distance(a, b).map(|cost| {
					(
						Match {
							cost,
							max_step: SPELLING_STEP,
						},
						2,
					)
				})
			})
		);
		if !self.hangul {
			return result;
		}
		result.map(|(distance, _)| {
			let tier = if distance.cost <= HANGUL_TIER1_COST {
				1
			} else if distance.cost <= HANGUL_TIER2_COST {
				2
			} else {
				3
			};
			(distance, tier)
		})
	}

	/// Very last resort: the same-length dictionary word with the smallest
	/// weighted edit distance. Only used when no tier-1/2 candidate exists.
	fn last_resort_candidates(&self, typed_units: &[u8]) -> Vec<Candidate> {
		let length = typed_units.len();
		if length < LAST_RESORT_MIN_LEN {
			return Vec::new();
		}
		let max = length as f32 * 2.6;

		let mut best = f32::INFINITY;
		let mut matches: Vec<(&dictionary::Word, Match)> = Vec::new();
		for (word, word_units) in self.words_with_units_of_len(length) {
			let Some(distance) = self.distance_match(
				typed_units,
				word_units.as_ref(),
				max,
			) else {
				continue;
			};
			if distance.cost < best {
				best = distance.cost;
				matches.clear();
			}
			if distance.cost <= best + LAST_RESORT_TIE {
				matches.push((word, distance));
			}
		}
		matches.retain(|(_, distance)| distance.cost <= best + LAST_RESORT_TIE);
		matches.sort_by(|a, b| {
			a.1
			. cost
			. partial_cmp(&b.1.cost)
			. unwrap_or(std::cmp::Ordering::Equal)
			. then_with(|| {
				b.0.log_freq
				. partial_cmp(&a.0.log_freq)
				. unwrap_or(std::cmp::Ordering::Equal)
			})
			. then_with(|| a.0.text.cmp(b.0.text))
		});

		matches
		. into_iter()
		. take(MAX_RESULTS)
		. map(|(word, distance)| {
			Candidate::from_word(
				word,
				word_tier(word, 3),
				distance.cost,
				length as u32,
				distance.max_step,
			)
		})
		. collect()
	}

	/// Lower-case surfaces of the curated contractions (`don't`, `let's`),
	/// built once per suggestion instead of once per candidate.
	fn contraction_surfaces(&self) -> HashSet<String> {
		let mut surfaces = HashSet::new();
		for language in &self.languages {
			for &(_, contraction) in language.contractions {
				surfaces.insert(contraction.to_lowercase());
			}
		}
		surfaces
	}

	/// True when the typed form is within one edit of a curated contraction key.
	/// This is the signal that the user is aiming at a contraction, not an
	/// ordinary word that merely happens to sit near one.
	fn near_contraction_key(&self, lower: &str) -> bool {
		self.languages.iter().any(|language| {
			language.contractions.iter().any(|&(key, _)| {
				key.eq_ignore_ascii_case(lower) || levenshtein(lower, key) <= 1
			})
		})
	}

	/// The contraction for a typed key that is also an ordinary word
	/// (`lets` -> `let's`), unless another active language has the key as a
	/// real word. Only the engine may apply such a contraction, and only at
	/// the start of a sentence.
	pub(crate) fn ambiguous_contraction(&self, lower: &str) -> Option<&'static str> {
		self
		. languages
		. iter()
		. find_map(|language| {
			let language = *language;
			if !language.ambiguous_contractions.contains(&lower) {
				return None;
			}
			let conflicted = self.languages.iter().any(|other| {
				!std::ptr::eq(*other, language)
				&& self.exact_in(other.dictionary, lower).is_some()
			});
			if conflicted {
				return None;
			}
			language
			. contractions
			. iter()
			. find_map(|&(key, contraction)| {
				(key == lower).then_some(contraction)
			})
		})
	}

	/// Apply the normal edit model to the curated contraction words. These are
	/// ordinary dictionary entries (`shouldnt`, `couldnt`, ...), but scanning
	/// only this small set keeps the wider far-edit fallback cheap. The scored
	/// candidate still uses the same distance, frequency and tier rules as any
	/// other word.
	fn add_alias_candidates(&self, typed_units: &[u8], found: &mut HashMap<String, Candidate>) {
		let mut seen: HashSet<&str> = HashSet::new();
		for language in &self.languages {
			let language = *language;
			for &(key, contraction) in language.contractions {
				if !seen.insert(key) {
					continue;
				}
				// A key that is a real word in another active language stays
				// that word (`dont` is French).
				let conflicted = self.languages.iter().any(|other| {
					!std::ptr::eq(*other, language)
					&& self.exact_in(other.dictionary, key).is_some()
				});
				if conflicted {
					continue;
				}
				let looked_up = self.exact_in(language.dictionary, key);
				let synthetic;
				let word = match looked_up {
					Some(word) => word,
					None => {
						// Some lexicons store only the apostrophe surface
						// (`aujourd'hui`), not the key. Treat the key as an
						// ordinary word with the surface's frequency.
						let surface = self.exact_in(language.dictionary, contraction);
						synthetic = Word {
							text: key,
							folded: key.to_string(),
							log_freq: surface.map_or(
								CONTRACTION_FALLBACK_LOG_FREQ,
								|word| word.log_freq,
							),
							flags: 0,
						};
						&synthetic
					}
				};
				let word_units = self.word_units(word);
				let Some(distance) = self.distance_match(typed_units, &word_units, FUZZY_COST) else {
					continue;
				};
				if distance.cost == 0.0 {
					continue;
				}
				let length_diff = word_units.len().abs_diff(typed_units.len()) as f32;
				let tier = if distance.cost <= MAX_COST { 1 } else { 3 };
				insert(
					found,
					Candidate::from_word(
						word,
						word_tier(word, tier),
						distance.cost + LENGTH_PENALTY * length_diff,
						typed_units.len().max(word_units.len()) as u32,
						distance.max_step,
					),
				);
			}
		}
	}

	/// Restore the apostrophe in curated contractions (`dont` -> `don't`).
	///
	/// Any normal candidate that equals a contraction key is renamed to the
	/// contraction. This means `eont` or `douv`, whose best ordinary candidate
	/// is `dont`, also get `don't` at a higher probability.
	fn add_contractions(&self, lower: &str, found: &mut HashMap<String, Candidate>) {
		for language in &self.languages {
			let language = *language;
			// `dont` is a French word too: in a mixed profile leave the
			// other language's valid word alone.
			let conflicted = self.languages.iter().any(|other| {
				!std::ptr::eq(*other, language)
				&& self.exact_in(other.dictionary, lower).is_some()
			});
			if conflicted {
				continue;
			}
			let language_exact_key = (
				language.contractions
				. iter()
				. any(|&(key, _)| key.eq_ignore_ascii_case(lower))
			);
			for &(key, contraction) in language.contractions {
				if language_exact_key && !key.eq_ignore_ascii_case(lower) {
					continue;
				}
				let ambiguous = language.ambiguous_contractions.contains(&key);
				if lower == key {
					insert(
						found,
						Candidate::normal(
							contraction.to_string(),
							CONTRACTION_LOG_FREQ * AGGRESSIVE_WEIGHT,
							1,
							APOSTROPHE_COST,
							contraction.chars().count() as u32,
							APOSTROPHE_COST,
						),
					);
				}
				// Keep an ambiguous ordinary word next to its contraction
				// (`lets` and `let's`); otherwise replace the ordinary form.
				let existing = if ambiguous {
					found.get(key).cloned()
				} else {
					found.remove(key)
				};
				if let Some(candidate) = existing {
					let mut alias = Candidate::normal(
						contraction.to_string(),
						candidate.prior,
						candidate.tier,
						candidate.cost + APOSTROPHE_COST,
						candidate.span.max(contraction.chars().count() as u32),
						candidate.max_step.max(APOSTROPHE_COST),
					);
					alias.score += CONTRACTION_ALIAS_BONUS;
					insert(found, alias);
				}
			}
		}
	}

	/// Close personal-dictionary entries. They are suggestions only; the
	/// candidate flag prevents automatic replacement.
	fn add_personal_candidates(
		&self,
		typed_units: &[u8],
		personal: &PersonalLexicon,
		found: &mut HashMap<String, Candidate>,
	) {
		if personal.is_empty() {
			return;
		}
		for word in personal.words() {
			if !word.matches(&self.languages) {
				continue;
			}
			let word_units = self.units(word.text());
			if word_units.as_slice() == typed_units {
				continue;
			}
			let Some((distance, tier)) = self.candidate_distance(
				typed_units,
				&word_units,
			) else {
				continue;
			};
			insert(
				found,
				Candidate::personal(
					word.text(),
					word.score(),
					tier,
					distance.cost,
					typed_units.len().max(word_units.len()) as u32,
					distance.max_step,
				),
			);
		}
	}

	/// Words where every typed unit is one or two keys away from the intended
	/// one, ranked by frequency. This is the narrow-keyboard rescue: an input can
	/// be complete nonsense and still point at a common word.
	fn add_neighbour_candidates(&self, typed_units: &[u8], found: &mut HashMap<String, Candidate>) {
		let mut caps = TierCaps::new();
		if self.hangul {
			caps.refresh(found);
		}
		let mut next_refresh = found.len().saturating_add(ACCUMULATION_REFRESH);
		let mut refresh_step = ACCUMULATION_REFRESH;
		for (word, word_units) in self.words_with_units_of_len(typed_units.len()) {
			if self.hangul {
				let prior = word.log_freq * AGGRESSIVE_WEIGHT;
				let generated = word.flags & dictionary::GENERATED != 0;
				if generated {
					if caps.blocks(prior, 4) {
						continue;
					}
				} else if caps.blocks_three(prior, 1, 2, 3) {
					continue;
				}
			}
			let Some((distance, tier)) =
				self.candidate_distance(typed_units, word_units.as_ref())
			else {
				continue;
			};
			insert(
				found,
				Candidate::from_word(
					word,
					word_tier(word, tier),
					distance.cost,
					typed_units.len() as u32,
					distance.max_step,
				),
			);
			if self.hangul && found.len() >= next_refresh {
				caps.refresh(found);
				next_refresh = found.len().saturating_add(refresh_step);
				refresh_step = refresh_step.saturating_mul(2);
			}
		}
	}

	/// One-letter insertions for a known token (`te` -> `the`, `lik` -> `like`).
	/// The general candidate channel is skipped for known words, so this small
	/// hash-lookup scan fills the known-word missing-letter gap.
	fn add_insertions(&self, folded_typed: &str, found: &mut HashMap<String, Candidate>) {
		if !(2..=24).contains(&folded_typed.chars().count()) {
			return;
		}
		let characters: Vec<char> = folded_typed.chars().collect();
		let mut candidates: Vec<&Word> = Vec::new();
		let mut seen: HashSet<&'static str> = HashSet::new();
		for language in &self.languages {
			for position in 0..=characters.len() {
				for letter in 'a'..='z' {
					let mut inserted = String::with_capacity(folded_typed.len() + 1);
					inserted.extend(&characters[..position]);
					inserted.push(letter);
					inserted.extend(&characters[position..]);
					let Some(word) = self.folded_in(language.dictionary, &inserted) else {
						continue;
					};
					if word.flags & dictionary::GENERATED != 0 {
						continue;
					}
					if seen.insert(word.text) {
						candidates.push(word);
					}
				}
			}
		}
		candidates.sort_by(|left, right| right.log_freq.total_cmp(&left.log_freq));
		candidates.truncate(INSERTION_CANDIDATE_CAP);
		let typed_units = folded_typed.as_bytes();
		for word in candidates {
			let Some(distance) = (
				self
				. distance_match(typed_units, word.folded.as_bytes(), MAX_COST)
			) else {
				continue;
			};
			insert(
				found,
				Candidate::from_word(
					word,
					word_tier(word, 2),
					INSERTION_COST,
					typed_units.len().max(word.folded.len()) as u32,
					distance.max_step,
				),
			);
		}
	}

	/// One-letter deletions for a known token (`thee` -> `the`). The general
	/// candidate channel is skipped for known words, so this mirror of the
	/// insertion channel fills the shorter-intended gap.
	fn add_deletions(&self, folded_typed: &str, found: &mut HashMap<String, Candidate>) {
		if !(3..=25).contains(&folded_typed.chars().count()) {
			return;
		}
		let characters: Vec<char> = folded_typed.chars().collect();
		let mut candidates: Vec<&Word> = Vec::new();
		let mut seen: HashSet<&'static str> = HashSet::new();
		for position in 0..characters.len() {
			let mut deleted = String::with_capacity(folded_typed.len() - 1);
			deleted.extend(&characters[..position]);
			deleted.extend(&characters[position + 1..]);
			for language in &self.languages {
				let Some(word) = self.folded_in(language.dictionary, &deleted) else {
					continue;
				};
				if word.flags & dictionary::GENERATED != 0 {
					continue;
				}
				if seen.insert(word.text) {
					candidates.push(word);
				}
			}
		}
		candidates.sort_by(|left, right| right.log_freq.total_cmp(&left.log_freq));
		candidates.truncate(DELETION_CANDIDATE_CAP);
		let typed_units = folded_typed.as_bytes();
		for word in candidates {
			let Some(distance) = (
				self
				. distance_match(typed_units, word.folded.as_bytes(), MAX_COST)
			) else {
				continue;
			};
			insert(
				found,
				Candidate::from_word(
					word,
					word_tier(word, 2),
					INSERTION_COST,
					typed_units.len().max(word.folded.len()) as u32,
					distance.max_step,
				),
			);
		}
	}

	/// Elisions whose clitic and remainder are both key slips, with the apostrophe
	/// missing: `vqjmd` -> `t'aime`.
	fn add_aggressive_elisions(
		&self,
		folded: &str,
		typed_len: usize,
		found: &mut HashMap<String, Candidate>,
	) {
		if !self.elisions {
			return;
		}
		let bytes = folded.as_bytes();
		let mut caps = TierCaps::new();
		caps.refresh(found);
		let mut next_refresh = found.len().saturating_add(ACCUMULATION_REFRESH);
		let mut refresh_step = ACCUMULATION_REFRESH;

		for (language, style) in (
			self
			. languages
			. iter()
			. copied()
			. filter_map(|language| language.elisions.map(|style| (language, style)))
		) {
			for &(clitic, penalty) in clitics_for(style) {
				let clitic_len = clitic.len();
				if bytes.len() <= clitic_len {
					continue;
				}
				let Some((prefix, prefix_tier)) =
					self.keyboard_distance(&bytes[..clitic_len], clitic.as_bytes())
				else {
					continue;
				};
				let rest = &bytes[clitic_len..];
				let shortest = shortest_remainder(style, clitic);
				if rest.len() < shortest {
					continue;
				}
				let mut base = String::new();
				for word in self.words_of_len_in(language.dictionary, rest.len()) {
					if !elision_allowed(clitic, word, style) {
						continue;
					}
					let (remainder, log_freq) = (
						self.elision_remainder(clitic, word, language.dictionary, style)
					);
					let prior = log_freq * AGGRESSIVE_WEIGHT;
					if caps.blocks_two(prior, 1, 2) {
						continue;
					}
					let Some((rest_match, rest_tier)) =
						self.keyboard_distance(rest, word.folded.as_bytes())
					else {
						continue;
					};
					let cost = prefix.cost + rest_match.cost + APOSTROPHE_COST;
					let max_step = (
						prefix
						. max_step
						. max(rest_match.max_step)
						. max(APOSTROPHE_COST)
					);
					let tier = self.elision_tier(
						language,
						clitic,
						remainder,
						prefix_tier.max(rest_tier),
						&mut base,
					);
					insert_elision(
						found,
						clitic,
						remainder,
						log_freq,
						penalty + cost,
						tier,
						max_step,
						typed_len,
					);
					caps.checkpoint(found, &mut next_refresh, &mut refresh_step);
				}
			}
		}
	}

	/// The first model with a bigram table, used by the suggestion-only
	/// next-word channel.
	fn primary_context(&self) -> Option<&ContextModel> {
		self.context_models.iter().find(|model| model.bigram.is_some())
	}

	/// Resolved n-gram rows for every active model at the current sentence
	/// context.
	fn context_keys(&self, context: &SuggestContext) -> Option<ContextKeys> {
		if self.context_models.is_empty() {
			return None;
		}
		let trigram_key = context::trigram_key(context.previous);
		let bigram_key = if let Some(word) = context.previous.last() {
			Some(context::hash_word(word))
		} else if context.sentence_start {
			Some(context::start_hash())
		} else {
			None
		};
		let mut rows = Vec::with_capacity(self.context_models.len());
		for model in &self.context_models {
			let trigram = trigram_key
			. filter(|key| model.trigram.is_some_and(|table| table.has_context(*key)));
			let bigram = bigram_key
			. filter(|key| model.bigram.is_some_and(|table| table.has_context(*key)));
			if trigram.is_none() && bigram.is_none() {
				continue;
			}
			rows.push(ContextRow {
				bigram: model.bigram,
				trigram: model.trigram,
				trigram_key: trigram,
				bigram_key: bigram,
			});
		}
		if rows.is_empty() {
			None
		} else {
			Some(ContextKeys { rows })
		}
	}

	/// True when any active model lists `word` for these rows, even after a
	/// trigram-to-bigram backoff.
	fn context_has_evidence(&self, keys: &ContextKeys, word: &str) -> bool {
		let hash = context::hash_word(word);
		keys.rows.iter().any(|row| {
			row.trigram
			. and_then(|model| row.trigram_key.and_then(|key| model.probability(key, hash)))
			.is_some()
			|| row
			. bigram
			. and_then(|model| row.bigram_key.and_then(|key| model.probability(key, hash)))
			. is_some()
		})
	}

	/// Best log-probability of `word` across the active models. A trigram miss
	/// backs off to the bigram with a penalty; a total miss uses the neutral
	/// floor, so only relative evidence matters.
	fn context_log_probability(&self, keys: &ContextKeys, word: &str) -> f32 {
		let hash = context::hash_word(word);
		keys.rows
		. iter()
		. map(|row| {
			if let (Some(trigram), Some(key)) = (row.trigram, row.trigram_key) {
				if let Some(probability) = trigram.probability(key, hash) {
					return (probability as f32 / 255.0).ln();
				}
				if let (Some(bigram), Some(bkey)) = (row.bigram, row.bigram_key) {
					if let Some(probability) = bigram.probability(bkey, hash) {
						return (probability as f32 / 255.0).ln() + TRIGRAM_BACKOFF_PENALTY;
					}
				}
				return CONTEXT_FLOOR;
			}
			if let (Some(bigram), Some(key)) = (row.bigram, row.bigram_key) {
				if let Some(probability) = bigram.probability(key, hash) {
					return (probability as f32 / 255.0).ln();
				}
			}
			CONTEXT_FLOOR
		})
		. fold(CONTEXT_FLOOR, f32::max)
	}
	/// Add the previous words' n-gram evidence to every candidate that has it
	/// when at least one candidate has strong evidence. A weak near-floor hit is
	/// not enough to replace the historical tier/score fallback.
	fn apply_context(&self, list: &mut [Candidate], context: &SuggestContext) -> bool {
		let Some(keys) = self.context_keys(context) else {
			return false;
		};
		let mut strongest = f32::NEG_INFINITY;
		for candidate in list.iter() {
			if !self.context_has_evidence(&keys, &candidate.text) {
				continue;
			}
			let log_probability = self.context_log_probability(&keys, &candidate.text);
			if log_probability > strongest {
				strongest = log_probability;
			}
		}
		if strongest <= CONTEXT_FLOOR + CONTEXT_MIN_DELTA {
			return false;
		}
		let mut changed = false;
		for candidate in list {
			if !self.context_has_evidence(&keys, &candidate.text) {
				continue;
			}
			let log_probability = self.context_log_probability(&keys, &candidate.text);
			if log_probability <= CONTEXT_FLOOR {
				continue;
			}
			let bonus = tuning().context_apply_weight * (log_probability - CONTEXT_FLOOR);
			candidate.context_bonus = bonus;
			candidate.score += bonus;
			changed = true;
		}
		changed
	}
	/// Dictionary words whose hash appears in the context model.
	fn context_word_map(&self) -> Option<&HashMap<u64, &'static Word>> {
		let context = self.primary_context()?;
		let model = context.bigram?;
		let language = context.language;
		// Never cache a partial map while the dictionary is still loading.
		if self.async_loading && !language.dictionary.is_ready() {
			return None;
		}
		Some(self.context_words.get_or_init(|| {
			let mut missing = model.continuation_hashes();
			if let Some(trigram) = context.trigram {
				missing.extend(trigram.continuation_hashes());
			}
			let mut words = HashMap::new();
			for word in language.dictionary.words() {
				let hash = context::hash_word(word.text);
				if missing.remove(&hash) {
					words.insert(hash, word);
					if missing.is_empty() {
						break;
					}
				}
			}
			words
		}))
	}

	/// Likely next words that are close to the typed valid word. These are
	/// suggestion-only and are added after the automatic decision.
	fn context_candidates(
		&self,
		lower: &str,
		context: &SuggestContext,
		include_short: bool,
	) -> Vec<Candidate> {
		let mut result = Vec::new();
		let Some(context_model) = self.primary_context() else {
			return result;
		};
		let Some(model) = context_model.bigram else {
			return result;
		};
		let key = if let Some(word) = context.previous.last() {
			context::hash_word(word)
		} else if context.sentence_start {
			context::start_hash()
		} else {
			return result;
		};
		let Some(words) = self.context_word_map() else {
			return result;
		};
		let typed = fold(lower);
		let typed_probability = model.probability(key, context::hash_word(lower));
		let mut best: Option<Candidate> = None;
		for (hash, probability) in model.continuations(key) {
			let Some(word) = words.get(&hash) else {
				continue;
			};
			if word.text.eq_ignore_ascii_case(lower) {
				continue;
			}
			let candidate = fold(&word.text.to_lowercase());
			if !include_short && typed.chars().count() <= 3 && candidate != typed {
				continue;
			}
			let distance = levenshtein(&typed, &candidate);
			let limit = if typed.chars().count() <= 4 { 1 } else { 2 };
			if distance > limit || typed.len().abs_diff(candidate.len()) > 1 {
				continue;
			}
			if distance == 2 && typed.chars().next() != candidate.chars().next() {
				continue;
			}
			let mut entry = Candidate::from_word(
				word,
				1,
				distance as f32,
				typed.len().max(candidate.len()) as u32,
				distance as f32,
			);
			entry.context_only = true;
			if entry.score < MIN_SCORE {
				continue;
			}
			let strong = match typed_probability {
				Some(current) => probability.saturating_sub(current) >= 16,
				None => probability >= 24,
			};
			if strong && (
				best
				. as_ref()
				. is_none_or(|existing| entry.score > existing.score)
			) {
				best = Some(entry);
			}
		}
		if let Some(candidate) = best {
			result.push(candidate);
		}
		result
	}

	/// Candidates for the strip plus the auto-apply decision. Known words are
	/// kept unless a near-key candidate is much more likely; unknown words always
	/// get the best near-key interpretation, even when every letter is wrong.
	pub fn suggest(&self, typed: &str) -> Suggestion {
		self.suggest_with_personal(typed, &PersonalLexicon::default())
	}

	/// Same as [`Self::suggest`], with a host-provided personal dictionary.
	/// Personal exact matches are protected known words; close personal matches
	/// are suggestion-only candidates.
	pub fn suggest_with_personal(
		&self,
		typed: &str,
		personal: &PersonalLexicon,
	) -> Suggestion {
		self.suggest_with_context(typed, personal, &SuggestContext::default())
	}

	/// Same as [`Self::suggest_with_personal`], with sentence context.
	pub fn suggest_with_context(
		&self,
		typed: &str,
		personal: &PersonalLexicon,
		context: &SuggestContext,
	) -> Suggestion {
		let lower = typed.to_lowercase();
		// Korean needs the decomposed jamo for both the length gate and every
		// scan below. Compute them once and borrow them for the whole token.
		let hangul_units = if self.hangul { self.units(&lower) } else { Vec::new() };
		let length = if self.hangul {
			hangul_units.len()
		} else {
			lower.chars().count()
		};
		if lower.contains('\'') {
			return Suggestion::empty();
		}
		if length == 1 && !self.hangul {
			return self.single_letter_suggestions(&lower);
		}
		if length == 0 {
			return Suggestion::empty();
		}

		let folded = fold(&lower);
		let typed_units: &[u8] = if self.hangul {
			&hangul_units
		} else {
			folded.as_bytes()
		};
		let dictionary_known = self.exact(&lower);
		let personal_known = personal.exact(&folded, &self.languages);
		let personal_exact = personal_known.is_some();
		let mut known_texts: Vec<&str> = Vec::new();
		let mut found: HashMap<String, Candidate> = HashMap::new();
		let mut typed_score: Option<f32> = None;

		if let Some(word) = dictionary_known {
			let score = word.log_freq * AGGRESSIVE_WEIGHT;
			insert(
				&mut found,
				Candidate::from_word(word, 1, 0.0, length as u32, 0.0),
			);
			known_texts.push(word.text);
			typed_score = Some(score);
		}
		if let Some(word) = personal_known {
			let score = word.score();
			insert(
				&mut found,
				Candidate::personal(word.text(), score, 1, 0.0, length as u32, 0.0),
			);
			known_texts.push(word.text());
			typed_score = Some(typed_score.map_or(score, |existing| existing.max(score)));
		}
		let is_known = !known_texts.is_empty();

		if !is_known {
			let candidates = phase!(
				Candidates,
				self.candidates_inner(&lower, typed_units, &folded)
			);
			for candidate in candidates {
				insert(&mut found, candidate);
			}
		} else if !self.hangul {
			// A known word in one language (for example English `jai`) must not
			// hide the elision that another active language can build from it.
			// Even a known token can be a typo on a one-line keyboard, so keep
			// the fuzzy remainder path available for suggestions.
			phase!(
				KnownElisions,
				self.add_elisions(&lower, &mut found, true)
			);
		}
		phase!(
			Neighbour,
			self.add_neighbour_candidates(typed_units, &mut found)
		);
		if !self.hangul {
			// An exact contraction key already has its canonical contraction;
			// scanning far aliases would let an unrelated contraction (`it's`
			// for `ive`) outrank the exact one.
			let exact_contraction_key = self.languages.iter().any(|language| {
				language.contractions
				. iter()
				. any(|&(key, _)| key.eq_ignore_ascii_case(&lower))
			});
			if !exact_contraction_key {
				phase!(
					Alias,
					self.add_alias_candidates(typed_units, &mut found)
				);
			}
		}
		phase!(
			Personal,
			self.add_personal_candidates(typed_units, personal, &mut found)
		);
		// A known word can still be a multi-typo elision (`hh` -> `n'y`), but
		// that is only plausible for short words. Long known words would pay a
		// full clitic scan for nothing.
		if (
			!self.hangul
			&& length >= 2
			&& (!is_known || length <= 4)
		) {
			phase!(
				AggressiveElisions,
				self.add_aggressive_elisions(&folded, length, &mut found)
			);
		}
		if !self.hangul {
			phase!(
				Contractions,
				self.add_contractions(&lower, &mut found)
			);
		}
		if !self.hangul && is_known && !self.near_contraction_key(&lower) {
			phase!(
				KnownInsertions,
				self.add_insertions(&folded, &mut found)
			);
			phase!(
				KnownDeletions,
				self.add_deletions(&folded, &mut found)
			);
		}
		let mut list: Vec<Candidate> = into_candidate_list(found);
		let best_tier2 = (
			list
			. iter()
			. filter(|candidate| candidate.tier == 2)
			. map(|candidate| candidate.score)
			. fold(f32::NEG_INFINITY, f32::max)
		);
		if best_tier2.is_finite() {
			list.retain(|candidate| {
				candidate.tier != 1
				|| known_texts.iter().any(|text| *text == candidate.text)
				|| candidate.score >= best_tier2 - TIER1_FALLBACK_MARGIN
			});
		}
		sort_candidates(&mut list);
		if list.is_empty() {
			list = phase!(
				LastResort,
				self.last_resort_candidates(typed_units)
			);
		}

		if list.is_empty() {
			return Suggestion::empty();
		}
		let ambiguous_contraction = self.ambiguous_contraction(&lower);
		if ambiguous_contraction.is_none() {
			for text in &known_texts {
				list.retain(|candidate| candidate.text != *text);
			}
		}
		if is_known {
			// Keep the strip useful when the typed word happens to be valid:
			// only offer alternatives with a plausible score. The known-word
			// insertion/deletion channels pay a fixed length-change cost, so
			// retain them below the floor when the typed word itself is rare
			// (an ordinary word such as `bonjour` gets no noisy strip) or when
			// the context model lists the candidate as a continuation. The
			// latter gives the calibrated known-word promotion path a chance
			// to see a missing-letter target that the score floor would drop.
			let rare_typed = typed_score.is_some_and(|score| score < DELETION_RARE_SCORE);
			let context_keys = if context.rerank_apply {
				self.context_keys(context)
			} else {
				None
			};
			list.retain(|candidate| {
				let known_edit = (
					!self.hangul
					&& candidate.tier == 2
					&& (candidate.cost - INSERTION_COST).abs() <= 0.01
					&& (
						fold(&candidate.text).chars().count()
						. abs_diff(typed_units.len()) == 1
					)
				);
				candidate.score >= MIN_SCORE || (
					known_edit && (
						rare_typed || (
							context_keys
							. as_ref()
							. is_some_and(|keys| {
								self.context_has_evidence(keys, &candidate.text)
							})
						)
					)
				)
			});
		}
		// Generated conjugations are kept out of the attested list while it is
		// filtered and ranked. Promote at most the best one back into the strip,
		// so `있어요` can correct `앳여요` without six generated forms replacing
		// attested words such as `딸기`.
		let best_generated = (
			list
			. iter()
			. filter(|candidate| candidate.generated)
			. max_by(|a, b| a.score.total_cmp(&b.score))
			. cloned()
		);
		list.retain(|candidate| !candidate.generated);
		if let Some(mut candidate) = best_generated {
			if candidate.score >= MIN_SCORE {
				candidate.tier = 1;
				list.push(candidate);
				sort_candidates(&mut list);
			}
		}
		// Context reranks the whole candidate pool before the display/decision
		// cap is applied. Without evidence the historical tier/score order is
		// the fallback; with evidence the score-first belief order lets the
		// n-grams lift a two-key or valid-word candidate above tier-1 noise,
		// including candidates that would otherwise fall outside the cap.
		let context_active = self.apply_context(&mut list, context);
		if context_active {
			sort_candidates_by_belief(&mut list);
		}
		list.truncate(MAX_RESULTS);

		let Some(best) = list.first() else {
			return Suggestion::empty();
		};
		// The suggestion order and the auto-apply decision are separate. Apply
		// uses a length-normalized belief and a posterior that includes the
		// "keep what I typed" hypothesis. A known token gets its real prior and
		// a wordhood bonus; an unknown token gets a weak fixed prior.
		let tuning = tuning();
		let keep_score = typed_score.map_or(tuning.unknown_keep_score, |score| {
			let bonus = if score >= tuning.common_word_score {
				tuning.known_keep_bonus
			} else {
				tuning.rare_keep_bonus
			};
			score + bonus
		});
		// Evaluate each candidate's apply belief once; the posterior needs it
		// for the normalizer, the winner and the runner-up. The context ratio is
		// signed: it can defend the typed word as well as promote a candidate.
		let context_keys = if context.rerank_apply {
			self.context_keys(context)
		} else {
			None
		};
		let typed_context =
			context_keys.as_ref().map(|keys| self.context_log_probability(keys, &lower));
		let mut weights: Vec<f32> = (
			list
			. iter()
			. map(|candidate| {
				// The ranking already added the context bonus; the apply
				// posterior weighs the context on its own at the same weight.
				let mut belief = candidate.apply_belief() - candidate.context_bonus;
				if let (Some(keys), Some(typed_log)) = (context_keys.as_ref(), typed_context) {
					let candidate_log = self.context_log_probability(keys, &candidate.text);
					belief += tuning.context_apply_weight * (candidate_log - typed_log);
				}
				belief
			})
			. collect()
		);
		let max_belief = weights.iter().copied().fold(keep_score, f32::max);
		for weight in &mut weights {
			*weight = (*weight - max_belief).exp();
		}
		let keep_weight = (keep_score - max_belief).exp();
		let total = keep_weight + weights.iter().sum::<f32>();
		let best_prob = weights[0] / total;
		let second_weight = weights[1..].iter().copied().fold(keep_weight, f32::max);
		let second_prob = second_weight / total;
		let mut apply = (
			best.tier < 3
			&& best.rate() <= tuning.max_apply_rate
			&& best.max_step <= tuning.max_apply_step
			&& best_prob >= tuning.apply_posterior
			&& best_prob >= second_prob * tuning.apply_ratio
		);
		if (
			is_known
			&& !self.hangul
			&& best.tier == 2
			&& (best.cost - INSERTION_COST).abs() <= 0.01
			&& fold(&best.text).chars().count() + 1 == folded.chars().count()
		) {
			// Removing a letter from a valid word is suggestion-only in the
			// heuristic; the calibrated deletion guard may rescue it later.
			apply = false;
		}
		if let Some(contraction) = ambiguous_contraction {
			// `lets` stays sentence-start only. `its` can be disambiguated
			// from the left context: apply `it's` mid-sentence only when the
			// context model strongly prefers the contraction.
			apply = (
				!context.sentence_start
				&& lower == "its"
				&& best.text.eq_ignore_ascii_case(contraction)
				&& (
					context_keys
					. as_ref()
					. zip(typed_context)
					. is_some_and(|(keys, typed_log)| {
						self.context_log_probability(&keys, contraction) - typed_log
						>= CONTRACTION_CONTEXT_MARGIN
					})
				)
			);
		}
		if apply {
			// Do not pick between a contraction and a nearby contraction
			// explanation: `houldnt` can be any of should/could/would, and a
			// normal word must not beat a contraction when the typed form is
			// one edit from that contraction's key or the two are close in the
			// strip. Context can otherwise promote `you` over `you'd`.
			let contraction_surfaces = self.contraction_surfaces();
			let best_is_contraction = contraction_surfaces.contains(&best.text.to_lowercase());
			let contractions: Vec<&Candidate> = list
			.iter()
			.filter(|candidate| {
				candidate.tier < 3
				&& contraction_surfaces.contains(&candidate.text.to_lowercase())
			})
			.collect();
			let close = contractions.iter().any(|candidate| {
				candidate.text != best.text
				&& best.score - candidate.score < CONTRACTION_APPLY_MARGIN
			});
			if !best_is_contraction {
				let near_key = !contractions.is_empty() && self.near_contraction_key(&lower);
				if close || near_key {
					apply = false;
				}
			} else if close {
				apply = false;
			}
		}
		// Accent-only variants of a word that is already valid cannot normally
		// be separated by a word prior: the more frequent unaccented form wins.
		// Inside a question or exclamation, however, the `¿`/`¡` row is a
		// strong grammatical signal for interrogative forms (`que`/`qué`,
		// `como`/`cómo`), so it may override the keep prior.
		if is_known && accent_only(&best.text, &lower) {
			let supported = (
				adds_accent(&best.text, &lower)
				&& context.question
				&& !self.near_contraction_key(&lower)
				&& (
					context_keys
					. as_ref()
					. zip(typed_context)
					. is_some_and(|(keys, typed_log)| {
						self.context_has_evidence(&keys, &best.text) && (
							self.context_log_probability(&keys, &best.text) - typed_log
							>= tuning.accent_question_margin
						)
					})
				)
			);
			apply = (
				supported
				&& best.tier < 3
				&& best.rate() <= tuning.max_apply_rate
				&& best.max_step <= tuning.max_apply_step
			);
		}
		if personal_exact || best.personal {
			apply = false;
		}
		if best.context_only {
			apply = false;
		}
		if is_known && best.generated {
			// Generated forms may be offered, but they do not replace a word the
			// dictionary already knows.
			apply = false;
		}
		// Promote a strongly supported context continuation for a valid typed
		// word. The typo channels cannot generate the intended word because the
		// typed token is itself valid. The typed word must be absent from the
		// context and the candidate must be strongly listed, so the promotion
		// cannot override a word the sentence already supports.
		if !apply && is_known && context.rerank_apply {
			if let Some(keys) = self.context_keys(context) {
				let typed_log = self.context_log_probability(&keys, &lower);
				if !self.context_has_evidence(&keys, &lower) {
					if let Some(mut candidate) = (
						self
						. context_candidates(&lower, context, false)
						. into_iter()
						. next()
					) {
						let candidate_log = self.context_log_probability(&keys, &candidate.text);
						let ratio = candidate_log - typed_log;
						let safe = (
							candidate.tier < 3
							&& candidate.rate() <= tuning.max_apply_rate
							&& candidate.max_step <= tuning.max_apply_step
							&& self.context_has_evidence(&keys, &candidate.text)
							&& candidate_log > CONTEXT_FLOOR + 2.0
							&& !accent_only(&candidate.text, &lower)
							&& !self.near_contraction_key(&lower)
						);
						if safe && ratio >= tuning.context_auto_promote_margin {
							candidate.context_only = false;
							list.insert(0, candidate);
							apply = true;
						}
					}
				}
			}
		}
		// When the decision keeps the typed word, context only adds suggestions
		// or reranks unknown typos.
		if !apply {
			let mut added = false;
			if is_known {
				// Short words are offered as context suggestions like any other
				// length; the explicit auto-promotion path above keeps its
				// long-word guard and the calibrated path decides application.
				for candidate in self.context_candidates(&lower, context, true) {
					if (
						list
						. iter()
						. any(|existing| existing.text.eq_ignore_ascii_case(&candidate.text))
					) {
						continue;
					}
					list.push(candidate);
					added = true;
				}
			}
			if added {
				if context_active {
					sort_candidates_by_belief(&mut list);
				} else {
					sort_candidates(&mut list);
				}
				list.truncate(MAX_RESULTS);
			}
		}
		#[allow(unused_mut)]
		let mut suggestion = Suggestion {
			candidates: list,
			apply,
		};
		#[cfg(feature = "calibration_apply")]
		{
			let language = self.context_language.map(|language| language.id);
			let supported = (
				context.rerank_apply
				&& matches!(language, Some("en" | "en-US" | "fr" | "es" | "it"))
			);
			if supported && !personal_exact {
				let decision = self.calibration_rows(
					typed,
					context,
					&suggestion.candidates,
					suggestion.apply,
					None,
				);
				if let Some(apply) = (
					self
					. calibration_apply(
						&lower,
						context,
						&decision,
						&mut suggestion.candidates,
					)
				) {
					// For supported languages the calibrated model is the primary
					// decision: it may apply where the heuristic kept and keep where
					// the heuristic applied.
					suggestion.apply = apply;
				}
			}
		}
		suggestion
	}

	/// Candidates for a single typed letter: one-letter words first (including
	/// accented variants and real words among the neighbours), then the
	/// neighbouring keys themselves.
	fn single_letter_suggestions(&self, typed: &str) -> Suggestion {
		let Some(letter) = typed.chars().next() else {
			return Suggestion::empty();
		};
		let folded = fold(&letter.to_string());
		if folded.chars().count() != 1 {
			return Suggestion::empty();
		}
		let Some(base) = folded.chars().next() else {
			return Suggestion::empty();
		};
		if !base.is_ascii_alphabetic() {
			return Suggestion::empty();
		}

		let typed_index = char_index(base as u8);
		let mut neighbours: Vec<(char, f32)> = Vec::new();
		for (index, byte) in (b'a'..=b'z').enumerate() {
			let neighbour = byte as char;
			if neighbour == base {
				continue;
			}
			let cost = self.costs[typed_index][index];
			if cost > 0.0 && cost <= TWO_KEY_COST {
				neighbours.push((neighbour, cost));
			}
		}
		neighbours.sort_by(|a, b| {
			a.1
			. partial_cmp(&b.1)
			. unwrap_or(std::cmp::Ordering::Equal)
			. then_with(|| a.0.cmp(&b.0))
		});
		if neighbours.is_empty() {
			// Defensive: keep at least the closest other letter.
			let mut closest = None;
			for (index, byte) in (b'a'..=b'z').enumerate() {
				let neighbour = byte as char;
				if neighbour == base {
					continue;
				}
				let cost = self.costs[typed_index][index];
				if closest.is_none_or(|(_, best)| cost < best) {
					closest = Some((neighbour, cost));
				}
			}
			if let Some(entry) = closest {
				neighbours.push(entry);
			}
		}

		let mut allowed: HashSet<char> = HashSet::new();
		allowed.insert(base);
		for (neighbour, _) in &neighbours {
			allowed.insert(*neighbour);
		}

		let mut by_base: HashMap<char, HashMap<String, f32>> = HashMap::new();
		for word in self.words_of_units_len(1) {
			let Some(word_base) = word.folded.chars().next() else {
				continue;
			};
			if !allowed.contains(&word_base) {
				continue;
			}
			let entry = by_base.entry(word_base).or_default();
			if entry.get(word.text).is_none_or(|freq| *freq < word.log_freq) {
				entry.insert(word.text.to_string(), word.log_freq);
			}
		}

		let mut list: Vec<Candidate> = Vec::new();
		let mut added: HashSet<String> = HashSet::new();
		for allowed_base in &allowed {
			let Some(entries) = by_base.get(allowed_base) else {
				continue;
			};
			let base_text = allowed_base.to_string();
			for (text, log_freq) in entries {
				if text == &base_text || text.as_str() == typed {
					continue;
				}
				if !added.insert(text.clone()) {
					continue;
				}
				list.push(Candidate::normal(
					text.clone(),
					*log_freq * AGGRESSIVE_WEIGHT,
					1,
					0.0,
					1,
					0.0,
				));
			}
		}
		// The typed letter itself as a word (`a` when typing `à`).
		let typed_base_text = base.to_string();
		if typed_base_text != typed && !added.contains(&typed_base_text) {
			if let Some(log_freq) = (
				by_base
				. get(&base)
				. and_then(|entries| entries.get(&typed_base_text))
			) {
				added.insert(typed_base_text.clone());
				list.push(Candidate::normal(
					typed_base_text,
					*log_freq * AGGRESSIVE_WEIGHT,
					1,
					0.0,
					1,
					0.0,
				));
			}
		}
		list.sort_by(|a, b| {
			b.score
			. partial_cmp(&a.score)
			. unwrap_or(std::cmp::Ordering::Equal)
			. then_with(|| a.text.cmp(&b.text))
		});

		// Keep the raw neighbour letters even when a word with the same base
		// already exists (`I` and `i` are both useful for a mistyped `k`).
		for (neighbour, cost) in neighbours {
			let text = neighbour.to_string();
			if added.insert(text.clone()) {
				list.push(Candidate::normal(
					text,
					0.0,
					2,
					cost,
					1,
					cost,
				));
			}
		}
		list.truncate(MAX_RESULTS);
		Suggestion {
			candidates: list,
			apply: false,
		}
	}
}

/// Physical QWERTY column of a layout letter. Korean ids are `ko_q`, so the
/// last character still identifies the original key.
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

/// Pairwise substitution costs for one layout.
fn cost_table(letters: &[layout::Letter]) -> CostTable {
	let mut positions: [Option<(f32, f32)>; 26] = [None; 26];
	for (index, letter) in letters.iter().enumerate() {
		if let Some(c) = letter.id.chars().next() {
			positions[(c as u8 - b'a') as usize] =
				Some((index as f32, letter.row as f32 * 0.55));
		}
	}

	let mut table = [[1.5f32; UNIT_COUNT]; UNIT_COUNT];
	table[OTHER][OTHER] = 0.0;
	for (a, row) in table.iter_mut().enumerate().take(26) {
		for (b, slot) in row.iter_mut().enumerate().take(26) {
			if let (Some((x1, y1)), Some((x2, y2))) = (positions[a], positions[b]) {
				let dx = x1 - x2;
				let dy = y1 - y2;
				*slot = (dx * dx + dy * dy).sqrt().min(2.6);
			}
		}
	}
	table
}

/// Jamo substitution costs from the physical Sebeolsik key positions. Jamo on
/// the same key (base and shift variant) cost nothing, so `ㅅ`/`ㅆ` and the
/// other pairs compete purely on dictionary frequency.
fn jamo_cost_table(keys: &[JamoKey]) -> CostTable {
	let mut table = [[1.5f32; UNIT_COUNT]; UNIT_COUNT];
	for (code, row) in table.iter_mut().enumerate() {
		row[code] = 0.0;
	}
	for a in keys {
		for b in keys {
			let dx = a.x - b.x;
			let dy = a.y - b.y;
			table[a.code][b.code] = (dx * dx + dy * dy).sqrt().min(2.6);
		}
	}
	table
}

const FRENCH_CLITICS: &[(&str, f32)] = &[
	("jusqu", 0.4),
	("lorsqu", 0.4),
	("puisqu", 0.4),
	("presqu", 0.4),
	("qu", 0.7),
	("j", 0.6),
	("t", 0.6),
	("l", 0.6),
	("d", 0.6),
	("n", 0.6),
	("s", 0.6),
	("m", 0.6),
	("c", 0.6),
	("y", 0.6),
];

/// Italian elisions that are safe to restore from an apostrophe-less form.
/// Longer prefixes come first so `dell` wins over `d`, `quest` over `qu`, etc.
const ITALIAN_CLITICS: &[(&str, f32)] = &[
	("dell", 0.35),
	("all", 0.35),
	("nell", 0.35),
	("sull", 0.35),
	("dall", 0.35),
	("coll", 0.35),
	("quest", 0.4),
	("quell", 0.4),
	("nessun", 0.4),
	("grand", 0.45),
	("sant", 0.45),
	("mezz", 0.45),
	("tutt", 0.4),
	("anch", 0.4),
	("dov", 0.4),
	("com", 0.4),
	("cos", 0.4),
	("un", 0.45),
	("l", 0.5),
	("d", 0.55),
	("c", 0.55),
	("v", 0.55),
	("n", 0.55),
	("m", 0.55),
	("t", 0.55),
	("s", 0.55),
];

/// Feminine vowel-initial words that take `un'`. Italian `un` is also the
/// masculine article, so this cannot be a general rule without gender data.
const ITALIAN_UN_ELISIONS: &[&str] = &[
	"abitazione",
	"acqua",
	"agenzia",
	"amica",
	"amiche",
	"area",
	"arte",
	"attività",
	"automobile",
	"autostrada",
	"azione",
	"azienda",
	"edizione",
	"emozione",
	"energia",
	"emergenza",
	"epoca",
	"esperienza",
	"estate",
	"età",
	"idea",
	"idee",
	"immagine",
	"inchiesta",
	"indagine",
	"iniziativa",
	"intervista",
	"isola",
	"occasione",
	"offerta",
	"ombra",
	"onda",
	"opera",
	"opinione",
	"ora",
	"ore",
	"origine",
	"unità",
	"università",
	"unione",
];

fn starts_with_vowel(s: &str) -> bool {
	matches!(
		s.chars().next(),
		Some(
			| 'a' | 'à' | 'â' | 'ä' | 'á'
			| 'e' | 'é' | 'è' | 'ê' | 'ë'
			| 'i' | 'î' | 'ï' | 'í' | 'ì'
			| 'o' | 'ô' | 'ö' | 'ó' | 'ò'
			| 'u' | 'ù' | 'û' | 'ü' | 'ú'
			| 'y'
			| 'œ' | 'æ'
		)
	)
}

fn starts_with_vowel_or_h(s: &str) -> bool {
	starts_with_vowel(s) || s.starts_with('h')
}

fn is_infinitive(text: &str) -> bool {
	text.ends_with("er") || text.ends_with("ir") || text.ends_with("re") || text.ends_with("oir")
}

/// Whether `clitic` can elide before `word`. Pronouns and `ce` need a verb;
/// `de` takes nouns, adverbs or infinitives; `l'` is broad.
fn french_elision_allowed(clitic: &str, word: &dictionary::Word) -> bool {
	let text = word.text;
	let vowel = if clitic == "qu" {
		starts_with_vowel(text)
	} else {
		starts_with_vowel_or_h(text)
	};
	if !vowel {
		return false;
	}
	// A few elisions leave a single-letter word: `j'y`, `d'y`, `n'y`, `n'a`,
	// `l'a`, `m'a`, `t'a`, `s'y`, `y'a`, `qu'a`.
	if text.chars().count() == 1 && clitic.len() <= 2 {
		return matches!(
			(clitic, text),
			("j" | "m" | "n" | "t", "y")
			| ("m" | "n" | "t", "a")
			| ("l", "a")
			| ("d", "y")
			| ("s", "y")
			| ("y", "a")
			| ("qu", "a")
		);
	}
	match clitic {
		"j" | "t" | "m" | "n" => {
			(word.flags & dictionary::VERB != 0 || matches!(text, "en" | "y"))
			&& !(clitic == "t" && text == "est")
		}
		"s" => {
			word.flags & dictionary::VERB != 0
			|| matches!(text, "il" | "ils" | "on" | "y" | "en")
		}
		"c" => {
			matches!(text, "est" | "était" | "étaient" | "eût" | "en")
			|| text.starts_with("est-")
		}
		"d" => {
			word.flags & (dictionary::NOUN | dictionary::ADV) != 0
			|| (word.flags & dictionary::VERB != 0 && is_infinitive(text))
			|| matches!(text, "un" | "une")
			|| matches!(
				text,
				"où" | "ici" | "ailleurs" | "abord" | "après" | "avant" | "ores"
			)
		}
		"l" => {
			word.flags & (dictionary::NOUN | dictionary::VERB | dictionary::ADJ) != 0
			|| text == "on"
		}
		"y" => text == "a",
		_ => true,
	}
}

fn elision_allowed(
	clitic: &str,
	word: &dictionary::Word,
	style: ElisionStyle,
) -> bool {
	match style {
		ElisionStyle::French => french_elision_allowed(clitic, word),
		ElisionStyle::Italian => italian_elision_allowed(clitic, word),
	}
}

fn italian_elision_allowed(clitic: &str, word: &dictionary::Word) -> bool {
	let text = word.text;
	if !starts_with_vowel_or_h(text) {
		return false;
	}
	let length = text.chars().count();
	match clitic {
		// Articles, prepositions and determiners that elide before a vowel.
		"l" | "d" | "dell" | "all" | "nell" | "sull" | "dall" | "coll" | "quest"
		| "quell" | "nessun" | "grand" | "sant" => length >= 2,
		"dov" | "com" | "cos" => text == "e" || text == "è" || length >= 2,
		"anch" => length >= 2,
		"tutt" => length >= 3,
		"mezz" => matches!(text, "ora" | "ore"),
		// `un` is also the masculine article, so use a curated feminine list.
		"un" => ITALIAN_UN_ELISIONS.contains(&text),
		// Pronoun clitics: only the common verb forms, never ordinary words
		// such as `sale` or `sono`.
		"c" | "v" | "n" => matches!(
			text,
			| "e" | "è" | "era" | "erano" | "ha" | "hai" | "hanno" | "ho"
		),
		"m" | "t" => matches!(
			text,
			| "e" | "è" | "era" | "erano" | "ha" | "hai" | "hanno" | "ho"
			| "ama" | "amo" | "ami" | "amano"
		),
		"s" => matches!(text, "e" | "è" | "era" | "erano"),
		_ => false,
	}
}

fn clitics_for(style: ElisionStyle) -> &'static [(&'static str, f32)] {
	match style {
		ElisionStyle::French => FRENCH_CLITICS,
		ElisionStyle::Italian => ITALIAN_CLITICS,
	}
}

fn shortest_remainder(style: ElisionStyle, clitic: &str) -> usize {
	let short_italian = (
		style == ElisionStyle::Italian
		&& matches!(clitic, "c" | "v" | "n" | "m" | "t" | "s")
	);
	let short_french = (
		style == ElisionStyle::French
		&& matches!(clitic, "j" | "n" | "d" | "l" | "m" | "t" | "s" | "y" | "qu")
	);
	if short_italian || short_french || clitic.len() >= 3 {
		1
	} else {
		2
	}
}

fn insert(found: &mut HashMap<String, Candidate>, mut candidate: Candidate) {
	// The key owns the text while candidates are accumulated; the value's
	// `text` is restored by `into_candidate_list`. This keeps insertion free
	// of a String clone for every matched word.
	let text = std::mem::take(&mut candidate.text);
	match found.entry(text) {
		Entry::Occupied(mut entry) => {
			let existing = entry.get();
			let keep_existing = (
				existing.tier < candidate.tier
				|| (
					existing.tier == candidate.tier
					&& (
						existing.score > candidate.score
						|| (
							existing.score == candidate.score
							&& (!existing.generated || candidate.generated)
						)
					)
				)
			);
			if !keep_existing {
				entry.insert(candidate);
			}
		}
		Entry::Vacant(entry) => {
			entry.insert(candidate);
		}
	}
}

/// Restore the text that [`insert`] moved into the map key.
fn into_candidate_list(found: HashMap<String, Candidate>) -> Vec<Candidate> {
	found
	. into_iter()
	. map(|(text, mut candidate)| {
		candidate.text = text;
		candidate
	})
	. collect()
}

/// How many candidates per tier the accumulator needs to keep for the final
/// sort. The result list is at most 18; the margin absorbs later filters that
/// remove known words or low-confidence entries.
const ACCUMULATION_KEEP: usize = 24;
/// First checkpoint after this many accumulated candidates. The interval then
/// doubles so refresh scans stay linear in the number of matches.
const ACCUMULATION_REFRESH: usize = 32;
const TIER_SLOTS: usize = 5;

/// Per-tier score floors used to skip dictionary words that cannot enter the
/// kept set. Floors only rise as more candidates arrive, so a stale floor is
/// still safe (it may scan more, never skip a winner).
///
/// Used by the Hangul scans (where each word has to be decomposed to jamo) and
/// by the elision scans, which walk a dictionary bucket per clitic.
#[derive(Clone, Copy)]
struct TierCaps {
	worst: [f32; TIER_SLOTS],
	full: [bool; TIER_SLOTS],
}

impl TierCaps {
	fn new() -> Self {
		TierCaps {
			worst: [f32::NEG_INFINITY; TIER_SLOTS],
			full: [false; TIER_SLOTS],
		}
	}

	fn keep(tier: usize) -> usize {
		// Only the single best generated form is ever promoted.
		if tier == 4 { 1 } else { ACCUMULATION_KEEP }
	}

	fn refresh(&mut self, found: &HashMap<String, Candidate>) {
		let mut scores: [Vec<f32>; TIER_SLOTS] = std::array::from_fn(|_| Vec::new());
		for candidate in found.values() {
			if let Some(bucket) = scores.get_mut(candidate.tier as usize) {
				bucket.push(candidate.score);
			}
		}
		for (tier, mut bucket) in scores.into_iter().enumerate() {
			let keep = Self::keep(tier);
			if bucket.len() >= keep {
				let (_, kth, _) = bucket.select_nth_unstable_by(
					keep - 1,
					|a, b| b.total_cmp(a),
				);
				self.worst[tier] = *kth;
				self.full[tier] = true;
			} else {
				self.worst[tier] = f32::NEG_INFINITY;
				self.full[tier] = false;
			}
		}
	}

	fn ready(&self, tier: u8) -> bool {
		let index = tier as usize;
		index < TIER_SLOTS && self.full[index]
	}

	fn blocks(&self, prior: f32, tier: u8) -> bool {
		self.ready(tier) && prior < self.worst[tier as usize]
	}

	fn blocks_two(&self, prior: f32, first: u8, second: u8) -> bool {
		self.ready(first)
		&& self.ready(second)
		&& prior < self.worst[first as usize].min(self.worst[second as usize])
	}

	fn blocks_three(&self, prior: f32, first: u8, second: u8, third: u8) -> bool {
		self.ready(first)
		&& self.ready(second)
		&& self.ready(third)
		&& prior < (
			self.worst[first as usize]
			. min(self.worst[second as usize])
			. min(self.worst[third as usize])
		)
	}

	fn checkpoint(
		&mut self,
		found: &HashMap<String, Candidate>,
		next_refresh: &mut usize,
		refresh_step: &mut usize,
	) {
		if found.len() >= *next_refresh {
			self.refresh(found);
			*next_refresh = found.len().saturating_add(*refresh_step);
			*refresh_step = (*refresh_step).saturating_mul(2);
		}
	}
}

impl Corrector {
	/// Candidate rows plus the current decision. The dump uses this to record
	/// training data; the model integration reuses the row builder.
	pub fn calibration_decision(
		&self,
		typed: &str,
		personal: &PersonalLexicon,
		context: &SuggestContext,
	) -> CalibrationDecision {
		let suggestion = self.suggest_with_context(typed, personal, context);
		self.calibration_rows(typed, context, &suggestion.candidates, suggestion.apply, None)
	}

	/// Same rows as [`Self::calibration_decision`], built from a suggestion that
	/// was already produced for the same typed token and context.
	pub fn calibration_decision_from(
		&self,
		typed: &str,
		context: &SuggestContext,
		suggestion: &Suggestion,
	) -> CalibrationDecision {
		self.calibration_rows(typed, context, &suggestion.candidates, suggestion.apply, None)
	}

	fn calibration_rows(
		&self,
		typed: &str,
		context: &SuggestContext,
		candidates: &[Candidate],
		apply: bool,
		candidate_limit: Option<usize>,
	) -> CalibrationDecision {
		let lower = typed.to_lowercase();
		let typed_word = self.exact(&lower);
		let typed_known = self.is_known(&lower);
		let typed_log_freq = typed_word.map(|word| word.log_freq).unwrap_or(0.0);
		let keys = if context.rerank_apply {
			self.context_keys(context)
		} else {
			None
		};
		let typed_context_log = keys
		. as_ref()
		. map(|keys| self.context_log_probability(keys, &lower))
		.unwrap_or(CONTEXT_FLOOR);
		let typed_listed = keys
		. as_ref()
		. is_some_and(|keys| self.context_has_evidence(keys, &lower));
		let row_candidate_count = candidate_limit
		. map(|limit| limit.min(candidates.len()))
		. unwrap_or(candidates.len());
		let mut rows = Vec::with_capacity(row_candidate_count + 1);
		for candidate in &candidates[..row_candidate_count] {
			let candidate_log = (
				keys
				. as_ref()
				. map(|keys| self.context_log_probability(keys, &candidate.text))
				. unwrap_or(CONTEXT_FLOOR)
			);
			let candidate_listed = (
				keys
				. as_ref()
				. is_some_and(|keys| self.context_has_evidence(keys, &candidate.text))
			);
			rows.push(CalibrationRow {
				candidate: candidate.text.clone(),
				candidate_len: candidate.text.chars().count() as u32,
				typed_len: lower.chars().count() as u32,
				is_keep: false,
				score: candidate.score,
				prior: candidate.prior,
				cost: candidate.cost,
				span: candidate.span,
				max_step: candidate.max_step,
				tier: candidate.tier,
				context_log: candidate_log,
				typed_context_log,
				typed_listed,
				candidate_listed,
				typed_known,
				typed_log_freq,
				personal: candidate.personal,
				generated: candidate.generated,
				context_only: candidate.context_only,
				belief: candidate.apply_belief(),
				context_bonus: candidate.context_bonus,
				accent_only: accent_only(&candidate.text, &lower),
				adds_accent: adds_accent(&candidate.text, &lower),
			});
		}
		rows.push(CalibrationRow {
			candidate: lower.clone(),
			candidate_len: lower.chars().count() as u32,
			typed_len: lower.chars().count() as u32,
			is_keep: true,
			score: typed_log_freq * AGGRESSIVE_WEIGHT,
			prior: typed_log_freq * AGGRESSIVE_WEIGHT,
			cost: 0.0,
			span: lower.chars().count() as u32,
			max_step: 0.0,
			tier: 0,
			context_log: typed_context_log,
			typed_context_log,
			typed_listed,
			candidate_listed: typed_listed,
			typed_known,
			typed_log_freq,
			personal: false,
			generated: false,
			context_only: false,
			belief: typed_log_freq * AGGRESSIVE_WEIGHT,
			context_bonus: 0.0,
			accent_only: false,
			adds_accent: false,
		});
		let top_score = (
			candidates
			. first()
			. map(|candidate| candidate.score)
			. unwrap_or(f32::NEG_INFINITY)
		);
		let second_score = (
			candidates
			. get(1)
			. map(|candidate| candidate.score)
			. unwrap_or(f32::NEG_INFINITY)
		);
		let context_active = (
			candidates
			. iter()
			. any(|candidate| candidate.context_bonus != 0.0)
		);
		let top_belief = (
			candidates
			. first()
			. map(|candidate| candidate.apply_belief())
			. unwrap_or(f32::NEG_INFINITY)
		);
		let second_belief = (
			candidates
			. get(1)
			. map(|candidate| candidate.apply_belief())
			. unwrap_or(f32::NEG_INFINITY)
		);
		CalibrationDecision {
			rows,
			apply,
			candidate_count: candidates.len() + 1,
			top_score,
			second_score,
			context_active,
			top_belief,
			second_belief,
		}
	}

	/// Dev-only: production context log probability for one word.
	#[cfg(feature = "calibration")]
	pub fn context_log(&self, context: &SuggestContext, word: &str) -> f32 {
		self
		. context_keys(context)
		. map(|keys| self.context_log_probability(&keys, word))
		. unwrap_or(CONTEXT_FLOOR)
	}

	/// Dev-only: whether the context model lists the word.
	#[cfg(feature = "calibration")]
	pub fn context_listed(&self, context: &SuggestContext, word: &str) -> bool {
		self
		. context_keys(context)
		. is_some_and(|keys| self.context_has_evidence(&keys, word))
	}
}

#[cfg(feature = "calibration_apply")]
use crate::calibration_model;

#[cfg(feature = "calibration_apply")]
const _: () = assert!(
	calibration_model::KEEP_FEATURES == 2 * calibration_model::FEATURES,
	"keep classifier must see the keep and candidate feature blocks"
);

#[cfg(feature = "calibration_apply")]
fn calibration_boundary(context: &SuggestContext) -> &'static str {
	if context.sentence_start {
		return "start";
	}
	match context.previous.last().map(String::as_str) {
		Some(",") => ",",
		Some(";") => ";",
		Some(":") => ":",
		Some("¿") => "¿",
		Some("¡") => "¡",
		_ => "space",
	}
}

#[cfg(feature = "calibration_apply")]
fn calibration_finite(value: f32) -> f32 {
	if value.is_finite() { value } else { -50.0 }
}

#[cfg(feature = "calibration_apply")]
fn calibration_features(
	row: &CalibrationRow,
	decision: &CalibrationDecision,
	language: &str,
	boundary: &str,
	question: bool,
) -> [f32; calibration_model::FEATURES] {
	let typed_prior = row.typed_log_freq * AGGRESSIVE_WEIGHT;
	let prior_diff = if row.is_keep { 0.0 } else { row.prior - typed_prior };
	let rate = row.cost / row.span.max(1) as f32;
	let typed_belief = typed_prior;
	let belief = row.belief;
	let belief_diff = if row.is_keep { 0.0 } else { belief - typed_belief };
	let context_ratio = if row.is_keep {
		0.0
	} else {
		row.context_log - row.typed_context_log
	};
	let accent_only_value = row.accent_only as u8 as f32;
	let insertion_candidate = (
		row.typed_known
		&& row.tier == 2
		&& row.candidate_len == row.typed_len + 1
		&& (row.cost - INSERTION_COST).abs() <= 0.01
		&& row.typed_log_freq * AGGRESSIVE_WEIGHT < tuning().common_word_score
	);
	let deletion_candidate = (
		row.typed_known
		&& row.tier == 2
		&& row.candidate_len + 1 == row.typed_len
		&& (row.cost - INSERTION_COST).abs() <= 0.01
	);
	let context_active = decision.context_active as u8 as f32;
	let top_belief = calibration_finite(decision.top_belief);
	let second_belief = calibration_finite(decision.second_belief);
	let belief_gap = top_belief - second_belief;
	let top_score = calibration_finite(decision.top_score);
	let second_score = calibration_finite(decision.second_score);
	let language = [
		language == "en",
		language == "en-US",
		language == "fr",
		language == "es",
		language == "it",
	];
	let boundary = [
		boundary == "start",
		boundary == "space",
		boundary == ",",
		boundary == ";",
		boundary == ":",
		boundary == "¿",
		boundary == "¡",
	];
	[
		row.is_keep as u8 as f32,
		row.typed_known as u8 as f32,
		row.typed_log_freq,
		typed_prior,
		row.prior,
		prior_diff,
		row.score,
		row.cost,
		rate,
		row.span as f32,
		row.max_step,
		row.tier as f32,
		row.context_log,
		row.typed_context_log,
		context_ratio,
		row.typed_listed as u8 as f32,
		row.candidate_listed as u8 as f32,
		decision.candidate_count as f32,
		top_score,
		second_score,
		top_score - second_score,
		row.candidate_len as f32,
		row.typed_len as f32,
		row.candidate_len as f32 - row.typed_len as f32,
		question as u8 as f32,
		row.personal as u8 as f32,
		row.generated as u8 as f32,
		row.context_only as u8 as f32,
		belief,
		belief_diff,
		row.context_bonus,
		context_active,
		top_belief,
		second_belief,
		belief_gap,
		accent_only_value,
		row.adds_accent as u8 as f32,
		decision.apply as u8 as f32,
		accent_only_value * context_ratio,
		insertion_candidate as u8 as f32,
		insertion_candidate as u8 as f32 * context_ratio,
		deletion_candidate as u8 as f32,
		deletion_candidate as u8 as f32 * context_ratio,
		row.typed_known as u8 as f32 * context_ratio,
		language[0] as u8 as f32,
		language[1] as u8 as f32,
		language[2] as u8 as f32,
		language[3] as u8 as f32,
		language[4] as u8 as f32,
		boundary[0] as u8 as f32,
		boundary[1] as u8 as f32,
		boundary[2] as u8 as f32,
		boundary[3] as u8 as f32,
		boundary[4] as u8 as f32,
		boundary[5] as u8 as f32,
		boundary[6] as u8 as f32,
	]
}

#[cfg(feature = "calibration_apply")]
fn calibration_keep_probability(
	keep: &[f32; calibration_model::FEATURES],
	top: &[f32; calibration_model::FEATURES],
) -> f32 {
	let mut score = calibration_model::KEEP_INTERCEPT;
	for index in 0..calibration_model::FEATURES {
		score += (
			calibration_model::KEEP_WEIGHTS[index]
			* (keep[index] - calibration_model::KEEP_MEAN[index])
			/ calibration_model::KEEP_SCALE[index]
		);
	}
	for index in 0..calibration_model::FEATURES {
		score += (
			calibration_model::KEEP_WEIGHTS[calibration_model::FEATURES + index]
			* (top[index] - calibration_model::KEEP_MEAN[calibration_model::FEATURES + index])
			/ calibration_model::KEEP_SCALE[calibration_model::FEATURES + index]
		);
	}
	1.0 / (1.0 + (-score).exp())
}

#[cfg(feature = "calibration_apply")]
fn calibration_suppress_probability(
	keep: &[f32; calibration_model::FEATURES],
	top: &[f32; calibration_model::FEATURES],
	extras: &[f32; 7],
) -> f32 {
	let mut score = calibration_model::SUPPRESS_INTERCEPT;
	for index in 0..calibration_model::SUPPRESS_FEATURES {
		let value = if index < calibration_model::FEATURES {
			keep[index]
		} else if index < calibration_model::KEEP_FEATURES {
			top[index - calibration_model::FEATURES]
		} else {
			extras[index - calibration_model::KEEP_FEATURES]
		};
		score += (
			calibration_model::SUPPRESS_WEIGHTS[index]
			* (value - calibration_model::SUPPRESS_MEAN[index])
			/ calibration_model::SUPPRESS_SCALE[index]
		);
	}
	1.0 / (1.0 + (-score).exp())
}

#[cfg(feature = "calibration_apply")]
fn calibration_candidate_score(features: &[f32; calibration_model::FEATURES]) -> f32 {
	let mut score = 0.0;
	for index in 0..calibration_model::FEATURES {
		score += (
			calibration_model::RANKER_WEIGHTS[index]
			* (features[index] - calibration_model::RANKER_MEAN[index])
			/ calibration_model::RANKER_SCALE[index]
		);
	}
	score
}

#[cfg(feature = "calibration_apply")]
fn calibration_softmax(scores: &[f32]) -> Vec<f32> {
	let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
	let exponentials: Vec<f32> = scores.iter().map(|score| (score - max).exp()).collect();
	let total: f32 = exponentials.iter().sum();
	exponentials.into_iter().map(|value| value / total).collect()
}

#[cfg(feature = "calibration_apply")]
fn calibration_candidate_order(probabilities: &[f32]) -> Vec<usize> {
	let mut order: Vec<usize> = (0..probabilities.len()).collect();
	order.sort_by(|&left, &right| {
		probabilities[right]
		. total_cmp(&probabilities[left])
		. then(left.cmp(&right))
	});
	order
}

/// Thresholds for the dev-only integrated model. The compiled constants are
/// the default; the environment overrides let a sweep vary them without a
/// rebuild. This stays behind the non-default `calibration_apply` feature.
#[cfg(feature = "calibration_apply")]
struct CalibrationThresholds {
	keep_threshold: f32,
	keep_override: Option<f32>,
	candidate: f32,
	candidate_override: Option<f32>,
	accent_keep_max: f32,
	insertion_keep_max: f32,
	deletion_keep_max: f32,
	production_suppress: f32,
	production_suppress_override: Option<f32>,
	suppress_keep_min: f32,
	suppress_keep_min_override: Option<f32>,
	suppress_top_prob_max: f32,
	suppress_top_prob_max_override: Option<f32>,
	suppress_threshold: f32,
	suppress_override: Option<f32>,
	rerank_margin: f32,
	rerank_margin_override: Option<f32>,
	rerank_top_prob_max: f32,
	rerank_top_prob_max_override: Option<f32>,
	rerank_min_prob_override: Option<f32>,
}

#[cfg(feature = "calibration_apply")]
fn keep_override() -> Option<f32> {
	std::env::var("T1_KEEP_THRESHOLD")
	. ok()
	. and_then(|value| value.parse().ok())
}

#[cfg(feature = "calibration_apply")]
fn calibration_thresholds() -> &'static CalibrationThresholds {
	static THRESHOLDS: std::sync::OnceLock<CalibrationThresholds> = std::sync::OnceLock::new();
	THRESHOLDS.get_or_init(|| CalibrationThresholds {
		keep_threshold: keep_override().unwrap_or(calibration_model::KEEP_THRESHOLD),
		keep_override: keep_override(),
		candidate: calibration_model::CANDIDATE_THRESHOLD,
		candidate_override: (
			std::env::var("T1_CANDIDATE_THRESHOLD")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		accent_keep_max: (
			std::env::var("T1_ACCENT_KEEP_MAX")
			. ok()
			. and_then(|value| value.parse().ok())
			. unwrap_or(ACCENT_KEEP_MAX)
		),
		insertion_keep_max: (
			std::env::var("T1_INSERTION_KEEP_MAX")
			. ok()
			. and_then(|value| value.parse().ok())
			. unwrap_or(INSERTION_KEEP_MAX)
		),
		deletion_keep_max: (
			std::env::var("T1_DELETION_KEEP_MAX")
			. ok()
			. and_then(|value| value.parse().ok())
			. unwrap_or(DELETION_KEEP_MAX)
		),
		production_suppress: PRODUCTION_SUPPRESS_THRESHOLD,
		production_suppress_override: (
			std::env::var("T1_PRODUCTION_SUPPRESS_THRESHOLD")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		suppress_keep_min: PRODUCTION_SUPPRESS_KEEP_MIN,
		suppress_keep_min_override: (
			std::env::var("T1_SUPPRESS_KEEP_MIN")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		suppress_top_prob_max: PRODUCTION_SUPPRESS_TOP_PROB_MAX,
		suppress_top_prob_max_override: (
			std::env::var("T1_SUPPRESS_TOP_PROB_MAX")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		suppress_threshold: calibration_model::SUPPRESS_THRESHOLD,
		suppress_override: (
			std::env::var("T1_SUPPRESS_THRESHOLD")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		rerank_margin: calibration_model::PRODUCTION_RERANK_MARGIN,
		rerank_margin_override: (
			std::env::var("T1_RERANK_MARGIN")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		rerank_top_prob_max: calibration_model::PRODUCTION_RERANK_TOP_PROB_MAX,
		rerank_top_prob_max_override: (
			std::env::var("T1_RERANK_TOP_PROB_MAX")
			. ok()
			. and_then(|value| value.parse().ok())
		),
		rerank_min_prob_override: (
			std::env::var("T1_RERANK_MIN_PROB")
			. ok()
			. and_then(|value| value.parse().ok())
		),
	})
}

/// The base keep threshold for a language. An explicit `T1_KEEP_THRESHOLD`
/// wins for every language; otherwise the trained per-language value applies.
#[cfg(feature = "calibration_apply")]
fn production_suppress_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.production_suppress_override {
		return value;
	}
	calibration_model::PRODUCTION_KNOWN_SUPPRESS_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(thresholds.production_suppress)
}

#[cfg(feature = "calibration_apply")]
fn suppress_keep_min_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.suppress_keep_min_override {
		return value;
	}
	calibration_model::PRODUCTION_KEEP_MIN_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(thresholds.suppress_keep_min)
}

#[cfg(feature = "calibration_apply")]
fn suppress_top_prob_max_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.suppress_top_prob_max_override {
		return value;
	}
	calibration_model::PRODUCTION_TOP_PROB_MAX_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(thresholds.suppress_top_prob_max)
}

#[cfg(feature = "calibration_apply")]
fn suppress_threshold_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.suppress_override {
		return value;
	}
	calibration_model::SUPPRESS_THRESHOLD_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(thresholds.suppress_threshold)
}

#[cfg(feature = "calibration_apply")]
fn rerank_margin() -> f32 {
	let thresholds = calibration_thresholds();
	thresholds
	. rerank_margin_override
	. unwrap_or(thresholds.rerank_margin)
}

#[cfg(feature = "calibration_apply")]
fn rerank_top_prob_max() -> f32 {
	let thresholds = calibration_thresholds();
	thresholds
	. rerank_top_prob_max_override
	. unwrap_or(thresholds.rerank_top_prob_max)
}

#[cfg(feature = "calibration_apply")]
fn production_rerank_min_prob_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.rerank_min_prob_override {
		return value;
	}
	calibration_model::PRODUCTION_RERANK_MIN_PROB_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(0.0)
}


#[cfg(feature = "calibration_apply")]
fn candidate_threshold_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.candidate_override {
		return value;
	}
	calibration_model::CANDIDATE_THRESHOLD_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(thresholds.candidate)
}

#[cfg(feature = "calibration_apply")]
fn keep_threshold_for(language: &str) -> f32 {
	let thresholds = calibration_thresholds();
	if let Some(value) = thresholds.keep_override {
		return value;
	}
	calibration_model::KEEP_THRESHOLD_BY_LANGUAGE
	. iter()
	. find(|(id, _)| *id == language)
	. map(|(_, value)| *value)
	. unwrap_or(thresholds.keep_threshold)
}

#[cfg(feature = "calibration_apply")]
impl Corrector {
	/// Validate the candidate the calibration model wants to apply (either a
	/// rescued candidate or a ranker-preferred production candidate). The
	/// accent, contraction, known-word promotion and length-change guards are
	/// shared so both paths enforce the same safety rules.
	fn chosen_candidate_allowed(
		&self,
		lower: &str,
		context: &SuggestContext,
		list: &[Candidate],
		chosen: &CalibrationRow,
		keep: &CalibrationRow,
		keep_probability: f32,
		accent_top: bool,
		insertion_top: bool,
		deletion_candidate: bool,
		deletion_top: bool,
		thresholds: &CalibrationThresholds,
		best_not_top: bool,
	) -> bool {
		if chosen.tier >= 3 || chosen.personal || chosen.generated || chosen.context_only {
			// Last-resort, personal, generated and context-only candidates are
			// suggestions, never automatic replacements.
			return false;
		}
		if (accent_top || insertion_top || deletion_candidate) && best_not_top {
			// The accent/insertion/deletion rescue thresholds only apply to the
			// production top candidate.
			return false;
		}
		if deletion_candidate && !deletion_top {
			// Deleting a letter from a common valid word is never automatic.
			return false;
		}
		let is_known = self.is_known(lower);
		// Accent-only variants of a word that is already valid cannot normally
		// be separated by a word prior: the more frequent unaccented form wins.
		// Inside a question or exclamation the `?`/`?` row is a strong signal for
		// interrogative forms (`que`/`qu?`, `como`/`c?mo`); otherwise only a rare
		// typed word may take the accent rescue.
		if is_known && accent_only(&chosen.candidate, lower) {
			let candidate_rate = chosen.cost / chosen.span.max(1) as f32;
			let question_support = (
				adds_accent(&chosen.candidate, lower)
				&& context.question
				&& !self.near_contraction_key(lower)
				&& chosen.candidate_listed
				&& (
					chosen.context_log - chosen.typed_context_log
					>= tuning().accent_question_margin
				)
				&& chosen.tier < 3
				&& candidate_rate <= tuning().max_apply_rate
				&& chosen.max_step <= tuning().max_apply_step
			);
			let typed_score = keep.typed_log_freq * AGGRESSIVE_WEIGHT;
			let rescue_support = (
				adds_accent(&chosen.candidate, lower)
				&& typed_score < ACCENT_RARE_SCORE
				&& keep_probability < thresholds.accent_keep_max
				&& !chosen.typed_listed
				&& !self.near_contraction_key(lower)
				&& chosen.tier < 3
				&& candidate_rate <= tuning().max_apply_rate
				&& chosen.max_step <= tuning().max_apply_step
			);
			if !(question_support || rescue_support) {
				return false;
			}
		}
		// Never apply the bare form of a contraction that is also on offer:
		// `were` must not replace `ewve` when `we're` is the contraction.
		let chosen_bare = chosen.candidate.to_lowercase();
		let contraction_form = list.iter().any(|candidate| {
			candidate.text.contains('\'')
			&& candidate.text.replace('\'', "").eq_ignore_ascii_case(&chosen_bare)
		});
		if contraction_form {
			return false;
		}
		let contraction_surfaces = self.contraction_surfaces();
		let chosen_is_contraction = contraction_surfaces.contains(&chosen_bare);
		if is_known && !chosen_is_contraction && self.near_contraction_key(lower) {
			// A valid word one key away from a contraction stays as typed when the
			// chosen candidate is not that contraction.
			return false;
		}
		let contractions: Vec<&Candidate> = list
		. iter()
		. filter(|candidate| {
			candidate.tier < 3
			&& contraction_surfaces.contains(&candidate.text.to_lowercase())
		})
		. collect();
		let close = contractions.iter().any(|candidate| {
			candidate.text != chosen.candidate
			&& chosen.score - candidate.score < CONTRACTION_APPLY_MARGIN
		});
		if !chosen_is_contraction {
			if !contractions.is_empty() && !insertion_top {
				// Any contraction on offer makes a bare-word replacement unsafe.
				return false;
			}
			if insertion_top && close {
				return false;
			}
		} else if close {
			return false;
		}
		if (
			is_known
			&& !accent_only(&chosen.candidate, lower)
			&& !insertion_top
			&& !deletion_top
		) {
			// A valid typed word is only replaced by a supported continuation:
			// the candidate is listed, the typed word is not, and the context
			// ratio clears the promotion margin. Short function words use the
			// engine's basic context-strength floor rather than the real-word
			// promotion margin because their quantised context probabilities
			// cannot reach the long-word threshold.
			let promotion_margin = if chosen.typed_len <= 3 {
				SHORT_WORD_CONTEXT_MARGIN
			} else {
				tuning().context_auto_promote_margin
			};
			let supported = (
				chosen.candidate_listed
				&& !chosen.typed_listed
				&& (
					chosen.context_log - chosen.typed_context_log
					>= promotion_margin
				)
			);
			if !supported {
				return false;
			}
		}
		true
	}

	/// Apply the two-stage calibration model to the finished candidate list.
	/// Returns `None` when the model cannot decide, otherwise `Some(apply)`.
	/// For the supported Latin languages the calibrated keep model is the
	/// primary decision: it may suppress a production apply and it may rescue a
	/// correction the heuristic withheld. The candidate ranker picks the rescued
	/// candidate and may rerank an uncertain production apply when it strongly
	/// prefers another eligible candidate.
	fn calibration_apply(
		&self,
		lower: &str,
		context: &SuggestContext,
		decision: &CalibrationDecision,
		list: &mut Vec<Candidate>,
	) -> Option<bool> {
		let language = self.context_language?.id;
		if !matches!(language, "en" | "en-US" | "fr" | "es" | "it") {
			// The model was trained on the Latin fixtures; other languages
			// keep the production decision unchanged.
			return None;
		}
		let boundary = calibration_boundary(context);
		// Repeated-letter interjections (`mmm`, `hmmm`, `zzz`) are deliberate
		// tokens, not doubled-letter typos.
		let mut letters = lower.chars();
		if let Some(first) = letters.next() {
			if lower.chars().count() >= 3 && letters.all(|letter| letter == first) {
				return Some(false);
			}
		}
		let keep = decision.rows.iter().find(|row| row.is_keep)?;
		let top = decision.rows.iter().find(|row| !row.is_keep);
		let keep_features = calibration_features(
			keep,
			decision,
			language,
			boundary,
			context.question,
		);
		let top_features = (
			top
			. map(|row| {
				calibration_features(row, decision, language, boundary, context.question)
			})
			. unwrap_or([0.0; calibration_model::FEATURES])
		);
		let keep_probability = calibration_keep_probability(&keep_features, &top_features);
		let thresholds = calibration_thresholds();
		let candidates: Vec<&CalibrationRow> = (
			decision
			. rows
			. iter()
			. filter(|row| !row.is_keep)
			. collect()
		);
		if candidates.is_empty() {
			return Some(false);
		}
		let features: Vec<[f32; calibration_model::FEATURES]> = (
			candidates
			. iter()
			. map(|row| {
				calibration_features(row, decision, language, boundary, context.question)
			})
			. collect()
		);
		let scores: Vec<f32> = (
			features
			. iter()
			. map(calibration_candidate_score)
			. collect()
		);
		let probabilities = calibration_softmax(&scores);
		let top_probability = probabilities[0];
		let second_probability = (
			probabilities[1..]
			. iter()
			. copied()
			. fold(0.0f32, f32::max)
		);
		let ranker_best_probability = (
			probabilities
			. iter()
			. copied()
			. fold(0.0f32, f32::max)
		);
		let mut longer_best_probability = 0.0f32;
		let mut shorter_best_probability = 0.0f32;
		for (index, row) in candidates.iter().enumerate() {
			let probability = probabilities[index];
			if row.candidate_len > row.typed_len {
				longer_best_probability = longer_best_probability.max(probability);
			} else if row.candidate_len < row.typed_len {
				shorter_best_probability = shorter_best_probability.max(probability);
			}
		}
		let suppress_extras = [
			top_probability,
			second_probability,
			ranker_best_probability,
			top_probability - second_probability,
			ranker_best_probability - top_probability,
			longer_best_probability,
			shorter_best_probability,
		];
		let accent_top = (
			top.is_some_and(|row| {
				row.typed_known && adds_accent(&row.candidate, lower)
			})
		);
		let insertion_top = (
			top.is_some_and(|row| {
				row.typed_known
				&& row.tier == 2
				&& row.candidate_len == row.typed_len + 1
				&& (row.cost - INSERTION_COST).abs() <= 0.01
				&& row.typed_log_freq * AGGRESSIVE_WEIGHT < tuning().common_word_score
			})
		);
		let deletion_candidate = (
			top.is_some_and(|row| {
				row.typed_known
				&& row.tier == 2
				&& row.candidate_len + 1 == row.typed_len
				&& (row.cost - INSERTION_COST).abs() <= 0.01
			})
		);
		let deletion_top = (
			deletion_candidate
			&& top.is_some_and(|row| {
				row.typed_log_freq * AGGRESSIVE_WEIGHT < DELETION_RARE_SCORE
			})
		);
		if decision.apply {
			// A question/exclamation accent added by the heuristic is a
			// deliberate grammatical correction; require stronger keep evidence
			// before suppressing it.
			let question_accent = (
				context.question
				&& top.is_some_and(|row| {
					row.typed_known && row.accent_only && row.adds_accent
				})
			);
			let production_suppress = production_suppress_for(language);
			let suppress_keep_min = suppress_keep_min_for(language);
			let suppress_top_prob_max = suppress_top_prob_max_for(language);
			let known_suppress = (
				top.is_some_and(|row| row.typed_known)
				&& keep_probability >= if question_accent {
					QUESTION_ACCENT_SUPPRESS_THRESHOLD
				} else {
					production_suppress
				}
			);

			let ranker_suppress = (
				keep_probability >= suppress_keep_min
				&& top_probability < suppress_top_prob_max
			);
			// Preserve short unknown production corrections when the ranker
			// gives the top candidate weak support; these are established
			// single-edit corrections that the suppress classifier otherwise
			// over-rejects.
			let short_unknown_low_rank = (
				top.is_some_and(|row| {
					!row.typed_known && row.typed_len <= 4 && top_probability < 0.35
				})
			);
			let raw_sp = calibration_suppress_probability(
				&keep_features,
				&top_features,
				&suppress_extras,
			);
			let classifier_suppress = !short_unknown_low_rank && raw_sp >= suppress_threshold_for(language);
			if known_suppress || ranker_suppress || classifier_suppress {
				return Some(false);
			}
			// A production apply already passed the heuristic guards. Rerank
			// uncertain applies to the highest-probability eligible candidate
			// the ranker prefers above the current top; otherwise keep the top.
			let margin = rerank_margin();
			let min_probability = production_rerank_min_prob_for(language);
			if top_probability < rerank_top_prob_max() && candidates.len() > 1 {
				let order = calibration_candidate_order(&probabilities);
				for &index in order.iter() {
					if index == 0 {
						continue;
					}
					let probability = probabilities[index];
					if probability <= top_probability {
						break;
					}
					if probability - top_probability < margin {
						break;
					}
					if probability < min_probability {
						break;
					}
					let chosen = candidates[index];
					if self.chosen_candidate_allowed(
						lower,
						context,
						list,
						chosen,
						keep,
						keep_probability,
						accent_top,
						insertion_top,
						deletion_candidate,
						deletion_top,
						thresholds,
						true,
					) {
						if let Some(position) = (
							list
							. iter()
							. position(|candidate| {
								candidate.text.eq_ignore_ascii_case(&chosen.candidate)
							})
						) {
							let candidate = list.remove(position);
							list.insert(0, candidate);
							break;
						}
					}
				}
			}
			return Some(true);
		}
		let keep_limit = if accent_top {
			thresholds.accent_keep_max
		} else if insertion_top {
			thresholds.insertion_keep_max
		} else if deletion_top {
			thresholds.deletion_keep_max
		} else {
			keep_threshold_for(language)
		};
		if keep_probability >= keep_limit {
			return Some(false);
		}
		let candidate_limit = candidate_threshold_for(language);
		let order = calibration_candidate_order(&probabilities);
		let best = order.first().copied().unwrap_or(0);
		if probabilities[best] < candidate_limit {
			return Some(false);
		}
		let chosen = candidates[best];
		if !self.chosen_candidate_allowed(
			lower,
			context,
			list,
			chosen,
			keep,
			keep_probability,
			accent_top,
			insertion_top,
			deletion_candidate,
			deletion_top,
			thresholds,
			best != 0,
		) {
			return Some(false);
		}
		if best != 0 {
			let Some(index) = (
				list
				. iter()
				. position(|candidate| candidate.text.eq_ignore_ascii_case(&chosen.candidate))
			) else {
				return Some(false);
			};
			let candidate = list.remove(index);
			list.insert(0, candidate);
		}
		Some(true)
	}
}

/// Generated conjugations stay behind attested candidates during list building
/// so they cannot change the attested filter. One best generated candidate is
/// promoted into the final strip afterwards.
fn word_tier(word: &Word, tier: u8) -> u8 {	if word.flags & dictionary::GENERATED != 0 {
		4
	} else {
		tier
	}
}

/// A short elision whose apostrophe-less form is itself a frequent word
/// (`l'a` vs `la`) is ambiguous and must not outrank that ordinary word.
const ELISION_AMBIGUOUS_BASE_LOG_FREQ: f32 = 6.0;

#[allow(clippy::too_many_arguments)]
fn insert_elision(
	found: &mut HashMap<String, Candidate>,
	clitic: &str,
	remainder: &str,
	log_freq: f32,
	deduction: f32,
	tier: u8,
	max_step: f32,
	typed_len: usize,
) {
	let text = format!("{clitic}'{remainder}");
	let span = typed_len.max(text.chars().count()) as u32;
	insert(
		found,
		Candidate::normal(
			text,
			log_freq * AGGRESSIVE_WEIGHT,
			tier,
			deduction,
			span,
			max_step,
		),
	);
}

/// Test helper: direct-edit candidates for a token, best first. Empty when the
/// token is already a known word, too short, or contains an apostrophe. The
/// full pipeline is [`Corrector::suggest`].
#[cfg(test)]
fn candidates(typed: &str) -> Vec<Candidate> {
	crate::profile::default_profile()
	. corrector()
	. candidates(typed)
}

fn accent_only(candidate: &str, typed: &str) -> bool {
	candidate != typed && fold(candidate) == fold(typed)
}

fn accent_marks(text: &str) -> usize {
	text.chars().filter(|character| character.is_alphabetic() && !character.is_ascii()).count()
}

fn adds_accent(candidate: &str, typed: &str) -> bool {
	accent_only(candidate, typed) && accent_marks(candidate) > accent_marks(typed)
}

fn levenshtein(left: &str, right: &str) -> usize {
	let left: Vec<char> = left.chars().collect();
	let right: Vec<char> = right.chars().collect();
	let mut previous: Vec<usize> = (0..=right.len()).collect();
	let mut current = vec![0usize; right.len() + 1];
	for (i, left_char) in left.iter().enumerate() {
		current[0] = i + 1;
		for (j, right_char) in right.iter().enumerate() {
			let substitution = previous[j] + usize::from(left_char != right_char).min(1);
			let deletion = previous[j + 1] + 1;
			let insertion = current[j] + 1;
			current[j + 1] = substitution.min(deletion).min(insertion);
		}
		std::mem::swap(&mut previous, &mut current);
	}
	previous[right.len()]
}

/// Fallback ranking when the context has no evidence: the historical
/// tier-first order, then the raw prior-minus-cost score.
fn sort_candidates(list: &mut [Candidate]) {
	list.sort_by(|a, b| {
		a.tier
		. cmp(&b.tier)
		. then_with(|| {
			b.score
			. partial_cmp(&a.score)
			. unwrap_or(std::cmp::Ordering::Equal)
		})
		. then_with(|| a.text.cmp(&b.text))
	});
}

/// Context-active ranking: length-normalized belief (prior, edit rate and key
/// step) plus the context bonus, without tier precedence.
fn sort_candidates_by_belief(list: &mut [Candidate]) {
	list.sort_by(|a, b| {
		b.apply_belief()
		. partial_cmp(&a.apply_belief())
		. unwrap_or(std::cmp::Ordering::Equal)
		. then_with(|| a.tier.cmp(&b.tier))
		. then_with(|| a.text.cmp(&b.text))
	});
}

/// Candidates for the strip plus the auto-apply decision for the default
/// profile. Prefer [`Profile::suggest`](crate::profile::Profile::suggest) when a
/// specific keyboard profile is active.
pub fn suggest(typed: &str) -> Suggestion {
	crate::profile::default_profile().suggest(typed)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::personal::PersonalWord;

	fn best(typed: &str) -> Option<String> {
		candidates(typed).into_iter().next().map(|c| c.text)
	}

	#[test]
	fn neighbour_key_typo() {
		assert_eq!(best("dkre").as_deref(), Some("dire"));
	}

	#[test]
	fn transposition() {
		assert_eq!(best("tset").as_deref(), Some("test"));
	}

	#[test]
	fn frequency_outranks_a_cheaper_rare_word() {
		// `tapie` is one transposition away, but `t'aime` is the likely word.
		assert_eq!(best("taipe").as_deref(), Some("t'aime"));
		assert_eq!(best("taimx").as_deref(), Some("t'aime"));
	}

	#[test]
	fn frequency_orders_short_neighbours() {
		let list = candidates("ue");
		let position = |word: &str| list.iter().position(|c| c.text == word);
		let ne = position("ne").expect("ne");
		let eu = position("eu").expect("eu");
		assert!(ne < eu, "ne at {ne}, eu at {eu}");
		assert!(ne < 3, "ne must be visible in the 3-slot strip");
	}

	#[test]
	fn aggressive_rescue_finds_a_word_when_every_key_is_off() {
		let suggestion = suggest("geqnvx");
		assert!(suggestion.apply);
		assert_eq!(suggestion.candidates[0].text, "beauté");
	}

	#[test]
	fn aggressive_rescue_keeps_a_clear_transposition() {
		let suggestion = suggest("tset");
		assert!(suggestion.apply);
		assert_eq!(suggestion.candidates[0].text, "test");
	}

	#[test]
	fn normal_candidates_win_over_the_aggressive_rescue() {
		// One transposition away from a rare word, but the elided common word
		// is the better explanation.
		let suggestion = suggest("taipe");
		assert!(suggestion.apply);
		assert_eq!(suggestion.candidates[0].text, "t'aime");
	}

	#[test]
	fn aggressive_rescue_reaches_an_elision_with_a_typo_in_the_clitic() {
		let suggestion = suggest("vqjmd");
		assert!(suggestion.apply);
		assert_eq!(suggestion.candidates[0].text, "t'aime");
	}

	#[test]
	fn short_words_are_corrected_to_the_best_neighbour() {
		let suggestion = suggest("pq");
		assert!(suggestion.apply);
		assert_eq!(suggestion.candidates[0].text, "la");
		let texts: Vec<&str> = (
			suggestion
			. candidates
			. iter()
			. map(|candidate| candidate.text.as_str())
			. collect()
		);
		assert!(texts.contains(&"ma"), "got {texts:?}");
	}

	#[test]
	fn known_rare_words_are_replaced_by_a_likely_neighbour() {
		let suggestion = suggest("pa");
		assert!(suggestion.apply);
		assert!(
			suggestion
			. candidates
			. iter()
			. any(|candidate| candidate.text == "la"),
			"candidates: {:?}",
			suggestion
			. candidates
			. iter()
			. map(|candidate| candidate.text.as_str())
			. collect::<Vec<_>>()
		);
	}

	#[test]
	fn mixed_language_profile_uses_the_english_sentence_start_model() {
		let profile = crate::profile::Profile::from_ids("azerty", &["fr", "en"]).unwrap();
		let context = SuggestContext {
			sentence_start: true,
			rerank_apply: true,
			..Default::default()
		};
		for typed in ["mh", "py"] {
			let suggestion = profile.suggest_with_context(
				typed,
				&PersonalLexicon::default(),
				&context,
			);
			assert_eq!(
				suggestion
				. candidates
				. first()
				. map(|candidate| candidate.text.as_str()),
				Some("my"),
				"{typed} at sentence start: {:?}",
				suggestion
				. candidates
				. iter()
				. map(|candidate| candidate.text.as_str())
				. collect::<Vec<_>>()
			);
			assert!(suggestion.apply, "{typed} should be corrected to my");
		}
	}

	#[test]
	fn french_only_profile_keeps_the_french_elision_at_sentence_start() {
		let profile = crate::profile::Profile::from_ids("azerty", &["fr"]).unwrap();
		let context = SuggestContext {
			sentence_start: true,
			rerank_apply: true,
			..Default::default()
		};
		let suggestion = profile.suggest_with_context(
			"mh",
			&PersonalLexicon::default(),
			&context,
		);
		assert_eq!(
			suggestion
			. candidates
			. first()
			. map(|candidate| candidate.text.as_str()),
			Some("m'y")
		);
	}
	#[test]
	fn known_common_words_are_not_autocorrected() {
		for word in ["la", "test"] {
			let suggestion = suggest(word);
			assert!(!suggestion.apply, "{word} should not be replaced");
			assert!(
				suggestion
				. candidates
				. iter()
				. all(|candidate| candidate.text != word),
				"{word} should not suggest itself"
			);
		}
	}

	#[test]
	fn a_near_key_word_beats_a_length_changing_correction() {
		let suggestion = suggest("secg");
		assert!(suggestion.apply);
		assert_eq!(suggestion.candidates[0].text, "sert");
	}

	#[test]
	fn missing_accent() {
		assert_eq!(best("ecole").as_deref(), Some("école"));
	}

	#[test]
	fn elision() {
		assert_eq!(best("jai").as_deref(), Some("j'ai"));
		assert_eq!(best("taime").as_deref(), Some("t'aime"));
		assert_eq!(best("lhomme").as_deref(), Some("l'homme"));
		assert_eq!(best("daccord").as_deref(), Some("d'accord"));
		assert_eq!(best("quil").as_deref(), Some("qu'il"));
		assert_eq!(best("jusqua").as_deref(), Some("jusqu'à"));
	}

	#[test]
	fn known_word_missing_letter_insertions_are_suggested() {
		let profile = crate::profile::Profile::from_ids("qwerty", &["en"]).unwrap();
		for (typed, expected) in [("te", "the"), ("sue", "sure"), ("lik", "like")] {
			let suggestion = profile.suggest(typed);
			let texts: Vec<&str> = (
				suggestion
				. candidates
				. iter()
				. map(|candidate| candidate.text.as_str())
				.collect()
			);
			assert!(
				texts.contains(&expected),
				"{typed}: expected {expected} in {texts:?}"
			);
		}
	}

	#[test]
	fn accent_rescue_is_directional() {
		assert!(adds_accent("él", "el"));
		assert!(!adds_accent("el", "él"));
		assert!(adds_accent("spécialisé", "spécialise"));
		assert!(!adds_accent("color", "colour"));
	}

	#[test]
	fn accent_only_known_words_are_not_auto_corrected() {
		let profile = crate::profile::Profile::from_ids("qwerty", &["es"]).unwrap();
		for word in ["el", "él", "que"] {
			let suggestion = profile.suggest(word);
			assert!(!suggestion.apply, "{word} must stay as typed");
		}
	}

	#[cfg(feature = "calibration_apply")]
	#[test]
	fn calibration_model_applies_an_obvious_typo_and_keeps_a_known_word() {
		let profile = Profile::from_ids("qwerty", &["en"]).unwrap();
		let personal = crate::personal::PersonalLexicon::default();
		let context = SuggestContext {
			previous: &[],
			sentence_start: true,
			question: false,
			rerank_apply: true,
		};
		let typo = profile.suggest_with_context("recieve", &personal, &context);
		let candidates: Vec<&str> = (
			typo
			. candidates
			. iter()
			. map(|item| item.text.as_str())
			. collect()
		);
		assert!(typo.apply, "candidates={candidates:?}");
		assert_eq!(
			typo.candidates[0].text,
			"receive",
			"candidates={candidates:?}"
		);

		let clean = profile.suggest_with_context("receive", &personal, &context);
		assert!(!clean.apply, "a known word must be kept");
	}

	#[test]
	fn spanish_question_context_corrects_interrogative_accents() {
		let profile = crate::profile::Profile::from_ids("qwerty", &["es"]).unwrap();
		let personal = crate::personal::PersonalLexicon::default();
		let previous = vec!["¿".to_string()];
		let suggestion = profile.suggest_with_context(
			"que",
			&personal,
			&SuggestContext {
				previous: &previous,
				sentence_start: false,
				question: true,
				rerank_apply: true,
			},
		);
		assert!(suggestion.apply, "question context should allow the accent");
		assert_eq!(suggestion.candidates[0].text, "qué");
	}

	#[test]
	fn comma_breaks_the_phrase_context() {
		let profile = crate::profile::Profile::from_ids("azerty", &["fr"]).unwrap();
		let personal = crate::personal::PersonalLexicon::default();
		let previous = vec!["petit".to_string(), ",".to_string()];
		let suggestion = profile.suggest_with_context(
			"peut",
			&personal,
			&SuggestContext {
				previous: &previous,
				sentence_start: false,
				question: false,
				rerank_apply: true,
			},
		);
		assert!(!suggestion.apply, "a comma must not keep the `petit peu` prior");
	}

	#[cfg(feature = "calibration_apply")]
	#[test]
	fn contextual_short_valid_words_use_their_own_plausibility() {
		let profile = crate::profile::Profile::from_ids("azerty", &["fr"]).unwrap();
		let personal = PersonalLexicon::default();
		let previous: Vec<String> = ["pas", "mal"].iter().map(|word| word.to_string()).collect();
		let context = SuggestContext {
			previous: &previous,
			sentence_start: false,
			question: false,
			rerank_apply: true,
		};
		// `eu`/`eh` are context-unlisted after `pas mal`, so they should be
		// rescued to the best eligible candidate; the test deliberately does
		// not require a specific hidden word.
		for typed in ["eu", "eh"] {
			let suggestion = profile.suggest_with_context(typed, &personal, &context);
			let candidates: Vec<&str> = (
				suggestion.candidates
				. iter()
				. map(|candidate| candidate.text.as_str())
				. collect()
			);
			assert!(
				suggestion.apply,
				"{typed} after pas mal should be corrected; candidates={candidates:?}"
			);
			assert_ne!(
				suggestion.candidates[0].text, typed,
				"{typed} should not be kept; candidates={candidates:?}"
			);
		}
		// Context-plausible short words stay as typed.
		for typed in ["du", "en", "de"] {
			let suggestion = profile.suggest_with_context(typed, &personal, &context);
			let candidates: Vec<&str> = (
				suggestion.candidates
				. iter()
				. map(|candidate| candidate.text.as_str())
				. collect()
			);
			assert!(
				!suggestion.apply,
				"{typed} after pas mal should stay; candidates={candidates:?}"
			);
		}
		// Clean occurrences of short words in other contexts stay as typed.
		let previous = vec!["j'ai".to_string()];
		let context = SuggestContext {
			previous: &previous,
			sentence_start: false,
			question: false,
			rerank_apply: true,
		};
		assert!(
			!profile
			.suggest_with_context("eu", &personal, &context)
			.apply,
			"j'ai eu must stay"
		);
		let previous = vec!["beaucoup".to_string()];
		let context = SuggestContext {
			previous: &previous,
			sentence_start: false,
			question: false,
			rerank_apply: true,
		};
		for typed in ["du", "des"] {
			assert!(
				!profile
				. suggest_with_context(typed, &personal, &context)
				. apply,
				"beaucoup {typed} must stay"
			);
		}
		// Weak sentence-start evidence is not enough to replace a valid short
		// word.
		let context = SuggestContext {
			sentence_start: true,
			rerank_apply: true,
			..Default::default()
		};
		assert!(
			!profile
			. suggest_with_context("eh", &personal, &context)
			. apply,
			"eh at a sentence start must stay"
		);
	}

	#[test]
	fn context_adds_a_suggestion_only_candidate_for_a_valid_word() {
		let profile = crate::profile::Profile::from_ids("qwerty", &["en"]).unwrap();
		let personal = crate::personal::PersonalLexicon::default();
		let previous = vec!["over".to_string()];
		let suggestion = profile.suggest_with_context(
			"their",
			&personal,
			&SuggestContext {
				previous: &previous,
				sentence_start: false,
				question: false,
				rerank_apply: false,
			},
		);
		let contextual: Vec<_> = (
			suggestion
			. candidates
			. iter()
			. filter(|candidate| candidate.context_only)
			. collect()
		);
		assert_eq!(
			contextual.len(),
			1,
			"candidates={:?}",
			suggestion
			. candidates
			. iter()
			. map(|candidate| (&candidate.text, candidate.tier, candidate.context_only))
			. collect::<Vec<_>>()
		);
		assert_eq!(contextual[0].text, "there");
		assert!(!suggestion.apply, "context candidates are suggestion-only");
	}

	#[test]
	fn known_words_do_not_suggest_themselves() {
		for word in ["test", "dire"] {
			assert!(
				candidates(word)
				. iter()
				. all(|candidate| candidate.text != word)
			);
		}
	}

	#[test]
	fn rare_dictionary_words_are_known() {
		for word in ["radiologie", "radiologue"] {
			let suggestion = suggest(word);
			assert!(!suggestion.apply);
			assert!(
				suggestion
				. candidates
				. iter()
				. all(|candidate| candidate.text != word)
			);
		}
		let typo = suggest("radiologir");
		assert!(
			typo
			. candidates
			. iter()
			. any(|candidate| candidate.text == "radiologie"),
			"candidates: {:?}",
			typo
			. candidates
			. iter()
			. map(|candidate| candidate.text.as_str())
			. collect::<Vec<_>>()
		);
	}

	#[test]
	fn low_confidence_candidates_stay_below_the_margin() {
		let list = candidates("mmm");
		let best = list.first().expect("a weak candidate");
		assert!(best.score < MIN_SCORE, "score {}", best.score);
	}

	#[test]
	fn personal_words_are_protected_and_suggested() {
		let profile = Profile::from_ids("qwerty", &["en"]).unwrap();
		let personal = PersonalLexicon::new(vec![PersonalWord::new("zorblat", None, 200)]);

		let exact = profile.suggest_with_personal("zorblat", &personal);
		assert!(!exact.apply);
		assert!(
			exact
			. candidates
			. iter()
			. all(|candidate| candidate.text != "zorblat")
		);

		let typo = profile.suggest_with_personal("zorbkat", &personal);
		assert!(!typo.apply);
		assert!(
			typo
			. candidates
			. iter()
			. any(|candidate| candidate.text == "zorblat"),
			"candidates: {:?}",
			typo
			. candidates
			. iter()
			. map(|candidate| candidate.text.as_str())
			. collect::<Vec<_>>()
		);
	}

	#[test]
	fn personal_words_follow_their_locale() {
		let profile = Profile::from_ids("qwerty", &["en"]).unwrap();
		let personal = PersonalLexicon::new(vec![PersonalWord::new(
			"zorblat",
			Some("fr_FR".into()),
			200,
		)]);
		let suggestion = profile.suggest_with_personal("zorbkat", &personal);
		assert!(
			suggestion
			. candidates
			. iter()
			. all(|candidate| candidate.text != "zorblat")
		);
	}

	#[test]
	fn shift_variants_have_no_extra_correction_cost() {
		let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
		let corrector = profile.corrector();
		for (base, shifted) in [
			('ㅂ', 'ㅃ'),
			('ㅈ', 'ㅉ'),
			('ㄷ', 'ㄸ'),
			('ㄱ', 'ㄲ'),
			('ㅅ', 'ㅆ'),
			('ㅐ', 'ㅒ'),
			('ㅔ', 'ㅖ'),
		] {
			let cost = |from: char, to: char| {
				corrector.substitution_cost(jamo_unit(from), jamo_unit(to))
			};
			assert_eq!(cost(base, shifted), 0.0, "{base} -> {shifted}");
			assert_eq!(cost(shifted, base), 0.0, "{shifted} -> {base}");
		}
	}

	#[test]
	fn jamo_costs_follow_key_distance() {
		let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
		let corrector = profile.corrector();
		let cost = |from: char, to: char| {
			corrector.substitution_cost(jamo_unit(from), jamo_unit(to))
		};
		assert_eq!(cost('ㄷ', 'ㄸ'), 0.0);
		assert!((cost('ㄱ', 'ㄹ') - 0.55).abs() < 0.01);
		assert!(cost('ㄱ', 'ㅐ') > TWO_KEY_COST, "{}", cost('ㄱ', 'ㅐ'));
		assert!(cost('ㄹ', 'ㅊ') <= NEIGHBOUR_COST);
	}

	#[test]
	fn garbage_has_no_candidates() {
		assert!(candidates("xqzv").is_empty());
	}

	fn random_word(seed: &mut u64, length: usize) -> Vec<u8> {
		(0..length)
		. map(|_| {
			*seed = (
				seed
				. wrapping_mul(6364136223846793005)
				. wrapping_add(1442695040888963407)
			);
			b'a' + ((*seed >> 33) % 26) as u8
		})
		. collect()
	}

	fn same_match(left: Option<Match>, right: Option<Match>) -> bool {
		match (left, right) {
			(None, None) => true,
			(Some(left), Some(right)) => {
				left.cost == right.cost && left.max_step == right.max_step
			}
			_ => false,
		}
	}

	fn check_fast_paths(corrector: &Corrector) {
		let mut seed = 0x5eed_u64;
		for length in 0..=10 {
			for _ in 0..80 {
				let a = random_word(&mut seed, length);
				let b = random_word(&mut seed, length);
				assert!(same_match(
					corrector.distance_match(&a, &b, MAX_COST),
					corrector.distance_match_dp(&a, &b, MAX_COST),
				));

				if length > 0 {
					let index = (seed as usize) % length;
					let mut substituted = a.clone();
					substituted[index] = random_word(&mut seed, 1)[0];
					assert!(same_match(
						corrector.distance_match(&a, &substituted, MAX_COST),
						corrector.distance_match_dp(&a, &substituted, MAX_COST),
					));

					let mut inserted = a.clone();
					inserted.insert(index, random_word(&mut seed, 1)[0]);
					assert!(same_match(
						corrector.distance_match(&a, &inserted, MAX_COST),
						corrector.distance_match_dp(&a, &inserted, MAX_COST),
					));

					let mut deleted = a.clone();
					deleted.remove(index);
					assert!(same_match(
						corrector.distance_match(&a, &deleted, MAX_COST),
						corrector.distance_match_dp(&a, &deleted, MAX_COST),
					));
				}
				if length > 1 {
					let index = (seed as usize) % (length - 1);
					let mut transposed = a.clone();
					transposed.swap(index, index + 1);
					assert!(same_match(
						corrector.distance_match(&a, &transposed, MAX_COST),
						corrector.distance_match_dp(&a, &transposed, MAX_COST),
					));
				}
			}
		}
	}

	#[test]
	fn latin_fast_paths_match_the_dp() {
		check_fast_paths(crate::profile::default_profile().corrector());
		let profile = Profile::from_ids("qwerty", &["en"]).unwrap();
		check_fast_paths(profile.corrector());
	}

	#[test]
	fn hangul_index_units_match_word_text() {
		let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
		let corrector = profile.corrector();
		let index = corrector.hangul_index();
		for bucket in &index.buckets {
			assert_eq!(bucket.words.len() + 1, bucket.offsets.len());
			for (word, window) in bucket
			. words
			. iter()
			. zip(bucket.offsets.windows(2)) {
				let units = &bucket.units[window[0] as usize..window[1] as usize];
				assert_eq!(units, corrector.units(word.text).as_slice(), "{}", word.text);
			}
		}
	}

	#[test]
	fn latin_key_costs_keep_two_errors_outside_the_one_edit_limits() {
		for profile in [
			Profile::from_ids("azerty", &["fr"]).unwrap(),
			Profile::from_ids("qwerty", &["en"]).unwrap(),
		] {
			let corrector = profile.corrector();
			for left in b'a'..=b'z' {
				for right in b'a'..=b'z' {
					if left != right {
						let cost = corrector.substitution_cost(left, right);
						assert!(cost >= 1.0, "{} -> {} cost {cost}", left as char, right as char);
					}
				}
			}
		}
	}
}
