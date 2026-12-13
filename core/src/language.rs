//! Languages exposed by keyboard profiles.
//!
//! A profile can combine several languages. Each language owns its dictionary
//! and the correction rules that are specific to it.

use crate::dictionary::{
	Dictionary, ENGLISH as ENGLISH_DICTIONARY, ENGLISH_US as ENGLISH_US_DICTIONARY,
	FRENCH as FRENCH_DICTIONARY, ITALIAN as ITALIAN_DICTIONARY,
	KOREAN as KOREAN_DICTIONARY, SPANISH as SPANISH_DICTIONARY,
};
use crate::json;
use crate::script::Script;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElisionStyle {
	French,
	Italian,
}

#[derive(Debug)]
pub struct Language {
	pub id: &'static str,
	pub label: &'static str,
	/// Short code shown on the spacebar (`FR`, `EN`, ...).
	pub short: &'static str,
	pub dictionary: &'static Dictionary,
	pub script: Script,
	/// How missing apostrophes are restored, if at all.
	pub elisions: Option<ElisionStyle>,
	/// Missing-apostrophe forms and their contraction (`dont` -> `don't`).
	pub contractions: &'static [(&'static str, &'static str)],
	/// Contraction keys that are also ordinary words and should only auto-apply
	/// at the start of a sentence (`lets` -> `let's`).
	pub ambiguous_contractions: &'static [&'static str],
}

pub static FRENCH_CONTRACTIONS: &[(&str, &str)] = &[("aujourdhui", "aujourd'hui")];

pub static FRENCH: Language = Language {
	id: "fr",
	label: "Français",
	short: "FR",
	dictionary: &FRENCH_DICTIONARY,
	script: Script::Latin,
	elisions: Some(ElisionStyle::French),
	contractions: FRENCH_CONTRACTIONS,
	ambiguous_contractions: &[],
};

pub static ENGLISH_CONTRACTIONS: &[(&str, &str)] = &[
	("dont", "don't"),
	("cant", "can't"),
	("wont", "won't"),
	("isnt", "isn't"),
	("arent", "aren't"),
	("wasnt", "wasn't"),
	("werent", "weren't"),
	("hasnt", "hasn't"),
	("havent", "haven't"),
	("hadnt", "hadn't"),
	("doesnt", "doesn't"),
	("didnt", "didn't"),
	("couldnt", "couldn't"),
	("shouldnt", "shouldn't"),
	("wouldnt", "wouldn't"),
	("mustnt", "mustn't"),
	("neednt", "needn't"),
	("mightnt", "mightn't"),
	("shant", "shan't"),
	("thats", "that's"),
	("theres", "there's"),
	("whats", "what's"),
	("whos", "who's"),
	("wheres", "where's"),
	("whens", "when's"),
	("whys", "why's"),
	("hows", "how's"),
	("heres", "here's"),
	("hes", "he's"),
	("shes", "she's"),
	("its", "it's"),
	("hed", "he'd"),
	("youre", "you're"),
	("theyre", "they're"),
	("youve", "you've"),
	("youll", "you'll"),
	("youd", "you'd"),
	("weve", "we've"),
	("theyve", "they've"),
	("theyll", "they'll"),
	("theyd", "they'd"),
	("itll", "it'll"),
	("lets", "let's"),
	("itd", "it'd"),
	("therell", "there'll"),
	("thered", "there'd"),
	("wholl", "who'll"),
	("whod", "who'd"),
	("im", "I'm"),
	("ive", "I've"),
	("maam", "ma'am"),
	("oclock", "o'clock"),
];

pub static ENGLISH: Language = Language {
	id: "en",
	label: "English (UK)",
	short: "EN",
	dictionary: &ENGLISH_DICTIONARY,
	script: Script::Latin,
	elisions: None,
	contractions: ENGLISH_CONTRACTIONS,
	ambiguous_contractions: &["lets", "its"],
};

pub static ENGLISH_US: Language = Language {
	id: "en-US",
	label: "English (US)",
	short: "US",
	dictionary: &ENGLISH_US_DICTIONARY,
	script: Script::Latin,
	elisions: None,
	contractions: ENGLISH_CONTRACTIONS,
	ambiguous_contractions: &["lets", "its"],
};

pub static SPANISH: Language = Language {
	id: "es",
	label: "Español",
	short: "ES",
	dictionary: &SPANISH_DICTIONARY,
	script: Script::Latin,
	elisions: None,
	contractions: &[],
	ambiguous_contractions: &[],
};

pub static ITALIAN: Language = Language {
	id: "it",
	label: "Italiano",
	short: "IT",
	dictionary: &ITALIAN_DICTIONARY,
	script: Script::Latin,
	elisions: Some(ElisionStyle::Italian),
	contractions: &[],
	ambiguous_contractions: &[],
};

pub static KOREAN: Language = Language {
	id: "ko",
	label: "한국어",
	short: "KO",
	dictionary: &KOREAN_DICTIONARY,
	script: Script::Hangul,
	elisions: None,
	contractions: &[],
	ambiguous_contractions: &[],
};

/// Languages with a correction model today.
pub static LANGUAGES: &[&Language] = &[
	&FRENCH,
	&ENGLISH,
	&ENGLISH_US,
	&SPANISH,
	&ITALIAN,
	&KOREAN,
];

pub fn find(id: &str) -> Option<&'static Language> {
	LANGUAGES.iter().copied().find(|language| language.id == id)
}

/// Resolve a system locale tag (`en_US`, `en-US`, `fr-FR`, ...) to a language.
/// Any `en-US` tag selects American English; every other English region uses
/// the British dictionary.
pub fn for_locale(locale: &str) -> Option<&'static Language> {
	let normalized = locale.replace('_', "-").to_ascii_lowercase();
	let primary = normalized.split('-').next().unwrap_or("");
	match primary {
		"en" => {
			if normalized == "en-us" || normalized.starts_with("en-us-") {
				Some(&ENGLISH_US)
			} else {
				Some(&ENGLISH)
			}
		}
		"fr" => Some(&FRENCH),
		"es" => Some(&SPANISH),
		"it" => Some(&ITALIAN),
		"ko" => Some(&KOREAN),
		_ => None,
	}
}

pub fn catalog_json() -> String {
	let mut out = String::from("[");
	for (index, language) in LANGUAGES.iter().enumerate() {
		if index > 0 {
			out.push(',');
		}
		out.push_str("{\"id\":");
		json::string_into(&mut out, language.id);
		out.push_str(",\"label\":");
		json::string_into(&mut out, language.label);
		out.push('}');
	}
	out.push(']');
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn english_is_available() {
		let english = find("en").unwrap();
		assert_eq!(english.label, "English (UK)");
		assert_eq!(english.short, "EN");
		assert!(english.elisions.is_none());
		assert!(english.dictionary.words().len() >= 15_000);
		assert!(english.dictionary.exact("colour").is_some());
		assert!(english.dictionary.exact("color").is_none());
		assert!(
			english
			. contractions
			. iter()
			. any(|&(typed, contraction)| typed == "dont" && contraction == "don't")
		);
		assert!(
			english
			. contractions
			. iter()
			. any(|&(typed, contraction)| typed == "its" && contraction == "it's")
		);
		assert!(english.ambiguous_contractions.contains(&"its"));
	}

	#[test]
	fn american_english_is_available() {
		let american = find("en-US").unwrap();
		assert_eq!(american.label, "English (US)");
		assert_eq!(american.short, "US");
		assert!(american.elisions.is_none());
		assert!(american.dictionary.words().len() >= 15_000);
		assert!(american.dictionary.exact("color").is_some());
		assert!(american.dictionary.exact("colour").is_none());
		assert!(american.dictionary.exact("favorite").is_some());
		assert!(american.dictionary.exact("favourite").is_none());
		assert!(
			american
			. contractions
			. iter()
			. any(|&(typed, contraction)| typed == "dont" && contraction == "don't")
		);
		assert!(american.ambiguous_contractions.contains(&"its"));
	}

	#[test]
	fn locale_tags_select_the_matching_language() {
		assert_eq!(for_locale("en-US").unwrap().id, "en-US");
		assert_eq!(for_locale("en_US").unwrap().id, "en-US");
		assert_eq!(for_locale("en-US-u-hc-h12").unwrap().id, "en-US");
		assert_eq!(for_locale("en-GB").unwrap().id, "en");
		assert_eq!(for_locale("en").unwrap().id, "en");
		assert_eq!(for_locale("en-AU").unwrap().id, "en");
		assert_eq!(for_locale("fr-FR").unwrap().id, "fr");
		assert_eq!(for_locale("es_ES").unwrap().id, "es");
		assert_eq!(for_locale("it_IT").unwrap().id, "it");
		assert_eq!(for_locale("ko-KR").unwrap().id, "ko");
		assert!(for_locale("de-DE").is_none());
		assert!(for_locale("").is_none());
	}

	#[test]
	fn spanish_is_available() {
		let spanish = find("es").unwrap();
		assert_eq!(spanish.label, "Español");
		assert_eq!(spanish.short, "ES");
		assert!(spanish.elisions.is_none());
		assert!(spanish.dictionary.words().len() >= 300_000);
	}

	#[test]
	fn italian_is_available() {
		let italian = find("it").unwrap();
		assert_eq!(italian.label, "Italiano");
		assert_eq!(italian.short, "IT");
		assert_eq!(italian.elisions, Some(ElisionStyle::Italian));
		assert!(italian.dictionary.words().len() >= 300_000);
	}

	#[test]
	fn korean_is_available() {
		let korean = find("ko").unwrap();
		assert_eq!(korean.label, "한국어");
		assert_eq!(korean.short, "KO");
		assert_eq!(korean.script, Script::Hangul);
		assert!(korean.elisions.is_none());
		assert!(korean.dictionary.words().len() >= 20_000);
	}

	#[test]
	fn catalog_lists_all_languages() {
		let json: serde_json::Value = serde_json::from_str(&catalog_json()).unwrap();
		assert_eq!(json[0]["id"], "fr");
		assert_eq!(json[0]["label"], "Français");
		assert_eq!(json[1]["id"], "en");
		assert_eq!(json[1]["label"], "English (UK)");
		assert_eq!(json[2]["id"], "en-US");
		assert_eq!(json[2]["label"], "English (US)");
		assert_eq!(json[3]["id"], "es");
		assert_eq!(json[3]["label"], "Español");
		assert_eq!(json[4]["id"], "it");
		assert_eq!(json[4]["label"], "Italiano");
		assert_eq!(json[5]["id"], "ko");
		assert_eq!(json[5]["label"], "한국어");
	}
}
