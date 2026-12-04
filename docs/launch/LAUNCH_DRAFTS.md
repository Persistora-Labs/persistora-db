# Final launch drafts for `v0.4.0-alpha.1` (index and remaining texts)

> **Drafts only. Nothing here has been published, posted or sent.** Each text goes out
> only after the maintainer has tagged and published the release, verified the artifacts
> (RELEASE_CHECKLIST.md §5) and approved the wording. Install commands that use published
> artifacts (GHCR images, the Helm OCI chart, PyPI, npm) must not appear in any public
> text until those artifacts have been verified with an anonymous pull or install. Until
> then, every text points at the source quickstart.

| # | Draft | Where | Who writes the final text | Send when |
|---|---|---|---|---|
| 1 | GitHub release notes (prerelease, six experimental features labelled) | [RELEASE_NOTES_v0.4.0-alpha.1.md](RELEASE_NOTES_v0.4.0-alpha.1.md) | Maintainer pastes it above the generated digest block of the draft release | When the release is published (RELEASE_CHECKLIST.md §4) |
| 2 | Launch announcement (long and ~120-word versions) | [LAUNCH_ANNOUNCEMENT.md](../business/LAUNCH_ANNOUNCEMENT.md) | Maintainer edits | After the artifacts are verified |
| 3 | Show HN | [DISTRIBUTION.md §3](DISTRIBUTION.md#3-show-hn): titles, outline, fact sheet | **The maintainer, in their own words.** HN does not allow generated text in posts or comments | After the tag, when a clean-machine quickstart works; days apart from 4 and 5 |
| 4 | LinkedIn | [DISTRIBUTION.md §4](DISTRIBUTION.md#4-linkedin-draft) | Maintainer edits it into their own voice | After 2 |
| 5 | Reddit technical introduction | [DISTRIBUTION.md §5](DISTRIBUTION.md#5-reddit-technical-introduction): subreddit table and notes | **The maintainer rewrites it** (several subreddits ban or require disclosure of AI-written text); one subreddit per day; never r/opensource | After 2 |
| 6 | Developer onboarding (first 15 minutes) | [§A below](#a-developer-onboarding-first-15-minutes) | Can go into the README or Discussions as is | After the tag |
| 7 | Design-partner outreach message | [§B below](#b-design-partner-outreach-message) | Maintainer personalizes each message | Only after the maintainer opens the program ([DESIGN_PARTNER_ONBOARDING.md](../business/launch/DESIGN_PARTNER_ONBOARDING.md)) |
| 8 | Organization profile README | [ORG_PROFILE_README.md](ORG_PROFILE_README.md) | Maintainer creates `Persistora-Labs/.github` | Any time (it describes the alpha accurately before and after the tag) |

Facts every text must keep: alpha, **not production-ready**, no external security audit.
The six experimental features are the SQL query interface, the change feed (transactional
event streams), lifecycle policies, snapshots, writable branches and OIDC authentication.
No claims of customers, users, partners, revenue or funding, and none of being faster
than another system. Our own shared-runner benchmarks show plain pgvector and Qdrant
faster ([BENCHMARKS.md](../BENCHMARKS.md) §5).

---

## A. Developer onboarding (first 15 minutes)

**Persistora DB `v0.4.0-alpha.1`: your first 15 minutes.** This is a public alpha, not
production-ready. Use synthetic data.

**1. Start it.** You need Docker with Compose v2
and `python3`. Everything binds to 127.0.0.1.

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh
```

This generates private secrets in `.env`, starts PostgreSQL + pgvector, the API on
`:8080` and Persistora Studio on `:3000`, and seeds a demo tenant. Open
<http://127.0.0.1:3000> and paste one of the seeded agent keys that the script printed.

**2. Use it from code.** The SDKs install from this checkout. Once the packages are
published, `pip install persistora==0.4.0a1` and
`npm install @persistora-labs/sdk@next` will work as well.

```bash
pip install ./sdk/python                     # Python, standard library only
(cd sdk/typescript && npm ci && npm run build) # TypeScript
cargo install --path crates/persistora-cli   # the `persistora` CLI
```

**3. Learn the model in five calls** (CLI shown; the SDKs mirror it):

```bash
export PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_API_KEY=<an agent key>
persistora memory add "Acme renews in March." --shared --entity customer:acme --attribute renewal_month --value march
persistora memory conflicts --entity customer:acme --attribute renewal_month --value april
persistora memory search "Acme renewal" --limit 3
persistora context "When does Acme renew?" --entity customer:acme --max-tokens 200 --text
persistora memory history <memory id>
```

**4. Connect an agent through MCP.** `persistora-mcp` serves the same operations over
stdio or Streamable HTTP ([docs/INTEGRATIONS.md](../INTEGRATIONS.md)).

**5. Watch the whole story run.** [`scripts/demo-cli.sh`](../../scripts/demo-cli.sh)
plays the three-minute demo against your stack with an assertion on every step: three
agents, a conflict, permission denials, supersession with history, context, the
experimental SQL subset, change feed, snapshot, branch and lifecycle dry run, and a
restart.

```bash
PERSISTORA_URL=http://127.0.0.1:8080 \
PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)" \
  bash scripts/demo-cli.sh   # needs the CLI on PATH and jq
```

**Where to go next:** [the documentation site](https://persistora-labs.github.io/persistora-db/),
the [security model](../SECURITY_MODEL.md), [what is tested](../DEVELOPMENT_STATUS.md),
and the [good first issues](https://github.com/Persistora-Labs/persistora-db/labels/good%20first%20issue).
Report vulnerabilities privately ([SECURITY.md](../../SECURITY.md)).

## B. Design-partner outreach message

Personalize every message. Send only to people you have a reason to contact, such as an
existing conversation, a public post about the problem or an introduction. Never send it
as a bulk mailing. Name no other partner, user or customer, because there are none. Do
not promise pricing, an SLA or private security fixes.

> **Subject:** Agents sharing facts that change: would you critique an open-source alpha?
>
> Hi {name},
>
> {one sentence on why you are writing to them specifically, e.g. their post about
> agents disagreeing on customer data}.
>
> I maintain Persistora DB, an open-source (Apache-2.0) memory service for AI agents on
> PostgreSQL. Each agent has its own key and permissions, enforced by row-level security.
> Facts keep their full history ("what did the agent believe on date X?"), and conflicts
> between agents are flagged by explicit rules instead of a model's guess. It works
> offline. We just published the first public alpha, `v0.4.0-alpha.1`. It is **not
> production-ready** and has had no external security audit.
>
> I'm looking for a few teams to try it for about eight weeks, on their own
> infrastructure and with synthetic or anonymized data, and tell me honestly what blocks
> them. In return you get direct access to me, influence on what gets fixed first, and
> integration help. It's all Apache-2.0, there are no payments either way, and I'd never
> name you without your written consent. The full terms are in the partner guide:
> https://github.com/Persistora-Labs/persistora-db/blob/main/docs/business/launch/DESIGN_PARTNER_ONBOARDING.md
>
> Would a 20-minute call in the next two weeks be useful? If it's not a fit, a one-line
> "no" is very welcome too.
>
> {your name}, Persistora Labs
