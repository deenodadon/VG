-- Bridge between the Rust app and the rules engine (src/engine, src/cards).
-- Everything crosses the boundary as JSON text, which is also what the
-- network protocol sends between host and client.
local G = require("engine.game")
require("engine.flow")
local D = require("engine.decks")
local Bot = require("engine.bot")
local DB = require("cards")
local L = require("cards.lib")
local TP = require("cards.textparse")

local B = {}

---------------------------------------------------------------------------
-- minimal JSON encoder (tables with keys 1..n are arrays; B.obj marks maps)
---------------------------------------------------------------------------
local OBJ = setmetatable({}, { __mode = "k" })
local function obj(t) OBJ[t] = true return t end
B.obj = obj

local function isArray(t)
  if OBJ[t] then return false end
  local n = 0
  for k in pairs(t) do
    if type(k) ~= "number" or k < 1 or k % 1 ~= 0 then return false end
    n = n + 1
  end
  for i = 1, n do if t[i] == nil then return false end end
  return true
end

local ESC = { ['"'] = '\\"', ['\\'] = '\\\\', ['\b'] = '\\b', ['\f'] = '\\f', ['\n'] = '\\n', ['\r'] = '\\r', ['\t'] = '\\t' }
local function encode(v, out)
  local t = type(v)
  if t == "nil" then out[#out + 1] = "null"
  elseif t == "boolean" then out[#out + 1] = v and "true" or "false"
  elseif t == "number" then
    if v ~= v or v == math.huge or v == -math.huge then out[#out + 1] = "0"
    elseif v % 1 == 0 and v > -1e15 and v < 1e15 then out[#out + 1] = string.format("%d", v)
    else out[#out + 1] = string.format("%.6g", v) end
  elseif t == "string" then
    out[#out + 1] = '"' .. v:gsub('[%c"\\]', function(c) return ESC[c] or string.format("\\u%04x", c:byte()) end) .. '"'
  elseif t == "table" then
    if isArray(v) then
      out[#out + 1] = "["
      for i, x in ipairs(v) do
        if i > 1 then out[#out + 1] = "," end
        encode(x, out)
      end
      out[#out + 1] = "]"
    else
      out[#out + 1] = "{"
      local first = true
      local keys = {}
      for k in pairs(v) do if type(k) == "string" or type(k) == "number" then keys[#keys + 1] = k end end
      table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
      for _, k in ipairs(keys) do
        local x = v[k]
        if type(x) ~= "function" and type(x) ~= "userdata" and type(x) ~= "thread" then
          if not first then out[#out + 1] = "," end
          first = false
          encode(tostring(k), out)
          out[#out + 1] = ":"
          encode(x, out)
        end
      end
      out[#out + 1] = "}"
    end
  else
    out[#out + 1] = "null"
  end
end
function B.json(v)
  local out = {}
  encode(v, out)
  return table.concat(out)
end

---------------------------------------------------------------------------
-- card database
---------------------------------------------------------------------------
local DEF_FIELDS = { "id", "name", "grade", "power", "shield", "critical", "skill", "trigger", "type", "nation",
  "clan", "race", "text", "image", "gift", "persona", "sentinel", "gguardian", "format", "unscripted", "triggerPower" }

local function defOut(d)
  local o = obj({})
  for _, k in ipairs(DEF_FIELDS) do
    if d[k] ~= nil and type(d[k]) ~= "function" and type(d[k]) ~= "table" then o[k] = d[k] end
  end
  if d.textReport then o.notes = d.textReport.notes end
  return o
end

-- every card the engine knows, for the deck builder
function B.cards()
  local list = {}
  for id, d in pairs(DB) do
    if not d.pseudo and id ~= "PROTECT" and id ~= "ENERGY_GENERATOR" then list[#list + 1] = defOut(d) end
  end
  table.sort(list, function(a, b) return a.id < b.id end)
  return B.json(list)
end

-- add cards scraped from the official site (JSON list of defs). Abilities are
-- read from the printed text (cards/textparse.lua) like imported TTS cards.
function B.addCards(list)
  local n = 0
  for _, src in ipairs(list) do
    if src.id and src.name then
      local d = {}
      for k, v in pairs(src) do d[k] = v end
      d.abilities = nil
      if d.text and d.text:find("%S") then
        local abs, report = TP.compile(d.text)
        if #abs > 0 then d.abilities = abs end
        d.textReport = report
        d.unscripted = (report.partial + report.none) > 0 or nil
      end
      if d.type ~= "order" and d.type ~= "g" then d.type = "unit" end
      L.finish(d)
      if not DB[d.id] or DB[d.id].userCard then
        d.userCard = true
        DB[d.id] = d
        n = n + 1
      end
    end
  end
  return n
end

function B.presets()
  local list = {}
  for _, p in ipairs(D.presets) do
    list[#list + 1] = obj({ key = p.key, name = p.name, format = p.format, main = p.main, ride = p.ride or {}, g = p.g or {} })
  end
  return B.json(list)
end

-- deck = {main={ids}, ride={ids}, g={ids}}; returns JSON list of problems
function B.validate(deck, format)
  local d = { main = deck.main or {}, ride = deck.ride or {}, g = deck.g or {} }
  for _, k in ipairs({ "main", "ride", "g" }) do
    for _, id in ipairs(d[k]) do if not DB[id] then return B.json({ "Unknown card: " .. tostring(id) }) end end
  end
  return B.json(D.validate(d, DB, format))
end

-- deck list text -> JSON {deck={main,ride,g}, errors=[...]}
function B.parse(text)
  local deck, errs = D.parse(text, DB)
  return B.json(obj({ deck = obj({ main = deck.main or {}, ride = deck.ride or {}, g = deck.g or {} }), errors = errs }))
end

---------------------------------------------------------------------------
-- running a game
---------------------------------------------------------------------------
local game, co, req, events, finished, errorMsg
B.seq = 0

local function uidOf(c) return c and c.uid or nil end
local function uids(list)
  local r = {}
  for i, c in ipairs(list or {}) do r[i] = c.uid end
  return r
end

local function push(ev) events[#events + 1] = obj(ev) end

-- engine event names worth animating, with the cards they involve
local ANIM = { attack = true, boost = true, hit = true, not_hit = true, ride = true, stride = true, placed = true,
  retired = true, damage_check = true, drive_check = true, intercept = true, healed = true, moved = true,
  battle_end = true, turn_start = true }

function B.start(cfg)
  events, finished, errorMsg, req = {}, false, nil, nil
  local decks = {}
  for i = 1, 2 do
    local d = cfg.decks[i]
    decks[i] = { main = d.main or {}, ride = d.ride or {}, g = d.g or {}, player = d.name or ("Player " .. i), name = d.deckName }
  end
  game = G.new({ seed = cfg.seed or 1, format = cfg.format or "standard", db = DB, decks = decks,
    listeners = {
      log = function(msg) push({ kind = "log", text = msg }) end,
      trigger = function(p, c, t) push({ kind = "trigger", player = p.idx, card = c.uid, trigger = t }) end,
      ability = function(c, ab) push({ kind = "ability", card = c.uid, player = c.owner, atype = ab.type }) end,
      manual = function(c, text) push({ kind = "manual", card = c.uid, player = c.owner, text = text }) end,
      gameover = function(winner, reason) push({ kind = "gameover", winner = winner, text = reason }) end,
      event = function(name, ev)
        if ANIM[name] then
          push({ kind = "event", name = name, card = uidOf(ev.card), target = uidOf(ev.target), by = type(ev.by) == "table" and ev.by.uid or ev.by,
            player = ev.player, boosted = uidOf(ev.boosted), circle = ev.circle,
            persona = (name == "ride" and ev.prev and ev.from == "hand" and ev.card.def.persona and ev.prev.def.persona
              and ev.prev.def.name == ev.card.def.name) or nil })
        end
      end,
    } })
  co = coroutine.create(function() game:run() end)
  return B.step(nil)
end

local function optOut(o)
  local r = obj({ label = o.label, kind = o.kind, card = uidOf(o.card), circle = o.circle,
    row = o.row, col = o.col, short = o.short, detail = o.detail })
  if o.circles then r.circles = o.circles end
  return r
end

local function reqOut(r)
  if not r then return nil end
  local opts = {}
  for i, o in ipairs(r.options or {}) do opts[i] = optOut(o) end
  return obj({ seq = B.seq, kind = r.kind, player = r.player, prompt = r.prompt, min = r.min, max = r.max,
    phase = r.phase, standby = r.standby, private = r.private, source = uidOf(r.source), time = r.time,
    error = r.error, options = opts })
end

local function cardOut(c)
  local o = obj({ uid = c.uid, id = c.def.id, owner = c.owner, zone = c.zone, circle = c.circle,
    faceUp = c.faceUp and true or false, rest = c.rest and true or false, heart = c.heart and true or false })
  if c.zone == "field" and not c.heart then
    o.power = game:power(c)
    o.critical = game:critical(c)
    if c.circle == "GC" then o.shield = game:shield(c) end
    if c.circle == "VC" then o.drive = game:drive(c) end
  end
  if c.def.userCard or not DB[c.def.id] then o.def = defOut(c.def) end
  if c.def.pseudo then o.def = defOut(c.def) end
  return o
end

function B.view()
  local v = obj({ turn = game.turn, turnPlayer = game.turnPlayer, phase = game.phase, format = game.format,
    over = game.over, winner = game.winner, players = {}, cards = obj({}) })
  for i, p in ipairs(game.players) do
    local circles = obj({})
    for _, n in ipairs(p.circleList) do if p.circles[n] then circles[n] = p.circles[n].uid end end
    local markers = obj({})
    for n, list in pairs(p.markers) do
      local ms = {}
      for _, m in ipairs(list) do ms[#ms + 1] = obj({ clan = m.clan, t = m.t }) end
      markers[n] = ms
    end
    v.players[i] = obj({ idx = i, name = p.name, energy = p.energy, wentFirst = p.wentFirst,
      hand = uids(p.hand), deck = uids(p.deck), drop = uids(p.drop), damage = uids(p.damage), soul = uids(p.soul),
      ridedeck = uids(p.ridedeck), gzone = uids(p.gzone), trigger = uids(p.trigger), order = uids(p.order),
      gc = uids(p.gc), bind = uids(p.bind), crest = uids(p.crest), circles = circles, circleList = p.circleList,
      markers = markers, gb = game:gbCount(p) })
  end
  for uid, c in pairs(game.cards) do
    if c.zone ~= "none" then v.cards[tostring(uid)] = cardOut(c) end
  end
  local b = game.battle
  if b then
    local guards = {}
    for _, t in ipairs(b.targets) do
      guards[#guards + 1] = obj({ target = t.uid, power = game:power(t), shield = game:guardShield(t) })
    end
    v.battle = obj({ attacker = uidOf(b.attacker), booster = uidOf(b.booster), targets = uids(b.targets),
      attack = b.attacker and game:power(b.attacker) or 0, defence = guards })
  end
  return v
end

-- resume the game with an answer ({i,...} + circle) and return the next state
function B.step(ans)
  events = events or {}
  if finished then return B.state() end
  local ok, r = coroutine.resume(co, ans)
  if not ok then
    if r == G.GameOver or game.over then
      finished = true
      req = nil
    else
      finished = true
      errorMsg = tostring(r) .. "\n" .. debug.traceback(co)
      req = nil
    end
  elseif coroutine.status(co) == "dead" then
    finished = true
    req = nil
  else
    req = r
  end
  B.seq = B.seq + 1
  return B.state()
end

function B.state()
  local s = obj({ seq = B.seq, req = reqOut(req), view = B.view(), events = events, finished = finished,
    error = errorMsg })
  events = {}
  return B.json(s)
end

-- the practice bot's answer to the current request (JSON {ans=[..], circle=})
function B.botAnswer()
  if not req or req.kind == "wait" or not req.options then return "null" end
  local a = Bot.decide(game, req, game.rng)
  local list = {}
  for i, x in ipairs(a) do list[i] = x end
  return B.json(obj({ ans = list, circle = a.circle }))
end

return B
