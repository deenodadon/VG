-- Rule pseudo-cards: Protect (15.3) and the Energy Generator crest (Standard).
local L = require("cards.lib")
return {
  L.finish({
    id = "PROTECT", name = "Imaginary Gift: Protect", pseudo = "protect", grade = 0, power = 0, shield = 0,
    sentinel = true, image = "protect",
    abilities = { L.perfectGuard() },
  }),
  L.finish({
    id = "ENERGY_GENERATOR", name = "Energy Generator", type = "crest", grade = 0,
    abilities = {
      { type = "AUTO", on = "ride_phase", zones = { "crest" }, any = true,
        text = "At the beginning of your ride phase, Energy-Charge 3 (max 10).",
        filter = function(ctx, ev) return ev.player == ctx.me.idx end,
        effect = function(ctx) ctx:energyCharge(3) end },
      { type = "AUTO", on = "game_start", zones = { "crest" }, any = true,
        text = "At the start of the game, if you went second, Energy-Charge 3.",
        condition = function(ctx) return ctx:wentSecond() end,
        effect = function(ctx) ctx:energyCharge(3) end },
      { type = "ACT", zones = { "crest" }, once = true, cost = { eb = 7 },
        text = "COST [Energy-Blast 7] Draw a card.",
        effect = function(ctx) ctx:draw(1) end },
    },
  }),
}
