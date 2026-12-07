//! Pattern: Strategy - the format `deb` behind `SystemFormat` ([`DebFormat`]): the lines for `dpkg` and `apt-get`, and
//! reading what they answer.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use fs_interfaces::module::Refusal;
use fs_kernel_catalogs::software::{PackageName, Version};
use fs_lib_package_command::{Prepared, State, SystemFormat, Together, refusal};
use fs_lib_system_program::{Commander, Ended, PrivateFile, run_as_root};

const DPKG: &str = "/usr/bin/dpkg";
const QUERY: &str = "/usr/bin/dpkg-query";
const READ: &str = "/usr/bin/dpkg-deb";
const APT: &str = "/usr/bin/apt-get";

fn failed(detail: &str) -> Refusal {
    refusal("failed", 500, detail)
}

fn succeeded(program: &str, ended: &Ended) -> Result<(), Refusal> {
    if ended.code == Some(0) {
        return Ok(());
    }
    let code = ended
        .code
        .map_or_else(|| "signal".to_owned(), |c| c.to_string());
    Err(failed(&format!("{program} {code}: {}", ended.error_text())))
}

/// The upstream part of a full deb version `[epoch:]upstream[-revision]`: what `source:Upstream-Version` says of an
/// installed package.
fn upstream(full: &str) -> &str {
    let rest = match full.split_once(':') {
        Some((epoch, rest)) if epoch.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => full,
    };
    rest.rsplit_once('-').map_or(rest, |(upstream, _)| upstream)
}

/// The two lines `dpkg-deb -f <file> Package Version` writes, in the order of the control file; each exactly once.
fn fields(out: &str) -> Option<(&str, &str)> {
    let (mut name, mut version) = (None, None);
    for line in out.lines() {
        let (field, value) = line.split_once(": ")?;
        let slot = match field {
            "Package" => &mut name,
            "Version" => &mut version,
            _ => return None,
        };
        if slot.replace(value.trim()).is_some() {
            return None;
        }
    }
    Some((name?, version?))
}

/// How `dpkg` and `apt-get` are spoken to.
pub(crate) struct DebFormat {
    dir: PathBuf,
    commander: Box<dyn Commander>,
}

impl std::fmt::Debug for DebFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DebFormat")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl DebFormat {
    pub(crate) fn new(dir: &Path, commander: Box<dyn Commander>) -> Self {
        Self {
            dir: dir.to_owned(),
            commander,
        }
    }

    fn ask(&self, program: &str, args: &[&str]) -> Result<Ended, Refusal> {
        self.commander.run(program, args).map_err(|e| failed(&e.0))
    }

    fn apt(&self, args: &[&str]) -> Result<(), Refusal> {
        let ended = run_as_root(self.commander.as_ref(), APT, args).map_err(|e| failed(&e.0))?;
        succeeded("apt-get", &ended)
    }

    /// ONE run of `apt-get` for all `files`: one transaction of the system, one confirmation.
    fn install_files(&self, files: &[&str]) -> Result<(), Refusal> {
        let mut args = vec!["install", "-y", "--no-remove"];
        args.extend_from_slice(files);
        self.apt(&args)
    }

    pub(crate) fn owner_of(&self, path: &Path) -> Option<String> {
        let path = std::path::absolute(path).ok()?;
        let ended = self.ask(DPKG, &["-S", path.to_str()?]).ok()?;
        let text = ended.out.trim();
        (ended.code == Some(0) && !text.is_empty()).then(|| text.to_owned())
    }
}

impl Together for DebFormat {
    fn install(&self, files: &[&OsStr]) -> Result<(), Refusal> {
        let files = files
            .iter()
            .map(|f| f.to_str().ok_or_else(|| failed("path-not-utf8")))
            .collect::<Result<Vec<_>, _>>()?;
        self.install_files(&files)
    }
}

impl SystemFormat for DebFormat {
    /// The status says it: `ii` is installed, `rc` is removed with its configuration left behind (not installed),
    /// anything between (half installed, not configured) is there with a version that does not count.
    fn state(&self, name: &PackageName) -> Result<State, Refusal> {
        let args = [
            "-W",
            "-f=${db:Status-Abbrev}|${source:Upstream-Version}\n",
            name.as_str(),
        ];
        let ended = self.ask(QUERY, &args)?;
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
            _ => Err(failed(&format!("dpkg-query: {}", ended.error_text()))),
        }
    }

    fn prepare<'a>(
        &'a self,
        _: &PackageName,
        bytes: &[u8],
    ) -> Result<Box<dyn Prepared + 'a>, Refusal> {
        let file =
            PrivateFile::write(&self.dir, "deb", bytes).map_err(|e| failed(&e.to_string()))?;
        Ok(Box::new(Waiting { of: self, file }))
    }

    /// Only a name that is installed exactly so comes here (`apt-get` would read an unknown name with a `.` as a pattern
    /// and remove everything that matches).
    fn together(&self) -> Option<&dyn Together> {
        Some(self)
    }

    fn remove(&self, name: &PackageName) -> Result<(), Refusal> {
        self.apt(&["remove", "-y", name.as_str()])
    }
}

/// A `deb` file that waits in the private folder; dropping it removes the file.
struct Waiting<'a> {
    of: &'a DebFormat,
    file: PrivateFile,
}

impl Waiting<'_> {
    fn path(&self) -> Result<&str, Refusal> {
        self.file
            .path()
            .to_str()
            .ok_or_else(|| failed("path-not-utf8"))
    }
}

impl Prepared for Waiting<'_> {
    fn holds(&self) -> Result<(String, Option<Version>), Refusal> {
        let ended = self
            .of
            .ask(READ, &["-f", self.path()?, "Package", "Version"])?;
        succeeded("dpkg-deb", &ended)?;
        let (name, version) = fields(&ended.out).ok_or_else(|| failed("unreadable-package"))?;
        Ok((name.to_owned(), Version::parse(upstream(version))))
    }

    /// `apt-get` treats an argument that contains a `/` as a file; the private file has an absolute path.
    /// `--no-remove`: unlike dnf, apt would otherwise take conflicting packages away without asking.
    fn install(&self) -> Result<(), Refusal> {
        self.of.install_files(&[self.path()?])
    }

    fn operand(&self) -> Option<&OsStr> {
        Some(self.file.path().as_os_str())
    }
}
