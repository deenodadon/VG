-- Report how well the imported cards' printed text is understood.
-- Usage: lua5.2 tools/check_cards.lua [all]
--   default: only cards from src/cards/imported.lua and custom.lua; "all": every card
package.path = "./src/?.lua;./src/?/init.lua;" .. package.path
local TP = require("cards.textparse")
local sources = { require("cards.imported"), require("cards.custom") }
if arg[1] == "all" then
  sources = { require("cards.demo_standard"), require("cards.demo_premium"), require("cards.imported"), require("cards.custom") }
end
local full, partial, none, cards, auto = 0, 0, 0, 0, 0
for _, list in ipairs(sources) do
  for _, d in ipairs(list) do
    if d.text and d.text:find("%S") then
      cards = cards + 1
      local _, r = TP.compile(d.text)
      full, partial, none = full + r.full, partial + r.partial, none + r.none
      if r.partial + r.none == 0 then
        auto = auto + 1
      else
        print(string.format("%-14s %s", d.id, d.name or ""))
        for _, n in ipairs(r.notes) do print("    " .. n) end
      end
    end
  end
end
print(string.format("\n%d cards with text: %d fully automatic. Abilities: %d automatic, %d partly (cost and timing automatic, rest by hand), %d not understood.",
  cards, auto, full, partial, none))
