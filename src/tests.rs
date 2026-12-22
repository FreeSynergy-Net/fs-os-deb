//! Pattern: Test Double - the lines for `dpkg` and `apt-get`, reading their answers, and the rules of the library on this
//! object.
use std::path::Path;

use fs_kernel_catalogs::software::Version;
use fs_kernel_interfaces::module::{Connection, Value};
use fs_kernel_interfaces::object::{Host, Keyed, OsBackend};
use fs_lib_package_command::fake::{conformance, transaction_conformance};

use crate::test_kit::{Bench, name};

#[test]
fn the_object_keeps_the_rules_of_a_package_command() {
    let report = conformance(&|| Box::new(Bench::new()));
    assert_eq!(report.failures, Vec::<String>::new());
    assert!(report.checked > 20);
    // the fact is in memory: it cannot fail to be kept
    assert_eq!(report.skipped.len(), 2);
}

#[test]
fn the_object_keeps_the_rules_of_a_transaction() {
    let report = transaction_conformance(&|bounds| Box::new(Bench::bounded(bounds)));
    assert_eq!(report.failures, Vec::<String>::new());
    assert!(report.checked > 35);
    assert_eq!(report.skipped, Vec::<String>::new());
}

#[test]
fn the_files_of_a_transaction_are_one_run_as_root() {
    let bench = Bench::new();
    let me = Connection::new();
    for name in ["tasks", "notes"] {
        let file = format!("{name}|1.0.0");
        let digest = bench.shelf.put(file.as_bytes()).verified().digest().clone();
        let args = [
            ("version", "1.0.0"),
            ("digest", digest.as_str()),
            ("transaction", "t"),
        ];
        // without a connection nothing is noted
        let refused = bench.send("package.install", &args).unwrap_err();
        assert_eq!(refused.detail(), "no-connection");
        bench.send_on(&me, name, "package.install", &args).unwrap();
    }
    assert!(bench.as_root().is_empty() && bench.clean());
    bench.send_on(&me, "t", "package.commit", &[]).unwrap();
    let runs = bench.as_root();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].args[..4],
        ["/usr/bin/apt-get", "install", "-y", "--no-remove"]
    );
    assert_eq!(runs[0].args.len(), 4 + 2);
    assert!(bench.clean());
}

#[test]
fn a_derived_system_is_known_by_its_id_like() {
    let bench = Bench::new();
    let facts = vec![
        Value::new("os-release.id", "pop"),
        Value::new("os-release.id-like", "debian"),
    ];
    let host = Host::new("x86_64-unknown-linux-gnu", facts);
    assert!(bench.object.fits(&host));
}

#[test]
fn the_file_is_asked_and_handed_to_apt_through_pkexec_and_removed_afterwards() {
    let bench = Bench::new();
    assert_eq!(bench.place("tasks|1.0.0"), Ok(()));
    let calls = bench.calls();
    let asked = &calls[0];
    assert_eq!(asked.program, "/usr/bin/dpkg-deb");
    assert_eq!(asked.args[0], "-f");
    assert_eq!(asked.args[2..], ["Package", "Version"]);
    let run = &bench.as_root()[0];
    assert_eq!(
        run.args[..4],
        ["/usr/bin/apt-get", "install", "-y", "--no-remove"]
    );
    assert_eq!(run.args.len(), 5);
    let file = Path::new(&run.args[4]);
    assert!(file.is_absolute() && file.extension() == Some("deb".as_ref()));
    assert_eq!(asked.args[1], run.args[4]);
    assert_eq!(run.file.as_deref(), Some(&b"tasks|1.0.0"[..]));
    assert!(bench.clean());
}

#[test]
fn the_version_of_a_file_counts_without_epoch_and_revision() {
    for file in ["tasks|1.0.0-1", "tasks|2:1.0.0-0ubuntu3", "tasks|1:1.0.0"] {
        assert_eq!(Bench::new().place(file), Ok(()), "{file}");
    }
    let bench = Bench::new();
    let said = |out: &str| bench.set(|s| s.file = Some((0, out.into())));
    // the order of the control file, not of the question
    said("Version: 1.0.0-1\nPackage: other\n");
    assert_eq!(bench.place("x"), Err("not-the-named-package".into()));
    for file in ["tasks|2.0.0-1", "tasks|x:1.0.0", "tasks|1.0.0-rc.1-1"] {
        bench.set(|s| s.file = None);
        assert_eq!(
            bench.place(file),
            Err("not-the-named-package".into()),
            "{file}"
        );
    }
    assert!(bench.as_root().is_empty() && bench.clean());
}

#[test]
fn a_file_that_cannot_be_read_never_reaches_apt() {
    let bench = Bench::new();
    for out in [
        "",
        "Package: tasks\n",
        "Package: tasks\nVersion: 1.0.0\nVersion: 1.0.0\n",
        "Package: tasks\nVersion: 1.0.0\nDepends: x\n",
        "tasks\n1.0.0\n",
    ] {
        bench.set(|s| s.file = Some((0, out.into())));
        assert_eq!(bench.place("x"), Err("unreadable-package".into()), "{out}");
    }
    bench.set(|s| s.file = Some((2, String::new())));
    assert_eq!(bench.place("x"), Err("dpkg-deb 2: boom".into()));
    assert!(bench.as_root().is_empty() && bench.clean());
}

#[test]
fn a_failing_apt_is_reported_with_its_cause_and_leaves_no_file() {
    let bench = Bench::new();
    bench.set(|s| s.root = 126);
    assert_eq!(bench.place("tasks|1.0.0"), Err("apt-get 126: boom".into()));
    assert!(bench.clean());
}

#[test]
fn removing_takes_the_line_for_apt() {
    let bench = Bench::new();
    bench.set(|s| {
        s.installed.insert("tasks".into(), "1.0.0".into());
    });
    assert!(bench.send("package.uninstall", &[]).is_ok());
    assert_eq!(
        bench.as_root()[0].args,
        ["/usr/bin/apt-get", "remove", "-y", "tasks"]
    );
}

#[test]
fn the_system_says_what_is_installed_and_whose_a_file_is() {
    let bench = Bench::new();
    let says = |code, out: &str| bench.set(|s| s.query = Some((code, out.into())));
    says(0, "ii |0.1.0~rc.6\n");
    assert_eq!(
        bench.object.installed_version(&name()),
        Version::parse("0.1.0-rc.6")
    );
    // removed, its configuration left behind: not installed
    says(0, "rc |1.0.0\n");
    let refused = bench.send("package.uninstall", &[]).unwrap_err();
    assert_eq!(refused.detail(), "not-installed");
    // half installed: there, with a version that does not count
    says(0, "iF |1.0.0\n");
    assert_eq!(bench.object.installed_version(&name()), None);
    says(2, "");
    let refused = bench.send("package.uninstall", &[]).unwrap_err();
    assert_eq!(refused.detail(), "dpkg-query: boom");
    says(0, "tasks: /usr/bin/tasks\n");
    assert_eq!(
        bench.object.owner_of(Path::new("/usr/bin/tasks")),
        Some("tasks: /usr/bin/tasks".into())
    );
    says(1, "");
    assert_eq!(bench.object.installed_version(&name()), None);
    assert_eq!(bench.object.owner_of(Path::new("/usr/bin/tasks")), None);
    assert_eq!(bench.as_root().len(), 0);
}

#[test]
fn it_fits_a_linux_with_apt_and_serves_five_commands() {
    let bench = Bench::new();
    let host =
        |triplet: &str, words: &str| Host::new(triplet, vec![Value::new("os-release.id", words)]);
    let linux = "x86_64-unknown-linux-gnu";
    for words in ["debian", "linuxmint ubuntu debian", "Ubuntu"] {
        assert!(bench.object.fits(&host(linux, words)), "{words}");
    }
    for words in ["fedora", "opensuse-leap suse opensuse", "arch", ""] {
        assert!(!bench.object.fits(&host(linux, words)), "{words}");
    }
    assert!(!bench.object.fits(&host("x86_64-pc-windows-msvc", "debian")));
    assert!(!bench.object.fits(&Host::new(linux, Vec::new())));
    assert_eq!(bench.object.key(), "deb");
    for key in ["install", "update", "restore", "uninstall", "commit"] {
        assert!(bench.object.serves(&format!("package.{key}")));
    }
    assert!(!bench.object.serves("files.list"));
    let refused = bench.send("files.list", &[]).unwrap_err();
    assert_eq!(refused.status().code(), 501);
}
