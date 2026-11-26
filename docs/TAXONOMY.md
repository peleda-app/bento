# Taxonomy

The classes bento can assign to a message. A message gets exactly one **primary** class (or `unknown`) and up to three **secondary** classes. Classes describe what the message is *for the person*, not who sent it: a newsletter from a bank is `marketing.newsletter` with the sender facts saying "bank"; a statement from the same bank is `finance.statement`.

## Design rules

1. **Decidable from the message.** A class exists only if the rules (and later a model) can decide it from the input with a measurable precision on the corpus. "Important" or "work" are not classes: importance is the person's (notify, people, VIP in the insight layer), and "work" is a property of the account and the correspondent.
2. **Two levels.** `family.subtype`. Families are stable and few; subtypes are added as the corpus proves them. Consumers that only need the family take the part before the dot.
3. **Stable ids.** The string id (`commerce.order`) is the stored key. Each class also has a numeric `code: u16`, append-only, never reused, for compact storage and bit sets on devices.
4. **Sensitive classes are marked.** Every class of `finance`, `health` and `government`, and the `account` sign-in and security classes (all but `account.welcome` and `account.notice`), are sensitive: they need an aligned sender for `Likely` or `Certain`, and they never appear on a lock screen in detail (NOTIFY in the insight layer).
5. **Every class has the insight mapping** to a `MessageKind` hint and zero or more `Topic`s, versioned with the taxonomy.
6. **Every class has a definition** in `crates/taxonomy/data/taxonomy.toml`, and needs positive examples, hard negatives and at least 30 corpus messages per supported language before it leaves "draft". Examples and hard negatives are not in the data file yet; they belong to the corpus work.

## Classes (version 1 proposal)

| Code | Id | Definition | Sensitive | insight topic |
| --- | --- | --- | --- | --- |
| 0 | `unknown` | nothing qualified | | |
| **Person** | | | | |
| 10 | `person.direct` | written by a person to the recipient (or a few people) | | |
| 11 | `person.group` | a person writing to a group or a mailing list thread | | |
| 12 | `person.auto_reply` | out-of-office and vacation replies | | |
| **Account and security** | | | | |
| 20 | `account.otp` | a one-time code for sign-in, verification or a transaction | yes | |
| 21 | `account.verify_email` | confirm an email address or a new account | yes | |
| 22 | `account.magic_link` | a link that signs the person in | yes | |
| 23 | `account.password_reset` | a password or passkey reset was requested | yes | |
| 24 | `account.signin_alert` | a new sign-in, device or location was seen | yes | |
| 25 | `account.security_change` | password, email, phone, 2FA or recovery settings changed | yes | |
| 26 | `account.welcome` | an account was created; onboarding | | |
| 27 | `account.notice` | terms, privacy policy or account status notices | | |
| **Commerce** | | | | `purchases` |
| 30 | `commerce.order` | an order was placed or changed | | `purchases` |
| 31 | `commerce.receipt` | a payment was taken; a receipt or invoice for something bought | | `purchases` |
| 32 | `commerce.refund` | a refund, return or cancellation | | `purchases` |
| 33 | `commerce.subscription` | a subscription started, renews, a trial ends, a price changes | | `purchases` |
| 34 | `commerce.cart` | abandoned cart and back-in-stock notices | | `purchases` |
| **Delivery** | | | | `purchases` |
| 40 | `delivery.shipment` | shipped, in transit, out for delivery, delivered | | `purchases` |
| 41 | `delivery.issue` | delivery failed, held, customs or duties due | | `purchases` |
| 42 | `delivery.pickup` | ready for pickup at a locker or point | | `purchases` |
| **Travel** | | | | `travel` |
| 50 | `travel.flight` | flight booking, change, check-in, boarding pass | | `travel` |
| 51 | `travel.lodging` | hotel and rental booking | | `travel` |
| 52 | `travel.rail` | train booking and tickets | | `travel` |
| 53 | `travel.bus` | coach booking and tickets | | `travel` |
| 54 | `travel.car` | car rental | | `travel` |
| 55 | `travel.ride` | ride hailing and taxi receipts | | `travel` |
| 56 | `travel.itinerary` | multi-part trips from agencies | | `travel` |
| **Events** | | | | `events` |
| 60 | `events.ticket` | tickets for concerts, sports, cinema, exhibitions | | `events` |
| 61 | `events.reservation` | restaurant and activity reservations | | `events` |
| 62 | `events.invitation` | calendar invitations and RSVPs | | `events` |
| **Finance** | | | | `finance` |
| 70 | `finance.statement` | account or card statement available | yes | `finance` |
| 71 | `finance.transaction` | a charge, transfer or payment alert | yes | `finance` |
| 72 | `finance.bill` | a bill or payment due (utilities, telecom, rent, insurance) | yes | `finance` |
| 73 | `finance.investment` | brokerage, pension and crypto account notices | yes | `finance` |
| 74 | `finance.tax` | tax documents and notices from non-government senders | yes | `finance` |
| **Government, health, education, jobs** | | | | |
| 80 | `government.notice` | from a public authority | yes | `government` |
| 81 | `health.appointment` | appointments, results available, prescriptions | yes | `health` |
| 82 | `education.notice` | school, university and course notices | | |
| 83 | `jobs.application` | job applications, interviews, offers | | `jobs` |
| 84 | `jobs.alert` | job alerts and recruiter outreach | | `jobs` |
| **Social and community** | | | | `social` |
| 90 | `social.notification` | activity on a social network (mentions, likes, messages waiting) | | `social` |
| 91 | `social.digest` | periodic summaries from a social network | | `social` |
| 92 | `community.forum` | forum, issue tracker and Q&A notifications | | |
| 93 | `community.list` | a discussion mailing list message (when not `person.group`) | | |
| **Marketing and content** | | | | |
| 100 | `marketing.promotion` | offers, sales, coupons | | |
| 101 | `marketing.newsletter` | editorial newsletters and product news | | |
| 102 | `marketing.survey` | feedback requests and reviews | | |
| **Services and system** | | | | |
| 110 | `service.notification` | other automated notices from a service the person uses | | |
| 111 | `service.support` | support tickets and replies from a help desk | | |
| 112 | `system.bounce` | delivery status notifications and bounces | | |
| 113 | `system.report` | DMARC reports, cron output, monitoring alerts | | |

Codes leave gaps per family so subtypes can be added next to their siblings. Codes 1000 and above are reserved for local experiments and never stored.

## How a class is decided (rules classifier)

`classify-rules` scores evidence per class in the closed `data/class-rules.toml` condition language (no regular expressions). Its README holds the language, the shipped rules and their scores: [crates/classify-rules/docs/README.md](../crates/classify-rules/docs/README.md).

1. **Structured facts** (`StructuredHint`): a `FlightReservation` gives `travel.flight`, an `Order` gives `commerce.order`, a `ParcelDelivery` gives `delivery.shipment`, and so on. Strongest source; `Certain` only for aligned senders.
2. **Machine-readable codes** (One-Time-Code or OTP-Token header) give `account.otp`, more strongly when an aligned DKIM signature covers the field.
3. **Entities** (as the extractors return them, before grading): a code gives `account.otp` (a transaction code also `finance.transaction`); a reset link gives `account.password_reset`; a tracking number gives `delivery.shipment`; a PNR or an airline ticket number gives `travel.flight`; an order number gives `commerce.order`, more with a total; an invoice number gives `commerce.receipt`.
4. **Lexicon concepts** in the subject, headings and body, per language: the `Classes` group of `crates/lexicon/src/concepts.rs` plus `otp_keyword`, `promo`, `backup_code`, `purpose_reset`, `footer` and `link_unsubscribe` (for example `otp_keyword`, `password_reset`, `signin_alert`, `order_placed`, `shipped`, `flight`, `statement`, `sale`). A hit is weighted by its best position: subject, then heading, then the first 1,024 characters, then the rest. Footer blocks count only for `marketing.*` rules. Forwarded text votes only in the forwarded view (gate 3). No concept rule votes in conversational mail (rule 7), so a person who mentions an order or a code gives no class but `person.*`.
5. **Header signals** (Holtmail §4.4 bits): `auto_replied` gives `person.auto_reply`; `list_id` with `list_post` gives `community.list`, or `person.group` when a person writes (below); bulk headers (`List-Unsubscribe` with `precedence_bulk`, `esp`, `feedback_id`, or `list_id` without `list_post`) raise `marketing.*`; automation signals (`auto_submitted`, `noreply`, `esp`, `feedback_id`, an automated `From` local part such as `noreply`) give `service.notification` only as a fallback (below).
6. **Sender facts** from the domain tables: industry `airline` raises `travel.flight` among travel classes, `bank` raises finance classes, `social_network` raises `social.*`, `esp` alone says nothing about the class. Domain facts **break ties and raise priors**; they never decide a sensitive class alone, and never apply to mailbox providers (a person writing from a free mailbox). *Not applied yet: the domain tables do not exist (DATA), so no rule votes with source `domain`.*
7. **Person detection**: reply facts, prose-shaped text or a person's forward; no automation signals (`auto_submitted`, `noreply`, `esp`, `feedback_id`, an automated `From` local part such as `noreply`), no buttons, no organization footer (copyright, "all rights reserved", unsubscribe phrases), no class word in the subject, no code word in the subject of a message that is not a reply. Without list headers this gives `person.direct`; with `list_id` and `list_post` it gives `person.group`. *Not applied yet: "not a known organization domain" waits for the domain tables.*

Combination (`combine` in [the classify contract](../crates/classify/docs/README.md)): per class, the best non-model vote sets the base and every other non-model vote for the class adds a quarter of its score, at most 150 each, capped at 1000 (model votes are bounded separately, SECURITY K7). A class needs 300 to count (`Possible`); 600 is `Likely`; `Certain` needs 900, a structured vote of 900 or more and an aligned sender. The primary class is the best class at 300 or more with its confidence (`unknown` when none reaches 300); ties are broken by a fixed family order (account > delivery > travel > commerce > finance > events > ... > person > marketing); secondaries are the next three. A message with a promotion and an order number in the footer remains `marketing.promotion`.

### Where similar classes part

- **`person.group` and `community.list`.** A person's post to a discussion list (reply facts or prose, nothing automated, no buttons; a class word in the subject is the list's topic and does not count against it) is `person.group` (800), which outranks the `community.list` header vote (600). `community.list` is list mail in which no writing person is detected.
- **`service.notification` is a fallback.** It fires only for automated mail that is not bulk and in which nothing else names a class: no class or code word in the subject, headings or lead, no code, link, tracking, order or booking entity, no structured item, machine code or calendar part. Otherwise every automated message would carry it as a secondary.

### Classes no rule covers yet

`system.report` and `travel.itinerary` have no lexicon concept and no structural signal, so no rule votes for them (a test pins this list). `system.report` needs a concept for report and monitoring phrases (aggregate report, cron output, monitoring alert) and possibly an attachment signal; `travel.itinerary` needs a concept such as "itinerary" or "trip summary", or a structural signal such as several reservations of different kinds. Both are QUESTIONS 47.

### Gates

Applied by `combine` and the runner ([crates/run/docs/README.md](../crates/run/docs/README.md)), never by a classifier. Each caps a class at `Possible` and adds its reason; none changes the score or the ranking.

1. A sensitive class without `Trust::Aligned` carries `unaligned_sensitive`. A sensitive class that only domain or header votes support carries `domain_only`.
2. **Impersonation** (the brands table finds a claim of a brand the sender does not belong to, or a lookalike sender or reply-to domain): `account.*` classes carry `impersonation`. When the sender itself poses as the brand (the display name, a lookalike sender or reply-to domain), the runner caps **every sensitive class** with `impersonation`, so a forged bank statement from the attacker's own aligned domain is not filed as the bank's. A brand named only in the subject, a heading, a link text or structured data caps `account.*` only, because honest card alerts name the merchant there (QUESTIONS 38). Without a brands table, as in `standard()`, nothing is flagged (QUESTIONS 41).
3. **Forwarded content votes only in a separate view, below `Likely`.** Forwarded content is what the content pipeline marked (the `forward_marker` header, or a block or structured item below a forward marker; links below a marker are forwarded too). When it marked nothing, a block holding a whole line that is a forward marker of the lexicon (`forward_marker`, the list the extractors read too: `---------- Forwarded message ---------`, `-------- Пересланное сообщение --------`, framing dashes and similar removed; a marker inside a sentence is none) starts forwarded content: every later block and its links are forwarded, the marker block stays own. The subject of a message with forwarded content belongs to the forwarded view, so "Fwd: Your receipt" is not the forwarder's own claim. In that view header rules and `person.*` rules do not run, header signals and sender facts read as absent, at most one vote per class is kept, its score is capped at `forward_cap` (500, below `Likely` at 600), and it carries the reasons `[rule, "forwarded"]` (QUESTIONS 36). The forward itself gives `person.direct` (`person_forwarded`, 700), which needs own text above the marker (or the marker header) and fires only when no machine header is present (no `auto_submitted`, `noreply`, ESP, `Feedback-ID`, `List-Id`, `Precedence: bulk` or `List-Unsubscribe` signal and no automated `From` local part), so bulk mail with a forged marker is not filed as personal. A forwarded receipt is therefore `person.direct` with secondary `commerce.receipt` at `Possible`.

## Mapping to the insight layer

The mapping is part of each class row in `crates/taxonomy/data/taxonomy.toml` (`kind`, `topics`), versioned with the taxonomy:

- **Topics**: the table column above. The insight layer applies its own `TopicSet::gated`, which agrees with bento's sensitive marks.
- **Kind hint**: `person.direct`, `person.auto_reply` → `Personal`; `community.list`, `person.group` → `List`; `marketing.*`, `social.digest` → `Bulk`; everything else → `Notification`. Insight's `category-signals` keeps the header kind and uses the hint only when headers are silent.
- **Item kinds**: entities map to insight's `InsightKind` (`OneTimeCode` → `Code`, security links → `Action`, `Unsubscribe` → `Unsubscribe`, `Tracking` → `Parcel`, `OrderRef` with structured order → `Order`, booking entities → `Reservation`, invoices → `Invoice`, passes → `Pass`).

## Versioning

- `TAXONOMY_VERSION` is `major.minor`. **Minor**: a class added, a definition clarified without changing which messages it covers, a mapping row added. **Major**: a class split, merged or redefined. Consumers store the version with each result.
- Ids and codes are never reused or renamed. A retired class keeps its row with `deprecated = "<version>"` and `successor = "<id>"`; readers map old stored ids through the successor chain.
- Unknown ids from a newer build are kept as they are, shown as their family if the family is known, else as `unknown`.
- A taxonomy change changes the taxonomy fingerprint, which is part of `Analyzer::version` (and of the rules classifier's version), so every stored result's version and `analysis_fp` change; the host decides how far back to recompute.
- Translations of class names for the UI live in the app, keyed by id.

## Prior art

Gmail's tabs (Primary, Social, Promotions, Updates, Forums), Apple Mail's categories (Primary, Transactions, Updates, Promotions) and Holtmail's kinds and topics were considered. They are too coarse for what the product needs (an OTP and a shipping update are both "Updates"), so bento classifies finely and lets the app group. The IAB Tech Lab Content Taxonomy (CC BY 3.0, per its [GitHub repository](https://github.com/InteractiveAdvertisingBureau/Taxonomies)) describes web content for advertising and is the wrong axis for mail; it is not used.
