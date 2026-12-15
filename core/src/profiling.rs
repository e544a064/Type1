//! Opt-in timing for the suggestion pipeline.
//!
//! Built only with the `profiling` feature and used by
//! `examples/bench_suggest.rs`; production builds compile the phase hooks out.

use std::cell::RefCell;
use std::time::Duration;

/// Instrumented stages of one suggestion. The order is the display order.
#[derive(Clone, Copy)]
pub(crate) enum Phase {
	Candidates = 0,
	KnownElisions = 1,
	KnownInsertions = 2,
	KnownDeletions = 3,
	Neighbour = 4,
	Alias = 5,
	Personal = 6,
	AggressiveElisions = 7,
	Contractions = 8,
	LastResort = 9,
}

const PHASE_COUNT: usize = 10;

const NAMES: [&str; PHASE_COUNT] = [
	"candidates",
	"known elisions",
	"known insertions",
	"known deletions",
	"neighbour",
	"alias",
	"personal",
	"aggressive elisions",
	"contractions",
	"last resort",
];

#[derive(Clone, Copy, Default)]
struct Accumulator {
	nanos: u128,
	calls: u64,
}

/// One row of a profiling snapshot.
pub struct PhaseStat {
	pub name: &'static str,
	pub nanos: u128,
	pub calls: u64,
}

thread_local! {
	static ACCUMULATOR: RefCell<[Accumulator; PHASE_COUNT]> =
		RefCell::new([Accumulator::default(); PHASE_COUNT]);
}

pub(crate) fn record(phase: Phase, elapsed: Duration) {
	ACCUMULATOR.with(|cell| {
		let mut values = cell.borrow_mut();
		let slot = &mut values[phase as usize];
		slot.nanos += elapsed.as_nanos();
		slot.calls += 1;
	});
}

/// Clear the counters before a timed loop.
pub fn reset() {
	ACCUMULATOR.with(|cell| {
		*cell.borrow_mut() = [Accumulator::default(); PHASE_COUNT];
	});
}

/// Read and clear the counters. Phases with no calls are omitted.
pub fn take() -> Vec<PhaseStat> {
	ACCUMULATOR.with(|cell| {
		let mut values = cell.borrow_mut();
		let rows = (
			NAMES
			. iter()
			. enumerate()
			. filter_map(|(index, name)| {
				let slot = &values[index];
				(slot.calls > 0).then_some(PhaseStat {
					name,
					nanos: slot.nanos,
					calls: slot.calls,
				})
			})
			. collect()
		);
		*values = [Accumulator::default(); PHASE_COUNT];
		rows
	})
}
