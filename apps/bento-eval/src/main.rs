//! The `bento-eval` command: runs the corpus through the standard analyzer and reports, gates,
//! rewrites the baseline, lists failures, explains one train or regression case or writes the
//! golden snapshot.

use std::path::PathBuf;
use std::process::ExitCode;

use bento_eval::{
    Baseline, SplitName, analyzer, default_baseline_path, default_corpus_dir, default_golden_path,
    events_failures, gate, render_failures, render_report, run, run_events, snapshot,
};

const USAGE: &str = "usage:
  bento-eval report [--json PATH] [--reveal] [--corpus DIR]
  bento-eval gate [--baseline PATH] [--corpus DIR]
  bento-eval events [--corpus DIR]
  bento-eval baseline [--baseline PATH] [--corpus DIR]
  bento-eval failures --split train|holdout|regressions [--kind KIND] [--reveal] [--corpus DIR]
  bento-eval snapshot [--golden PATH] [--corpus DIR]
  bento-eval explain --id ID [--corpus DIR]";

#[derive(Default)]
struct Args {
    command: String,
    json: Option<PathBuf>,
    reveal: bool,
    corpus: Option<PathBuf>,
    baseline: Option<PathBuf>,
    golden: Option<PathBuf>,
    split: Option<String>,
    kind: Option<String>,
    id: Option<String>,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        command: raw.next().ok_or("missing command")?,
        ..Args::default()
    };
    while let Some(flag) = raw.next() {
        let mut value = || raw.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--json" => args.json = Some(value()?.into()),
            "--corpus" => args.corpus = Some(value()?.into()),
            "--baseline" => args.baseline = Some(value()?.into()),
            "--golden" => args.golden = Some(value()?.into()),
            "--split" => args.split = Some(value()?),
            "--kind" => args.kind = Some(value()?),
            "--id" => args.id = Some(value()?),
            "--reveal" => args.reveal = true,
            _ => return Err(format!("unknown argument {flag}")),
        }
    }
    Ok(args)
}

fn write(path: &PathBuf, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("bento-eval: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match command(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("bento-eval: {e}");
            ExitCode::from(2)
        }
    }
}

fn command(args: &Args) -> Result<ExitCode, String> {
    let corpus = args.corpus.clone().unwrap_or_else(default_corpus_dir);
    let baseline_path = args.baseline.clone().unwrap_or_else(default_baseline_path);
    let known = [
        "report", "gate", "baseline", "failures", "snapshot", "explain", "events",
    ];
    if !known.contains(&args.command.as_str()) {
        return Err(format!("unknown command {}\n{USAGE}", args.command));
    }
    if args.command == "events" {
        let r = run_events(&corpus).map_err(|e| e.to_string())?;
        println!("cases {}, labelled events cases {}", r.cases, r.labelled);
        for (source, n) in &r.proposals {
            println!("proposals from {source}: {n}");
        }
        for (reason, n) in &r.withheld {
            println!("withheld {reason}: {n}");
        }
        for id in &r.untrusted {
            println!("untrusted proposal: {id}");
        }
        for id in &r.signature_untrusted {
            println!("untrusted signature: {id}");
        }
        for (id, field) in &r.failed {
            println!("FAIL {id}: {field}");
        }
        return Ok(if events_failures(&r).is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        });
    }
    if args.command == "explain" {
        return explain(&corpus, args.id.as_deref().ok_or("explain needs --id ID")?);
    }
    let evaluation = run(&corpus).map_err(|e| e.to_string())?;
    match args.command.as_str() {
        "report" => {
            print!(
                "{}",
                render_report(&evaluation.report, &evaluation.scored, args.reveal)
            );
            if let Some(path) = &args.json {
                let mut text =
                    serde_json::to_string_pretty(&evaluation.report).map_err(|e| e.to_string())?;
                text.push('\n');
                write(path, &text)?;
                println!("\nwrote {}", path.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        "gate" => {
            let text = std::fs::read_to_string(&baseline_path)
                .map_err(|e| format!("{}: {e}", baseline_path.display()))?;
            let baseline = Baseline::from_json(&text)
                .ok_or_else(|| format!("{}: not a baseline", baseline_path.display()))?;
            let (mut failures, missing) = gate(&evaluation.report, &baseline);
            let events = run_events(&corpus).map_err(|e| e.to_string())?;
            failures.extend(events_failures(&events));
            for key in &missing {
                println!("note: baseline {key} is no longer defined");
            }
            for f in &failures {
                println!("FAIL {f}");
            }
            if failures.is_empty() {
                println!("gate passed");
                Ok(ExitCode::SUCCESS)
            } else {
                println!("gate failed: {} checks", failures.len());
                Ok(ExitCode::from(1))
            }
        }
        "baseline" => {
            write(&baseline_path, &Baseline::of(&evaluation.report).to_json())?;
            println!("wrote {}", baseline_path.display());
            Ok(ExitCode::SUCCESS)
        }
        "failures" => {
            let split = args
                .split
                .as_deref()
                .and_then(SplitName::from_name)
                .ok_or("failures needs --split train|holdout|regressions")?;
            let text =
                render_failures(&evaluation.scored, split, args.kind.as_deref(), args.reveal)
                    .map_err(|e| e.to_string())?;
            print!("{text}");
            Ok(ExitCode::SUCCESS)
        }
        _ => {
            let path = args.golden.clone().unwrap_or_else(default_golden_path);
            write(&path, &snapshot(&evaluation.scored))?;
            println!("wrote {}", path.display());
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn explain(corpus: &std::path::Path, id: &str) -> Result<ExitCode, String> {
    let split = bento_corpus::load_split(corpus).map_err(|e| e.to_string())?;
    let case = split
        .train
        .iter()
        .chain(&split.regressions)
        .find(|c| c.id == id)
        .ok_or("no train or regression case has that id; holdout cases are never explained")?;
    let analyzer = analyzer().map_err(|e| e.to_string())?;
    for (component, step) in analyzer.explain(&case.input) {
        let mut line = format!("{component:12} {}", step.rule);
        if let Some(score) = step.score {
            line.push_str(&format!(" score={score}"));
        }
        if let Some(at) = step.at {
            line.push_str(&format!(" at={at:?}"));
        }
        if let Some(skeleton) = &step.skeleton {
            line.push_str(&format!(" shape={skeleton}"));
        }
        if let Some(keyword) = &step.keyword {
            line.push_str(&format!(" phrase={keyword:?}"));
        }
        println!("{line}");
    }
    let lexicon = bento::Lexicon::embedded().map_err(|_| "lexicon unavailable")?;
    let rules = bento_classify_rules::RulesClassifier::new(lexicon).map_err(|e| e.to_string())?;
    let prepared = bento_extract::Prepared::new(&case.input, lexicon);
    let analysis = analyzer.analyze(&case.input);
    for fired in rules.explain(&prepared, &analysis.entities) {
        println!(
            "{:12} {} -> {} score={} zone={}{}",
            "vote",
            fired.rule,
            fired.class.as_str(),
            fired.score,
            fired.zone.unwrap_or("-"),
            if fired.forwarded { " forwarded" } else { "" }
        );
    }
    Ok(ExitCode::SUCCESS)
}
