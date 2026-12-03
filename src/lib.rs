//! Shared code for the TURZX/Turing Rev C LCD dashboard and its settings UI.

pub mod canvas;
pub mod config;
pub mod lcd;
pub mod metrics;
pub mod skins;
pub mod stats;

pub use config::Config;
pub use skins::{Skin, Ui};
