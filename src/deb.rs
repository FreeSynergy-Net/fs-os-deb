//! Pattern: Strategy (the way of installing a `deb`, through `apt-get`); see [`Deb`].

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fs_interfaces::module::{Refusal, Value};
use fs_kernel_catalogs::software::{PackageName, Version};
use fs_kernel_signing::{Digest, Stage, Staged, Verified};
use sha2::Digest as _;

use crate::backend::refusal;
use crate::commander::{Commander, Ended, SystemCommander};
use crate::private::write_private;

/// The `ID`/`ID_LIKE` words of the systems that bring `apt-get`.
const FAMILY: &[&str] = &["debian", "ubuntu"];

/// What the system has under a package name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum State {
    /// Not installed.
    Absent,
    /// Installed; `None` when its version cannot be read as one of ours (or several are installed).
    Present(Option<Version>),
}

/// The `deb` object of this system.
///
/// `apt-get` works on the system; there is no tree of our own. Going back to an older version is the person's decision,
/// it is never done silently. A running `apt-get` cannot be cancelled.
///
/// The caller holds the package lock: two writes for one package at the same time are not guarded here.
pub struct Deb {
    dir: PathBuf,
    stage: Arc<dyn Stage>,
    commander: Box<dyn Commander>,
    /// Per package: what this object itself replaced at the last switch. Only in memory: a way back belongs to the same
    /// run, and without the fact nothing is ever taken away.
    replaced: Mutex<BTreeMap<String, State>>,
}

impl std::fmt::Debug for Deb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deb")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

fn failed(detail: &str) -> Refusal {
    refusal("failed", 500, detail)
}

fn cancelled() -> Refusal {
    refusal("cancelled", 409, "cancelled")
}

/// The bytes that will be installed are the bytes the proof is about.
fn proven(proof: &Verified, bytes: &[u8]) -> Result<(), Refusal> {
    use std::fmt::Write;
    let hex = sha2::Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
    if Digest::parse(&hex).is_ok_and(|d| &d == proof.digest()) {
        Ok(())
    } else {
        Err(refusal(
            "refused",
            403,
            "the bytes are not the ones that were verified",
        ))
    }
}

fn succeeded(program: &str, ended: &Ended) -> Result<(), Refusal> {
    if ended.code == Some(0) {
        return Ok(());
    }
    let code = ended
        .code
        .map_or_else(|| "signal".to_owned(), |c| c.to_string());
    Err(failed(&format!("{program} {code}: {}", ended.err.trim())))
}

impl Deb {
    /// The object of this system. `dir` is a private folder for the file handed to `apt-get`; `stage` is where the checked
    /// bytes of a package wait.
    #[must_use]
    pub fn new(dir: &Path, stage: Arc<dyn Stage>) -> Self {
        Self::with_commander(dir, stage, Box::new(SystemCommander))
    }

    pub(crate) fn with_commander(
        dir: &Path,
        stage: Arc<dyn Stage>,
        commander: Box<dyn Commander>,
    ) -> Self {
        Self {
            dir: dir.to_owned(),
            stage,
            commander,
            replaced: Mutex::default(),
        }
    }

    pub(crate) fn stage(&self) -> &dyn Stage {
        self.stage.as_ref()
    }

    fn facts(&self) -> MutexGuard<'_, BTreeMap<String, State>> {
        self.replaced.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What this object replaced under `name`; `None`: it knows nothing.
    pub(crate) fn replaced(&self, name: &PackageName) -> Option<State> {
        self.facts().get(name.as_str()).cloned()
    }

    fn keep(&self, name: &PackageName, fact: Option<State>) {
        match fact {
            Some(state) => self.facts().insert(name.as_str().to_owned(), state),
            None => self.facts().remove(name.as_str()),
        };
    }

    /// The fact is used up: after a way back or a removal.
    pub(crate) fn forget(&self, name: &PackageName) {
        self.keep(name, None);
    }

    /// Whether the facts of a host (`os-release.id`: the words of `ID` and `ID_LIKE`) name a system with `apt-get`.
    pub(crate) fn family(facts: &[Value]) -> bool {
        facts
            .iter()
            .filter(|f| f.path == "os-release.id")
            .flat_map(|f| f.text.split_whitespace())
            .any(|word| FAMILY.iter().any(|name| word.eq_ignore_ascii_case(name)))
    }

    /// The version of the installed deb called `name` (upstream part, without the `-1` revision; `0.1.0~rc.6` is read as
    /// `0.1.0-rc.6`), if there is one.
    #[must_use]
    pub fn installed_version(&self, name: &PackageName) -> Option<Version> {
        match self.state(name) {
            Ok(State::Present(version)) => version,
            Ok(State::Absent) | Err(_) => None,
        }
    }

    /// Which installed deb the file belongs to (the line of `dpkg -S`); `None` when none does or `dpkg` cannot say.
    /// A cross-check, never to be believed over a list of our own.
    #[must_use]
    pub fn owner_of(&self, path: &Path) -> Option<String> {
        let path = std::path::absolute(path).ok()?;
        let ended = self.commander.run("dpkg", &["-S", path.to_str()?]).ok()?;
        let text = ended.out.trim();
        (ended.code == Some(0) && !text.is_empty()).then(|| text.to_owned())
    }

    /// Asks `dpkg-query`. The status says it: `ii` is installed, `rc` is removed with its configuration left behind (not
    /// installed), anything between (half installed, not configured) is there with a version that does not count.
    ///
    /// # Errors
    /// `dpkg-query` could not be asked: that is never read as "not installed".
    pub(crate) fn state(&self, name: &PackageName) -> Result<State, Refusal> {
        let args = [
            "-W",
            "-f=${db:Status-Abbrev}|${source:Upstream-Version}\n",
            name.as_str(),
        ];
        let ended = self
            .commander
            .run("dpkg-query", &args)
            .map_err(|e| failed(&e))?;
        match ended.code {
            Some(0) => {
                let there: Vec<Option<Version>> = ended
                    .out
                    .lines()
                    .filter_map(|l| l.split_once('|'))
                    .filter_map(|(status, version)| match status.chars().nth(1) {
                        Some('n' | 'c') => None,
                        Some('i') => Some(Version::parse(version.trim())),
                        _ => Some(None),
                    })
                    .collect();
                Ok(match there.as_slice() {
                    [] => State::Absent,
                    [one] => State::Present(*one),
                    _ => State::Present(None),
                })
            }
            // dpkg-query answers 1 for "no packages found"
            Some(1) => Ok(State::Absent),
            _ => Err(failed(&format!("dpkg-query: {}", ended.err.trim()))),
        }
    }

    /// Installs the staged file with `pkexec apt-get install`. The bytes are measured here and written from this buffer; the
    /// file is removed afterwards. A withdrawal is the cancel, asked before writing and before `apt-get` starts.
    pub(crate) fn install(
        &self,
        name: &PackageName,
        version: Version,
        staged: &Staged,
    ) -> Result<(), Refusal> {
        if staged.withdrawn() {
            return Err(cancelled());
        }
        proven(staged.verified(), staged.bytes())?;
        let stem = format!("{}-{version}", name.as_str());
        let file = write_private(&self.dir, &stem, "deb", staged.bytes())
            .map_err(|e| failed(&e.to_string()))?;
        let result = self.hand_over(name, &file, staged);
        let _ = fs::remove_file(&file);
        result
    }

    /// Keeps what is replaced, then starts `apt-get`. A failed run that left the system as it was takes the fact back; one
    /// that changed it (or that cannot be asked about) keeps it, so the way back still knows what was there.
    fn hand_over(&self, name: &PackageName, file: &Path, staged: &Staged) -> Result<(), Refusal> {
        let file = file.to_str().ok_or_else(|| failed("path-not-utf8"))?;
        if staged.withdrawn() {
            return Err(cancelled());
        }
        // apt-get treats an argument that contains a `/` as a file; `write_private` makes the path absolute.
        // `--no-remove`: unlike dnf, apt would otherwise take conflicting packages away without asking.
        let args = ["apt-get", "install", "-y", "--no-remove", file];
        let before = self.state(name).ok();
        let earlier = self.replaced(name);
        self.keep(name, before.clone());
        let result = self
            .commander
            .run("pkexec", &args)
            .map_err(|e| failed(&e))
            .and_then(|ended| succeeded("apt-get", &ended));
        if result.is_err() && before.is_some() && self.state(name).ok() == before {
            self.keep(name, earlier);
        }
        result
    }

    /// `pkexec apt-get remove -y <name>`; the person's data is never touched. Only a name that is installed exactly so
    /// reaches `apt-get` (it would read an unknown name with a `.` as a pattern and remove everything that matches).
    pub(crate) fn remove(&self, name: &PackageName) -> Result<(), Refusal> {
        if self.state(name)? == State::Absent {
            return Err(refusal("not-found", 404, "not-installed"));
        }
        let ended = self
            .commander
            .run("pkexec", &["apt-get", "remove", "-y", name.as_str()])
            .map_err(|e| failed(&e))?;
        succeeded("apt-get", &ended)
    }
}
