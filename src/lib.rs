//! The OS object of the format `deb`. Pattern: Strategy ([`Deb`] behind `OsBackend`, key `deb`).
//!
//! One responsibility: the format. Hand the staged, verified bytes to `apt-get`, ask the system what is installed and which
//! package a file belongs to, remove a package again. The person confirms root themselves: `pkexec` asks for it, we never
//! see a password. No catalog, no signature decision, no commands on the PATH, no menu entries.
#![deny(missing_docs)]
#![allow(clippy::result_large_err)] // the refusal of the contract, returned as it is

mod backend;
mod commander;
mod deb;
mod private;

pub use deb::Deb;

#[cfg(all(test, unix))]
mod restore_tests;
#[cfg(all(test, unix))]
mod test_kit;
#[cfg(all(test, unix))]
mod tests;
