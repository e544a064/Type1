//! Keyboard profiles: a layout plus one or more languages.
//!
//! The setup screen creates profiles from the separately available layouts and
//! languages, rather than choosing from a precomputed list of combinations.

use std::sync::OnceLock;

use crate::correction::{Corrector, SuggestContext, Suggestion};
use crate::language::{self, Language};
use crate::layout::{self, Layout};
use crate::personal::PersonalLexicon;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpacingRules {
	French,
	/// Latin languages without French spaces before `! ? : ;`.
	Latin,
}

impl SpacingRules {
	pub fn space_before(self, symbol: &str) -> bool {
		matches!(self, Self::French) && matches!(symbol, "!" | "?" | ":" | ";")
	}
}

#[derive(Debug)]
pub struct Profile {
	pub layout: &'static Layout,
	pub languages: Vec<&'static Language>,
	pub spacing: SpacingRules,
	corrector: OnceLock<Corrector>,
	async_loading: bool,
}

/// A single-token spell check: whether the token is a known word and the
/// replacement candidates, cased like the token.
pub struct SpellSuggestion {
	pub known: bool,
	pub suggestions: Vec<String>,
}

impl Profile {
	pub fn new(layout: &'static Layout, languages: Vec<&'static Language>) -> Self {
		let spacing = if languages.iter().any(|language| language.id == "fr") {
			SpacingRules::French
		} else {
			SpacingRules::Latin
		};
		Profile {
			layout,
			languages,
			spacing,
			corrector: OnceLock::new(),
			async_loading: false,
		}
	}

	pub fn from_ids(layout_id: &str, language_ids: &[&str]) -> Option<Self> {
		let layout = layout::find(layout_id)?;
		let mut languages = Vec::with_capacity(language_ids.len());
		for id in language_ids {
			let language = language::find(id)?;
			if !languages
			. iter()
			. any(|existing: &&Language| std::ptr::eq(*existing, language))
			{
				languages.push(language);
			}
		}
		if languages.is_empty() {
			return None;
		}
		Some(Self::new(layout, languages))
	}

	pub fn default_profile() -> Self {
		Self::new(&layout::AZERTY, vec![&language::FRENCH])
	}

	pub fn same_as(&self, other: &Profile) -> bool {
		std::ptr::eq(self.layout, other.layout)
			&& self.languages.len() == other.languages.len()
			&& self
			. languages
			. iter()
			. zip(&other.languages)
			. all(|(a, b)| std::ptr::eq(*a, *b))
	}

	/// True when keys are jamo and the engine should compose Hangul syllables.
	pub fn hangul(&self) -> bool {
		self.layout.script == crate::script::Script::Hangul
	}

	/// Enable non-blocking dictionary loading. Must be set before the first
	/// suggestion lookup, which is when the corrector is created.
	pub fn set_async_loading(&mut self, enabled: bool) {
		self.async_loading = enabled;
	}

	pub(crate) fn async_loading(&self) -> bool {
		self.async_loading
	}

	/// Start loading the active languages' dictionaries in the background.
	pub fn start_loading(&self) {
		if !self.async_loading {
			return;
		}
		let mut claimed = Vec::new();
		for language in &self.languages {
			if language.dictionary.begin_load() {
				claimed.push(*language);
			}
		}
		if claimed.is_empty() {
			return;
		}
		std::thread::spawn(move || {
			for language in claimed {
				language.dictionary.load_now();
			}
		});
	}

	/// True while at least one active language dictionary is being built.
	pub fn is_loading(&self) -> bool {
		self.async_loading && (
			self
			. languages
			. iter()
			. any(|language| language.dictionary.is_loading())
		)
	}

	pub(crate) fn corrector(&self) -> &Corrector {
		self.corrector.get_or_init(|| Corrector::new(self))
	}

	pub fn suggest(&self, typed: &str) -> Suggestion {
		self.corrector().suggest(typed)
	}

	pub fn suggest_with_personal(
		&self,
		typed: &str,
		personal: &PersonalLexicon,
	) -> Suggestion {
		self.corrector().suggest_with_personal(typed, personal)
	}

	pub fn suggest_with_context(
		&self,
		typed: &str,
		personal: &PersonalLexicon,
		context: &SuggestContext,
	) -> Suggestion {
		self.corrector().suggest_with_context(typed, personal, context)
	}

	#[cfg(feature = "calibration")]
	pub fn calibration_decision(
		&self,
		typed: &str,
		personal: &PersonalLexicon,
		context: &SuggestContext,
	) -> crate::correction::CalibrationDecision {
		self.corrector().calibration_decision(typed, personal, context)
	}

	/// Dev-only: production context log probability for one word.
	#[cfg(feature = "calibration")]
	pub fn context_log(&self, context: &SuggestContext, word: &str) -> f32 {
		self.corrector().context_log(context, word)
	}

	/// Dev-only: whether the context model lists the word.
	#[cfg(feature = "calibration")]
	pub fn context_listed(&self, context: &SuggestContext, word: &str) -> bool {
		self.corrector().context_listed(context, word)
	}

	/// Correction candidates for one token, with no typing state behind them.
	/// Used by the Android spell checker service. `known` reports an exact
	/// dictionary hit; the candidates never repeat the token itself.
	pub fn spell_suggest(&self, typed: &str, limit: usize) -> SpellSuggestion {
		let lower = typed.to_lowercase();
		let known = self.corrector().is_known(&lower);
		let suggestion = self.suggest(typed);
		let mut suggestions: Vec<String> = (
			suggestion
			. candidates
			. iter()
			. filter(|candidate| candidate.text.to_lowercase() != lower)
			. map(|candidate| crate::engine::apply_case(typed, &candidate.text))
			. collect()
		);
		suggestions.truncate(limit);
		SpellSuggestion {
			known,
			suggestions,
		}
	}
}

impl Default for Profile {
	fn default() -> Self {
		Self::default_profile()
	}
}

pub fn default_profile() -> &'static Profile {
	static DEFAULT: OnceLock<Profile> = OnceLock::new();
	DEFAULT.get_or_init(Profile::default_profile)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn default_profile_uses_azerty_and_french() {
		let profile = Profile::default_profile();
		assert_eq!(profile.layout.id, "azerty");
		assert_eq!(profile.languages.len(), 1);
		assert_eq!(profile.languages[0].id, "fr");
		assert_eq!(profile.spacing, SpacingRules::French);
	}

	#[test]
	fn profiles_are_built_from_ids() {
		let profile = Profile::from_ids("azerty", &["fr"]).unwrap();
		assert_eq!(profile.layout.id, "azerty");
		assert_eq!(profile.languages[0].id, "fr");
		assert!(Profile::from_ids("missing", &["fr"]).is_none());
		assert!(Profile::from_ids("azerty", &["missing"]).is_none());
		assert!(Profile::from_ids("azerty", &[]).is_none());
	}

	#[test]
	fn french_profile_uses_french_spacing() {
		let profile = Profile::new(&layout::AZERTY, vec![&language::FRENCH]);
		assert_eq!(profile.spacing, SpacingRules::French);
	}

	#[test]
	fn english_profile_uses_latin_spacing() {
		let profile = Profile::new(&layout::AZERTY, vec![&language::ENGLISH]);
		assert_eq!(profile.spacing, SpacingRules::Latin);
	}
}
