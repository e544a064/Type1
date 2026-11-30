use type1_core::{Action, Engine, Profile};

fn french_profile() -> Profile {
	Profile::from_ids("azerty", &["fr"]).unwrap()
}

fn candidate_texts(profile: &Profile, typed: &str) -> Vec<String> {
	profile
		. suggest(typed)
		. candidates
		. into_iter()
		.map(|candidate| candidate.text)
		.collect()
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
	] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn a_nearby_short_elision_survives_a_key_slip() {
	let profile = french_profile();
	let texts = candidate_texts(&profile, "uy");
	assert!(texts.iter().any(|text| text == "n'y"), "uy: got {texts:?}");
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
