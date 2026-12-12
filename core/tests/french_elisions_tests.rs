use type1_core::{Action, Engine, Profile};

fn french_profile() -> Profile {
	Profile::from_ids("azerty", &["fr"]).unwrap()
}

fn candidate_texts(profile: &Profile, typed: &str) -> Vec<String> {
	profile
	. suggest(typed)
	. candidates
	. into_iter()
	. map(|candidate| candidate.text)
	. collect()
}

#[test]
fn ya_elision_is_applied() {
	let profile = french_profile();
	let suggestion = profile.suggest("ya");
	assert!(suggestion.apply, "ya should apply y'a");
	assert_eq!(
		suggestion.candidates.first().map(|candidate| candidate.text.as_str()),
		Some("y'a")
	);
}

#[test]
fn ya_restores_at_a_word_boundary() {
	let mut engine = Engine::new();
	engine.set_input_type(0x0000_0001, 0);
	assert!(engine.set_profile_ids("azerty", &["fr"]));
	engine.on_key("y");
	engine.on_key("a");
	assert_eq!(
		engine.on_key("space"),
		vec![
			Action::DeleteChars(2),
			Action::Commit("y'a".into()),
			Action::Commit(" ".into()),
		]
	);
}

#[test]
fn short_french_elisions_are_suggested() {
	let profile = french_profile();
	for (typed, expected) in [
		("dy", "d'y"),
		("ny", "n'y"),
		("jy", "j'y"),
		("na", "n'a"),
		("la", "l'a"),
		("ma", "m'a"),
		("ta", "t'a"),
		("sy", "s'y"),
		("ya", "y'a"),
	] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn d_un_elisions_are_suggested() {
	let profile = french_profile();
	for (typed, expected) in [
		("dun", "d'un"),
		("din", "d'un"),
		("dune", "d'une"),
	] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn d_un_restores_at_a_word_boundary() {
	let mut engine = Engine::new();
	engine.set_input_type(0x0000_0001, 0);
	assert!(engine.set_profile_ids("azerty", &["fr"]));
	for key in ["d", "u", "n"] {
		engine.on_key(key);
	}
	assert_eq!(
		engine.on_key("space"),
		vec![
			Action::DeleteChars(3),
			Action::Commit("d'un".into()),
			Action::Commit(" ".into()),
		]
	);
}

#[test]
fn english_abbreviation_does_not_hide_a_french_elision() {
	let profile = Profile::from_ids("azerty", &["fr", "en"]).unwrap();
	let suggestion = profile.suggest("hh");
	assert_eq!(
		suggestion.candidates.first().map(|candidate| candidate.text.as_str()),
		Some("n'y"),
		"hh in fr+en should still reach n'y: {:?}",
		suggestion
		. candidates
		. iter()
		. map(|candidate| candidate.text.as_str())
		. collect::<Vec<_>>()
	);
	assert!(suggestion.apply, "hh in fr+en should auto-apply n'y");
}

#[test]
fn a_nearby_short_elision_survives_a_key_slip() {
	let profile = french_profile();
	let texts = candidate_texts(&profile, "uy");
	assert!(texts.iter().any(|text| text == "n'y"), "uy: got {texts:?}");

	let suggestion = profile.suggest("nh");
	assert_eq!(
		suggestion.candidates.first().map(|candidate| candidate.text.as_str()),
		Some("n'y"),
		"nh should rank n'y first: {:?}",
		suggestion
		. candidates
		. iter()
		. map(|candidate| candidate.text.as_str())
		. collect::<Vec<_>>()
	);
	assert!(suggestion.apply, "nh should auto-apply n'y");

	let suggestion = profile.suggest("hh");
	assert_eq!(
		suggestion.candidates.first().map(|candidate| candidate.text.as_str()),
		Some("n'y"),
		"hh should rank n'y first: {:?}",
		suggestion
		. candidates
		. iter()
		. map(|candidate| candidate.text.as_str())
		. collect::<Vec<_>>()
	);
	assert!(suggestion.apply, "hh should auto-apply n'y");
}

#[test]
fn a_nearby_short_elision_is_applied_at_a_word_boundary() {
	let mut engine = Engine::new();
	engine.set_input_type(0x0000_0001, 0);
	assert!(engine.set_profile_ids("azerty", &["fr"]));
	engine.on_key("h");
	engine.on_key("h");
	assert_eq!(
		engine.on_key("space"),
		vec![
			Action::DeleteChars(2),
			Action::Commit("n'y".into()),
			Action::Commit(" ".into()),
		]
	);
}

#[test]
fn aujourdhui_restores_its_apostrophe() {
	let profile = french_profile();
	for typed in ["aujourdhui", "aujourdhuj"] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == "aujourd'hui"),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn aujourdhui_is_autocorrected_at_a_word_boundary() {
	let mut engine = Engine::new();
	engine.set_input_type(0x0000_0001, 0);
	assert!(engine.set_profile_ids("azerty", &["fr"]));
	for key in [
		"a", "u", "j", "o", "u", "r", "d", "h", "u", "i",
	] {
		engine.on_key(key);
	}
	assert_eq!(
		engine.on_key("space"),
		vec![
			Action::DeleteChars(10),
			Action::Commit("aujourd'hui".into()),
			Action::Commit(" ".into()),
		]
	);
}
