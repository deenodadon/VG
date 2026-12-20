-- Scenario tests for specific rules. Usage: lua5.2 tests/unit.lua
package.path = "./src/?.lua;./src/?/init.lua;" .. package.path
local U = require("engine.util")
local G = require("engine.game")
require("engine.flow")
local D = require("engine.decks")
local DB = require("cards")

local pass, fail = 0, 0
local function check(name, cond, extra)
  if cond then pass = pass + 1 else fail = fail + 1 print("FAIL: " .. name .. (extra and (" - " .. extra) or "")) end
end

local function newGame(fmt, k1, k2)
  local a, b = D.preset(k1), D.preset(k2)
  return G.new({ seed = 7, format = fmt, db = DB, decks = {
    { main = a.main, ride = a.ride, g = a.g, player = "A" }, { main = b.main, ride = b.ride, g = b.g, player = "B" } } })
end

-- run fn inside a coroutine; answer(req) returns the answer table
local function run(game, fn, answer)
  local co = coroutine.create(fn)
  local ans
  for _ = 1, 2000 do
    local ok, req = coroutine.resume(co, ans)
    if not ok then if req == G.GameOver then return "gameover" end error(debug.traceback(co, tostring(req))) end
    if coroutine.status(co) == "dead" then return "done" end
    if req.kind == "wait" then ans = nil else ans = answer(req) end
  end
  error("did not finish")
end

local function find(list, id) for _, c in ipairs(list) do if c.id == id then return c end end end
local function place(game, p, id, circle)
  local c = find(p.deck, id) or find(p.hand, id) or find(p.ridedeck, id)
  game:move(c, "field", { circle = circle })
  return c
end
local function label(req, s)
  for i, o in ipairs(req.options) do if o.label and o.label:find(s, 1, true) then return { i } end end
  return { 1 }
end

-- 1. persona ride: draw + front row +10000 for the turn
do
  local g = newGame("standard", "flame", "radiant")
  local A = g.players[1]
  g.turnPlayer = 1
  place(g, A, "FE-004", "VC")
  local fl = place(g, A, "FE-005", "FL")
  local second = find(A.deck, "FE-004")
  g:move(second, "hand")
  local hand0 = #A.hand
  A.giftClan = "none" -- isolate persona ride from the Force gift
  run(g, function() g:rideUnit(A, second) g:checkTiming() end, function(req) return { 1 } end)
  check("persona ride draws", #A.hand == hand0, "hand " .. #A.hand)
  check("persona front row +10000", g:power(fl) == 20000, tostring(g:power(fl)))
  check("persona vanguard +10000", g:power(second) == 23000, tostring(g:power(second)))
end

-- 2. accel II: new front circle, draw, +5000 on own turn
do
  local g = newGame("standard", "flame", "radiant")
  local A = g.players[1]
  g.turnPlayer = 1
  local h0 = #A.hand
  run(g, function() g:resolveGift(A, "accel") end, function(req) return label(req, "ACCEL II") end)
  check("accel adds circle", A.circleList[#A.circleList] == "A1")
  check("accel II draws", #A.hand == h0 + 1)
  local u = place(g, A, "FE-005", "A1")
  check("accel II power", g:power(u) == 15000, tostring(g:power(u)))
  g.turnPlayer = 2
  check("accel only on own turn", g:power(u) == 10000)
  check("accel circle is front row", g:isFront(A, "A1"))
end

-- 3. protect I gives a perfect guard card; perfect guard stops a hit
do
  local g = newGame("standard", "flame", "radiant")
  local A, B = g.players[1], g.players[2]
  run(g, function() g:resolveGift(B, "protect") end, function(req) return label(req, "PROTECT I") end)
  local prot = find(B.hand, "PROTECT")
  check("protect card in hand", prot ~= nil)
  g.turnPlayer = 1
  g.turn = 3
  local atk = place(g, A, "FE-004", "VC")
  local vb = place(g, B, "RS-004", "VC")
  for _ = 1, 3 do g:move(B.deck[#B.deck], "hand") end
  atk.mods = { { power = 50000, dur = "turn" } }
  local dmg0 = #B.damage
  run(g, function() g:doBattle(A, atk) end, function(req)
    if req.phase == "guard" then
      if prot.zone == "hand" then return label(req, "Imaginary Gift") end
      return { #req.options }
    end
    if req.kind == "yesno" then return { 1 } end
    return { 1 }
  end)
  check("perfect guard prevents damage", #B.damage == dmg0, "damage " .. #B.damage)
  check("protect erased after battle", prot.zone == "erased")
end

-- 4. heal trigger only heals when damage >= opponent's
do
  local g = newGame("standard", "flame", "radiant")
  local A, B = g.players[1], g.players[2]
  place(g, A, "FE-004", "VC") place(g, B, "RS-004", "VC")
  for _ = 1, 2 do g:move(A.deck[#A.deck], "damage") end
  for _ = 1, 3 do g:move(B.deck[#B.deck], "damage") end
  local heal = find(A.deck, "FE-013")
  run(g, function() g:playTrigger(A, heal, false) end, function() return { 1 } end)
  check("no heal when behind on damage", #A.damage == 2)
  g:move(B.damage[1], "drop") g:move(B.damage[1], "drop")
  run(g, function() g:playTrigger(A, heal, false) end, function() return { 1 } end)
  check("heal when ahead on damage", #A.damage == 1)
end

-- 5. stride: power = G unit + heart; end phase returns it, heart becomes vanguard
do
  local g = newGame("premium", "stormfang", "moonlit")
  local A, B = g.players[1], g.players[2]
  g.turnPlayer = 1
  local vg = place(g, A, "SF-006", "VC")
  place(g, B, "MT-006", "VC")
  for _ = 1, 3 do g:move(find(A.deck, "SF-004") or A.deck[#A.deck], "hand") end
  local opts = g:strideOptions(A)
  check("stride available", #opts > 0)
  local gu = opts[1].card
  run(g, function() g:doStride(A, gu) g:checkTiming() end, function(req) return { 1 } end)
  check("G unit on VC", A.circles.VC == gu)
  check("stride power", g:power(gu) == 15000 + 11000, tostring(g:power(gu)))
  check("heart kept", A.hearts[1] == vg)
  check("GB count", g:gbCount(A) == 1)
  run(g, function() g:endPhase(A) end, function() return { 1 } end)
  check("heart back as vanguard", A.circles.VC == vg)
  check("G unit face up in G zone", gu.zone == "gzone" and gu.faceUp)
  check("GB count after", g:gbCount(A) == 1)
end

-- 6. G guardian
do
  local g = newGame("premium", "stormfang", "moonlit")
  local A, B = g.players[1], g.players[2]
  g.turnPlayer = 1 g.turn = 5
  local atk = place(g, A, "SF-006", "VC")
  place(g, B, "MT-006", "VC")
  g:move(B.deck[#B.deck], "hand") g:move(B.deck[#B.deck], "hand")
  local used = false
  run(g, function() g:doBattle(A, atk) end, function(req)
    if req.phase == "guard" then
      if not used then
        for i, o in ipairs(req.options) do if o.kind == "gguard" then used = true return { i } end end
      end
      return { #req.options }
    end
    return { 1 }
  end)
  check("G guardian offered and used", used)
  local up = U.count(B.gzone, function(c) return c.faceUp and c.def.gguardian end)
  check("G guardian back face up", up == 1)
  check("no damage through G guardian", #B.damage == 0)
end

-- 7. ACT availability list (what the UI highlights)
do
  local g = newGame("standard", "flame", "radiant")
  local A = g.players[1]
  g.turnPlayer = 1
  place(g, A, "FE-004", "VC")
  local pk = place(g, A, "FE-006", "FL")
  local B = g.players[2]
  place(g, B, "RS-004", "VC")
  local acts = g:actAbilities(A, "main")
  check("no ACT without targets/cost", #acts == 0)
  place(g, B, "RS-002", "FL")
  g:move(A.deck[#A.deck], "damage")
  acts = g:actAbilities(A, "main")
  check("Pyre Knight ACT available", #acts == 1 and acts[1].card == pk)
  A.energy = 7
  acts = g:actAbilities(A, "main")
  check("energy draw needs crest", #acts == 1)
end

-- 8. deck parser
do
  local deck, errs = D.parse("Ride Deck\n1 FE-001\n1 Cinder Drake Scout\nMain Deck\n4x Flame Critical Imp\n2 nonsense card", DB)
  check("parser ride", #deck.ride == 2)
  check("parser main", #deck.main == 4)
  check("parser errors", #errs == 1)
end

print(pass .. " passed, " .. fail .. " failed")
if fail > 0 then os.exit(1) end
