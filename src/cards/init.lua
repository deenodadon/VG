-- Card database: every card file is merged here by id, then hand-written
-- scripts (cards/scripts.lua) and pattern-based auto scripts are applied.
local L = require("cards.lib")
local DB = {}
local files = { "cards.core", "cards.demo_standard", "cards.demo_premium", "cards.imported", "cards.custom" }
for _, f in ipairs(files) do
  for _, d in ipairs(require(f)) do
    if DB[d.id] then error("duplicate card id " .. d.id) end
    DB[d.id] = d
  end
end

local scripts = require("cards.scripts")
for id, over in pairs(scripts) do
  local d = DB[id]
  if d then
    for k, v in pairs(over) do d[k] = v end
    d.scripted = true
    d.unscripted = nil
  end
end

-- Cards with printed text but no hand-written abilities (imported cards):
-- read the text and build the abilities from it (cards/textparse.lua).
local TP = require("cards.textparse")
for _, d in pairs(DB) do
  if not d.scripted and not d.abilities and d.text and d.text:find("%S") then
    local abs, report = TP.compile(d.text)
    if #abs > 0 then
      d.abilities = abs
      d.auto = nil
    end
    d.textReport = report
    -- anything not fully automated is announced when the card hits the field
    d.unscripted = (report.partial + report.none) > 0 or nil
  end
end

-- `auto` = list of library ability names detected by the importer from the card text
for _, d in pairs(DB) do
  if d.auto and not d.scripted then
    d.abilities = d.abilities or {}
    for _, name in ipairs(d.auto) do
      if L[name] then d.abilities[#d.abilities + 1] = L[name]() end
    end
  end
end
return DB
