use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::case::Case;
use crate::record::{FORMAT, FileRecord, write_case};

/// Why the corpus could not be read or written. Carries paths, positions, case ids and rule
/// names, never message content.
#[derive(Debug, thiserror::Error)]
pub enum CorpusError {
    /// A file or directory could not be read or written.
    #[error("cannot access {path}")]
    Io {
        /// The path.
        path: String,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// A file is not valid TOML of the corpus schema.
    #[error("{path}: not a corpus file near line {line}")]
    Syntax {
        /// The path.
        path: String,
        /// The line of the first error, 1-based (0 when unknown).
        line: usize,
    },
    /// A file names another format.
    #[error("{path}: format is not {FORMAT}")]
    Format {
        /// The path.
        path: String,
    },
    /// A case record has a bad field.
    #[error("{path}: case {index}: {rule}")]
    Record {
        /// The path.
        path: String,
        /// The position of the case in its file, 0-based.
        index: usize,
        /// The broken rule.
        rule: &'static str,
    },
    /// Two cases share an id.
    #[error("duplicate case id {id}")]
    Duplicate {
        /// The id.
        id: String,
    },
}

/// Parses one corpus file. `path` is used in errors only.
pub fn parse_file(text: &str, path: &str) -> Result<Vec<Case>, CorpusError> {
    let file: FileRecord = toml::from_str(text).map_err(|e| CorpusError::Syntax {
        path: path.to_string(),
        line: e.span().map_or(0, |s| {
            text.get(..s.start)
                .map_or(0, |t| t.matches('\n').count() + 1)
        }),
    })?;
    if file.format != FORMAT {
        return Err(CorpusError::Format {
            path: path.to_string(),
        });
    }
    file.case
        .into_iter()
        .enumerate()
        .map(|(index, r)| {
            r.into_case().map_err(|rule| CorpusError::Record {
                path: path.to_string(),
                index,
                rule,
            })
        })
        .collect()
}

/// Renders cases as one corpus file: `comment` lines first (each prefixed with `# `), then
/// `format`, then the cases in the given order. Equal input gives equal bytes.
pub fn render_file(comment: &[&str], cases: &[Case]) -> String {
    let mut out = String::new();
    for line in comment {
        out.push_str("# ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("format = \"");
    out.push_str(FORMAT);
    out.push_str("\"\n");
    for case in cases {
        write_case(&mut out, case);
    }
    out
}

/// The corpus files of one subdirectory (`train`, `holdout` or `regressions`) of `dir`, sorted
/// by path; empty when the subdirectory does not exist.
pub fn corpus_files(dir: &Path, sub: &str) -> Result<Vec<PathBuf>, CorpusError> {
    let path = dir.join(sub);
    let mut files = Vec::new();
    if !path.is_dir() {
        return Ok(files);
    }
    let entries = std::fs::read_dir(&path).map_err(|source| CorpusError::Io {
        path: path.display().to_string(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| CorpusError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "toml") {
            files.push(p);
        }
    }
    files.sort();
    Ok(files)
}

/// The corpus as it is split on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Split {
    /// Cases under `train/`.
    pub train: Vec<Case>,
    /// Cases under `holdout/`: read only by the gate.
    pub holdout: Vec<Case>,
    /// Hand-written regression cases under `regressions/`, never in holdout.
    pub regressions: Vec<Case>,
}

fn load_sub(dir: &Path, sub: &str) -> Result<Vec<Case>, CorpusError> {
    let mut cases = Vec::new();
    for path in corpus_files(dir, sub)? {
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(&path).map_err(|source| CorpusError::Io {
            path: shown.clone(),
            source,
        })?;
        cases.extend(parse_file(&text, &shown)?);
    }
    Ok(cases)
}

/// Reads `dir/train`, `dir/holdout` and `dir/regressions` (each optional), in path order and
/// file order. Refuses duplicate ids across all three. Does not run [`crate::check`].
pub fn load_split(dir: &Path) -> Result<Split, CorpusError> {
    let split = Split {
        train: load_sub(dir, "train")?,
        holdout: load_sub(dir, "holdout")?,
        regressions: load_sub(dir, "regressions")?,
    };
    let mut seen = BTreeSet::new();
    for case in split
        .train
        .iter()
        .chain(&split.holdout)
        .chain(&split.regressions)
    {
        if !seen.insert(case.id.as_str()) {
            return Err(CorpusError::Duplicate {
                id: case.id.clone(),
            });
        }
    }
    Ok(split)
}

/// Reads the hand-written event and signature cases under `dir/events` (optional), in path and
/// file order. Refuses ids duplicated among them or with `split`. They are scored only by the
/// events part of the gate, never by the class and entity metrics. Does not run
/// [`crate::check`].
pub fn load_events(dir: &Path, split: &Split) -> Result<Vec<Case>, CorpusError> {
    let cases = load_sub(dir, "events")?;
    let mut seen: BTreeSet<&str> = split
        .train
        .iter()
        .chain(&split.holdout)
        .chain(&split.regressions)
        .map(|c| c.id.as_str())
        .collect();
    for case in &cases {
        if !seen.insert(case.id.as_str()) {
            return Err(CorpusError::Duplicate {
                id: case.id.clone(),
            });
        }
    }
    Ok(cases)
}

/// Every case of [`load_split`]: train, then holdout, then regressions.
pub fn load_dir(dir: &Path) -> Result<Vec<Case>, CorpusError> {
    let split = load_split(dir)?;
    let mut cases = split.train;
    cases.extend(split.holdout);
    cases.extend(split.regressions);
    Ok(cases)
}

/// Writes `text` to `path`, creating parent directories.
pub fn write_text(path: &Path, text: &str) -> Result<(), CorpusError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| CorpusError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    std::fs::write(path, text).map_err(|source| CorpusError::Io {
        path: path.display().to_string(),
        source,
    })
}
