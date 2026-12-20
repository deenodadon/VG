-- Deck lists, a plain-text deck parser and deck construction checks (8.1).
local U = require("engine.util")
local D = {}

local function expand(list)
  local r = {}
  for _, e in ipairs(list) do for _ = 1, e[2] do r[#r + 1] = e[1] end end
  return r
end

D.presets = {
  { key = "flame", name = "Flame Empire (Standard, Force)", format = "standard",
    ride = { "FE-001", "FE-002", "FE-003", "FE-004" },
    main = expand({ { "FE-004", 3 }, { "FE-010", 4 }, { "FE-003", 3 }, { "FE-005", 4 }, { "FE-006", 4 },
      { "FE-002", 3 }, { "FE-007", 4 }, { "FE-008", 4 }, { "FE-009", 4 },
      { "FE-011", 4 }, { "FE-012", 4 }, { "FE-013", 4 }, { "FE-014", 3 }, { "FE-015", 1 }, { "FE-001", 1 } }) },
  { key = "radiant", name = "Radiant Sanctuary (Standard, Protect)", format = "standard",
    ride = { "RS-001", "RS-002", "RS-003", "RS-004" },
    main = expand({ { "RS-004", 3 }, { "RS-009", 4 }, { "RS-003", 3 }, { "RS-005", 4 }, { "RS-010", 4 },
      { "RS-002", 3 }, { "RS-006", 4 }, { "RS-007", 4 }, { "RS-008", 4 },
      { "RS-011", 4 }, { "RS-012", 4 }, { "RS-013", 4 }, { "RS-014", 3 }, { "RS-015", 1 }, { "RS-001", 1 } }) },
  { key = "stormfang", name = "Stormfang (Premium, Stride)", format = "premium",
    main = expand({ { "SF-001", 4 }, { "SF-002", 4 }, { "SF-007", 4 }, { "SF-003", 4 }, { "SF-009", 2 },
      { "SF-004", 4 }, { "SF-005", 4 }, { "SF-006", 4 }, { "SF-008", 4 },
      { "SF-011", 4 }, { "SF-012", 4 }, { "SF-013", 4 }, { "SF-014", 4 } }),
    g = expand({ { "SF-G01", 4 }, { "SF-G02", 4 }, { "SF-G03", 4 } }) },
  { key = "moonlit", name = "Moonlit Troupe (Premium, Stride)", format = "premium",
    main = expand({ { "MT-001", 4 }, { "MT-002", 4 }, { "MT-007", 4 }, { "MT-003", 4 }, { "MT-009", 2 },
      { "MT-004", 4 }, { "MT-005", 4 }, { "MT-006", 4 }, { "MT-008", 4 },
      { "MT-011", 4 }, { "MT-012", 4 }, { "MT-013", 4 }, { "MT-014", 4 } }),
    g = expand({ { "MT-G01", 4 }, { "MT-G02", 4 }, { "MT-G03", 4 } }) },
}

function D.preset(key)
  for _, p in ipairs(D.presets) do if p.key == key then return p end end
end

-- Parse a text list. Sections: "Ride Deck", "Main Deck", "G Deck" lines.
-- Lines: "4 FE-002" or "4x Cinder Drake Scout" (id or exact card name).
function D.parse(text, db)
  local deck = { main = {}, ride = {}, g = {} }
  local section = "main"
  local byName = {}
  for id, d in pairs(db) do byName[d.name:lower()] = id end
  local errs = {}
  for line in (text .. "\n"):gmatch("([^\r\n]*)\r?\n") do
    local l = line:gsub("^%s+", ""):gsub("%s+$", "")
    local low = l:lower()
    if low == "" or low:sub(1, 2) == "--" or low:sub(1, 1) == "#" then
      -- skip
    elseif low:find("^ride") then section = "ride"
    elseif low:find("^main") then section = "main"
    elseif low:find("^g ?deck") or low:find("^g zone") then section = "g"
    else
      local n, rest = l:match("^(%d+)%s*[xX]?%s+(.+)$")
      if not n then n, rest = 1, l end
      local id = db[rest] and rest or byName[rest:lower()]
      if not id then errs[#errs + 1] = "Unknown card: " .. rest
      else for _ = 1, tonumber(n) do table.insert(deck[section], id) end end
    end
  end
  return deck, errs
end

-- Construction checks (8.1.4 - 8.1.7). Returns list of problems.
function D.validate(deck, db, format)
  local errs = {}
  local main, ride, g = deck.main or {}, deck.ride or {}, deck.g or {}
  if #main ~= 50 then errs[#errs + 1] = "Main deck must be exactly 50 cards (has " .. #main .. ")." end
  if format == "standard" and #ride < 4 then errs[#errs + 1] = "Standard needs a ride deck of 4+ cards." end
  if #g > 16 then errs[#errs + 1] = "G deck must be 16 cards or less." end
  local names, trig, heal, over, sent = {}, 0, 0, 0, 0
  local function count(id)
    local d = db[id]
    names[d.name] = (names[d.name] or 0) + 1
    if d.trigger then trig = trig + 1 end
    if d.trigger == "heal" then heal = heal + 1 end
    if d.trigger == "over" then over = over + 1 end
    if d.sentinel then sent = sent + 1 end
    if d.type == "g" then errs[#errs + 1] = d.name .. " is a G unit and belongs in the G deck." end
  end
  for _, id in ipairs(main) do count(id) end
  for _, id in ipairs(ride) do count(id) end
  for n, c in pairs(names) do if c > 4 then errs[#errs + 1] = "More than 4 copies of " .. n .. "." end end
  if trig ~= 16 then errs[#errs + 1] = "Must have exactly 16 triggers (has " .. trig .. ")." end
  if heal > 4 then errs[#errs + 1] = "At most 4 heal triggers." end
  if over > 1 then errs[#errs + 1] = "At most 1 over trigger." end
  if sent > 4 then errs[#errs + 1] = "At most 4 sentinels." end
  local gn = {}
  for _, id in ipairs(g) do
    local d = db[id]
    if d.type ~= "g" then errs[#errs + 1] = d.name .. " is not a G unit." end
    gn[d.name] = (gn[d.name] or 0) + 1
    if gn[d.name] == 5 then errs[#errs + 1] = "More than 4 copies of " .. d.name .. " in G deck." end
  end
  return errs
end

return D
