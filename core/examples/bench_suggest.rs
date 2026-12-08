//! Rough timing for the main suggestion paths.
//!
//! Run with:
//!
//! ```text
//! cargo run --release --example bench_suggest
//! ```

use std::time::Instant;

use type1_core::Profile;

fn run(name: &str, layout: &str, languages: &[&str], tokens: &[&str], rounds: usize) {
	let profile = Profile::from_ids(layout, languages).expect("profile");
	// Warm the dictionary indexes and the corrector.
	for token in tokens {
		let _ = profile.suggest(token);
	}
	let start = Instant::now();
	let mut count = 0usize;
	for _ in 0..rounds {
		for token in tokens {
			let _ = profile.suggest(token);
			count += 1;
		}
	}
	let elapsed = start.elapsed();
	println!(
		"{name}: {:.3} ms/suggestion over {count} calls",
		elapsed.as_secs_f64() * 1000.0 / count as f64
	);
}

fn main() {
	run(
		"en",
		"qwerty",
		&["en"],
		&[
			"breathtakng",
			"recieve",
			"seperate",
			"definately",
			"teh",
			"thier",
			"ndppl",
			"hello",
			"keyboard",
		],
		200,
	);
	run(
		"fr",
		"azerty",
		&["fr"],
		&[
			"bonjor",
			"magnifiqe",
			"ecole",
			"taipe",
			"jai",
			"vqjmd",
			"bonjour",
			"clavier",
		],
		200,
	);
	run(
		"es",
		"qwerty",
		&["es"],
		&["hola", "manana", "cielo", "increible", "teclado"],
		100,
	);
	run(
		"ko",
		"sebeolsik",
		&["ko"],
		&["한굴", "한국", "앳여요", "사람", "안녕"],
		50,
	);
}
