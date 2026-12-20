-- Core game state: players, zones, card movement, stat calculation, events,
-- decisions and check timing (rules sections 3-5, 11.6, 11.9, 13).
-- Turn structure and battle live in flow.lua; ability helpers in ctx.lua.
local U = require("engine.util")

local G = {}
G.__index = G

G.FRONT = { FL = true, VC = true, FR = true }
G.BACK_OF = { FL = "BL", VC = "BC", FR = "BR" }
G.FRONT_OF = { BL = "FL", BC = "VC", BR = "FR" }
G.BASE_CIRCLES = { "FL", "VC", "FR", "BL", "BC", "BR" }
-- plain names (left/right as seen from the owner's seat) and grid positions
-- (row 1 = front row, nearer the opponent; col 1..3 = left..right; accel
-- circles sit beside the block at col 0 / 4, where they are on the mat)
G.CIRCLE_INFO = {
  FL = { name = "Front row LEFT", row = 1, col = 1 },
  VC = { name = "Vanguard", row = 1, col = 2 },
  FR = { name = "Front row RIGHT", row = 1, col = 3 },
  BL = { name = "Back row LEFT", row = 2, col = 1 },
  BC = { name = "Back row CENTER (behind vanguard)", row = 2, col = 2 },
  BR = { name = "Back row RIGHT", row = 2, col = 3 },
  GC = { name = "Guardian circle", row = 0, col = 2 },
  A1 = { name = "Accel circle 1 (front row, far left)", row = 1, col = 0 },
  A2 = { name = "Accel circle 2 (front row, far right)", row = 1, col = 4 },
  A3 = { name = "Accel circle 3 (counts as front row; far left, lower)", row = 2, col = 0 },
  A4 = { name = "Accel circle 4 (counts as front row; far right, lower)", row = 2, col = 4 },
}
function G.circleName(n)
  local i = G.CIRCLE_INFO[n]
  return i and (i.name .. " (" .. n .. ")") or tostring(n)
end
-- menu items for choosing among `circles`, front row first, left to right.
-- occ(card) gives the text for an occupied circle (default "replace <name>").
function G:circleItems(p, circles, occ)
  local list = {}
  for _, n in ipairs(circles) do list[#list + 1] = n end
  local function key(n) local i = G.CIRCLE_INFO[n] or { row = 9, col = 9 } return i.row * 100 + i.col end
  table.sort(list, function(a, b) return key(a) < key(b) end)
  local items = {}
  for _, n in ipairs(list) do
    local u = p.circles[n]
    local info = G.CIRCLE_INFO[n] or {}
    local what = u and (occ and occ(u) or ("replace " .. u.def.name .. ", " .. self:power(u))) or "empty"
    items[#items + 1] = { label = G.circleName(n) .. " - " .. what, circle = n, row = info.row, col = info.col,
      short = (info.name or n), detail = what }
  end
  return items
end
G.CIRCLE_NAMES = { FL = "front-left RC", VC = "VC", FR = "front-right RC",
  BL = "back-left RC", BC = "back-center RC", BR = "back-right RC", GC = "GC" }

local GameOver = {}
G.GameOver = GameOver

---------------------------------------------------------------------------
-- construction
---------------------------------------------------------------------------
-- opts: { seed, format = "standard"|"premium", db = cardDb,
--         decks = { {main={ids}, ride={ids}, g={ids}, name=}, {...} } }
function G.new(opts)
  local self = setmetatable({}, G)
  self.db = opts.db
  self.format = opts.format or "standard"
  -- optional house rules: backRowSwap = back-row rear-guards may swap sideways
  self.rules = opts.rules or {}
  self.rng = U.rng(opts.seed or 12345)
  self.uid = 0
  self.cards = {}            -- uid -> card
  self.logLines = {}
  self.pending = {}          -- standby automatic abilities
  self.turn = 0
  self.turnPlayer = 1
  self.phase = "setup"
  self.battle = nil
  self.over = false
  self.listeners = opts.listeners or {}
  self.players = {}
  for i = 1, 2 do
    local deck = opts.decks[i]
    local p = {
      idx = i, name = deck.player or ("Player " .. i),
      deck = {}, hand = {}, drop = {}, damage = {}, soul = {}, ridedeck = {},
      gzone = {}, trigger = {}, order = {}, removed = {}, bind = {}, crest = {},
      gc = {}, hearts = {},
      circles = {}, circleList = U.copy(G.BASE_CIRCLES), accelCount = 0,
      markers = {}, giftType = {}, giftClan = nil, flags = {},
      energy = 0, energyMax = 10,
      orderLimit = 1, ordersPlayed = 0, wentFirst = false,
      deckName = deck.name or "Deck",
    }
    self.players[i] = p
    for _, id in ipairs(deck.main or {}) do self:newCard(id, p, "deck") end
    for _, id in ipairs(deck.ride or {}) do self:newCard(id, p, "ridedeck") end
    for _, id in ipairs(deck.g or {}) do self:newCard(id, p, "gzone") end
  end
  return self
end

function G:def(id)
  local d = self.db[id]
  if not d then error("Unknown card id: " .. tostring(id)) end
  return d
end

function G:newCard(id, p, zone, defOverride)
  self.uid = self.uid + 1
  local c = {
    uid = self.uid, id = id, def = defOverride or self:def(id), owner = p.idx,
    zone = zone, faceUp = false, rest = false, mods = {}, flags = {}, used = {},
  }
  self.cards[c.uid] = c
  table.insert(p[zone], c)
  return c
end

function G:opp(p) return self.players[3 - p.idx] end
function G:tp() return self.players[self.turnPlayer] end
function G:ntp() return self.players[3 - self.turnPlayer] end
function G:owner(c) return self.players[c.owner] end

---------------------------------------------------------------------------
-- listeners / log / decisions
---------------------------------------------------------------------------
function G:log(msg)
  self.logLines[#self.logLines + 1] = msg
  if #self.logLines > 200 then table.remove(self.logLines, 1) end
  if self.listeners.log then self.listeners.log(msg) end
end

function G:cardName(c)
  if not c then return "?" end
  return c.def.name
end

-- Every player decision goes through here: the coroutine yields a request and
-- is resumed with an answer {i1, i2, ...} (indices into options), optionally
-- with answer.circle for drag-and-drop placements.
function G:ask(req)
  req.options = req.options or {}
  req.min = req.min or 1
  req.max = req.max or 1
  if req.max > #req.options then req.max = #req.options end
  if req.min > req.max then req.min = req.max end
  while true do
    local ans = coroutine.yield(req)
    if type(ans) == "table" and ans.refresh and req.kind == "action" then return nil end
    if type(ans) == "table" then
      local ok, seen = true, {}
      if #ans < req.min or #ans > req.max then ok = false end
      for _, i in ipairs(ans) do
        if type(i) ~= "number" or not req.options[i] or seen[i] then ok = false end
        seen[i] = true
      end
      if ok then return ans end
    end
    req.error = "Invalid choice - try again."
  end
end

-- Choose cards/objects. items: list of cards or {label=..} tables.
function G:choose(p, prompt, items, min, max, extra)
  min = min or 1
  max = max or min
  if max > #items then max = #items end
  if min > max then min = max end
  if #items == 0 or max == 0 then return {} end
  extra = extra or {}
  local opts = {}
  for i, it in ipairs(items) do
    if it.uid then
      opts[i] = { label = self:describe(it), card = it }
    else
      opts[i] = it
    end
  end
  -- forced choice with nothing to decide
  if min == #items and max == #items and not extra.confirm then return U.copy(items) end
  local ans = self:ask({ kind = "select", player = p.idx, prompt = prompt, options = opts,
    min = min, max = max, private = extra.private })
  local r = {}
  for _, i in ipairs(ans) do r[#r + 1] = items[i] end
  return r
end

function G:chooseOne(p, prompt, items, optional)
  local r = self:choose(p, prompt, items, optional and 0 or 1, 1)
  return r[1]
end

function G:yesno(p, prompt, source)
  local ans = self:ask({ kind = "yesno", player = p.idx, prompt = prompt, source = source,
    options = { { label = "Yes" }, { label = "No" } }, min = 1, max = 1 })
  return ans[1] == 1
end

function G:pause(t, msg)
  coroutine.yield({ kind = "wait", time = t or 0.6, prompt = msg })
end

function G:describe(c)
  local d = c.def
  local s = d.name
  if c.zone == "field" or c.zone == "hand" then
    s = s .. " (G" .. tostring(d.grade or 0)
    if self:isUnitCard(c) then
      if c.zone == "field" then s = s .. ", " .. self:power(c)
      else s = s .. ", " .. (d.power or 0) end
    end
    s = s .. ")"
  end
  if c.zone == "field" and c.circle then s = s .. " [" .. G.circleName(c.circle) .. "]" end
  return s
end

---------------------------------------------------------------------------
-- zones and movement
---------------------------------------------------------------------------
function G:zoneTag(c)
  if c.zone == "field" then
    if c.heart then return "heart" end
    if c.circle == "VC" then return "VC" end
    if c.circle == "GC" then return "GC" end
    return "RC"
  end
  return c.zone
end

function G:isUnitCard(c)
  local t = c.def.type or "unit"
  return t == "unit" or t == "g" or c.def.pseudo == "protect"
end

function G:isOrder(c) return c.def.type == "order" end

local HIDDEN = { deck = true, ridedeck = false, gzone = false }

function G:detach(c)
  local p = self.players[c.owner]
  if c.zone == "field" then
    if c.heart then
      U.removeValue(p.hearts, c)
      c.heart = nil
    elseif c.circle == "GC" then
      U.removeValue(p.gc, c)
    elseif p.circles[c.circle] == c then
      p.circles[c.circle] = nil
    end
  elseif c.zone and p[c.zone] then
    U.removeValue(p[c.zone], c)
  end
end

-- Move a card. opts: circle, faceUp, bottom, rest, keep (keep modifiers)
function G:move(c, zone, opts)
  opts = opts or {}
  local p = self.players[c.owner]
  local wasField = c.zone == "field"
  local fromTag = self:zoneTag(c)
  -- pseudo-cards are erased outside their effective zones (15.3.4)
  if c.def.pseudo and not (zone == "hand" or (zone == "field" and opts.circle == "GC")) then
    self:detach(c)
    c.zone = "erased"
    self.cards[c.uid] = nil
    self:changed()
    return
  end
  -- stride: a G unit leaving the VC frees its hearts (6.5.4)
  if wasField and c.circle == "VC" and not c.heart and #p.hearts > 0 and zone ~= "field" then
    self:detach(c)
    self:placeHeartAsVanguard(p)
  else
    self:detach(c)
  end
  -- G units never go anywhere but the G zone (4.4.2)
  if c.def.type == "g" and zone ~= "field" and zone ~= "gzone" then
    zone = "gzone"
    opts.faceUp = true
  end
  c.zone = zone
  if zone == "field" then
    c.circle = opts.circle
    if opts.circle == "GC" then
      table.insert(p.gc, c)
    else
      p.circles[opts.circle] = c
    end
    c.faceUp = true
    c.rest = opts.rest or false
  else
    c.circle = nil
    c.rest = false
    if opts.bottom then table.insert(p[zone], 1, c) else table.insert(p[zone], c) end
    if opts.faceUp ~= nil then c.faceUp = opts.faceUp
    else c.faceUp = not HIDDEN[zone] end
  end
  if not (wasField and zone == "field" and opts.keep ~= false) then
    c.mods = {}
    c.flags = {}
  end
  c.lastMove = { from = fromTag, to = self:zoneTag(c) }
  if zone == "field" and c.def.unscripted and not wasField then
    local notes = c.def.textReport and c.def.textReport.notes or {}
    if #notes > 0 then
      self:log("  (" .. c.def.name .. ": not fully automated - " .. table.concat(notes, "; ") .. ". Use the Manual panel for that part.)")
    else
      self:log("  (" .. c.def.name .. "'s effect is not scripted yet - apply it with the Manual panel)")
    end
  end
  self:changed()
end

function G:placeHeartAsVanguard(p)
  -- The heart becomes the vanguard again (end phase / G unit leaving).
  local h = table.remove(p.hearts)
  while h do
    h.heart = nil
    if not p.circles.VC then
      p.circles.VC = h
      h.zone, h.circle = "field", "VC"
    else
      self:move(h, "soul")
    end
    h = table.remove(p.hearts)
  end
end

function G:changed()
  if self.listeners.changed then self.listeners.changed() end
end

function G:shuffle(p)
  self.rng:shuffle(p.deck)
  self:log(p.name .. " shuffles their deck.")
end

function G:top(p) return p.deck[#p.deck] end

function G:draw(p, n)
  n = n or 1
  local drawn = {}
  for _ = 1, n do
    local c = self:top(p)
    if not c then break end
    self:move(c, "hand")
    drawn[#drawn + 1] = c
  end
  if #drawn > 0 then
    self:log(p.name .. " draws " .. #drawn .. " card" .. (#drawn > 1 and "s" or "") .. ".")
  end
  for _, c in ipairs(drawn) do self:emit("draw", { player = p.idx, card = c, selfless = true }) end
  return drawn
end

function G:vanguard(p) return p.circles.VC end

function G:rearguards(p, filter)
  local r = {}
  for _, name in ipairs(p.circleList) do
    local u = p.circles[name]
    if u and name ~= "VC" and (not filter or filter(u)) then r[#r + 1] = u end
  end
  return r
end

function G:units(p, filter)
  local r = {}
  for _, name in ipairs(p.circleList) do
    local u = p.circles[name]
    if u and (not filter or filter(u)) then r[#r + 1] = u end
  end
  return r
end

function G:isFront(p, circle)
  if G.FRONT[circle] then return true end
  return circle and circle:sub(1, 1) == "A" -- accel circles are front row
end

function G:frontUnits(p)
  return self:units(p, function(u) return self:isFront(p, u.circle) end)
end

function G:backCircleOf(circle) return G.BACK_OF[circle] end

function G:rcCircles(p, filter)
  local r = {}
  for _, name in ipairs(p.circleList) do
    if name ~= "VC" and (not filter or filter(name)) then r[#r + 1] = name end
  end
  return r
end

function G:gradeOf(c)
  if not c then return -1 end
  local g = c.def.grade or 0
  for _, m in ipairs(c.mods) do if m.grade then g = g + m.grade end end
  return g
end

---------------------------------------------------------------------------
-- stats (power / shield / critical / drive), CONT abilities and markers
---------------------------------------------------------------------------
function G:eachContAbility(fn)
  for _, p in ipairs(self.players) do
    local sources = {}
    for _, u in ipairs(self:units(p)) do sources[#sources + 1] = u end
    for _, u in ipairs(p.gc) do sources[#sources + 1] = u end
    for _, c in ipairs(p.order) do sources[#sources + 1] = c end
    for _, c in ipairs(p.crest) do sources[#sources + 1] = c end
    for _, c in ipairs(p.soul) do sources[#sources + 1] = c end
    for _, c in ipairs(p.drop) do sources[#sources + 1] = c end
    for _, c in ipairs(p.hand) do sources[#sources + 1] = c end
    for _, src in ipairs(sources) do
      for _, ab in ipairs(src.def.abilities or {}) do
        if ab.type == "CONT" and self:abilityZoneOk(src, ab) then fn(src, ab) end
      end
    end
  end
end

function G:abilityZoneOk(c, ab)
  local tag = self:zoneTag(c)
  local zones = ab.zones or { "VC", "RC" }
  for _, z in ipairs(zones) do
    if z == tag then return true end
    if z == "field" and (tag == "VC" or tag == "RC") then return true end
  end
  return false
end

local function addStat(total, mods, key)
  if mods and mods[key] then return total + mods[key] end
  return total
end

-- collect continuous modifiers that apply to unit u
function G:contMods(u, key)
  if self._inCont then return 0 end -- guard against recursive CONT evaluation
  self._inCont = true
  local Ctx = require("engine.ctx")
  local total = 0
  self:eachContAbility(function(src, ab)
    local ctx = Ctx.new(self, src, ab, nil)
    if ab.condition and not ab.condition(ctx) then return end
    if ab.self and src == u then total = addStat(total, ab.self, key) end
    if ab.aura then
      local m = ab.aura(ctx, u)
      if m then total = addStat(total, m, key) end
    end
  end)
  self._inCont = false
  return total
end

function G:contFlag(u, flag)
  if self._inCont then return false end
  self._inCont = true
  local Ctx = require("engine.ctx")
  local found = false
  self:eachContAbility(function(src, ab)
    if found then return end
    local ctx = Ctx.new(self, src, ab, nil)
    if ab.condition and not ab.condition(ctx) then return end
    if ab.self and src == u and ab.self[flag] then found = true end
    if ab.aura then
      local m = ab.aura(ctx, u)
      if m and m[flag] then found = true end
    end
  end)
  self._inCont = false
  return found
end

function G:hasFlag(u, flag)
  for _, m in ipairs(u.mods) do if m[flag] then return true end end
  if u.flags[flag] then return true end
  return self:contFlag(u, flag)
end

function G:markerPower(u)
  local p = self.players[u.owner]
  local list = p.markers[u.circle]
  if not list or self.turnPlayer ~= p.idx then return 0 end
  local n = 0
  for _, m in ipairs(list) do
    if m.clan == "force" and m.t == 1 then n = n + 10000 end
    if m.clan == "accel" and m.t == 1 then n = n + 10000 end
    if m.clan == "accel" and m.t == 2 then n = n + 5000 end
  end
  return n
end

function G:basePower(u)
  local pw = u.def.power or 0
  if u.zone == "field" and u.circle == "VC" and u.def.type == "g" then
    local p = self.players[u.owner]
    local h = p.hearts[1]
    if h then pw = pw + (h.def.power or 0) end
  end
  return pw
end

function G:power(u, noBoost)
  local pw = self:basePower(u)
  for _, m in ipairs(u.mods) do pw = addStat(pw, m, "power") end
  if u.zone == "field" then
    pw = pw + self:markerPower(u) + self:contMods(u, "power")
    local p = self.players[u.owner]
    if p.flags.personaRide and self.turnPlayer == p.idx and self:isFront(p, u.circle) then pw = pw + 10000 end
    local b = self.battle
    if not noBoost and b and b.attacker == u and b.booster and b.booster.zone == "field" then
      pw = pw + self:power(b.booster, true)
    end
  end
  if pw < 0 then pw = 0 end
  return pw
end

function G:shield(u)
  local s = u.def.shield or 0
  for _, m in ipairs(u.mods) do s = addStat(s, m, "shield") end
  if u.zone == "field" then s = s + self:contMods(u, "shield") end
  if s < 0 then s = 0 end
  return s
end

function G:critical(u)
  local c = u.def.critical or 1
  local p = self.players[u.owner]
  if u.zone == "field" then
    for _, m in ipairs(p.markers[u.circle] or {}) do
      if m.clan == "force" and m.t == 2 then c = 2 end -- original critical becomes 2
    end
  end
  for _, m in ipairs(u.mods) do c = addStat(c, m, "critical") end
  if u.zone == "field" then c = c + self:contMods(u, "critical") end
  return c
end

function G:drive(u)
  local d = 1
  local sk = u.def.skill
  if sk == "twin" then d = 2 elseif sk == "triple" then d = 3 end
  for _, m in ipairs(u.mods) do d = addStat(d, m, "drive") end
  d = d + self:contMods(u, "drive")
  return d
end

function G:hasSkill(u, skill)
  if u.def.skill == skill then return true end
  if skill == "boost" and u.def.skill == nil and (u.def.grade or 0) <= 1 and not u.def.noBoost and self.format == "standard" then
    return false
  end
  return self:hasFlag(u, skill)
end

-- modifiers with durations
function G:addMod(u, mod)
  mod.dur = mod.dur or "turn"
  table.insert(u.mods, mod)
  self:changed()
end

function G:expire(dur)
  for _, c in pairs(self.cards) do
    if #c.mods > 0 then
      local keep = {}
      for _, m in ipairs(c.mods) do
        if m.dur == "nextturn" and dur == "turn" then m.dur = "turn" keep[#keep + 1] = m
        elseif m.dur ~= dur then keep[#keep + 1] = m end
      end
      c.mods = keep
    end
    if dur == "turn" then
      c.used = {}
    end
  end
  for _, p in ipairs(self.players) do
    if dur == "turn" then p.flags = {} end
  end
end

function G:gbCount(p)
  local n = 0
  for _, c in ipairs(p.gzone) do if c.faceUp then n = n + 1 end end
  local v = p.circles.VC
  if v and v.def.type == "g" then n = n + 1 end
  return n
end

---------------------------------------------------------------------------
-- events and automatic abilities (11.9)
---------------------------------------------------------------------------
local SCAN_ZONES = { "hand", "soul", "drop", "damage", "gzone", "order", "crest", "trigger", "bind" }

function G:scanCards(p)
  local r = {}
  for _, u in ipairs(self:units(p)) do r[#r + 1] = u end
  for _, u in ipairs(p.gc) do r[#r + 1] = u end
  for _, z in ipairs(SCAN_ZONES) do
    for _, c in ipairs(p[z]) do r[#r + 1] = c end
  end
  return r
end

function G:emit(name, ev)
  ev = ev or {}
  ev.name = name
  ev.turn = self.turn
  local Ctx = require("engine.ctx")
  for _, p in ipairs(self.players) do
    for _, c in ipairs(self:scanCards(p)) do
      for ai, ab in ipairs(c.def.abilities or {}) do
        if ab.type == "AUTO" and ab.on == name then
          local zoneOk = self:abilityZoneOk(c, ab)
          if name == "rode_upon" and ev.card == c then zoneOk = true end
          local selfOk = true
          if ab.any ~= true and ev.card and not ev.selfless then selfOk = (ev.card == c) end
          if zoneOk and selfOk then
            local ctx = Ctx.new(self, c, ab, ev)
            local ok = true
            if ab.filter and not ab.filter(ctx, ev) then ok = false end
            if ok and ab.condition and not ab.condition(ctx) then ok = false end
            if ok and ab.once and c.used[ai] then ok = false end
            if ok then
              self.pending[#self.pending + 1] = { card = c, ab = ab, ai = ai, ev = ev, player = c.owner }
            end
          end
        end
      end
    end
  end
  if self.listeners.event then self.listeners.event(name, ev) end
end

function G:pendingFor(pidx)
  return U.filter(self.pending, function(x) return x.player == pidx end)
end

function G:abilityLabel(c, ab)
  local t = ab.text or ab.name or (ab.type .. " ability")
  return c.def.name .. ": " .. t
end

function G:resolvePending(entry)
  U.removeValue(self.pending, entry)
  local c, ab = entry.card, entry.ab
  local Ctx = require("engine.ctx")
  local ctx = Ctx.new(self, c, ab, entry.ev)
  -- 1/turn is checked again on resolution (a second copy may have triggered)
  if ab.once and c.used[entry.ai] then return end
  local p = self.players[entry.player]
  if ab.cost or ab.optional then
    if ab.cost and not ctx:canPay(ab.cost) then
      return
    end
    local q = "Use " .. c.def.name .. "'s ability?"
    if ab.cost then q = q .. " Cost: " .. ctx:costText(ab.cost) end
    if not self:yesno(p, q .. "\n" .. (ab.text or ""), c) then return end
    if ab.once then c.used[entry.ai] = true end
    if ab.cost then ctx:pay(ab.cost) end
  elseif ab.once then
    c.used[entry.ai] = true
  end
  self:log("[AUTO] " .. self:abilityLabel(c, ab))
  if self.listeners.ability then self.listeners.ability(c, ab) end
  ab.effect(ctx)
end

-- Resolve rule actions and standby abilities until none remain (11.6.1).
function G:checkTiming()
  local guard = 0
  while true do
    guard = guard + 1
    if guard > 500 then error("check timing loop") end
    if self:ruleActions() then
      -- loop again
    else
      local done = false
      for _, pidx in ipairs({ self.turnPlayer, 3 - self.turnPlayer }) do
        if not done then
          local list = self:pendingFor(pidx)
          if #list > 0 then
            local pick = list[1]
            if #list > 1 then
              local opts = {}
              for i, e in ipairs(list) do
                opts[i] = { label = self:abilityLabel(e.card, e.ab), card = e.card }
              end
              local ans = self:ask({ kind = "select", player = pidx,
                prompt = "Choose an automatic ability to resolve", options = opts,
                min = 1, max = 1, standby = true })
              pick = list[ans[1]]
            end
            self:resolvePending(pick)
            done = true
          end
        end
      end
      if not done then return end
    end
  end
end

function G:gameOver(winner, reason)
  self.over = true
  self.winner = winner
  self:log(reason)
  if self.listeners.gameover then self.listeners.gameover(winner, reason) end
  error(GameOver, 0)
end

function G:ruleActions()
  -- 13.2 losing conditions
  local lose = {}
  for _, p in ipairs(self.players) do
    if #p.damage >= 6 then lose[p.idx] = p.name .. " has 6 damage." end
    if #p.deck == 0 then lose[p.idx] = p.name .. " has no cards in their deck." end
    if not p.circles.VC and #p.soul == 0 and #p.hearts == 0 then lose[p.idx] = p.name .. " has no vanguard." end
  end
  if lose[1] and lose[2] then self:gameOver(0, "Both players lose - draw game.") end
  if lose[1] then self:gameOver(2, lose[1] .. " " .. self.players[2].name .. " wins!") end
  if lose[2] then self:gameOver(1, lose[2] .. " " .. self.players[1].name .. " wins!") end
  local acted = false
  for _, p in ipairs(self.players) do
    -- 13.10 illegal trigger
    if not self.inTriggerCheck and #p.trigger > 0 then
      for _, c in ipairs(U.copy(p.trigger)) do self:move(c, "drop") end
      acted = true
    end
    -- 13.4 illegal guardians
    if (not self.battle) and #p.gc > 0 then
      for _, c in ipairs(U.copy(p.gc)) do self:move(c, "drop") end
      acted = true
    end
    -- 13.5 no vanguard: ride from soul
    if not p.circles.VC and #p.hearts == 0 and #p.soul > 0 then
      local c = self:chooseOne(p, "You have no vanguard: choose a card from your soul to ride",
        U.filter(p.soul, function(x) return self:isUnitCard(x) end)) or p.soul[#p.soul]
      self:move(c, "field", { circle = "VC" })
      acted = true
    end
    -- 13.13 excess energy
    if p.energy > p.energyMax then p.energy = p.energyMax end
  end
  return acted
end

return G
