// Backend completion messages deliberately transfer one full download record
// to the actor exactly once. The bounded actor limits in-flight completions.
#![allow(clippy::large_enum_variant)]

include!("runtime_core.rs");

#[cfg(test)]
#[path = "runtime_recovery_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "runtime_critical_tests.rs"]
mod critical_tests;

#[cfg(test)]
#[path = "runtime_hardening_tests.rs"]
mod hardening_tests;
