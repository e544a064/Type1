//! Frequency-ranked dictionary shipped with the core.
//!
//! Each language owns its own [`Dictionary`]. The French data is derived from
//! Lexique 3.83 (https://www.lexique.org) and the English, Spanish and Italian
//! data from wordfreq (https://github.com/rspeer/wordfreq), all distributed
//! under CC BY-SA 4.0. See `data/NOTICE.md` for attribution.
//!
//! The Android library embeds DEFLATE streams generated at build time from the
//! readable TSV files by the `compressDictionaries` Gradle task. Host builds
//! read the TSV text directly, so tests need no generated files. Decompression
//! happens on the dictionary loader thread, so it adds to load time but never to
//! the typing path.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use crate::lexicon::fold;

/// One orthographic form with its log frequency.
#[derive(Debug)]
pub struct Word {
	pub text: &'static str,
	pub folded: String,
	/// `ln(frequency per million + 1)`, computed offline.
	pub log_freq: f32,
	/// Part-of-speech flags from the dictionary builder.
	pub flags: u8,
}

pub const VERB: u8 = 1;
pub const NOUN: u8 = 2;
pub const ADJ: u8 = 4;
pub const ADV: u8 = 8;
/// Generated conjugation, not an attested wordfreq surface form.
pub const GENERATED: u8 = 16;

#[derive(Debug)]
struct Index {
	words: Vec<Word>,
	by_text: HashMap<&'static str, usize>,
	by_fold: HashMap<String, usize>,
	/// Word indices grouped by folded byte length.
	by_len: Vec<Vec<usize>>,
}

impl Index {
	fn load(source: &'static str) -> Self {
		let mut words = Vec::with_capacity(source.len() / 16);
		for line in source.lines() {
			let mut parts = line.split('\t');
			let Some(text) = parts.next() else {
				continue;
			};
			if text.is_empty() {
				continue;
			}
			let log_freq = (
				parts
				. next()
				. and_then(|score| score.parse::<i32>().ok())
				. unwrap_or(0) as f32
					/ 100.0
			);
			let flags = (
				parts
				. next()
				. and_then(|flags| flags.parse::<u8>().ok())
				. unwrap_or(0)
			);
			words.push(Word {
				text,
				folded: fold(text),
				log_freq,
				flags,
			});
		}

		let mut by_text = HashMap::with_capacity(words.len());
		let mut by_fold: HashMap<String, usize> = HashMap::with_capacity(words.len());
		let mut by_len: Vec<Vec<usize>> = Vec::new();
		for (i, word) in words.iter().enumerate() {
			by_text.insert(word.text, i);
			match by_fold.get(&word.folded) {
				Some(&existing) if words[existing].log_freq >= word.log_freq => {}
				_ => {
					by_fold.insert(word.folded.clone(), i);
				}
			}
			let length = word.folded.len();
			if by_len.len() <= length {
				by_len.resize_with(length + 1, Vec::new);
			}
			by_len[length].push(i);
		}

		Index {
			words,
			by_text,
			by_fold,
			by_len,
		}
	}
}

/// Where a dictionary's TSV text comes from.
#[derive(Debug)]
enum Source {
	/// UTF-8 text embedded directly (tests and small hand-written lists).
	Text(&'static str),
	/// A raw DEFLATE stream embedded with `include_bytes!`.
	Deflate(&'static [u8]),
	/// A raw DEFLATE stream plus a small curated suffix appended after
	/// inflation. Android embeds compressed data; the suffix stays readable.
	DeflateWith(&'static [u8], &'static str),
}

impl Source {
	fn text(&self) -> &'static str {
		match self {
			Source::Text(text) => text,
			Source::Deflate(bytes) => decompress(bytes),
			Source::DeflateWith(bytes, supplement) => {
				let body = decompress(bytes);
				let mut text = String::with_capacity(body.len() + supplement.len() + 2);
				text.push_str(body);
				text.push('\n');
				text.push_str(supplement);
				Box::leak(text.into_boxed_str())
			}
		}
	}
}

/// Inflate one embedded dictionary. The result lives for the process lifetime
/// because [`Word`] borrows its text; the index itself is cached forever too.
fn decompress(compressed: &'static [u8]) -> &'static str {
	let inflated = miniz_oxide::inflate::decompress_to_vec(compressed)
		.expect("embedded dictionary deflate stream is valid");
	let text = String::from_utf8(inflated).expect("embedded dictionary is UTF-8");
	Box::leak(text.into_boxed_str())
}

/// A lazily loaded word list for one language.
#[derive(Debug)]
pub struct Dictionary {
	source: Source,
	index: OnceLock<Index>,
	loading: AtomicBool,
}

impl Dictionary {
	/// A dictionary backed by plain UTF-8 text.
	pub const fn new(source: &'static str) -> Self {
		Dictionary {
			source: Source::Text(source),
			index: OnceLock::new(),
			loading: AtomicBool::new(false),
		}
	}

	/// A dictionary backed by an embedded raw DEFLATE stream.
	pub const fn new_compressed(source: &'static [u8]) -> Self {
		Dictionary {
			source: Source::Deflate(source),
			index: OnceLock::new(),
			loading: AtomicBool::new(false),
		}
	}

	/// A compressed dictionary with a small curated suffix, so an Android build
	/// does not need a separate deflate stream for a few hand-written entries.
	pub const fn new_compressed_with_supplement(
		source: &'static [u8],
		supplement: &'static str,
	) -> Self {
		Dictionary {
			source: Source::DeflateWith(source, supplement),
			index: OnceLock::new(),
			loading: AtomicBool::new(false),
		}
	}

	/// Build the index synchronously. Used by tests and public lookups.
	fn index(&self) -> &Index {
		self.index.get_or_init(|| Index::load(self.source.text()))
	}

	fn ready_index(&self) -> Option<&Index> {
		self.index.get()
	}

	/// Build the index on the calling thread. Only use this from a background
	/// loader or a test.
	pub fn load_now(&self) {
		let _ = self.index();
		self.loading.store(false, Ordering::Release);
	}

	/// Claim the one background load for this dictionary. Returns false when it
	/// is already loaded or already being loaded.
	pub fn begin_load(&self) -> bool {
		if self.index.get().is_some() {
			return false;
		}
		self
		. loading
		. compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
		. is_ok()
	}

	pub fn needs_load(&self) -> bool {
		self.index.get().is_none() && !self.loading.load(Ordering::Acquire)
	}

	pub fn is_ready(&self) -> bool {
		self.index.get().is_some()
	}

	pub fn is_loading(&self) -> bool {
		self.loading.load(Ordering::Acquire)
	}

	pub fn words(&self) -> &[Word] {
		&self.index().words
	}

	/// Non-blocking word list for the correction path.
	pub fn words_ready(&self) -> &[Word] {
		self.ready_index().map(|index| index.words.as_slice()).unwrap_or(&[])
	}

	/// Words whose folded form has exactly `length` bytes.
	pub fn words_of_len(&self, length: usize) -> impl Iterator<Item = &Word> + '_ {
		let index = self.index();
		index
		. by_len
		. get(length)
		. into_iter()
		. flatten()
		. map(move |&i| &index.words[i])
	}

	/// Non-blocking variant of [`Self::words_of_len`].
	pub fn words_of_len_ready(&self, length: usize) -> impl Iterator<Item = &Word> + '_ {
		let index = self.ready_index();
		let indices = index.and_then(|index| index.by_len.get(length));
		indices
		. into_iter()
		. flatten()
		. filter_map(move |&i| index.and_then(|index| index.words.get(i)))
	}

	/// Exact lookup. `word` must already be lowercase.
	pub fn exact(&self, word: &str) -> Option<&Word> {
		let index = self.index();
		index.by_text.get(word).map(|&i| &index.words[i])
	}

	pub fn exact_ready(&self, word: &str) -> Option<&Word> {
		let index = self.ready_index()?;
		index.by_text.get(word).map(|&i| &index.words[i])
	}

	/// Lookup by accent-free, lowercase form.
	pub fn folded(&self, form: &str) -> Option<&Word> {
		let index = self.index();
		index.by_fold.get(form).map(|&i| &index.words[i])
	}

	pub fn folded_ready(&self, form: &str) -> Option<&Word> {
		let index = self.ready_index()?;
		index.by_fold.get(form).map(|&i| &index.words[i])
	}
}

/// French dictionary (Lexique 3.83).
#[cfg(not(target_os = "android"))]
pub static FRENCH: Dictionary = Dictionary::new(include_str!("../data/fr.tsv"));

/// French dictionary (Lexique 3.83), DEFLATE-compressed for Android.
#[cfg(target_os = "android")]
pub static FRENCH: Dictionary = Dictionary::new_compressed(include_bytes!(concat!(
	env!("CARGO_MANIFEST_DIR"),
	"/data/generated/fr.deflate"
)));

/// Contraction keys that the word-frequency source leaves out. They are real
/// words for the corrector: the curated contraction table maps them to their
/// apostrophe form, and their ordinary spelling makes them reachable from
/// typos by the normal edit model.
#[cfg(target_os = "android")]
const ENGLISH_SUPPLEMENT: &str = include_str!("../data/en_supplement.tsv");

/// British English dictionary (wordfreq).
#[cfg(not(target_os = "android"))]
pub static ENGLISH: Dictionary = Dictionary::new(concat!(
	include_str!("../data/en.tsv"),
	"\n",
	include_str!("../data/en_supplement.tsv"),
));

/// British English dictionary (wordfreq), DEFLATE-compressed for Android.
#[cfg(target_os = "android")]
pub static ENGLISH: Dictionary = Dictionary::new_compressed_with_supplement(
	include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/generated/en.deflate")),
	ENGLISH_SUPPLEMENT,
);

/// American English dictionary (wordfreq).
#[cfg(not(target_os = "android"))]
pub static ENGLISH_US: Dictionary = Dictionary::new(concat!(
	include_str!("../data/en_us.tsv"),
	"\n",
	include_str!("../data/en_supplement.tsv"),
));

/// American English dictionary (wordfreq), DEFLATE-compressed for Android.
#[cfg(target_os = "android")]
pub static ENGLISH_US: Dictionary = Dictionary::new_compressed_with_supplement(
	include_bytes!(concat!(
		env!("CARGO_MANIFEST_DIR"),
		"/data/generated/en_us.deflate"
	)),
	ENGLISH_SUPPLEMENT,
);

/// Spanish dictionary (wordfreq).
#[cfg(not(target_os = "android"))]
pub static SPANISH: Dictionary = Dictionary::new(include_str!("../data/es.tsv"));

/// Spanish dictionary (wordfreq), DEFLATE-compressed for Android.
#[cfg(target_os = "android")]
pub static SPANISH: Dictionary = Dictionary::new_compressed(include_bytes!(concat!(
	env!("CARGO_MANIFEST_DIR"),
	"/data/generated/es.deflate"
)));

/// Italian dictionary (wordfreq).
#[cfg(not(target_os = "android"))]
pub static ITALIAN: Dictionary = Dictionary::new(include_str!("../data/it.tsv"));

/// Italian dictionary (wordfreq), DEFLATE-compressed for Android.
#[cfg(target_os = "android")]
pub static ITALIAN: Dictionary = Dictionary::new_compressed(include_bytes!(concat!(
	env!("CARGO_MANIFEST_DIR"),
	"/data/generated/it.deflate"
)));

/// Korean dictionary: wordfreq forms plus generated conjugations.
#[cfg(not(target_os = "android"))]
pub static KOREAN: Dictionary = Dictionary::new(concat!(
	include_str!("../data/ko.tsv"),
	"\n",
	include_str!("../data/ko_conj.tsv"),
));

/// Korean dictionary: wordfreq forms plus generated conjugations, compressed as
/// one DEFLATE stream for Android.
#[cfg(target_os = "android")]
pub static KOREAN: Dictionary = Dictionary::new_compressed(include_bytes!(concat!(
	env!("CARGO_MANIFEST_DIR"),
	"/data/generated/ko.deflate"
)));

/// Compatibility wrappers for the default French dictionary.
pub fn words() -> &'static [Word] {
	FRENCH.words()
}

pub fn exact(word: &str) -> Option<&'static Word> {
	FRENCH.exact(word)
}

pub fn folded(form: &str) -> Option<&'static Word> {
	FRENCH.folded(form)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn dictionary_can_load_in_background() {
		static ASYNC_TEST: Dictionary = (
			Dictionary::new("alpha\t100\t0\nbeta\t90\t0\n")
		);

		assert!(ASYNC_TEST.begin_load());
		assert!(ASYNC_TEST.is_loading());
		assert!(!ASYNC_TEST.is_ready());
		assert!(ASYNC_TEST.exact_ready("alpha").is_none());
		assert_eq!(ASYNC_TEST.words_of_len_ready(5).count(), 0);

		ASYNC_TEST.load_now();
		assert!(ASYNC_TEST.is_ready());
		assert!(!ASYNC_TEST.is_loading());
		assert_eq!(
			ASYNC_TEST.exact_ready("alpha").map(|word| word.text),
			Some("alpha")
		);
		assert_eq!(ASYNC_TEST.words_of_len_ready(5).count(), 1);
		assert_eq!(ASYNC_TEST.words_of_len_ready(4).count(), 1);
	}

	#[test]
	fn compressed_dictionary_inflates() {
		let source = "alpha\t100\t0\nbeta\t90\t0\n";
		let compressed: &'static [u8] = Box::leak(
			miniz_oxide::deflate::compress_to_vec(source.as_bytes(), 9).into_boxed_slice(),
		);
		let dictionary = Dictionary::new_compressed(compressed);
		assert_eq!(dictionary.words().len(), 2);
		assert_eq!(
			dictionary.exact("beta").map(|word| word.text),
			Some("beta")
		);
	}

	#[test]
	fn loads_the_shipped_dictionary() {
		assert!(words().len() >= 120_000);
		assert!(exact("test").is_some());
		assert!(exact("dire").is_some());
		assert!(exact("radiologie").is_some());
		assert!(exact("ecole").is_none());
		assert_eq!(folded("ecole").map(|w| w.text), Some("école"));
		assert_ne!(exact("aime").unwrap().flags & VERB, 0);
		assert_ne!(exact("action").unwrap().flags & NOUN, 0);
	}

	#[test]
	fn loads_the_spanish_dictionary() {
		assert!(SPANISH.words().len() >= 300_000);
		assert!(SPANISH.exact("hola").is_some());
		assert!(SPANISH.exact("mañana").is_some());
		assert!(SPANISH.exact("pingüino").is_some());
	}

	#[test]
	fn loads_the_italian_dictionary() {
		assert!(ITALIAN.words().len() >= 300_000);
		assert!(ITALIAN.exact("italiano").is_some());
		assert!(ITALIAN.exact("perché").is_some());
		assert!(ITALIAN.exact("città").is_some());
		assert!(ITALIAN.exact("più").is_some());
		assert!(ITALIAN.exact("così").is_some());
		assert!(ITALIAN.exact("però").is_some());
		assert_eq!(ITALIAN.folded("perche").map(|word| word.text), Some("perché"));
		assert_eq!(ITALIAN.folded("citta").map(|word| word.text), Some("città"));
		assert_eq!(ITALIAN.folded("piu").map(|word| word.text), Some("più"));
		assert_eq!(ITALIAN.folded("cosi").map(|word| word.text), Some("così"));
		assert_eq!(ITALIAN.folded("pero").map(|word| word.text), Some("però"));
	}

	#[test]
	fn loads_the_korean_dictionary() {
		assert!(KOREAN.words().len() >= 500_000);
		assert!(KOREAN.exact("한글").is_some());
		assert!(KOREAN.exact("사람").is_some());
		assert!(KOREAN.exact("안녕").is_some());
		assert!(KOREAN.exact("한굴").is_none());
		assert!(KOREAN.exact("있어요").is_some());
		assert!(KOREAN.exact("먹었어요").is_some());
		assert!(KOREAN.exact("했어요").is_some());
		assert!(KOREAN.exact("갔어요").is_some());
		assert!(KOREAN.exact("이에요").is_some());
		assert!(KOREAN.exact("예요").is_some());
		assert!(KOREAN.exact("아니에요").is_some());
		assert!(KOREAN.exact("공부했어요").is_some());
	}

	#[test]
	fn length_index_matches_the_word_list() {
		let all = words();
		for length in [1, 2, 5, 8, 12, 20] {
			let indexed: Vec<&str> = (
				FRENCH
				. words_of_len(length)
				. map(|word| word.text)
				. collect()
			);
			let expected: Vec<&str> = (
				all
				. iter()
				. filter(|word| word.folded.len() == length)
				. map(|word| word.text)
				. collect()
			);
			assert_eq!(indexed, expected, "length {length}");
		}
	}

	#[test]
	fn loads_the_english_dictionary() {
		let english = &ENGLISH;
		assert!(english.words().len() >= 280_000);
		assert!(english.exact("keyboard").is_some());
		assert!(english.exact("colour").is_some());
		assert!(english.exact("color").is_none());
		assert!(english.exact("centre").is_some());
		assert!(english.exact("center").is_none());
		assert!(english.exact("language").is_some());
		assert!(english.exact("nike").is_some());
		assert!(english.exact("covid").is_some());
		assert_eq!(english.folded("i").map(|word| word.text), Some("I"));

		for word in [
			"more", "morning", "horse", "born", "form", "sore", "lord", "doctor", "error",
			"motor", "major", "minor", "senior", "junior", "actor", "author", "editor",
			"monitor", "visitor", "professor", "director", "factor", "sensor", "cursor",
			"anchor", "tutor", "vendor", "tenor", "sailor", "tailor", "razor", "humorous",
			"honorary", "vigorous", "glamorous", "laboratory", "laborious", "honorific",
		] {
			assert!(english.exact(word).is_some(), "missing {word}");
		}
		for word in [
			"colour",
			"favourite",
			"behaviour",
			"neighbourhood",
			"honourable",
			"humour",
			"rumour",
			"armour",
			"vapour",
			"vigour",
			"odour",
			"saviour",
			"tumour",
			"valour",
			"candour",
			"ardour",
			"clamour",
			"demeanour",
			"fervour",
			"rancour",
			"splendour",
			"succour",
			"endeavour",
			"harbour",
			"labourer",
			"parlour",
			"savoury",
			"armoury",
		] {
			assert!(english.exact(word).is_some(), "missing {word}");
		}
		for word in [
			"favorite",
			"behavior",
			"neighborhood",
			"honorable",
			"armory",
			"savory",
		] {
			assert!(english.exact(word).is_none(), "{word} should be British");
		}
		assert!(english.exact("rigor").is_some());
		assert!(english.exact("rigour").is_some());
	}

	#[test]
	fn english_contraction_keys_are_ordinary_words() {
		for &(key, _) in crate::language::ENGLISH_CONTRACTIONS {
			assert!(
				ENGLISH.exact(key).is_some(),
				"contraction key {key} is missing from the English dictionary"
			);
		}
		for key in ["mustnt", "neednt", "mightnt", "therell"] {
			assert!(
				ENGLISH.exact(key).is_some(),
				"supplemented contraction key {key} is missing"
			);
		}
	}
}
