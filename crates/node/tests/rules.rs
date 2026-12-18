//! `node`'s wall: the rules the addon keeps, checked by reading its source
//! (spec/SHELL.md 2.8, "As built at H8", pick 8; 5.4, gate 5).
//!
//! - `unsafe` lives in `src/napi.rs` alone (card 0017, answer A): no other
//!   file names `unsafe`, allows `unsafe_code`, or has an `extern` block or
//!   a `#[link]`;
//! - in `napi.rs` each `unsafe` and each unmangled name has its reason: a
//!   comment that starts `// SAFETY:` just above it, past its attributes;
//! - the count is the page's: `napi.rs`'s `unsafe` blocks and impls, and
//!   its `#[no_mangle]` names, equal the numbers pick 8 gives, which this
//!   test reads from spec/SHELL.md; and the Node-API functions its one
//!   `extern` block declares equal the page's too;
//! - nothing hides code from these scans: no `#[path]` and no `include!`,
//!   `include_bytes!` or `include_str!`;
//! - the manifest: the dependencies exactly `io`, by path; no build script
//!   and no build dependency; `unsafe_code` denied and
//!   `undocumented_unsafe_blocks` denied.
//!
//! The scan reads code with its comments blanked and its strings kept, as
//! `io`'s wall does, so a word in a comment is no word. A reason is read
//! from the file as written. `the_checks_can_fail` plants each break.

use std::fs;
use std::path::Path;

/// The one file that may name `unsafe`.
const BOUNDARY: &str = "napi.rs";

/// Words that hide code from a scan of the files.
const HIDING_WORDS: &[&str] = &["include", "include_bytes", "include_str"];

/// Attributes that make a name the linker sees, each an unsafe use.
const UNMANGLED: &[&str] = &["no_mangle", "export_name", "link_section"];

/// Each source file under `src/`, by its path from there, with its text.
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
                out.push((r, fs::read_to_string(&path).unwrap()));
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

/// Where `word` stands alone in `code`, not inside a longer name.
fn places(code: &str, word: &str) -> Vec<usize> {
    let b = code.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    code.match_indices(word)
        .filter(|(i, _)| {
            let before = *i == 0 || !ident(b[i - 1]);
            let after = b.get(i + word.len()).is_none_or(|&c| !ident(c));
            before && after
        })
        .map(|(i, _)| i)
        .collect()
}

fn names(code: &str, word: &str) -> bool {
    !places(code, word).is_empty()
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

/// The line (from 0) that byte `at` of `code` is on.
fn line_of(code: &str, at: usize) -> usize {
    code[..at].matches('\n').count()
}

/// Whether the line `line` of `text` has its reason: past the attributes
/// just above it, and past the head of a `let` that rustfmt broke before
/// its value, a run of `//` lines whose first starts `// SAFETY:`.
fn has_reason(text: &str, line: usize) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = line;
    if i > 0 && lines[i - 1].trim_start().starts_with("let ") && lines[i - 1].trim_end().ends_with(" =") {
        i -= 1;
    }
    // Up past the attributes that stand between a reason and its item.
    while i > 0 && lines[i - 1].trim_start().starts_with("#[") {
        i -= 1;
    }
    let mut first = None;
    while i > 0 && lines[i - 1].trim_start().starts_with("//") {
        i -= 1;
        first = Some(lines[i].trim_start());
    }
    first.is_some_and(|l| l.starts_with("// SAFETY:"))
}

/// The unsafe uses of a file: its `unsafe` words, and its attributes that
/// make a name the linker sees; each with the line it is on.
fn uses(code: &str) -> (Vec<usize>, Vec<usize>) {
    let blocks = places(code, "unsafe").into_iter().map(|at| line_of(code, at)).collect();
    let mut unmangled: Vec<usize> =
        UNMANGLED.iter().flat_map(|w| places(code, w)).map(|at| line_of(code, at)).collect();
    unmangled.sort_unstable();
    (blocks, unmangled)
}

/// What pick 8 of spec/SHELL.md 2.8 fixes: its `unsafe` blocks and impls,
/// its unmangled names, and the Node-API functions declared.
#[derive(Debug, PartialEq, Eq)]
struct Count {
    blocks: usize,
    unmangled: usize,
    declared: usize,
}

/// Pick 8's numbers, read from the page: "names it, N in all: B `unsafe`
/// blocks and impls", "the two `#[no_mangle]` names", "D Node-API
/// functions are declared".
fn page_count(page: &str) -> Result<Count, String> {
    let pick = page
        .lines()
        .find(|l| l.starts_with("8. **`unsafe`, counted**"))
        .ok_or("SHELL.md: no pick 8, \"`unsafe`, counted\"")?;
    let number_before = |marker: &str| -> Result<usize, String> {
        let at = pick.find(marker).ok_or(format!("pick 8 says no {marker:?}"))?;
        let word = pick[..at].split_whitespace().last().unwrap_or("");
        word.parse().map_err(|_| format!("pick 8: {word:?} before {marker:?} is no number"))
    };
    let all = number_before(" in all:")?;
    let blocks = number_before(" `unsafe` blocks and impls")?;
    let declared = number_before(" Node-API functions are declared")?;
    let unmangled = match pick.find(" `#[no_mangle]` names") {
        None => return Err("pick 8 names no `#[no_mangle]`".into()),
        Some(at) => {
            let word = pick[..at].split_whitespace().last().unwrap_or("");
            ["zero", "one", "two", "three", "four"]
                .iter()
                .position(|w| *w == word)
                .or_else(|| word.parse().ok())
                .ok_or(format!("pick 8: {word:?} before the unmangled names is no number"))?
        }
    };
    if blocks + unmangled != all {
        return Err(format!("pick 8: {blocks} and {unmangled} are not {all}"));
    }
    Ok(Count { blocks, unmangled, declared })
}

/// The Node-API functions a file's `extern` blocks declare.
fn declared(code: &str) -> usize {
    let mut n = 0;
    for at in places(code, "extern") {
        let rest = code[at + "extern".len()..].trim_start();
        let rest = rest.strip_prefix("\"C\"").unwrap_or(rest).trim_start();
        if let Some(body) = rest.strip_prefix('{') {
            let end = body.find('}').unwrap_or(body.len());
            n += places(&body[..end], "fn").len();
        }
    }
    n
}

/// Whether a file has an `extern` block: `extern {` or `extern "ABI" {`.
fn extern_block(code: &str) -> bool {
    places(code, "extern").into_iter().any(|at| {
        let rest = code[at + "extern".len()..].trim_start();
        let rest = match rest.strip_prefix('"') {
            Some(r) => r.split_once('"').map_or("", |(_, r)| r).trim_start(),
            None => rest,
        };
        rest.starts_with('{')
    })
}

/// Every break the wall finds in these files, against the page's count.
fn wall(files: &[(String, String)], want: &Count) -> Vec<String> {
    let mut found = Vec::new();
    for (file, text) in files {
        let code = code_of(text);
        for w in HIDING_WORDS {
            if names(&code, w) {
                found.push(format!("{file}: {w}"));
            }
        }
        if code.contains("#[path") || path_in_cfg_attr(&code) {
            found.push(format!("{file}: #[path]"));
        }
        let (blocks, unmangled) = uses(&code);
        if file != BOUNDARY {
            for (line, what) in blocks.iter().map(|l| (l, "unsafe")).chain(unmangled.iter().map(|l| (l, "no_mangle"))) {
                found.push(format!("{file}:{}: {what} outside {BOUNDARY}", line + 1));
            }
            if code.contains("unsafe_code") && !code.contains("unsafe_code = ") {
                found.push(format!("{file}: allows unsafe_code outside {BOUNDARY}"));
            }
            if extern_block(&code) {
                found.push(format!("{file}: an extern block outside {BOUNDARY}"));
            }
            if code.contains("#[link") {
                found.push(format!("{file}: #[link] outside {BOUNDARY}"));
            }
            continue;
        }
        for line in blocks.iter().chain(&unmangled) {
            if !has_reason(text, *line) {
                found.push(format!("{file}:{}: no `// SAFETY:` reason just above", line + 1));
            }
        }
        let got = Count { blocks: blocks.len(), unmangled: unmangled.len(), declared: declared(&code) };
        if got != *want {
            found.push(format!("{file}: counted {got:?}, the page says {want:?}"));
        }
    }
    if !files.iter().any(|(f, _)| f == BOUNDARY) {
        found.push(format!("no {BOUNDARY}"));
    }
    found
}

/// Every break in the manifest: dependencies other than `io` by path, a
/// build script or a build dependency, the lints not denying.
fn manifest(toml: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut deps = Vec::new();
    let mut in_deps = false;
    for line in toml.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let head = head.trim();
            in_deps = head == "dependencies";
            if head.contains("dependencies") && !in_deps && !head.ends_with("dev-dependencies") {
                found.push(format!("a table of dependencies the wall does not allow: [{head}]"));
            }
            continue;
        }
        if in_deps && !line.is_empty() && !line.starts_with('#') {
            deps.push(line.to_string());
        }
    }
    if deps != ["io = { path = \"../io\" }"] {
        found.push(format!("dependencies {deps:?}, not io alone by path"));
    }
    if toml.contains("build =") {
        found.push("a build script".into());
    }
    for lint in ["unsafe_code = \"deny\"", "unsafe_op_in_unsafe_fn = \"deny\"", "undocumented_unsafe_blocks = \"deny\""]
    {
        if !toml.lines().any(|l| l.trim() == lint) {
            found.push(format!("no {lint}"));
        }
    }
    found
}

fn page() -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/SHELL.md")).unwrap()
}

#[test]
fn the_crate_keeps_its_wall() {
    let want = page_count(&page()).unwrap();
    let found = wall(&sources(), &want);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_manifest_keeps_its_wall() {
    let toml = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let found = manifest(&toml);
    assert!(found.is_empty(), "{found:?}");
    assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs").exists(), "a build script");
}

/// A boundary file in its form, with `n` blocks, for the plants: one
/// declared function, `n` reasoned blocks, one reasoned unmangled name.
fn boundary(n: usize) -> String {
    let mut s = String::from("extern \"C\" {\n    fn napi_get_null(env: E, out: *mut V) -> S;\n}\n\n");
    for i in 0..n {
        s.push_str(&format!(
            "#[allow(unsafe_code)] // a call\nfn f{i}() {{\n    // SAFETY: a reason\n    // on two lines.\n    let s = unsafe {{ napi_get_null(e, o) }};\n}}\n"
        ));
    }
    s.push_str("// SAFETY: Node looks it up.\n#[allow(unsafe_code)]\n#[no_mangle]\npub extern \"C\" fn napi_register_module_v1() {}\n");
    s
}

/// Each check, on a small clean crate, and with each break planted in it.
#[test]
fn the_checks_can_fail() {
    let want = Count { blocks: 2, unmangled: 1, declared: 1 };
    let lib = "//! The addon; unsafe in a comment is no word.\n#[cfg(not(test))]\nmod napi;\npub(crate) fn f(x: &[u8]) -> usize { let path = x.len(); path }\n";
    let clean = || vec![("lib.rs".to_string(), lib.to_string()), (BOUNDARY.to_string(), boundary(2))];
    assert_eq!(wall(&clean(), &want), Vec::<String>::new());
    // A `let` broken before its value keeps the reason above its head.
    let broken = vec![
        ("lib.rs".to_string(), lib.to_string()),
        (BOUNDARY.to_string(), boundary(2).replace("    let s = unsafe", "    let s =\n        unsafe")),
    ];
    assert_eq!(wall(&broken, &want), Vec::<String>::new());
    let plants: &[(&str, &str, &str)] = &[
        ("lib.rs", "fn f() { unsafe { g() } }", "unsafe outside"),
        ("lib.rs", "#[no_mangle]\npub extern \"C\" fn g() {}", "no_mangle outside"),
        ("lib.rs", "#[export_name = \"g\"]\npub extern \"C\" fn g() {}", "no_mangle outside"),
        ("lib.rs", "#![allow(unsafe_code)]", "allows unsafe_code"),
        ("lib.rs", "extern \"C\" { fn g(); }", "extern block"),
        ("lib.rs", "extern { fn g(); }", "extern block"),
        ("lib.rs", "#[link(name = \"node\")]\nextern \"C\" {}", "#[link]"),
        ("glue.rs", "unsafe impl Send for X {}", "unsafe outside"),
        ("lib.rs", "include!(\"x.rs\");", "include"),
        ("lib.rs", "#[path = \"x.rs\"] mod x;", "#[path]"),
        ("lib.rs", "#[cfg_attr(unix, path = \"x.rs\")] mod x;", "#[path]"),
    ];
    for (file, code, why) in plants {
        let mut files = clean();
        match files.iter_mut().find(|(f, _)| f == file) {
            Some(f) => f.1.push_str(code),
            None => files.push(((*file).into(), (*code).into())),
        }
        let found = wall(&files, &want);
        assert!(found.iter().any(|f| f.contains(why)), "{file} with {code:?} not caught: {found:?}");
    }
    // In the boundary: a block more or less than the page's, a block with
    // no reason, a reason not just above, an unmangled name with none, a
    // declared function more.
    let napi_plants: Vec<(String, &str)> = vec![
        (boundary(3), "counted"),
        (boundary(1), "counted"),
        (boundary(2).replacen("    // SAFETY: a reason\n", "    // a reason\n", 1), "no `// SAFETY:`"),
        (boundary(2).replacen("    let s = unsafe", "    let t = 0;\n    let s = unsafe", 1), "no `// SAFETY:`"),
        (
            boundary(2).replacen("    let s = unsafe", "    let t = 0;\n    let s =\n        unsafe", 1),
            "no `// SAFETY:`",
        ),
        (boundary(2).replace("// SAFETY: Node looks it up.\n", ""), "no `// SAFETY:`"),
        (boundary(2).replace("fn napi_get_null", "fn napi_get_boolean(e: E) -> S;\n    fn napi_get_null"), "counted"),
        (
            boundary(2)
                .replace("napi_register_module_v1() {}", "napi_register_module_v1() {}\n#[no_mangle]\npub fn g() {}"),
            "counted",
        ),
    ];
    for (code, why) in &napi_plants {
        let files = vec![("lib.rs".to_string(), lib.to_string()), (BOUNDARY.to_string(), code.clone())];
        let found = wall(&files, &want);
        assert!(found.iter().any(|f| f.contains(why)), "{code:?} not caught: {found:?}");
    }
    let no_boundary = vec![("lib.rs".to_string(), lib.to_string())];
    assert!(wall(&no_boundary, &want).iter().any(|f| f.contains("no napi.rs")));

    // The page's count, read; and refused when it does not add up.
    let pick = "8. **`unsafe`, counted** (x). Only `napi.rs` names it, 17 in all: 15 `unsafe` blocks and impls, one each (x), and the two `#[no_mangle]` names Node looks up (x). 13 Node-API functions are declared. The wall";
    assert_eq!(page_count(&format!("a\n{pick}\nb")), Ok(Count { blocks: 15, unmangled: 2, declared: 13 }));
    assert!(page_count(&pick.replace("17 in all", "18 in all")).is_err());
    assert!(page_count(&pick.replace("8. **", "9. **")).is_err());
    assert!(page_count(&pick.replace("13 Node-API", "some Node-API")).is_err());

    let toml = "[package]\nname = \"node\"\n\n[dependencies]\n# why\nio = { path = \"../io\" }\n\n[dev-dependencies]\n\n[lints.rust]\nunsafe_code = \"deny\"\nunsafe_op_in_unsafe_fn = \"deny\"\n\n[lints.clippy]\nundocumented_unsafe_blocks = \"deny\"\n";
    assert_eq!(manifest(toml), Vec::<String>::new());
    for (bad, why) in [
        (toml.replace("io = { path = \"../io\" }", "io = { path = \"../io\" }\nlibc = \"0.2\""), "not io alone"),
        (toml.replace("io = { path = \"../io\" }", "napi-sys = \"2\""), "not io alone"),
        (format!("{toml}[build-dependencies]\ncc = \"1\"\n"), "does not allow"),
        (format!("{toml}[target.'cfg(unix)'.dependencies]\nlibc = \"1\"\n"), "does not allow"),
        (toml.replace("[package]\n", "[package]\nbuild = \"build.rs\"\n"), "build script"),
        (toml.replace("unsafe_code = \"deny\"", "unsafe_code = \"allow\""), "no unsafe_code"),
        (toml.replace("undocumented_unsafe_blocks = \"deny\"", ""), "undocumented_unsafe_blocks"),
    ] {
        let found = manifest(&bad);
        assert!(found.iter().any(|f| f.contains(why)), "{bad:?} not caught: {found:?}");
    }
}
