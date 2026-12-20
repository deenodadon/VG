-- Demo cards for the STANDARD format (ride deck, imaginary gifts, energy).
-- These are original demo cards that use real game mechanics, so the engine
-- can be played out of the box. Add real cards in their own file (see docs).
local L = require("cards.lib")
local F = L.finish

local function isOppRG(u) return u.circle ~= "VC" end

local cards = {
  ------------------------------------------------------------------ FLAME EMPIRE (Force)
  F({ id = "FE-001", name = "Ember Hatchling", grade = 0, power = 6000, skill = "boost", nation = "Flame Empire",
    abilities = { L.starterDraw() } }),
  F({ id = "FE-002", name = "Cinder Drake Scout", grade = 1, power = 8000, skill = "boost", nation = "Flame Empire",
    abilities = { L.rideCall() } }),
  F({ id = "FE-003", name = "Blazewing Lancer", grade = 2, power = 10000, skill = "intercept", nation = "Flame Empire",
    abilities = { L.rideCall() } }),
  F({ id = "FE-004", name = "Inferno Sovereign Dragon", grade = 3, power = 13000, skill = "twin", persona = true,
    gift = "force", nation = "Flame Empire",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
        text = "When this unit attacks, COST [Counter-Blast 1], retire up to one of your opponent's rear-guards, and this unit gets Power +10000 until end of that battle.",
        effect = function(ctx)
          local t = ctx:chooseUnits({ who = "opp", where = "RC", min = 0, max = 1, prompt = "Retire up to 1 opponent rear-guard" })
          ctx:retire(t)
          ctx:addPower(ctx.card, 10000, "battle")
        end },
      { type = "AUTO", on = "battle_end", zones = { "VC" }, once = true, cost = { discard = 2, eb = 3 },
        text = "At the end of the battle this unit attacked, COST [discard 2 cards, Energy-Blast 3], Stand this unit, and it gets drive -1 until end of turn.",
        effect = function(ctx)
          ctx:stand(ctx.card)
          ctx:addDrive(ctx.card, -1, "turn")
          ctx:log("  Inferno Sovereign Dragon stands!")
        end },
    } }),
  F({ id = "FE-005", name = "Ashblade Warrior", grade = 2, power = 10000, skill = "intercept", nation = "Flame Empire",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "RC" },
        text = "When this unit attacks, if your vanguard is grade 3 or greater, this unit gets Power +5000 until end of that battle.",
        condition = function(ctx) return ctx:vgGrade() >= 3 end,
        effect = function(ctx) ctx:addPower(ctx.card, 5000, "battle") end },
    } }),
  F({ id = "FE-006", name = "Pyre Knight", grade = 2, power = 10000, skill = "intercept", nation = "Flame Empire",
    abilities = {
      { type = "ACT", zones = { "RC" }, once = true, cost = { cb = 1 },
        text = "COST [Counter-Blast 1] Retire one of your opponent's grade 1 or less rear-guards.",
        condition = function(ctx) return #ctx:units("opp", "RC", function(u) return ctx:grade(u) <= 1 end) > 0 end,
        effect = function(ctx)
          ctx:retire(ctx:chooseUnits({ who = "opp", where = "RC", filter = function(u) return ctx:grade(u) <= 1 end }))
        end },
    } }),
  F({ id = "FE-007", name = "Flare Scout", grade = 1, power = 8000, skill = "boost", nation = "Flame Empire",
    abilities = {
      { type = "AUTO", on = "boost", zones = { "RC" }, cost = { sb = 1 },
        text = "When this unit boosts, COST [Soul-Blast 1], the boosted unit gets Power +5000 until end of that battle.",
        effect = function(ctx) ctx:addPower(ctx.ev.boosted, 5000, "battle") end },
    } }),
  F({ id = "FE-008", name = "Kindling Squire", grade = 1, power = 8000, skill = "boost", nation = "Flame Empire",
    abilities = {
      { type = "ACT", zones = { "RC" }, cost = { soulSelf = true },
        text = "COST [Put this unit into your soul] Your vanguard gets Power +5000 until end of turn.",
        effect = function(ctx) ctx:addPower(ctx:vanguard(), 5000, "turn") end },
    } }),
  F({ id = "FE-009", name = "Blazing Guardian Wyvern", grade = 1, power = 6000, shield = 0, skill = "boost", sentinel = true,
    nation = "Flame Empire", abilities = { L.perfectGuard() } }),
  F({ id = "FE-010", name = "Searing Monarch", grade = 3, power = 13000, skill = "twin", nation = "Flame Empire",
    abilities = {
      { type = "CONT", zones = { "RC", "VC" }, self = { power = 10000 },
        text = "During your turn, if you have 4 or more damage, this unit gets Power +10000.",
        condition = function(ctx) return ctx:myTurn() and ctx:lb(4) end },
    } }),
  F(L.trigger("crit", { id = "FE-011", name = "Flame Critical Imp", power = 5000, shield = 15000, nation = "Flame Empire" })),
  F(L.trigger("front", { id = "FE-012", name = "Spark Front Lizard", power = 5000, shield = 15000, nation = "Flame Empire" })),
  F(L.trigger("heal", { id = "FE-013", name = "Healing Ember Fairy", power = 5000, shield = 20000, nation = "Flame Empire" })),
  F(L.trigger("draw", { id = "FE-014", name = "Ashen Draw Salamander", power = 5000, shield = 5000, nation = "Flame Empire" })),
  F(L.trigger("over", { id = "FE-015", name = "Primordial Flame, Ultimus", power = 5000, shield = 50000, triggerPower = 100000000,
    nation = "Flame Empire", overEffect = function(ctx)
      local u = ctx:choose(ctx:units("me", "field"), 1, 1, "Over trigger: choose a unit to get critical +1")[1]
      if u then ctx:addCritical(u, 1, "turn") end
    end, text = "Over trigger: if drive checked, choose one of your units, it gets critical +1 until end of turn." })),

  ------------------------------------------------------------------ RADIANT SANCTUARY (Protect)
  F({ id = "RS-001", name = "Dawn Squire", grade = 0, power = 6000, skill = "boost", nation = "Radiant Sanctuary",
    abilities = { L.starterDraw() } }),
  F({ id = "RS-002", name = "Lightbearer Page", grade = 1, power = 8000, skill = "boost", nation = "Radiant Sanctuary",
    abilities = { L.rideCall() } }),
  F({ id = "RS-003", name = "Shining Shield Knight", grade = 2, power = 10000, skill = "intercept", nation = "Radiant Sanctuary",
    abilities = { L.rideCall() } }),
  F({ id = "RS-004", name = "Radiant Paladin King, Aurelion", grade = 3, power = 13000, skill = "twin", persona = true,
    gift = "protect", nation = "Radiant Sanctuary",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
        text = "When this unit attacks, COST [Counter-Blast 1], look at the top 5 cards of your deck, call up to one grade 2 or less unit from among them to a rear-guard circle, and put the rest on the bottom of your deck. Then, your front row rear-guards get Power +5000 until end of turn.",
        effect = function(ctx)
          ctx:lookTop(5, { filter = function(c) return (c.def.grade or 0) <= 2 and c.def.type ~= "order" end, max = 1, to = "call" })
          ctx:addPower(ctx:units("me", "front", function(u) return u.circle ~= "VC" end), 5000, "turn")
        end },
      { type = "ACT", zones = { "VC" }, once = true, cost = { eb = 3 },
        text = "COST [Energy-Blast 3] Choose one of your rear-guards, it gets Power +10000 until end of turn.",
        condition = function(ctx) return #ctx:units("me", "RC") > 0 end,
        effect = function(ctx) ctx:addPower(ctx:chooseUnits({ who = "me", where = "RC" }), 10000, "turn") end },
    } }),
  F({ id = "RS-005", name = "Halo Lancer", grade = 2, power = 10000, skill = "intercept", nation = "Radiant Sanctuary",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "RC" },
        text = "When this unit attacks, if you have three or more rear-guards, this unit gets Power +5000 until end of that battle.",
        condition = function(ctx) return #ctx:units("me", "RC") >= 3 end,
        effect = function(ctx) ctx:addPower(ctx.card, 5000, "battle") end },
    } }),
  F({ id = "RS-006", name = "Sanctuary Healer Priest", grade = 1, power = 8000, skill = "boost", nation = "Radiant Sanctuary",
    abilities = {
      { type = "AUTO", on = "called", zones = { "RC" }, cost = { sb = 1 },
        text = "When this unit is placed on (RC) from hand, COST [Soul-Blast 1], draw a card.",
        filter = function(ctx, ev) return ev.from == "hand" end,
        effect = function(ctx) ctx:draw(1) end },
    } }),
  F({ id = "RS-007", name = "Gallant Shieldbearer", grade = 1, power = 8000, skill = "boost", nation = "Radiant Sanctuary",
    abilities = {
      { type = "AUTO", on = "attacked", zones = { "RC" }, any = true, once = true, cost = { rest = true },
        text = "When your vanguard is attacked, COST [Rest this unit], your vanguard gets Power +10000 until end of that battle.",
        filter = function(ctx, ev) return ev.card.owner == ctx.me.idx and ev.card.circle == "VC" end,
        effect = function(ctx) ctx:addPower(ctx:vanguard(), 10000, "battle") end },
    } }),
  F({ id = "RS-008", name = "Barrier Angel", grade = 1, power = 6000, shield = 0, skill = "boost", sentinel = true,
    nation = "Radiant Sanctuary", abilities = { L.perfectGuard() } }),
  F({ id = "RS-009", name = "Lumina Templar", grade = 3, power = 13000, skill = "twin", nation = "Radiant Sanctuary",
    abilities = {
      { type = "CONT", zones = { "RC" }, self = { power = 5000 },
        text = "If your vanguard is \"Radiant Paladin King, Aurelion\", this unit gets Power +5000.",
        condition = function(ctx) local v = ctx:vanguard() return v and v.def.id == "RS-004" end },
    } }),
  F({ id = "RS-010", name = "Blessing of Dawn", type = "order", subtype = "normal", grade = 1, nation = "Radiant Sanctuary",
    order = { cost = { cb = 1 }, text = "[Normal Order] COST [Counter-Blast 1] Draw two cards.",
      effect = function(ctx) ctx:draw(2) end } }),
  F(L.trigger("crit", { id = "RS-011", name = "Radiant Critical Cherub", power = 5000, shield = 15000, nation = "Radiant Sanctuary" })),
  F(L.trigger("front", { id = "RS-012", name = "Vanguard Banner Page", power = 5000, shield = 15000, nation = "Radiant Sanctuary" })),
  F(L.trigger("heal", { id = "RS-013", name = "Mending Light Maiden", power = 5000, shield = 20000, nation = "Radiant Sanctuary" })),
  F(L.trigger("draw", { id = "RS-014", name = "Lantern Draw Sprite", power = 5000, shield = 5000, nation = "Radiant Sanctuary" })),
  F(L.trigger("over", { id = "RS-015", name = "Sacred Light, Eternia", power = 5000, shield = 50000, triggerPower = 100000000,
    nation = "Radiant Sanctuary", overEffect = function(ctx) ctx:draw(1) end,
    text = "Over trigger: if drive checked, draw a card." })),
}
return cards
