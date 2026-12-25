# Cardfight!! Vanguard — Automated Simulator (Rust)

A cross-platform (**Linux & Windows**) automated **Cardfight!! Vanguard** simulator written in Rust (`eframe`/`egui` + `glow`), inspired by **Cardfight!! Online**, **Dear Days**, and **Dueling Nexus / Master Duel**.

## Features

- **Automated Rules Engine (Standard & Premium — Comprehensive Rules v4.45)**
  - **Setup**: First vanguard (the ride deck's grade 0 in Standard, the deck's starter in Premium), coin toss, 5-card hand, mulligan, ride deck (Standard), G deck, Energy Generator crest, *"STAND UP, VANGUARD!"* banner.
  - **Turn flow**: Stand, Draw, G Assist (Premium), Ride (hand or ride deck discard cost), **Persona Ride**, **Stride Generation** (Premium), Main Phase, Battle Phase, End Phase.
  - **Battle**: Attack, Boost, Guard, Intercept, **G Guardians** (Premium), Blitz Orders, Drive Checks (Twin/Triple), Damage Checks, Hit/No-Hit, retire guardians & hit rear-guards, live ATK vs DEF math bar.
  - **Triggers**: Critical, Draw, Stand, Heal, Front, Over Trigger (+100M power, draw, remove, extra effect on drive check).
  - **Imaginary Gifts**: Force I/II, Accel I/II (dynamic extra front-row circles), Protect I (Protect pseudo-card) & Protect II.
  - **Abilities**: `[AUTO]` triggers & standby resolution, `[ACT]` abilities, `[CONT]` self & aura modifiers, costs (CB, SB, EB, discard, retire, rest, put into soul).
- **Cardfight!! Vanguard-style table**
  - Teal holographic table with glowing **V** (vanguard), **R** (rear-guard) and **G** (guardian) circles, Damage and Drop plates, a Ride Deck in Standard and a G Zone in Premium, and grade-critical-power labels above every unit. Every pile shows its name and how many cards it has; click your own G Zone, Ride Deck or a drop zone to look through it.
  - Red banner for you and blue for the opponent with the vanguard's portrait, Damage n/6, Hand, Deck, Drop, Energy or GB, a turn dial and a Stand / Draw / Ride / Main / Battle / End phase ladder.
  - Prompts in a bracketed bar at the top, your choices in an action list on the right, and **End Phase / Done / OK** buttons in the bottom right. During an attack, big hexagonal **Power** and **Shield** badges and a chevron arrow from attacker to target show who wins.
  - Your hand is shown large along the bottom (hover a card to lift it and read it). **Menu** (bottom left) holds Back to Lobby, Concede, manual controls, zone viewers, camera and other options; **Log** opens the battle log.
- **Effect Watcher**
  - Runs in the background of every game. After each change on the table it reads the whole board and works out, for every ability of every card, whether it can be used now and what is missing if not. The engine asks this same check before it offers or starts an ability, so what you see and what the game allows are always the same.
  - The **Effects** panel (button at the bottom left) lists **READY** (click to use it), **WAITING** (conditions and cost are met, starts at its timing), **ACTIVE**, **NOT YET** with the reason (such as *Counter-Blast 1: needs 1 face-up damage (you have 0)*), **USED THIS TURN** and **BY HAND**. Hover a line to see the card; hovering a card shows the state of its effects.
  - Conditions, card names, clans, grades, zones, *once per turn* and complete costs are read from the card text. Text the game does not fully understand is never offered: it is listed as **BY HAND**. If only the end of an effect is not understood, the game checks and pays for the ability, carries out what it knows and names the rest for you.
- **Legion**: Seek Mate needs a grade 3 or greater opposing vanguard and four cards in your drop zone, once per game. The mate stands beside the vanguard, and the two attack as one with their combined power.
- **Special mechanics**: Persona Gauges and Arcana markers, Alchemagic, Restraint, divine gauges, Cradle markers, additional effects of Over Triggers, Lock and Omega Lock, delete, overDress / XoverDress, Arms, gauges, tokens and tickets, crests, named circle markers, Prison, World, Regalis Pieces, Time Leap, Ritual, Harmony, named states such as Final Rush, guard-two-or-more and attacks on several units. Locked cards lie face down on their circle, cards under a unit show behind it, and **Menu → Look at** opens the order, bind, gauge, prison and memory zones of both players.
- **How much is automatic**: checked against every Vanguard card of the official list (16,994 different cards, 23,116 abilities), 84% of all abilities are carried out completely and a further 10% up to a step the game names for you. 13,110 of the 16,313 cards with abilities (80%) need nothing done by hand. The rest are listed as **BY HAND** and never offered wrongly.
  - **Continuous effects** work sentence by sentence: conditions about earlier in the turn, rules for a whole side (guard with two or more, extra orders, cards that cannot guard), conditional names and clans, changed grades and abilities taken from other cards. A sentence the game cannot read is named for you while the rest still works.
  - **Timings** read what the card names: who did it (a cost, an effect, your vanguard's ability), where the card came from, the circle, row or column, the marker or token on the circle, and which units are in the battle.
  - **Costs** can take all, any number or a range of cards, from several places together, or offer one cost or another. "For this cost" counts exactly the cards that paid it.
  - **Conditions** look at the number of the battle, attacks and stands so far this turn, what guarded, Power now and Power printed, markers, how a unit was placed, and both players' cards. "Choose two instead of one" changes the choice itself.
- **Clear Effect & Action Indicators**
  - **Orange pulsing aura + `EFFECT READY` badge**: cards with activatable `[ACT]` effects right now (also counted at the top of the action list).
  - **Green border**: legal plays (ride, call, attack, guard, intercept, order, G Guardian).
  - **Gold aura**: `[AUTO]` trigger / standby / yes-no question source card.
  - **Cyan highlight / rings**: valid target choices (units or field circles).
  - **Magenta highlight**: selected cards during multi-select.
- **Animations**
  - Card flight arcs between zones (with flip illusion), glowing attack arrows, rising `+10000` / `CRIT +1` popups, particle bursts on triggers/effects/damage, screen shake on damage impact & Over Trigger, and full-width cut-in banners (`STAND UP, VANGUARD!`, `RIDE!`, `PERSONA RIDE!`, `STRIDE GENERATION!`, `CRITICAL/DRAW/HEAL/FRONT/STAND/OVER TRIGGER!`, `VICTORY!`).
- **Dueling Nexus-style Card Inspector**
  - Hover any card on the field, hand, zone viewer, or deck builder to inspect its artwork, live modified stats, and syntax-highlighted card text (`[AUTO]/[ACT]/[CONT]` in orange, timing in yellow, `COST [...]` in red).
- **In-Game Deck Builder + Official Site Scraper (`en.cf-vanguard.com`)**
  - Opens in the **format chosen in the lobby** (which the game remembers), with your own deck that is chosen there or else with an empty one. Back in the lobby, the format and the deck you worked on are chosen. A deck with changes that are not saved stays open, or waits until its format is chosen again, and the game asks before such changes are lost: when another deck is opened, when a deck of the same name exists, when a deck is deleted and when the window is closed.
  - **+ New Deck** starts an empty deck from scratch (in Standard it starts by filling the Ride Deck; Premium is played without one).
  - **Starter vanguard** (Premium): choose a grade 0 of the deck as its first vanguard and every game with that deck starts with it, online too. Pick one from the list above the main deck, or tick **Starter** next to *Add to* and click a card. It is one of the 50 cards of the main deck, as the rules say. Without one, the game asks at the start.
  - **One card list from three sites**: every card of the [official card list](https://en.cf-vanguard.com/cardlist/) plus the ones that only [vanguardcard.io](https://vanguardcard.io/card-database/) or the [Cardfight!! Vanguard Wiki](https://cardfight.fandom.com/wiki/Cardfight!!_Vanguard_Wiki) have (mostly Japanese and Thai cards, in the wiki's English), without duplicates. The list ships with the game, so it is there at once and without a connection; pictures and official card texts load as you look at the cards.
  - **OG, V and D series**: cards of one name from different series are different cards, and so are a few of the same series with other abilities (there are two Dragonic Overlords from before the V series). Every card shows its series, taken from the mark printed at its bottom left, and the copies of each are counted separately.
  - Cards show up as **pictures below the search box, A to Z**, and keep coming as you scroll. Type a name or number (names other sites use for a card work too), use the filters, or both: filters need no name. Hover a card to read it, click it to add a copy. The first click also saves the card and its picture on your computer.
  - **Show** switches between **All cards**, **My cards** (saved on this computer; their effect text can be searched as well) and **This deck**. Opening a deck shows its cards.
  - **Filters** for **nation and clan** (one box: each nation with its clans under it), grade, **series** and a **range of sets** (for example D-BT05 to D-BT07, or every booster pack between two of them).
  - New cards and sets are picked up from the official site once a day by themselves. A name the list does not know is looked up on vanguardcard.io and the wiki while you type.
  - **Counters**: a table of how many cards of each grade the main, ride and G deck hold, and a badge such as `3/4` on every card for the copies in your deck (red when there are too many, hollow when they are another printing of the same card).
  - Scrape by **Card Number(s)** (e.g. `4 D-BT01/001EN`; a number typed without the `EN` ending is found too) or a **Search URL**: a card search on `https://en.cf-vanguard.com/cardlist/cardsearch/` or a set's product page such as `https://en.cf-vanguard.com/products/dbt05/` downloads the whole set.
  - Reads the official site's own card data feed (the card pages are drawn by JavaScript, so the page HTML holds no card), giving the exact name, stats, skill, trigger, gift and effect text. Numbers that match no card are reported instead of saved.
  - Automatically downloads card images to `data/cache/images/`, saves card records to `data/cards/imported.json`, and compiles printed English ability text into automated engine abilities (`FULL` / `PARTIAL` / `MANUAL` status shown on each card).
  - Live **Standard & Premium Deck Validation** (50 main, 16 triggers, ≤4 heals, ≤1 over, ≤4 sentinels, ≤4 copies per name over all series as the rules say (a card that is also regarded as another one counts for both), a ride deck of one unit each of grade 0, 1, 2 and 3 and only D series cards for Standard, no ride deck and ≤16 G deck for Premium). The lobby shows what is wrong with the chosen deck, and a match does not start with it.
  - Save/Load/Delete custom decks in `data/decks/` plus plain-text Import/Export.
- **Play Modes**
  - **Vs Bot**, **Solo** (both sides from one seat: the table turns to whoever must decide, or use *Flip Side*), **Bot vs Bot** (watch two bots play), and **Host / Join** over Hamachi or LAN.
  - **The bot** knows the rules it plays by. It works out the exact shield an attack needs, with the drive checks that are still to come, what each card really gives there with its abilities, and which attacks it has to stop to live through the turn. It reads what its cards' abilities really do, and plans its rides, calls, boosts and the order of its attacks around its hand. When more than one answer looks good, it plays the match on in its head with the real rules, for both sides, and takes the answer that wins most often. It never peeks: the cards it cannot see are dealt anew before every try.
  - *Settings → Bot thinking time* is how long it may think about each decision: more makes it stronger, and with 0 it plays by instinct.
  - **Energy Generator** (Standard crest) sits next to each player's stats with its current energy. When its effect is ready it shows **ACT**, and hovering any action highlights the card it comes from. The opponent's hand is shown as card backs at the top.
  - **Drag and drop**: drag a hand card onto a glowing circle to ride or call it there, or onto the G circle during the guard step to guard with it.
- **Online Play (Hamachi / LAN)**
  - The host checks both decks against the match format before the game starts, and learns any cards the guest downloaded from the official site, so both sides can use scraped cards.
  - A card your opponent plays that is not on your computer shows its picture too: the game fetches it in the background and keeps it for next time (`data/cache/browse/`). Until it is there, and without internet, the card shows its name.
  - What the other player draws or puts back stays face down: your computer is not told which card it is.
  - In-game **chat**, connection status, and a clear notice if the other player disconnects.
- **Settings** (saved in `data/settings.json`): your name, port and last join address, bot thinking time, and automatic updates.
- If the game ever stops because of a mistake in it, what happened is written to `data/error.txt`: send that file along when you report it.
- **Automatic Updates**
  - Every launch the game checks this repository's latest GitHub release. If it is newer, the game downloads the build for your system, replaces itself and its bundled assets in place, and restarts into the new version — no reinstall. Your decks, downloaded cards and settings in `data/` are kept.
  - During a match it waits and offers *Restart now*. Turn it off in **Settings**, or set `VANGUARD_NO_UPDATE=1`. Builds run from a `cargo` `target/` folder never update themselves.
  - Before replacing anything, the game checks that the downloaded version actually starts on your system; if it does not, it keeps the version you have.
  - Updating works from **v0.2.1** onwards: if you have an older version, download the latest from the Releases page once.
- **Do something by hand** (Menu)
  - Logged controls for effects the game leaves to you: draw, Soul-Charge, Counter-Blast, Counter-Charge, energy, look at the top cards, search the deck, shuffle, call or move any card between hand, drop, soul and deck, and change the power, critical or stand/rest of units on both sides.

## Building & Running

### Linux
```bash
cargo run --release
```

### Windows
```powershell
cargo run --release
```
(No OpenSSL dependency is required — HTTP uses `ureq` with `rustls` and the certificates of the system, and rendering uses `eframe`/`egui`.)

## Running Automated Tests
```bash
cargo test
```
Tests verify preset deck legality, card text ability parsing, official HTML scraper parsing, full headless bot-vs-bot games completing cleanly in both **Standard** and **Premium** formats, the host/guest TCP handshake with hidden information and chat, rejection of illegal guest decks, effects only being usable when their conditions and costs are met, Legion, and the updater's version comparison and archive unpacking.

GitHub runs the same tests on Linux and Windows for every pull request and for everything that reaches `main` (`.github/workflows/tests.yml`).

## Working on the game

Antigravity (interface), Claude (rules of play and card abilities) and Codex (Effect Watcher) work on this repository together. Who does what, and how a change gets into `main`, is written down in [`AGENTS.md`](AGENTS.md).

## Releasing

Publish a release with a tag such as `v0.2.1` on `main` (after raising `version` in `Cargo.toml` and `Cargo.lock` to match). The *Build & Publish Release* workflow builds Linux and Windows archives and publishes them; every installed copy picks the new version up on its next launch.

## Tabletop Simulator table

The repository also contains the automated Tabletop Simulator table (Lua rules
engine in `src/engine/*.lua`, cards in `src/cards/*.lua`, TTS script in
`src/tts/`). See [`docs/TTS_TABLE.md`](docs/TTS_TABLE.md).
