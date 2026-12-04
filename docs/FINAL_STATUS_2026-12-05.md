# Final status for the Persistora DB public alpha (updated 2026-12-04 ~19:45 UTC, for 2026-12-05)

Everything below was checked through the GitHub API, over HTTP, or run locally on
2026-12-04 after the repository transfer. Nothing was tagged, published or reconfigured by
an agent: merging, tagging, publishing, environments and settings are maintainer actions
(AGENTS.md §4, §6).

## 1. Final report

| Area | Result | Evidence |
|---|---|---|
| Repository migration | **PASS** | `bash scripts/verify-transfer.sh` → `transfer verified` (§2) |
| Branding | **PASS** | Rebrand audited; canonical `Persistora-Labs` URLs; launch kit, website and screenshots updated (§4) |
| Final CI | **PASS on PR #41 head, pending on the release candidate** | PR #41 `6dbcb77`: CI [47406211721](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211721) **18/18**. `main` `2db1b0b` (merge of #41): push CI [47409897288](https://github.com/Persistora-Labs/persistora-db/actions/runs/47409897288) running. The candidate is the merge of the launch-materials PR (§3) |
| Release dry run | **PASS on PR #41 head and on `915f342`; pending on the candidate** | [47406211687](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211687) 7/7 on `6dbcb77`; [47404126518](https://github.com/Persistora-Labs/persistora-db/actions/runs/47404126518) 7/7 on `915f342` |
| Public website | **PASS (deployed), content outdated until redeployed** | Deployed by the maintainer from `915f342` (Website run [47405288289](https://github.com/Persistora-Labs/persistora-db/actions/runs/47405288289), `github-pages` deployment 19:13:59Z); `https://persistora-labs.github.io/persistora-db/` → **HTTP 200**, also `quickstart/`, `api/`, `features/`, `sitemap-index.xml`, `robots.txt`, `favicon.svg`. That build still says 0.3.0-alpha.1 → redeploy after the launch-materials PR (§6) |
| Public Docker images | **BLOCKED** (maintainer: environments, tag) | `ghcr.io/v2/persistora-labs/persistora-db/tags/list` → 401 (no public package) |
| Helm chart | **BLOCKED** (same) | no chart in `ghcr.io/persistora-labs/charts` |
| SDK packages | **BLOCKED** (maintainer: `pypi`/`npm` environments, trusted publishers; may be deferred) | PyPI `persistora` → 404; npm `@persistora-labs/sdk` → 404; MCP Registry search → 0 servers |
| Product demonstration | **PASS (scripted and evidenced in CI; not run live by an agent)** | `docs/business/launch/LIVE_DEMO_3MIN.md`: Studio demo + offline CLI fallback, every command checked against source; CI jobs `quickstart`, `live clients` (Playwright, flagship example, restart), `integration` (`scripts/e2e.sh`) are the evidence |
| Presentation | **PASS** | `docs/business/launch/DECK.md`, 12 slides, rendered to HTML and PDF with Marp (not committed, as the kit requires); real CI screenshots; benchmark figures traced to BENCHMARKS.md |
| Handover | **PASS** | AGENTS.md (invariant 31), README, REBRANDING, RELEASE_CHECKLIST, DEVELOPMENT_STATUS, TEST_REPORT §14, HANDOVER, ROADMAP, CHANGELOG, this file |

**Recommendation: GO for `v0.4.0-alpha.1` on 2026-12-05 once the maintainer finishes §7
steps 1–6.** Every remaining gate is a maintainer action followed by an existing,
fail-closed workflow. No P0/P1 code issue is open.

## 2. Repository migration (verified)

| Check | Result |
|---|---|
| Repository id | `1480315911`, unchanged |
| Canonical name | `Persistora-Labs/persistora-db` (GitHub spells the owner with capitals; names match case-insensitively) |
| Redirects | `repos/vsakati6691/COGNIVEX` (API) and `git ls-remote https://github.com/vsakati6691/COGNIVEX.git` → same repository |
| Branches / PRs / runs | 46 (baseline 45) / 41 / 369+ (baseline 360); PR #37–#39 readable; `phase10/unmerged-local-commits` present |
| Ruleset `28577617` | active, no bypass actors, blocks deletion and force push, the five required checks |
| CODEOWNERS | `@vsakati6691` |
| Workflow token | read-only, cannot approve PRs; Actions enabled, all actions allowed |
| GitHub App | `gh` (OAuth) works on the org repository for reads, PR creation and workflow dispatch; the org's Actions policy is not readable without `admin:org` (not requested) |
| Local clone | `origin` → `https://github.com/Persistora-Labs/persistora-db.git` |

Found and fixed after the transfer (PR [#41](https://github.com/Persistora-Labs/persistora-db/pull/41), merged as `2db1b0b`):

1. **P0, the transfer cancelled `main` CI.** Run 47402509200 on `915f342`: 13 passed, 5
   cancelled at 18:57:54Z, 12 s after the transfer event (18:57:42Z); no other run
   pre-empted it. Re-dispatched as 47404121108.
2. **P0, required check failing for every PR.** `gitleaks-action` refuses organization
   repositories without a paid license (`[Persistora-Labs] is an organization. License
   key is required.`). Now the gitleaks CLI 8.30.1 (MIT, sha256-pinned), same rules, full
   history. Job name unchanged. Proven by PR #41 CI 18/18.
3. **P1, release verification could never pass.** cosign identity and attestation signer
   workflow were lower-case; Fulcio SANs keep `Persistora-Labs`. Now derived from
   `GITHUB_REPOSITORY`.
4. **P1, SDK publishing would refuse the canonical repository** (case-sensitive shell
   compare). Now case-insensitive **and** pinned to repository id `1480315911`.
5. `scripts/verify-transfer.sh` compared case-sensitively (2 false failures); fixed.

## 3. Commits, PRs and the release candidate

| Ref | SHA |
|---|---|
| `main` before this work | `915f3420f5e9139a126a075973d0f636042e8a93` (PR #40) |
| PR #41 head (version bump + transfer fixes) | `6dbcb771a1d1cce8a181901b9f3c97b7aac619da` |
| `main` now (merge of #41) | `2db1b0bc79b060880bca8b641db118957526915c` |
| Launch-materials PR (docs, screenshots, website, deck, demo, handover) | [#42](https://github.com/Persistora-Labs/persistora-db/pull/42), branch `docs/v0.4-alpha-launch-materials`; it changes no code |
| **Release candidate** | **the merge commit of the launch-materials PR** (record it in RELEASE_CHECKLIST.md §0 when merged). If the maintainer prefers to tag `2db1b0b`, its README, website and screenshots still describe 0.3.0-alpha.1 |
| Unmerged work, preserved | `phase10/unmerged-local-commits` at `4968658` (ADR 0017 `fdc590c`, flagship branch what-if `4968658`); not merged for the deadline |

Version consistency on `2db1b0b`: `bash scripts/check-versions.sh` → `0.4.0-alpha.1`
(Cargo workspace and crates, Cargo.lock, chart `version`/`appVersion`, Python
`0.4.0a1`, TypeScript SDK, Studio, website, OpenAPI `info.version`; MCP `serverInfo`
from `CARGO_PKG_VERSION`). No migration was added or edited.

## 4. Branding

Audited the rebrand of PR #39; fixed what remained:
- Repository links use `https://github.com/Persistora-Labs/persistora-db` (53 files);
  GHCR (`ghcr.io/persistora-labs/…`) and Pages (`persistora-labs.github.io`) stay
  lower-case, as those services require.
- README, website and launch kit no longer say the transfer is pending; experimental
  features are labelled as **included in 0.4.0-alpha.1 and experimental**.
- Studio screenshots (`docs/images/studio/`, mirrored in `website/public/images/studio/`)
  are genuine Persistora Studio captures from PR #41's CI Playwright run (artifact
  `studio-e2e` of run 47406211721, server version `0.4.0-alpha.1`), plus the new
  `12-branch-compare.png`. Nothing was mocked or edited.
- Intentional legacy identifiers stay (REBRANDING.md §3), and so does the Compose
  legacy-volume guard.

Repository **description, homepage and topics were set on 2026-12-04** at the maintainer's
request (verified with `gh api repos/Persistora-Labs/persistora-db`). Command used:

```bash
gh repo edit Persistora-Labs/persistora-db \
  --description "Open-source, governed memory infrastructure for autonomous AI agents. Temporal memory, hybrid retrieval, agent governance and MCP integration." \
  --homepage "https://persistora-labs.github.io/persistora-db/" \
  --add-topic ai-agents,agent-memory,memory,rust,postgresql,pgvector,mcp,hybrid-search,temporal-database,multi-tenant,kubernetes,artificial-intelligence
```

## 5. Release infrastructure (verified state)

| Item | State |
|---|---|
| Server image `ghcr.io/persistora-labs/persistora-db` | `release.yml` builds amd64 + arm64, signs (cosign keyless), attests provenance, SBOM. Not published |
| Studio image `ghcr.io/persistora-labs/persistora-studio` | same. Not published |
| Chart `oci://ghcr.io/persistora-labs/charts/persistora-db` | both digests pinned, signed, attested. Not published |
| Python `persistora`, TypeScript `@persistora-labs/sdk` | `publish-packages.yml` (dry run by default; OIDC trusted publishing). Not published |
| MCP Registry `io.github.persistora-labs/persistora-db` | not submitted; needs a published artifact with the MCP ownership annotation (docs/launch/REGISTRIES.md) |
| Signing identity | `^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v`, issuer `https://token.actions.githubusercontent.com` |
| Environments (2026-12-04 19:30Z) | `release`: tag rule `v*`, **no required reviewer**. `github-pages`: branch rule `main`, **no required reviewer**. `pypi`, `npm`: **missing**. The pre-flight fails closed until each has a required reviewer |
| Pages | enabled, build type GitHub Actions, HTTPS enforced |

## 6. Website

Live at `https://persistora-labs.github.io/persistora-db/` (HTTP 200), deployed from
`915f342`. The launch-materials PR updates it to 0.4.0-alpha.1 (local build: 21 pages,
links and anchors checked, canonical URLs, sitemap, robots, favicon, absolute Open Graph
image, Pagefind index, viewport and `lang` on every page, alt text on all 38 images).
After that PR is merged: Actions → **Website** → Run workflow → `main`, approve the
`github-pages` deployment, then:

```bash
for p in "" quickstart/ features/ api/ studio/ roadmap/ sitemap-index.xml; do
  printf '%-18s ' "$p"; curl -s -o /dev/null -w '%{http_code}\n' "https://persistora-labs.github.io/persistora-db/$p"
done
curl -s https://persistora-labs.github.io/persistora-db/ | grep -c '0.4.0-alpha.1'     # > 0
```

## 7. Maintainer actions, in order

1. **Environments:** add yourself as **required reviewer** to `release` and
   `github-pages`; create `pypi` and `npm` (tag rule `v*`, required reviewer). Check:
   `gh api repos/Persistora-Labs/persistora-db/environments --jq '.environments[] | {name, rules: [.protection_rules[].type]}'`
   (each needs `required_reviewers` and `branch_policy`).
2. ~~Set the description and topics (§4).~~ Done 2026-12-04.
3. Review and merge the launch-materials PR (merge commit). Record its merge commit as
   `SHA`.
4. `gh workflow run release-dry-run.yml --ref main`; wait for it and for the push CI on
   `SHA`; both must succeed on exactly `SHA`. Then
   `GITHUB_REPOSITORY=Persistora-Labs/persistora-db bash scripts/ci/release-preflight.sh "$SHA" release`
   → `release pre-flight passed`.
5. Redeploy the website (§6) and verify it.
6. Tag and push (RELEASE_CHECKLIST.md §3):
   `git tag -s v0.4.0-alpha.1 "$SHA" -m "Persistora DB v0.4.0-alpha.1 (public alpha; experimental features labelled)"`,
   `git tag -v v0.4.0-alpha.1`, `git push origin v0.4.0-alpha.1`; approve the `release`
   environment (three times).
7. First release only: make the three GHCR packages public, connect the chart to the
   repository, re-run the failed `verify` job (RELEASE_CHECKLIST.md §4).
8. Paste `docs/launch/RELEASE_NOTES_v0.4.0-alpha.1.md` above the generated block of the
   draft release and publish it.
9. Verify like a user (RELEASE_CHECKLIST.md §5): anonymous pulls, cosign and attestation
   verification, `helm install` on Kind with Studio, persistence across a restart.
10. Optional/deferrable: PyPI pending publisher and npm org, then `publish-packages.yml`
    (RELEASE_CHECKLIST.md §1.3, §1.4, §6); MCP Registry after that.
11. Reinstall any GitHub App you use (for example the Claude GitHub App) on the
    organization for `persistora-db` only, if it is not already there (REBRANDING.md §4.2
    step 5).

## 8. Remaining limitations

- Not verified by an agent: anything after a tag (publishing, anonymous pulls,
  signatures on real artifacts, Helm install of the published chart, Studio from the
  published image). Those steps are scripted in RELEASE_CHECKLIST.md §4–§5.
- The live demo was scripted and checked against source, not run live by an agent;
  demo B's `embedding_provider=none` path and the CLI sequence for conflicts, supersede,
  query, events and lifecycle are not run as one script in CI.
- Benchmarks are CI smoke runs on shared runners; Persistora is slower than plain
  pgvector and Qdrant on the published 100K run (BENCHMARKS.md).
- Development priorities after the alpha (not started): ROADMAP.md "Now".
