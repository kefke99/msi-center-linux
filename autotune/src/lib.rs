//! Auto Tune: bibliotheek zonder eigen venster, die MSI Center gebruikt voor het tabblad.
//!
//! - `tune`    zoekt de beste instellingen (kent de hardware alleen via `Machine`)
//! - `hw`      de echte laptop: instellen, belasten en bewaken
//! - `store`   opgeslagen instellingen en crashbeveiliging
//! - `session` start het hulpprogramma vanuit een venster en leest de voortgang

pub mod cpu;
pub mod detect;
pub mod gpuload;
pub mod hw;
pub mod lang;
pub mod msr;
pub mod nvml;
pub mod session;
pub mod store;
pub mod tune;

use std::fs;
use std::path::Path;

pub fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

pub fn read_num(p: impl AsRef<Path>) -> Option<u64> {
    read(p)?.parse().ok()
}
