//! `cargo xtask size`: what the release artifacts weigh and what the binaries embed (RSB-108,
//! `docs/size.md`).
//!
//! It builds nothing. It lists the sizes of release files that already exist under the target
//! folder, a table of the fonts the `reissbrett-text` crate of this build embeds (and leaves out), and
//! the data folders baked into the binaries. Everything is plain Markdown on stdout, so a terminal
//! reads it and the CI workflow appends it to its job summary. `--bloat` also calls `cargo bloat`
//! when that is installed.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const USAGE: &str = "usage: cargo xtask size [--target-dir DIR] [--zlib] [--bloat] [--no-files] [--require] [PATH...]
  --target-dir DIR  where the release builds are (default: CARGO_TARGET_DIR, else ./target)
  --zlib            also compress every embedded font and show the size it would have packed
  --bloat           also run `cargo bloat --release --crates -n 30` for the app and the CLI
                    (needs cargo-bloat; builds with symbols, so it can build)
  --no-files        leave out the list of release files
  --require         fail when no release file was found
  PATH...           more files, or folders, to list";

/// The release binaries (file name without `.exe`) looked for in each profile folder.
const BINARIES: &[&str] = &["reissbrett", "reissbrett-cli", "reissbrett-server"];

/// The profile folders of a target folder: the desktop build, and the browser build's.
const PROFILES: &[&str] = &["release", "web-release"];

/// The browser build's module, in the `web-release` folder.
const WASM: &str = "reissbrett-web.wasm";

/// The packages `--bloat` looks at.
const BLOAT_PACKAGES: &[&str] = &["reissbrett", "reissbrett-cli"];

#[derive(Debug, Default, PartialEq)]
struct Options {
    target_dir: Option<PathBuf>,
    zlib: bool,
    bloat: bool,
    no_files: bool,
    require: bool,
    paths: Vec<PathBuf>,
}

impl Options {
    /// The arguments after `size`.
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--target-dir" => options.target_dir = Some(PathBuf::from(args.next().ok_or("--target-dir needs a folder")?)),
                "--zlib" => options.zlib = true,
                "--bloat" => options.bloat = true,
                "--no-files" => options.no_files = true,
                "--require" => options.require = true,
                flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
                path => options.paths.push(PathBuf::from(path)),
            }
        }
        Ok(options)
    }
}

/// One file of the report: its name (relative to the target folder when it is below it) and size.
#[derive(Debug, PartialEq)]
struct Artifact {
    name: String,
    bytes: u64,
}

pub fn run(root: &Path, args: &[String]) -> bool {
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("size: {e}\n{USAGE}");
            return false;
        }
    };
    let target =
        options.target_dir.clone().or_else(|| std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from)).unwrap_or_else(|| root.join("target"));
    let mut report = String::from("# Size report\n\n");
    report.push_str(&fonts_section(&family_rows(&faces(options.zlib)), options.zlib));
    report.push_str(&data_section(root));
    let mut ok = true;
    if !options.no_files {
        let mut items = artifacts(&target);
        for path in &options.paths {
            items.extend(listed(path));
        }
        if items.is_empty() && options.require {
            eprintln!("size: no release file under {}; build first (cargo build --release -p reissbrett -p reissbrett-cli)", target.display());
            ok = false;
        }
        report.push_str(&files_section(&items, &target));
    }
    print!("{report}");
    if options.bloat {
        ok &= bloat(root);
    }
    ok
}

// ---- release files ---------------------------------------------------------------------------

/// The release binaries and the browser module under `target` and under each `target/<triple>`.
fn artifacts(target: &Path) -> Vec<Artifact> {
    let mut bases = vec![target.to_path_buf()];
    if let Ok(entries) = std::fs::read_dir(target) {
        bases.extend(entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
    }
    let names: Vec<String> = BINARIES.iter().flat_map(|b| [(*b).to_owned(), format!("{b}.exe")]).chain([WASM.to_owned()]).collect();
    let mut found = Vec::new();
    for base in &bases {
        for profile in PROFILES {
            for name in &names {
                let path = base.join(profile).join(name);
                if let Ok(meta) = std::fs::metadata(&path)
                    && meta.is_file()
                {
                    found.push(Artifact { name: label(target, &path), bytes: meta.len() });
                }
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// A path given on the command line: the file, or every file below the folder.
fn listed(path: &Path) -> Vec<Artifact> {
    let mut found = Vec::new();
    if path.is_dir() {
        super::walk(path, &mut |file| {
            if let Ok(meta) = std::fs::metadata(file) {
                found.push(Artifact { name: label(path, file), bytes: meta.len() });
            }
        });
    } else if let Ok(meta) = std::fs::metadata(path) {
        found.push(Artifact { name: path.display().to_string(), bytes: meta.len() });
    } else {
        eprintln!("size: {}: not found", path.display());
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// `path` below `base` with `/` separators, or the whole path when it is not below it.
fn label(base: &Path, path: &Path) -> String {
    path.strip_prefix(base).map_or_else(|_| path.display().to_string(), |p| p.to_string_lossy().replace('\\', "/"))
}

fn files_section(items: &[Artifact], target: &Path) -> String {
    let mut out = String::from("## Release files\n\n");
    if items.is_empty() {
        let _ = writeln!(
            out,
            "None found under `{}`. This report builds nothing: build first (`cargo build --release -p reissbrett -p reissbrett-cli`).\n",
            target.display()
        );
        return out;
    }
    out.push_str("| File | Bytes | MiB |\n|---|---:|---:|\n");
    for item in items {
        let _ = writeln!(out, "| `{}` | {} | {} |", item.name, grouped(item.bytes), mib(item.bytes));
    }
    out.push('\n');
    out
}

// ---- embedded fonts ---------------------------------------------------------------------------

/// One font face as the report sees it.
struct Face {
    family: String,
    /// In the binary (`CRAFT_FONTS`), or left out of a core build (`EXTERNAL_FONTS`).
    embedded: bool,
    bytes: u64,
    /// Its size zlib-packed (only asked for with `--zlib`, only for embedded faces).
    packed: Option<u64>,
}

fn faces(zlib: bool) -> Vec<Face> {
    let mut out: Vec<Face> = reissbrett_text::CRAFT_FONTS
        .iter()
        .map(|f| Face {
            family: f.family.to_owned(),
            embedded: true,
            bytes: f.bytes.len() as u64,
            packed: zlib.then(|| packed_len(f.bytes)).flatten(),
        })
        .collect();
    out.extend(reissbrett_text::EXTERNAL_FONTS.iter().map(|f| Face { family: f.family.to_owned(), embedded: false, bytes: f.bytes, packed: None }));
    out
}

/// The size of `bytes` as the web build packs a face (zlib, best compression): what a packed native
/// font would take in the file. `None` when compressing fails.
fn packed_len(bytes: &[u8]) -> Option<u64> {
    use std::io::Write as _;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(bytes).ok()?;
    encoder.finish().ok().map(|packed| packed.len() as u64)
}

/// The faces of one family in one state.
#[derive(Debug, PartialEq)]
struct FamilyRow {
    family: String,
    embedded: bool,
    faces: usize,
    bytes: u64,
    /// `None` unless every face of the row was packed.
    packed: Option<u64>,
}

/// One row per family and state (a family kept in part is two rows): embedded rows first, the
/// biggest first, then by name.
fn family_rows(faces: &[Face]) -> Vec<FamilyRow> {
    let mut rows: BTreeMap<(&str, bool), FamilyRow> = BTreeMap::new();
    for face in faces {
        let row = rows.entry((face.family.as_str(), face.embedded)).or_insert_with(|| FamilyRow {
            family: face.family.clone(),
            embedded: face.embedded,
            faces: 0,
            bytes: 0,
            packed: None,
        });
        row.faces += 1;
        row.bytes += face.bytes;
        row.packed = match (row.packed, face.packed) {
            (None, packed) if row.faces == 1 => packed,
            (Some(sum), Some(packed)) => Some(sum + packed),
            _ => None,
        };
    }
    let mut rows: Vec<FamilyRow> = rows.into_values().collect();
    rows.sort_by(|a, b| b.embedded.cmp(&a.embedded).then(b.bytes.cmp(&a.bytes)).then_with(|| a.family.cmp(&b.family)));
    rows
}

fn fonts_section(rows: &[FamilyRow], zlib: bool) -> String {
    let mut out = String::from(
        "## Fonts\n\nAs the `reissbrett-text` crate of this build embeds them (`REISSBRETT_EMBED_FONTS`, `crates/text/core-fonts.txt`, `docs/fonts.md`); \
         left out means downloaded on demand. File sizes, before any packing.\n\n",
    );
    out.push_str(if zlib {
        "| Family | State | Faces | Bytes | MiB | zlib MiB |\n|---|---|---:|---:|---:|---:|\n"
    } else {
        "| Family | State | Faces | Bytes | MiB |\n|---|---|---:|---:|---:|\n"
    });
    let packed_cell = |packed: Option<u64>| packed.map_or_else(|| "n/a".to_owned(), mib);
    for row in rows {
        let state = if row.embedded { "embedded" } else { "left out" };
        let _ = write!(out, "| {} | {state} | {} | {} | {} |", row.family, row.faces, grouped(row.bytes), mib(row.bytes));
        if zlib {
            let _ = write!(out, " {} |", if row.embedded { packed_cell(row.packed) } else { "-".to_owned() });
        }
        out.push('\n');
    }
    for embedded in [true, false] {
        let part: Vec<&FamilyRow> = rows.iter().filter(|r| r.embedded == embedded).collect();
        let bytes: u64 = part.iter().map(|r| r.bytes).sum();
        let faces: usize = part.iter().map(|r| r.faces).sum();
        let state = if embedded { "**Embedded, total**" } else { "**Left out, total**" };
        let _ = write!(out, "| {state} | | {faces} | {} | {} |", grouped(bytes), mib(bytes));
        if zlib {
            let packed: Option<u64> = part.iter().map(|r| r.packed).sum();
            let _ = write!(out, " {} |", if embedded { packed_cell(packed) } else { "-".to_owned() });
        }
        out.push('\n');
    }
    out.push('\n');
    out
}

// ---- other embedded data ----------------------------------------------------------------------

/// The data folders baked into the binaries: the files on disk, not only what a binary takes from
/// them (the app icons are all in `assets/`, the binaries embed a few; the translations are packed).
fn data_section(root: &Path) -> String {
    let mut rows: Vec<(String, u64, u64)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("assets")) {
        for entry in entries.flatten() {
            let (files, bytes) = tree_total(&entry.path());
            rows.push((format!("assets/{}", entry.file_name().to_string_lossy()), files, bytes));
        }
    }
    rows.sort();
    let (files, bytes) = tree_total(&root.join("crates/ui-egui/locales"));
    rows.push(("crates/ui-egui/locales (UI translations, zlib-packed in the binary)".to_owned(), files, bytes));
    let mut out = String::from("## Other data\n\nFiles on disk, uncompressed.\n\n| Folder | Files | Bytes | MiB |\n|---|---:|---:|---:|\n");
    for (name, files, bytes) in rows {
        let _ = writeln!(out, "| `{name}` | {files} | {} | {} |", grouped(bytes), mib(bytes));
    }
    out.push('\n');
    out
}

/// How many files `path` is or holds, and their size.
fn tree_total(path: &Path) -> (u64, u64) {
    let (mut files, mut bytes) = (0, 0);
    if path.is_dir() {
        super::walk(path, &mut |file| {
            if let Ok(meta) = std::fs::metadata(file) {
                files += 1;
                bytes += meta.len();
            }
        });
    } else if let Ok(meta) = std::fs::metadata(path) {
        (files, bytes) = (1, meta.len());
    }
    (files, bytes)
}

// ---- cargo bloat ------------------------------------------------------------------------------

/// `cargo bloat --release --crates -n 30` for each of [`BLOAT_PACKAGES`], printed as Markdown.
///
/// cargo-bloat reads a binary's symbols, and the release profile strips them, so the build it makes
/// has `strip` off (`CARGO_PROFILE_RELEASE_STRIP=none`, unless the caller set it). The code is the
/// same; only the file is bigger. That build can take as long as a release build.
fn bloat(root: &Path) -> bool {
    let installed = super::cargo().args(["bloat", "--version"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !installed {
        eprintln!("size: cargo-bloat is not installed; install it into the repository with `cargo install cargo-bloat --locked --root .bin/cargo`");
        return false;
    }
    let mut ok = true;
    for package in BLOAT_PACKAGES {
        let mut command = super::cargo();
        command.args(["bloat", "--release", "--crates", "-n", "30", "-p", package]).current_dir(root);
        if std::env::var_os("CARGO_PROFILE_RELEASE_STRIP").is_none() {
            command.env("CARGO_PROFILE_RELEASE_STRIP", "none");
        }
        eprintln!("$ {command:?}");
        match command.output() {
            Ok(output) if output.status.success() => {
                println!("## cargo bloat: {package}\n\n```\n{}```\n", String::from_utf8_lossy(&output.stdout));
            }
            Ok(output) => {
                eprintln!("size: cargo bloat -p {package} failed:\n{}", String::from_utf8_lossy(&output.stderr));
                ok = false;
            }
            Err(e) => {
                eprintln!("size: cargo bloat -p {package}: {e}");
                ok = false;
            }
        }
    }
    ok
}

// ---- numbers ----------------------------------------------------------------------------------

/// `1234567` as `1,234,567`.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Mebibytes with one decimal.
fn mib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_048_576.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A unique temporary folder, removed when it drops.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("xtask-size-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, rel: &str, len: usize) {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, vec![7u8; len]).unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| (*a).to_owned()).collect()
    }

    fn face(family: &str, embedded: bool, bytes: u64, packed: Option<u64>) -> Face {
        Face { family: family.to_owned(), embedded, bytes, packed }
    }

    /// Flags, a value and paths are told apart, and a typo is an error, not a path.
    #[test]
    fn options_split_flags_values_and_paths() {
        let o = Options::parse(&strings(&["--zlib", "--target-dir", "out", "dist/app.wasm", "--require"])).unwrap();
        assert!(o.zlib && o.require && !o.bloat && !o.no_files);
        assert_eq!(o.target_dir, Some(PathBuf::from("out")));
        assert_eq!(o.paths, vec![PathBuf::from("dist/app.wasm")]);
        assert!(Options::parse(&strings(&["--blot"])).unwrap_err().contains("--blot"));
        assert!(Options::parse(&strings(&["--target-dir"])).is_err());
    }

    /// Only release binaries (and the browser module) count, in the target folder and in a
    /// triple's folder; a debug build, a test binary and a folder of the same name do not.
    #[test]
    fn artifacts_are_the_release_binaries_below_the_target() {
        let t = Scratch::new();
        t.file("release/reissbrett", 300);
        t.file("release/reissbrett-cli", 200);
        t.file("release/deps/reissbrett-0123", 999);
        t.file("debug/reissbrett", 888);
        t.file("x86_64-pc-windows-msvc/release/reissbrett.exe", 100);
        t.file("wasm32-unknown-unknown/web-release/reissbrett-web.wasm", 50);
        std::fs::create_dir_all(t.0.join("release/reissbrett-server")).unwrap();
        let found = artifacts(&t.0);
        let names: Vec<&str> = found.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "release/reissbrett",
                "release/reissbrett-cli",
                "wasm32-unknown-unknown/web-release/reissbrett-web.wasm",
                "x86_64-pc-windows-msvc/release/reissbrett.exe"
            ]
        );
        let size = |name: &str| found.iter().find(|a| a.name == name).map(|a| a.bytes);
        assert_eq!(size("release/reissbrett"), Some(300));
        assert!(size("release/reissbrett") > size("release/reissbrett-cli"));
        assert!(artifacts(&t.0.join("missing")).is_empty());
    }

    /// A folder argument lists the files below it, named relative to it.
    #[test]
    fn a_folder_argument_lists_its_files() {
        let t = Scratch::new();
        t.file("a.bin", 10);
        t.file("sub/b.bin", 20);
        let found = listed(&t.0);
        assert_eq!(found, vec![Artifact { name: "a.bin".into(), bytes: 10 }, Artifact { name: "sub/b.bin".into(), bytes: 20 }]);
        assert!(listed(&t.0.join("nothing")).is_empty());
    }

    /// A family kept in part is a row of its own for each state, embedded rows come first, the
    /// biggest first, and a family total adds its faces.
    #[test]
    fn family_rows_split_by_state_and_sort_by_size() {
        let rows = family_rows(&[
            face("Small", true, 10, None),
            face("Big", true, 70, None),
            face("Big", true, 30, None),
            face("Small", false, 5000, None),
            face("Other", false, 9000, None),
        ]);
        let order: Vec<(&str, bool)> = rows.iter().map(|r| (r.family.as_str(), r.embedded)).collect();
        assert_eq!(order, [("Big", true), ("Small", true), ("Other", false), ("Small", false)]);
        assert_eq!((rows[0].faces, rows[0].bytes), (2, 100));
    }

    /// A packed total exists only when every face of the family was packed.
    #[test]
    fn a_packed_total_needs_every_face_packed() {
        let all = family_rows(&[face("A", true, 100, Some(40)), face("A", true, 100, Some(45))]);
        assert_eq!(all[0].packed, Some(85));
        let some = family_rows(&[face("A", true, 100, Some(40)), face("A", true, 100, None)]);
        assert_eq!(some[0].packed, None);
        let first_missing = family_rows(&[face("A", true, 100, None), face("A", true, 100, Some(40))]);
        assert_eq!(first_missing[0].packed, None);
    }

    /// The packed size is smaller than compressible input, which is what makes packing worth asking about.
    #[test]
    fn packing_shrinks_repetitive_bytes() {
        let bytes = vec![0u8; 4096];
        assert!(packed_len(&bytes).unwrap() < bytes.len() as u64);
    }

    /// Thousands are grouped by three from the right, whatever the length.
    #[test]
    fn numbers_are_grouped_by_three() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(grouped(100_000), "100,000");
        assert_eq!(mib(1_048_576), "1.0");
    }

    /// The font table says what is embedded and what is left out, with a total for each.
    #[test]
    fn the_font_table_totals_both_states() {
        let text = fonts_section(&family_rows(&[face("A", true, 1_048_576, Some(524_288)), face("B", false, 2_097_152, None)]), true);
        assert!(text.contains("| A | embedded | 1 | 1,048,576 | 1.0 | 0.5 |"), "{text}");
        assert!(text.contains("| B | left out | 1 | 2,097,152 | 2.0 | - |"), "{text}");
        assert!(text.contains("**Embedded, total**") && text.contains("**Left out, total**"), "{text}");
    }
}
