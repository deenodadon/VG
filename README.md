# Cardfight!! Vanguard — Automated Simulator (Rust)

A cross-platform (**Linux & Windows**) automated **Cardfight!! Vanguard** simulator written in Rust (`eframe`/`egui` + `glow`), inspired by **Cardfight!! Online**, **Dear Days**, and **Dueling Nexus / Master Duel**.

## Features

- **Automated Rules Engine (Standard & Premium — Comprehensive Rules v4.45)**
  - **Setup**: First vanguard, coin toss, 5-card hand, mulligan, ride deck, G deck, Energy Generator crest, *"STAND UP, VANGUARD!"* banner.
  - **Turn flow**: Stand, Draw, G Assist (Premium), Ride (hand or ride deck discard cost), **Persona Ride**, **Stride Generation** (Premium), Main Phase, Battle Phase, End Phase.
  - **Battle**: Attack, Boost, Guard, Intercept, **G Guardians** (Premium), Blitz Orders, Drive Checks (Twin/Triple), Damage Checks, Hit/No-Hit, retire guardians & hit rear-guards, live ATK vs DEF math bar.
  - **Triggers**: Critical, Draw, Stand, Heal, Front, Over Trigger (+100M power, draw, remove, extra effect on drive check).
  - **Imaginary Gifts**: Force I/II, Accel I/II (dynamic extra front-row circles), Protect I (Protect pseudo-card) & Protect II.
  - **Abilities**: `[AUTO]` triggers & standby resolution, `[ACT]` abilities, `[CONT]` self & aura modifiers, costs (CB, SB, EB, discard, retire, rest, put into soul).
- **Clear Effect & Action Indicators**
  - **Orange pulsing aura + `EFFECT READY` badge**: cards with activatable `[ACT]` effects right now (also counted at the top of the action prompt panel).
  - **Green border**: legal plays (ride, call, attack, guard, intercept, order, G Guardian).
  - **Gold aura**: `[AUTO]` trigger / standby / yes-no question source card.
  - **Cyan highlight / rings**: valid target choices (units or field circles).
  - **Magenta highlight**: selected cards during multi-select.
- **Animations**
  - Card flight arcs between zones (with flip illusion), glowing attack arrows, rising `+10000` / `CRIT +1` popups, particle bursts on triggers/effects/damage, screen shake on damage impact & Over Trigger, and full-width cut-in banners (`STAND UP, VANGUARD!`, `RIDE!`, `PERSONA RIDE!`, `STRIDE GENERATION!`, `CRITICAL/DRAW/HEAL/FRONT/STAND/OVER TRIGGER!`, `VICTORY!`).
- **Dueling Nexus-style Card Inspector**
  - Hover any card on the field, hand, zone viewer, or deck builder to inspect its artwork, live modified stats, and syntax-highlighted card text (`[AUTO]/[ACT]/[CONT]` in orange, timing in yellow, `COST [...]` in red).
- **In-Game Deck Builder + Official Site Scraper (`en.cf-vanguard.com`)**
  - Search & filter by name, ID, nation, clan, text, grade, trigger, or G unit.
  - Scrape by **Card Number(s)** (e.g. `4 D-BT01/001EN`) or **Search URL** (follows pagination) directly from `https://en.cf-vanguard.com/cardlist/`.
  - Automatically downloads card images to `data/cache/images/`, saves card records to `data/cards/imported.json`, and compiles printed English ability text into automated engine abilities (`FULL` / `PARTIAL` / `MANUAL` status shown on each card).
  - Live **Standard & Premium Deck Validation** (50 main, 16 triggers, ≤4 heals, ≤1 over, ≤4 sentinels, ≤4 copies per name, ≥4 ride deck for Standard, ≤16 G deck for Premium).
  - Save/Load/Delete custom decks in `data/decks/` plus plain-text Import/Export.
- **Manual Override Panel**
  - Logged manual controls (`Draw`, `SC`, `CB`, `CC`, `EN±`, `Shuffle`, `+5k/-5k`, `+1C`, `Rest`, `Retire`) for partially-automated scraped cards.

## Building & Running

### Linux
```bash
cargo run --release
```

### Windows
```powershell
cargo run --release
```
(No OpenSSL dependency is required — HTTP uses `ureq` with `rustls`/native TLS, and rendering uses `eframe`/`egui`.)

## Running Automated Tests
```bash
cargo test
```
Tests verify preset deck legality, card text ability parsing, official HTML scraper parsing, and full headless bot-vs-bot games completing cleanly in both **Standard** and **Premium** formats.

## Tabletop Simulator table

The repository also contains the automated Tabletop Simulator table (Lua rules
engine in `src/engine/*.lua`, cards in `src/cards/*.lua`, TTS script in
`src/tts/`). See [`docs/TTS_TABLE.md`](docs/TTS_TABLE.md).
