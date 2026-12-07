//! The OS object of the format `deb`. Pattern: Strategy ([`Deb`] behind `OsBackend`, key `deb`).
//!
//! One responsibility: the format. Ask `dpkg` what is installed, what a file holds and which package a path belongs to,
//! hand the file to `apt-get`, remove a package again. The person confirms root themselves: `pkexec` asks for it, we
//! never see a password. What a package command means (door, proof, way back, the file is what was asked) is
//! `fs-lib-package-command`; starting a program and the private file are `fs-lib-system-program`.
//! No catalog, no signature decision, no commands on the PATH, no menu entries.
#![deny(missing_docs)]
#![allow(clippy::result_large_err)] // the refusal of the contract, returned as it is

mod backend;
mod deb;
mod format;

pub use deb::Deb;

#[cfg(all(test, unix))]
mod test_kit;
#[cfg(all(test, unix))]
mod tests;
