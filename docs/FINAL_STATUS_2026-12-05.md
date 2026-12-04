# Final status for the Persistora DB public alpha (updated 2026-12-04 ~21:00 UTC, for 2026-12-05)

Everything below was checked through the GitHub API, over HTTP, or run locally on
2026-12-04 after the repository transfer. Nothing was tagged, published or reconfigured by
an agent: merging, tagging, publishing, environments and settings are maintainer actions
(AGENTS.md §4, §6).

## 1. Final acceptance matrix

PASS = verified with the evidence shown. FAIL = checked and wrong. BLOCKED = waits on a
maintainer action that agents may not take (AGENTS.md §4, §6); the action is in §7.
"Build" means a CI build or dry run; "published" or "deployed" means a public artifact
that was checked anonymously.

| # | Area | Result | Evidence | Maintainer action |
|---|---|---|---|---|
| 1 | Repository migration | **PASS** | Repository id `1480315911` unchanged; `bash scripts/verify-transfer.sh` passes every repository, redirect, branch, PR and ruleset check (§2). It now also fails on the environment gaps of row 6, as intended | — |
| 2 | Branding | **PASS** | Canonical `Persistora-Labs` URLs; lower-case GHCR and Pages; legacy identifiers and the Compose volume guard kept (REBRANDING.md §3); description, homepage and 12 topics set 2026-12-04 (§4) | Optional: add the topics `model-context-protocol` and `vector-search` (§4) |
| 3 | Version synchronization | **PASS** | `bash scripts/check-versions.sh` → `0.4.0-alpha.1` on `2db1b0b` (Cargo, Cargo.lock, chart, Python `0.4.0a1`, TypeScript SDK, Studio, website, OpenAPI) | — |
| 4 | Final CI | **PASS on the release candidate** | Candidate `168b6ce` (merge of #42): push CI [47415355545](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545) **18/18 success** on exactly `168b6ce984654fea58bfd3fc2d6c406f2621d08e`. Before that: `main` `2db1b0b` CI [47409897288](https://github.com/Persistora-Labs/persistora-db/actions/runs/47409897288) 18/18 | — |
| 5 | Exact-SHA release dry run | **PASS on the release candidate** | [47415892210](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210) on exactly `168b6ce` (`workflow_dispatch` on `main`): **7/7 success**, including the Kind e2e of the packaged chart. Pre-flight on `168b6ce`: on `main`, CI and dry run succeeded; it fails only on row 6. Earlier: 7/7 on `2db1b0b` ([47412976801](https://github.com/Persistora-Labs/persistora-db/actions/runs/47412976801)) | — |
| 6 | Protected environments | **FAIL (maintainer action required)** | Re-checked 2026-12-04: `release` has tag rule `v*` and **no required reviewer**. `github-pages` has branch rule `main` and **no required reviewer**. `pypi` and `npm` are **missing**. `release-preflight.sh` fails closed on all of these | §7 step 1 |
| 7 | Public GitHub release | **BLOCKED** | No tags, no releases (`gh release list` is empty). Release notes drafted: [RELEASE_NOTES_v0.4.0-alpha.1.md](launch/RELEASE_NOTES_v0.4.0-alpha.1.md) (prerelease; six experimental features labelled) | §7 steps 6–8 |
| 8 | Docker images | **BLOCKED** (build PASS) | Build: CI jobs `container build / SBOM / scan`, `container build (linux/arm64, native)` and `studio container` pass on `2db1b0b`. Published: `ghcr.io/v2/persistora-labs/persistora-db/tags/list` → 401 (no public package) | §7 steps 6–7 |
| 9 | Helm chart | **BLOCKED** (build PASS) | Build: `helm lint / template / kubeconform / unittest` and `kubernetes e2e (kind)` pass on `2db1b0b`. Published: no chart in `ghcr.io/persistora-labs/charts` | §7 steps 6–7 |
| 10 | SDK packages | **BLOCKED, may be deferred** (build PASS) | Build: `python sdk package` and `typescript sdk` jobs pass. Published: PyPI `persistora` → 404, npm `@persistora-labs/sdk` → 404. Until publication, install from source (§7 step 10) | §7 step 10 |
| 11 | Website deployment | **PASS** | Redeployed from `168b6ce` (Website run [47415863576](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415863576), `github-pages` deployment 20:10:48Z). `https://persistora-labs.github.io/persistora-db/` and `quickstart/`, `features/`, `api/`, `studio/`, `roadmap/`, `sitemap-index.xml`, `robots.txt`, `images/studio/12-branch-compare.png` → HTTP 200. The home page says `0.4.0-alpha.1` and no longer `0.3.0-alpha.1` | — |
| 12 | Clean installation | **BLOCKED** for published artifacts; **PASS** from source | Source: the CI `quickstart` job runs `scripts/quickstart.sh` from a clean checkout with generated secrets, seed and the Studio proxy. Artifacts: nothing to install yet. RELEASE_CHECKLIST.md §5 scripts the anonymous pull, signature, `helm install` and restart checks | §7 step 9 |
| 13 | Live demo | **PASS (CLI demo B run end to end in CI; Studio demo A as Playwright specs)** | CI [47413272572](https://github.com/Persistora-Labs/persistora-db/actions/runs/47413272572) on PR #42 head `c5913c8`, job `quickstart`, step "Live demo B": [`scripts/demo-cli.sh`](../scripts/demo-cli.sh) ran every beat against the Compose stack with `embedding_provider=none` (403, 403, 404 as expected; supersession and `as_of`; SQL subset; change feed without the private note; snapshot; branch compare and token-checked merge; lifecycle dry run; audit; history intact after `docker compose restart persistora`) and printed `demo-cli: all beats passed`. Demo A: [LIVE_DEMO_3MIN.md](business/launch/LIVE_DEMO_3MIN.md), its beats run as Playwright specs in `live clients` | Rehearse on the machine you present from |
| 14 | Presentation | **PASS** | [DECK.md](business/launch/DECK.md): 12 slides, rendered to HTML and PDF with Marp (not committed); real CI screenshots; figures traced to BENCHMARKS.md, including the unfavorable ones | — |
| 15 | Handover | **PASS** | AGENTS.md (invariant 31), README, REBRANDING, RELEASE_CHECKLIST, RELEASE_PROCESS, DEVELOPMENT_STATUS, TEST_REPORT §14, HANDOVER, ROADMAP (priorities, branch audit), CHANGELOG, launch drafts ([LAUNCH_DRAFTS.md](launch/LAUNCH_DRAFTS.md)), org profile ([ORG_PROFILE_README.md](launch/ORG_PROFILE_README.md)), this file | — |

**Recommendation: GO for `v0.4.0-alpha.1` from `168b6ce` on 2026-12-05 once the maintainer
finishes §7 step 1 (environments) and tags (step 6).** No P0 or P1 code issue is open. Every remaining gate is a maintainer action,
each followed by an existing workflow that fails closed. Row 6 is the only FAIL, and it
is a settings change only the maintainer may make.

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
| **Release candidate** | **`168b6ce984654fea58bfd3fc2d6c406f2621d08e`**: the merge commit of #42 (2026-12-04 20:07Z). CI 18/18 and dry run 7/7 on exactly this commit. Tag this SHA explicitly; later docs-only merges (such as the PR recording this evidence) move `main` but not the candidate |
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

The Phase 11 list has 14 topics. Two are not set yet. The maintainer may add them
(GitHub allows 20):

```bash
gh repo edit Persistora-Labs/persistora-db --add-topic model-context-protocol,vector-search
gh api repos/Persistora-Labs/persistora-db --jq '.topics | length'   # 14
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

Live at `https://persistora-labs.github.io/persistora-db/` (HTTP 200), redeployed from
`168b6ce` on 2026-12-04 20:10Z and verified with the commands below (row 11). Before that
it was deployed from `915f342`. #42 updated it to 0.4.0-alpha.1 (local build: 21 pages,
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

1. **Environments** (Settings → Environments; or the API below). Each of the four needs
   a **required reviewer** and a deployment rule. `release-preflight.sh` checks for
   `required_reviewers` and a `deployment_branch_policy`. Leave "Prevent self-review" off
   while you are the only reviewer, or you cannot approve your own deployment. Turning
   "Allow administrators to bypass" off is recommended for `release`; it is on today.

   | Environment | Exists | Rule today | Change |
   |---|---|---|---|
   | `release` | yes | tag `v*` | add a required reviewer |
   | `github-pages` | yes | branch `main` | add a required reviewer |
   | `pypi` | **no** | — | create: required reviewer, tag rule `v*` |
   | `npm` | **no** | — | create: required reviewer, tag rule `v*` |

   API form (reviewer id `145600434` = `vsakati6691`). PUT sends the branch-policy mode
   again, so the existing `v*`/`main` rules are kept:

   ```bash
   R=Persistora-Labs/persistora-db
   body='{"reviewers":[{"type":"User","id":145600434}],"prevent_self_review":false,"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}'
   for e in release github-pages pypi npm; do
     printf '%s' "$body" | gh api -X PUT "repos/$R/environments/$e" --input - > /dev/null
   done
   for e in pypi npm; do
     gh api -X POST "repos/$R/environments/$e/deployment-branch-policies" -f name='v*' -f type=tag
   done
   gh api "repos/$R/environments" --jq '.environments[] | {name, rules: [.protection_rules[].type]}'
   for e in release github-pages pypi npm; do
     printf '%s: ' "$e"; gh api "repos/$R/environments/$e/deployment-branch-policies" --jq '[.branch_policies[] | "\(.type) \(.name)"] | join(", ")'
   done
   ```

   Expected: every environment lists `required_reviewers` and `branch_policy`;
   `release`, `pypi` and `npm` show `tag v*`, and `github-pages` shows `branch main`.
   Then `bash scripts/verify-transfer.sh` passes again.
2. ~~Set the description and topics (§4).~~ Done 2026-12-04.
3. ~~Merge the launch-materials PR.~~ Done: `SHA=168b6ce984654fea58bfd3fc2d6c406f2621d08e`.
4. ~~CI and the release dry run on exactly `SHA`.~~ Done: 18/18 and 7/7 (rows 4 and 5).
   After step 1, re-run the pre-flight:
   `GITHUB_REPOSITORY=Persistora-Labs/persistora-db bash scripts/ci/release-preflight.sh "$SHA" release pypi npm github-pages`
   → `release pre-flight passed` (it now fails only on the environments).
5. ~~Redeploy the website.~~ Done from `168b6ce` and verified (row 11).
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
10. SDKs (may be deferred): PyPI pending publisher (owner `Persistora-Labs`, repository
    `persistora-db`, workflow `publish-packages.yml`, environment `pypi`) and the npm
    `@persistora-labs` scope with the first version published by hand. Then run
    `publish-packages.yml` as a dry run, and for real only after the dry run passes
    (RELEASE_CHECKLIST.md §1.3, §1.4, §6). The MCP Registry comes after that. While the
    SDKs are deferred, the release notes and docs must say to install from source, and
    they must not show `pip install persistora` or `npm install @persistora-labs/sdk`:

    ```bash
    git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
    git checkout v0.4.0-alpha.1
    pip install ./sdk/python                                   # Python, stdlib only
    (cd sdk/typescript && npm ci && npm run build && npm pack)  # then: npm install ./sdk/typescript/persistora-labs-sdk-0.4.0-alpha.1.tgz
    ```
11. Reinstall any GitHub App you use (for example the Claude GitHub App) on the
    organization for `persistora-db` only, if it is not already there (REBRANDING.md §4.2
    step 5).

## 8. Remaining limitations

- Not verified by an agent: anything after a tag (publishing, anonymous pulls,
  signatures on real artifacts, Helm install of the published chart, Studio from the
  published image). Those steps are scripted in RELEASE_CHECKLIST.md §4–§5.
- Demo B runs end to end in CI (`scripts/demo-cli.sh`, row 13). Demo A's Studio beats run
  as Playwright specs on their own data, not on the seeded tenant. Stage timing is not
  measured.
- Benchmarks are CI smoke runs on shared runners; Persistora is slower than plain
  pgvector and Qdrant on the published 100K run (BENCHMARKS.md).
- Development priorities after the alpha (not started): ROADMAP.md "Now".
