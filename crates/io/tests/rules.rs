//! `io`'s wall: the rules the crate keeps, checked by reading its source
//! (spec/SHELL.md 5.4, gate 3; 1.1, "As built at H1").
//!
//! - no `unsafe`: the root says `#![forbid(unsafe_code)]`, and no file
//!   names `unsafe` (the outside crates' own `unsafe` is theirs, on the
//!   allow-list, V5-58);
//! - only `src/clock.rs` reads a clock or random bytes: no other file names
//!   a clock's type or a random source (`CLOCK_WORDS`), so a replay never
//!   meets a reading the shell did not hand Node as a number;
//!   the one path under `random/` another file may name is the boot id's
//!   (`BOOT_ID`), an id fixed for the machine's boot, which the lock
//!   record holds (SHELL 2.4, "As built at H2");
//! - no thread waits inside a channel's own receive (SHELL 2.1): no file
//!   names `recv`, `recv_timeout` or `recv_deadline`; a thread parks, or
//!   waits in its readiness loop, and takes with `try_recv`;
//! - the kernel thread's files, `src/kthread.rs` and every file under
//!   `src/kthread/` (none until H6), name no lock type, no sleep, no wait, no
//!   blocking send and no channel type (`KTHREAD_WORDS`), so they reach
//!   their queues only through the `Port` type and the kernel thread waits
//!   in its one park alone;
//! - no queue has capacity 0 (SHELL 2.2, "As built at H6"): no
//!   `sync_channel(0)`, std's zero kind, which takes a lock on every call;
//! - nothing hides code from these scans: no `#[path]` and no `include!`,
//!   `include_bytes!` or `include_str!`;
//! - off Linux the crate is its start check alone: every module of the root
//!   but `refuse` and `start` is under `cfg(target_os = "linux")`, and each
//!   binary under `src/bin/` holds at its top only a `main` off Linux, a
//!   `main` on it and its module `linux`, each under its `cfg`;
//! - its dependencies are exactly `DEPS`, each outside crate in the Linux
//!   table alone, with no build script and none of its features on by
//!   default. A step that adds a dependency changes `DEPS` with it, and the
//!   allow-list gate (`tools/crates-gate.mjs`) holds each outside crate's
//!   version and licence.
//!
//! The scan reads code with its comments blanked and its strings kept, so a
//! word in a comment is no word, and a path in a string (`/dev/urandom`) is
//! read. `the_checks_can_fail` plants each break.

use std::fs;
use std::path::Path;

/// Words only `clock.rs` may name.
const CLOCK_WORDS: &[&str] = &[
    "Instant",
    "SystemTime",
    "UNIX_EPOCH",
    "elapsed",
    "duration_since",
    "urandom",
    "random",
    "getrandom",
    "RandomState",
    "clock_gettime",
    "gettimeofday",
];

/// The boot id's path, which the lock record reads: the one name under
/// `random/` that is no random source.
const BOOT_ID: &str = "\"/proc/sys/kernel/random/boot_id\"";

/// Words no file names: a wait inside a channel's own receive.
const RECV_WORDS: &[&str] = &["recv", "recv_timeout", "recv_deadline"];

/// Words the kernel thread's files never name.
const KTHREAD_WORDS: &[&str] = &[
    "Mutex",
    "RwLock",
    "Condvar",
    "Barrier",
    "Once",
    "OnceLock",
    "OnceCell",
    "LazyLock",
    "LazyCell",
    "lock",
    "sleep",
    "wait",
    "join",
    "send",
    "recv",
    "mpsc",
    "channel",
    "sync_channel",
    "Sender",
    "SyncSender",
    "Receiver",
];

/// Words that hide code from a scan of the files.
const HIDING_WORDS: &[&str] = &["include", "include_bytes", "include_str"];

/// The crate's dependencies: a name, and whether it is an outside crate
/// (and so in the Linux table alone).
const DEPS: &[(&str, bool)] =
    &[("kernel", false), ("mio", true), ("nix", true), ("rule", false), ("rustls", true), ("wire", false)];

/// The modules the root may have off Linux.
const EVERYWHERE: &[&str] = &["refuse", "start"];

/// Each source file under `src/`, by its path from there, with its code.
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if path.is_dir() {
                walk(&path, &r, out);
            } else {
                assert!(r.ends_with(".rs"), "a file under src/ that is not Rust: {r}");
                out.push((r, code_of(&fs::read_to_string(&path).unwrap())));
            }
        }
    }
    let mut out = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), "", &mut out);
    out.sort();
    out
}

/// A file's code with its comments blanked (line breaks kept) and its
/// strings and characters kept as they stand. A `//` inside a string starts
/// no comment, and a `'"'` starts no string.
fn code_of(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let ident = |i: usize| c.get(i).is_some_and(|&x| x.is_alphanumeric() || x == '_');
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let blank = |x: char| if x == '\n' { '\n' } else { ' ' };
    while i < c.len() {
        let at = |k: usize| c.get(i + k).copied();
        if at(0) == Some('/') && at(1) == Some('/') {
            while i < c.len() && c[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if at(0) == Some('/') && at(1) == Some('*') {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(c[i]));
                    i += 1;
                }
            }
        } else if at(0) == Some('r') && !(i > 0 && ident(i - 1)) && matches!(at(1), Some('"' | '#')) {
            // A raw string, `r"..."` or `r#"..."#`; `r#name` is a raw name.
            let mut k = 1;
            while c.get(i + k) == Some(&'#') {
                k += 1;
            }
            if c.get(i + k) != Some(&'"') {
                out.push(c[i]);
                i += 1;
                continue;
            }
            let hashes = k - 1;
            let start = i;
            i += k + 1;
            while i < c.len() && !(c[i] == '"' && (1..=hashes).all(|h| c.get(i + h) == Some(&'#'))) {
                i += 1;
            }
            i = (i + 1 + hashes).min(c.len());
            out.extend(&c[start..i]);
        } else if at(0) == Some('"') {
            let start = i;
            i += 1;
            while i < c.len() && c[i] != '"' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            i = (i + 1).min(c.len());
            out.extend(&c[start..i]);
        } else if at(0) == Some('\'') && (at(1) == Some('\\') || at(2) == Some('\'')) {
            // A character: one, or an escape, between quotes. Else a lifetime.
            let start = i;
            i += 1;
            while i < c.len() && c[i] != '\'' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            i = (i + 1).min(c.len());
            out.extend(&c[start..i]);
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Whether `word` stands alone in `code`, not inside a longer name.
fn names(code: &str, word: &str) -> bool {
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    code.match_indices(word).any(|(i, _)| {
        let before = i == 0 || !ident(b[i - 1]);
        let after = b.get(i + word.len()).is_none_or(|&c| !ident(c));
        before && after
    })
}

/// Each file's banned words, as `file: word`.
fn banned(files: &[(String, String)], words: &[&str], applies: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for (file, code) in files {
        if applies(file) {
            for w in words {
                if names(code, w) {
                    found.push(format!("{file}: {w}"));
                }
            }
        }
    }
    found
}

/// Whether `code` makes a channel of capacity 0, std's zero kind, which
/// takes a lock on every call (SHELL 2.2, "As built at H6"): a
/// `sync_channel` whose capacity is a literal 0, a turbofish or a suffix
/// allowed.
fn zero_queue(code: &str) -> bool {
    let word = "sync_channel";
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    code.match_indices(word).any(|(i, _)| {
        if i > 0 && ident(b[i - 1]) {
            return false;
        }
        let mut rest = code[i + word.len()..].trim_start();
        if let Some(r) = rest.strip_prefix("::") {
            let Some(end) = r.find('>') else { return false };
            rest = r[end + 1..].trim_start();
        }
        let Some(args) = rest.strip_prefix('(') else { return false };
        let arg = args.split([')', ',']).next().unwrap_or("").trim();
        let digits = arg.trim_end_matches("usize").replace('_', "");
        !digits.is_empty() && digits.chars().all(|c| c == '0')
    })
}

/// Whether a `cfg_attr` in `code` names `path` inside its brackets: a
/// `#[path]` put on by a condition.
fn path_in_cfg_attr(code: &str) -> bool {
    code.match_indices("cfg_attr").any(|(i, _)| {
        let attr = &code[i..];
        let end = attr.find(']').unwrap_or(attr.len());
        names(&attr[..end], "path")
    })
}

fn is_kthread(file: &str) -> bool {
    file == "kthread.rs" || file.starts_with("kthread/")
}

/// Every break the wall finds in these files.
fn wall(files: &[(String, String)]) -> Vec<String> {
    let mut found = banned(files, &["unsafe"], |_| true);
    let read_as_clock: Vec<(String, String)> =
        files.iter().map(|(f, c)| (f.clone(), c.replace(BOOT_ID, "\"\""))).collect();
    found.extend(banned(&read_as_clock, CLOCK_WORDS, |f| f != "clock.rs"));
    found.extend(banned(files, RECV_WORDS, |_| true));
    found.extend(banned(files, KTHREAD_WORDS, is_kthread));
    found.extend(banned(files, HIDING_WORDS, |_| true));
    for (file, code) in files {
        if zero_queue(code) {
            found.push(format!("{file}: sync_channel(0"));
        }
    }
    for (file, code) in files {
        if code.contains("#[path") || path_in_cfg_attr(code) {
            found.push(format!("{file}: #[path]"));
        }
    }
    for (file, code) in files.iter().filter(|(f, _)| f.starts_with("bin/")) {
        found.extend(bin_linux_only(code).into_iter().map(|l| format!("{file}: not Linux only at {l:?}")));
    }
    match files.iter().find(|(f, _)| f == "lib.rs") {
        None => found.push("no lib.rs".into()),
        Some((_, lib)) => {
            if !lib.contains("#![forbid(unsafe_code)]") {
                found.push("lib.rs: no #![forbid(unsafe_code)]".into());
            }
            found.extend(linux_only(lib));
        }
    }
    found
}

/// Each module of the root, but `EVERYWHERE`'s, not under
/// `#[cfg(target_os = "linux")]`.
fn linux_only(lib: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut linux = false;
    for line in lib.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if line == "#[cfg(target_os = \"linux\")]" {
            linux = true;
            continue;
        }
        let m = line.strip_prefix("pub ").unwrap_or(line);
        if let Some(name) = m.strip_prefix("mod ").and_then(|r| r.strip_suffix(';')) {
            if !linux && !EVERYWHERE.contains(&name) {
                found.push(format!("lib.rs: mod {name} is not Linux only"));
            }
        }
        linux = false;
    }
    found
}

/// A binary's top lines that are not its two `main`s and its module
/// `linux`, each under its `cfg`, nor their ends; and the form's lines
/// missing. Read from the binary as rustfmt lays it out: anything else
/// starts in its first column.
fn bin_linux_only(code: &str) -> Vec<String> {
    const OFF: &str = "#[cfg(not(target_os = \"linux\"))]";
    const ON: &str = "#[cfg(target_os = \"linux\")]";
    const TOP: &[&str] = &[OFF, ON, "fn main() {", "mod linux {", "}"];
    let mut found: Vec<String> = code
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with(' ') && !TOP.contains(l))
        .map(String::from)
        .collect();
    for form in [format!("{OFF}\nfn main() {{"), format!("{ON}\nfn main() {{"), format!("{ON}\nmod linux {{")] {
        if !code.contains(&form) {
            found.push(form);
        }
    }
    found
}

/// The manifest's dependencies but its tests': each name, whether it is an
/// outside crate (no `path`), and whether its table is the Linux one; and
/// each break in how they are written.
fn deps(toml: &str) -> (Vec<(String, bool, bool)>, Vec<String>) {
    const LINUX: &str = "target.'cfg(target_os = \"linux\")'.dependencies";
    let mut out = Vec::new();
    let mut bad = Vec::new();
    // The table being read: None outside a table of dependencies.
    let mut table: Option<bool> = None;
    for line in toml.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let head = head.trim();
            table = if head == "dependencies" || head == "build-dependencies" {
                Some(false)
            } else if head == LINUX {
                Some(true)
            } else if head.ends_with("dev-dependencies") {
                None
            } else if head.contains("dependencies") {
                bad.push(format!("a table of dependencies the wall does not read: [{head}]"));
                None
            } else {
                None
            };
            if head.starts_with("build-dependencies") {
                bad.push("a build dependency".into());
            }
            continue;
        }
        if let Some(linux) = table {
            if !line.is_empty() && !line.starts_with('#') {
                let name = line.split('=').next().unwrap_or("").trim().to_string();
                out.push((name, !line.contains("path ="), linux));
            }
        }
    }
    if toml.contains("build =") {
        bad.push("a build script".into());
    }
    if toml.contains("default =") {
        bad.push("a feature on by default".into());
    }
    out.sort();
    (out, bad)
}

/// Every break in the manifest: dependencies other than `DEPS`, an outside
/// crate outside the Linux table, or a break `deps` names.
fn manifest(toml: &str) -> Vec<String> {
    let (got, mut found) = deps(toml);
    let names: Vec<&str> = got.iter().map(|(n, _, _)| n.as_str()).collect();
    let mut want: Vec<&str> = DEPS.iter().map(|(n, _)| *n).collect();
    want.sort_unstable();
    if names != want {
        found.push(format!("dependencies {names:?}, not {want:?}"));
    }
    for (name, outside, linux) in &got {
        let listed = DEPS.iter().find(|(n, _)| n == name);
        if listed.is_some_and(|(_, o)| o != outside) {
            found.push(format!("{name}: an outside crate here, a path there"));
        }
        if *outside && !linux {
            found.push(format!("{name}: an outside crate not in the Linux table"));
        }
    }
    found
}

#[test]
fn the_crate_keeps_its_wall() {
    let found = wall(&sources());
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_manifest_keeps_its_wall() {
    let toml = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let found = manifest(&toml);
    assert!(found.is_empty(), "{found:?}");
    assert!(toml.contains("[lints.rust]\nunsafe_code = \"forbid\""));
}

/// A binary in its one form off Linux, for the plants.
const BIN: &str = "//! A tool.\n\n#[cfg(not(target_os = \"linux\"))]\nfn main() {\n    if let Err(r) = ::io::start::check() {\n        r.stop()\n    }\n}\n\n#[cfg(target_os = \"linux\")]\nfn main() {\n    linux::main();\n}\n\n#[cfg(target_os = \"linux\")]\nmod linux {\n    use std::fs;\n\n    pub fn main() {}\n}\n";

/// Each check, on a small clean crate, and with each break planted in it.
#[test]
fn the_checks_can_fail() {
    let lib = "#![forbid(unsafe_code)]\nmod refuse;\npub mod start;\n#[cfg(target_os = \"linux\")]\npub mod clock;\n";
    let clean = |extra: &[(&str, &str)]| {
        let mut files: Vec<(String, String)> = vec![
            ("lib.rs".into(), code_of(lib)),
            ("clock.rs".into(), code_of("use std::time::Instant; fn f() { File::open(\"/dev/urandom\"); }")),
            ("disk.rs".into(), code_of("// Instant, unsafe, recv in a comment\nfn f() -> u64 { clock::wall_ns() }")),
            ("kthread.rs".into(), code_of("fn run(p: &PortIn<u8>) { p.try_recv(); std::thread::park_timeout(d); }")),
            ("bin/x.rs".into(), code_of(BIN)),
        ];
        for (f, c) in extra {
            files.push(((*f).into(), code_of(c)));
        }
        files
    };
    assert_eq!(wall(&clean(&[])), Vec::<String>::new());
    // The boot id's path is no random source.
    let boot = [("lease.rs", "fn f() { read(\"/proc/sys/kernel/random/boot_id\"); }")];
    assert_eq!(wall(&clean(&boot)), Vec::<String>::new());
    let plants: &[(&str, &str, &str)] = &[
        ("disk.rs", "fn f() { unsafe { g() } }", "unsafe"),
        ("disk.rs", "fn f() { let t = std::time::Instant::now(); }", "Instant"),
        ("disk.rs", "fn f() { SystemTime::now(); }", "SystemTime"),
        ("disk.rs", "fn f(t: T) { t.elapsed(); }", "elapsed"),
        ("disk.rs", "fn f() { read(\"/dev/random\"); }", "random"),
        ("disk.rs", "fn f() { read(\"/dev/urandom\"); }", "urandom"),
        ("lease.rs", "fn f() { read(\"/proc/sys/kernel/random/uuid\"); }", "random"),
        ("lease.rs", "fn f() { read(\"/proc/sys/kernel/random/boot_id/../uuid\"); }", "random"),
        ("lease.rs", "fn f(rx: R) { rx.recv(); }", "recv"),
        ("lease.rs", "fn f(rx: R) { rx.recv_timeout(d); }", "recv_timeout"),
        ("kthread.rs", "fn f(m: &Mutex<u8>) {}", "Mutex"),
        ("kthread/loop.rs", "fn f() { std::thread::sleep(d); }", "sleep"),
        ("kthread/loop.rs", "fn f(t: &SyncSender<u8>) { t.send(1); }", "send"),
        ("kthread/loop.rs", "use std::sync::mpsc::Receiver;", "Receiver"),
        ("kthread.rs", "fn f(h: J) { h.join(); }", "join"),
        ("disk.rs", "include!(\"x.rs\");", "include"),
        ("journal.rs", "fn f() { let (tx, rx) = mpsc::sync_channel(0); }", "sync_channel(0"),
        ("journal.rs", "fn f() { let (tx, rx) = sync_channel::<u8>( 0_usize ); }", "sync_channel(0"),
        ("disk.rs", "#[path = \"x.rs\"] mod x;", "#[path]"),
        ("disk.rs", "#[cfg_attr(unix, path = \"x.rs\")] mod x;", "#[path]"),
        ("lib.rs", "#![forbid(unsafe_code)]\nmod refuse;\npub mod start;\npub mod disk;\n", "not Linux only"),
        ("lib.rs", "mod refuse;\npub mod start;\n", "forbid"),
        ("bin/x.rs", &format!("{BIN}static X: u8 = 0;\n"), "static X"),
        ("bin/x.rs", &BIN.replace("not(target_os = \"linux\")", "unix"), "not Linux only"),
        ("bin/y.rs", "//! A tool.\nfn main() {\n    run();\n}\n", "not Linux only"),
    ];
    for (file, code, word) in plants {
        let mut files = clean(&[]);
        if let Some(f) = files.iter_mut().find(|(f, _)| f == file) {
            f.1 = code_of(code);
        } else {
            files.push(((*file).into(), code_of(code)));
        }
        let found = wall(&files);
        assert!(found.iter().any(|f| f.contains(word)), "{file} with {code:?} not caught: {found:?}");
    }
    // A word in a comment, a `//` in a string and a quote in a character are read right.
    assert!(!names(&code_of("/* unsafe /* nested */ unsafe */ x"), "unsafe"));
    assert!(names(&code_of("let s = \"// not a comment\"; unsafe {}"), "unsafe"));
    assert!(names(&code_of("let q = '\"'; unsafe {}"), "unsafe"));
    assert!(names(&code_of("fn f<'a>(x: &'a str) { unsafe {} }"), "unsafe"));
    assert!(names(&code_of("let s = r#\"a \" // b\"#; unsafe {}"), "unsafe"));
    assert!(!names("try_recv", "recv"));
    let off_form = "#[cfg_attr(not(feature = \"switch\"), allow(dead_code))]\nfn f(path: &Path) {}";
    assert_eq!(wall(&clean(&[("boot.rs", off_form)])), Vec::<String>::new());
    assert!(!zero_queue("let (a, b) = sync_channel(QUEUE); let (c, d) = mpsc::sync_channel(10);"));
    assert!(!zero_queue("fn my_sync_channel(0) {}"));

    let toml = "[dependencies]\nrule = { path = \"../rule\" }\nwire = { path = \"../wire\" }\nkernel = { path = \"../kernel\" }\n\n[target.'cfg(target_os = \"linux\")'.dependencies]\nnix = { version = \"=0.32.0\" }\nmio = { version = \"=1.2.6\" }\nrustls = { version = \"=0.23.49\", optional = true }\n\n[dev-dependencies]\nx = \"1\"\n";
    assert_eq!(manifest(toml), Vec::<String>::new());
    for (bad, why) in [
        ("[dependencies]\nnix = \"1\"\n", "not in the Linux table"),
        ("[dependencies]\nmio = \"1\"\n", "not in the Linux table"),
        ("[dependencies]\nsocket2 = \"1\"\n", "dependencies"),
        ("[dependencies]\nnix = { path = \"../nix\" }\n", "a path there"),
        ("[build-dependencies]\ny = \"1\"\n", "build dependency"),
        ("[dependencies.z]\nversion = \"1\"\n", "does not read"),
        ("[features]\ndefault = [\"x\"]\n", "by default"),
        ("[package]\nbuild = \"build.rs\"\n", "build script"),
    ] {
        let found = manifest(&format!("{toml}{bad}"));
        assert!(found.iter().any(|f| f.contains(why)), "{bad:?} not caught: {found:?}");
    }
}
