---
title: Use skills when starting work with the product and its projects
---

# 🔵⋯ Common Project Rules
Session memory, the product plan, and pickup notes live on the external
rb-drive — not in this repo. Don't start cold; resume.

## 🟠⋯ Session lifecycle
- **Start** — `session-block-pick-up minimal generalist`: loads prior memory, the ship plan, and what to pick up
- **Before designing or building anything** — `conduct-product-dimensions`
- **End** — `session-block-wrap-up`: writes memory and pickup notes back

### 🟣⋯ The exemption has to speak
Skip Start or the dimensions pass only for a throwaway one-off — and **say which, before your first edit or design note**. Silence is not an exemption. It's a skip.
> One-off, skipping `<start | dimensions>`: `<why>`.

Trigger on your first action, not on whether the request sounded like a feature.
*"Lower the contrast of the background color of workspaces"* got built and handed back as a one-off, then earned a ship-plan entry and exposed a latent defect. Nothing about the request looked like that.

**Refuse this rationalization:** *"I'll run the pass afterwards if it turns out to matter."* → A pass over an existing implementation ratifies rather than verifies. A gate downstream of the thing it gates is not a gate.

## 🟠⋯ Where it lives (reference — the skills above resolve these for you)
`prj-use` fills `<PROJECT_NAME>`. If a path here ever disagrees with reality, trust the skill.

### 🟣⋯ Session block — `rb-drive/agents/<PROJECT_NAME>/`
- **Core Memories:** `agents-core-memories.md`
- **Turning Memories:** `agents-turning-memories.md`
- **Find My Bearings:** `agents-find-my-bearings.md`
- **Agent & Human Shared Understanding:** `agents-shared-understanding.md`
- **What to pick up next session:** `agents-pickup.md`

### 🟣⋯ Product — `rb-drive/projects/<PROJECT_NAME>/06_plan-execute/`
- **Product/Feature Ship Plan:** `product-ship-plan.md`
- **Released Features:** `product-ship-released.md`

### 🟣⋯ Project — `rb-drive/projects/<PROJECT_NAME>/06_plan-execute/`
- **Project Workblock Plan:** `project-wb-plan.md`

---

# 🔵⋯ Custom Project Rules
This project's own rules — add them here. Everything above is common to every project, and `prj-setup retrofit` rewrites it.

## 🟠⋯ Release ownership — ours is `rbf/`, upstream's is the root
- Log user-facing fork changes with `docs-to-changelog <scope> rbf/CHANGELOG.md` — always pass the path, or the entry lands in this repo's default changelog doc
- Keep fork release notes in `rbf/CHANGELOG.md`, and what the positioning, terms, use, features in `rbf/README.md`; leave the root equivalents aligned with upstream
- Treat `rbf/RBF_VERSION` as the fork's release version — never bump upstream's own version manifest (`package.json`, `Cargo.toml`, …) for a fork release
- Keep `rbf/RBF_VERSION`, the top version heading in `rbf/CHANGELOG.md`, the feature brief, the ship plan, and the released test-suite entries on one version
- Scan `rbf/` for private names before any push — this repository is public, and a pushed name stays in its history. Nothing under `rbf/` may name a person's home folder, user name, machine, drive or checkout: `grep -rnF -e "$HOME" -e "$USER" ${EXTERNAL_DRIVE:+-e "$EXTERNAL_DRIVE"} rbf/` prints nothing, and neither does a grep for your machines' and checkouts' names. Tests take such paths from the environment (`$HOME`, `$EXTERNAL_DRIVE`, `RBF_TEST_ROOT`), never a literal

## 🟠⋯ Install a fix for its human lane once its cold code review approves
- When a fix's human check waits on my own setup — a real restart, a device — hand me `rbf/scripts/install-rbf.sh` from the feature's workspace as soon as its cold code review approves, not after the whole Review phase. A restart that comes first then proves the fix instead of nothing
- Name the rollback beside it: the same command with `--rollback` (`--herdr-agent --rollback` for the launcher alone)
- The rest of the Review phase still runs. If it changes code a human check covered, run that check again through `verify-changes-with-me`, which re-runs only what the change touched
- Record the install and the installed file's hash in the Session Plan. `deliver-feat local` installs nothing, so the build stays unversioned until its release is cut
