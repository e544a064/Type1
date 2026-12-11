//! Type1 keyboard core.
//!
//! The core owns everything that is not platform specific: key layout, pages,
//! shift and capitalisation, French spacing rules. The Android layer only draws
//! what [`Engine::render_json`] returns and applies the [`Action`]s it gets back.
//!
//! Porting to another platform means writing a new UI + FFI shim; this crate
//! stays untouched.

pub mod action;
pub mod context;
pub mod correction;
pub mod dictionary;
pub mod engine;
pub mod hangul;
pub mod json;
pub mod language;
pub mod layout;
pub mod lexicon;
pub mod personal;
pub mod profile;
pub mod script;

#[cfg(feature = "profiling")]
pub mod profiling;

#[cfg(feature = "calibration_apply")]
mod calibration_model;

mod ffi;

pub use action::{Action, ImeActionKind};
pub use engine::{CapsMode, Engine};
pub use language::Language;
pub use layout::{Layout, Page, ShiftState};
pub use personal::{PersonalLexicon, PersonalWord};
pub use profile::{Profile, SpacingRules};
pub use script::Script;
