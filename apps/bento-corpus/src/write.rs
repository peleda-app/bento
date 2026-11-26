use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::case::Case;
use crate::load::{CorpusError, render_file, write_text};

/// The file stem of a case: its template group (the part of `template` before `/`, with dots
/// and underscores as dashes) and its language, for example `account-magic-link-en`.
pub fn file_stem(case: &Case) -> String {
    let group = case.template.split('/').next().unwrap_or("misc");
    format!("{}-{}", group.replace(['.', '_'], "-"), case.lang)
}

/// Lays cases out as corpus files: `train/<stem>.toml`, or `holdout/<stem>.toml` for ids in
/// `holdout`, cases sorted by id inside a file, each file starting with `comment`. Keys are
/// paths relative to the corpus directory with `/` separators. Equal input gives equal bytes.
pub fn layout_files(
    cases: &[Case],
    holdout: &BTreeSet<String>,
    comment: &[&str],
) -> BTreeMap<String, String> {
    let mut groups: BTreeMap<String, Vec<&Case>> = BTreeMap::new();
    for case in cases {
        let dir = if holdout.contains(&case.id) {
            "holdout"
        } else {
            "train"
        };
        groups
            .entry(format!("{dir}/{}.toml", file_stem(case)))
            .or_default()
            .push(case);
    }
    groups
        .into_iter()
        .map(|(path, mut members)| {
            members.sort_by(|a, b| a.id.cmp(&b.id));
            let owned: Vec<Case> = members.into_iter().cloned().collect();
            (path, render_file(comment, &owned))
        })
        .collect()
}

/// Writes `files` under `dir`, then removes every other `.toml` file in `dir/train` and
/// `dir/holdout` that `keep` does not accept, so a regenerated corpus has no leftovers.
pub fn write_files(
    dir: &Path,
    files: &BTreeMap<String, String>,
    keep: impl Fn(&str) -> bool,
) -> Result<(), CorpusError> {
    for (rel, text) in files {
        write_text(&dir.join(rel), text)?;
    }
    for sub in ["train", "holdout"] {
        let path = dir.join(sub);
        if !path.is_dir() {
            continue;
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
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = format!("{sub}/{name}");
            if name.ends_with(".toml") && !files.contains_key(&rel) && !keep(&name) {
                std::fs::remove_file(entry.path()).map_err(|source| CorpusError::Io {
                    path: entry.path().display().to_string(),
                    source,
                })?;
            }
        }
    }
    Ok(())
}
