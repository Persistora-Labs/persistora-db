# Alpha launch kit (`v0.3.0-alpha.1`)

Drafts for the maintainer. **Nothing here has been published, posted or sent**, and
nothing should be until the maintainer has tagged the release and approved the text.

| File | What it is | Builds on |
|---|---|---|
| [DECK.md](DECK.md) | 12-slide presentation (Marp), speaker notes in HTML comments | [PITCH_DECK.md](../PITCH_DECK.md) outline and its evidence rules |
| [LIVE_DEMO_3MIN.md](LIVE_DEMO_3MIN.md) | Three-minute Studio + CLI demo with timings, exact clicks and fallbacks (track C) | [DEMO_SCRIPT.md](../DEMO_SCRIPT.md) tracks A and B, [DEMO.md](../../DEMO.md) |
| [PRODUCT_OVERVIEW.md](PRODUCT_OVERVIEW.md) | One-page product overview | [PRODUCT_POSITIONING.md](../PRODUCT_POSITIONING.md) |
| [TECHNICAL_OVERVIEW.md](TECHNICAL_OVERVIEW.md) | Technical architecture overview for architects and platform teams | [ARCHITECTURE.md](../../ARCHITECTURE.md), security and transaction docs |
| [COMPARISON.md](COMPARISON.md) | Customer-facing comparison, including where others are stronger | [COMPETITIVE_ANALYSIS.md §9](../../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02), [COMPETITIVE_POSITIONING.md](../COMPETITIVE_POSITIONING.md) |
| [DESIGN_PARTNER_ONBOARDING.md](DESIGN_PARTNER_ONBOARDING.md) | Partner-facing guide: what partners get, what we ask, data handling, exit | [DESIGN_PARTNER_PROGRAM.md](../DESIGN_PARTNER_PROGRAM.md) |
| [../LAUNCH_ANNOUNCEMENT.md](../LAUNCH_ANNOUNCEMENT.md) | Launch blog post and short version | — |
| [../../launch/](../../launch/) | Open-source distribution: repository metadata, community drafts, good first issues, Artifact Hub and MCP Registry instructions | — |

## Rules for every file in this kit

- Facts about Persistora come from [DEVELOPMENT_STATUS.md](../../DEVELOPMENT_STATUS.md),
  [TEST_REPORT.md](../../TEST_REPORT.md) and [BENCHMARKS.md](../../BENCHMARKS.md), each
  with its caveat (synthetic fixtures, retrieval-only LoCoMo, shared-runner smoke runs).
- Facts about other products come only from COMPETITIVE_ANALYSIS.md §9, with its check
  date (2026-12-02). Re-check them on the day of use.
- Business statements are hypotheses from [BUSINESS_MODEL.md](../BUSINESS_MODEL.md),
  never offerings.
- Never claim revenue, customers, users, partners, funding, adoption, production SLAs,
  benchmark results beyond the recorded evidence, or "faster than X". Always say
  "alpha" and "not production-ready".

## Rendering the deck (optional)

```bash
npx @marp-team/marp-cli docs/business/launch/DECK.md --html --allow-local-files -o /tmp/persistora-deck.html
npx @marp-team/marp-cli docs/business/launch/DECK.md --pdf  --allow-local-files -o /tmp/persistora-deck.pdf
```

`--allow-local-files` is needed because the slides use the CI screenshots in
`docs/images/studio/`. Do not commit rendered HTML or PDF files.
