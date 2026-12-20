-- Turns the printed English text of a card (as on the official card list)
-- into engine abilities, so imported cards work without hand-written scripts.
--
-- Every [AUTO] / [ACT] / [CONT] block is read on its own:
--   header      (VC)/(RC)/(GC), [1/Turn], Limit Break / Generation Break
--   timing      "When this unit attacks", "When placed on (RC)", ...  (AUTO)
--   conditions  "if your vanguard is grade 3 or greater", "During your turn", ...
--   cost        COST [Counter Blast (1) & Soul Blast (1)], discard, retire, rest ...
--   effects     power/critical/drive/shield changes, draw, charges, retire,
--               stand, look at the top N / search, return from drop ...
-- A block whose timing and cost are understood but whose effect is only partly
-- understood still works: the engine notices when it can be used, pays the
-- cost, runs the parts it understood and tells the player what to finish
-- with the Manual panel. Blocks whose timing is not understood are reported.
local L = require("cards.lib")
local TP = {}

local WORDS = { a = 1, an = 1, one = 1, two = 2, three = 3, four = 4, five = 5, six = 6, seven = 7,
  eight = 8, nine = 9, ten = 10, ["all"] = 99 }
local function num(s)
  if not s then return nil end
  return tonumber(s) or WORDS[s:lower()]
end

local function trim(s) return (s:gsub("^[%s,;:%.]+", ""):gsub("[%s,;:%.]+$", "")) end
local function startsAfterJoin(s) return (s:gsub("^[%s,;:%.]+", ""):gsub("^and ", ""):gsub("^then,? ", ""):gsub("^[%s,]+", "")) end

-- normalise symbols and spelling variants; keeps byte positions comparable
-- between the lowercase copy (for matching) and the original (for names)
function TP.normalize(t)
  t = t:gsub("【", "["):gsub("】", "]"):gsub("［", "["):gsub("］", "]"):gsub("：", ":")
  t = t:gsub("（", "("):gsub("）", ")"):gsub("＋", "+"):gsub("－", "-"):gsub("−", "-")
  t = t:gsub("“", '"'):gsub("”", '"'):gsub("’", "'"):gsub("‘", "'")
  t = t:gsub("Counter%-Blast", "Counter Blast"):gsub("Soul%-Blast", "Soul Blast"):gsub("Energy%-Blast", "Energy Blast")
  t = t:gsub("Counter%-Charge", "Counter Charge"):gsub("Soul%-Charge", "Soul Charge"):gsub("Energy%-Charge", "Energy Charge")
  t = t:gsub("rear guard", "rear-guard"):gsub("Rear Guard", "rear-guard"):gsub("Rear%-guard", "rear-guard")
  t = t:gsub("%[1/turn%]", "[1/Turn]"):gsub("1/Turn", "[1/Turn]"):gsub("%[%[1/Turn%]%]", "[1/Turn]")
  t = t:gsub("[ \t]+", " ")
  return t
end

---------------------------------------------------------------------------
-- costs
---------------------------------------------------------------------------
local function parseCost(s)
  local cost, ok = {}, true
  s = s:lower()
  for item in (s:gsub(" and ", "&"):gsub(",", "&") .. "&"):gmatch("([^&]*)&") do
    item = trim(item)
    if item ~= "" then
      local n
      n = item:match("^counter blast ?%(?(%w+)%)?$") or item:match("^cb ?(%d)$")
      if n then cost.cb = (cost.cb or 0) + num(n) end
      if not n then n = item:match("^soul blast ?%(?(%w+)%)?$") or item:match("^sb ?(%d)$")
        if n then cost.sb = (cost.sb or 0) + num(n) end end
      if not n then n = item:match("^energy blast ?%(?(%w+)%)?$") or item:match("^eb ?(%d)$")
        if n then cost.eb = (cost.eb or 0) + num(n) end end
      if not n then n = item:match("^discard (%w+) cards? from your hand$") or item:match("^discard (%w+) cards?$")
        if n then cost.discard = (cost.discard or 0) + num(n) end end
      if not n then n = item:match("^retire (%w+) of your other rear%-guards?$") or item:match("^retire (%w+) of your rear%-guards?$")
        or item:match("^retire (%w+) other rear%-guards?$")
        if n then cost.retire = (cost.retire or 0) + num(n) end end
      if not n and (item == "rest this unit" or item == "[rest] this unit") then n = true cost.rest = true end
      if not n and (item:match("^put this unit into your soul$") or item:match("^put this card into your soul$")) then n = true cost.soulSelf = true end
      if not n and (item:match("^retire this unit$")) then n = true cost.custom = { text = "retire this unit",
        check = function(ctx) return ctx.card.zone == "field" end, pay = function(ctx) ctx.game:retire(ctx.card) end } end
      if not n then ok = false end
    end
  end
  return ok and cost or nil
end

---------------------------------------------------------------------------
-- stat lists: "[Power]+10000 and [Critical]+1", "Power +5000", "drive -1"
---------------------------------------------------------------------------
local STAT_PATTERNS = {
  { "^%[power%] ?([%+%-]) ?(%d+)", "power" }, { "^power ?([%+%-]) ?(%d+)", "power" },
  { "^%[critical%] ?([%+%-]) ?(%d+)", "critical" }, { "^critical ?([%+%-]) ?(%d+)", "critical" },
  { "^%[drive%] ?([%+%-]) ?(%d+)", "drive" }, { "^drive ?([%+%-]) ?(%d+)", "drive" },
  { "^%[shield%] ?([%+%-]) ?(%d+)", "shield" }, { "^shield ?([%+%-]) ?(%d+)", "shield" },
}
-- returns stats table and the rest of the string
local function parseStats(s)
  local stats, any = {}, false
  while true do
    s = s:gsub("^[%s\"']+", "")
    local hit = false
    for _, sp in ipairs(STAT_PATTERNS) do
      local sign, v = s:match(sp[1])
      if sign then
        local n = tonumber(v) * (sign == "-" and -1 or 1)
        stats[sp[2]] = (stats[sp[2]] or 0) + n
        s = s:gsub(sp[1], "", 1):gsub("^[\"']", "")
        hit, any = true, true
        break
      end
    end
    if not hit then break end
    local rest = s:match("^,? and (.*)$") or s:match("^, (.*)$")
    if rest and (rest:match("^%[?power") or rest:match("^%[?critical") or rest:match("^%[?drive") or rest:match("^%[?shield")) then
      s = rest
    else
      break
    end
  end
  return any and stats or nil, s
end

local function parseDuration(s)
  local pats = {
    { "^ until end of that battle", "battle" }, { "^ until end of the battle", "battle" },
    { "^ until end of your opponent's next turn", "nextturn" }, { "^ until end of your opponent's turn", "nextturn" },
    { "^ until end of your next turn", "nextturn" },
    { "^ until end of turn", "turn" }, { "^ until end of the turn", "turn" }, { "^ until end of this turn", "turn" },
  }
  for _, p in ipairs(pats) do
    if s:find(p[1]) then return p[2], s:gsub(p[1], "", 1) end
  end
  return nil, s
end

local function applyStats(ctx, units, stats, dur)
  if stats.power then ctx:addPower(units, stats.power, dur) end
  if stats.critical then ctx:addCritical(units, stats.critical, dur) end
  if stats.drive then ctx:addDrive(units, stats.drive, dur) end
  if stats.shield then ctx:addShield(units, stats.shield, dur) end
end

---------------------------------------------------------------------------
-- card filters ("grade 1 or less", "with "X" in its card name", ...)
---------------------------------------------------------------------------
local function parseFilter(l, o)
  -- returns filter(card) or nil, and a description
  local fs = {}
  local g = l:match("grade (%d) or less")
  if g then local n = tonumber(g) fs[#fs + 1] = function(c) return (c.def.grade or 0) <= n end end
  local g2 = l:match("grade (%d) or greater")
  if g2 then local n = tonumber(g2) fs[#fs + 1] = function(c) return (c.def.grade or 0) >= n end end
  local g3 = (not g and not g2) and l:match("grade (%d) ")
  if g3 then local n = tonumber(g3) fs[#fs + 1] = function(c) return (c.def.grade or 0) == n end end
  local s, e = l:find('with "[^"]+" in its card name')
  if s then
    local name = o:sub(s, e):match('"([^"]+)"')
    fs[#fs + 1] = function(c) return c.def.name:find(name, 1, true) ~= nil end
  end
  if l:find("trigger unit") then fs[#fs + 1] = function(c) return c.def.trigger ~= nil end end
  if l:find("normal unit") then fs[#fs + 1] = function(c) return c.def.trigger == nil and (c.def.type or "unit") == "unit" end end
  if l:find("normal order") or l:find("order card") then fs[#fs + 1] = function(c) return c.def.type == "order" end end
  if #fs == 0 then return nil end
  return function(c)
    for _, f in ipairs(fs) do if not f(c) then return false end end
    return true
  end
end

---------------------------------------------------------------------------
-- conditions: each returns fn(ctx) -> bool and the remaining text
---------------------------------------------------------------------------
local COND = {
  { "^limit break (%d)", function(n) return function(ctx) return ctx:lb(tonumber(n)) end end },
  { "^generation break (%d)", function(n) return function(ctx) return ctx:gb(tonumber(n)) end end },
  { "^during your turn", function() return function(ctx) return ctx:myTurn() end end },
  { "^during your opponent's turn", function() return function(ctx) return ctx:oppTurn() end end },
  { "^if it is your turn", function() return function(ctx) return ctx:myTurn() end end },
  { "^if it is your opponent's turn", function() return function(ctx) return ctx:oppTurn() end end },
  { "^if you went second", function() return function(ctx) return ctx:wentSecond() end end },
  { "^if you went first", function() return function(ctx) return not ctx:wentSecond() end end },
  { "^if your vanguard is a? ?grade (%d) or greater", function(n) return function(ctx) return ctx:vgGrade() >= tonumber(n) end end },
  { "^if your vanguard is a? ?grade (%d)", function(n) return function(ctx) return ctx:vgGrade() == tonumber(n) end end },
  { "^if your opponent's vanguard is a? ?grade (%d) or greater", function(n) return function(ctx) return ctx:vgGrade(ctx.opp) >= tonumber(n) end end },
  { "^if you have (%w+) or more damage", function(n) return function(ctx) return #ctx.me.damage >= num(n) end end },
  { "^if your opponent has (%w+) or more damage", function(n) return function(ctx) return #ctx.opp.damage >= num(n) end end },
  { "^if you have (%w+) or less damage", function(n) return function(ctx) return #ctx.me.damage <= num(n) end end },
  { "^if you have (%w+) or more cards in your soul", function(n) return function(ctx) return #ctx.me.soul >= num(n) end end },
  { "^if you have (%w+) or more cards in your hand", function(n) return function(ctx) return #ctx.me.hand >= num(n) end end },
  { "^if you have (%w+) or more cards in your drop", function(n) return function(ctx) return #ctx.me.drop >= num(n) end end },
  { "^if you have (%w+) or more other rear%-guards", function(n) return function(ctx)
      return #ctx:units("me", "RC", function(u) return u ~= ctx.card end) >= num(n) end end },
  { "^if you have (%w+) or more rear%-guards", function(n) return function(ctx) return #ctx:units("me", "RC") >= num(n) end end },
  { "^if your opponent has (%w+) or more rear%-guards", function(n) return function(ctx) return #ctx:units("opp", "RC") >= num(n) end end },
  { "^if this unit is boosted", function() return function(ctx)
      local b = ctx:battle() return b and b.attacker == ctx.card and b.booster ~= nil end end },
  { "^if this unit is attacking a vanguard", function() return function(ctx) return ctx:attackingVanguard() end end },
  { "^if the attacked unit is a vanguard", function() return function(ctx) return ctx:attackingVanguard() end end },
  { "^if this unit is in the front row", function() return function(ctx) return ctx.card.zone == "field" and ctx.game:isFront(ctx.me, ctx.card.circle) end end },
  { "^if this unit is in the back row", function() return function(ctx) return ctx.card.zone == "field" and not ctx.game:isFront(ctx.me, ctx.card.circle) end end },
  { "^if you have a g unit on your vanguard circle", function() return function(ctx) local v = ctx:vanguard() return v and v.def.type == "g" end end },
  { "^if you have a face up g guardian in your g zone", function() return function(ctx)
      for _, c in ipairs(ctx.me.gzone) do if c.faceUp and c.def.gguardian then return true end end return false end end },
  { "^if you have no cards in your hand", function() return function(ctx) return #ctx.me.hand == 0 end end },
}

local function parseCondition(l, o)
  -- name conditions need the original text for the quoted name
  local s, e = l:find('^if you have a vanguard with "[^"]+" in its card name')
  if not s then s, e = l:find('^if your vanguard has "[^"]+" in its card name') end
  if s then
    local name = o:sub(s, e):match('"([^"]+)"')
    return function(ctx) local v = ctx:vanguard() return v and v.def.name:find(name, 1, true) ~= nil end, l:sub(e + 1), o:sub(e + 1)
  end
  s, e = l:find('^if your vanguard is "[^"]+"')
  if s then
    local name = o:sub(s, e):match('"([^"]+)"')
    return function(ctx) local v = ctx:vanguard() return v and v.def.name == name end, l:sub(e + 1), o:sub(e + 1)
  end
  s, e = l:find('^if you have a rear%-guard with "[^"]+" in its card name')
  if s then
    local name = o:sub(s, e):match('"([^"]+)"')
    return function(ctx) return #ctx:units("me", "RC", function(u) return u.def.name:find(name, 1, true) ~= nil end) > 0 end, l:sub(e + 1), o:sub(e + 1)
  end
  for _, cp in ipairs(COND) do
    local s2, e2, cap = l:find(cp[1])
    if s2 then return cp[2](cap), l:sub(e2 + 1), o:sub(e2 + 1) end
  end
  return nil
end

---------------------------------------------------------------------------
-- effects: each matcher returns step(ctx) and how many chars it consumed
---------------------------------------------------------------------------
local function unitsFrom(where)
  -- "rear-guards", "units", "front row units", "back row rear-guards", "other rear-guards"
  if where:find("front row") then return where:find("rear") and "frontRC" or "front" end
  if where:find("back row") then return "back" end
  if where:find("rear") then return "RC" end
  if where:find("vanguard") then return "VC" end
  return "field"
end
local function listUnits(ctx, who, where, other)
  local base = where
  if where == "frontRC" then base = "front" end
  return ctx:units(who, base, function(u)
    if other and u == ctx.card then return false end
    if where == "frontRC" and u.circle == "VC" then return false end
    return true
  end)
end

local EFFECTS = {}
-- "{UPTO}" in a pattern registers two variants; build gets caps.upto
local function E(pat, build)
  if pat:find("{UPTO}", 1, true) then
    local p1 = pat:gsub("{UPTO}", "up to ")
    local p2 = pat:gsub("{UPTO}", "")
    EFFECTS[#EFFECTS + 1] = { pat = p1, build = build, upto = true }
    EFFECTS[#EFFECTS + 1] = { pat = p2, build = build, upto = false }
  else
    EFFECTS[#EFFECTS + 1] = { pat = pat, build = build, upto = false }
  end
end

-- "<subject> get(s) <stats> [until ...]"
local function statSubject(subjectPat, pick)
  E(subjectPat .. " gets? ", function(l, o, caps)
    local stats, rest = parseStats(l)
    if not stats then return nil end
    local dur, rest2 = parseDuration(rest)
    return function(ctx)
      local u = pick(ctx, caps)
      ctx._last = u
      applyStats(ctx, u, stats, dur or "turn")
    end, #l - #rest2
  end)
end
-- "..., and it gets ..." refers to the unit(s) named just before
statSubject("^it", function(ctx) return ctx._last or ctx.card end)
statSubject("^they", function(ctx) return ctx._last end)
statSubject("^that unit", function(ctx) return ctx._last or ctx.card end)
statSubject("^this unit", function(ctx) return ctx.card end)
statSubject("^this card", function(ctx) return ctx.card end)
statSubject("^your vanguard", function(ctx) return ctx:vanguard() end)
statSubject("^the boosted unit", function(ctx) return ctx.ev and ctx.ev.boosted or (ctx:battle() and ctx:battle().attacker) end)
statSubject("^the unit this unit boosted", function(ctx) return ctx.ev and ctx.ev.boosted or (ctx:battle() and ctx:battle().attacker) end)
statSubject("^the attacking unit", function(ctx) return ctx:battle() and ctx:battle().attacker end)
statSubject("^all of your front row units", function(ctx) return ctx:units("me", "front") end)
statSubject("^your front row units", function(ctx) return ctx:units("me", "front") end)
statSubject("^all of your rear%-guards", function(ctx) return ctx:units("me", "RC") end)
statSubject("^all of your back row rear%-guards", function(ctx) return ctx:units("me", "back") end)
statSubject("^all of your units", function(ctx) return ctx:units("me", "field") end)
statSubject("^all your units", function(ctx) return ctx:units("me", "field") end)
statSubject("^all your rear%-guards", function(ctx) return ctx:units("me", "RC") end)
local function frontRGs(ctx) return ctx:units("me", "front", function(u) return u.circle ~= "VC" end) end
statSubject("^your front row rear%-guards", frontRGs)
statSubject("^all of your front row rear%-guards", frontRGs)
statSubject("^all your front row units", function(ctx) return ctx:units("me", "front") end)

-- "choose [up to] N of your <units>, and it/they get(s) <stats> [until ...]"
E("^choose {UPTO}(%w+) of your ([%w%s%-]-),%s*a?n?d?%s*%w+ gets? ", function(l, o, caps)
  local upto, n, where = caps.upto, num(caps[1]), caps[2]
  if not n or where:find("opponent") then return nil end
  local other = where:find("^other ") ~= nil
  local stats, rest = parseStats(l)
  if not stats then return nil end
  local dur, rest2 = parseDuration(rest)
  local zone = unitsFrom(where)
  return function(ctx)
    local list = listUnits(ctx, "me", zone, other)
    local pick = ctx:choose(list, upto and 0 or math.min(n, #list), n, "Choose " .. (upto and "up to " or "") .. n .. " of your " .. where)
    ctx._last = pick
    applyStats(ctx, pick, stats, dur or "turn")
  end, #l - #rest2
end)

E("^draw (%w+) cards?", function(l, o, caps)
  local n = num(caps[1]) if not n then return nil end
  return function(ctx) ctx:draw(n) end, 0
end)
E("^counter charge ?%(?(%w+)%)?", function(l, o, caps) local n = num(caps[1]) return function(ctx) ctx:counterCharge(n) end, 0 end)
E("^soul charge ?%(?(%w+)%)?", function(l, o, caps) local n = num(caps[1]) return function(ctx) ctx:soulCharge(n) end, 0 end)
E("^energy charge ?%(?(%w+)%)?", function(l, o, caps) local n = num(caps[1]) return function(ctx) ctx:energyCharge(n) end, 0 end)
E("^stand this unit", function() return function(ctx) ctx:stand(ctx.card) end, 0 end)
E("^retire this unit", function() return function(ctx) ctx.game:retire(ctx.card) end, 0 end)
E("^put this unit into your soul", function() return function(ctx) if ctx.card.zone == "field" then ctx.game:move(ctx.card, "soul") end end, 0 end)

-- retire opponent's rear-guards
local function retireOpp(caps)
  local upto, n, filterText = caps.upto, num(caps[1]), caps[2] or ""
  if not n then return nil end
  local filter = parseFilter(filterText, filterText)
  return function(ctx)
    local t = ctx:chooseUnits({ who = "opp", where = "RC", min = upto and 0 or 1, max = n, filter = filter,
      prompt = "Retire " .. (upto and "up to " or "") .. n .. " of your opponent's rear-guards" })
    ctx:retire(t)
  end
end
E("^choose {UPTO}(%w+) of your opponent's ([%w%s]-)rear%-guards?,? and retire %w+", function(l, o, caps) return retireOpp(caps), 0 end)
E("^retire {UPTO}(%w+) of your opponent's ([%w%s]-)rear%-guards?", function(l, o, caps) return retireOpp(caps), 0 end)
E("^your opponent chooses (%w+) of their rear%-guards?,? and retires %w+", function(l, o, caps)
  local n = num(caps[1]) if not n then return nil end
  return function(ctx)
    local t = ctx:chooseUnits({ who = "opp", where = "RC", min = 1, max = n, chooser = ctx.opp, resist = false,
      prompt = "Choose " .. n .. " of your rear-guards to retire" })
    ctx:retire(t)
  end, 0
end)

-- look at the top N cards ... put into hand / call ... rest
local function lookTopBuild(nIndex)
  return function(l, o, caps)
    local n = num(caps[nIndex]) if not n then return nil end
    -- the rest of the sentence describes what to take and where the rest goes
    local sentence = l:match("^[^%.]*")
    local osent = o:sub(1, #sentence)
    local max = num(sentence:match("choose up to (%w+)") or sentence:match("search for up to (%w+)") or sentence:match("choose (%w+)")) or 1
    local to = sentence:find("call it") and "call" or (sentence:find("into your soul") and "soul") or "hand"
    local rest = sentence:find("rest into your drop") and "drop" or (sentence:find("rest into your soul") and "soul") or "bottom"
    local fpart = sentence:match("choose up to %w+ (.-) from among them") or sentence:match("search for up to %w+ (.-) from among them")
      or sentence:match("choose %w+ (.-) from among them") or ""
    local fs = sentence:find(fpart, 1, true)
    local filter = parseFilter(fpart, fs and osent:sub(fs, fs + #fpart - 1) or fpart)
    return function(ctx)
      ctx:lookTop(n, { max = max, to = to, rest = rest, filter = filter, prompt = "Look at the top " .. n .. " cards" .. osent })
    end, #sentence
  end
end
E("^look at the top (%w+) cards? of your deck", lookTopBuild(1))
E("^look at (%w+) cards? from the top of your deck", lookTopBuild(1))
E("^search your deck for {UPTO}(%w+) ([^,%.]-)cards?", function(l, o, caps)
  local n = num(caps[1]) if not n then return nil end
  local sentence = l:match("^[^%.]*")
  local osent = o:sub(1, #sentence)
  local filter = parseFilter(caps[2] or "", caps[2] or "")
  local to = sentence:find("call it") and "call" or "hand"
  return function(ctx) ctx:search({ max = n, to = to, filter = filter, prompt = "Search your deck" .. osent }) end, #sentence
end)
-- "call up to N unit cards from your soul/drop/hand to (RC)"
E("^call {UPTO}(%w+) ([^,%.]-)cards? from your (%a+) to %(rc%)", function(l, o, caps)
  local upto, n, zone = caps.upto, num(caps[1]), caps[3]
  if not n or not (zone == "soul" or zone == "drop" or zone == "hand") then return nil end
  local f = parseFilter(caps[2] or "", caps[2] or "")
  return function(ctx)
    ctx:callFrom(zone, function(c) return ctx.game:isUnitCard(c) and (not f or f(c)) end, upto and 0 or 1, n)
  end, 0
end)
-- choose from drop
E("^choose {UPTO}(%w+) ([^,%.]-)cards? from your drop,? and ([^,%.]+)", function(l, o, caps)
  local upto, n, what = caps.upto, num(caps[1]), caps[3]
  if not n then return nil end
  local call = what:find("^call") ~= nil
  if not call and not what:find("into your hand") then return nil end
  local filter = parseFilter(caps[2] or "", caps[2] or "")
  return function(ctx)
    local list = {}
    for _, c in ipairs(ctx.me.drop) do
      if (not filter or filter(c)) and (not call or ctx.game:isUnitCard(c)) then list[#list + 1] = c end
    end
    local pick = ctx:choose(list, upto and 0 or math.min(n, #list), n, "Choose from your drop")
    for _, c in ipairs(pick) do
      if call then ctx:call(c) else ctx:toHand(c) ctx:log(ctx.me.name .. " returns " .. c.def.name .. " to hand.") end
    end
  end, 0
end)
-- "this unit cannot be hit until end of that battle" / restrict guard
local function guardBan(l, o, caps)
  local g = tonumber(caps[1])
  local used = 0
  for _, t in ipairs({ " for that battle", " until end of that battle", " until end of the battle" }) do
    if l:sub(1, #t) == t then used = #t break end
  end
  return function(ctx) ctx:restrictGuard(g) end, used
end
E("^your opponent cannot call grade (%d) or greater cards? from hand to %(gc%)", guardBan)
E("^your opponent cannot call grade (%d) or greater cards? from their hand to %(gc%)", guardBan)

-- run every effect clause; returns steps and the unparsed remainder (original case)
local function parseEffects(l, o)
  local steps = {}
  while true do
    local before = #l
    l = startsAfterJoin(l)
    o = o:sub(#o - #l + 1)
    if l == "" then break end
    -- optional "you may" in front of an effect: ask before that step
    local may = false
    if l:find("^you may ") then
      may = true
      l, o = l:sub(9), o:sub(9)
    end
    local done = false
    for _, ef in ipairs(EFFECTS) do
      local s, e = l:find(ef.pat)
      local caps = s and { l:match(ef.pat) } or {}
      caps.upto = ef.upto
      if s then
        local step, used = ef.build(l:sub(e + 1), o:sub(e + 1), caps)
        if step then
          local consumed = e + (used or 0)
          local text = o:sub(1, consumed)
          if may then
            local inner = step
            step = function(ctx) if ctx:yesno("Do you want to: " .. text .. "?") then inner(ctx) end end
          end
          steps[#steps + 1] = step
          l, o = l:sub(consumed + 1), o:sub(consumed + 1)
          done = true
          break
        end
      end
    end
    if not done then return steps, trim(o) end
    if #l == before then return steps, trim(o) end
  end
  return steps, nil
end

---------------------------------------------------------------------------
-- AUTO timings
---------------------------------------------------------------------------
local function evTargetVC(ctx, ev) return ev.target and ev.target.circle == "VC" end
local TIMINGS = {
  { "^when this unit is placed on %(rc%) from hand", { on = "placed", zones = { "RC" }, filter = function(ctx, ev) return ev.from == "hand" end } },
  { "^when this unit is placed on %(vc%) or %(rc%)", { on = "placed", zones = { "VC", "RC" } } },
  { "^when this unit is placed on %(rc%) or %(vc%)", { on = "placed", zones = { "VC", "RC" } } },
  { "^when this unit is placed on %(vc%)", { on = "placed", zones = { "VC" } } },
  { "^when this unit is placed on %(rc%)", { on = "placed", zones = { "RC" } } },
  { "^when this unit is placed on %(gc%)", { on = "placed", zones = { "GC" } } },
  { "^when placed on %(gc%)", { on = "placed", zones = { "GC" } } },
  { "^when this unit is placed", { on = "placed" } },
  { "^when placed", { on = "placed" } },
  { "^when your other rear%-guard is placed", { on = "placed", any = true, zones = { "VC", "RC" }, filter = function(ctx, ev)
      return ev.card and ev.card ~= ctx.card and ev.card.owner == ctx.card.owner and ev.card.zone == "field" and ev.card.circle ~= "VC" end } },
  { "^when another of your rear%-guards is placed", { on = "placed", any = true, zones = { "VC", "RC" }, filter = function(ctx, ev)
      return ev.card and ev.card ~= ctx.card and ev.card.owner == ctx.card.owner and ev.card.zone == "field" and ev.card.circle ~= "VC" end } },
  { "^when your vanguard attacks", { on = "attack", any = true, filter = function(ctx, ev)
      return ev.card and ev.card.owner == ctx.card.owner and ev.card.circle == "VC" end } },
  { "^when your rear%-guard attacks", { on = "attack", any = true, filter = function(ctx, ev)
      return ev.card and ev.card.owner == ctx.card.owner and ev.card.circle ~= "VC" end } },
  { "^when this unit is called to %(rc%)", { on = "called", zones = { "RC" } } },
  { "^when this unit is rode upon", { on = "rode_upon", zones = { "soul" } } },
  { "^when this card is rode upon", { on = "rode_upon", zones = { "soul" } } },
  { "^when this unit attacks a vanguard", { on = "attack", filter = evTargetVC } },
  { "^when this unit attacks", { on = "attack" } },
  { "^when this unit boosts a vanguard", { on = "boost", filter = function(ctx) return ctx:attackingVanguard() end } },
  { "^when this unit boosts", { on = "boost" } },
  { "^when your vanguard is attacked", { on = "attacked", any = true, filter = function(ctx, ev)
      return ev.card and ev.card.owner == ctx.card.owner and ev.card.circle == "VC" end } },
  { "^when this unit is attacked", { on = "attacked" } },
  { "^at the start of the game", { on = "game_start", zones = { "crest", "VC" } } },
  { "^when this unit is boosted", { on = "boosted" } },
  { "^when this unit's attack hits a vanguard", { on = "hit", filter = evTargetVC } },
  { "^when this unit's attack hits", { on = "hit" } },
  { "^when this unit's attack does not hit", { on = "not_hit" } },
  { "^when this unit intercepts", { on = "intercept", zones = { "GC" } } },
  { "^at the end of the battle that this unit attacked", { on = "battle_end" } },
  { "^at the end of the battle this unit attacked", { on = "battle_end" } },
  { "^at the end of the battle that this unit boosted", { on = "battle_end", any = true,
      filter = function(ctx) local b = ctx:battle() return b and b.booster == ctx.card end } },
  { "^when this unit is retired", { on = "retired", zones = { "drop" } } },
  { "^when this unit is put into the drop from %(rc%)", { on = "retired", zones = { "drop" } } },
  { "^at the beginning of your ride phase", { on = "ride_phase", my = true } },
  { "^at the start of your ride phase", { on = "ride_phase", my = true } },
  { "^at the beginning of your main phase", { on = "main_phase", my = true } },
  { "^at the start of your main phase", { on = "main_phase", my = true } },
  { "^at the beginning of your battle phase", { on = "battle_phase", my = true } },
  { "^at the start of your battle phase", { on = "battle_phase", my = true } },
  { "^at the beginning of your turn", { on = "turn_start", my = true } },
  { "^at the start of your turn", { on = "turn_start", my = true } },
  { "^at the end of your turn", { on = "end_phase", my = true } },
  { "^at the end of your opponent's turn", { on = "end_phase", opp = true } },
  { "^at the end of the turn", { on = "end_phase" } },
  { "^at the end of your opponent's turn", { on = "end_phase", opp = true } },
}

local ZONE_OF = { crest = "crest", vc = "VC", rc = "RC", gc = "GC", soul = "soul", drop = "drop", hand = "hand", ["g zone"] = "gzone",
  ["damage zone"] = "damage", ["bind zone"] = "bind" }

-- the four library abilities the importer already recognised, matched first
local function libraryAbility(l)
  if l:find("cannot be hit") and l:find("discard") and (l:find("%(gc%)") or l:find("when placed")) then return L.perfectGuard() end
  if l:find("rode upon") and l:find("went second") and l:find("draw") then return L.starterDraw() end
  if l:find("forerunner") then return L.forerunner() end
  if l:find("rode upon") and l:find("call this card to %(rc%)") or (l:find("rode upon") and l:find("call this card to a rear%-guard circle")) then
    return L.rideCall()
  end
  return nil
end

-- one block of text -> ability, status ("full"|"partial"|"none"), note
local function compileBlock(kind, o)
  local l = o:lower()
  local lib = libraryAbility(l)
  if lib then return lib, "full" end
  local ab = { type = kind, text = trim(o) }
  -- header: zones, 1/Turn, until the first ":" (or the start of the body)
  local zones = {}
  while true do
    l = l:gsub("^%s+", "")
    o = o:sub(#o - #l + 1)
    local z = l:match("^%((%a[%a ]-)%)")
    local zs = l:match("^%(([%a/ ]+)%)")
    if zs and zs:find("/") then
      for part in zs:gmatch("[^/]+") do if ZONE_OF[trim(part)] then zones[#zones + 1] = ZONE_OF[trim(part)] end end
      l, o = l:sub(#zs + 3), o:sub(#zs + 3)
    elseif z and ZONE_OF[z] then
      zones[#zones + 1] = ZONE_OF[z]
      l, o = l:sub(#z + 3), o:sub(#z + 3)
    elseif l:find("^%[1/turn%]") then
      ab.once = true
      l, o = l:sub(9), o:sub(9)
    elseif l:find("^%[[^%]]*%]") and not l:find("^%[power") and not l:find("^%[critical") then
      -- other header tags we do not model ([Stride], [Double]...): keep going
      local tag = l:match("^(%b[])")
      l, o = l:sub(#tag + 1), o:sub(#tag + 1)
    elseif l:find("^:") then
      l, o = l:sub(2), o:sub(2)
      break
    else
      break
    end
  end
  if #zones > 0 then ab.zones = zones end
  -- reminder text in parentheses
  local function stripReminders(s)
    return (s:gsub("%b()", function(p) if p:find(" ") then return string.rep(" ", #p) end end))
  end
  l = stripReminders(l)
  o = stripReminders(o)
  -- "Limit Break 4:" / "Generation Break 2:" in front of the timing
  local conds = {}
  while true do
    local n
    local s0, e0 = l:find("^%s*%[1/turn%]%s*")
    if s0 then ab.once = true l, o = l:sub(e0 + 1), o:sub(e0 + 1) end
    local s1, e1, cap = l:find("^%s*limit break (%d)%s*:?")
    if s1 then n = tonumber(cap) conds[#conds + 1] = function(ctx) return ctx:lb(n) end
    else
      s1, e1, cap = l:find("^%s*generation break (%d)%s*:?")
      if s1 then n = tonumber(cap) conds[#conds + 1] = function(ctx) return ctx:gb(n) end end
    end
    if not s1 and not s0 then break end
    if s1 then l, o = l:sub(e1 + 1), o:sub(e1 + 1) end
  end
  l = l:gsub("^%s+", "")
  o = o:sub(#o - #l + 1)
  -- cost: "COST [ ... ]"
  local cs, ce = l:find("cost ?%b[]")
  if cs then
    local inner = l:sub(cs, ce):match("%[(.*)%]")
    local cost = parseCost(inner)
    if not cost then return nil, "none", "cost not understood: " .. o:sub(cs, ce) end
    ab.cost = cost
    l = l:sub(1, cs - 1) .. "," .. l:sub(ce + 1)
    o = o:sub(1, cs - 1) .. "," .. o:sub(ce + 1)
  end
  -- keyword reminders printed before the timing ("G Guardian.")
  for _, kw in ipairs({ "^g guardian%.%s*", "^sentinel%.%s*" }) do
    local s1, e1 = l:find(kw)
    if s1 then l, o = l:sub(e1 + 1), o:sub(e1 + 1) end
  end
  -- timing (AUTO)
  if kind == "AUTO" then
    local found
    for _, t in ipairs(TIMINGS) do
      local s, e = l:find(t[1])
      if s then
        found = t[2]
        l, o = l:sub(e + 1), o:sub(e + 1)
        break
      end
    end
    if not found then return nil, "none", "timing not understood" end
    ab.on = found.on
    if found.zones and not ab.zones then ab.zones = found.zones end
    if found.zones and ab.zones and found.on == "placed" and not found.any then ab.zones = found.zones end
    if found.any then ab.any = true end
    if found.filter then ab.filter = found.filter end
    if found.my then conds[#conds + 1] = function(ctx) return ctx:myTurn() end end
    if found.opp then conds[#conds + 1] = function(ctx) return ctx:oppTurn() end end
    if found.on == "placed" and ab.zones and ab.zones[1] == "GC" and not ab.filter then
      ab.filter = function(ctx, ev) return ev.by == "guard" or ev.by == nil end
    end
  end
  -- conditions
  local unknownCond
  while true do
    l = startsAfterJoin(l)
    o = o:sub(#o - #l + 1)
    local fn, l2, o2 = parseCondition(l, o)
    if fn then
      conds[#conds + 1] = fn
      l, o = l2, o2
    elseif l:find("^if ") then
      -- condition we cannot check: keep it as text and let the player decide
      local clause = l:match("^(if [^,]-),")
      if not clause then break end
      unknownCond = o:sub(1, #clause)
      l, o = l:sub(#clause + 1), o:sub(#clause + 1)
    else
      break
    end
  end
  if #conds > 0 then
    ab.condition = function(ctx)
      for _, c in ipairs(conds) do if not c(ctx) then return false end end
      return true
    end
  end
  if kind == "CONT" then
    -- "this unit gets [Power]+5000" / "all of your front row units get ..." while the conditions hold
    local stats, rest
    local subj
    for _, sp in ipairs({ { "^this unit gets ", "self" }, { "^all of your front row units get ", "front" },
      { "^your front row units get ", "front" }, { "^all of your rear%-guards get ", "RC" }, { "^all of your units get ", "field" } }) do
      local s, e = l:find(sp[1])
      if s then stats, rest = parseStats(l:sub(e + 1)) subj = sp[2] break end
    end
    if not stats or trim(rest) ~= "" or unknownCond then return nil, "none", "continuous effect not understood" end
    local mods = {}
    for k, v in pairs(stats) do mods[k] = v end
    if subj == "self" then
      ab.self = mods
    else
      ab.aura = function(ctx, u)
        if u.owner ~= ctx.card.owner or u.zone ~= "field" then return nil end
        if subj == "RC" and u.circle == "VC" then return nil end
        if subj == "front" and not ctx.game:isFront(ctx.me, u.circle) then return nil end
        return mods
      end
    end
    return ab, "full"
  end
  -- effects
  local steps, leftover = parseEffects(l, o)
  if #steps == 0 and not leftover then leftover = "" end
  local manualText = leftover and leftover ~= "" and leftover or nil
  if unknownCond then ab.optional = true end
  ab.effect = function(ctx)
    if unknownCond then ctx:log("  (check yourself: " .. unknownCond .. ")") end
    for _, st in ipairs(steps) do st(ctx) end
    if manualText then
      ctx.game:log("  >> Finish by hand with the Manual panel: " .. manualText)
      if ctx.game.listeners.manual then ctx.game.listeners.manual(ctx.card, manualText) end
    end
  end
  if manualText or unknownCond then
    ab.manual = manualText or unknownCond
    if kind == "AUTO" and not ab.cost then ab.optional = true end
    return ab, "partial", manualText and ("finish by hand: " .. manualText) or ("condition not checked: " .. unknownCond)
  end
  return ab, "full"
end

-- split the text into blocks and compile each. Returns abilities, report
-- report = { full = n, partial = n, none = n, notes = { ... } }
function TP.compile(text)
  local o = TP.normalize(text or "")
  local l = o:lower()
  local marks = {}
  for _, tag in ipairs({ "auto", "act", "cont" }) do
    local init = 1
    while true do
      local s, e = l:find("%[" .. tag .. "%]", init)
      if not s then break end
      marks[#marks + 1] = { s = s, e = e, kind = tag:upper() }
      init = e + 1
    end
  end
  table.sort(marks, function(a, b) return a.s < b.s end)
  local abilities, report = {}, { full = 0, partial = 0, none = 0, notes = {} }
  for i, m in ipairs(marks) do
    local stop = marks[i + 1] and marks[i + 1].s - 1 or #o
    local body = o:sub(m.e + 1, stop)
    local ab, status, note = compileBlock(m.kind, body)
    report[status] = report[status] + 1
    if note then report.notes[#report.notes + 1] = "[" .. m.kind .. "] " .. note end
    if ab then abilities[#abilities + 1] = ab end
  end
  return abilities, report
end

return TP
