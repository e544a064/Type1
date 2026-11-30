use serde_json::Value;
use type1_core::{Action, Engine, Profile};

fn italian_profile() -> Profile {
	Profile::from_ids("qwerty", &["it"]).unwrap()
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
fn italian_is_in_the_language_catalog() {
	let json: Value = serde_json::from_str(&type1_core::language::catalog_json()).unwrap();
	let italian = (
		json
		. as_array()
		. unwrap()
		. iter()
		. find(|entry| entry["id"] == "it")
		. expect("Italian is missing from the language catalog")
	);
	assert_eq!(italian["label"], "Italiano");
}

#[test]
fn italian_accentless_forms_reach_accented_words() {
	let profile = italian_profile();
	for (typed, expected) in [
		("perche", "perché"),
		("citta", "città"),
		("piu", "più"),
		("cosi", "così"),
		("pero", "però"),
	] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn italian_spelling_typos_are_suggested() {
	let profile = italian_profile();
	for (typed, expected) in [("italaino", "italiano"), ("mangaire", "mangiare")] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn italian_accents_are_available_from_the_key_popup() {
	let mut engine = Engine::new();
	assert!(engine.set_profile_ids("qwerty", &["it"]));
	let json: Value = serde_json::from_str(&engine.render_json()).unwrap();
	let letter = |id: &str| -> Value {
		json["letters"]
		. as_array()
		. unwrap()
		. iter()
		. find(|letter| letter["id"] == id)
		. unwrap()
		. clone()
	};
	assert!(letter("i")["alts"].as_array().unwrap().iter().any(|alt| alt == "ì"));
	assert!(letter("o")["alts"].as_array().unwrap().iter().any(|alt| alt == "ò"));
}

#[test]
fn italian_missing_apostrophes_are_restored() {
	let profile = italian_profile();
	for (typed, expected) in [
		("lamore", "l'amore"),
		("lidea", "l'idea"),
		("lacqua", "l'acqua"),
		("lha", "l'ha"),
		("daccordo", "d'accordo"),
		("unidea", "un'idea"),
		("unamica", "un'amica"),
		("unora", "un'ora"),
		("ununiversita", "un'università"),
		("dellacqua", "dell'acqua"),
		("alluniversita", "all'università"),
		("questanno", "quest'anno"),
		("quelluomo", "quell'uomo"),
		("tuttaltro", "tutt'altro"),
		("anchio", "anch'io"),
		("mezzora", "mezz'ora"),
		("nessunaltra", "nessun'altra"),
		("granduomo", "grand'uomo"),
	] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn italian_elided_verb_forms_are_suggested() {
	let profile = italian_profile();
	for (typed, expected) in [
		("dove", "dov'è"),
		("come", "com'è"),
		("cose", "cos'è"),
		("ce", "c'è"),
		("cera", "c'era"),
		("se", "s'è"),
	] {
		let texts = candidate_texts(&profile, typed);
		assert!(
			texts.iter().any(|text| text == expected),
			"{typed}: got {texts:?}"
		);
	}
}

#[test]
fn italian_elision_is_applied_at_a_word_boundary() {
	let mut engine = Engine::new();
	engine.set_input_type(0x0000_0001, 0);
	assert!(engine.set_profile_ids("qwerty", &["it"]));
	for key in ["l", "a", "m", "o", "r", "e"] {
		engine.on_key(key);
	}
	assert_eq!(
		engine.on_key("space"),
		vec![
			Action::DeleteChars(6),
			Action::Commit("l'amore".into()),
			Action::Commit(" ".into()),
		]
	);
}

#[test]
fn italian_accent_is_suggested_at_a_word_boundary() {
	let mut engine = Engine::new();
	engine.set_input_type(0x0000_0001, 0);
	assert!(engine.set_profile_ids("qwerty", &["it"]));
	for key in ["p", "e", "r", "c", "h", "e"] {
		engine.on_key(key);
	}
	let json: Value = serde_json::from_str(&engine.render_json()).unwrap();
	let suggestions: Vec<&str> = (
		json["suggestions"]
		. as_array()
		. unwrap()
		. iter()
		. map(|value| value.as_str().unwrap())
		. collect()
	);
	assert!(
		suggestions.contains(&"perché"),
		"expected perché in {suggestions:?}"
	);
	// `perche` is itself a known word in wordfreq, so the boundary keeps it.
	assert_eq!(engine.on_key("space"), vec![Action::Commit(" ".into())]);
}
