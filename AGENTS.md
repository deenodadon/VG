# Project Rules: Cardfight!! Vanguard Automated Simulator (Rust)

These rules are for every AI agent that works on this repository.

## Build & Test Commands
- **Check compilation:** `cargo check`
- **Run full test suite:** `cargo test` (Must pass before finishing any task; less than a minute once it is built)
- **Run game:** `cargo run --release`

## Core Architecture & Agent Ownership
This repository is maintained by three specialized AI agents. **Strictly stay within your assigned domain** unless explicitly instructed otherwise by the user.

### 1. Google Antigravity — UI, Rendering & Animations
- **Focus:** `eframe` / `egui` + `glow` interface, teal holographic table layout, hand/zone viewers, animations (flight arcs, particle bursts, screen shake, cut-in banners), card inspector, and the in-game deck builder UI.
- **Rules:**
  - Read game state and Effect Watcher statuses (`READY`, `WAITING`, `ACTIVE`, `NOT YET`, `USED THIS TURN`, `BY HAND`) to render highlights (orange pulsing aura, green border, gold aura, cyan/magenta rings).
  - Do **not** alter core rules validation, phase transitions, or effect condition evaluation logic.
  - Look at every screen you change in both window sizes: 1360x860 (normal) and 1024x680 (smallest).

### 2. Claude — Core Gameplay & Rules Engine
- **Focus:** Turn flow (Stand, Draw, G Assist, Ride, Persona Ride, Stride, Main, Battle, End), battle resolution (ATK vs DEF, Boost, Guard, Intercept, Drive/Damage checks), Triggers, Imaginary Gifts, Legion, special mechanics, and card ability compilation/execution.
- **Rules:**
  - Maintain strict adherence to Cardfight!! Vanguard Comprehensive Rules v4.45 (Standard & Premium).
  - Keep the Lua Tabletop Simulator engine (`src/engine/*.lua`, `src/cards/*.lua`) synced only if requested.
  - Do **not** hardcode UI rendering or bypass the Effect Watcher's legality checks.

### 3. ChatGPT (Codex) — The Effect Watcher & Legality Engine
- **Focus:** The background **Effect Watcher** that scans the board after every state change, evaluates card text conditions/costs/timings, classifies abilities (`READY`, `WAITING`, `ACTIVE`, `NOT YET` with missing-requirement reasons, `USED THIS TURN`, `BY HAND`), and enforces when effects can be offered or activated.
- **Rules:**
  - The Effect Watcher is the single source of truth for legality: what the UI displays and what the gameplay engine permits must always match.
  - Never allow abilities whose conditions/costs are unmet to be offered as `READY`. Fall back safely to `BY HAND` for unparsed text.
  - Add unit tests whenever modifying timing windows, cost checks, or condition parsers (see "Tests" below for where they go).

## Where Everything Is

| Path | What it does | Owner |
|---|---|---|
| `src/ui/`, `src/main.rs`, `assets/` | Window, table, panels, deck builder, card pictures, animations | Antigravity |
| `src/engine/watcher.rs` | The Effect Watcher: `check` decides whether an ability can be used, `scan` is what the panel shows | Codex |
| `src/engine/*.rs` (all others) | Game state, turn flow, battles, special mechanics, decks, bot | Claude |
| `src/cards/textparse.rs`, `src/cards/textparse/` | Turns printed card text into abilities | Claude; Codex for conditions, timings and costs (`conds.rs`, `cont.rs`, `timing.rs`, `costs.rs`) |
| `src/cards/effects.rs` | Conditions (`Cond`), costs (`ExtraCost`) and effect steps (`Step`), and how they run | Codex: conditions and costs. Claude: steps |
| `src/cards/` (all others), `src/scraper/` | Card list, corrections to it, downloads | Claude (not named in the domains above) |
| `src/net/`, `src/updater.rs`, `src/files.rs`, `src/settings.rs`, `.github/` | Online play, self-update, saved files, releases | Claude (not named in the domains above) |
| `src/**/*.lua`, `src/tts/`, `tests/`, `tools/`, `dist/`, `docs/` | The older Tabletop Simulator table | Only when the user asks |

## Working Together
1. `main` is the shared branch. Releases are made from it, so it must always build and pass the tests.
2. One job = one branch from the newest `main` = one pull request into `main`. Start the branch name with your own name: `antigravity/...`, `codex/...`, `claude/...`.
3. Before you start, look at the open pull requests. If one already changes the files you need, take another job or tell the user.
4. Do not push to `main` directly, do not force-push, and do not change another agent's branch.
5. If you need something from another domain, do not change it yourself. Write it into your pull request under "Needs from Antigravity / Claude / Codex".
6. If your branch no longer fits `main`, merge the newest `main` into it, run the tests again, and never throw away another agent's change to make it fit.
7. The tests run on GitHub for every pull request. The user decides what is merged and when a release goes out.

## Tests
- Tests about play go into `src/tests_mod.rs`, next to related ones; it has helpers such as `with_card` and `watcher::scan`. Tests of a single module go into that module. The `tests/` folder holds only the Lua tests of the Tabletop Simulator table: the game is a program without a library, so a Rust test there cannot reach its code.
- A bug fix comes with a test that fails without it. Never skip, disable or weaken a test to make it pass.

## Code Review Rules
Whoever reviews a pull request looks for these first:
- An ability that can be offered as `READY`, or started, although a condition, timing or cost is not met, and any check of legality that goes around `watcher::check`.
- A change outside the domain of the agent that made it, unless the user asked for it.
- A new field in saved or sent data without `#[serde(default)]`, or anything else that keeps old decks, cards or versions from working.
- A test that was removed, skipped or weakened, and a bug fix without a test.

## Shared Guardrails for All Agents
- **No regressions:** Never break existing card ability parsing (benchmark: 16,994 cards / 23,116 abilities, of which 19,226 were fully automatic on 2026-12-23) or Standard/Premium deck validation rules. The card texts for this count are not in the repository; when a pull request touches the parser, say so in it, and Claude compares all cards before and after.
- **Dependencies:** Do not add crates requiring OpenSSL. Keep `ureq` with `rustls` and the certificates of the system; the `native-tls` crate needs OpenSSL on Linux.
- **Data preservation:** Never modify or wipe user paths (`data/decks/`, `data/cards/imported.json`, `data/settings.json`).
- **Old files and old versions:** Saved decks and cards from earlier versions must still load, and friends may play online with another version for a while. A new field in saved or sent data needs `#[serde(default)]`; a new kind of message must not be sent to an older version.
- **Card data:** What the official card list has wrong is put right in `src/cards/corrections.tsv`, by card number, and only after looking at the picture of the card.
- **Vanguard only:** Buddyfight cards and rules stay out of the game.

## Releases
- Installed games update themselves from the newest GitHub release when they start, so a broken release reaches every player.
- Raise the version in `Cargo.toml` and `Cargo.lock` in the pull request that is meant to go out. The user publishes the release on GitHub with the tag `vX.Y.Z` on `main`; `.github/workflows/release.yml` then builds the Linux and Windows downloads.
