//! Pattern: Facade - the `deb` object of this system ([`Deb`]): the rules of the library around the format.

use std::path::Path;
use std::sync::Arc;

use fs_kernel_catalogs::software::{PackageName, Version};
use fs_kernel_signing::Stage;
use fs_lib_package_command::{Bounds, Native, State, SystemFormat};
use fs_lib_system_program::{Commander, SystemCommander};

use crate::format::DebFormat;

/// The `deb` object of this system.
///
/// `apt-get` works on the system; there is no tree of our own. Going back to an older version is the person's decision,
/// it is never done silently. A running `apt-get` cannot be cancelled.
///
/// The caller holds the package lock: two writes for one package at the same time are not guarded here.
#[derive(Debug)]
pub struct Deb(pub(crate) Native<DebFormat>);

impl Deb {
    /// The object of this system. `dir` is a private folder for the file handed to `apt-get`; `stage` is where the
    /// checked bytes of a package wait.
    #[must_use]
    pub fn new(dir: &Path, stage: Arc<dyn Stage>) -> Self {
        Self::with_commander(dir, stage, Box::new(SystemCommander))
    }

    /// The same object taking transactions within `bounds`, the numbers of its profile. Without this it takes none.
    #[must_use]
    pub fn collecting(self, bounds: Bounds) -> Self {
        Self(self.0.collecting(bounds))
    }

    pub(crate) fn with_commander(
        dir: &Path,
        stage: Arc<dyn Stage>,
        commander: Box<dyn Commander>,
    ) -> Self {
        Self(Native::new(DebFormat::new(dir, commander), stage))
    }

    /// The version of the installed deb called `name` (upstream part, without the `-1` revision; `0.1.0~rc.6` is read as
    /// `0.1.0-rc.6`), if there is one.
    #[must_use]
    pub fn installed_version(&self, name: &PackageName) -> Option<Version> {
        match self.0.format().state(name) {
            Ok(State::Present(version)) => version,
            Ok(State::Absent) | Err(_) => None,
        }
    }

    /// Which installed deb the file belongs to (the line of `dpkg -S`); `None` when none does or `dpkg` cannot say.
    /// A cross-check, never to be believed over a list of our own.
    #[must_use]
    pub fn owner_of(&self, path: &Path) -> Option<String> {
        self.0.format().owner_of(path)
    }
}
