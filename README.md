OBSOLETE: replaced by fs-os-linux. Kept only to analyse until fs-os-linux serves deb on a Debian system. Never build on it, never fix it.

# fs-os-deb

The OS object of the format `deb`, key `deb`, behind the trait `OsBackend` of `fs-kernel-interfaces`.

Built with `Deb::new(dir, stage)`; `dir` is a private folder for the file handed to `apt-get`. It serves `package.install`, `package.update`, `package.restore` and `package.uninstall`. What these commands mean (arguments, the proof of the bytes, the way back) is `fs-lib-package-command`; the start of `dpkg`, `apt-get` and `pkexec` and the private file are `fs-lib-system-program`. Here is only the format:

- install: the file is written to the private folder, `dpkg-deb -f` says what it holds (it must be the named package and upstream version), `pkexec apt-get install --no-remove` installs it, the file is removed. Afterwards the system must be at that version.
- way back: without `version`, after an install where nothing was, the package is removed again. Going back to an older version is the person's decision: `not-restored`.
- uninstall: `pkexec apt-get remove`, only for a package installed under exactly that name; it must be gone afterwards. The person's data is not touched.

Every program is named with its absolute path. Reading a real `.deb` is not yet proven on a Debian system.

Also: `installed_version(name)`, `owner_of(path)`. It fits a Linux host whose `os-release.id` facts (words of `ID` and `ID_LIKE`) name a system with `apt-get`.

The person confirms root themselves through `pkexec`; no password is seen here. One command installs one file.

Not here: catalog, signature decision, download, who may send a command, whether a program runs, the package lock, commands on the PATH, menu entries.

Not released and not published.

Moved from `fs-packages`. Pattern: Strategy. Licence: MIT OR Apache-2.0. Claude (Anthropic) helped write this code.
