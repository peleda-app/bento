//! `bento-corpus`: generates, checks and imports bento's invented evaluation corpus.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

use bento_corpus::{
    Case, DEFAULT_SEED, check, generated_files, holdout_ids, holtmail, layout_files, load_events,
    load_split, stats, write_files,
};

const USAGE: &str = "usage:
  bento-corpus generate [--seed N] [--out DIR]
  bento-corpus check [DIR]
  bento-corpus import-holtmail <HOLTMAIL_CORPUS_DIR> [--out DIR]

DIR defaults to the repository's corpus/ directory.";

fn default_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

struct Args {
    command: String,
    positional: Vec<String>,
    seed: u64,
    out: Option<PathBuf>,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args, String> {
    let command = raw.next().ok_or("missing command")?;
    let mut args = Args {
        command,
        positional: Vec::new(),
        seed: DEFAULT_SEED,
        out: None,
    };
    while let Some(a) = raw.next() {
        match a.as_str() {
            "--seed" => {
                let v = raw.next().ok_or("--seed needs a value")?;
                args.seed = v.parse().map_err(|_| "--seed needs an unsigned integer")?;
            }
            "--out" => args.out = Some(PathBuf::from(raw.next().ok_or("--out needs a value")?)),
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => args.positional.push(a),
        }
    }
    Ok(args)
}

fn generate(args: &Args) -> Result<(), String> {
    let dir = args.out.clone().unwrap_or_else(default_dir);
    let files = generated_files(args.seed);
    write_files(&dir, &files, |name| name.starts_with("holtmail-")).map_err(|e| e.to_string())?;
    println!("wrote {} files under {}", files.len(), dir.display());
    Ok(())
}

fn run_check(args: &Args) -> Result<(), String> {
    let dir = args
        .positional
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(default_dir);
    let split = load_split(&dir).map_err(|e| e.to_string())?;
    let mut failures = 0usize;
    let all: Vec<&Case> = split
        .train
        .iter()
        .chain(&split.holdout)
        .chain(&split.regressions)
        .collect();
    for case in &all {
        if let Err(e) = check(case) {
            failures += 1;
            eprintln!("{e}");
        }
    }
    let generated: Vec<Case> = split
        .train
        .iter()
        .chain(&split.holdout)
        .filter(|c| c.family != "holtmail")
        .cloned()
        .collect();
    let expected = holdout_ids(&generated);
    let actual: BTreeSet<String> = split.holdout.iter().map(|c| c.id.clone()).collect();
    if expected != actual {
        failures += 1;
        eprintln!(
            "holdout split differs from the rule: {} cases expected, {} found",
            expected.len(),
            actual.len()
        );
    }
    let owned: Vec<Case> = all.into_iter().cloned().collect();
    let events = load_events(&dir, &split).map_err(|e| e.to_string())?;
    for case in &events {
        if let Err(e) = check(case) {
            failures += 1;
            eprintln!("{e}");
        }
    }
    println!(
        "train {}, holdout {}, regressions {}, events {}",
        split.train.len(),
        split.holdout.len(),
        split.regressions.len(),
        events.len()
    );
    print!("{}", stats(&owned));
    if failures > 0 {
        return Err(format!("{failures} problems"));
    }
    println!("all cases pass");
    Ok(())
}

fn import(args: &Args) -> Result<(), String> {
    let src = args
        .positional
        .first()
        .ok_or("import-holtmail needs the Holtmail corpus directory")?;
    let dir = args.out.clone().unwrap_or_else(default_dir);
    let imported = holtmail::import_dir(&PathBuf::from(src)).map_err(|e| e.to_string())?;
    for case in &imported.cases {
        check(case).map_err(|e| e.to_string())?;
    }
    let files = layout_files(&imported.cases, &BTreeSet::new(), &holtmail::COMMENT);
    write_files(&dir, &files, |name| !name.starts_with("holtmail-")).map_err(|e| e.to_string())?;
    println!(
        "imported {} cases into {} files under {}",
        imported.cases.len(),
        files.len(),
        dir.display()
    );
    for (reason, n) in &imported.skipped {
        println!("  skipped {n:>4}  {reason}");
    }
    for (file, reason) in &imported.skipped_files {
        println!("    {file}: {reason}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match args.command.as_str() {
        "generate" => generate(&args),
        "check" => run_check(&args),
        "import-holtmail" => import(&args),
        _ => Err(format!("unknown command {}\n{USAGE}", args.command)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
