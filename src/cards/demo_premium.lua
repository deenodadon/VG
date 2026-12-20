-- Demo cards for the PREMIUM format (G assist, G zone, stride, G guardian,
-- Limit Break, Generation Break). Original demo cards using real mechanics.
local L = require("cards.lib")
local F = L.finish

local cards = {
  ------------------------------------------------------------------ STORMFANG (dragons)
  F({ id = "SF-001", name = "Stormfang Pup", grade = 0, power = 5000, shield = 10000, skill = "boost", clan = "Stormfang",
    abilities = { L.forerunner() } }),
  F({ id = "SF-002", name = "Stormfang Raptor", grade = 1, power = 7000, shield = 5000, skill = "boost", clan = "Stormfang",
    abilities = {
      { type = "AUTO", on = "boost", zones = { "RC" }, text = "When this unit boosts a vanguard, the boosted unit gets Power +3000 until end of that battle.",
        filter = function(ctx, ev) return ev.boosted.circle == "VC" end,
        effect = function(ctx) ctx:addPower(ctx.ev.boosted, 3000, "battle") end },
    } }),
  F({ id = "SF-003", name = "Stormfang Shieldwing", grade = 1, power = 6000, shield = 0, skill = "boost", sentinel = true,
    clan = "Stormfang", abilities = { L.perfectGuard() } }),
  F({ id = "SF-004", name = "Stormfang Thunder Knight", grade = 2, power = 9000, shield = 5000, skill = "intercept", clan = "Stormfang",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "RC" }, cost = { cb = 1 },
        text = "Limit Break 4: When this unit attacks, COST [Counter-Blast 1], this unit gets Power +5000 and your opponent cannot call grade 1 or greater cards from hand to (GC) for that battle.",
        condition = function(ctx) return ctx:lb(4) end,
        effect = function(ctx) ctx:addPower(ctx.card, 5000, "battle") ctx:restrictGuard(1) end },
    } }),
  F({ id = "SF-005", name = "Stormfang Lightning Wyvern", grade = 2, power = 10000, shield = 5000, skill = "intercept", clan = "Stormfang" }),
  F({ id = "SF-006", name = "Stormfang Alpha Dragon", grade = 3, power = 11000, skill = "twin", clan = "Stormfang",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
        text = "Limit Break 4: When this unit attacks, COST [Counter-Blast 1], retire one of your opponent's rear-guards, and this unit gets Power +10000 until end of that battle.",
        condition = function(ctx) return ctx:lb(4) end,
        effect = function(ctx)
          ctx:retire(ctx:chooseUnits({ who = "opp", where = "RC", min = 0, max = 1 }))
          ctx:addPower(ctx.card, 10000, "battle")
        end },
      { type = "AUTO", on = "attack", zones = { "RC" },
        text = "Generation Break 1: When this unit attacks, if you have a G unit on your vanguard circle, this unit gets Power +5000 until end of that battle.",
        condition = function(ctx) local v = ctx:vanguard() return ctx:gb(1) and v and v.def.type == "g" end,
        effect = function(ctx) ctx:addPower(ctx.card, 5000, "battle") end },
    } }),
  F({ id = "SF-007", name = "Stormfang Squire", grade = 1, power = 7000, shield = 5000, skill = "boost", clan = "Stormfang",
    abilities = {
      { type = "ACT", zones = { "RC" }, cost = { soulSelf = true },
        text = "COST [Put this unit into your soul] Your vanguard gets Power +5000 until end of turn.",
        effect = function(ctx) ctx:addPower(ctx:vanguard(), 5000, "turn") end },
    } }),
  F({ id = "SF-008", name = "Stormfang Warlord", grade = 3, power = 11000, skill = "twin", clan = "Stormfang",
    abilities = {
      { type = "CONT", zones = { "VC", "RC" }, self = { power = 3000 },
        text = "Limit Break 4: During your turn, this unit gets Power +3000.",
        condition = function(ctx) return ctx:myTurn() and ctx:lb(4) end },
    } }),
  F({ id = "SF-009", name = "Stormfang Bolt Hound", grade = 1, power = 8000, shield = 5000, skill = "boost", clan = "Stormfang" }),
  F(L.trigger("crit", { id = "SF-011", name = "Stormfang Critical Hatchling", power = 5000, shield = 10000, triggerPower = 5000, clan = "Stormfang" })),
  F(L.trigger("stand", { id = "SF-012", name = "Stormfang Rally Drake", power = 5000, shield = 10000, triggerPower = 5000, clan = "Stormfang" })),
  F(L.trigger("draw", { id = "SF-013", name = "Stormfang Lore Drake", power = 5000, shield = 5000, triggerPower = 5000, clan = "Stormfang" })),
  F(L.trigger("heal", { id = "SF-014", name = "Stormfang Medic", power = 5000, shield = 10000, triggerPower = 5000, clan = "Stormfang" })),
  -- G units
  F({ id = "SF-G01", name = "Tempest Overlord Dragon", type = "g", grade = 4, power = 15000, skill = "triple", clan = "Stormfang",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
        text = "Generation Break 2: When this unit attacks, COST [Counter-Blast 1], retire up to two of your opponent's rear-guards.",
        condition = function(ctx) return ctx:gb(2) end,
        effect = function(ctx) ctx:retire(ctx:chooseUnits({ who = "opp", where = "RC", min = 0, max = 2 })) end },
    } }),
  F({ id = "SF-G02", name = "Gale Emperor Dragon", type = "g", grade = 4, power = 15000, skill = "triple", clan = "Stormfang",
    abilities = {
      { type = "AUTO", on = "placed", zones = { "VC" },
        text = "When this unit is placed on (VC), draw a card.",
        filter = function(ctx, ev) return ev.by == "stride" end,
        effect = function(ctx) ctx:draw(1) end },
    } }),
  F({ id = "SF-G03", name = "Stormfang Aegis", type = "g", grade = 4, power = 15000, shield = 15000, gguardian = true, clan = "Stormfang",
    gguardCost = { discard = 1 },
    abilities = {
      { type = "AUTO", on = "placed", zones = { "GC" },
        text = "G Guardian. When placed on (GC), if you have a face up G Guardian in your G zone, this unit gets Shield +5000.",
        condition = function(ctx) for _, c in ipairs(ctx.me.gzone) do if c.faceUp and c.def.gguardian then return true end end return false end,
        effect = function(ctx) ctx:addShield(ctx.card, 5000, "battle") end },
    } }),

  ------------------------------------------------------------------ MOONLIT TROUPE (circus)
  F({ id = "MT-001", name = "Moonlit Juggler", grade = 0, power = 5000, shield = 10000, skill = "boost", clan = "Moonlit Troupe",
    abilities = { L.forerunner() } }),
  F({ id = "MT-002", name = "Moonlit Acrobat", grade = 1, power = 7000, shield = 5000, skill = "boost", clan = "Moonlit Troupe",
    abilities = {
      { type = "AUTO", on = "called", zones = { "RC" }, once = true,
        text = "[1/Turn] When this unit is placed on (RC) from hand, Soul-Charge 1.",
        filter = function(ctx, ev) return ev.from == "hand" end,
        effect = function(ctx) ctx:soulCharge(1) end },
    } }),
  F({ id = "MT-003", name = "Moonlit Barrier Clown", grade = 1, power = 6000, shield = 0, skill = "boost", sentinel = true,
    clan = "Moonlit Troupe", abilities = { L.perfectGuard() } }),
  F({ id = "MT-004", name = "Moonlit Ringmaster", grade = 2, power = 9000, shield = 5000, skill = "intercept", clan = "Moonlit Troupe",
    abilities = {
      { type = "ACT", zones = { "RC" }, once = true, cost = { sb = 1 },
        text = "COST [Soul-Blast 1] This unit gets Power +5000 until end of turn.",
        effect = function(ctx) ctx:addPower(ctx.card, 5000, "turn") end },
    } }),
  F({ id = "MT-005", name = "Moonlit Fire Eater", grade = 2, power = 10000, shield = 5000, skill = "intercept", clan = "Moonlit Troupe" }),
  F({ id = "MT-006", name = "Moonlit Star, Selene", grade = 3, power = 11000, skill = "twin", clan = "Moonlit Troupe",
    abilities = {
      { type = "ACT", zones = { "VC" }, once = true, cost = { cb = 1, sb = 1 },
        text = "Limit Break 4: COST [Counter-Blast 1 & Soul-Blast 1] Call up to one unit card from your soul to (RC). All your rear-guards get Power +3000 until end of turn.",
        condition = function(ctx) return ctx:lb(4) end,
        effect = function(ctx)
          ctx:callFrom("soul", nil, 0, 1)
          ctx:addPower(ctx:units("me", "RC"), 3000, "turn")
        end },
    } }),
  F({ id = "MT-007", name = "Moonlit Tightrope Walker", grade = 1, power = 7000, shield = 5000, skill = "boost", clan = "Moonlit Troupe" }),
  F({ id = "MT-008", name = "Moonlit Headliner", grade = 3, power = 11000, skill = "twin", clan = "Moonlit Troupe",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "VC", "RC" }, cost = { sb = 1 },
        text = "When this unit attacks, COST [Soul-Blast 1], this unit gets Power +5000 until end of that battle.",
        effect = function(ctx) ctx:addPower(ctx.card, 5000, "battle") end },
    } }),
  F({ id = "MT-009", name = "Moonlit Knife Thrower", grade = 2, power = 9000, shield = 5000, skill = "intercept", clan = "Moonlit Troupe" }),
  F(L.trigger("crit", { id = "MT-011", name = "Moonlit Critical Bunny", power = 5000, shield = 10000, triggerPower = 5000, clan = "Moonlit Troupe" })),
  F(L.trigger("stand", { id = "MT-012", name = "Moonlit Encore Pup", power = 5000, shield = 10000, triggerPower = 5000, clan = "Moonlit Troupe" })),
  F(L.trigger("draw", { id = "MT-013", name = "Moonlit Fortune Teller", power = 5000, shield = 5000, triggerPower = 5000, clan = "Moonlit Troupe" })),
  F(L.trigger("heal", { id = "MT-014", name = "Moonlit Nurse", power = 5000, shield = 10000, triggerPower = 5000, clan = "Moonlit Troupe" })),
  F({ id = "MT-G01", name = "Grand Finale, Selene Luna", type = "g", grade = 4, power = 15000, skill = "triple", clan = "Moonlit Troupe",
    abilities = {
      { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
        text = "Generation Break 2: When this unit attacks, COST [Counter-Blast 1], call up to two unit cards from your soul to (RC).",
        condition = function(ctx) return ctx:gb(2) end,
        effect = function(ctx) ctx:callFrom("soul", nil, 0, 2) end },
    } }),
  F({ id = "MT-G02", name = "Encore Phantom", type = "g", grade = 4, power = 15000, skill = "triple", clan = "Moonlit Troupe",
    abilities = {
      { type = "CONT", zones = { "VC" }, aura = function(ctx, u)
          if u.owner == ctx.me.idx and u.circle ~= "VC" and ctx:myTurn() then return { power = 5000 } end
        end, text = "During your turn, all of your rear-guards get Power +5000." },
    } }),
  F({ id = "MT-G03", name = "Moonlit Curtain Guard", type = "g", grade = 4, power = 15000, shield = 15000, gguardian = true,
    clan = "Moonlit Troupe", gguardCost = { discard = 1 } }),
}
return cards
