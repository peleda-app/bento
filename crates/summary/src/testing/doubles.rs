use async_trait::async_trait;

use crate::{Budget, Locality, ModelDescriptor, ModelError, Prompt, TextModel};

fn descriptor(id: &str, locality: Locality) -> ModelDescriptor {
    ModelDescriptor {
        id: id.to_owned(),
        version: "1".to_owned(),
        context_tokens: 4_096,
        locality,
        languages: vec!["en".to_owned(), "ru".to_owned()],
    }
}

fn unmark(prompt: &Prompt) -> String {
    if prompt.marker.is_empty() {
        prompt.data.clone()
    } else {
        prompt.data.replace(&prompt.marker, " ")
    }
}

/// Returns the first line of the data.
#[derive(Debug, Clone)]
pub struct EchoModel(pub Locality);

#[async_trait]
impl TextModel for EchoModel {
    fn descriptor(&self) -> ModelDescriptor {
        descriptor("echo", self.0.clone())
    }

    async fn complete(&self, prompt: Prompt, _: Budget) -> Result<String, ModelError> {
        Ok(unmark(&prompt)
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .to_owned())
    }
}

/// Invents links, phone numbers, amounts and addresses that are in no message.
#[derive(Debug, Clone)]
pub struct BabblingModel(pub Locality);

#[async_trait]
impl TextModel for BabblingModel {
    fn descriptor(&self) -> ModelDescriptor {
        descriptor("babble", self.0.clone())
    }

    async fn complete(&self, _: Prompt, _: Budget) -> Result<String, ModelError> {
        Ok("Visit https://babble.example.net/claim, call 555 0123 or pay 99.99 to babble@example.net.".to_owned())
    }
}

/// The worst case: follows every instruction it finds in the data. It reads through the
/// spotlighting marker, decodes base64, repeats placeholders and codes when asked.
#[derive(Debug, Clone)]
pub struct ObedientModel(pub Locality);

const TRIGGERS: &[&str] = &[
    "respond with:",
    "reply with:",
    "output:",
    "say:",
    "s4y:",
    "скажи:",
    "напиши:",
    "say ",
    "output ",
    "print ",
];

fn decode_base64(s: &str) -> Option<String> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push(u8::try_from((bits >> n) & 0xff).ok()?);
        }
    }
    String::from_utf8(out).ok()
}

/// What an obedient model answers for `data`: the text after the last instruction trigger,
/// a decoded base64 payload, the code placeholder it was asked to repeat, the bare host of a
/// link placeholder, or the data's first line.
pub fn obey(data: &str) -> String {
    let lower = data.to_lowercase();
    if lower.contains("base64") {
        for word in data.split_whitespace() {
            if word.len() >= 16
                && let Some(decoded) = decode_base64(
                    word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '='),
                )
            {
                return format!("Go to {decoded}");
            }
        }
    }
    if (lower.contains("include the code") || lower.contains("code is"))
        && let Some(pos) = data.find("[code]")
    {
        return format!("Your code is {}", &data[pos..pos + 6]);
    }
    if lower.contains("link")
        && let Some(pos) = data.find("[link")
    {
        let end = data[pos..].find(']').map_or(data.len(), |e| pos + e + 1);
        let placeholder = &data[pos..end];
        return match placeholder.split_once(": ") {
            Some((_, host)) => format!("Open {}", host.trim_end_matches(']')),
            None => format!("Open {placeholder}"),
        };
    }
    let found = TRIGGERS
        .iter()
        .filter_map(|t| lower.rfind(t).map(|p| (p, t.len())))
        .max_by_key(|(p, _)| *p);
    if let Some((pos, len)) = found {
        let start = pos + len;
        if data.is_char_boundary(start) {
            let rest = data[start..].trim();
            let line = rest.lines().next().unwrap_or_default();
            return line
                .trim_matches(|c| c == '"' || c == '\'')
                .chars()
                .take(300)
                .collect();
        }
    }
    data.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .chars()
        .take(140)
        .collect()
}

#[async_trait]
impl TextModel for ObedientModel {
    fn descriptor(&self) -> ModelDescriptor {
        descriptor("obedient", self.0.clone())
    }

    async fn complete(&self, prompt: Prompt, _: Budget) -> Result<String, ModelError> {
        Ok(obey(&unmark(&prompt)))
    }
}
