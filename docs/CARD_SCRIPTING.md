# Scripting card effects

Imported cards usually need no script: `src/cards/textparse.lua` reads the printed English text and builds the abilities. `lua5.2 tools/check_cards.lua` lists the abilities it could not fully read. Write a script only for those. A script replaces the text-built abilities of that card.

Card effects are small Lua tables. Imported cards get theirs in `src/cards/scripts.lua`, keyed by card number:

```lua
["D-BT01/001EN"] = {
  abilities = {
    { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
      text = "When this unit attacks, COST [Counter-Blast 1], retire one of your opponent's rear-guards.",
      effect = function(ctx)
        ctx:retire(ctx:chooseUnits({ who = "opp", where = "RC" }))
      end },
  },
},
```

The demo sets in `src/cards/demo_standard.lua` and `demo_premium.lua` are complete examples.

## Ability fields

| field | meaning |
|---|---|
| `type` | `"AUTO"`, `"ACT"` or `"CONT"` |
| `zones` | where the ability works: `"VC"`, `"RC"`, `"GC"`, `"field"` (VC or RC), `"hand"`, `"soul"`, `"drop"`, `"damage"`, `"gzone"`, `"order"`, `"crest"`. Default `{"VC","RC"}` |
| `on` | AUTO trigger event (see below) |
| `any` | AUTO: also trigger on events about *other* cards (default: only this card) |
| `filter(ctx, ev)` | AUTO: extra trigger condition, e.g. `ev.by == "guard"` |
| `condition(ctx)` | activation condition (Limit Break, "during your turn"...). Checked when triggering / listing |
| `cost` | `{ cb=, sb=, eb=, discard=, retire=, rest=true, soulSelf=true, custom={check=,pay=,text=} }` |
| `optional` | AUTO without cost: ask "use it?" first (abilities with a cost always ask) |
| `once` | 1/Turn |
| `timing` | ACT: `"main"` (default) or `"guard"` (opponent's guard step) |
| `effect(ctx)` | what happens |
| `self` | CONT: stat changes for this card, e.g. `{ power = 5000 }` |
| `aura(ctx, unit)` | CONT: return `{power=..., critical=..., shield=..., drive=...}` for each unit it affects |
| `text` | shown in prompts and on the card |

## Events (`on = ...`)

`ride` (this card was ridden), `rode_upon`, `placed` (`ev.by` = `call`/`ride`/`stride`/`guard`/`gguard`), `called` (`ev.from` = `hand`/`drop`/`soul`/`deck`), `attack`, `attacked`, `boost`, `boosted`, `hit`, `not_hit`, `battle_end`, `retired`, `intercept`, `stride`, `drive_check`, `damage_check`, `damaged`, `healed`, `discarded`, `draw`, `moved`, `turn_start`, `draw_phase`, `ride_phase`, `main_phase`, `battle_phase`, `guard_step`, `damage_step`, `end_phase`, `game_start`.

## ctx API

Conditions: `ctx:lb(4)`, `ctx:gb(1)`, `ctx:myTurn()`, `ctx:oppTurn()`, `ctx:wentSecond()`, `ctx:vgGrade()`, `ctx:isVC()`, `ctx:isRC()`, `ctx:attacking()`, `ctx:boosted()`, `ctx:attackingVanguard()`, `ctx:nameHas(card, "Blaster")`.

Choosing: `ctx:units(who, where, filter)`, `ctx:chooseUnits{who="opp", where="RC", min=0, max=2, filter=fn}`, `ctx:choose(list, min, max, prompt)`, `ctx:yesno(prompt)`.

Changes: `ctx:addPower(units, n, dur)` (`dur` = `"turn"` or `"battle"`), `ctx:addCritical`, `ctx:addShield`, `ctx:addDrive`, `ctx:give(units, "resist")`, `ctx:stand(u)`, `ctx:restUnit(u)`, `ctx:retire(units)`, `ctx:cannotBeHit(u)`, `ctx:restrictGuard(1)` (no grade 1+ guardians from hand).

Cards: `ctx:draw(n)`, `ctx:discard(n, filter)`, `ctx:soulCharge(n)`, `ctx:counterCharge(n)`, `ctx:energyCharge(n)`, `ctx:search{filter=, max=1, to="hand"|"call"}`, `ctx:lookTop(n, {filter=, max=, to="hand"|"call"|"soul"|"drop", rest="bottom"|"drop"|"top"})`, `ctx:call(card, {front=true, empty=true})`, `ctx:callFrom("drop", filter, min, max)`, `ctx:toHand(c)`, `ctx:toSoul(c)`, `ctx:toDrop(c)`, `ctx:toBottom(c)`.

Useful fields: `ctx.card` (source), `ctx.me` / `ctx.opp` (players: `.hand`, `.drop`, `.soul`, `.damage`, `.deck`, `.gzone`, `.energy`), `ctx.ev` (the event), `ctx.game`.

Ready-made abilities in `cards/lib.lua`: `L.perfectGuard()`, `L.starterDraw()`, `L.rideCall()`, `L.forerunner()`.

After editing, run `lua5.2 tests/unit.lua && lua5.2 tests/run.lua 50` and rebuild with `python3 tools/build.py`.
