use std::collections::BTreeMap;
use std::sync::OnceLock;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use bento_extract::LinkAction;
use bento_input::is_valid_domain;
use serde::Deserialize;

pub(crate) const SOURCE: &str = include_str!("../data/links.toml");

const ACTIONS: [LinkAction; 14] = [
    LinkAction::VerifyEmail,
    LinkAction::Confirm,
    LinkAction::Activate,
    LinkAction::MagicSignIn,
    LinkAction::PasswordReset,
    LinkAction::ApproveSignIn,
    LinkAction::DenySignIn,
    LinkAction::SignIn,
    LinkAction::Pay,
    LinkAction::ViewOrder,
    LinkAction::Track,
    LinkAction::CheckIn,
    LinkAction::ManageBooking,
    LinkAction::WalletSave,
];

const ANY: &str = "any";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    weights: Weights,
    paths: BTreeMap<String, Vec<String>>,
    wallet: PrefixesFile,
    social: DomainsFile,
    skip: TokensFile,
    trackers: DomainsFile,
    wrapper: Vec<WrapperFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrefixesFile {
    prefixes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DomainsFile {
    domains: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokensFile {
    tokens: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrapperFile {
    name: String,
    host: String,
    path: Option<String>,
    path_prefix: Option<String>,
    decoder: String,
    #[serde(default)]
    params: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Weights {
    pub label: i32,
    pub context_label: i32,
    pub aria_label: i32,
    pub button_like: i32,
    pub standalone: i32,
    pub path_token: i32,
    pub first: i32,
    pub subject_agrees: i32,
    pub in_footer: i32,
    pub social: i32,
    pub wallet: i32,
    pub likely: i32,
    pub label_chars: usize,
    pub context_chars: usize,
}

/// A URL token and the action it names, if any.
#[derive(Debug, Clone)]
pub(crate) struct PathToken {
    pub token: String,
    pub action: Option<LinkAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decoder {
    Query,
    Percent,
    ProofpointV2,
    ProofpointV3,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HostPattern {
    Exact(String),
    Subdomains(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PathPattern {
    Any,
    Exact(String),
    Prefix(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Wrapper {
    pub host: HostPattern,
    pub path: PathPattern,
    pub decoder: Decoder,
    pub params: Vec<String>,
}

impl Wrapper {
    pub(crate) fn matches(&self, host: &str, path: &str) -> bool {
        let host_ok = match &self.host {
            HostPattern::Exact(h) => host == h,
            HostPattern::Subdomains(suffix) => host
                .strip_suffix(suffix.as_str())
                .and_then(|front| front.strip_suffix('.'))
                .is_some_and(|front| !front.is_empty() && !front.ends_with('.')),
        };
        let path_ok = match &self.path {
            PathPattern::Any => true,
            PathPattern::Exact(p) => path == p,
            PathPattern::Prefix(p) => path.starts_with(p.as_str()),
        };
        host_ok && path_ok
    }
}

/// The parsed embedded table.
pub(crate) struct Data {
    pub weights: Weights,
    pub paths: Vec<PathToken>,
    pub path_matcher: AhoCorasick,
    pub wallet: Vec<String>,
    pub social: Vec<String>,
    pub skip: Vec<String>,
    pub skip_matcher: AhoCorasick,
    pub trackers: Vec<String>,
    pub wrappers: Vec<Wrapper>,
    pub hash: String,
}

/// The embedded table, parsed once; the error names the broken rule.
pub(crate) fn embedded() -> Result<&'static Data, &'static str> {
    static CELL: OnceLock<Result<Data, &'static str>> = OnceLock::new();
    CELL.get_or_init(|| Data::parse(SOURCE))
        .as_ref()
        .map_err(|e| *e)
}

fn action(name: &str) -> Option<LinkAction> {
    ACTIONS.iter().copied().find(|a| a.name() == name)
}

fn matcher(patterns: &[&str]) -> Result<AhoCorasick, &'static str> {
    AhoCorasickBuilder::new()
        .match_kind(MatchKind::Standard)
        .build(patterns)
        .map_err(|_| "matcher")
}

fn domains(list: Vec<String>, rule: &'static str) -> Result<Vec<String>, &'static str> {
    if list.is_empty() || !list.iter().all(|d| is_valid_domain(d)) {
        return Err(rule);
    }
    Ok(list)
}

fn weights_ok(w: &Weights) -> bool {
    let all = [
        w.label,
        w.context_label,
        w.aria_label,
        w.button_like,
        w.standalone,
        w.path_token,
        w.first,
        w.subject_agrees,
        w.in_footer,
        w.social,
        w.wallet,
        w.likely,
    ];
    all.iter().all(|v| (-1000..=1000).contains(v))
        && w.likely > 0
        && w.subject_agrees >= 0
        && (1..=800).contains(&w.label_chars)
        && (1..=1024).contains(&w.context_chars)
}

fn wrapper(file: WrapperFile) -> Result<Wrapper, &'static str> {
    let name_ok = !file.name.is_empty()
        && file
            .name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !name_ok {
        return Err("wrapper_name");
    }
    let host = match file.host.strip_prefix("*.") {
        Some(suffix) if is_valid_domain(suffix) => HostPattern::Subdomains(suffix.to_string()),
        None if is_valid_domain(&file.host) => HostPattern::Exact(file.host),
        _ => return Err("wrapper_host"),
    };
    let path = match (file.path, file.path_prefix) {
        (None, None) => PathPattern::Any,
        (Some(p), None) if p.starts_with('/') => PathPattern::Exact(p),
        (None, Some(p)) if p.starts_with('/') => PathPattern::Prefix(p),
        _ => return Err("wrapper_path"),
    };
    let decoder = match file.decoder.as_str() {
        "query" => Decoder::Query,
        "percent" => Decoder::Percent,
        "proofpoint_v2" => Decoder::ProofpointV2,
        "proofpoint_v3" => Decoder::ProofpointV3,
        _ => return Err("wrapper_decoder"),
    };
    let params_ok = if decoder == Decoder::ProofpointV3 {
        file.params.is_empty()
    } else {
        !file.params.is_empty()
            && file
                .params
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    };
    if !params_ok {
        return Err("wrapper_params");
    }
    Ok(Wrapper {
        host,
        path,
        decoder,
        params: file.params,
    })
}

impl Data {
    pub(crate) fn parse(source: &str) -> Result<Self, &'static str> {
        let file: File = toml::from_str(source).map_err(|_| "syntax")?;
        if !weights_ok(&file.weights) {
            return Err("weights");
        }

        let mut paths = Vec::new();
        for (name, tokens) in file.paths {
            let action = match name.as_str() {
                ANY => None,
                other => Some(action(other).ok_or("paths_action")?),
            };
            for token in tokens {
                let shape = token.starts_with('/') || token.ends_with('=');
                let chars = token.len() >= 2
                    && token
                        .bytes()
                        .all(|b| (0x21..=0x7e).contains(&b) && !b.is_ascii_uppercase());
                if !shape || !chars {
                    return Err("paths_token");
                }
                paths.push(PathToken { token, action });
            }
        }
        if paths.is_empty() {
            return Err("paths_token");
        }
        let path_matcher = matcher(&paths.iter().map(|p| p.token.as_str()).collect::<Vec<_>>())?;

        let wallet = file.wallet.prefixes;
        if wallet.is_empty()
            || !wallet.iter().all(|p| {
                p.starts_with("https://")
                    && p.bytes()
                        .all(|b| (0x21..=0x7e).contains(&b) && !b.is_ascii_uppercase())
            })
        {
            return Err("wallet_prefix");
        }

        let skip = file.skip.tokens;
        if skip.is_empty()
            || !skip
                .iter()
                .all(|t| !t.is_empty() && t.trim() == t && t.to_lowercase() == *t)
        {
            return Err("skip_token");
        }
        let skip_matcher = matcher(&skip.iter().map(String::as_str).collect::<Vec<_>>())?;

        let wrappers = file
            .wrapper
            .into_iter()
            .map(wrapper)
            .collect::<Result<Vec<_>, _>>()?;
        if wrappers.is_empty() {
            return Err("wrapper_host");
        }

        let hash = blake3::hash(source.as_bytes()).to_hex();
        Ok(Self {
            weights: file.weights,
            paths,
            path_matcher,
            wallet,
            social: domains(file.social.domains, "social_domain")?,
            skip,
            skip_matcher,
            trackers: domains(file.trackers.domains, "tracker_domain")?,
            wrappers,
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }

    /// The first wrapper of the table that matches this lowercase host and path.
    pub(crate) fn wrapper_for(&self, host: &str, path: &str) -> Option<&Wrapper> {
        self.wrappers.iter().find(|w| w.matches(host, path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_table_parses_with_holtmail_weights() {
        let data = Data::parse(SOURCE).unwrap();
        let w = &data.weights;
        assert_eq!(
            (
                w.label,
                w.aria_label,
                w.button_like,
                w.path_token,
                w.first,
                w.in_footer,
                w.social,
                w.wallet,
                w.likely
            ),
            (400, 300, 150, 150, 50, -400, -300, 600, 600)
        );
        assert_eq!(
            (
                w.context_label,
                w.standalone,
                w.subject_agrees,
                w.label_chars,
                w.context_chars
            ),
            (300, 150, 50, 512, 256)
        );
        assert_eq!(data.hash.len(), 12);
        assert!(
            data.paths
                .iter()
                .any(|p| p.token == "token=" && p.action.is_none())
        );
        assert!(
            data.paths
                .iter()
                .any(|p| p.token == "/reset" && p.action == Some(LinkAction::PasswordReset))
        );
        assert!(data.social.iter().any(|d| d == "t.me"));
        assert!(data.trackers.iter().any(|d| d == "ct.sendgrid.net"));
        assert_eq!(data.wrappers.len(), 5);
        assert!(embedded().is_ok());
    }

    #[test]
    fn every_path_key_is_an_action_name() {
        let broken = SOURCE.replacen("verify_email = [", "verify = [", 1);
        assert_ne!(broken, SOURCE);
        assert_eq!(Data::parse(&broken).err(), Some("paths_action"));
    }

    #[test]
    fn tokens_need_a_shape() {
        let broken = SOURCE.replacen("\"/verify\",", "\"verify\",", 1);
        assert_eq!(Data::parse(&broken).err(), Some("paths_token"));
        let upper = SOURCE.replacen("\"/verify\",", "\"/Verify\",", 1);
        assert_eq!(Data::parse(&upper).err(), Some("paths_token"));
    }

    #[test]
    fn hosts_must_be_domains() {
        let social = SOURCE.replacen("\"fb.com\"", "\"fb\"", 1);
        assert_eq!(Data::parse(&social).err(), Some("social_domain"));
        let tracker = SOURCE.replacen("\"mjt.lu\"", "\"MJT.lu\"", 1);
        assert_eq!(Data::parse(&tracker).err(), Some("tracker_domain"));
        let wrapper = SOURCE.replacen("host = \"www.google.com\"", "host = \"*.\"", 1);
        assert_eq!(Data::parse(&wrapper).err(), Some("wrapper_host"));
    }

    #[test]
    fn wrappers_are_checked() {
        let decoder = SOURCE.replacen("decoder = \"proofpoint_v2\"", "decoder = \"rot13\"", 1);
        assert_eq!(Data::parse(&decoder).err(), Some("wrapper_decoder"));
        let both = SOURCE.replacen(
            "path = \"/url\"",
            "path = \"/url\"\npath_prefix = \"/u\"",
            1,
        );
        assert_eq!(Data::parse(&both).err(), Some("wrapper_path"));
        let params = SOURCE.replacen("params = [\"url\"]", "params = []", 1);
        assert_eq!(Data::parse(&params).err(), Some("wrapper_params"));
    }

    #[test]
    fn weights_are_bounded() {
        let broken = SOURCE.replacen("likely = 600", "likely = 0", 1);
        assert_eq!(Data::parse(&broken).err(), Some("weights"));
        let lowering = SOURCE.replacen("subject_agrees = 50", "subject_agrees = -50", 1);
        assert_ne!(lowering, SOURCE);
        assert_eq!(Data::parse(&lowering).err(), Some("weights"));
        assert_eq!(Data::parse("not toml [").err(), Some("syntax"));
    }

    #[test]
    fn the_hash_follows_the_table() {
        let changed = SOURCE.replacen("first = 50", "first = 51", 1);
        assert_ne!(
            Data::parse(&changed).unwrap().hash,
            Data::parse(SOURCE).unwrap().hash
        );
    }

    #[test]
    fn wrapper_hosts_match_exactly() {
        let data = Data::parse(SOURCE).unwrap();
        assert!(data.wrapper_for("www.google.com", "/url").is_some());
        assert!(data.wrapper_for("google.com", "/url").is_none());
        assert!(data.wrapper_for("www.google.com", "/search").is_none());
        assert!(
            data.wrapper_for("eur01.safelinks.protection.outlook.com", "/")
                .is_some()
        );
        assert!(
            data.wrapper_for("safelinks.protection.outlook.com", "/")
                .is_none()
        );
        assert!(
            data.wrapper_for("evilsafelinks.protection.outlook.com", "/")
                .is_none()
        );
        assert!(
            data.wrapper_for("safelinks.protection.outlook.com.evil.example", "/")
                .is_none()
        );
        assert!(
            data.wrapper_for("urldefense.com", "/v3/__https://a")
                .is_some()
        );
        assert!(
            data.wrapper_for("urldefense.proofpoint.com", "/v3/__https://a")
                .is_none()
        );
        assert!(data.wrapper_for("urldefense.com", "/v2/url").is_none());
    }
}
