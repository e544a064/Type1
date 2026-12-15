//! Rough timing for the main suggestion paths.
//!
//! Run with:
//!
//! ```text
//! cargo run --release --features profiling --example bench_suggest
//! ```

use std::time::Instant;

use type1_core::correction::SuggestContext;
use type1_core::personal::PersonalLexicon;
use type1_core::profiling;
use type1_core::Profile;

fn print_phases(count: usize, total_ms: f64) {
	let stats = profiling::take();
	let mut accounted = 0.0;
	for stat in stats {
		let ms = stat.nanos as f64 / 1_000_000.0 / count as f64;
		accounted += ms;
		println!("  {:<20} {ms:7.3} ms", stat.name);
	}
	println!("  {:<20} {:7.3} ms", "other", total_ms - accounted);
}

fn run(name: &str, layout: &str, languages: &[&str], tokens: &[&str], rounds: usize) {
	let profile = Profile::from_ids(layout, languages).expect("profile");
	// Warm the dictionary indexes and the corrector.
	for token in tokens {
		let _ = profile.suggest(token);
	}
	profiling::reset();
	let start = Instant::now();
	let mut count = 0usize;
	for _ in 0..rounds {
		for token in tokens {
			let _ = profile.suggest(token);
			count += 1;
		}
	}
	let elapsed = start.elapsed();
	let total_ms = elapsed.as_secs_f64() * 1000.0 / count as f64;
	println!(
		"{name}: {total_ms:.3} ms/suggestion over {count} calls"
	);
	print_phases(count, total_ms);
}

fn run_context(
	name: &str,
	layout: &str,
	languages: &[&str],
	tokens: &[&str],
	previous: &[&str],
	question: bool,
	rounds: usize,
) {
	let profile = Profile::from_ids(layout, languages).expect("profile");
	let personal = PersonalLexicon::default();
	let previous: Vec<String> = previous.iter().map(|word| word.to_string()).collect();
	let context = SuggestContext {
		previous: &previous,
		sentence_start: previous.is_empty(),
		question,
		rerank_apply: true,
	};
	for token in tokens {
		let _ = profile.suggest_with_context(token, &personal, &context);
	}
	profiling::reset();
	let start = Instant::now();
	let mut count = 0usize;
	for _ in 0..rounds {
		for token in tokens {
			let _ = profile.suggest_with_context(token, &personal, &context);
			count += 1;
		}
	}
	let elapsed = start.elapsed();
	let total_ms = elapsed.as_secs_f64() * 1000.0 / count as f64;
	println!("{name}: {total_ms:.3} ms/suggestion over {count} calls");
	print_phases(count, total_ms);
}

fn main() {
	run(
		"en typos",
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
		],
		200,
	);
	run("en known", "qwerty", &["en"], &["hello", "keyboard"], 300);
	run(
		"fr typos",
		"azerty",
		&["fr"],
		&["bonjor", "magnifiqe", "ecole", "taipe", "jai", "vqjmd"],
		200,
	);
	run("fr known", "azerty", &["fr"], &["bonjour", "clavier"], 300);
	run(
		"es typos",
		"qwerty",
		&["es"],
		&["manana", "tambien", "corazon", "increible"],
		150,
	);
	run("es known", "qwerty", &["es"], &["hola", "cielo", "teclado"], 300);
	run(
		"ko typos",
		"sebeolsik",
		&["ko"],
		&["한굴", "앳여요", "댈개"],
		100,
	);
	run("ko known", "sebeolsik", &["ko"], &["한국", "사람", "안녕"], 200);
	run_context(
		"en context typos",
		"qwerty",
		&["en"],
		&["breathtakng", "recieve", "teh", "thier", "ndppl"],
		&["this", "is"],
		false,
		200,
	);
	run_context(
		"en context known",
		"qwerty",
		&["en"],
		&["hello", "keyboard"],
		&["this", "is"],
		false,
		300,
	);
	run_context(
		"fr context typos",
		"azerty",
		&["fr"],
		&["bonjor", "magnifiqe", "ecole", "taipe", "jai", "vqjmd"],
		&["ce", "est"],
		false,
		200,
	);
	run_context(
		"es context known",
		"qwerty",
		&["es"],
		&["hola", "cielo", "teclado"],
		&["como", "esta"],
		true,
		200,
	);
}
