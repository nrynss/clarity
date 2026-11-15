//! The 16 KB page-alignment parser in `tools/build-android-lib.sh`.
//!
//! The parser is the awk program the script pipes the NDK's `llvm-readelf
//! -lW` output into: it fails unless every `PT_LOAD` segment is aligned at
//! 16384 or higher, and fails when it parsed no `PT_LOAD` record at all —
//! never pass by parsing nothing. It must understand both of llvm-readelf's
//! printed forms: the one-line table (`LOAD … 0x4000`) and the multi-line
//! record (`Type: PT_LOAD` … `Alignment: 16384`), which is what NDK r30
//! prints. Until this test the parser was only exercised by actually
//! building the Android library, in one format, on one machine.
//!
//! The test extracts the real awk program out of the script (between its
//! `| awk '` opening and the program's closing quote, which is the only
//! quote inside that block) and runs it against sample readelf outputs. It
//! pins the parser itself, not a re-implementation: if the script's parser
//! stops matching one of the documented forms, or ever accepts a
//! sub-16384 alignment or an empty input, these tests fail.

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// The extracted awk program, once per test process.
static PARSE_CALLS: AtomicU64 = AtomicU64::new(0);

fn script_path() -> String {
    format!(
        "{}/../tools/build-android-lib.sh",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn alignment_parser_program() -> String {
    let script =
        std::fs::read_to_string(script_path()).expect("tools/build-android-lib.sh is readable");
    let start_marker = "| awk '";
    let start = script
        .find(start_marker)
        .expect("the build script pipes the readelf output into awk");
    let program_start = start + start_marker.len();
    let end = script[program_start..]
        .find('\'')
        .expect("the awk program's closing quote")
        + program_start;
    let program = &script[program_start..end];
    assert!(
        program.contains("PT_LOAD") && program.contains("16384"),
        "the extracted program is not the alignment parser"
    );
    program.to_string()
}

/// Run the extracted parser over one `readelf -lW` output; return its exit
/// code and stdout.
fn run_parser(readelf_output: &str) -> (Option<i32>, String) {
    let program = alignment_parser_program();
    let n = PARSE_CALLS.fetch_add(1, Ordering::SeqCst);
    let prog = std::env::temp_dir().join(format!("clarity-alignment-{n}.awk"));
    let input = std::env::temp_dir().join(format!("clarity-alignment-{n}.txt"));
    std::fs::write(&prog, program).expect("the extracted awk program writes");
    std::fs::write(&input, readelf_output).expect("the readelf fixture writes");
    let out = Command::new("awk")
        .arg("-f")
        .arg(&prog)
        .arg(&input)
        .output()
        .expect("awk runs (the build script itself needs it)");
    let _ = std::fs::remove_file(&prog);
    let _ = std::fs::remove_file(&input);
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// The one-line table form (GNU binutils readelf, and llvm-readelf's
/// `--help=-W` table): every LOAD at 0x4000 passes, other rows are ignored.
#[test]
fn the_one_line_table_passes_when_every_load_is_16k_aligned() {
    let readelf = "\
Elf file type is DYN (Shared object file)
  LOAD           0x000000 0x000000 0x000000 0x000fd0 0x000fd0 R E 0x4000
  LOAD           0x000fd0 0x000fd0 0x000fd0 0x00c2a1 0x00c2a1 RW  0x4000
  LOAD           0x00d271 0x000d271 0x000d271 0x0002a8 0x000d40 RW  0x4000
  GNU_RELRO      0x00c670 0x000c670 0x000c670 0x000390 0x000390 R   0x8
  GNU_STACK      0x000000 0x000000 0x000000 0x000000 0x000000 RW  0x10
";
    let (code, out) = run_parser(readelf);
    assert_eq!(code, Some(0), "parser said: {out}");
}

/// The one-line table with a 4 KB-aligned LOAD (a pre-r28-style .so) fails,
/// naming the segment and the requirement.
#[test]
fn the_one_line_table_fails_below_16k() {
    let readelf = "  LOAD           0x000000 0x000000 0x000000 0x000fd0 0x000fd0 R E 0x1000\n";
    let (code, out) = run_parser(readelf);
    assert_eq!(code, Some(1), "parser said: {out}");
    assert!(out.contains("below 16384"), "parser said: {out}");
}

/// The multi-line record form (what the NDK r30 `llvm-readelf -lW` prints,
/// trimmed from a real run of the built .so): three PT_LOAD records at
/// 16384 pass; the non-LOAD records around them are ignored.
#[test]
fn the_multi_line_record_passes_when_every_load_is_16k_aligned() {
    let readelf = "\
ProgramHeaders [
  ProgramHeader {
    Type: PT_PHDR (0x6)
    Offset: 0x40
    Alignment: 8
  }
  ProgramHeader {
    Type: PT_LOAD (0x1)
    Offset: 0x0
    Flags [
      PF_R (0x4)
      PF_X (0x1)
    ]
    Alignment: 16384
  }
  ProgramHeader {
    Type: PT_LOAD (0x1)
    Offset: 0x229660
    Flags [
      PF_R (0x4)
      PF_W (0x2)
    ]
    Alignment: 16384
  }
  ProgramHeader {
    Type: PT_LOAD (0x1)
    Offset: 0x2661E8
    Alignment: 16384
  }
  ProgramHeader {
    Type: PT_DYNAMIC (0x2)
    Alignment: 8
  }
]
";
    let (code, out) = run_parser(readelf);
    assert_eq!(code, Some(0), "parser said: {out}");
}

/// The multi-line record with one PT_LOAD at 4 KB fails.
#[test]
fn the_multi_line_record_fails_below_16k() {
    let readelf = "\
ProgramHeaders [
  ProgramHeader {
    Type: PT_LOAD (0x1)
    Alignment: 16384
  }
  ProgramHeader {
    Type: PT_LOAD (0x1)
    Alignment: 4096
  }
]
";
    let (code, out) = run_parser(readelf);
    assert_eq!(code, Some(1), "parser said: {out}");
    assert!(out.contains("below 16384"), "parser said: {out}");
}

/// Output with no PT_LOAD record at all is a failure, not a pass.
#[test]
fn a_record_output_without_any_pt_load_fails() {
    let readelf = "\
ProgramHeaders [
  ProgramHeader {
    Type: PT_PHDR (0x6)
    Alignment: 8
  }
  ProgramHeader {
    Type: PT_DYNAMIC (0x2)
    Alignment: 8
  }
]
";
    let (code, out) = run_parser(readelf);
    assert_eq!(code, Some(1), "parser said: {out}");
    assert!(
        out.contains("no PT_LOAD segments parsed"),
        "parser said: {out}"
    );
}

/// Empty output (a tool this script does not know) is a failure, not a pass.
#[test]
fn empty_readelf_output_fails() {
    let (code, out) = run_parser("");
    assert_eq!(code, Some(1), "parser said: {out}");
    assert!(
        out.contains("no PT_LOAD segments parsed"),
        "parser said: {out}"
    );
}
