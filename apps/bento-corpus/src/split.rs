use std::collections::{BTreeMap, BTreeSet};

use crate::case::Case;

/// The share of every stratum that goes to holdout, as a fraction `NUM / DEN`.
pub const HOLDOUT_NUM: usize = 1;
/// See [`HOLDOUT_NUM`].
pub const HOLDOUT_DEN: usize = 5;

/// A stratum: primary class, language and negative family.
pub type Stratum = (String, String, String);

/// The stratum of a case: primary class, language and negative family (`-` for none).
pub fn stratum(case: &Case) -> Stratum {
    (
        case.labels.primary.clone(),
        case.lang.clone(),
        case.negative.clone().unwrap_or_else(|| "-".to_string()),
    )
}

/// The rank key of a case id inside its stratum: 64-bit FNV-1a of the id.
pub fn rank(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// How many of a stratum of `n` cases go to holdout: `n / 5` rounded half up.
pub fn holdout_count(n: usize) -> usize {
    (n * HOLDOUT_NUM * 2 + HOLDOUT_DEN) / (HOLDOUT_DEN * 2)
}

/// The ids of the holdout cases: in every stratum, the [`holdout_count`] cases with the lowest
/// [`rank`] (ties by id). Deterministic and independent of the order of `cases`.
pub fn holdout_ids(cases: &[Case]) -> BTreeSet<String> {
    let mut strata: BTreeMap<Stratum, Vec<(u64, &str)>> = BTreeMap::new();
    for case in cases {
        strata
            .entry(stratum(case))
            .or_default()
            .push((rank(&case.id), case.id.as_str()));
    }
    let mut out = BTreeSet::new();
    for members in strata.values_mut() {
        members.sort_unstable();
        let k = holdout_count(members.len());
        out.extend(members.iter().take(k).map(|(_, id)| (*id).to_string()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_round_half_up() {
        let expected = [0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2];
        for (n, k) in expected.iter().enumerate() {
            assert_eq!(holdout_count(n), *k, "{n}");
        }
        assert_eq!(holdout_count(100), 20);
    }

    #[test]
    fn rank_is_fnv1a() {
        assert_eq!(rank(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(rank("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
