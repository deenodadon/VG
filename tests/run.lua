-- Headless test: bot-vs-bot games for both formats with invariant checks.
-- Usage: lua5.2 tests/run.lua [games] [text]
--   "text": replace every demo card's hand-written abilities with abilities read
--   from its printed text (cards/textparse.lua), the way imported cards work
package.path = "./src/?.lua;./src/?/init.lua;" .. package.path
local U = require("engine.util")
local G = require("engine.game")
require("engine.flow")
local Bot = require("engine.bot")
local D = require("engine.decks")
local DB = require("cards")

local failures = 0
if arg[2] == "text" then
  local TP = require("cards.textparse")
  local n = 0
  for id, d in pairs(DB) do
    if d.abilities and d.text and d.text:find("%[") and id ~= "ENERGY_GENERATOR" and not d.pseudo then
      local abs, r = TP.compile(d.text)
      if r.partial + r.none > 0 then failures = failures + 1 print("TEXT " .. id .. ": " .. table.concat(r.notes, "; ")) end
      d.abilities = abs
      n = n + 1
    end
  end
  print("using text-built abilities for " .. n .. " cards")
end
-- deck validation
for _, p in ipairs(D.presets) do
  local errs = D.validate(p, DB, p.format)
  if #errs > 0 then failures = failures + 1 print("DECK " .. p.key .. ": " .. table.concat(errs, " | ")) end
end

local function totalCards(game, p)
  local n = 0
  for _, z in ipairs({ "deck", "hand", "drop", "damage", "soul", "ridedeck", "gzone", "trigger", "order", "removed", "bind", "gc", "hearts" }) do
    for _, c in ipairs(p[z]) do if not c.def.pseudo then n = n + 1 end end
  end
  for _, name in ipairs(p.circleList) do if p.circles[name] then n = n + 1 end end
  return n
end

local function play(seed, d1, d2, format, verbose)
  local game = G.new({ seed = seed, format = format, db = DB,
    decks = { { main = d1.main, ride = d1.ride, g = d1.g, player = "P1" }, { main = d2.main, ride = d2.ride, g = d2.g, player = "P2" } },
    listeners = { log = verbose and print or nil } })
  local expected = { #d1.main + #(d1.ride or {}) + #(d1.g or {}), #d2.main + #(d2.ride or {}) + #(d2.g or {}) }
  local rng = U.rng(seed * 7 + 1)
  local co = coroutine.create(function() game:run() end)
  local ans
  local steps = 0
  while true do
    local ok, req = coroutine.resume(co, ans)
    if not ok then
      if req == G.GameOver then return game, nil end
      return game, debug.traceback(co, tostring(req))
    end
    steps = steps + 1
    if steps > 20000 then return game, "too many steps (turn " .. game.turn .. ")" end
    if game.turn > 60 then return game, "game too long" end
    for i = 1, 2 do
      local t = totalCards(game, game.players[i])
      if t ~= expected[i] then return game, "card count mismatch p" .. i .. ": " .. t .. " vs " .. expected[i] end
    end
    if req.kind == "wait" then ans = nil else ans = Bot.decide(game, req, rng) end
  end
end

local N = tonumber(arg[1] or "40")
local stats = { standard = { 0, 0, 0 }, premium = { 0, 0, 0 } }
local turns = 0
for i = 1, N do
  local std = (i % 2 == 0)
  local a, b, fmt
  if std then a, b, fmt = D.preset("flame"), D.preset("radiant"), "standard"
  else a, b, fmt = D.preset("stormfang"), D.preset("moonlit"), "premium" end
  local game, err = play(i, a, b, fmt, os.getenv("VERBOSE") == tostring(i))
  if err then
    failures = failures + 1
    print("GAME " .. i .. " (" .. fmt .. ") FAILED: " .. err)
    for j = math.max(1, #game.logLines - 15), #game.logLines do print("   | " .. game.logLines[j]) end
  else
    local s = stats[fmt]
    s[(game.winner or 0) + 1] = s[(game.winner or 0) + 1] + 1
    turns = turns + game.turn
  end
end
print(string.format("standard draws/P1/P2: %d/%d/%d  premium: %d/%d/%d  avg turns %.1f",
  stats.standard[1], stats.standard[2], stats.standard[3], stats.premium[1], stats.premium[2], stats.premium[3], turns / N))
if failures > 0 then print(failures .. " FAILURE(S)") os.exit(1) end
print("ALL OK")
