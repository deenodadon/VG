# Cardfight!! Vanguard: Automated Duel Simulator (desktop app)

A standalone duel client for Windows and Linux, in the style of Dueling Nexus
and Master Duel. The game runs itself: draws, ride, calls, triggers, damage and
card effects are all handled by the rules engine. You only make the decisions.

It uses the same rules engine as the Tabletop Simulator table in this
repository (`src/engine`, `src/cards`, Comprehensive Rules v4.45, Standard and
Premium). The engine is Lua running inside the Rust app, the same way YGOPro
and Dueling Nexus run their card scripts.

Fan-made, for practice and testing. Not affiliated with Bushiroad.

## Download / run

- **Windows**: `VanguardSim-windows-x86_64.exe`. Double-click it.
- **Linux**: `VanguardSim-linux-x86_64`. Run `chmod +x VanguardSim-linux-x86_64`, then start it.
  It needs a normal desktop session (X11 or Wayland) and OpenGL or Vulkan
  drivers, which desktop distributions already have.

The demo cards and playmat are built into the program. Decks, downloaded cards
and their pictures are saved in:

- Windows: `%APPDATA%\vanguard-sim\data`
- Linux: `~/.local/share/vanguard-sim`

## Playing

The main menu offers:

| Mode | What it is |
|---|---|
| **Play vs Bot** | You against the practice bot |
| **Two players, one screen** | Hot-seat, or test both sides yourself. *Flip board* turns the view; *Auto* flips it to whoever is deciding |
| **Watch Bot vs Bot** | See the automation run on its own |
| **Host game / Join** | Online play with a friend (below) |
| **Deck Builder** | Build decks and download cards from the official site |

### What the colours mean

| Glow | Meaning |
|---|---|
| 🟠 **orange + ⚡EFFECT** | This card has an effect you can use **right now**. Click it, then **⚡ ACTIVATE**. The cost is paid and the effect resolved automatically |
| 🟠 **orange + ⚡AUTO** | An automatic ability is waiting. Pick which resolves first |
| 🟡 **yellow + USE?** | "Use this ability?" is being asked about this card |
| 🟢 **green** | You can do something with this card (ride, call, attack, guard, move) |
| 🔵 **blue** | Choose this card for the current choice (targets, costs, searches) |
| 🟣 **purple** | Already chosen |

The right-hand panel always lists **⚡ Effects you can use now** first, then
every other legal action.

### Controls

- **Click a card** to open its menu (ride, call, attack, ⚡ ACTIVATE…).
- **Drag a card from your hand** onto a glowing circle to ride or call it there.
- **Hover any card** to read it in the left panel. Keywords are coloured, and
  units on the field also show their current power and critical.
- Choices also appear as buttons on the right; multi-card choices use **Confirm**.
- Animations: cards slide between zones, flip when revealed and turn sideways
  when rested. There are banners for ride, persona ride, stride, attack, drive
  and damage checks, triggers, hits and turn changes; an attack arrow with an
  *attack vs. defence + shield* read-out; floating power changes; and a glow on
  any card whose effect resolves.
  *speed* changes how fast they play.

### Online with a friend

1. One player picks their deck and presses **Host game**. The game uses that
   deck's format.
2. The other enters the host's address (and the same port, default `47650`) and presses **Join**.
3. The host's computer runs the game and sends each player only what they may
   see: the opponent's hand and deck stay hidden. Cards one player downloaded
   from the official site are sent to the other automatically.

Over the internet the host must forward the TCP port on their router, or you
can both join the same Tailscale / ZeroTier / Radmin VPN network and use that
address. On the same Wi-Fi, use the host's local IP (e.g. `192.168.1.20`).

## Deck builder and the official card list

- Search by name, number or text; filter by grade, type and nation/clan. Left-click
  adds a card to the selected part (Ride / Main / G; G units always go to the G
  deck), right-click removes it.
- Every change is checked against the deck construction rules (50-card main
  deck, 16 triggers, max 4 copies, ride deck for Standard, G deck ≤ 16…).
- **Save / Load / New**, starter decks, and **Import / export text**
  (`4 D-BT01/001EN` or `4x Card Name` lines under `Ride Deck`, `Main Deck`, `G Deck`).
- **🌐 Official site**: paste card numbers (a whole deck list works) or a
  card-list search URL from `en.cf-vanguard.com` and press **Download cards**.
  For each card the app reads its name, stats, effect text and picture, keeps
  the picture on disk, and builds the card's abilities from the text using the
  same reader as the TTS table. A card whose text it could only partly automate
  is marked ✋ and lists what still needs to be resolved by agreement.
  The card page URL can be edited in case the site changes.

## Building from source

```bash
cd app
cargo run --release
```

Windows from Linux:

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu
```

`cargo test --release` runs:

- a full bot-vs-bot game through the engine;
- a full host/guest game over TCP, checking that hidden cards stay hidden;
- the official-site page reader;
- the network protocol.

The GitHub workflow `.github/workflows/app.yml` builds both platforms.

`VANGUARD_START=bot|hotseat|botbot|builder` opens a screen directly.
`VANGUARD_RENDERER=glow` forces OpenGL (the app also falls back to it by itself
if the GPU renderer cannot start).
