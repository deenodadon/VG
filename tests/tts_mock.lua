-- Runs build/Global.lua against a mock of the Tabletop Simulator API and plays
-- games through the UI callbacks (uiOption/uiConfirm/onObjectDrop).
-- Usage: lua5.2 tests/tts_mock.lua [games]
local waits, xmlDumps, objects = {}, 0, {}
local lastXml = ""
local function vec(t) return { x = t[1] or t.x, y = t[2] or t.y, z = t[3] or t.z } end
local nextGuid = 0
local function mkObj(kind, data, pos)
  nextGuid = nextGuid + 1
  local o = { kind = kind, gm = data and data.GMNotes or "", pos = vec(pos or { 0, 0, 0 }), destroyed = false, buttons = 0 }
  o.getGMNotes = function() return o.gm end
  o.setGMNotes = function(s) o.gm = s end
  -- like TTS: a card sitting in a hand zone is pulled back by the hand when
  -- moved smoothly; only an instant move (or a new object) gets it out
  o.setPositionSmooth = function(p)
    local v = vec(p)
    if o.inHandZone and math.abs(v.z) < 15 then smoothFromHand = (smoothFromHand or 0) + 1 return end
    o.pos = v
    o.inHandZone = math.abs(v.z) >= 15
  end
  o.setPosition = function(p) o.pos = vec(p) o.inHandZone = math.abs(o.pos.z) >= 15 end
  o.getPosition = function() return o.pos end
  o.setRotationSmooth = function() end
  o.setLock = function() end
  o.setName = function() end
  o.setDescription = function() end
  o.highlightOn = function(c) o.hl = c end
  o.highlightOff = function() o.hl = nil end
  o.clearButtons = function() o.buttons = 0 o.btns = {} end
  o.btns = {}
  o.createButton = function(b) assert(_G[b.click_function], "missing click fn " .. b.click_function) o.buttons = o.buttons + 1 o.btns[#o.btns + 1] = b end
  o.destruct = function() o.destroyed = true end
  o.isDestroyed = function() return o.destroyed end
  o.loading_custom = false
  o.scale = { x = 1, y = 1, z = 1 }
  o.getScale = function() return o.scale end
  o.setScale = function(v) o.scale = vec(v) end
  o.getBounds = function() return { center = o.pos, size = { x = 2 * o.scale.x, y = 0.1, z = 1.3 * o.scale.z } } end
  o.getBoundsNormalized = function() return { center = o.pos, size = { x = 2.0 * o.scale.x, y = 0.02, z = 2.8 * o.scale.z } } end
  o.rot = { x = 0, y = 0, z = 0 }
  o.getRotation = function() return o.rot end
  o.setRotation = function(r) o.rot = vec(r) end
  o.TextTool = { setValue = function() end, setFontSize = function() end }
  objects[#objects + 1] = o
  return o
end
spawnObjectData = function(t) assert((t.data.CustomDeck and t.data.CustomDeck["1"].FaceURL) or t.data.CustomImage.ImageURL) return mkObj("card", t.data, t.position) end
spawnObject = function(t) return mkObj(t.type, nil, t.position) end
getAllObjects = function() local r = {} for _, o in ipairs(objects) do if not o.destroyed then r[#r + 1] = o end end return r end
Player = { White = { seated = true, steam_name = "Alice", getHandTransform = function() return { position = { x = 0, y = 3, z = -17 } } end },
  Red = { seated = true, steam_name = "Bob", getHandTransform = function() return { position = { x = 0, y = 3, z = 17 } } end } }
uiAttrs, uiAssets = {}, {}
UI = { setXml = function(x) lastXml = x xmlDumps = xmlDumps + 1 end,
  setAttribute = function(id, k, v) uiAttrs[id .. "." .. k] = v end,
  setValue = function(id, v) uiAttrs[id .. ".value"] = v end,
  setCustomAssets = function(list) uiAssets = list end }
Wait = { time = function(fn) waits[#waits + 1] = fn end, frames = function(fn) waits[#waits + 1] = fn end,
  condition = function(fn, cond) waits[#waits + 1] = function() assert(cond() ~= nil) fn() end end }
ringCalls = 0
Global = { setVectorLines = function(l) if #l > 0 then ringCalls = ringCalls + 1 end end }
Physics = { cast = function() return {} end }
JSON = { encode = function(t) SAVED_T = t return "saved" end, decode = function(s) return SAVED_T end }
printToAll = function() end
broadcastToAll = function(m) end
broadcastToColor = function() end

printed = ""
local function capture(m) printed = printed .. tostring(m) .. "\n" end
printToAll = capture
dofile("build/Global.lua")
printToAll = capture
SAVED_T = { mat = { "https://example.com/m1.png", "" }, text = { "", "" }, deck = { "flame", "radiant" }, format = "standard" }
onLoad("saved")
assert(matURL(1) == "https://example.com/m1.png" and matURL(2):find("mat_player"), "saved mat URLs not restored")
assert(onSave() == "saved")
uiMat2({ color = "Red" }, "https://example.com/m2.png")
assert(matURL(2) == "https://example.com/m2.png")
while #waits > 0 do local w = table.remove(waits, 1) w() end
assert(CARD_Y, "mat did not fit")
local function matYaws()
  local ms = {}
  for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm == "vg:mat" then ms[#ms + 1] = ob end end
  assert(#ms == 2, "expected two mats")
  table.sort(ms, function(a, b) return a.pos.z < b.pos.z end) -- White's side (negative z) first
  return ms[1].rot.y, ms[2].rot.y
end
-- each mat must face its player: White's at 180 degrees, like White's cards
local y1, y2 = matYaws()
assert(y1 == 180 and y2 == 0, "default mat rotation " .. y1 .. "/" .. y2)
uiFlipMat()
while #waits > 0 do local w = table.remove(waits, 1) w() end
y1, y2 = matYaws()
assert(y1 == 0 and y2 == 180, "rotate button")
uiFlipMat()
uiFixBoard({ color = "White" })
while #waits > 0 do local w = table.remove(waits, 1) w() end

do -- Card Info text highlighting keeps every word exactly once
  local t = richCardText("[AUTO](VC):When this unit attacks, COST [Counter Blast (1)], this unit gets [Power]+10000 until end of that battle.")
  local plain = t:gsub("<[^>]*>", "")
  assert(plain == "[AUTO](VC): When this unit attacks, COST [Counter Blast (1)], this unit gets [Power]+10000 until end of that battle.", plain)
  assert(t:find("<color=#ffe066>When this unit attacks,</color>", 1, true), "timing not highlighted")
end

-- validate XML of the current UI with python (balanced tags)
local function xmlOk()
  local f = io.open("/tmp/claude-0/s/156477240872/scratchpad/ui.xml", "w")
  f:write("<root>" .. lastXml .. "</root>") f:close()
  return os.execute("python3 -c \"import xml.dom.minidom,sys; xml.dom.minidom.parse('/tmp/claude-0/s/156477240872/scratchpad/ui.xml')\" 2>/dev/null")
end
assert(xmlOk(), "lobby XML invalid")

local Bot = require("engine.bot")
local U = require("engine.util")
local N = tonumber(arg[1] or "4")
local rng = U.rng(99)
local seen = {}
for gi = 1, N do
  uiFormat({ color = "White" }, gi % 2 == 0 and "standard" or "premium")
  local mode = ({ "pvp", "bot", "solo" })[gi % 3 + 1]
  uiMode({ color = "White" }, mode)
  assert(lobbyMode() == mode)
  startGame()
  while #waits > 0 do local w = table.remove(waits, 1) w() end
  if gi == 1 then
    local a, b = matYaws()
    assert(a == 180 and b == 0, "mat rotation in game " .. a .. "/" .. b)
    assert(math.abs(CARD_W - 2.0) < 0.001, "card width not measured from unrotated bounds: " .. CARD_W)
    -- a card that fails to move once: the rest still sync and the board rebuilds itself
    local victim
    for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm:match("^vg:%d+$") then victim = ob break end end
    local origMove = victim.setPositionSmooth
    victim.setPositionSmooth = function() victim.setPositionSmooth = origMove error("simulated TTS failure") end
    fitMats() -- refitting the mats places every card again
    while #waits > 0 do local w = table.remove(waits, 1) w() end
    assert(printed:find("simulated TTS failure", 1, true), "sync error not reported")
    assert(printed:find("Rebuilding the board automatically", 1, true), "board did not rebuild itself")
    assert(victim.destroyed, "failed card was not respawned")
  end
  local steps, dropTried = 0, 0
  -- access engine state through the upvalue-free path: the driver exposes game via debug
  while true do
    while #waits > 0 do local w = table.remove(waits, 1) w() end
    local g, r, seq
    for i = 1, 50 do
      local n, v = debug.getupvalue(advance, i)
      if not n then break end
      if n == "game" then g = v elseif n == "req" then r = v elseif n == "reqSeq" then seq = v end
    end
    if not r then break end
    -- a click on an out-of-date menu, or during a pause, must do nothing
    if r.kind ~= "wait" and seq > 1 then
      uiOption({ color = SEATS[r.player] }, (seq - 1) .. "_1")
      uiConfirm({ color = SEATS[r.player] }, tostring(seq - 1))
      uiNone({ color = SEATS[r.player] }, tostring(seq - 1))
      local now
      for i = 1, 50 do local n, v = debug.getupvalue(advance, i) if not n then break end if n == "reqSeq" then now = v end end
      assert(now == seq, "stale click changed the game")
    end
    if r.kind == "wait" then
      uiOption({ color = "White" }, seq .. "_1")
      uiConfirm({ color = "White" }, tostring(seq))
      uiNone({ color = "White" }, tostring(seq))
      local now
      for i = 1, 50 do local n, v = debug.getupvalue(advance, i) if not n then break end if n == "reqSeq" then now = v end end
      assert(now == seq, "click during a pause changed the game")
    end
    steps = steps + 1
    -- Card Info panel: hover a unit on the field, and a card in the opponent's hand
    if steps % 15 == 0 and r.player then
      local color = SEATS[r.player]
      local me = g.players[r.player]
      local u = me.circles.VC
      local o
      for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm == "vg:" .. u.uid then o = ob end end
      onObjectHover(color, o)
      local want = "card_" .. u.def.id:gsub("[^%w]", "_")
      assert(uiAttrs["ciImg_" .. color .. ".image"] == want, "hover did not show the card picture")
      assert(uiAttrs["ciName_" .. color .. ".value"] == u.def.name, "hover did not show the card name")
      local found = false
      for _, a in ipairs(uiAssets) do if a.name == want then found = true end end
      assert(found, "card picture not registered as a UI asset")
      local body = uiAttrs["ciBody_" .. color .. ".value"] or ""
      assert(body:find("Power", 1, true), "stats missing from card info")
      if u.def.text and u.def.text ~= "" then
        local words = u.def.text:match("(%a%a%a%a+)")
        assert(not words or body:find(words, 1, true), "card text missing from card info: " .. tostring(words))
      end
      if u.def.text and u.def.text:find("%[AUTO%]") then
        assert(uiAttrs["ciBody_" .. color .. ".value"]:find("<color=#ffa040>", 1, true), "ability header not highlighted")
      end
      local opp = g.players[3 - r.player]
      local hc = opp.hand[1]
      if hc and not lobby_solo_mode then
        local ho
        for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm == "vg:" .. hc.uid then ho = ob end end
        if ho then
          onObjectHover(color, ho)
          if not canSeeCard(color, hc) then
            assert(uiAttrs["ciName_" .. color .. ".value"] == "Face-down card", "opponent's hand card was revealed")
          end
        end
      end
      refresh()
      assert(lastXml:find('id="ci_' .. color .. '"', 1, true), "card info panel missing")
      assert(xmlOk(), "card info XML invalid")
      cardInfoChecks = (cardInfoChecks or 0) + 1
    end
    -- every unit on a circle must have its card object sitting on that circle
    for _, p in ipairs(g.players) do
      for _, name in ipairs(p.circleList) do
        local c = p.circles[name]
        if c and not c.heart then
          local o
          for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm == "vg:" .. c.uid then o = ob end end
          assert(o, "no object for " .. c.def.name .. " on " .. name)
          local w = circleWorld(p.idx, name)
          local d = math.sqrt((o.pos.x - w[1]) ^ 2 + (o.pos.z - w[3]) ^ 2)
          assert(d < 0.5, string.format("%s should be on %s but its card is %.1f away (step %d)", c.def.name, name, d, steps))
        end
      end
    end
    if steps == 60 then uiFixBoard({ color = "White" }) while #waits > 0 do local w = table.remove(waits, 1) w() end end
    if steps % 25 == 0 then assert(xmlOk(), "XML invalid at step " .. steps) end
    if r and isCircleChoice(r) then
      gridChecks = (gridChecks or 0) + 1
      assert(lastXml:find("FRONT ROW", 1, true) and lastXml:find("BACK ROW", 1, true), "circle grid missing")
      if gridChecks <= 3 then assert(xmlOk(), "circle grid XML invalid") end
    end
    if steps > 6000 then error("too many steps") end
    local color = SEATS[r.player]
    if steps % 40 == 5 and r.kind == "action" and r.kind ~= "wait" then
      -- exercise the Manual panel mid-decision (forces a menu refresh)
      uiManualToggle({ color = color })
      uiManual({ color = color }, "sc")
      local u = g.players[r.player].circles.VC
      uiManual({ color = color }, "p+_" .. u.uid)
      assert(xmlOk(), "manual panel XML invalid")
      uiManualToggle({ color = color })
      for i = 1, 50 do local n, v = debug.getupvalue(advance, i) if not n then break end if n == "req" then r = v elseif n == "reqSeq" then seq = v end end
      if not r then break end
      color = SEATS[r.player]
    end
    local ans = Bot.decide(g, r, rng)
    seen[r.kind .. ":" .. (r.phase or "")] = true
    local chosen = r.kind == "action" and r.options[ans[1]]
    if chosen and chosen.kind == "act" and chosen.card.zone == "field" then
      -- use the effect the way a player would: the card glows orange with an
      -- EFFECT READY badge; clicking it opens the card menu with ACTIVATE
      local o
      for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm == "vg:" .. chosen.card.uid then o = ob end end
      assert(o, "no object for effect card")
      assert(o.hl and o.hl[1] == 1 and o.hl[2] < 0.6, "effect card is not highlighted orange")
      local badge
      for _, b in ipairs(o.btns) do if b.label == "EFFECT READY" then badge = b end end
      assert(badge, "no EFFECT READY badge")
      _G[badge.click_function](o, color)
      assert(lastXml:find('id="cardMenu"', 1, true) and lastXml:find("ACTIVATE:", 1, true), "card menu did not open")
      assert(xmlOk(), "card menu XML invalid")
      effectMenus = (effectMenus or 0) + 1
      uiCardMenu({ color = color }, seq .. "_" .. ans[1])
    elseif r.kind == "action" and ans.circle and dropTried < 30 then
      -- simulate drag and drop of the hand card onto its circle
      local opt = r.options[ans[1]]
      dropTried = dropTried + 1
      local o
      for _, ob in ipairs(objects) do if not ob.destroyed and ob.gm == "vg:" .. opt.card.uid then o = ob end end
      assert(o, "no object for hand card")
      local pidx = r.player
      local w = circleWorld(pidx, ans.circle)
      local pos = { w[1], w[3] }
      o.pos = { x = pos[1], y = 1, z = pos[2] }
      onObjectDrop(color, o)
    elseif r.kind == "select" and r.max > 1 then
      for _, i in ipairs(ans) do uiOption({ color = color }, seq .. "_" .. i) end
      uiConfirm({ color = color }, tostring(seq))
    elseif r.kind == "select" and #ans == 0 then
      uiNone({ color = color }, tostring(seq))
    elseif r.kind ~= "wait" then
      uiOption({ color = color }, seq .. "_" .. ans[1])
      uiOption({ color = color }, seq .. "_" .. ans[1]) -- double click: the second must be ignored
    end
  end
  local g
  for i = 1, 50 do local n, v = debug.getupvalue(advance, i) if not n then break end if n == "game" then g = v end end
  print("game " .. gi .. ": " .. (g.logLines[#g.logLines] or "?") .. " after " .. steps .. " decisions, turn " .. g.turn)
  assert(g.over, "game did not finish")
end
local ks = {} for k in pairs(seen) do ks[#ks + 1] = k end table.sort(ks)
print("decision kinds exercised: " .. table.concat(ks, " "))
assert((gridChecks or 0) > 0 and ringCalls > 0, "no circle choice was exercised")
print("circle choices shown as a grid: " .. gridChecks .. ", ring updates: " .. ringCalls)
assert((cardInfoChecks or 0) > 0, "card info never checked")
print("card info hover checks: " .. cardInfoChecks)
assert((effectMenus or 0) > 0, "no effect was activated through the card menu")
print("effects activated through the card menu: " .. effectMenus)
print("cards put back by the delayed check: " .. tostring(verifyFixes or 0) .. ", smooth moves out of a hand (TTS would ignore): " .. tostring(smoothFromHand or 0))
print("TTS MOCK OK, " .. xmlDumps .. " UI renders")
