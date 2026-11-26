# Data

bento narrows its answers with tables: which industry a sending domain belongs to, which brand owns which domains, which hosts are mail service providers, consumer mailbox providers, link shorteners or click trackers, plus language data (month names, number formats, confusable characters). All of it is built ahead of time, signed, and shipped to devices. **No per-message network lookup ever happens**: a lookup would tell a third party who writes to the person.

The design is Holtmail's (`category-data`, `category-domains`, `apps/category-builder`, Holtmail `docs/INSIGHTS.md` §8), which already built a CC0 table of about 28,000 domains (about 340 KB gzip) from Wikidata, a separate CC BY-SA file from UT1, a signed manifest and a weekly release workflow. bento ports it and widens what the tables say.

## State (2026-11-25)

- **Built:** the brands text format `bento-brands/1` (brand id, names, domains), parsed and checked by `bento-brands` from text the host loaded ([crates/brands/docs/README.md](../crates/brands/docs/README.md)). It is unsigned and embeds no brands; hosts pass a table to `Analyzer::with_brands`. The corpus has its own invented table from `bento_corpus::brands_table()`, which `apps/bento-eval` uses. The lexicon, carriers, currencies, link wrappers, trackers and social hosts, and the taxonomy are reviewed text embedded in their crates, with their hash in each `version()`.
- **Not built:** the `domains` crate (industries, mail providers, link hosts, PSL), signed tables and manifests, the real brands table, `apps/bento-builder`, and the mailbox-provider list. Until they exist, no rule reads sender facts (TAXONOMY rule 6), and nothing exempts mailbox providers from the brand and alignment rules (QUESTIONS 40).

## Tables

| Table | Key | Value | Sources |
| --- | --- | --- | --- |
| `industries` | registrable domain or exact host | industry ids (airline, bank, retailer, marketplace, carrier, telecom, utility, insurer, government, health provider, university, social network, ...) and the Wikidata QID | Wikidata, curation |
| `brands` | brand id | names and aliases per language and script, domains (including declared click-tracking and sending subdomains), industry, carrier id when it is a carrier | Wikidata, Name Suggestion Index, curation |
| `mail-providers` | registrable domain | `mailbox` (people write from it), `esp` (sends for others), `forwarder` (aliases and relays), `disposable` | curation, ISPDB, open mailbox and disposable lists |
| `link-hosts` | host | `shortener`, `esp_click`, `wrapper` (with the unwrap rule), `social` | curation (Holtmail `link-actions.toml` `[social]`, `holtmail-links` wrappers) |
| `carriers` | carrier id | number patterns, check-digit algorithm, keywords, sender domains, tracking URL template | Holtmail `carriers.toml`, carriers' public format documents |
| `lexicon` | language × concept | phrases, forward markers and subject prefixes | written by us (Holtmail `code-keywords.toml`, `link-actions.toml`); month and weekday names are common words written by us, not copied from CLDR |
| `locale` | language | date orders, number separators, currency names and minor units | Unicode CLDR, ISO 4217 list |
| `confusables` | code point | skeleton | Unicode `confusables.txt` (UTS #39) |
| `psl` | suffix | rule | Public Suffix List |

## Sources and licenses

Researched on 2026-11-25. "Ship" means the data, or data derived from it, goes into a file we distribute to devices; "build only" means it may steer what we curate but nothing from it is distributed.

| Source | What it gives | License (as found) | What it forces on us | Verdict |
| --- | --- | --- | --- | --- |
| **Wikidata** (P856 official website, P452 industry, P31 instance of, labels and aliases in every language, P229/P230 airline codes) | the backbone: organizations, their sites, industries, multilingual brand names | structured data **CC0 1.0** ([Wikidata:Licensing](https://www.wikidata.org/wiki/Wikidata:Licensing)) | nothing; attribution is courtesy | **ship**, bundled. The main source, as in Holtmail. |
| **Public Suffix List** | registrable domains | **MPL-2.0** (the `LICENSE` of [publicsuffix/list](https://github.com/publicsuffix/list); the site says it is available for use in any software, [publicsuffix.org](https://publicsuffix.org/)) | file-level copyleft: ship the list unmodified (or publish our modifications to that file) and keep the notice | **ship** unmodified, compiled to an FST with the notice in `THIRD-PARTY` |
| **Name Suggestion Index** (OSM) | brand names keyed by Wikidata QID with OSM tags such as `shop=*`, `amenity=bank` | **BSD-3-Clause** ([OSM wiki](https://wiki.openstreetmap.org/wiki/Name_Suggestion_Index)) | keep the copyright notice | **ship** derived brand rows with the notice; useful to type brands by tag and to get local brand names |
| **Unicode CLDR** and **confusables.txt** | month and weekday names, number and date patterns, currency names; confusable skeletons | Unicode License v3 (permissive, notice) | keep the notice | **ship** the subset we need |
| **ISO 4217** currency list | codes and minor units | the list is published freely by the maintenance agency; facts | none beyond accuracy | **ship** (codes and minor units only) |
| **Curlie** (successor of DMOZ) | about 2.9 million sites in a human-edited category tree; monthly TSV download, about 200 MB | **CC BY 3.0 Unported** ([curlie.org license](https://curlie.org/docs/en/license.html), [data download](https://curlie.org/docs/en/rdf.html)) | attribution "With content from Curlie.org" where the data is used publicly; no share-alike, no non-commercial term | **ship possible**, as a separate attributed table; quality and freshness of business categories to be measured first (QUESTIONS 6) |
| **Majestic Million** | top 1 million sites by referring subnets; daily CSV | **CC BY 3.0** ([majestic.com](https://majestic.com/reports/majestic-million)) | attribution | **build only**: decides which domains to curate and review first; no Majestic data in the shipped files |
| **Mozilla ISPDB** (Thunderbird autoconfig) | mailbox providers' domains | **MPL-2.0** per the [thunderbird/autoconfig](https://github.com/thunderbird/autoconfig) repository (an older wiki page called it public domain) | notice; modifications to the files themselves published | **ship** the derived list of domains with the notice (domain names are facts; the notice is kept anyway) |
| **Free and disposable mailbox lists** | consumer and throwaway mailbox domains | e.g. CC0 ([sejkimm/disposable-email-domains](https://github.com/sejkimm/disposable-email-domains)), MIT ([fnando/email_data](https://github.com/fnando/email_data), [devmehq/free-email-providers](https://github.com/devmehq/free-email-providers)); check each `LICENSE` before use | notice for MIT | **ship** from CC0 and MIT lists only, cross-checked against each other |
| **GLEIF LEI Golden Copy** | legal entities, jurisdictions, legal forms | **CC0** ([GLEIF open data](https://gleif.org/en/about/open-data); updated about every 8 hours) | none (GLEIF terms of use to be read) | **build only** for now: no website field in the core records; possible cross-check for banks |
| **UT1 blacklists** (Université Toulouse Capitole) | URL categories made for filtering (shopping, jobsearch, social_networks, press, ...) | "Creative Commons Attribution Share-Alike", version not stated on [data.gouv.fr](https://www.data.gouv.fr/en/datasets/liste-noire-durls/) (metadata from 2014); a mirror says BY-SA 2.0; Holtmail used BY-SA 4.0 | **share-alike**: anything derived must be offered under the same license; attribution | **optional download only**, never bundled, never committed, with `LICENSE-DATA`, non-sensitive categories only (Holtmail rule); confirm the version with the source |
| **Tranco** | research top-sites ranking | no license of its own is stated; its default list averages Majestic (CC BY 3.0), CrUX (CC BY-SA 4.0), Cloudflare Radar (CC BY-NC 4.0), Cisco Umbrella (free of charge) and Farsight ([tranco-list.eu](https://tranco-list.eu/)) | the default list inherits non-commercial and share-alike terms | **not used**; Majestic alone covers the build-only need |
| **Cloudflare Radar** rankings and domain categories | popularity buckets; content categories via API | CC BY-NC 4.0 as cited by Tranco; the [dataset page](https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/) states none | non-commercial | **not used** |
| **Chrome UX Report** | origin popularity | CC BY-SA 4.0 as cited by Tranco | share-alike | **not used** |
| **DuckDuckGo Tracker Radar** | tracker domains, owning entities, categories | **CC BY-NC-SA 4.0** ([repository README](https://github.com/duckduckgo/tracker-radar)) | non-commercial and share-alike; commercial use needs a license from DuckDuckGo | **not used**; would be useful for ESP and tracker hosts, so ask only if a commercial license is wanted |
| **Common Crawl** and derived sets (Web Data Commons schema.org extractions, host graphs) | schema.org `Organization` data with `url` and `sameAs`, links between hosts | Common Crawl [terms of use](https://commoncrawl.org/terms-of-use) grant a non-sublicensable access license and no license to the crawled content, which stays the site owners'; the WDC project itself says a license is hard to define | redistribution of derived data is legally unclear | **not used** for shipped data; research only |
| **DMOZ** RDF dumps | the pre-2017 directory | Open Directory License earlier, the 2015 [archive.org dump](https://archive.org/details/dmoz-rdf-20150327) marked CC BY 3.0 | attribution; a decade stale | **not used**; Curlie supersedes it |
| **OpenPhish, PhishTank, URLhaus** | phishing and malware URLs | free under fair-use or academic terms; commercial use needs agreements ([abuse.ch terms](https://abuse.ch/terms-of-use/), [OpenPhish academic use](https://openphish.com/academic_use.html)) | per-provider terms | **not used**: reputation is Pellet's domain, and per-message lookups are excluded |
| **schema.org** | vocabulary names for structured facts | vocabulary CC BY-SA 3.0 | nothing for using the term names | used as names only |
| **ESP sending and click-tracking domains** | which hosts send and track for others | no open list found | | **written by us** (CC0) from each provider's public documentation, reviewed |

What the licenses force, in short: CC0 and the permissive notices (MPL-2.0 unmodified, BSD-3, MIT, Unicode, CC BY) can ship inside an open or closed app with a `THIRD-PARTY` notice in the About screen. Share-alike data (UT1, CrUX) can only be a separate, optional, attributed download under its own license, never mixed into a CC0 table. Non-commercial data (Cloudflare Radar, Tracker Radar, a default Tranco list) is excluded while the product may be sold or carry paid tiers. Data with no clear license (Common Crawl derivatives) is excluded.

Our own curated data (ESP lists, link hosts, lexicons, carriers, taxonomy, the `sensitive-reviewed` and `golden` files) is written from scratch and dedicated to CC0, as Holtmail did, so anyone may reuse it.

## Build pipeline (`apps/bento-builder`)

Runs in CI weekly and by hand; never in the app or the server. The only code here that touches the network.

1. **Wikidata.** For each root class in `data/industries.toml` (Holtmail's file with 40 roots, extended), expand subclasses with one `wdt:P279*` query, then fetch organizations in batches of 20–50 QIDs through the Wikidata Query Service with backoff on 429 and `Retry-After`; a response counts only when it parses as complete SPARQL JSON (the endpoint returns 200 with a truncated body on timeout). Collect official websites (P856), industries (P452), instance-of (P31), labels and aliases in the supported languages, airline codes. A pinned Wikidata JSON dump can replace the endpoint if rate limits bite (QUESTIONS 7).
2. **Keying.** A website becomes a key only at a site root: bare or `www` host by its registrable domain (PSL), other subdomains by full host; sites with paths skipped; hosts on shared platforms (`skip_domains`: site builders, free hosts, shorteners) and mailbox providers (`mailbox_domains`) never keyed, so a topic never lands on personal mail. IDNs to A-labels.
3. **Brands.** Organizations with several domains (P856 values, NSI entries, curated additions such as declared click-tracking subdomains) become a brand; names come from labels and aliases per language and NSI names; short or generic names (fewer than 4 letters, dictionary words in the brand's languages) are dropped from the impersonation name list to avoid false flags.
4. **Mail providers and link hosts** from curated files plus ISPDB and the CC0/MIT mailbox lists, cross-checked (a domain must appear in two sources or be curated).
5. **Sensitive review.** Rows that give a sensitive industry (bank, insurer, government, health provider) are kept only if they were in the previous release or are listed in `data/sensitive-reviewed.toml`, the maintainer's review; the build fails when more than 50 unreviewed sensitive rows appear (Holtmail gate).
6. **Gates.** Golden domains unchanged, `absent` domains (mailbox providers) absent, row counts within 20% of the previous release, versions monotonic, no row on a shared platform.
7. **Output.** Reviewable sorted TSV sources (kept as build artifacts and diffed in review) and compact binary tables: an FST map (`fst` crate) from reversed host to a packed value id, values in a side array. Deterministic bytes for equal input.
8. **Report.** Counts per source, per industry, rows dropped and why; no network data in logs beyond counts.

## Signing and distribution

Ported from Holtmail Phase 42:

- A release is `manifest.json` (format, numeric version `YYYYMMDDHH`, `key_id`, `not_after` at most 60 days ahead, per file: fixed name, SHA-256, size, license SPDX id, rows) and `manifest.json.sig`, an ed25519 signature over the exact manifest bytes, checked with `verify_strict`.
- The CI workflow has four jobs: `build` (network, no secrets), `manifest` (rebuilds the builder from source, re-runs the gates, no network to sources, no secrets), `sign` (only the signing key, compiles nothing, signs with stock OpenSSL), `publish` (no secret; uploads and re-downloads to compare). Every action pinned to a commit. Releases attested with build provenance, like every Peleda release (the maintainer's signed-releases rule).
- The library compiles in a current and a next public key; rotation ships the next key before it signs. Until the maintainer generates the production key pair, every downloaded release is refused and the bundled tables are used (fail closed).
- `domains::verify_manifest(manifest, sig, now, loaded_version)` checks signature, key, expiry, monotonic version; `check_file` checks name, size, hash, header, row count; `verify_stored` accepts an already-stored release without expiry so a device offline for months keeps its tables.
- The host downloads (from our release assets, through the server node in connected mode, or from a peer node through rowboat) and stores; bento only verifies bytes. Downloads fetch whole files, never per-domain queries.
- Share-alike files (UT1, if enabled) are separate entries with their own license id and `LICENSE-DATA`, and are fetched only when the person or the server admin turns them on.

## Size budget

| Part | Compressed in the app | Resident |
| --- | --- | --- |
| `industries` (about 150,000 rows) | ≤ 1.5 MiB | ≤ 8 MiB |
| `brands` (about 20,000 brands, names in 12 languages) | ≤ 0.6 MiB | ≤ 4 MiB |
| `mail-providers`, `link-hosts` | ≤ 0.2 MiB | ≤ 1 MiB |
| lexicons, all languages, compiled automata | ≤ 0.5 MiB | ≤ 6 MiB |
| `locale`, `confusables`, `psl`, `carriers`, taxonomy | ≤ 0.4 MiB | ≤ 3 MiB |
| **total bundled** | **≤ 3.2 MiB** | **≤ 24 MiB** |
| optional Curlie table | ≤ 4 MiB | ≤ 12 MiB |

The build fails when a bundled file exceeds its budget. On low-memory devices the host may load `industries` lazily on first use and drop the optional tables.

## Update cadence

- **Weekly** CI build and signed release of the tables (`categories-latest` style rolling release plus dated tags).
- **Bundled snapshot** refreshed with each app release, with a reviewed diff of the TSV sources.
- **Devices** check at most weekly, only when the person has updates on (default on for CC0 tables, off for optional share-alike tables; QUESTIONS 8), with a random delay so update traffic does not reveal usage patterns.
- **Lexicons, carriers and taxonomy** change only with a library release, because they change behavior that the corpus gate must approve.
