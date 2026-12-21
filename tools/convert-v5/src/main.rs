// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `convert-v5` command: converts v5 label files to Studio v6 documents.
//! See the crate's README for the options.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use convert_v5::{ConvertedAt, Options, UNMAPPED, convert};

const USAGE: &str = "\
usage: convert-v5 <input.mbs.json> -o <output.mbs.json> [--report <report.json>] [--converted-at <date-time>]
       convert-v5 <input-folder> -o <output-folder> [--converted-at <date-time>]

Converts v5 label files to Studio v6 documents, offline and the same bytes on
every run. Given a folder, it converts every *.mbs.json file directly in it
and writes <name>.mbs.json and <name>.report.json into the output folder.

  -o, --output <path>         the v6 document, or the output folder
      --report <path>         the conversion report (single file only)
      --converted-at <time>   the RFC 3339 time for a file without valid
                              times in its editor state; such a file is
                              refused without it
  -h, --help                  this help
";

/// Exit status when a file was refused or could not be read or written.
const REFUSED: u8 = 1;
/// Exit status when the command line is wrong.
const USAGE_ERROR: u8 = 2;

struct Arguments {
    input: PathBuf,
    output: PathBuf,
    report: Option<PathBuf>,
    options: Options,
}

enum Command {
    Help,
    Convert(Arguments),
}

fn parse(arguments: Vec<OsString>) -> Result<Command, String> {
    let mut input = None;
    let mut output = None;
    let mut report = None;
    let mut converted_at = None;
    let mut positional_only = false;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        let text = argument.to_str().unwrap_or_default();
        if positional_only || !text.starts_with('-') {
            if input.replace(PathBuf::from(argument)).is_some() {
                return Err("give one input file or folder".to_owned());
            }
            continue;
        }
        if text == "--" {
            positional_only = true;
            continue;
        }
        if text == "-h" || text == "--help" {
            return Ok(Command::Help);
        }
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_owned(), Some(OsString::from(value)))
            }
            _ => (text.to_owned(), None),
        };
        let slot = match flag.as_str() {
            "-o" | "--output" => &mut output,
            "--report" => &mut report,
            "--converted-at" => &mut converted_at,
            _ => return Err(format!("unknown option {flag}")),
        };
        let value = match inline {
            Some(value) => value,
            None => arguments
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))?,
        };
        if slot.replace(value).is_some() {
            return Err(format!("{flag} is given twice"));
        }
    }
    let input = input.ok_or("give an input file or folder")?;
    let output = PathBuf::from(output.ok_or("give the output with -o")?);
    let converted_at = match converted_at {
        None => None,
        Some(value) => Some(
            value
                .to_str()
                .unwrap_or_default()
                .parse::<ConvertedAt>()
                .map_err(|error| error.to_string())?,
        ),
    };
    Ok(Command::Convert(Arguments {
        input,
        output,
        report: report.map(PathBuf::from),
        options: Options { converted_at },
    }))
}

/// `path` made absolute with its symbolic links resolved: the path itself
/// when it exists, otherwise its folder followed by its file name, so that a
/// file about to be written compares equal to another spelling of it, such
/// as `./out.json` for `out.json`.
fn resolved(path: &Path) -> PathBuf {
    if let Ok(path) = fs::canonicalize(path) {
        return path;
    }
    if let Some(name) = path.file_name() {
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        if let Ok(parent) = fs::canonicalize(parent) {
            return parent.join(name);
        }
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether two paths name the same file or folder, whether or not it exists.
fn same(a: &Path, b: &Path) -> bool {
    resolved(a) == resolved(b)
}

/// Converts one file and writes its document and, when asked, its report.
/// Returns false, after saying why, when the file was refused or a write
/// failed.
fn convert_file(input: &Path, output: &Path, report: Option<&Path>, options: &Options) -> bool {
    let bytes = match fs::read(input) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("convert-v5: {}: {error}", input.display());
            return false;
        }
    };
    let conversion = match convert(&bytes, options) {
        Ok(conversion) => conversion,
        Err(refusal) => {
            eprintln!("convert-v5: {}: refused: {refusal}", input.display());
            return false;
        }
    };
    if let Err(error) = fs::write(output, conversion.document_json()) {
        eprintln!("convert-v5: {}: {error}", output.display());
        return false;
    }
    if let Some(report) = report
        && let Err(error) = fs::write(report, conversion.report_json())
    {
        eprintln!("convert-v5: {}: {error}", report.display());
        return false;
    }
    eprintln!(
        "convert-v5: {} -> {} ({} notices)",
        input.display(),
        output.display(),
        conversion.report.notices.len()
    );
    true
}

fn run(arguments: Arguments) -> Result<bool, String> {
    let Arguments {
        input,
        output,
        report,
        options,
    } = arguments;
    if !input.is_dir() {
        if same(&input, &output) || report.as_deref().is_some_and(|report| same(&input, report)) {
            return Err("the output or the report would overwrite the input".to_owned());
        }
        if report
            .as_deref()
            .is_some_and(|report| same(report, &output))
        {
            return Err("the output and the report are the same file".to_owned());
        }
        return Ok(convert_file(&input, &output, report.as_deref(), &options));
    }
    if report.is_some() {
        return Err("--report is for a single file; a folder gets <name>.report.json".to_owned());
    }
    fs::create_dir_all(&output).map_err(|error| format!("{}: {error}", output.display()))?;
    if same(&input, &output) {
        return Err("the output folder is the input folder".to_owned());
    }
    let entries = fs::read_dir(&input).map_err(|error| format!("{}: {error}", input.display()))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", input.display()))?;
        let name = entry.file_name();
        let Some(stem) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".mbs.json"))
        else {
            continue;
        };
        if !stem.is_empty() && entry.path().is_file() {
            names.push(stem.to_owned());
        }
    }
    // Byte order, so a run prints and converts in the same order everywhere.
    names.sort();
    let mut converted = 0;
    for stem in &names {
        let done = convert_file(
            &input.join(format!("{stem}.mbs.json")),
            &output.join(format!("{stem}.mbs.json")),
            Some(&output.join(format!("{stem}.report.json"))),
            &options,
        );
        converted += usize::from(done);
    }
    eprintln!("convert-v5: {converted} of {} files converted", names.len());
    Ok(converted == names.len())
}

fn main() -> ExitCode {
    let command = match parse(std::env::args_os().skip(1).collect()) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("convert-v5: {message}\n\n{USAGE}");
            return ExitCode::from(USAGE_ERROR);
        }
    };
    let arguments = match command {
        Command::Help => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Command::Convert(arguments) => arguments,
    };
    if !UNMAPPED.is_empty() {
        eprintln!(
            "convert-v5: warning: this converter is not finished: it does not convert {} \
             yet, so its documents leave them out and do not validate as v6",
            UNMAPPED.join(", ")
        );
    }
    match run(arguments) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(REFUSED),
        Err(message) => {
            eprintln!("convert-v5: {message}");
            ExitCode::from(USAGE_ERROR)
        }
    }
}
