# Alpha launch kit (Persistora DB `v0.4.0-alpha.1`)

Drafts for the maintainer of Persistora Labs. `v0.4.0-alpha.1` is the **proposed** first
public alpha (release path B, [RELEASE_CHECKLIST.md](../../RELEASE_CHECKLIST.md)); it awaits
the maintainer's approval. **Nothing here has been published, posted or sent, and nothing
is tagged**, and nothing should be until the maintainer has tagged the release and
approved the text.

| Fact | Value |
|---|---|
| Organization / product / console | Persistora Labs / Persistora DB / Persistora Studio |
| Tagline | *The database for autonomous intelligence.* |
| Positioning | Open-source, governed memory infrastructure for autonomous AI agents |
| License, platform | Apache-2.0; PostgreSQL ≥15 + pgvector |
| Repository | <https://github.com/Persistora-Labs/persistora-db> (transfer complete; repository id 1480315911 unchanged; old `vsakati6691/COGNIVEX` URLs redirect) |
| Website | <https://persistora-labs.github.io/persistora-db/>: deployed by the maintainer from `915f342` on 2026-12-04 (HTTP 200); redeploy from `main` after PR #42 so it shows 0.4.0-alpha.1 |
| Artifacts (none published yet) | `ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1`, `ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1`, `oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1`, PyPI `persistora==0.4.0a1`, npm `@persistora-labs/sdk@0.4.0-alpha.1` (dist-tag `next`), MCP Registry `io.github.persistora-labs/persistora-db` |
| Signature identity (cosign) | `^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v`, issuer `https://token.actions.githubusercontent.com` |
| **Experimental** in `v0.4.0-alpha.1` | SQL query interface, transactional event streams (change feed), lifecycle policies, memory snapshots, writable memory branches, OIDC authentication |
| Status | Alpha, not production-ready, no external security audit |

| File | What it is | Builds on |
|---|---|---|
| [DECK.md](DECK.md) | 12-slide presentation (Marp), speaker notes in HTML comments | [PITCH_DECK.md](../PITCH_DECK.md) outline and its evidence rules |
| [LIVE_DEMO_3MIN.md](LIVE_DEMO_3MIN.md) | Three-minute demo: (A) Persistora Studio, (B) offline CLI fallback with `embedding_provider=none`; exact commands, each checked against the source | [DEMO_SCRIPT.md](../DEMO_SCRIPT.md), [DEMO.md](../../DEMO.md), `scripts/e2e.sh` |
| [PRODUCT_OVERVIEW.md](PRODUCT_OVERVIEW.md) | One-page product overview | [PRODUCT_POSITIONING.md](../PRODUCT_POSITIONING.md) |
| [TECHNICAL_OVERVIEW.md](TECHNICAL_OVERVIEW.md) | Technical architecture overview for architects and platform teams | [ARCHITECTURE.md](../../ARCHITECTURE.md), security and transaction docs |
| [COMPARISON.md](COMPARISON.md) | Customer-facing comparison, including where others are stronger | [COMPETITIVE_ANALYSIS.md §9](../../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02), [COMPETITIVE_POSITIONING.md](../COMPETITIVE_POSITIONING.md) |
| [DESIGN_PARTNER_ONBOARDING.md](DESIGN_PARTNER_ONBOARDING.md) | Partner-facing guide: what partners get, what we ask, data handling, exit | [DESIGN_PARTNER_PROGRAM.md](../DESIGN_PARTNER_PROGRAM.md) |
| [../LAUNCH_ANNOUNCEMENT.md](../LAUNCH_ANNOUNCEMENT.md) | Launch blog post and short version | — |
| [../../launch/](../../launch/) | Open-source distribution: repository metadata, community drafts, good first issues, Artifact Hub and MCP Registry instructions | — |
| [../../launch/LAUNCH_DRAFTS.md](../../launch/LAUNCH_DRAFTS.md) | Index of every final launch text (release notes, announcement, Show HN, LinkedIn, Reddit), developer onboarding, design-partner outreach message | The files above |
| [../../launch/ORG_PROFILE_README.md](../../launch/ORG_PROFILE_README.md) | Persistora Labs organization profile README ("Building infrastructure for autonomous intelligence.") for `Persistora-Labs/.github` | — |

## Rules for every file in this kit

- Facts about Persistora DB come from [DEVELOPMENT_STATUS.md](../../DEVELOPMENT_STATUS.md),
  [TEST_REPORT.md](../../TEST_REPORT.md) and [BENCHMARKS.md](../../BENCHMARKS.md), each
  with its conditions (synthetic fixtures, retrieval-only LoCoMo with no embedding
  provider, shared GitHub runners) and including the unfavorable results (for example,
  plain pgvector and Qdrant faster on the same runner).
- Facts about other products come only from COMPETITIVE_ANALYSIS.md §9, with its check
  date (2026-12-02). Re-check them on the day of use.
- Business statements are hypotheses from [BUSINESS_MODEL.md](../BUSINESS_MODEL.md),
  never offerings.
- Never claim revenue, customers, users, partners, funding, adoption, production SLAs,
  benchmark results beyond the recorded evidence, or "faster than X". Always say
  "alpha" and "not production-ready", and label the six experimental features.
- Screenshots are the genuine Persistora Studio captures from the CI Playwright run in
  `docs/images/studio/` (`01-dashboard.png` … `11b-reader-isolation.png`, plus
  `12-branch-compare.png`). Never mock or edit a screenshot.

## Rendering the deck (optional)

```bash
npx --yes @marp-team/marp-cli@latest docs/business/launch/DECK.md --html --allow-local-files -o "$TMPDIR/persistora-deck.html"
npx --yes @marp-team/marp-cli@latest docs/business/launch/DECK.md --pdf  --allow-local-files -o "$TMPDIR/persistora-deck.pdf"
```

`--allow-local-files` is needed because the slides use the CI screenshots in
`docs/images/studio/`. The PDF needs a Chromium-based browser; if Marp cannot find one,
point `CHROME_PATH` at it (on Windows, for example,
`CHROME_PATH="C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"`). Write the
output outside the repository and **do not commit rendered HTML or PDF files**.
