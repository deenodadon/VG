-- Turn structure (section 9), attack & battle (section 10), triggers (11.10),
-- damage (13.6/13.7), ride/call/stride/orders/gifts.
local U = require("engine.util")
local G = require("engine.game")
local Ctx = require("engine.ctx")

---------------------------------------------------------------------------
-- basic actions
---------------------------------------------------------------------------
function G:retire(u)
  if u.zone ~= "field" then return end
  local from = u.circle
  self:move(u, "drop")
  self:log("  " .. u.def.name .. " is retired.")
  self:emit("retired", { card = u, circle = from })
end

function G:callUnit(p, c, circle, opts)
  opts = opts or {}
  local occ = p.circles[circle]
  if occ then self:retire(occ) end -- calling over a rear-guard retires it
  local from = self:zoneTag(c)
  self:move(c, "field", { circle = circle, rest = opts.rest })
  self:log(p.name .. " calls " .. c.def.name .. " to " .. G.circleName(circle) .. ".")
  self:emit("placed", { card = c, by = "call", from = from, circle = circle })
  self:emit("called", { card = c, from = from, circle = circle, superior = opts.superior })
end

function G:rideUnit(p, c, opts)
  opts = opts or {}
  local prev = p.circles.VC
  local fromZone = c.zone
  local persona = false
  if prev and fromZone == "hand" and not opts.superior and c.def.persona and prev.def.persona
      and prev.def.name == c.def.name then
    persona = true
  end
  -- hearts and the old vanguard go to the soul (6.3.3.5, 6.5.3)
  for _, h in ipairs(U.copy(p.hearts)) do h.heart = nil U.removeValue(p.hearts, h) h.zone = "none" self:move(h, "soul") end
  if prev then
    -- detach without freeing hearts
    p.circles.VC = nil
    prev.zone = "none"
    if prev.def.type == "g" then self:move(prev, "gzone", { faceUp = true }) else self:move(prev, "soul") end
  end
  self:move(c, "field", { circle = "VC", rest = prev and prev.rest or false })
  if prev then c.rest = false end
  self:log(p.name .. " rides " .. c.def.name .. "!")
  if prev then self:emit("rode_upon", { card = prev, by = c }) end
  self:emit("ride", { card = c, prev = prev, from = fromZone })
  self:emit("placed", { card = c, by = "ride", circle = "VC" })
  if persona then
    self:log("PERSONA RIDE! " .. p.name .. " draws, front row gets +10000 this turn.")
    self:draw(p, 1)
    p.flags.personaRide = true
  end
  if c.def.gift then self:resolveGift(p, c.def.gift) end
end

-- 16.3 imaginary gift resolution
function G:resolveGift(p, clan)
  if p.giftClan and p.giftClan ~= clan then return end
  p.giftClan = clan
  local t = p.giftType[clan]
  if not t then
    local pick = self:chooseOne(p, "Imaginary Gift: " .. clan:upper() .. " - choose I or II",
      { { label = clan:upper() .. " I", t = 1 }, { label = clan:upper() .. " II", t = 2 } })
    t = pick.t
    p.giftType[clan] = t
  end
  local label = clan:upper() .. (t == 1 and " I" or " II")
  if clan == "force" then
    local circles = self:circleItems(p, p.circleList, function(u) return u.def.name end)
    local pick = self:chooseOne(p, "Imaginary Gift " .. label .. ": choose a circle for the marker", circles)
    p.markers[pick.circle] = p.markers[pick.circle] or {}
    table.insert(p.markers[pick.circle], { clan = "force", t = t })
    self:log(p.name .. " places a " .. label .. " marker on " .. G.circleName(pick.circle) .. ".")
  elseif clan == "accel" then
    p.accelCount = p.accelCount + 1
    local name = "A" .. p.accelCount
    table.insert(p.circleList, name)
    p.markers[name] = { { clan = "accel", t = t } }
    self:log(p.name .. " gains a new front row circle: " .. G.circleName(name) .. " (" .. label .. ").")
    if t == 2 then self:draw(p, 1) end
  elseif clan == "protect" then
    if t == 1 then
      local c = self:newCard("PROTECT", p, "hand", self.db.PROTECT)
      c.faceUp = true
      self:log(p.name .. " gets a Protect card in hand.")
    else
      local rcs = {}
      for _, n in ipairs(p.circleList) do if n ~= "VC" then rcs[#rcs + 1] = n end end
      local circles = self:circleItems(p, rcs, function(u) return u.def.name end)
      local pick = self:chooseOne(p, "Imaginary Gift PROTECT II: choose a rear-guard circle", circles)
      p.markers[pick.circle] = p.markers[pick.circle] or {}
      table.insert(p.markers[pick.circle], { clan = "protect", t = 2 })
      self:log(p.name .. " places a PROTECT II marker on " .. G.circleName(pick.circle) .. ".")
    end
  end
  self:changed()
end

---------------------------------------------------------------------------
-- triggers and damage
---------------------------------------------------------------------------
local TRIGGER_NAMES = { crit = "CRITICAL", draw = "DRAW", stand = "STAND", heal = "HEAL", front = "FRONT", over = "OVER" }

function G:chooseOwnUnit(p, prompt)
  local list = self:units(p)
  return self:chooseOne(p, prompt, list)
end

function G:playTrigger(p, c, fromDrive)
  local t = c.def.trigger
  if not t then return end
  local b = self.battle
  if b and b.nullifyTriggers and b.nullifyTriggers[p.idx] then
    self:log("Trigger effects are nullified.")
    return
  end
  local pw = c.def.triggerPower or 10000
  self:log(TRIGGER_NAMES[t] .. " TRIGGER!")
  if self.listeners.trigger then self.listeners.trigger(p, c, t) end
  local function powerTo(amount)
    local u = self:chooseOwnUnit(p, TRIGGER_NAMES[t] .. " trigger: choose a unit to get +" .. amount .. " power")
    if u then self:addMod(u, { power = amount, dur = "turn" }) self:log("  " .. u.def.name .. " gets +" .. amount .. ".") end
  end
  if t == "crit" then
    local u = self:chooseOwnUnit(p, "CRITICAL trigger: choose a unit to get critical +1")
    if u then self:addMod(u, { critical = 1, dur = "turn" }) self:log("  " .. u.def.name .. " gets critical +1.") end
    powerTo(pw)
  elseif t == "draw" then
    self:draw(p, 1)
    powerTo(pw)
  elseif t == "stand" then
    local list = self:rearguards(p)
    local u = self:chooseOne(p, "STAND trigger: choose a rear-guard to stand", list, true)
    if u then u.rest = false self:addMod(u, { noDrive = true, dur = "turn" }) self:log("  " .. u.def.name .. " stands.") end
    powerTo(pw)
  elseif t == "heal" then
    if #p.damage >= #self:opp(p).damage and #p.damage > 0 then
      local d = self:chooseOne(p, "HEAL trigger: choose a damage card to heal", U.copy(p.damage))
      if d then self:move(d, "drop") self:log("  " .. p.name .. " heals 1 damage.") self:emit("healed", { card = d }) end
    end
    powerTo(pw)
  elseif t == "front" then
    for _, u in ipairs(self:frontUnits(p)) do self:addMod(u, { power = pw, dur = "turn" }) end
    self:log("  Front row gets +" .. pw .. ".")
  elseif t == "over" then
    self:move(c, "removed")
    self:draw(p, 1)
    local u = self:chooseOwnUnit(p, "OVER trigger: choose a unit to get +100000000 power")
    if u then self:addMod(u, { power = 100000000, dur = "turn" }) end
    if fromDrive and c.def.overEffect then
      c.def.overEffect(Ctx.new(self, c, { text = "Over trigger" }, nil))
    end
  end
  self:changed()
end

function G:driveCheck(p, unit)
  local c = self:top(p)
  if not c then return end
  self.inTriggerCheck = true
  self:move(c, "trigger", { faceUp = true })
  self:log(p.name .. " drive check: " .. c.def.name .. ".")
  self:pause(0.8, "Drive check: " .. c.def.name)
  self:emit("drive_check", { card = c, unit = unit, selfless = true, player = p.idx })
  self:playTrigger(p, c, true)
  self:checkTiming()
  if c.zone == "trigger" then self:move(c, "hand") end
  self.inTriggerCheck = false
  self:checkTiming()
end

function G:dealDamage(p, n, source)
  for _ = 1, n do
    local c = self:top(p)
    if not c then self:checkTiming() return end
    self.inTriggerCheck = true
    self:move(c, "trigger", { faceUp = true })
    self:log(p.name .. " damage check: " .. c.def.name .. ".")
    self:pause(0.8, "Damage check: " .. c.def.name)
    self:emit("damage_check", { card = c, selfless = true, player = p.idx })
    self:playTrigger(p, c, false)
    self:checkTiming()
    if c.zone == "trigger" then self:move(c, "damage", { faceUp = true }) end
    self.inTriggerCheck = false
    self:emit("damaged", { card = c, selfless = true, player = p.idx })
    self:checkTiming()
  end
end

---------------------------------------------------------------------------
-- setup (section 8)
---------------------------------------------------------------------------
function G:setup()
  for _, p in ipairs(self.players) do
    -- first vanguard: grade 0 from ride deck, else from main deck
    local fv
    local src = #p.ridedeck > 0 and p.ridedeck or p.deck
    local zeros = U.filter(src, function(c) return (c.def.grade or 0) == 0 and self:isUnitCard(c) end)
    if #zeros == 0 then error(p.name .. " has no grade 0 unit for a first vanguard") end
    if #zeros == 1 or #p.ridedeck > 0 then fv = zeros[1]
    else fv = self:chooseOne(p, "Choose your first vanguard", zeros) end
    self:move(fv, "field", { circle = "VC" })
    fv.faceUp = false
    for _, c in ipairs(p.ridedeck) do c.faceUp = false end
    for _, c in ipairs(p.gzone) do c.faceUp = false end
    self:shuffle(p)
    if self.format == "standard" then
      local crest = self:newCard("ENERGY_GENERATOR", p, "crest", self.db.ENERGY_GENERATOR)
      crest.faceUp = true
    end
  end
  local first = self.rng:int(1, 2)
  local chooser = self.players[first]
  local pick = self:chooseOne(chooser, "You won the coin toss. Go first or second?",
    { { label = "Go first", v = 1 }, { label = "Go second", v = 2 } })
  local firstPlayer = (pick.v == 1) and first or (3 - first)
  self.turnPlayer = firstPlayer
  self.firstPlayer = firstPlayer
  self.players[firstPlayer].wentFirst = true
  self:log(self.players[firstPlayer].name .. " goes first.")
  for _, p in ipairs(self.players) do self:draw(p, 5) end
  -- mulligan, starting with the first player
  for _, idx in ipairs({ firstPlayer, 3 - firstPlayer }) do
    local p = self.players[idx]
    local back = self:choose(p, "Mulligan: choose any cards to return to the deck", U.copy(p.hand), 0, #p.hand, { private = true, confirm = true })
    if #back > 0 then
      for _, c in ipairs(back) do self:move(c, "deck", { bottom = true }) end
      self:draw(p, #back)
      self:shuffle(p)
      self:log(p.name .. " redraws " .. #back .. ".")
    end
  end
  for _, p in ipairs(self.players) do
    p.circles.VC.faceUp = true
    self:log(p.name .. " stands up with " .. p.circles.VC.def.name .. "!")
  end
  self:emit("game_start", {})
  self:checkTiming()
  self:changed()
end

---------------------------------------------------------------------------
-- action menus: these lists are what the UI highlights as "available"
---------------------------------------------------------------------------
function G:actAbilities(p, timing)
  local r = {}
  for _, c in ipairs(self:scanCards(p)) do
    for ai, ab in ipairs(c.def.abilities or {}) do
      if ab.type == "ACT" and (ab.timing or "main") == timing and self:abilityZoneOk(c, ab) then
        local ctx = Ctx.new(self, c, ab, nil)
        local ok = true
        if ab.once and c.used[ai] then ok = false end
        if ok and ab.condition and not ab.condition(ctx) then ok = false end
        if ok and ab.cost and not ctx:canPay(ab.cost) then ok = false end
        if ok then
          r[#r + 1] = { kind = "act", card = c, ab = ab, ai = ai,
            label = "Activate " .. self:abilityLabel(c, ab) .. (ab.cost and (" [" .. ctx:costText(ab.cost) .. "]") or "") }
        end
      end
    end
  end
  return r
end

function G:activate(p, opt)
  local c, ab = opt.card, opt.ab
  local ctx = Ctx.new(self, c, ab, nil)
  if ab.once then c.used[opt.ai] = true end
  if ab.cost then ctx:pay(ab.cost) end
  self:log("[ACT] " .. self:abilityLabel(c, ab))
  if self.listeners.ability then self.listeners.ability(c, ab) end
  ab.effect(ctx)
end

function G:playOrder(p, c)
  local ab = c.def.order or {}
  local ctx = Ctx.new(self, c, ab, nil)
  self:move(c, "trigger", { faceUp = true }) -- order area (reuses a public holding zone)
  self.inTriggerCheck = true
  p.ordersPlayed = p.ordersPlayed + 1
  if ab.cost then ctx:pay(ab.cost) end
  self:log(p.name .. " plays " .. c.def.name .. ".")
  if ab.effect then ab.effect(ctx) end
  self.inTriggerCheck = false
  if c.zone == "trigger" then
    if c.def.subtype == "set" then self:move(c, "order") else self:move(c, "drop") end
  end
end

function G:canPlayOrder(p, c, blitz)
  if not self:isOrder(c) then return false end
  if p.ordersPlayed >= p.orderLimit then return false end
  if (c.def.subtype == "blitz") ~= (blitz == true) then return false end
  if (c.def.grade or 0) > self:gradeOf(p.circles.VC) then return false end
  local ab = c.def.order or {}
  local ctx = Ctx.new(self, c, ab, nil)
  if ab.condition and not ab.condition(ctx) then return false end
  if ab.cost and not ctx:canPay(ab.cost) then return false end
  return true
end

function G:rideOptions(p)
  local r = {}
  if p.flags.rodeThisTurn then return r end
  local vg = p.circles.VC
  local g = self:gradeOf(vg)
  for _, c in ipairs(p.hand) do
    local cg = c.def.grade or 0
    if self:isUnitCard(c) and c.def.type ~= "g" and not c.def.pseudo and (cg == g or cg == g + 1) then
      r[#r + 1] = { kind = "ride", card = c, label = "Ride " .. c.def.name .. " from hand", circles = { "VC" } }
    end
  end
  if #p.hand > 0 then
    for _, c in ipairs(p.ridedeck) do
      if (c.def.grade or 0) == g + 1 then
        r[#r + 1] = { kind = "rideDeck", card = c, label = "Ride " .. c.def.name .. " from ride deck (discard 1)", circles = { "VC" } }
      end
    end
  end
  return r
end

function G:strideOptions(p)
  local r = {}
  if self.format ~= "premium" or p.flags.strode then return r end
  local myG, oppG = self:gradeOf(p.circles.VC), self:gradeOf(self:opp(p).circles.VC)
  if not ((myG >= 3 and oppG >= 3) or (p.flags.vgGradeAtStart or 0) >= 3) then return r end
  local handGrade = 0
  for _, c in ipairs(p.hand) do handGrade = handGrade + (c.def.grade or 0) end
  for _, c in ipairs(p.gzone) do
    if not c.faceUp and not c.def.gguardian then
      local need = (c.def.strideCost or 3)
      if handGrade >= need then
        r[#r + 1] = { kind = "stride", card = c, label = "Stride " .. c.def.name .. " (discard grade total " .. need .. "+)", circles = { "VC" } }
      end
    end
  end
  return r
end

function G:doStride(p, g)
  local need = g.def.strideCost or 3
  local total, chosen = 0, {}
  while total < need do
    local list = U.filter(p.hand, function(c) return not U.contains(chosen, c) end)
    local c = self:chooseOne(p, "Stride cost: discard cards with total grade " .. need .. "+ (so far " .. total .. ")", list)
    if not c then break end
    chosen[#chosen + 1] = c
    total = total + (c.def.grade or 0)
  end
  for _, c in ipairs(chosen) do self:move(c, "drop") end
  local vg = p.circles.VC
  p.circles.VC = nil
  vg.heart = true
  table.insert(p.hearts, vg)
  vg.zone, vg.circle = "field", "VC"
  self:move(g, "field", { circle = "VC", rest = vg.rest })
  p.flags.strode = true
  self:log(p.name .. " STRIDES " .. g.def.name .. "! (heart: " .. vg.def.name .. ")")
  self:emit("stride", { card = g, heart = vg })
  self:emit("placed", { card = g, by = "stride", circle = "VC" })
end

function G:mainOptions(p)
  local r = {}
  local vgGrade = self:gradeOf(p.circles.VC)
  for _, c in ipairs(p.hand) do
    if self:isUnitCard(c) and not c.def.pseudo and c.def.type ~= "g" and (c.def.grade or 0) <= vgGrade then
      r[#r + 1] = { kind = "call", card = c, label = "Call " .. c.def.name, circles = self:rcCircles(p) }
    elseif self:canPlayOrder(p, c, false) then
      r[#r + 1] = { kind = "order", card = c, label = "Play order " .. c.def.name }
    end
  end
  for col, back in pairs(G.BACK_OF) do
    if col ~= "VC" and (p.circles[col] or p.circles[back]) then
      r[#r + 1] = { kind = "move", label = "Move: swap " .. G.circleName(col) .. " <-> " .. G.circleName(back), card = p.circles[col] or p.circles[back],
        cols = { col, back }, circles = { col, back } }
    end
  end
  -- house rule (not in the comprehensive rules): back-row rear-guards may
  -- also swap sideways with each other
  if self.rules.backRowSwap then
    for _, pair in ipairs({ { "BL", "BC" }, { "BC", "BR" }, { "BL", "BR" } }) do
      local a, b = pair[1], pair[2]
      local ua, ub = p.circles[a], p.circles[b]
      if ua or ub then
        local what = (ua and ub) and "swap" or "move"
        r[#r + 1] = { kind = "move", label = "Move (back row): " .. what .. " " .. G.circleName(a) .. " <-> " .. G.circleName(b),
          card = ua or ub, cols = { a, b }, circles = { a, b } }
      end
    end
  end
  for _, a in ipairs(self:actAbilities(p, "main")) do r[#r + 1] = a end
  r[#r + 1] = { kind = "end", label = "Go to Battle Phase" }
  return r
end

-- swap the units on two circles (either may be empty)
function G:doMove(p, a, b)
  local ua, ub = p.circles[a], p.circles[b]
  p.circles[a], p.circles[b] = ub, ua
  if ub then ub.circle = a end
  if ua then ua.circle = b end
  self:log(p.name .. " moves units between " .. G.circleName(a) .. " and " .. G.circleName(b) .. ".")
  if ua then self:emit("moved", { card = ua, circle = b }) end
  if ub then self:emit("moved", { card = ub, circle = a }) end
  self:changed()
end

-- one "action" decision; returns option and optional circle hint
-- `options` may be a list or a function that builds it; a "refresh" answer
-- (sent after a manual board adjustment) rebuilds the menu.
function G:askAction(p, prompt, options, phase)
  while true do
    local opts = type(options) == "function" and options() or options
    local ans = self:ask({ kind = "action", player = p.idx, prompt = type(prompt) == "function" and prompt() or prompt,
      options = opts, min = 1, max = 1, phase = phase })
    if ans then return opts[ans[1]], ans.circle end
  end
end

function G:pickCircle(p, opt, hint)
  if hint and U.contains(opt.circles, hint) then return hint end
  if #opt.circles == 1 then return opt.circles[1] end
  local items = self:circleItems(p, opt.circles)
  return self:chooseOne(p, "Where do you call " .. opt.card.def.name .. "? (front row = facing the opponent, back row = your side)", items).circle
end

---------------------------------------------------------------------------
-- turn structure (section 9)
---------------------------------------------------------------------------
function G:run()
  self:setup()
  while true do self:takeTurn() end
end

function G:takeTurn()
  self.turn = self.turn + 1
  local p = self:tp()
  p.ordersPlayed = 0
  p.flags = {}
  p.flags.vgGradeAtStart = self:gradeOf(p.circles.VC)
  self:log("=== Turn " .. self.turn .. ": " .. p.name .. " ===")
  -- stand phase
  self.phase = "stand"
  self:emit("turn_start", { player = p.idx })
  self:checkTiming()
  for _, u in ipairs(self:units(p)) do u.rest = false end
  for _, c in ipairs(p.order) do c.rest = false end
  self:changed()
  self:checkTiming()
  -- draw phase
  self.phase = "draw"
  self:emit("draw_phase", { player = p.idx })
  self:checkTiming()
  self:draw(p, 1)
  self:checkTiming()
  if #p.ridedeck == 0 and self.format == "premium" then self:gAssist(p) end
  -- ride phase
  self.phase = "ride"
  self:emit("ride_phase", { player = p.idx })
  self:checkTiming()
  if #self:rideOptions(p) > 0 then
    local opt = self:askAction(p, "Ride Step: ride a unit", function()
      local r = self:rideOptions(p)
      r[#r + 1] = { kind = "skip", label = "Don't ride" }
      return r
    end, "ride")
    if opt.kind == "rideDeck" then
      local ctx = Ctx.new(self, opt.card, {}, nil)
      ctx:discard(1, nil, "Ride deck cost: discard a card")
      self:rideUnit(p, opt.card)
      p.flags.rodeThisTurn = true
    elseif opt.kind == "ride" then
      self:rideUnit(p, opt.card)
      p.flags.rodeThisTurn = true
    end
    self:checkTiming()
  end
  -- stride step (premium)
  if #self:strideOptions(p) > 0 then
    local opt = self:askAction(p, "Stride Step", function()
      local r = self:strideOptions(p)
      r[#r + 1] = { kind = "skip", label = "Don't stride" }
      return r
    end, "stride")
    if opt.kind == "stride" then self:doStride(p, opt.card) self:checkTiming() end
  end
  -- main phase
  self.phase = "main"
  self:emit("main_phase", { player = p.idx })
  self:checkTiming()
  while true do
    local opt, hint = self:askAction(p, "Main Phase", function() return self:mainOptions(p) end, "main")
    if opt.kind == "end" then break end
    if opt.kind == "call" then
      self:callUnit(p, opt.card, self:pickCircle(p, opt, hint))
    elseif opt.kind == "move" then
      self:doMove(p, opt.cols[1], opt.cols[2])
    elseif opt.kind == "order" then
      self:playOrder(p, opt.card)
    elseif opt.kind == "act" then
      self:activate(p, opt)
    end
    self:checkTiming()
  end
  -- battle phase
  self.phase = "battle"
  if not (self.turn == 1) then
    self:emit("battle_phase", { player = p.idx })
    self:checkTiming()
    while true do
      local function attackOpts()
        local r = {}
        local opp = self:opp(p)
        if #self:frontUnits(opp) > 0 then
          for _, u in ipairs(self:frontUnits(p)) do
            if not u.rest and not self:hasFlag(u, "cannotAttack") and not self:hasFlag(u, "restraint") then
              r[#r + 1] = { kind = "attack", card = u, label = "Attack with " .. self:describe(u) }
            end
          end
        end
        return r
      end
      if #attackOpts() == 0 then break end
      local opt = self:askAction(p, "Battle Phase: choose an attacker", function()
        local r = attackOpts()
        r[#r + 1] = { kind = "end", label = "End Battle Phase" }
        return r
      end, "battle")
      if opt.kind == "end" then break end
      self:doBattle(p, opt.card)
    end
  else
    self:log("The first player cannot attack on their first turn.")
  end
  -- end phase
  self.phase = "end"
  self:endPhase(p)
  self.turnPlayer = 3 - self.turnPlayer
end

function G:gAssist(p)
  local vg = self:gradeOf(p.circles.VC)
  if vg >= 3 then return end
  for _, c in ipairs(p.hand) do
    if self:isUnitCard(c) and (c.def.grade or 0) == vg + 1 then return end
  end
  if #p.hand < 2 then return end
  if not self:yesno(p, "G Assist: no grade " .. (vg + 1) .. " in hand. Reveal hand and look at the top 5?") then return end
  self:log(p.name .. " performs G Assist.")
  local top = {}
  for i = 0, 4 do local c = p.deck[#p.deck - i] if c then top[#top + 1] = c end end
  local ok = U.filter(top, function(c) return self:isUnitCard(c) and (c.def.grade or 0) == vg + 1 end)
  local pick = self:choose(p, "G Assist: choose a grade " .. (vg + 1), ok, 0, 1, { confirm = true })
  if #pick > 0 then
    self:move(pick[1], "hand")
    local rm = self:choose(p, "G Assist: remove 2 cards in your hand from the game", U.copy(p.hand), 2, 2)
    for _, c in ipairs(rm) do self:move(c, "removed") end
  end
  self:shuffle(p)
  self:checkTiming()
end

function G:endPhase(p)
  -- G units return to the G zone face up; hearts become vanguards (9.11.1)
  for _, pl in ipairs(self.players) do
    for _, u in ipairs(self:units(pl)) do
      if u.def.type == "g" then
        local rest = u.rest
        self:move(u, "gzone", { faceUp = true })
        if u.circle == nil and pl.circles.VC then pl.circles.VC.rest = rest end
      end
    end
  end
  self:emit("end_phase", { player = p.idx })
  self:checkTiming()
  self:expire("turn")
  self.pending = {}
  self:changed()
end

---------------------------------------------------------------------------
-- battle (section 10)
---------------------------------------------------------------------------
function G:doBattle(p, attacker)
  local opp = self:opp(p)
  local b = { attacker = attacker, targets = {}, booster = nil, noHit = {}, guardFor = {}, drives = 0 }
  self.battle = b
  -- attack step
  attacker.rest = true
  local targets = U.filter(self:frontUnits(opp), function(u) return not self:hasFlag(u, "cannotBeAttacked") end)
  local tgt
  if #targets == 1 then tgt = targets[1]
  else
    tgt = self:chooseOne(p, "Choose the unit to attack", targets)
  end
  b.targets = { tgt }
  self:log(p.name .. ": " .. attacker.def.name .. " attacks " .. tgt.def.name .. "!")
  -- boost
  local back = G.BACK_OF[attacker.circle]
  local bu = back and p.circles[back]
  if bu and not bu.rest and self:hasBoost(bu) then
    if self:yesno(p, "Boost " .. attacker.def.name .. " with " .. bu.def.name .. " (+" .. self:power(bu, true) .. ")?") then
      bu.rest = true
      b.booster = bu
      self:log("  " .. bu.def.name .. " boosts.")
    end
  end
  self:changed()
  self:emit("attack", { card = attacker, target = tgt })
  self:emit("attacked", { card = tgt, attacker = attacker })
  if b.booster then
    self:emit("boost", { card = b.booster, boosted = attacker })
    self:emit("boosted", { card = attacker, booster = b.booster })
  end
  self:checkTiming()
  -- guard step
  self.phase = "guard"
  if attacker.zone == "field" and tgt.zone == "field" then
    self:emit("guard_step", { player = opp.idx, selfless = true })
    self:checkTiming()
    self:guardStep(opp)
  end
  -- drive step
  self.phase = "drive"
  if attacker.zone == "field" and (attacker.circle == "VC" or self:hasFlag(attacker, "drivesFromRC"))
      and not self:hasFlag(attacker, "noDrive") then
    local n = self:drive(attacker)
    for _ = 1, n do
      b.drives = b.drives + 1
      self:driveCheck(p, attacker)
    end
  end
  -- damage step
  self.phase = "damage"
  self:emit("damage_step", { selfless = true })
  self:checkTiming()
  local hitAny, hitList = false, {}
  if attacker.zone == "field" then
    local ap = self:power(attacker)
    for _, t in ipairs(b.targets) do
      if t.zone == "field" and t.circle ~= "GC" then
        local dp = self:power(t) + self:guardShield(t)
        local hit = ap >= dp and not b.noHit[t.uid]
        self:log(string.format("  %s (%d) vs %s (%d): %s", attacker.def.name, ap, t.def.name, dp, hit and "HIT" or "no hit"))
        if hit then hitAny = true hitList[#hitList + 1] = t end
      end
    end
  end
  for _, t in ipairs(hitList) do
    if t.circle == "VC" then
      local crit = self:critical(attacker)
      self:pause(0.4, "Hit! " .. crit .. " damage")
      self:dealDamage(opp, crit, attacker)
    end
  end
  self:checkTiming()
  if hitAny then
    for _, t in ipairs(hitList) do self:emit("hit", { card = attacker, target = t }) end
  else
    self:emit("not_hit", { card = attacker })
  end
  self:checkTiming()
  for _, g in ipairs(U.copy(opp.gc)) do self:retire(g) end
  for _, t in ipairs(hitList) do if t.zone == "field" and t.circle ~= "VC" then self:retire(t) end end
  self:checkTiming()
  -- close step
  self.phase = "close"
  self:emit("battle_end", { card = attacker })
  self:checkTiming()
  self:expire("battle")
  self.battle = nil
  self.phase = "battle"
  self:changed()
end

function G:hasBoost(u)
  if u.def.skill == "boost" then return true end
  return self:hasFlag(u, "boost")
end

function G:guardShield(t)
  local b = self.battle
  local s = 0
  for _, g in ipairs(self.players[t.owner].gc) do
    if b.guardFor[g.uid] == t then s = s + self:shield(g) end
  end
  return s
end

function G:guardOptions(opp)
  local b = self.battle
  local r = {}
  local vgGrade = self:gradeOf(opp.circles.VC)
  for _, c in ipairs(opp.hand) do
    if self:isUnitCard(c) and c.def.type ~= "g" then
      local limit = b.guardGradeLimit
      if not (limit and (c.def.grade or 0) >= limit) then
        r[#r + 1] = { kind = "guard", card = c, label = "Guard with " .. c.def.name .. " (shield " .. (c.def.shield or 0) .. ")", circles = { "GC" } }
      end
    elseif self:canPlayOrder(opp, c, true) then
      r[#r + 1] = { kind = "blitz", card = c, label = "Play blitz order " .. c.def.name }
    end
  end
  for _, u in ipairs(self:frontUnits(opp)) do
    if u.circle ~= "VC" and self:hasSkill(u, "intercept") and not U.contains(b.targets, u) then
      r[#r + 1] = { kind = "intercept", card = u, label = "Intercept with " .. u.def.name .. " (shield " .. self:shield(u) .. ")", circles = { "GC" } }
    end
  end
  if self.format == "premium" then
    local me, them = self:gradeOf(opp.circles.VC), self:gradeOf(self:tp().circles.VC)
    local faceUpGG = U.count(opp.gzone, function(c) return c.faceUp and c.def.gguardian end)
    if me >= 3 and them >= 3 and faceUpGG <= 3 then
      for _, c in ipairs(opp.gzone) do
        if not c.faceUp and c.def.gguardian then
          local ctx = Ctx.new(self, c, {}, nil)
          local cost = c.def.gguardCost or { discard = 1 }
          if ctx:canPay(cost) then
            r[#r + 1] = { kind = "gguard", card = c, label = "G Guardian " .. c.def.name .. " [" .. ctx:costText(cost) .. "]", circles = { "GC" } }
          end
        end
      end
    end
  end
  for _, a in ipairs(self:actAbilities(opp, "guard")) do r[#r + 1] = a end
  r[#r + 1] = { kind = "end", label = "Done guarding" }
  return r
end

function G:assignGuard(opp, g)
  local b = self.battle
  local t = b.targets[1]
  if #b.targets > 1 then t = self:chooseOne(opp, "Which unit does " .. g.def.name .. " guard?", b.targets) end
  b.guardFor[g.uid] = t
end

function G:guardStep(opp)
  while true do
    local b = self.battle
    local t = b.targets[1]
    local opt = self:askAction(opp, function()
      return string.format("Guard Step: %s (%d) attacks %s (%d + %d shield)",
        b.attacker.def.name, self:power(b.attacker), t.def.name, self:power(t), self:guardShield(t))
    end, function() return self:guardOptions(opp) end, "guard")
    if opt.kind == "end" then break end
    if opt.kind == "guard" then
      self:move(opt.card, "field", { circle = "GC" })
      self:assignGuard(opp, opt.card)
      self:log(opp.name .. " guards with " .. opt.card.def.name .. ".")
      self:emit("placed", { card = opt.card, by = "guard", circle = "GC" })
      self:emit("called", { card = opt.card, from = "hand", circle = "GC" })
    elseif opt.kind == "intercept" then
      local u = opt.card
      local fromCircle = u.circle
      local protect2 = false
      for _, m in ipairs(opp.markers[fromCircle] or {}) do if m.clan == "protect" then protect2 = true end end
      self:move(u, "field", { circle = "GC", rest = true, keep = true })
      self:assignGuard(opp, u)
      if protect2 then self:addMod(u, { shield = 10000, dur = "battle" }) end
      self:log(opp.name .. " intercepts with " .. u.def.name .. ".")
      self:emit("intercept", { card = u })
    elseif opt.kind == "gguard" then
      local ctx = Ctx.new(self, opt.card, {}, nil)
      ctx:pay(opt.card.def.gguardCost or { discard = 1 })
      self:move(opt.card, "field", { circle = "GC" })
      self:assignGuard(opp, opt.card)
      self:log(opp.name .. " calls G Guardian " .. opt.card.def.name .. "!")
      self:emit("placed", { card = opt.card, by = "gguard", circle = "GC" })
    elseif opt.kind == "blitz" then
      self:playOrder(opp, opt.card)
    elseif opt.kind == "act" then
      self:activate(opp, opt)
    end
    self:checkTiming()
    if not self.battle or b.attacker.zone ~= "field" then break end
  end
end

return G
