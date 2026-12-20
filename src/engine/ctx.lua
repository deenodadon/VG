-- Ability context: the API card scripts use (see docs/CARD_SCRIPTING.md).
local U = require("engine.util")

local Ctx = {}
Ctx.__index = Ctx

function Ctx.new(game, card, ab, ev)
  local me = game.players[card.owner]
  return setmetatable({ game = game, card = card, ab = ab, ev = ev,
    me = me, opp = game:opp(me) }, Ctx)
end

-- conditions ---------------------------------------------------------------
function Ctx:lb(n) return #self.me.damage >= n end            -- Limit Break
function Ctx:gb(n) return self.game:gbCount(self.me) >= n end  -- Generation Break
function Ctx:myTurn() return self.game.turnPlayer == self.me.idx end
function Ctx:oppTurn() return self.game.turnPlayer ~= self.me.idx end
function Ctx:vanguard(p) return self.game:vanguard(p or self.me) end
function Ctx:vgGrade(p) return self.game:gradeOf(self.game:vanguard(p or self.me)) end
function Ctx:wentSecond() return not self.me.wentFirst end
function Ctx:isVC() return self.card.zone == "field" and self.card.circle == "VC" end
function Ctx:isRC() return self.game:zoneTag(self.card) == "RC" end
function Ctx:attacking() local b = self.game.battle return b and b.attacker == self.card end
function Ctx:boosted() local b = self.game.battle return b and b.attacker == self.card and b.booster ~= nil end
function Ctx:battle() return self.game.battle end
function Ctx:attackingVanguard()
  local b = self.game.battle
  if not b then return false end
  for _, t in ipairs(b.targets) do if t.circle == "VC" then return true end end
  return false
end
function Ctx:nameHas(c, s) return c and c.def.name:find(s, 1, true) ~= nil end
function Ctx:power(u) return self.game:power(u or self.card) end
function Ctx:grade(u) return self.game:gradeOf(u or self.card) end

-- unit queries ---------------------------------------------------------------
-- who: "me" | "opp"; where: "VC" | "RC" | "field" | "front" | "back"
function Ctx:units(who, where, filter)
  local g = self.game
  local p = (who == "opp") and self.opp or self.me
  where = where or "field"
  return g:units(p, function(u)
    if where == "VC" and u.circle ~= "VC" then return false end
    if where == "RC" and u.circle == "VC" then return false end
    if where == "front" and not g:isFront(p, u.circle) then return false end
    if where == "back" and g:isFront(p, u.circle) then return false end
    if filter and not filter(u) then return false end
    return true
  end)
end

function Ctx:choose(list, min, max, prompt, chooser)
  return self.game:choose(chooser or self.me, prompt or "Choose", list, min, max)
end

-- spec: {who, where, min, max, filter, prompt, chooser}
function Ctx:chooseUnits(spec)
  local list = self:units(spec.who, spec.where, spec.filter)
  if spec.resist ~= false and spec.who == "opp" then
    list = U.filter(list, function(u) return not self.game:hasFlag(u, "resist") end)
  end
  local min = spec.min
  if min == nil then min = 1 end
  return self.game:choose(spec.chooser or self.me, spec.prompt or "Choose a unit", list, min, spec.max or min)
end

-- stat changes ---------------------------------------------------------------
local function each(x, fn)
  if x == nil then return end
  if x.uid then fn(x) else for _, u in ipairs(x) do fn(u) end end
end

function Ctx:addPower(units, n, dur)
  each(units, function(u)
    if u.zone == "field" then
      self.game:addMod(u, { power = n, dur = dur or "turn" })
      self.game:log("  " .. u.def.name .. " gets power " .. (n >= 0 and "+" or "") .. n)
    end
  end)
end
function Ctx:addCritical(units, n, dur)
  each(units, function(u)
    if u.zone == "field" then
      self.game:addMod(u, { critical = n, dur = dur or "turn" })
      self.game:log("  " .. u.def.name .. " gets critical +" .. n)
    end
  end)
end
function Ctx:addShield(units, n, dur)
  each(units, function(u)
    if u.zone == "field" then self.game:addMod(u, { shield = n, dur = dur or "battle" }) end
  end)
end
function Ctx:addDrive(units, n, dur)
  each(units, function(u) self.game:addMod(u, { drive = n, dur = dur or "turn" }) end)
end
function Ctx:give(units, flag, dur)
  each(units, function(u) local m = { dur = dur or "turn" } m[flag] = true self.game:addMod(u, m) end)
end

-- card movement -------------------------------------------------------------
function Ctx:draw(n) return self.game:draw(self.me, n or 1) end

function Ctx:retire(units)
  each(units, function(u) self.game:retire(u) end)
end

function Ctx:stand(units)
  each(units, function(u) if u.zone == "field" then u.rest = false self.game:changed() end end)
end
function Ctx:restUnit(units)
  each(units, function(u) if u.zone == "field" then u.rest = true self.game:changed() end end)
end

function Ctx:soulCharge(n)
  for _ = 1, n or 1 do
    local c = self.game:top(self.me)
    if c then self.game:move(c, "soul") end
  end
  self.game:log(self.me.name .. " Soul-Charges " .. (n or 1) .. ".")
end

function Ctx:counterCharge(n)
  local list = U.filter(self.me.damage, function(c) return not c.faceUp end)
  local pick = self.game:choose(self.me, "Counter-Charge: choose face-down damage", list, math.min(n, #list), math.min(n, #list))
  for _, c in ipairs(pick) do c.faceUp = true end
  self.game:changed()
end

function Ctx:energyCharge(n)
  self.me.energy = math.min(self.me.energyMax, self.me.energy + n)
  self.game:log(self.me.name .. " Energy-Charges " .. n .. " (energy " .. self.me.energy .. ").")
  self.game:changed()
end

function Ctx:toHand(c) self.game:move(c, "hand") end
function Ctx:toSoul(c) self.game:move(c, "soul") end
function Ctx:toDrop(c) self.game:move(c, "drop") end
function Ctx:toBottom(c) self.game:move(c, "deck", { bottom = true }) end

function Ctx:discard(n, filter, prompt)
  local list = filter and U.filter(self.me.hand, filter) or U.copy(self.me.hand)
  local pick = self.game:choose(self.me, prompt or ("Discard " .. n .. " card(s)"), list, n, n, { private = true })
  for _, c in ipairs(pick) do self.game:move(c, "drop") self.game:emit("discarded", { card = c }) end
  return pick
end

-- Superior call. circles: optional list of allowed circle names.
function Ctx:call(c, opts)
  opts = opts or {}
  local g = self.game
  local circles = opts.circles or g:rcCircles(self.me, function(n)
    if opts.front and not g:isFront(self.me, n) then return false end
    if opts.back and g:isFront(self.me, n) then return false end
    if opts.empty and self.me.circles[n] then return false end
    return true
  end)
  if #circles == 0 then return false end
  local items = {}
  for i, n in ipairs(circles) do
    local occ = self.me.circles[n]
    items[i] = { label = n .. (occ and (" (retires " .. occ.def.name .. ")") or " (empty)"), circle = n }
  end
  local pick = g:chooseOne(self.me, "Call " .. c.def.name .. " to which circle?", items)
  g:callUnit(self.me, c, pick.circle, { superior = true, rest = opts.rest })
  return true
end

-- Choose from a zone and call. zone: "hand"|"drop"|"soul"|"deck"
function Ctx:callFrom(zone, filter, min, max, opts)
  local src = U.filter(self.me[zone], function(c) return self.game:isUnitCard(c) and (not filter or filter(c)) end)
  local pick = self.game:choose(self.me, "Choose card(s) to call from " .. zone, src, min or 0, max or 1)
  for _, c in ipairs(pick) do self:call(c, opts) end
  if zone == "deck" and #pick > 0 then self.game:shuffle(self.me) end
  return pick
end

-- Search the deck: opts {filter, max=1, to="hand"|"call"}
function Ctx:search(opts)
  local list = U.filter(self.me.deck, function(c) return not opts.filter or opts.filter(c) end)
  local pick = self.game:choose(self.me, opts.prompt or "Search your deck", list, 0, opts.max or 1, { private = true })
  for _, c in ipairs(pick) do
    if opts.to == "call" then self:call(c, opts) else
      self.game:move(c, "hand")
      self.game:log(self.me.name .. " adds " .. c.def.name .. " to hand.")
    end
  end
  self.game:shuffle(self.me)
  return pick
end

-- Look at top n; pick up to max matching to `to`; rest go to `rest` ("bottom"|"drop"|"top"|"soul")
function Ctx:lookTop(n, opts)
  opts = opts or {}
  local g, cards = self.game, {}
  for i = 0, n - 1 do
    local c = self.me.deck[#self.me.deck - i]
    if c then cards[#cards + 1] = c end
  end
  local eligible = U.filter(cards, function(c) return not opts.filter or opts.filter(c) end)
  local pick = g:choose(self.me, opts.prompt or ("Look at the top " .. n .. " cards"), eligible, opts.min or 0, opts.max or 1, { private = true, confirm = true })
  for _, c in ipairs(pick) do
    if opts.to == "call" then self:call(c, opts)
    elseif opts.to == "soul" then g:move(c, "soul")
    elseif opts.to == "drop" then g:move(c, "drop")
    else g:move(c, "hand") g:log(self.me.name .. " adds " .. c.def.name .. " to hand.") end
  end
  for _, c in ipairs(cards) do
    if c.zone == "deck" then
      if opts.rest == "drop" then g:move(c, "drop")
      elseif opts.rest == "soul" then g:move(c, "soul")
      elseif opts.rest == "top" then -- leave
      else g:move(c, "deck", { bottom = true }) end
    end
  end
  return pick
end

function Ctx:yesno(prompt) return self.game:yesno(self.me, prompt) end
function Ctx:log(msg) self.game:log(msg) end

-- battle helpers ------------------------------------------------------------
function Ctx:cannotBeHit(u)
  local b = self.game.battle
  if b then b.noHit[u.uid] = true self.game:log("  " .. u.def.name .. " cannot be hit this battle.") end
end
-- opponent cannot call cards with grade >= g from hand to GC this battle
function Ctx:restrictGuard(minGrade)
  local b = self.game.battle
  if b then b.guardGradeLimit = minGrade end
end

-- costs ---------------------------------------------------------------------
-- cost = {cb, sb, eb, discard, retire, rest (rest this unit), soulSelf, dropSelf, custom={check,pay,text}}
function Ctx:canPay(cost)
  local me, g = self.me, self.game
  if cost.cb and U.count(me.damage, function(c) return c.faceUp end) < cost.cb then return false end
  if cost.sb and #me.soul < cost.sb then return false end
  if cost.eb and me.energy < cost.eb then return false end
  if cost.discard and #me.hand < cost.discard then return false end
  if cost.retire and #g:rearguards(me, function(u) return u ~= self.card end) < cost.retire then return false end
  if cost.rest and (self.card.zone ~= "field" or self.card.rest) then return false end
  if cost.soulSelf and self.card.zone ~= "field" then return false end
  if cost.custom and not cost.custom.check(self) then return false end
  return true
end

function Ctx:costText(cost)
  local parts = {}
  if cost.cb then parts[#parts + 1] = "Counter-Blast " .. cost.cb end
  if cost.sb then parts[#parts + 1] = "Soul-Blast " .. cost.sb end
  if cost.eb then parts[#parts + 1] = "Energy-Blast " .. cost.eb end
  if cost.discard then parts[#parts + 1] = "discard " .. cost.discard end
  if cost.retire then parts[#parts + 1] = "retire " .. cost.retire .. " rear-guard(s)" end
  if cost.rest then parts[#parts + 1] = "rest this unit" end
  if cost.soulSelf then parts[#parts + 1] = "put this unit into soul" end
  if cost.custom then parts[#parts + 1] = cost.custom.text or "special" end
  return #parts > 0 and U.join(parts, ", ") or "none"
end

function Ctx:pay(cost)
  local me, g = self.me, self.game
  if cost.rest then self.card.rest = true end
  if cost.soulSelf then g:move(self.card, "soul") end
  if cost.cb then
    local list = U.filter(me.damage, function(c) return c.faceUp end)
    local pick = g:choose(me, "Counter-Blast " .. cost.cb .. ": choose face-up damage", list, cost.cb, cost.cb)
    for _, c in ipairs(pick) do c.faceUp = false end
    g:log(me.name .. " Counter-Blasts " .. cost.cb .. ".")
  end
  if cost.sb then
    local pick = g:choose(me, "Soul-Blast " .. cost.sb .. ": choose cards from your soul", U.copy(me.soul), cost.sb, cost.sb)
    for _, c in ipairs(pick) do g:move(c, "drop") end
    g:log(me.name .. " Soul-Blasts " .. cost.sb .. ".")
  end
  if cost.eb then
    me.energy = me.energy - cost.eb
    g:log(me.name .. " Energy-Blasts " .. cost.eb .. " (energy " .. me.energy .. ").")
  end
  if cost.discard then self:discard(cost.discard, nil, "Cost: discard " .. cost.discard) end
  if cost.retire then
    local list = g:rearguards(me, function(u) return u ~= self.card end)
    local pick = g:choose(me, "Cost: retire " .. cost.retire .. " rear-guard(s)", list, cost.retire, cost.retire)
    for _, u in ipairs(pick) do g:retire(u) end
  end
  if cost.custom then cost.custom.pay(self) end
  g:changed()
end

return Ctx
