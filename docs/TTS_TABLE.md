# Cardfight!! Vanguard: Automated Tabletop Simulator Table

> **New: a standalone desktop app** (Windows / Linux, Rust) with animations,
> online play, a deck builder and a downloader for the official card list.
> See the [main README](../README.md) and the
> [Releases page](https://github.com/deenodadon/VG/releases).

A Tabletop Simulator (TTS) table where **the game runs itself**. Two players sit
down, pick decks and press **START GAME**. From then on the rules engine handles
everything a Cardfight Online / Dueling Nexus style client would:

- **Setup**: first vanguard, coin toss, 5-card hand, mulligan, ride deck, G deck, Energy Generator
- **Turn flow**: stand, draw, G assist (Premium), ride (hand or ride deck with the discard cost), persona ride, stride (Premium), main phase, battle, end phase
- **Placement**: cards move themselves to the right circle or zone; rest and stand are animated; calling onto an occupied circle retires the old unit
- **Battle**: attack, boost, guard, intercept, G guardians, perfect guards, drive checks (twin and triple), damage checks, hit/no-hit, retiring guardians and hit rear-guards
- **Triggers**: critical, draw, heal (only when your damage ≥ opponent's), front, stand, over
- **Imaginary Gifts**: Force I/II, Accel I/II (new circles), Protect I (Protect card) and Protect II
- **Card effects**: AUTO abilities trigger on their own, and ACT abilities are listed whenever their cost and conditions are met. CONT abilities change power and critical live. Costs (CB, SB, EB, discard, retire, rest, put into soul) are paid through prompts.
- **Rule actions**: 6 damage, deck-out, illegal guardians/triggers, excess energy
- **Indicators**: the glow colours on cards mean:
  - 🟠 **orange**, with an **EFFECT READY** badge: this card has an effect you can use right now. Click the card to open its menu and press **ACTIVATE**. The engine pays the cost and applies the effect.
  - 🟢 **green**: you can use this card right now (call, ride, attack, guard)
  - 🟡 **yellow**: an AUTO ability is waiting for you to resolve it
  - 🔵 **blue**: pick this card for the current choice
  - 🟣 **purple**: you have already picked it

  The panel lists **EFFECTS YOU CAN USE NOW** at the top. Clicking a card that has an effect, or more than one action (for example attack *or* activate), opens a menu for that card. A card with one plain action does it straight away. When an automatic ability asks "Use this ability?", the card it comes from glows yellow.
- **Power numbers**: every unit on the field has a label at both ends of the card, so it reads the right way up from either seat. It shows live power (green when raised, red when lowered), critical, and in battle ATK / BOOST / DEF / SHIELD. The battle panel shows the sum: attacker + booster against the defender + each guardian's shield.

Both **Standard** and **Premium** are supported (rules: Comprehensive Rules v4.45).

## Installing in Tabletop Simulator

1. Download [`dist/VanguardAutomated.json`](../dist/VanguardAutomated.json).
2. Copy it into your TTS saves folder:
   - Windows: `Documents\My Games\Tabletop Simulator\Saves\`
   - macOS: `~/Library/Tabletop Simulator/Saves/`
3. In TTS: **Create → Multiplayer** (so your friend can join), then **Games → Saved Games → Cardfight Vanguard - Automated**.
4. Player 1 sits at **White** and Player 2 at **Red**. In TTS that's the colour picker in the top bar or **Change Color**.
5. In the lobby, pick the format, the decks and the **Game mode**, then press **START GAME**. The modes are:
   - **PvP (2 players)**, the default: you at White, your friend at Red
   - **Solo**: one person controls both sides
   - **Vs Bot**: practice against a simple bot

Card pictures load from this GitHub repository, so the table needs internet access.

**Updating:** each build is stamped with its date and time. The stamp appears in the save's name in TTS ("… (build 2026-12-20 21:49)"), on the lobby panel and in the status bar. When you download a new version, delete the older `VanguardAutomated*.json` files from your Saves folder, or pick the newest build in the list.

### Playmat

Each player has their own mat in the standard layout (vanguard, five rear-guard circles, guardian circle, deck, drop, damage, trigger, order, ride deck). To use your own mat picture:

1. Upload the picture (PNG or JPEG, about 16:9, one player's half, guardian circle at the top edge) with **Modding → Cloud Manager** in TTS, or any image host such as Imgur, and copy its URL.
2. Paste the URL into **Player 1 playmat image URL** and/or **Player 2 playmat image URL** in the lobby. Each player can use a different mat.
3. Save the table. The URLs are kept in the save.

Each mat faces its own player. If the zones still face the wrong way, press **Rotate mats**; the choice is kept in the save.

## Playing

- **Your prompts** appear in the panel at the bottom right. Only you can see your panel, and your opponent sees "Waiting for …".
- **To act**, use any of these:
  - click an option in the panel
  - click a glowing card on the table
  - **drag a glowing card from your hand onto a circle**: onto a rear-guard circle to call it, onto the vanguard circle to ride, onto the guardian circle to guard
- **Choosing a circle**: when you call a unit, the menu shows your circles laid out like your mat. The front row (Front LEFT / Vanguard / Front RIGHT) sits on top, facing your opponent, and the back row (Back LEFT / Back CENTER / Back RIGHT) sits underneath, on your side. Each circle says whether it is empty or which unit it would replace, and coloured rings on your mat mark the same circles. Left and right are as seen from your own seat.
- **Card Info panel** (top left, like Dueling Nexus): hover any card to see it large, with its grade, power, shield, critical, skill, trigger and gift. If the power on the field has changed, the live value is shown too. Its text is laid out one ability per line, with highlights:
  - the ability header ([AUTO](VC)...) in orange
  - the timing ("When this unit attacks,") in yellow
  - the COST in red

  It also says when the card has an effect ready, or a part that isn't automated. You only see cards you're allowed to see: an opponent's hand or face-down cards show as "Face-down card". Close it with **x** and bring it back with the **Card Info** button at the bottom left. The Powers list is now at the top right.
- **Buttons at the bottom left:**
  - *My Soul / My Drop / Opp Drop / G Zone / Damage*: list a zone's cards
  - *Powers*: a screen panel listing every unit's power, readable by both players
  - *Fix board*: if cards ever look out of place, this rebuilds every card from the game state. The table also does this by itself when a card fails to move, and prints the error in red in the chat.
  - *Manual*: see below
  - *Concede*
- **Manual panel**: for effects that have no script yet (see Card data), apply the effect by hand. It covers power ±5000, +1 critical, rest/stand, retire, call, move between hand/soul/drop/deck, draw, Soul-Charge, Counter-Blast, Counter-Charge and energy. Every manual action is announced to both players.
- In **Solo** mode the menu always shows the prompt of whichever player is being asked.
- **Game mode** is shown in the lobby, on the START GAME button and in the status bar at the top. In PvP each player answers only their own prompts. If a seat is empty at the start, everyone gets a warning.
- TTS cannot save a game in progress (the engine state lives in a script coroutine). Reloading the table returns to the lobby.

## Using your own cards

The table ships with four demo decks (original demo cards that use real mechanics) so you can try it right away. To play with real cards:

1. **Get the card data.** Run the scraper on your own computer (it needs Python and `pip install requests beautifulsoup4`):
   ```bash
   python3 tools/scrape_official.py --list mydeck.txt -o mydeck.json
   ```
   `mydeck.txt` holds one card number per line (`4 D-BT01/001EN` works too). `--search <card list URL>` scrapes a whole set. The scraper was written without access to the official site, so if the site's layout differs you may need to adjust `parse_detail()`. The importer accepts any JSON or CSV with the usual fields, so any other scraper works too.
2. **Import it** into the card database:
   ```bash
   python3 tools/import_cards.py mydeck.json
   ```
   This writes `src/cards/imported.lua` with stats, text, trigger, skill icons, gift, persona ride and the image URL.

   **Effects are read from the card text.** When the table loads, each [AUTO] / [ACT] / [CONT] ability in the official text is turned into a working ability:
   - **timing**: when placed, attacks, boosts, hits, rode upon, end of battle, start of a phase, and more
   - **conditions**: Limit Break, "during your turn", vanguard grade or name, and more
   - **costs**: Counter Blast, Soul Blast, Energy Blast, discard, retire, rest, put into soul
   - **common effects**: power, critical, drive and shield changes; draw; Counter, Soul and Energy Charge; retire opponent's rear-guards; stand; look at the top N cards; search; call from soul or drop; guard restrictions

   If only part of an ability is understood, the engine still notices when it can be used, pays the cost and runs what it understood. It then tells you which part to finish with the Manual panel. To see how your cards came out, run:
   ```bash
   lua5.2 tools/check_cards.lua
   ```
3. **Images (PNG/JPEG).** Each card uses its `image` URL. Scraped official images work as-is. For your own pictures:
   - upload them through TTS (**Modding → Cloud Manager**), Imgur, or this repo, then put the URLs in an `image` column of your CSV/JSON
   - or name the files by card number (`D-BT01-001EN.png`) and run:
     ```bash
     python3 tools/import_cards.py mydeck.json --image-base "https://your.host/folder/"
     ```
   - local files work for the person whose computer has them: `--image-base "file:///C:/VanguardCards/" --image-ext .jpg`
4. **Script anything the text reader misses** in `src/cards/scripts.lua` (see [docs/CARD_SCRIPTING.md](CARD_SCRIPTING.md)). Re-importing never overwrites scripts.
5. **Rebuild** the TTS save:
   ```bash
   python3 tools/build.py
   ```
   Copy `build/VanguardAutomated.json` into your Saves folder again.
6. In the lobby, paste your deck list into the deck box:
   ```
   Ride Deck
   1 D-SS01/001EN
   ...
   Main Deck
   4 D-SS01/010EN
   ...
   G Deck
   ...
   ```
   Card numbers or exact card names both work. The deck is checked against the construction rules (50 cards, 16 triggers, ≤4 heals, ≤1 over, ≤4 sentinels, ≤4 copies).

## Development

```
src/engine/   rules engine (pure Lua 5.2, no TTS dependencies)
  game.lua    state, zones, power/shield/critical, events, check timing, rule actions
  flow.lua    turn structure, ride/call/stride, battle, triggers, damage, gifts
  ctx.lua     the API card scripts use
  decks.lua   presets, deck-list parser, deck validation
src/cards/    card database (demo sets, imported.lua, scripts.lua, custom.lua)
src/tts/global.lua   Tabletop Simulator adapter (board, cards, UI, input)
tools/        build.py, import_cards.py, scrape_official.py, gen_assets.py
tests/        unit.lua (rule scenarios), run.lua (bot-vs-bot games), tts_mock.lua (UI against a mocked TTS API)
```

Run the tests (needs `lua5.2`):
```bash
lua5.2 tests/unit.lua && lua5.2 tests/run.lua 200 && python3 tools/build.py && lua5.2 tests/tts_mock.lua 6
```

Not implemented yet: Legion / Seek Mate, overDress / XoverDress, Astral Plane, set-specific rules (section 17), and most keywords after Generation Break. Cards that use them can still be played with the Manual panel.
