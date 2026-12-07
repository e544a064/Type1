//! Stateless single-token spell checking, the API behind the Android
//! SpellCheckerService.

use type1_core::Profile;

#[test]
fn spell_suggest_returns_cased_candidates() {
	let profile = Profile::from_ids("azerty", &["fr"]).unwrap();
	let result = profile.spell_suggest("dkre", 5);
	assert!(!result.known);
	assert_eq!(result.suggestions.first().map(String::as_str), Some("dire"));
	let capitalized = profile.spell_suggest("Dkre", 5);
	assert_eq!(
		capitalized.suggestions.first().map(String::as_str),
		Some("Dire")
	);
	let loud = profile.spell_suggest("DKRE", 5);
	assert_eq!(loud.suggestions.first().map(String::as_str), Some("DIRE"));
}

#[test]
fn spell_suggest_marks_known_words_and_respects_the_limit() {
	let profile = Profile::from_ids("azerty", &["fr"]).unwrap();
	let known = profile.spell_suggest("bonjour", 8);
	assert!(known.known);
	assert!(known.suggestions.iter().all(|text| text != "bonjour"));
	let capped = profile.spell_suggest("dkre", 0);
	assert!(capped.suggestions.is_empty());
	// Typed apostrophes are never re-corrected; elisions such as `j'ai` are
	// rebuilt rather than stored, so the exact lookup misses them and the
	// service treats them as non-typos itself.
	let apostrophe = profile.spell_suggest("j'ai", 5);
	assert!(!apostrophe.known);
	assert!(apostrophe.suggestions.is_empty());
}

#[test]
fn spell_suggest_works_for_korean() {
	let profile = Profile::from_ids("sebeolsik", &["ko"]).unwrap();
	let result = profile.spell_suggest("댈개", 18);
	assert!(!result.known);
	assert!(result.suggestions.contains(&"딸기".to_string()));
}
