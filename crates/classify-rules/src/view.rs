use bento_extract::{Entity, EntityKind, Location, Prepared};
use bento_input::{BlockRole, HeaderSignal, HeaderSignals, Link, StructuredItem, TextBlock};
use bento_lexicon::{Concept, Group, Hits};
use bento_text::{is_cjk, is_word_char};

use crate::data::{ALL_ZONES, BODY, Cond, FOOTER, Fact, HEADING, LEAD, Rules, SUBJECT, Test};

/// Fewest lines with words that make prose, counted over the blocks (a block holding several
/// lines counts each line with words).
pub const PROSE_MIN_BLOCKS: usize = 2;
/// Fewest words in at least one block of prose.
pub const PROSE_SENTENCE_WORDS: usize = 5;
/// Fewest words over all blocks of prose.
pub const PROSE_MIN_WORDS: usize = 8;
/// Longest emphasized block, in folded characters, that still counts as a heading.
pub const HEADING_EMPHASIS_CHARS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Own,
    OwnFooter,
    Forward,
    ForwardFooter,
    Ignored,
}

fn place(block: &TextBlock) -> Place {
    if block.role == BlockRole::Quote {
        return Place::Ignored;
    }
    match (block.below_forward, block.in_footer) {
        (false, false) => Place::Own,
        (false, true) => Place::OwnFooter,
        (true, false) => Place::Forward,
        (true, true) => Place::ForwardFooter,
    }
}

/// What the rules see of one part of a message: its own content, or the forwarded content.
pub(crate) struct View<'a, 'e> {
    pub forwarded: bool,
    concepts: Vec<u8>,
    groups: [u8; 3],
    entities: Vec<&'e Entity>,
    structured: Vec<&'a StructuredItem>,
    facts: u16,
    header: HeaderSignals,
    sets: Vec<bool>,
}

impl View<'_, '_> {
    /// The zones in which any of `concepts` was found.
    pub(crate) fn zones_of(&self, concepts: &[Concept]) -> u8 {
        concepts.iter().fold(0, |m, c| m | self.concept(*c))
    }

    fn concept(&self, concept: Concept) -> u8 {
        self.concepts.get(concept.index()).copied().unwrap_or(0)
    }

    pub(crate) fn passes(&self, test: &Test) -> bool {
        test.all.iter().all(|c| self.holds(c))
            && (test.any.is_empty() || test.any.iter().any(|c| self.holds(c)))
            && !test.none.iter().any(|c| self.holds(c))
    }

    fn holds(&self, cond: &Cond) -> bool {
        match cond {
            Cond::Concept(concept, zones) => self.concept(*concept) & zones != 0,
            Cond::Group(group, zones) => {
                group_index(*group)
                    .and_then(|i| self.groups.get(i))
                    .copied()
                    .unwrap_or(0)
                    & zones
                    != 0
            }
            Cond::Entity(test) => self.entities.iter().any(|e| test.matches(e)),
            Cond::Structured(want) => self.structured.iter().any(|item| want.matches(item)),
            Cond::Header(signal) => self.header.contains(*signal),
            Cond::Fact(fact) => self.facts & fact.bit() != 0,
            Cond::Set(i) => self.sets.get(*i).copied().unwrap_or(false),
        }
    }

    fn settle(&mut self, rules: &Rules) {
        self.sets.clear();
        for set in &rules.sets {
            let value = self.passes(set);
            self.sets.push(value);
        }
    }
}

fn group_index(group: Group) -> Option<usize> {
    match group {
        Group::Values => Some(0),
        Group::Links => Some(1),
        Group::Classes => Some(2),
        Group::Markers => None,
    }
}

/// The two views of a message: its own content, and the forwarded content when there is any.
pub(crate) struct Views<'a, 'e> {
    pub own: View<'a, 'e>,
    pub forward: Option<View<'a, 'e>>,
}

/// Builds the views. Linear in the number of lexicon hits (times a logarithm of the number of
/// blocks), blocks, links, structured items and entities.
pub(crate) fn build<'a, 'e>(
    rules: &Rules,
    prepared: &Prepared<'a>,
    entities: &'e [Entity],
) -> Views<'a, 'e> {
    let input = prepared.input;
    let mut places: Vec<Place> = input.blocks.iter().map(place).collect();
    let mut first_forward = input.blocks.iter().position(|b| b.below_forward);
    let marker = input.header.contains(HeaderSignal::ForwardMarker);
    let flagged =
        marker || first_forward.is_some() || input.structured.iter().any(|s| s.below_forward);
    let text_marker = if flagged {
        None
    } else {
        text_forward_marker(prepared, &places)
    };
    if let Some(m) = text_marker {
        for p in places.iter_mut().skip(m + 1) {
            *p = match *p {
                Place::Own => Place::Forward,
                Place::OwnFooter => Place::ForwardFooter,
                other => other,
            };
        }
        first_forward = Some(m + 1).filter(|i| *i < input.blocks.len());
    }
    let link_forward = |link: &Link| {
        link.below_forward
            || text_marker.is_some_and(|m| link.block.is_some_and(|b| b as usize > m))
    };
    let has_forward = flagged || text_marker.is_some();
    let own_text_above = input
        .blocks
        .iter()
        .zip(&places)
        .take(text_marker.or(first_forward).unwrap_or(input.blocks.len()))
        .any(|(b, p)| *p == Place::Own && !b.text.trim().is_empty());
    let forwarded =
        marker || ((first_forward.is_some() || text_marker.is_some()) && own_text_above);
    let forward_start = first_forward
        .and_then(|i| prepared.block_range(i))
        .map_or(0, |(a, _)| a);

    let mut own_concepts = vec![0u8; Concept::ALL.len()];
    let mut fwd_concepts = vec![0u8; Concept::ALL.len()];
    for concept in Concept::ALL {
        let i = concept.index();
        let (mut own, mut fwd) = (0u8, 0u8);
        if prepared.subject_hits.any(*concept) {
            if has_forward {
                fwd |= SUBJECT;
            } else {
                own |= SUBJECT;
            }
        }
        body_zones(
            prepared,
            &prepared.body_hits,
            *concept,
            &places,
            rules.lead_chars,
            forward_start,
            &mut own,
            &mut fwd,
        );
        if let Some(slot) = own_concepts.get_mut(i) {
            *slot = own;
        }
        if let Some(slot) = fwd_concepts.get_mut(i) {
            *slot = fwd;
        }
    }

    let mut own_entities = Vec::new();
    let mut fwd_entities = Vec::new();
    for entity in entities {
        match entity_place(prepared, &places, has_forward, &link_forward, entity) {
            Some(false) => own_entities.push(entity),
            Some(true) => fwd_entities.push(entity),
            None => {}
        }
    }

    let own_structured = input
        .structured
        .iter()
        .filter(|s| !s.below_forward)
        .map(|s| &s.item)
        .collect();
    let fwd_structured = input
        .structured
        .iter()
        .filter(|s| s.below_forward)
        .map(|s| &s.item)
        .collect();

    let mut own_facts = 0u16;
    let mut set = |fact: Fact, on: bool| {
        if on {
            own_facts |= fact.bit();
        }
    };
    set(Fact::Forwarded, forwarded);
    set(Fact::Prose, prose(prepared, &places, Place::Own));
    set(
        Fact::Buttons,
        input
            .links
            .iter()
            .any(|l| l.button_like && !l.in_footer && !link_forward(l) && l.href.is_some()),
    );
    set(Fact::AutomatedSender, automated_sender(rules, prepared));
    set(
        Fact::SenderAligned,
        input.auth.trust.aligned_domain().is_some(),
    );
    set(Fact::MachineCode, !input.machine_codes.is_empty());
    set(
        Fact::MachineCodeCovered,
        input.machine_codes.iter().any(|m| m.covered),
    );
    set(Fact::Calendar, input.attachments.calendar);
    set(Fact::Pass, input.attachments.pass);
    set(
        Fact::LookalikeDigits,
        input
            .blocks
            .iter()
            .zip(&places)
            .filter(|(_, p)| **p == Place::Own)
            .take(MAX_LOOKALIKE_BLOCKS)
            .any(|(b, _)| has_lookalike_digits(&b.text)),
    );
    set(
        Fact::LegalFooter,
        own_concepts
            .get(Concept::Footer.index())
            .is_some_and(|zones| zones & FOOTER != 0),
    );

    let mut own = View {
        forwarded: false,
        groups: groups(&own_concepts),
        concepts: own_concepts,
        entities: own_entities,
        structured: own_structured,
        facts: own_facts,
        header: input.header,
        sets: Vec::new(),
    };
    own.settle(rules);

    let forward = has_forward.then(|| {
        let mut facts = 0u16;
        if prose(prepared, &places, Place::Forward) {
            facts |= Fact::Prose.bit();
        }
        if input
            .links
            .iter()
            .any(|l| l.button_like && !l.in_footer && link_forward(l) && l.href.is_some())
        {
            facts |= Fact::Buttons.bit();
        }
        let mut view = View {
            forwarded: true,
            groups: groups(&fwd_concepts),
            concepts: fwd_concepts,
            entities: fwd_entities,
            structured: fwd_structured,
            facts,
            header: HeaderSignals::EMPTY,
            sets: Vec::new(),
        };
        view.settle(rules);
        view
    });

    Views { own, forward }
}

fn groups(concepts: &[u8]) -> [u8; 3] {
    let mut groups = [0u8; 3];
    for (concept, mask) in Concept::ALL.iter().zip(concepts) {
        if let Some(slot) = group_index(concept.group()).and_then(|i| groups.get_mut(i)) {
            *slot |= mask;
        }
    }
    groups
}

#[allow(clippy::too_many_arguments)]
fn body_zones(
    prepared: &Prepared<'_>,
    hits: &Hits,
    concept: Concept,
    places: &[Place],
    lead_chars: usize,
    forward_start: usize,
    own: &mut u8,
    fwd: &mut u8,
) {
    let blocks = &prepared.input.blocks;
    const FROM_BODY: u8 = ALL_ZONES & !SUBJECT;
    for hit in hits.of(concept) {
        if *own & FROM_BODY == FROM_BODY && *fwd & FROM_BODY == FROM_BODY {
            break;
        }
        let at = hit.start as usize;
        let Some(i) = prepared.block_at(at) else {
            continue;
        };
        let (Some(block), Some(p)) = (blocks.get(i as usize), places.get(i as usize)) else {
            continue;
        };
        match p {
            Place::Own => *own |= content_zone(prepared, block, i, at, 0, lead_chars),
            Place::Forward => {
                *fwd |= content_zone(prepared, block, i, at, forward_start, lead_chars);
            }
            Place::OwnFooter => *own |= FOOTER,
            Place::ForwardFooter => *fwd |= FOOTER,
            Place::Ignored => {}
        }
    }
}

fn content_zone(
    prepared: &Prepared<'_>,
    block: &TextBlock,
    index: u32,
    at: usize,
    start: usize,
    lead_chars: usize,
) -> u8 {
    let mut zones = BODY;
    if at.saturating_sub(start) < lead_chars {
        zones |= LEAD;
    }
    let heading = block.role == BlockRole::Heading
        || (block.emphasis
            && prepared
                .block_range(index as usize)
                .is_some_and(|(a, b)| b.saturating_sub(a) <= HEADING_EMPHASIS_CHARS));
    if heading {
        zones |= HEADING;
    }
    zones
}

/// `Some(false)` for the message's own content, `Some(true)` for forwarded content, `None` for
/// what gives no votes (quotes, footers, places that do not exist).
fn entity_place(
    prepared: &Prepared<'_>,
    places: &[Place],
    has_forward: bool,
    link_forward: &dyn Fn(&Link) -> bool,
    entity: &Entity,
) -> Option<bool> {
    let input = prepared.input;
    let footer_ok = entity.kind() == EntityKind::Unsubscribe;
    match entity.location {
        Location::Subject { .. } => Some(has_forward),
        Location::Block { block, .. } => match places.get(block as usize)? {
            Place::Own => Some(false),
            Place::OwnFooter if footer_ok => Some(false),
            Place::Forward => Some(true),
            _ => None,
        },
        Location::Link { link } => {
            let link = input.links.get(link as usize)?;
            match (link_forward(link), link.in_footer) {
                (false, false) => Some(false),
                (false, true) if footer_ok => Some(false),
                (true, false) => Some(true),
                _ => None,
            }
        }
        Location::MachineCode { index } => input.machine_codes.get(index as usize).map(|_| false),
        Location::ListHeader => Some(false),
        Location::Structured { index } => input
            .structured
            .get(index as usize)
            .map(|s| s.below_forward),
    }
}

/// Most blocks read for a forward marker line.
const MAX_MARKER_BLOCKS: usize = 256;

/// The first own block holding a lexicon forward marker line, read only when the content pipeline
/// marked no forwarded content.
fn text_forward_marker(prepared: &Prepared<'_>, places: &[Place]) -> Option<usize> {
    let fold = &prepared.body.fold;
    places
        .iter()
        .enumerate()
        .take(MAX_MARKER_BLOCKS)
        .filter(|(_, p)| **p == Place::Own)
        .find_map(|(i, _)| {
            let chars = prepared.block_range(i).and_then(|(a, b)| fold.get(a..b))?;
            chars
                .split(|c| *c == '\n')
                .any(|line| prepared.lexicon.is_forward_marker_line(line))
                .then_some(i)
        })
}

fn prose(prepared: &Prepared<'_>, places: &[Place], want: Place) -> bool {
    let fold = &prepared.body.fold;
    let mut blocks = 0usize;
    let mut sentence = false;
    let mut words = 0usize;
    let mut punctuation = false;
    for (i, (block, p)) in prepared.input.blocks.iter().zip(places).enumerate() {
        if *p != want {
            continue;
        }
        if block.role == BlockRole::Heading {
            return false;
        }
        let Some(chars) = prepared.block_range(i).and_then(|(a, b)| fold.get(a..b)) else {
            continue;
        };
        let n = count_words(chars);
        blocks += chars
            .split(|c| *c == '\n')
            .filter(|line| count_words(line) > 0)
            .count();
        sentence |= n >= PROSE_SENTENCE_WORDS;
        words = words.saturating_add(n);
        punctuation |= chars
            .iter()
            .any(|c| matches!(c, '.' | '?' | '!' | '…' | '。' | '？' | '！'));
    }
    blocks >= PROSE_MIN_BLOCKS && sentence && words >= PROSE_MIN_WORDS && punctuation
}

/// Most own blocks read for look-alike digits.
const MAX_LOOKALIKE_BLOCKS: usize = 256;
/// Most characters of one block read for look-alike digits.
const MAX_LOOKALIKE_CHARS: usize = 4096;

/// A run of 4 to 12 letters and digits, at least 3 of them digits of any script, every other one
/// a letter read as a digit (`З`, `О`, `O`, `l`, `I` and their lower case, Greek omicron), and at
/// least one character that is not an ASCII digit: a code written so it shows one value and reads
/// another (SECURITY K2). The code extractor refuses such runs; the message still asks for a code.
pub(crate) fn has_lookalike_digits(text: &str) -> bool {
    let mut run: Vec<char> = Vec::new();
    let check = |run: &[char]| {
        let digits = run.iter().filter(|c| c.is_numeric()).count();
        (4..=12).contains(&run.len())
            && digits >= 3
            && run.iter().all(|c| {
                c.is_numeric()
                    || matches!(c, 'З' | 'з' | 'О' | 'о' | 'O' | 'o' | 'l' | 'I' | 'Ο' | 'ο')
            })
            && run.iter().any(|c| !c.is_ascii_digit())
    };
    for c in text.chars().take(MAX_LOOKALIKE_CHARS) {
        if c.is_alphanumeric() {
            run.push(c);
            continue;
        }
        if check(&run) {
            return true;
        }
        run.clear();
    }
    check(&run)
}

fn count_words(chars: &[char]) -> usize {
    let mut n = 0usize;
    let mut in_word = false;
    for &c in chars {
        if is_cjk(c) {
            n += 1;
            in_word = false;
        } else if is_word_char(c) {
            if !in_word {
                n += 1;
            }
            in_word = true;
        } else {
            in_word = false;
        }
    }
    n
}

fn automated_sender(rules: &Rules, prepared: &Prepared<'_>) -> bool {
    let Some(address) = prepared.input.sender.address.as_deref() else {
        return false;
    };
    let Some((local, _)) = address.rsplit_once('@') else {
        return false;
    };
    let local = local.to_ascii_lowercase();
    rules
        .automated_senders
        .iter()
        .any(|p| local.starts_with(p.as_str()))
}
