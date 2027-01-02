//! Environment-variable switches used by the renderer.
//!
//! Behavioural switches and output options are read through these helpers so
//! every hook is visible in one place.

use std::str::FromStr;

pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

pub fn flag(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

pub fn parse<T: FromStr>(name: &str) -> Option<T> {
    var(name).and_then(|v| v.parse().ok())
}

pub fn var_or(name: &str, default: &str) -> String {
    var(name).unwrap_or_else(|| default.to_string())
}
