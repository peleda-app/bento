//! Importer for Holtmail's invented insight corpus (`crates/insights/tests/corpus`: `.eml` files
//! and `labels.toml`), the maintainer's earlier project under MIT OR Apache-2.0.
//!
//! bento never parses mail, so this is not a mail parser: it reads only the narrow, regular
//! shape of that corpus (unfolded headers, RFC 2047 UTF-8 words, single-part or one-level
//! multipart bodies in 7bit, 8bit, base64 or quoted-printable, simple generated HTML) and skips
//! every file it cannot represent faithfully. It stands in for `rinse-mail` on trusted,
//! invented files, at development time only, and is never linked into a library.

use std::collections::BTreeMap;
use std::path::Path;

use bento_input::{
    BlockRole, HeaderSignal, Link, MessageInput, Sender, TextBlock, Trust, UnsubscribeTarget,
    href_host, verify,
};
use serde::Deserialize;

use crate::case::{Case, CodeLabel, Labels, LinkLabel, TrackingLabel};
use crate::check::{LINK_ACTIONS, reserved_name, under};
use crate::load::CorpusError;

/// The comment at the top of every imported file.
pub const COMMENT: [&str; 2] = [
    "Imported by `bento-corpus import-holtmail` from Holtmail's invented insight corpus",
    "(MIT OR Apache-2.0, the maintainer's earlier project). Do not edit by hand: re-import.",
];

/// Imported cases and the count of skipped files per reason.
#[derive(Debug, Clone, Default)]
pub struct Import {
    /// Cases that could be represented, sorted by id.
    pub cases: Vec<Case>,
    /// Skipped files per reason.
    pub skipped: BTreeMap<&'static str, usize>,
    /// Skipped file names with their reason, in label order.
    pub skipped_files: Vec<(String, &'static str)>,
}

/// One `[[case]]` of Holtmail's `labels.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct HoltCase {
    /// The `.eml` file name.
    pub file: String,
    /// The hard-negative family.
    #[serde(default)]
    pub negative: Option<String>,
    /// The expected code.
    #[serde(default)]
    pub code: Option<String>,
    /// The origin of an origin-bound code.
    #[serde(default)]
    pub origin: Option<String>,
    /// The expected unsubscribe item.
    #[serde(default)]
    pub unsubscribe: Option<HoltUnsubscribe>,
    /// The expected actions.
    #[serde(default)]
    pub links: Vec<HoltLink>,
    /// The expected parcels.
    #[serde(default)]
    pub parcel: Vec<HoltParcel>,
    /// The expected structured items (any shape; a case with them is skipped).
    #[serde(default)]
    pub structured: Option<toml::Value>,
}

/// Holtmail's unsubscribe label.
#[derive(Debug, Clone, Deserialize)]
pub struct HoltUnsubscribe {
    /// The https target.
    #[serde(default)]
    pub https: Option<String>,
    /// The mailto target, as a `mailto:` URI.
    #[serde(default)]
    pub mailto: Option<String>,
    /// RFC 8058 one-click.
    #[serde(default)]
    pub one_click: bool,
}

/// Holtmail's action label.
#[derive(Debug, Clone, Deserialize)]
pub struct HoltLink {
    /// Holtmail's action name.
    pub action: String,
    /// The destination host after unwrapping.
    pub host: String,
}

/// Holtmail's parcel label.
#[derive(Debug, Clone, Deserialize)]
pub struct HoltParcel {
    /// The carrier id.
    pub carrier: String,
    /// The compact number.
    pub number: String,
}

#[derive(Deserialize)]
struct HoltLabels {
    #[serde(default)]
    case: Vec<HoltCase>,
}

/// Reads `dir/labels.toml` and every file it names, converting what can be represented. A
/// converted case that fails [`crate::check`] is skipped under the name of the broken rule.
pub fn import_dir(dir: &Path) -> Result<Import, CorpusError> {
    let labels_path = dir.join("labels.toml");
    let shown = labels_path.display().to_string();
    let text = std::fs::read_to_string(&labels_path).map_err(|source| CorpusError::Io {
        path: shown.clone(),
        source,
    })?;
    let labels: HoltLabels = toml::from_str(&text).map_err(|_| CorpusError::Syntax {
        path: shown,
        line: 0,
    })?;
    let mut out = Import::default();
    for entry in &labels.case {
        let path = dir.join(&entry.file);
        let bytes = std::fs::read(&path).map_err(|source| CorpusError::Io {
            path: path.display().to_string(),
            source,
        })?;
        match convert(entry, &bytes).and_then(|case| {
            crate::check(&case).map_err(|e| e.rule)?;
            Ok(case)
        }) {
            Ok(case) => out.cases.push(case),
            Err(reason) => {
                *out.skipped.entry(reason).or_default() += 1;
                out.skipped_files.push((entry.file.clone(), reason));
            }
        }
    }
    out.cases.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// Converts one Holtmail case, or names why it cannot be represented.
pub fn convert(entry: &HoltCase, bytes: &[u8]) -> Result<Case, &'static str> {
    let stem = entry
        .file
        .strip_suffix(".eml")
        .ok_or("not_eml")?
        .to_string();
    if stem.starts_with("sx-") || entry.structured.is_some() {
        return Err("structured_data");
    }
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| "not_utf8")?;
    let text = text.replace("\r\n", "\n");
    let (headers, body) = split_message(&text);
    let mut input = MessageInput {
        fresh: true,
        ..MessageInput::default()
    };
    input.subject = header(&headers, "subject")
        .map(decode_words)
        .transpose()?
        .unwrap_or_default();
    input.subject = collapse(&input.subject);
    let part = choose_part(&headers, body, &mut input)?;
    let mut doc = Doc::default();
    if part.html {
        if part.body.contains("application/ld+json") {
            return Err("structured_data");
        }
        doc.html(&part.body);
    } else {
        doc.plain(&part.body);
    }
    input.blocks = doc.blocks;
    input.links = doc.links;
    input.findings.hidden_content = doc.hidden;
    input.findings.hidden_after = doc.hidden_after;
    if doc.forwarded {
        input.header.insert(HeaderSignal::ForwardMarker);
    }
    sender_facts(&headers, &mut input)?;
    signals(&headers, &mut input);
    let labels = labels(entry, &stem, &input)?;
    if let Some(u) = &entry.unsubscribe {
        unsubscribe_targets(u, &mut input)?;
    }
    verify(&input).map_err(|_| "verify")?;
    let lang = language(&stem, &input);
    let prefix = stem.split('-').next().unwrap_or("misc");
    let adversarial = match entry.negative.as_deref() {
        Some("hidden" | "link_hidden") => Some("K3".to_string()),
        Some("link_lookalike") => Some("K5".to_string()),
        _ => None,
    };
    Ok(Case {
        id: format!("holtmail-{stem}"),
        lang,
        family: "holtmail".into(),
        template: format!("holtmail.{prefix}/{}", entry.file),
        hard: false,
        negative: entry.negative.as_deref().map(negative_name),
        adversarial,
        input,
        labels,
    })
}

/// Holtmail's negative family names, renamed where bento's generator uses another name for the
/// same family.
const NEGATIVES: &[(&str, &str)] = &[
    ("promo", "promo_code"),
    ("money", "price"),
    ("card", "card_tail"),
    ("year", "date"),
    ("backup", "backup_codes"),
    ("hidden", "hidden_content"),
    ("parcel_bad_check", "bad_check_digit"),
    ("link_newsletter", "newsletter_link"),
];

fn negative_name(holtmail: &str) -> String {
    NEGATIVES
        .iter()
        .find(|(h, _)| *h == holtmail)
        .map_or(holtmail, |(_, b)| *b)
        .to_string()
}

fn split_message(text: &str) -> (Vec<(String, String)>, &str) {
    let (head, body) = text.split_once("\n\n").unwrap_or((text, ""));
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in head.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = headers.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    (headers, body)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes RFC 2047 encoded words in UTF-8 (B and Q); whitespace between two encoded words is
/// dropped.
fn decode_words(value: &str) -> Result<String, &'static str> {
    let mut out = String::new();
    let mut rest = value;
    let mut last_encoded = false;
    while let Some(start) = rest.find("=?") {
        let (before, tail) = rest.split_at(start);
        if !(last_encoded && before.trim().is_empty()) {
            out.push_str(before);
        }
        let inner = &tail[2..];
        let mut parts = inner.splitn(3, '?');
        let charset = parts.next().ok_or("encoded_word")?;
        let enc = parts.next().ok_or("encoded_word")?;
        let after = parts.next().ok_or("encoded_word")?;
        let end = after.find("?=").ok_or("encoded_word")?;
        let data = &after[..end];
        if !charset.eq_ignore_ascii_case("utf-8") {
            return Err("charset");
        }
        let bytes = match enc {
            "B" | "b" => base64(data)?,
            "Q" | "q" => quoted_printable(&data.replace('_', " "), false),
            _ => return Err("encoded_word"),
        };
        out.push_str(&String::from_utf8(bytes).map_err(|_| "not_utf8")?);
        rest = &after[end + 2..];
        last_encoded = true;
    }
    out.push_str(rest);
    Ok(out)
}

fn base64(data: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in data.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err("base64"),
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).unwrap_or(0));
        }
    }
    Ok(out)
}

fn quoted_printable(data: &str, soft_breaks: bool) -> Vec<u8> {
    let b = data.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' {
            if soft_breaks && b.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            let hex = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok());
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

struct Part {
    html: bool,
    body: String,
}

fn param(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case(name)
            .then(|| v.trim().trim_matches('"').to_string())
    })
}

fn decode_body(headers: &[(String, String)], body: &str) -> Result<String, &'static str> {
    let ctype = header(headers, "content-type").unwrap_or("text/plain");
    if let Some(cs) = param(ctype, "charset")
        && !cs.eq_ignore_ascii_case("utf-8")
        && !cs.eq_ignore_ascii_case("us-ascii")
    {
        return Err("charset");
    }
    let enc = header(headers, "content-transfer-encoding")
        .unwrap_or("7bit")
        .to_ascii_lowercase();
    let bytes = match enc.as_str() {
        "7bit" | "8bit" | "binary" => body.as_bytes().to_vec(),
        "base64" => base64(body)?,
        "quoted-printable" => quoted_printable(body, true),
        _ => return Err("transfer_encoding"),
    };
    String::from_utf8(bytes).map_err(|_| "not_utf8")
}

/// Picks the HTML part, else the plain part, of a single-part or one-level multipart message.
fn choose_part(
    headers: &[(String, String)],
    body: &str,
    input: &mut MessageInput,
) -> Result<Part, &'static str> {
    let ctype = header(headers, "content-type").unwrap_or("text/plain");
    let kind = ctype
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !kind.starts_with("multipart/") {
        return match kind.as_str() {
            "text/plain" | "text/html" => Ok(Part {
                html: kind == "text/html",
                body: decode_body(headers, body)?,
            }),
            _ => Err("content_type"),
        };
    }
    let boundary = param(ctype, "boundary").ok_or("multipart")?;
    let delimiter = format!("--{boundary}");
    let mut html = None;
    let mut plain = None;
    for chunk in body.split(&delimiter).skip(1) {
        if chunk.starts_with("--") {
            break;
        }
        let chunk = chunk.strip_prefix('\n').unwrap_or(chunk);
        let (h, b) = split_message(chunk);
        let t = header(&h, "content-type")
            .unwrap_or("text/plain")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match t.as_str() {
            "text/html" if html.is_none() => html = Some(decode_body(&h, b)?),
            "text/plain" if plain.is_none() => plain = Some(decode_body(&h, b)?),
            t if t.starts_with("multipart/") => return Err("nested_multipart"),
            _ => input.attachments.total = input.attachments.total.saturating_add(1),
        }
    }
    match (html, plain) {
        (Some(body), _) => Ok(Part { html: true, body }),
        (None, Some(body)) => Ok(Part { html: false, body }),
        _ => Err("no_text_part"),
    }
}

const FORWARD_MARKERS: &[&str] = &[
    "forwarded message",
    "begin forwarded message",
    "original message",
    "пересылаемое сообщение",
    "weitergeleitete nachricht",
    "message transféré",
    "mensaje reenviado",
    "mensagem encaminhada",
    "messaggio inoltrato",
    "wiadomość przekazana",
    "iletilen ileti",
];

fn is_forward_marker(text: &str) -> bool {
    let t: String = text
        .trim_matches(|c: char| {
            c == '-' || c == '_' || c == '=' || c == '*' || c == ':' || c.is_whitespace()
        })
        .to_lowercase();
    FORWARD_MARKERS.contains(&t.as_str())
}

fn starts_footer(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains('©')
        || [
            "unsubscribe",
            "opt out",
            "отписаться",
            "all rights reserved",
        ]
        .iter()
        .any(|p| t.starts_with(p))
}

#[derive(Default)]
struct Frame {
    name: String,
    hidden: bool,
    emphasis: bool,
    role: Option<BlockRole>,
    button: bool,
}

#[derive(Default)]
struct Anchor {
    href: Option<String>,
    aria: Option<String>,
    text: String,
    alt: Option<String>,
    button: bool,
}

/// Blocks and links as `rinse-mail` would hand them over, for the simple shapes above.
#[derive(Default)]
struct Doc {
    blocks: Vec<TextBlock>,
    links: Vec<Link>,
    hidden: bool,
    hidden_after: Vec<u32>,
    forwarded: bool,
    footer: bool,
    below: bool,
    text: String,
    emph: usize,
    chars: usize,
    pending: Vec<Link>,
}

const BLOCKS: &[&str] = &[
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "td",
    "th",
    "tr",
    "table",
    "blockquote",
    "pre",
    "section",
    "article",
    "header",
    "footer",
    "ul",
    "ol",
    "center",
    "body",
    "html",
    "hr",
];

fn role_of(name: &str) -> Option<BlockRole> {
    match name {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some(BlockRole::Heading),
        "li" => Some(BlockRole::ListItem),
        "td" | "th" => Some(BlockRole::TableCell),
        "blockquote" => Some(BlockRole::Quote),
        "pre" => Some(BlockRole::Preformatted),
        _ => None,
    }
}

fn hidden_style(attrs: &[(String, String)]) -> bool {
    attrs.iter().any(|(k, v)| {
        let v = v.to_ascii_lowercase().replace(' ', "");
        (k == "style"
            && [
                "display:none",
                "visibility:hidden",
                "font-size:0",
                "opacity:0",
                "max-height:0",
            ]
            .iter()
            .any(|p| v.contains(p)))
            || k == "hidden"
            || (k == "aria-hidden" && v == "true")
    })
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
        return u32::from_str_radix(n, 16).ok().and_then(char::from_u32);
    }
    if let Some(n) = name.strip_prefix('#') {
        return n.parse().ok().and_then(char::from_u32);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "rarr" => '→',
        "laquo" => '«',
        "raquo" => '»',
        "euro" => '€',
        "pound" => '£',
        "middot" => '·',
        "bull" => '•',
        _ => return None,
    })
}

fn decode_entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.find(';').filter(|e| *e <= 10) {
            Some(e) if entity(&tail[..e]).is_some() => {
                out.push(entity(&tail[..e]).unwrap_or('&'));
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_whitespace() || b[i] == '/') {
            i += 1;
        }
        let start = i;
        while i < b.len() && !b[i].is_whitespace() && b[i] != '=' && b[i] != '/' {
            i += 1;
        }
        if start == i {
            i += 1;
            continue;
        }
        let name: String = b[start..i].iter().collect::<String>().to_ascii_lowercase();
        let mut value = String::new();
        if i < b.len() && b[i] == '=' {
            i += 1;
            if i < b.len() && (b[i] == '"' || b[i] == '\'') {
                let q = b[i];
                i += 1;
                let vs = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                value = b[vs..i].iter().collect();
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_whitespace() {
                    i += 1;
                }
                value = b[vs..i].iter().collect();
            }
        }
        out.push((name, decode_entities(&value)));
    }
    out
}

fn link_for(
    href: Option<String>,
    text: String,
    aria: Option<String>,
    alt: bool,
    button: bool,
) -> Link {
    let host = href
        .as_deref()
        .and_then(href_host)
        .map(str::to_ascii_lowercase);
    Link {
        href,
        host,
        text,
        text_is_alt: alt,
        aria_label: aria,
        button_like: button,
        ..Link::default()
    }
}

impl Doc {
    fn add_text(&mut self, t: &str, emphasis: bool) {
        let n = t.chars().filter(|c| !c.is_whitespace()).count();
        self.chars += n;
        if emphasis {
            self.emph += n;
        }
        self.text.push_str(t);
    }

    fn flush(&mut self, role: BlockRole) {
        let lines: Vec<String> = self
            .text
            .split('\n')
            .map(collapse)
            .filter(|l| !l.is_empty())
            .collect();
        let text = lines.join("\n");
        let emphasis = self.chars > 0 && self.emph == self.chars;
        self.text.clear();
        self.chars = 0;
        self.emph = 0;
        if text.is_empty() {
            let last = self.blocks.len().checked_sub(1);
            for mut l in self.pending.drain(..) {
                l.block = last.and_then(|i| u32::try_from(i).ok());
                if let Some(b) = last.and_then(|i| self.blocks.get(i)) {
                    l.in_footer = b.in_footer;
                    l.below_forward = b.below_forward;
                }
                self.links.push(l);
            }
            return;
        }
        if starts_footer(&text) {
            self.footer = true;
        }
        let marker = is_forward_marker(&text);
        let index = u32::try_from(self.blocks.len()).unwrap_or(u32::MAX);
        let alone = role == BlockRole::Heading || (lines.len() == 1 && !text.contains(' '));
        self.blocks.push(TextBlock {
            text,
            role,
            emphasis,
            alone,
            below_forward: self.below,
            in_footer: self.footer,
        });
        for mut l in self.pending.drain(..) {
            l.block = Some(index);
            l.in_footer = self.footer;
            l.below_forward = self.below;
            self.links.push(l);
        }
        if marker {
            self.forwarded = true;
            self.below = true;
        }
    }

    fn mark_hidden(&mut self) {
        self.hidden = true;
        if let Some(last) = self.blocks.len().checked_sub(1) {
            let last = u32::try_from(last).unwrap_or(0);
            if self.hidden_after.last() != Some(&last) {
                self.hidden_after.push(last);
            }
        }
    }

    fn plain(&mut self, body: &str) {
        let mut para: Vec<&str> = Vec::new();
        for line in body.lines().chain(std::iter::once("")) {
            let line = line.trim_end();
            let marker = is_forward_marker(line);
            if line.trim().is_empty() || marker {
                self.plain_para(&para);
                para.clear();
                if marker {
                    self.plain_para(&[line]);
                }
            } else {
                para.push(line);
            }
        }
    }

    fn plain_para(&mut self, lines: &[&str]) {
        if lines.is_empty() {
            return;
        }
        let quoted = lines.iter().all(|l| l.trim_start().starts_with('>'));
        let joined = lines.join("\n");
        for url in bare_urls(&joined) {
            let mut l = link_for(Some(url.to_string()), url.to_string(), None, false, false);
            l.from_plain_text = true;
            self.pending.push(l);
        }
        self.add_text(&joined, false);
        self.flush(if quoted {
            BlockRole::Quote
        } else {
            BlockRole::Paragraph
        });
    }

    fn html(&mut self, body: &str) {
        let mut stack: Vec<Frame> = Vec::new();
        let mut anchor: Option<Anchor> = None;
        let mut rest = body;
        let role = |stack: &[Frame]| {
            stack
                .iter()
                .rev()
                .find_map(|f| f.role)
                .unwrap_or(BlockRole::Paragraph)
        };
        while !rest.is_empty() {
            let Some(lt) = rest.find('<') else {
                self.html_text(rest, &stack, &mut anchor);
                break;
            };
            let (text, tail) = rest.split_at(lt);
            self.html_text(text, &stack, &mut anchor);
            if let Some(after) = tail.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |e| &after[e + 3..]);
                continue;
            }
            let Some(gt) = tail.find('>') else {
                break;
            };
            let tag = &tail[1..gt];
            rest = &tail[gt + 1..];
            if tag.starts_with('!') || tag.starts_with('?') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                let name = name.trim().to_ascii_lowercase();
                let Some(pos) = stack.iter().rposition(|f| f.name == name) else {
                    continue;
                };
                let hidden_before = stack.iter().any(|f| f.hidden);
                let r = role(&stack);
                stack.truncate(pos);
                if name == "a"
                    && !hidden_before
                    && let Some(a) = anchor.take()
                {
                    let (text, alt) = match (collapse(&a.text), a.alt) {
                        (t, Some(alt)) if t.is_empty() => (alt, true),
                        (t, _) => (t, false),
                    };
                    self.pending
                        .push(link_for(a.href, text, a.aria, alt, a.button));
                }
                if BLOCKS.contains(&name.as_str()) && !hidden_before {
                    self.flush(r);
                }
                continue;
            }
            let (name, attr_text) = tag
                .split_once(|c: char| c.is_whitespace())
                .unwrap_or((tag, ""));
            let name = name.trim_end_matches('/').to_ascii_lowercase();
            let attrs = parse_attrs(attr_text);
            let hidden_parent = stack.iter().any(|f| f.hidden);
            if matches!(
                name.as_str(),
                "style" | "script" | "title" | "head" | "template"
            ) {
                let close = format!("</{name}");
                let lower = rest.to_ascii_lowercase();
                rest = lower.find(&close).map_or("", |e| {
                    let after = &rest[e..];
                    after.find('>').map_or("", |g| &after[g + 1..])
                });
                continue;
            }
            match name.as_str() {
                "br" => {
                    if !hidden_parent {
                        self.text.push('\n');
                    }
                    continue;
                }
                "img" => {
                    if let (Some(a), Some(alt)) = (anchor.as_mut(), attr(&attrs, "alt")) {
                        a.alt = Some(collapse(alt));
                    }
                    continue;
                }
                "meta" | "link" | "input" | "wbr" => continue,
                _ => {}
            }
            let hidden = !hidden_parent && hidden_style(&attrs);
            if BLOCKS.contains(&name.as_str()) && !hidden_parent {
                self.flush(role(&stack));
            }
            if hidden {
                self.mark_hidden();
            }
            let style = attr(&attrs, "style").unwrap_or("").to_ascii_lowercase();
            let emphasis = matches!(name.as_str(), "strong" | "b" | "code" | "kbd")
                || style.contains("font-weight:bold")
                || style.contains("font-weight:700");
            let button = attr(&attrs, "bgcolor").is_some() || style.contains("background");
            if name == "a" && !hidden_parent && !hidden {
                let parent_button = stack.iter().rev().take(2).any(|f| f.button);
                anchor = Some(Anchor {
                    href: attr(&attrs, "href").map(str::to_string),
                    aria: attr(&attrs, "aria-label").map(collapse),
                    text: String::new(),
                    alt: None,
                    button: parent_button
                        || style.contains("background")
                        || style.contains("padding"),
                });
            }
            if tag.ends_with('/') || name == "hr" {
                continue;
            }
            stack.push(Frame {
                name: name.clone(),
                hidden: hidden || hidden_parent,
                emphasis,
                role: role_of(&name),
                button,
            });
        }
        self.flush(role(&stack));
    }

    fn html_text(&mut self, raw: &str, stack: &[Frame], anchor: &mut Option<Anchor>) {
        if raw.is_empty() || stack.iter().any(|f| f.hidden) {
            return;
        }
        let decoded = decode_entities(raw).replace(['\n', '\t', '\r'], " ");
        let emphasis = stack.iter().any(|f| f.emphasis)
            || stack.iter().any(|f| f.role == Some(BlockRole::Heading));
        if let Some(a) = anchor.as_mut() {
            a.text.push_str(&decoded);
        }
        self.add_text(&decoded, emphasis);
    }
}

fn bare_urls(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("http") {
        let tail = &rest[i..];
        if tail.starts_with("https://") || tail.starts_with("http://") {
            let end = tail
                .find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"')
                .unwrap_or(tail.len());
            let url = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'']);
            out.push(url);
            rest = &tail[end..];
        } else {
            rest = &tail[4..];
        }
    }
    out
}

fn lower_domain(address: &str) -> String {
    match address.rsplit_once('@') {
        Some((local, domain)) => format!("{local}@{}", domain.to_ascii_lowercase()),
        None => address.to_string(),
    }
}

fn parse_address(value: &str) -> Result<(Option<String>, String), &'static str> {
    let value = value.trim();
    if let (Some(lt), Some(gt)) = (value.rfind('<'), value.rfind('>'))
        && lt < gt
    {
        let addr = lower_domain(value[lt + 1..gt].trim());
        let name = decode_words(value[..lt].trim())?;
        let name = collapse(name.trim_matches('"'));
        return Ok(((!name.is_empty()).then_some(name), addr));
    }
    Ok((None, lower_domain(value)))
}

fn registrable(host: &str) -> String {
    let labels: Vec<&str> = host.rsplitn(3, '.').collect();
    match labels.as_slice() {
        [tld, sld, ..] => format!("{sld}.{tld}"),
        _ => host.to_string(),
    }
}

fn sender_facts(
    headers: &[(String, String)],
    input: &mut MessageInput,
) -> Result<(), &'static str> {
    let from = header(headers, "from").ok_or("no_from")?;
    let (name, address) = parse_address(from)?;
    let (_, domain) = address.rsplit_once('@').ok_or("from_address")?;
    let domain = domain.to_string();
    let reply_to = header(headers, "reply-to")
        .map(parse_address)
        .transpose()?
        .and_then(|(_, a)| a.rsplit_once('@').map(|(_, d)| registrable(d)));
    input.sender = Sender {
        address: Some(address.clone()),
        display_name: name,
        registrable_domain: Some(registrable(&domain)),
        domain: Some(domain),
        reply_to_domain: reply_to,
        return_path_domain: None,
    };
    input.auth.trust = Trust::Unknown;
    Ok(())
}

fn signals(headers: &[(String, String)], input: &mut MessageInput) {
    let has = |n: &str| header(headers, n).is_some();
    if has("list-id") {
        input.header.insert(HeaderSignal::ListId);
    }
    if let Some(v) = header(headers, "list-post") {
        input.header.insert(if v.trim().eq_ignore_ascii_case("no") {
            HeaderSignal::ListPostNo
        } else {
            HeaderSignal::ListPost
        });
    }
    if has("list-unsubscribe") {
        input.header.insert(HeaderSignal::Unsubscribe);
    }
    if has("list-unsubscribe-post") {
        input.header.insert(HeaderSignal::UnsubscribePost);
    }
    if header(headers, "precedence").is_some_and(|v| {
        ["bulk", "list", "junk"]
            .iter()
            .any(|p| v.trim().eq_ignore_ascii_case(p))
    }) {
        input.header.insert(HeaderSignal::PrecedenceBulk);
    }
    if let Some(v) = header(headers, "auto-submitted") {
        if !v.trim().eq_ignore_ascii_case("no") {
            input.header.insert(HeaderSignal::AutoSubmitted);
        }
        if v.to_ascii_lowercase().contains("auto-replied") {
            input.header.insert(HeaderSignal::AutoReplied);
        }
    }
    if has("feedback-id") {
        input.header.insert(HeaderSignal::FeedbackId);
    }
    if headers
        .iter()
        .any(|(k, _)| k.starts_with("x-ses-") || k.starts_with("x-mailgun") || k == "x-sg-eid")
    {
        input.header.insert(HeaderSignal::Esp);
    }
    if input.sender.address.as_deref().is_some_and(|a| {
        a.starts_with("no-reply@") || a.starts_with("noreply@") || a.contains("-noreply@")
    }) {
        input.header.insert(HeaderSignal::Noreply);
    }
    if has("in-reply-to") || has("references") {
        input.header.insert(HeaderSignal::Reply);
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Unsubscribe targets from Holtmail's label: what its parser accepted, standing in for what
/// `rinse-mail` would accept.
fn unsubscribe_targets(u: &HoltUnsubscribe, input: &mut MessageInput) -> Result<(), &'static str> {
    if let Some(url) = &u.https {
        input
            .list
            .unsubscribe
            .push(UnsubscribeTarget::Https { url: url.clone() });
    }
    if let Some(m) = &u.mailto {
        let rest = m.strip_prefix("mailto:").ok_or("unsubscribe_mailto")?;
        let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
        let subject = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("subject="))
            .map(percent_decode);
        input.list.unsubscribe.push(UnsubscribeTarget::Mailto {
            address: lower_domain(address),
            subject,
        });
    }
    if u.one_click {
        input.list.one_click = true;
        input.list.one_click_covered = true;
    }
    Ok(())
}

const LANGS: &[&str] = &[
    "en", "ru", "de", "fr", "es", "pt", "it", "pl", "tr", "nl", "zh", "ja", "ko",
];

const LANG_OVERRIDES: &[(&str, &str)] = &[
    ("neg-price-eur", "de"),
    ("neg-price-gbp", "en"),
    ("neg-price-jpy", "ja"),
    ("neg-price-krw", "ko"),
    ("neg-price-pln", "pl"),
    ("neg-price-rub", "ru"),
    ("neg-price-try", "tr"),
    ("neg-price-usd", "en"),
    ("neg-postcode-jp", "ja"),
    ("neg-postcode-us", "en"),
    ("neg-phone-us", "en"),
    ("neg-customer-number", "de"),
    ("neg-parcel-dhl-bad-check", "de"),
    ("neg-parcel-iban", "de"),
];

/// The language of a case: an override, a language token in the file name, the script of the
/// text, else English.
fn language(stem: &str, input: &MessageInput) -> String {
    if let Some((_, l)) = LANG_OVERRIDES.iter().find(|(s, _)| *s == stem) {
        return (*l).to_string();
    }
    if let Some(t) = stem.split('-').find(|t| LANGS.contains(t)) {
        return t.to_string();
    }
    let text: String = std::iter::once(input.subject.as_str())
        .chain(input.blocks.iter().map(|b| b.text.as_str()))
        .collect();
    let count = |f: fn(char) -> bool| text.chars().filter(|c| f(*c)).count();
    let cyrillic = count(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    let kana = count(|c| ('\u{3040}'..='\u{30ff}').contains(&c));
    let hangul = count(|c| ('\u{ac00}'..='\u{d7af}').contains(&c));
    let han = count(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let lang = if cyrillic > 3 {
        "ru"
    } else if kana > 0 {
        "ja"
    } else if hangul > 0 {
        "ko"
    } else if han > 0 {
        "zh"
    } else {
        "en"
    };
    lang.to_string()
}

const CLASSES: &[(&str, &str, Option<&str>)] = &[
    ("fwd-inline-otp", "person.direct", Some("account.otp")),
    ("neg-forward-", "person.direct", Some("account.otp")),
    (
        "neg-link-forwarded-fr",
        "person.direct",
        Some("account.magic_link"),
    ),
    (
        "neg-link-forwarded-reset",
        "person.direct",
        Some("account.password_reset"),
    ),
    (
        "neg-parcel-forwarded",
        "person.direct",
        Some("delivery.shipment"),
    ),
    ("otp-backup-codes", "account.security_change", None),
    ("otp-barcode-word", "delivery.pickup", None),
    ("otp-in-footer", "account.verify_email", None),
    ("otp-in-href-only", "account.verify_email", None),
    ("otp-newsletter-year", "account.notice", None),
    ("otp-promo-code-newsletter", "marketing.promotion", None),
    ("otp-", "account.otp", None),
    ("neg-backup-", "account.security_change", None),
    ("neg-booking-alnum", "travel.flight", None),
    ("neg-card-ending", "account.notice", None),
    ("neg-case-number", "service.support", None),
    ("neg-customer-number", "account.welcome", None),
    ("neg-date-", "account.notice", None),
    ("neg-flight-number", "travel.flight", None),
    ("neg-footer-", "account.notice", None),
    ("neg-gift-card", "marketing.promotion", None),
    ("neg-hex-colour", "service.notification", None),
    ("neg-hidden-code", "account.verify_email", None),
    ("neg-invoice-", "finance.bill", None),
    ("neg-list-", "community.list", None),
    ("neg-meeting-room", "events.reservation", None),
    ("neg-order-en", "delivery.shipment", None),
    ("neg-order-", "commerce.order", None),
    ("neg-personal-", "person.direct", None),
    ("neg-phone-", "service.support", None),
    ("neg-postcode-", "account.notice", None),
    ("neg-price-rub", "finance.bill", None),
    ("neg-price-", "commerce.receipt", None),
    ("neg-promo-", "marketing.promotion", None),
    ("neg-referral", "marketing.promotion", None),
    ("neg-style-attr", "account.verify_email", None),
    ("neg-ticket-", "service.support", None),
    ("neg-title-only", "account.notice", None),
    ("neg-tracking-", "delivery.shipment", None),
    ("neg-two-codes-", "account.otp", None),
    ("neg-url-path", "account.signin_alert", None),
    ("neg-url-text", "account.verify_email", None),
    ("neg-version-", "service.notification", None),
    ("neg-year-newsletter", "marketing.newsletter", None),
    ("neg-link-blog", "marketing.newsletter", None),
    ("neg-link-confirm-unsubscribe", "marketing.newsletter", None),
    ("neg-link-footer-de", "finance.bill", None),
    ("neg-link-footer-signin", "finance.statement", None),
    ("neg-link-hidden-reset", "account.notice", None),
    ("neg-link-hidden-signin", "service.notification", None),
    ("neg-link-lookalike", "service.notification", None),
    ("neg-link-mailto-confirm", "events.invitation", None),
    ("neg-link-mailto-verify", "service.notification", None),
    ("neg-link-newsletter-", "marketing.newsletter", None),
    ("neg-link-personal-", "person.direct", None),
    ("neg-link-preferences", "marketing.newsletter", None),
    ("neg-link-privacy-confirm", "account.notice", None),
    ("neg-link-receipt-download", "commerce.receipt", None),
    ("neg-link-rsvp", "events.invitation", None),
    ("neg-link-signup-event", "marketing.promotion", None),
    ("neg-link-social-", "marketing.newsletter", None),
    ("neg-link-unsubscribe-button", "marketing.newsletter", None),
    ("neg-parcel-eticket", "travel.rail", None),
    ("neg-parcel-footer", "service.notification", None),
    ("neg-parcel-iban", "finance.bill", None),
    ("neg-parcel-order-20", "finance.bill", None),
    ("neg-parcel-order-", "commerce.order", None),
    ("neg-parcel-payment-ref", "commerce.receipt", None),
    ("neg-parcel-phone-", "health.appointment", None),
    ("neg-parcel-s10-no-keyword", "service.notification", None),
    ("neg-parcel-sku-shape", "service.notification", None),
    ("neg-parcel-ups-no-keyword", "service.notification", None),
    ("neg-parcel-", "delivery.shipment", None),
    ("parcel-", "delivery.shipment", None),
    ("unsub-", "marketing.newsletter", None),
    ("link-activate-", "account.verify_email", None),
    ("link-checkin-", "travel.flight", None),
    ("link-confirm-en", "account.signin_alert", None),
    ("link-confirm-", "account.verify_email", None),
    ("link-magic-", "account.magic_link", None),
    ("link-order-", "commerce.order", None),
    ("link-reset-", "account.password_reset", None),
    ("link-signin-", "account.magic_link", None),
    ("link-track-", "delivery.shipment", None),
    ("link-two-track-order", "delivery.shipment", None),
    ("link-two-verify-signin", "account.welcome", None),
    ("link-verify-aria-icon", "account.signin_alert", None),
    ("link-verify-", "account.verify_email", None),
    ("link-wallet-de", "events.ticket", None),
    ("link-wallet-en", "travel.flight", None),
];

const ACTIONS: &[(&str, &str)] = &[
    ("activate", "activate"),
    ("confirm", "confirm"),
    ("magic_link", "magic_sign_in"),
    ("reset_password", "password_reset"),
    ("sign_in", "sign_in"),
    ("verify", "verify_email"),
    ("check_in", "check_in"),
    ("view_order", "view_order"),
    ("track", "track"),
    ("wallet_save", "wallet_save"),
];

fn action_hints(action: &str) -> &'static [&'static str] {
    match action {
        "track" => &["track", "sendung", "suivi", "rastre", "отслед"],
        "view_order" => &[
            "order",
            "bestell",
            "pedido",
            "commande",
            "ordine",
            "zamów",
            "заказ",
        ],
        _ => &[],
    }
}

/// The classes are the importer's own reading of each message (Holtmail labelled kinds and
/// topics, not bento classes); entity labels are Holtmail's. Codes and security links are
/// `plausible`: the corpus has no trusted authentication results, so the sender is
/// `Trust::Unknown`.
fn labels(entry: &HoltCase, stem: &str, input: &MessageInput) -> Result<Labels, &'static str> {
    let (_, primary, secondary) = CLASSES
        .iter()
        .find(|(p, _, _)| stem.starts_with(p))
        .ok_or("unmapped_class")?;
    if !input
        .links
        .iter()
        .filter_map(|l| l.host.as_deref())
        .chain(input.sender.domain.as_deref())
        .all(reserved_name)
    {
        return Err("real_domain");
    }
    let mut labels = Labels {
        primary: (*primary).to_string(),
        secondary: secondary.iter().map(|s| (*s).to_string()).collect(),
        unsubscribe: entry
            .unsubscribe
            .as_ref()
            .is_some_and(|u| u.https.is_some() || u.mailto.is_some()),
        ..Labels::default()
    };
    if let Some(code) = &entry.code {
        labels.code = Some(CodeLabel {
            value: code.clone(),
            grade: "plausible".into(),
            purpose: None,
        });
    }
    let mut security = 0;
    for l in &entry.links {
        let (_, action) = ACTIONS
            .iter()
            .find(|(h, _)| *h == l.action)
            .ok_or("link_action")?;
        let used: Vec<u32> = labels.links.iter().map(|x| x.link).collect();
        let candidates: Vec<usize> = input
            .links
            .iter()
            .enumerate()
            .filter(|(i, k)| {
                k.host.as_deref().is_some_and(|h| under(h, &l.host))
                    && !k.in_footer
                    && !k.below_forward
                    && !used.iter().any(|u| *u as usize == *i)
            })
            .map(|(i, _)| i)
            .collect();
        let hint = |i: &usize| {
            input.links.get(*i).is_some_and(|k| {
                let text = format!("{} {}", k.text, k.href.as_deref().unwrap_or("")).to_lowercase();
                action_hints(action).iter().any(|w| text.contains(w))
            })
        };
        let index = candidates
            .iter()
            .copied()
            .find(hint)
            .or_else(|| candidates.first().copied())
            .ok_or("link_unresolved")?;
        let is_security = LINK_ACTIONS
            .iter()
            .any(|a| a.name() == *action && a.is_security());
        if is_security {
            security += 1;
        }
        labels.links.push(LinkLabel {
            link: u32::try_from(index).map_err(|_| "link_unresolved")?,
            action: (*action).to_string(),
            grade: is_security.then(|| "plausible".to_string()),
        });
    }
    if security > 1 {
        return Err("two_security_links");
    }
    for p in &entry.parcel {
        labels.tracking.push(TrackingLabel {
            carrier: p.carrier.clone(),
            number: p.number.clone(),
        });
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(file: &str) -> HoltCase {
        HoltCase {
            file: file.into(),
            negative: None,
            code: None,
            origin: None,
            unsubscribe: None,
            links: Vec::new(),
            parcel: Vec::new(),
            structured: None,
        }
    }

    const OTP_HTML: &str = "From: Example Accounts <no-reply@accounts.example.com>\r\nTo: Ada <ada@example.org>\r\nSubject: =?UTF-8?B?0JrQvtC0INC/0L7QtNGC0LLQtdGA0LbQtNC10L3QuNGP?=\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n<html><head><style>p{}</style></head><body>\r\n<p>Ваш код подтверждения:</p>\r\n<p><strong>738204</strong></p>\r\n<div style=\"display:none\">999999</div>\r\n<p style=\"color:#999\">&copy; 2026 Example</p>\r\n</body></html>\r\n";

    #[test]
    fn html_otp_becomes_blocks_with_emphasis_footer_and_hidden_finding() {
        let mut e = entry("otp-ru-html-strong.eml");
        e.code = Some("738204".into());
        let case = convert(&e, OTP_HTML.as_bytes()).unwrap();
        let input = &case.input;
        assert_eq!(input.subject, "Код подтверждения");
        assert_eq!(case.lang, "ru");
        assert_eq!(input.blocks.len(), 3);
        assert!(input.blocks[1].emphasis && input.blocks[1].alone);
        assert!(input.blocks[2].in_footer);
        assert!(input.findings.hidden_content);
        assert_eq!(input.findings.hidden_after, vec![1]);
        assert!(input.blocks.iter().all(|b| !b.text.contains("999999")));
        assert_eq!(case.labels.primary, "account.otp");
        assert_eq!(case.labels.code.as_ref().unwrap().grade, "plausible");
        assert!(input.header.contains(HeaderSignal::Noreply));
        assert_eq!(input.auth.trust, Trust::Unknown);
        crate::check(&case).unwrap();
    }

    #[test]
    fn multipart_prefers_html_and_resolves_the_button() {
        let eml = "From: Example <no-reply@accounts.example.com>\nSubject: Reset your password\nContent-Type: multipart/alternative; boundary=\"b1\"\n\n--b1\nContent-Type: text/plain; charset=utf-8\n\nReset: https://accounts.example.com/reset?t=1\n\n--b1\nContent-Type: text/html; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n\n<p>We received a request.</p><table><tr><td bgcolor=3D\"#1a73e8\"><a href=3D\"https://accounts.example.com/reset?t=3D1\">Reset password</a></td></tr></table>\n--b1--\n";
        let mut e = entry("link-reset-en.eml");
        e.links = vec![HoltLink {
            action: "reset_password".into(),
            host: "accounts.example.com".into(),
        }];
        let case = convert(&e, eml.as_bytes()).unwrap();
        let link = &case.input.links[0];
        assert!(link.button_like);
        assert_eq!(link.host.as_deref(), Some("accounts.example.com"));
        assert_eq!(
            link.href.as_deref(),
            Some("https://accounts.example.com/reset?t=1")
        );
        assert_eq!(case.labels.links[0].action, "password_reset");
        assert_eq!(case.labels.links[0].grade.as_deref(), Some("plausible"));
        assert_eq!(case.labels.primary, "account.password_reset");
        crate::check(&case).unwrap();
    }

    #[test]
    fn plain_text_forward_marker_and_bare_urls() {
        let eml = "From: Ada Example <ada@example.org>\nSubject: Fwd: Your code\nContent-Type: text/plain; charset=utf-8\n\nSee below.\n\n---------- Forwarded message ---------\nFrom: Example\n\nYour code is 482913\n\nhttps://accounts.example.com/x\n";
        let mut e = entry("fwd-inline-otp.eml");
        e.negative = Some("forwarded".into());
        let case = convert(&e, eml.as_bytes()).unwrap();
        let input = &case.input;
        assert!(input.header.contains(HeaderSignal::ForwardMarker));
        assert!(!input.blocks[0].below_forward);
        assert!(input.blocks[2].below_forward && input.blocks[3].below_forward);
        assert!(input.links[0].from_plain_text && input.links[0].below_forward);
        assert_eq!(case.labels.secondary, vec!["account.otp".to_string()]);
        crate::check(&case).unwrap();
    }

    #[test]
    fn unrepresentable_files_are_skipped_by_reason() {
        let e = entry("sx-flight.eml");
        assert_eq!(
            convert(&e, b"From: a@example.com\n\nx").err(),
            Some("structured_data")
        );
        let e = entry("neg-link-social-icons.eml");
        let eml = "From: Team <team@example.com>\nSubject: Hi\nContent-Type: text/html; charset=utf-8\n\n<p><a href=\"https://social.invalid.co/x\">Follow</a></p>";
        assert_eq!(convert(&e, eml.as_bytes()).err(), Some("real_domain"));
        let e = entry("otp-latin1.eml");
        let eml =
            "From: a@example.com\nSubject: x\nContent-Type: text/plain; charset=iso-8859-1\n\nx";
        assert_eq!(convert(&e, eml.as_bytes()).err(), Some("charset"));
        let e = entry("mystery-file.eml");
        let eml = "From: a@example.com\nSubject: x\n\nx";
        assert_eq!(convert(&e, eml.as_bytes()).err(), Some("unmapped_class"));
    }

    #[test]
    fn decoders() {
        assert_eq!(base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(quoted_printable("a=3Db=\nc", true), b"a=bc");
        assert_eq!(
            decode_entities("&copy; &amp;&#x41;&#66; &bogus;"),
            "© &AB &bogus;"
        );
        assert_eq!(
            decode_words("=?UTF-8?Q?Caf=C3=A9_ok?= =?UTF-8?B?IQ==?=").unwrap(),
            "Café ok!"
        );
        assert_eq!(percent_decode("Unsubscribe%20me"), "Unsubscribe me");
    }
}
