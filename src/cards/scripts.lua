-- Hand-written effect scripts for IMPORTED cards, keyed by card number.
-- The importer regenerates cards/imported.lua (stats, text, image) but never
-- touches this file, so scripts survive re-scraping. Each entry is merged into
-- the card definition (usually just `abilities = {...}`).
-- See docs/CARD_SCRIPTING.md for the API.
local L = require("cards.lib")
return {
  -- ["D-SD01/001EN"] = {
  --   abilities = {
  --     { type = "AUTO", on = "attack", zones = { "VC" }, cost = { cb = 1 },
  --       text = "When this unit attacks, COST [Counter-Blast 1], ...",
  --       effect = function(ctx) ctx:addPower(ctx.card, 10000, "battle") end },
  --   },
  -- },
}
