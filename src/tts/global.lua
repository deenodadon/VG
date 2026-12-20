--[[ Cardfight!! Vanguard - automated Tabletop Simulator table.
     This is the TTS side: it draws the board, spawns/moves card objects to
     mirror the rules engine, shows each player their prompts, highlights
     what can be used right now, and turns clicks / drag-and-drop into answers.
     All rules live in engine/*.lua (tested headlessly with lua5.2). ]]

local U = require("engine.util")
local G = require("engine.game")
require("engine.flow")
local D = require("engine.decks")
local Bot = require("engine.bot")
local DB = require("cards")

---------------------------------------------------------------------------
-- configuration
---------------------------------------------------------------------------
IMAGE_BASE = "https://raw.githubusercontent.com/deenodadon/VG/claude/optimistic-cerf-6rrf7z/assets/cards/"
SEATS = { "White", "Red" }          -- player 1 / player 2 seat colours
YAW = { 180, 0 }                    -- card rotation so each player reads their own cards
local HL = { action = { 0.2, 1, 0.3 }, standby = { 1, 0.85, 0 }, select = { 0.2, 0.8, 1 }, picked = { 1, 0.2, 0.9 } }

---------------------------------------------------------------------------
-- state
---------------------------------------------------------------------------
local game, co = nil, nil
local req = nil              -- current decision request
local picked = {}            -- multi-select: option index -> true
local reqSeq = 0             -- increases with every new prompt; stale clicks are ignored
local advancing = false
local objs = {}              -- uid -> TTS object
local lastTf = {}            -- uid -> cached target key
local inHand = {}            -- uid -> true when sent to hand
local labels = {}            -- key -> 3D text object
local TABLE_Y = 1.0
CARD_Y = nil                 -- top of the mat (set once it has loaded)
local lobby = { format = "standard", deck = { "flame", "radiant" }, text = { "", "" }, solo = false, bot = false }
local viewer = {}            -- colour -> {title, lines}
local errorMsg = nil
local manualOpen = {}       -- colour -> true when the Manual panel is open

---------------------------------------------------------------------------
-- board geometry (player 1 coordinates; player 2 is mirrored)
---------------------------------------------------------------------------
local CIRCLE_POS = {
  VC = { 0, -6.0 }, FL = { -4.5, -6.0 }, FR = { 4.5, -6.0 },
  BL = { -4.5, -10.2 }, BC = { 0, -10.2 }, BR = { 4.5, -10.2 },
  A1 = { -9, -6.0 }, A2 = { 9, -6.0 }, A3 = { -9, -10.2 }, A4 = { 9, -2.0 },
  GC = { 0, -2.0 },
}
local ZONE_POS = {
  deck = { 13.5, -10.2 }, drop = { 13.5, -6.0 }, soul = { 9, -10.2 }, order = { 13.5, -2.0 },
  damage = { -13.5, -3.6 }, trigger = { -9, -2.0 }, ridedeck = { 17.5, -3.6 }, gzone = { -17.5, -10.2 },
  gfaceup = { -17.5, -2.4 },
}

local function world(pidx, xz, dy)
  local x, z = xz[1], xz[2]
  if pidx == 2 then x, z = -x, -z end
  return { x, (CARD_Y or (TABLE_Y + 0.25)) + 0.03 + (dy or 0), z }
end

local function seatOf(pidx) return SEATS[pidx] end
local function pidxOf(color)
  for i, c in ipairs(SEATS) do if c == color then return i end end
  return nil
end

---------------------------------------------------------------------------
-- card objects
---------------------------------------------------------------------------
local function faceURL(def)
  if def.image and def.image:find("^https?://") then return def.image end
  if def.image and def.image:find("^file:") then return def.image end
  return IMAGE_BASE .. (def.image or def.id) .. ".png"
end

local function cardData(c)
  return {
    Name = "CardCustom",
    Transform = { posX = 0, posY = 3, posZ = 0, rotX = 0, rotY = 180, rotZ = 0, scaleX = 1, scaleY = 1, scaleZ = 1 },
    Nickname = c.def.name, Description = c.def.text or "", GMNotes = "vg:" .. c.uid,
    Locked = true, Grid = false, Snap = false, Tooltip = true, HideWhenFaceDown = true, Hands = true,
    CardID = 100, SidewaysCard = false,
    CustomDeck = { ["1"] = { FaceURL = faceURL(c.def), BackURL = IMAGE_BASE .. "back.png",
      NumWidth = 1, NumHeight = 1, BackIsHidden = true, UniqueBack = false, Type = 0 } },
  }
end

local function uidOf(obj)
  local n = obj and obj.getGMNotes and obj.getGMNotes() or ""
  local s = n:match("^vg:(%d+)$")
  return s and tonumber(s) or nil
end

-- where should card c be? returns {pos, rot, hand=bool} or nil (not shown)
local function layout(c)
  local p = game.players[c.owner]
  local yaw = YAW[c.owner]
  local face = c.faceUp and 0 or 180
  if c.zone == "hand" then return { hand = true } end
  if c.zone == "field" then
    if c.heart then
      return { pos = world(c.owner, CIRCLE_POS.VC, -0.02), rot = { 0, yaw + 15, 0 } }
    end
    if c.circle == "GC" then
      local i = U.indexOf(p.gc, c) or 1
      local n = #p.gc
      local off = (i - (n + 1) / 2) * 2.6
      local xz = { CIRCLE_POS.GC[1] + off, CIRCLE_POS.GC[2] }
      return { pos = world(c.owner, xz), rot = { 0, yaw + (c.rest and 90 or 0), 0 } }
    end
    return { pos = world(c.owner, CIRCLE_POS[c.circle] or { 0, 0 }, 0.04),
      rot = { 0, yaw + (c.rest and 90 or 0), 0 } }
  end
  if c.zone == "damage" then
    local i = U.indexOf(p.damage, c) or 1
    local xz = { ZONE_POS.damage[1], ZONE_POS.damage[2] - (i - 1) * 1.35 }
    return { pos = world(c.owner, xz, i * 0.01), rot = { 0, yaw + 90, face } }
  end
  if c.zone == "drop" then
    local i = U.indexOf(p.drop, c) or 1
    return { pos = world(c.owner, ZONE_POS.drop, i * 0.02), rot = { 0, yaw, 0 } }
  end
  if c.zone == "order" then
    local i = U.indexOf(p.order, c) or 1
    local xz = { ZONE_POS.order[1], ZONE_POS.order[2] + (i - 1) * 0.6 }
    return { pos = world(c.owner, xz, i * 0.02), rot = { 0, yaw + (c.rest and 90 or 0), 0 } }
  end
  if c.zone == "trigger" then
    local i = U.indexOf(p.trigger, c) or 1
    return { pos = world(c.owner, { ZONE_POS.trigger[1] - (i - 1) * 2.5, ZONE_POS.trigger[2] }, 0.1), rot = { 0, yaw, 0 } }
  end
  if c.zone == "ridedeck" then
    local i = U.indexOf(p.ridedeck, c) or 1
    local xz = { ZONE_POS.ridedeck[1], ZONE_POS.ridedeck[2] - (i - 1) * 1.6 }
    return { pos = world(c.owner, xz, i * 0.01), rot = { 0, yaw, 180 } }
  end
  if c.zone == "gzone" then
    if c.faceUp then
      local ups = U.filter(p.gzone, function(x) return x.faceUp end)
      local i = U.indexOf(ups, c) or 1
      local xz = { ZONE_POS.gfaceup[1], ZONE_POS.gfaceup[2] - (i - 1) * 0.75 }
      return { pos = world(c.owner, xz, i * 0.02), rot = { 0, yaw, 0 } }
    end
    local downs = U.filter(p.gzone, function(x) return not x.faceUp end)
    local i = U.indexOf(downs, c) or 1
    return { pos = world(c.owner, ZONE_POS.gzone, i * 0.02), rot = { 0, yaw, 180 } }
  end
  return nil -- deck, soul, removed, crest, bind: shown as counters
end

local function tfKey(tf)
  if tf.hand then return "hand" end
  return string.format("%.2f,%.2f,%.2f,%d,%d,%d", tf.pos[1], tf.pos[2], tf.pos[3], tf.rot[1], tf.rot[2], tf.rot[3])
end

local function sendToHand(c, obj)
  local color = seatOf(c.owner)
  local ht = Player[color] and Player[color].getHandTransform and Player[color].getHandTransform(1)
  obj.setLock(false)
  if ht then
    obj.setPositionSmooth({ ht.position.x, ht.position.y, ht.position.z }, false, true)
  else
    obj.setPositionSmooth(world(c.owner, { 0, -16 }, 2), false, true)
  end
  obj.setRotationSmooth({ 0, YAW[c.owner], 0 }, false, true)
  inHand[c.uid] = true
end

local function spawnCard(c, tf)
  local start = tf.pos or world(c.owner, ZONE_POS.deck, 1)
  local obj = spawnObjectData({ data = cardData(c), position = start, rotation = tf.rot or { 0, YAW[c.owner], 180 } })
  objs[c.uid] = obj
  return obj
end

function syncCards()
  if not game then return end
  for uid, c in pairs(game.cards) do
    local tf = layout(c)
    local obj = objs[uid]
    if obj and obj.isDestroyed and obj.isDestroyed() then obj = nil objs[uid] = nil lastTf[uid] = nil end
    if not tf then
      if obj then obj.destruct() objs[uid] = nil lastTf[uid] = nil inHand[uid] = nil end
    else
      local key = tfKey(tf)
      if not obj then obj = spawnCard(c, tf) lastTf[uid] = nil end
      if lastTf[uid] ~= key then
        lastTf[uid] = key
        if tf.hand then
          sendToHand(c, obj)
        else
          inHand[uid] = nil
          obj.setLock(true)
          obj.setPositionSmooth(tf.pos, false, true)
          obj.setRotationSmooth(tf.rot, false, true)
        end
      end
      local public = c.faceUp or c.zone == "hand"
      obj.setName(public and c.def.name or "")
      obj.setDescription(public and (c.def.text or "") or "")
    end
  end
  -- objects for cards that no longer exist (erased pseudo-cards)
  for uid, obj in pairs(objs) do
    if not game.cards[uid] then
      if obj and not (obj.isDestroyed and obj.isDestroyed()) then obj.destruct() end
      objs[uid] = nil lastTf[uid] = nil
    end
  end
end

---------------------------------------------------------------------------
-- the mat: one printed image (assets/cards/mat.png) for both players,
-- scaled after loading so its zones line up with the coordinates above
---------------------------------------------------------------------------
MAT_W, MAT_H = 40, 26       -- world units the mat image covers (x, z)
local mat = nil

function spawnMat()
  if mat and not (mat.isDestroyed and mat.isDestroyed()) then return end
  mat = spawnObjectData({ data = {
    Name = "Custom_Tile", GMNotes = "vg:mat", Nickname = "Vanguard mat", Locked = true, Tooltip = false,
    Grid = false, Snap = false,
    Transform = { posX = 0, posY = TABLE_Y + 0.05, posZ = 0, rotX = 0, rotY = 0, rotZ = 0, scaleX = 10, scaleY = 1, scaleZ = 10 },
    CustomImage = { ImageURL = IMAGE_BASE .. "mat.png", ImageSecondaryURL = "", ImageScalar = 1.0, WidthScale = 0,
      CustomTile = { Type = 0, Thickness = 0.1, Stackable = false, Stretch = true } },
  }, position = { 0, TABLE_Y + 0.05, 0 }, rotation = { 0, 0, 0 } })
  Wait.condition(function() fitMat() end, function()
    return mat == nil or (mat.isDestroyed and mat.isDestroyed()) or not mat.loading_custom
  end, 20, function() fitMat() end)
end

-- stretch the tile to exactly MAT_W x MAT_H and put cards on top of it
function fitMat()
  if not mat or (mat.isDestroyed and mat.isDestroyed()) then return end
  local b = mat.getBounds()
  local sc = mat.getScale()
  if b and b.size and b.size.x > 0.01 and b.size.z > 0.01 then
    mat.setScale({ sc.x * MAT_W / b.size.x, sc.y, sc.z * MAT_H / b.size.z })
  end
  mat.setPosition({ 0, TABLE_Y + 0.05, 0 })
  mat.setLock(true)
  Wait.frames(function()
    if not mat or (mat.isDestroyed and mat.isDestroyed()) then return end
    local bb = mat.getBounds()
    if bb and bb.center and bb.size then CARD_Y = bb.center.y + bb.size.y / 2 + 0.02 end
    lastTf = {}
    if game then refresh() end
  end, 5)
end

---------------------------------------------------------------------------
-- numbers on cards: live power / critical / shield, plus battle roles
---------------------------------------------------------------------------
function noopClick() end

local function fmtK(n)
  if n >= 100000000 then return "100M+" end
  return tostring(n)
end

-- text shown on a card, or nil
function cardLabel(c)
  if c.zone ~= "field" or c.heart then return nil end
  local b = game.battle
  if c.circle == "GC" then
    return "SHIELD " .. fmtK(game:shield(c)), { 0.75, 0.9, 1 }
  end
  local pw = game:power(c, true)
  local cr = game:critical(c)
  local t = fmtK(pw)
  local col = { 1, 1, 1 }
  if b and b.booster == c then
    return "BOOST +" .. fmtK(pw), { 0.6, 1, 0.6 }
  end
  if b and b.attacker == c then
    t = "ATK " .. fmtK(game:power(c))
    col = { 1, 0.55, 0.45 }
  elseif b and U.contains(b.targets, c) then
    local sh = game:guardShield(c)
    t = "DEF " .. fmtK(pw + sh)
    col = { 0.55, 0.8, 1 }
  end
  if cr ~= 1 then t = t .. "  C" .. cr end
  local base = c.def.power or 0
  if not (b and (b.attacker == c or U.contains(b.targets, c))) then
    if pw > base then col = { 0.6, 1, 0.6 } elseif pw < base then col = { 1, 0.6, 0.6 } end
  end
  return t, col
end

function addCardLabel(c, o, clickFn)
  local t, col = cardLabel(c)
  if not t then return end
  o.createButton({ click_function = clickFn or "noopClick", function_owner = Global, label = t,
    position = { 0, 0.35, 1.05 }, rotation = { 0, 0, 0 }, width = 1050, height = 300, font_size = 190,
    color = { 0, 0, 0, 0.82 }, font_color = col, tooltip = c.def.name })
end

-- pile counters printed as buttons would need objects; they live in the status bar instead.
function syncLabels() end

---------------------------------------------------------------------------
-- engine driver
---------------------------------------------------------------------------
local function isBot(pidx) return lobby.bot and pidx == 2 end

function advance(answer)
  if not co or advancing then return end
  advancing = true
  local ok, r = coroutine.resume(co, answer)
  advancing = false
  if not ok then
    if r == G.GameOver or (game and game.over) then
      req = nil
      broadcastToAll("GAME OVER: " .. (game.logLines[#game.logLines] or ""), { 1, 0.9, 0.3 })
    else
      errorMsg = tostring(r)
      req = nil
      printToAll("[Vanguard engine error] " .. errorMsg, { 1, 0.3, 0.3 })
    end
    co = nil
    reqSeq = reqSeq + 1
    refresh()
    return
  end
  req = r
  reqSeq = reqSeq + 1
  picked = {}
  refresh()
  local seq = reqSeq
  if req and req.kind == "wait" then
    Wait.time(function() if seq == reqSeq then advance(nil) end end, req.time or 0.6)
  elseif req and isBot(req.player) then
    Wait.time(function() if seq == reqSeq and req then advance(Bot.decide(game, req, game.rng)) end end, 0.5)
  end
end

-- answer the prompt numbered `seq`; ignores clicks on an out-of-date menu
function answerReq(seq, ans, color)
  if seq ~= reqSeq then
    if color then broadcastToColor("That menu had already changed - nothing was done. Please click again.", color, { 1, 0.7, 0.3 }) end
    renderUI()
    return
  end
  advance(ans)
end

function refresh()
  local ok, err = pcall(function()
    syncCards()
    syncLabels()
    updateHighlights()
  end)
  if not ok then printToAll("[Vanguard table error] " .. tostring(err) .. " - press 'Fix board' if cards look wrong.", { 1, 0.4, 0.4 }) end
  local ok2, err2 = pcall(renderUI)
  if not ok2 then printToAll("[Vanguard UI error] " .. tostring(err2), { 1, 0.4, 0.4 }) end
end

-- destroy every card object and respawn them from the engine state
function fixBoard()
  for uid, o in pairs(objs) do
    if o and not (o.isDestroyed and o.isDestroyed()) then o.destruct() end
  end
  objs, lastTf, inHand = {}, {}, {}
  if mat and not (mat.isDestroyed and mat.isDestroyed()) then fitMat() else spawnMat() end
  Wait.frames(function() refresh() end, 2)
end

function uiFixBoard(player)
  broadcastToAll((player and player.color or "") .. " rebuilt the board from the game state.", { 0.6, 0.9, 1 })
  fixBoard()
end

function startGame()
  local decks, fmt = {}, lobby.format
  for i = 1, 2 do
    local d
    if lobby.text[i] and lobby.text[i]:find("%S") then
      local parsed, errs = D.parse(lobby.text[i], DB)
      if #errs > 0 then broadcastToAll("Player " .. i .. " deck: " .. table.concat(errs, "; "), { 1, 0.4, 0.4 }) return end
      d = parsed
    else
      d = D.preset(lobby.deck[i])
    end
    local errs = D.validate(d, DB, fmt)
    if #errs > 0 then broadcastToAll("Player " .. i .. " deck is not legal: " .. table.concat(errs, " "), { 1, 0.6, 0.3 }) end
    local name = (Player[SEATS[i]] and Player[SEATS[i]].seated and Player[SEATS[i]].steam_name) or ("Player " .. i)
    if isBot(i) then name = "Bot" end
    decks[i] = { main = d.main, ride = d.ride, g = d.g, player = name }
  end
  clearTable()
  spawnMat()
  game = G.new({ seed = math.random(1, 2147483646), format = fmt, db = DB, decks = decks,
    listeners = { log = function(msg) printToAll(msg, { 0.85, 0.85, 0.85 }) end,
      trigger = function(p, c, t) broadcastToAll(p.name .. ": " .. t:upper() .. " TRIGGER! (" .. c.def.name .. ")", { 1, 0.85, 0.2 }) end } })
  co = coroutine.create(function() game:run() end)
  errorMsg = nil
  advance(nil)
end

function clearTable()
  for _, o in ipairs(getAllObjects()) do
    local n = o.getGMNotes and o.getGMNotes() or ""
    if n:sub(1, 3) == "vg:" and n ~= "vg:mat" then o.destruct() end
    if n == "vg:mat" and o ~= mat then o.destruct() end
  end
  objs, lastTf, inHand, labels = {}, {}, {}, {}
  Global.setVectorLines({})
end

---------------------------------------------------------------------------
-- highlighting and on-card click buttons
---------------------------------------------------------------------------
function updateHighlights()
  local clickable = {}
  if req and req.kind ~= "wait" and req.kind ~= "yesno" then
    for i, opt in ipairs(req.options) do
      if opt.card and not clickable[opt.card.uid] then clickable[opt.card.uid] = i end
    end
  end
  for uid, o in pairs(objs) do
    if o and not (o.isDestroyed and o.isDestroyed()) then
      o.highlightOff()
      o.clearButtons()
      local c = game.cards[uid]
      local i = clickable[uid]
      if c and i then
        local opt = req.options[i]
        local col = HL.select
        if req.kind == "action" then col = HL.action end
        if req.standby then col = HL.standby end
        if picked[i] then col = HL.picked end
        o.highlightOn(col)
        if c.zone ~= "hand" then
          local up = c.faceUp ~= false
          o.createButton({ click_function = "cardClick" .. i, function_owner = Global, label = "",
            position = { 0, up and 0.3 or -0.3, 0 }, rotation = { 0, 0, up and 0 or 180 },
            width = 750, height = 1050, color = { 1, 1, 1, 0.02 }, tooltip = opt.label or "" })
        end
      end
      if c then addCardLabel(c, o, i and ("cardClick" .. i) or nil) end
    end
  end
end

-- click handlers cardClick1..cardClick60: only act if the clicked card really is option i of the current prompt
for i = 1, 60 do
  _G["cardClick" .. i] = function(obj, color, alt)
    local o = req and req.options and req.options[i]
    if not o or not o.card or uidOf(obj) ~= o.card.uid then
      broadcastToColor("That card's options had already changed - click again.", color, { 1, 0.7, 0.3 })
      refresh()
      return
    end
    chooseOption(color, i, reqSeq)
  end
end

local function canAnswer(color)
  if not req or req.kind == "wait" or not req.options then return false end
  if isBot(req.player) then return false end
  if lobby.solo then return true end
  return seatOf(req.player) == color or (color == "Black") -- Black = game master
end

function chooseOption(color, i, seq)
  if seq ~= reqSeq then answerReq(seq, nil, color) return end
  if not canAnswer(color) or not req.options[i] then return end
  if req.kind == "select" and req.max > 1 then
    if picked[i] then picked[i] = nil else picked[i] = true end
    refresh()
    return
  end
  answerReq(seq, { i }, color)
end

---------------------------------------------------------------------------
-- drag and drop: dropping a highlighted hand card onto a circle performs it
---------------------------------------------------------------------------
local function nearestCircle(pidx, pos)
  local best, bd = nil, 3.0
  local p = game.players[pidx]
  local names = U.copy(p.circleList)
  names[#names + 1] = "GC"
  for _, n in ipairs(names) do
    local w = world(pidx, CIRCLE_POS[n] or { 0, 0 })
    local dx, dz = pos.x - w[1], pos.z - w[3]
    local d = math.sqrt(dx * dx + dz * dz)
    if n == "GC" then d = math.max(0, math.abs(dz) - 0.5) + math.max(0, math.abs(dx) - 6) end
    if d < bd then best, bd = n, d end
  end
  return best
end

function onObjectDrop(color, obj)
  if not game then return end
  local uid = uidOf(obj)
  if not uid then return end
  local c = game.cards[uid]
  if not c then return end
  if req and req.kind == "action" and canAnswer(color) then
    local circle = nearestCircle(req.player, obj.getPosition())
    for i, opt in ipairs(req.options) do
      if opt.card == c and circle then
        if opt.circles and U.contains(opt.circles, circle) then
          answerReq(reqSeq, { i, circle = circle }, color)
          return
        end
        if (opt.kind == "order" or opt.kind == "act") then answerReq(reqSeq, { i }, color) return end
      end
    end
  end
  -- not a legal play: put it back where the engine says it is
  lastTf[uid] = nil
  Wait.frames(function() syncCards() end, 1)
end

-- never let managed cards merge into decks/bags
function tryObjectEnterContainer(container, obj)
  if uidOf(obj) or uidOf(container) then return false end
  return true
end

---------------------------------------------------------------------------
-- XML UI
---------------------------------------------------------------------------
local function esc(s)
  s = tostring(s or "")
  return (s:gsub("&", "&amp;"):gsub("<", "&lt;"):gsub(">", "&gt;"):gsub('"', "&quot;"))
end

local function button(text, onClick, extra)
  return '<Button onClick="' .. onClick .. '" ' .. (extra or "") .. '>' .. esc(text) .. '</Button>'
end

local function statusText()
  if not game then return "Cardfight!! Vanguard - Automated" end
  local parts = { "Turn " .. game.turn .. " - " .. (game.players[game.turnPlayer].name) .. " - " .. game.phase:upper() .. " PHASE" }
  for i, p in ipairs(game.players) do
    local s = string.format("%s [%s]  DMG %d  Hand %d  Deck %d  Soul %d  Drop %d", p.name, SEATS[i], #p.damage, #p.hand, #p.deck, #p.soul, #p.drop)
    if game.format == "standard" then s = s .. "  Energy " .. p.energy end
    if game.format == "premium" then s = s .. "  GB " .. game:gbCount(p) end
    parts[#parts + 1] = s
  end
  return table.concat(parts, "\n")
end

local function decisionPanel(pidx)
  local color = seatOf(pidx)
  local vis = lobby.solo and "" or (' visibility="' .. color .. '|Black"')
  local x = {}
  local mine = req and req.kind ~= "wait" and req.player == pidx
  x[#x + 1] = '<Panel rectAlignment="LowerRight" offsetXY="-10 90" width="430" height="520" color="#101018ee"' .. vis .. ' id="dp' .. pidx .. '">'
  x[#x + 1] = '<VerticalLayout padding="8 8 8 8" spacing="4" childForceExpandHeight="false">'
  if not mine then
    local who = req and req.player and game.players[req.player].name or "..."
    local t = (req and req.kind == "wait") and (req.prompt or "...") or ("Waiting for " .. who .. "...")
    x[#x + 1] = '<Text fontSize="18" color="#cccccc" preferredHeight="60">' .. esc(t) .. '</Text>'
  else
    local title = req.prompt or "Choose"
    if req.error then title = title .. "\n(" .. req.error .. ")" end
    x[#x + 1] = '<Text fontSize="17" color="#ffe680" fontStyle="Bold" preferredHeight="70" alignment="UpperLeft">' .. esc(title) .. '</Text>'
    if req.kind == "action" then
      local nAct = 0
      for _, o in ipairs(req.options) do if o.kind == "act" then nAct = nAct + 1 end end
      if nAct > 0 then
        x[#x + 1] = '<Text fontSize="15" color="#77ff88" preferredHeight="22">' .. nAct .. ' ability(ies) can be activated now (green cards)</Text>'
      end
      x[#x + 1] = '<Text fontSize="13" color="#aaaaaa" preferredHeight="34">Click an option, click a glowing card, or drag a glowing hand card onto a circle.</Text>'
    elseif req.kind == "select" and req.max > 1 then
      local n = 0
      for _ in pairs(picked) do n = n + 1 end
      x[#x + 1] = '<Text fontSize="14" color="#aaaaaa" preferredHeight="22">Choose ' .. req.min .. ' to ' .. req.max .. ' (selected ' .. n .. ')</Text>'
    end
    x[#x + 1] = '<VerticalScrollView preferredHeight="330" color="#00000000"><VerticalLayout spacing="3" childForceExpandHeight="false" preferredHeight="' .. (#req.options * 40) .. '">'
    for i, o in ipairs(req.options) do
      local col = "#334455"
      if o.kind == "act" then col = "#1f6b33" end
      if o.kind == "end" or o.kind == "skip" then col = "#553333" end
      if req.standby then col = "#6b5a1f" end
      if picked[i] then col = "#8a2a7a" end
      local tip = o.card and (o.card.def.text or "") or ""
      x[#x + 1] = '<Button preferredHeight="36" fontSize="14" colors="' .. col .. '|#5a7a9a|#223344|#222222" textColor="#ffffff" onClick="uiOption(' .. reqSeq .. '_' .. i .. ')" tooltip="' .. esc(tip) .. '" tooltipPosition="Left">' .. esc(o.label or ("Option " .. i)) .. '</Button>'
    end
    x[#x + 1] = '</VerticalLayout></VerticalScrollView>'
    if req.kind == "select" and req.max > 1 then
      x[#x + 1] = button("Confirm selection", "uiConfirm(" .. reqSeq .. ")", 'preferredHeight="40" fontSize="16" colors="#2a6a2a|#3a8a3a|#1a4a1a|#222222" textColor="#ffffff"')
    elseif req.kind == "select" and req.min == 0 then
      x[#x + 1] = button("Choose none", "uiNone(" .. reqSeq .. ")", 'preferredHeight="36" fontSize="15" colors="#553333|#774444|#332222|#222222" textColor="#ffffff"')
    end
  end
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end

local function lobbyPanel()
  local x = {}
  x[#x + 1] = '<Panel width="640" height="560" color="#101020f0" id="lobby">'
  x[#x + 1] = '<VerticalLayout padding="14 14 14 14" spacing="6" childForceExpandHeight="false">'
  x[#x + 1] = '<Text fontSize="26" fontStyle="Bold" color="#ffd760" preferredHeight="40">Cardfight!! Vanguard - Automated Table</Text>'
  x[#x + 1] = '<Text fontSize="14" color="#cccccc" preferredHeight="40">Player 1 sits at ' .. SEATS[1] .. ', Player 2 at ' .. SEATS[2] .. '. The engine handles draws, rides, triggers, damage and card effects; you only answer your own prompts.</Text>'
  x[#x + 1] = '<HorizontalLayout preferredHeight="40" spacing="6">'
  x[#x + 1] = button("Standard", "uiFormat(standard)", 'colors="' .. (lobby.format == "standard" and "#2a6a2a" or "#333344") .. '|#446644|#223322|#222222" textColor="#ffffff"')
  x[#x + 1] = button("Premium", "uiFormat(premium)", 'colors="' .. (lobby.format == "premium" and "#2a6a2a" or "#333344") .. '|#446644|#223322|#222222" textColor="#ffffff"')
  x[#x + 1] = '</HorizontalLayout>'
  for i = 1, 2 do
    x[#x + 1] = '<Text fontSize="16" color="#ffffff" preferredHeight="24">Player ' .. i .. ' (' .. SEATS[i] .. ') deck:</Text>'
    x[#x + 1] = '<HorizontalLayout preferredHeight="34" spacing="4">'
    for _, pr in ipairs(D.presets) do
      if pr.format == lobby.format then
        local on = lobby.deck[i] == pr.key
        x[#x + 1] = button(pr.name, "uiDeck(" .. i .. "_" .. pr.key .. ")", 'fontSize="13" colors="' .. (on and "#2a5a8a" or "#333344") .. '|#446688|#223344|#222222" textColor="#ffffff"')
      end
    end
    x[#x + 1] = '</HorizontalLayout>'
    x[#x + 1] = '<InputField preferredHeight="60" fontSize="12" lineType="MultiLineNewline" onEndEdit="uiDeckText' .. i .. '" placeholder="...or paste a deck list (Ride Deck / Main Deck / G Deck sections, lines like: 4 Card Name)">' .. esc(lobby.text[i]) .. '</InputField>'
  end
  x[#x + 1] = '<HorizontalLayout preferredHeight="34" spacing="6">'
  x[#x + 1] = button((lobby.solo and "[x]" or "[ ]") .. " Solo: one person controls both sides", "uiSolo", 'fontSize="13" colors="#333344|#446688|#223344|#222222" textColor="#ffffff"')
  x[#x + 1] = button((lobby.bot and "[x]" or "[ ]") .. " Player 2 is a bot (practice)", "uiBot", 'fontSize="13" colors="#333344|#446688|#223344|#222222" textColor="#ffffff"')
  x[#x + 1] = '</HorizontalLayout>'
  x[#x + 1] = button("Rotate mat 180 (if its text is upside-down for you)", "uiFlipMat", 'preferredHeight="28" fontSize="13"')
  x[#x + 1] = button("START GAME", "uiStart", 'preferredHeight="50" fontSize="22" colors="#2a7a2a|#3a9a3a|#1a5a1a|#222222" textColor="#ffffff"')
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end

local function viewerPanel(color)
  local v = viewer[color]
  if not v then return "" end
  local x = { '<Panel rectAlignment="MiddleLeft" offsetXY="10 0" width="360" height="460" color="#101018f0" visibility="' .. color .. '">' }
  x[#x + 1] = '<VerticalLayout padding="8 8 8 8" spacing="3" childForceExpandHeight="false">'
  x[#x + 1] = '<Text fontSize="17" fontStyle="Bold" color="#ffe680" preferredHeight="28">' .. esc(v.title) .. '</Text>'
  x[#x + 1] = '<VerticalScrollView preferredHeight="370" color="#00000000"><VerticalLayout spacing="2" childForceExpandHeight="false" preferredHeight="' .. (#v.lines * 26) .. '">'
  for _, l in ipairs(v.lines) do
    x[#x + 1] = '<Text fontSize="13" color="#dddddd" alignment="MiddleLeft" preferredHeight="24" tooltip="' .. esc(l.tip or "") .. '">' .. esc(l.text) .. '</Text>'
  end
  x[#x + 1] = '</VerticalLayout></VerticalScrollView>'
  x[#x + 1] = button("Close", "uiCloseViewer", 'preferredHeight="30"')
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end


-- attack vs defence breakdown shown to both players during every battle
local function battleText()
  local b = game and game.battle
  if not b or not b.attacker or not b.targets[1] then return nil end
  local a, t = b.attacker, b.targets[1]
  local unitPw = game:power(a, true)
  local lines = {}
  local atk = game:power(a)
  local s = "ATTACK  " .. a.def.name .. " " .. fmtK(unitPw)
  if b.booster and b.booster.zone == "field" then
    s = s .. "  +  boost " .. b.booster.def.name .. " " .. fmtK(game:power(b.booster, true))
  end
  s = s .. "  =  " .. fmtK(atk) .. "   (critical " .. game:critical(a)
  if a.circle == "VC" then s = s .. ", drive " .. game:drive(a) end
  lines[1] = s .. ")"
  local tp = game:power(t)
  local d = "DEFENCE  " .. t.def.name .. " " .. fmtK(tp)
  local p = game.players[t.owner]
  local shield = 0
  for _, g in ipairs(p.gc) do
    if b.guardFor[g.uid] == t then
      d = d .. "  +  " .. g.def.name .. " " .. fmtK(game:shield(g))
      shield = shield + game:shield(g)
    end
  end
  local def = tp + shield
  lines[2] = d .. "  =  " .. fmtK(def)
  if b.noHit[t.uid] then
    lines[3] = "RESULT: protected - cannot be hit this battle"
  elseif atk >= def then
    local need = atk - def + 1
    local step = math.ceil(need / 5000) * 5000
    lines[3] = "RESULT: HIT unless +" .. fmtK(step) .. " more shield (defence must be higher than attack)"
  else
    lines[3] = "RESULT: guarded - attack is " .. fmtK(def - atk) .. " short (triggers may still change this)"
  end
  return table.concat(lines, "\n")
end

function renderUI()
  local x = { '<Defaults><Button textColor="#ffffff" colors="#333344|#446688|#223344|#222222"/><Text color="#ffffff"/></Defaults>' }
  x[#x + 1] = '<Panel rectAlignment="UpperCenter" offsetXY="0 -6" width="760" height="78" color="#000000c0"><Text fontSize="15" color="#ffffff">' .. esc(statusText()) .. '</Text></Panel>'
  if not game or (not co and game.over) or (not co and errorMsg) then
    x[#x + 1] = lobbyPanel()
    if errorMsg then
      x[#x + 1] = '<Panel rectAlignment="LowerCenter" offsetXY="0 10" width="760" height="60" color="#400000e0"><Text fontSize="12" color="#ffaaaa">' .. esc("Engine error: " .. errorMsg) .. '</Text></Panel>'
    end
  else
    local bt = battleText()
    if bt then
      x[#x + 1] = '<Panel rectAlignment="UpperCenter" offsetXY="0 -90" width="900" height="80" color="#200a0ae0"><Text fontSize="15" fontStyle="Bold" color="#ffe0c0">' .. esc(bt) .. '</Text></Panel>'
    end
    x[#x + 1] = decisionPanel(1)
    if not lobby.solo then x[#x + 1] = decisionPanel(2) end
    -- log
    local logs = {}
    for i = math.max(1, #game.logLines - 9), #game.logLines do logs[#logs + 1] = game.logLines[i] end
    x[#x + 1] = '<Panel rectAlignment="LowerLeft" offsetXY="10 90" width="440" height="230" color="#000000a8"><Text fontSize="12" alignment="LowerLeft" color="#e0e0e0">' .. esc(table.concat(logs, "\n")) .. '</Text></Panel>'
    -- viewer buttons
    x[#x + 1] = '<HorizontalLayout rectAlignment="LowerLeft" offsetXY="10 330" width="600" height="30" spacing="3">'
    for _, z in ipairs({ { "soul", "My Soul" }, { "drop", "My Drop" }, { "odrop", "Opp Drop" }, { "gzone", "G Zone" }, { "damage", "Damage" } }) do
      x[#x + 1] = button(z[2], "uiView(" .. z[1] .. ")", 'fontSize="12"')
    end
    x[#x + 1] = button("Fix board", "uiFixBoard", 'fontSize="12" colors="#4a4a1f|#6a6a2f|#313113|#222222"')
    x[#x + 1] = button("Manual", "uiManualToggle", 'fontSize="12" colors="#1f4a6b|#2f6a9b|#133144|#222222"')
    x[#x + 1] = button("Concede", "uiConcede", 'fontSize="12" colors="#663333|#884444|#442222|#222222"')
    x[#x + 1] = '</HorizontalLayout>'
    for color in pairs(viewer) do x[#x + 1] = viewerPanel(color) end
    for color in pairs(manualOpen) do x[#x + 1] = manualPanel(color) end
  end
  if game and game.over and not co then
    x[#x + 1] = '<Panel rectAlignment="UpperCenter" offsetXY="0 -90" width="600" height="50" color="#403000e0"><Text fontSize="20" color="#ffd760">' .. esc(game.logLines[#game.logLines] or "Game over") .. '</Text></Panel>'
  end
  UI.setXml(table.concat(x))
end


---------------------------------------------------------------------------
-- Manual panel: apply effects that are not scripted yet (logged publicly)
---------------------------------------------------------------------------

local function manualPlayer(color)
  if not game then return nil end
  local i = pidxOf(color)
  if lobby.solo or not i then i = (req and req.player) or game.turnPlayer end
  return game.players[i]
end

local function firstEmptyRC(p)
  for _, n in ipairs(game:rcCircles(p)) do if not p.circles[n] then return n end end
  return game:rcCircles(p)[1]
end

function manualDo(color, action, uid)
  local p = manualPlayer(color)
  if not p then return end
  if req and req.kind ~= "action" then
    broadcastToColor("Finish the current choice first - manual changes are allowed when a player has the action menu.", color, { 1, 0.7, 0.3 })
    return
  end
  local c = uid and game.cards[uid]
  if c and c.owner ~= p.idx then return end
  local name = c and c.def.name or ""
  local msg
  if action == "draw" then game:draw(p, 1) msg = "draws a card"
  elseif action == "sc" then local t = game:top(p) if t then game:move(t, "soul") end msg = "Soul-Charges 1"
  elseif action == "cc" then
    for _, d in ipairs(p.damage) do if not d.faceUp then d.faceUp = true msg = "Counter-Charges 1" break end end
  elseif action == "cb" then
    for _, d in ipairs(p.damage) do if d.faceUp then d.faceUp = false msg = "Counter-Blasts 1" break end end
  elseif action == "en+" then p.energy = math.min(p.energyMax, p.energy + 1) msg = "energy +1"
  elseif action == "en-" then p.energy = math.max(0, p.energy - 1) msg = "energy -1"
  elseif action == "shuffle" then game:shuffle(p) msg = "shuffles their deck"
  elseif c and action == "p+" then game:addMod(c, { power = 5000, dur = "turn" }) msg = name .. " +5000 power"
  elseif c and action == "p-" then game:addMod(c, { power = -5000, dur = "turn" }) msg = name .. " -5000 power"
  elseif c and action == "c+" then game:addMod(c, { critical = 1, dur = "turn" }) msg = name .. " +1 critical"
  elseif c and action == "rest" then c.rest = not c.rest msg = name .. (c.rest and " rests" or " stands")
  elseif c and action == "retire" then game:retire(c) msg = "retires " .. name
  elseif c and action == "call" then game:callUnit(p, c, firstEmptyRC(p), { superior = true }) msg = "calls " .. name
  elseif c and action == "hand" then game:move(c, "hand") msg = "puts " .. name .. " into hand"
  elseif c and action == "soul" then game:move(c, "soul") msg = "puts " .. name .. " into soul"
  elseif c and action == "drop" then game:move(c, "drop") msg = "puts " .. name .. " into drop"
  elseif c and action == "bottom" then game:move(c, "deck", { bottom = true }) msg = "puts " .. name .. " on the bottom of the deck"
  end
  if not msg then return end
  game:log("[Manual] " .. p.name .. " " .. msg)
  broadcastToAll("[Manual] " .. p.name .. " " .. msg, { 0.6, 0.9, 1 })
  if req and req.kind == "action" and co then advance({ refresh = true }) else refresh() end
end

function uiManual(player, value)
  local action, uid = value:match("^([^_]+)_?(%d*)$")
  manualDo(player.color, action, tonumber(uid))
end

function uiManualToggle(player)
  manualOpen[player.color] = not manualOpen[player.color] or nil
  renderUI()
end

local function mbtn(text, action, uid)
  return '<Button fontSize="11" preferredWidth="44" onClick="uiManual(' .. action .. (uid and ("_" .. uid) or "") .. ')">' .. esc(text) .. '</Button>'
end

function manualPanel(color)
  local p = manualPlayer(color)
  if not p then return "" end
  local rows = {}
  local function row(c, btns)
    local r = { '<HorizontalLayout preferredHeight="26" spacing="2" childForceExpandWidth="false">' }
    r[#r + 1] = '<Text fontSize="11" preferredWidth="150" alignment="MiddleLeft" tooltip="' .. esc(c.def.text or "") .. '">' .. esc(game:describe(c)) .. '</Text>'
    for _, b in ipairs(btns) do r[#r + 1] = mbtn(b[1], b[2], c.uid) end
    r[#r + 1] = '</HorizontalLayout>'
    rows[#rows + 1] = table.concat(r)
  end
  for _, u in ipairs(game:units(p)) do
    row(u, { { "+5k", "p+" }, { "-5k", "p-" }, { "+1C", "c+" }, { "Rest", "rest" }, { "Retire", "retire" }, { "Soul", "soul" } })
  end
  for _, c in ipairs(p.hand) do row(c, { { "Call", "call" }, { "Drop", "drop" }, { "Soul", "soul" }, { "Bottom", "bottom" } }) end
  for i = #p.drop, math.max(1, #p.drop - 7), -1 do local c = p.drop[i] if c then row(c, { { "Hand", "hand" }, { "Call", "call" }, { "Soul", "soul" } }) end end
  for _, c in ipairs(p.soul) do row(c, { { "Hand", "hand" }, { "Call", "call" }, { "Drop", "drop" } }) end
  local x = { '<Panel rectAlignment="MiddleRight" offsetXY="-450 40" width="470" height="560" color="#0d1a24f2" visibility="' .. color .. '">' }
  x[#x + 1] = '<VerticalLayout padding="6 6 6 6" spacing="3" childForceExpandHeight="false">'
  x[#x + 1] = '<Text fontSize="16" fontStyle="Bold" color="#88ddff" preferredHeight="24">Manual panel - ' .. esc(p.name) .. ' (every action is logged)</Text>'
  x[#x + 1] = '<HorizontalLayout preferredHeight="28" spacing="2">'
  x[#x + 1] = mbtn("Draw", "draw") .. mbtn("SC 1", "sc") .. mbtn("CB 1", "cb") .. mbtn("CC 1", "cc") .. mbtn("EN+1", "en+") .. mbtn("EN-1", "en-") .. mbtn("Shuffle", "shuffle")
  x[#x + 1] = '</HorizontalLayout>'
  x[#x + 1] = '<Text fontSize="11" color="#aaaaaa" preferredHeight="16">Field units, hand, top of drop, soul:</Text>'
  x[#x + 1] = '<VerticalScrollView preferredHeight="440" color="#00000000"><VerticalLayout spacing="1" childForceExpandHeight="false" preferredHeight="' .. (#rows * 27) .. '">'
  x[#x + 1] = table.concat(rows)
  x[#x + 1] = '</VerticalLayout></VerticalScrollView>'
  x[#x + 1] = button("Close", "uiManualToggle", 'preferredHeight="26"')
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end

---------------------------------------------------------------------------
-- UI callbacks
---------------------------------------------------------------------------
function uiOption(player, value)
  local seq, i = tostring(value):match("^(%d+)_(%d+)$")
  if not seq then return end
  chooseOption(player.color, tonumber(i), tonumber(seq))
end

function uiConfirm(player, value)
  local seq = tonumber(value)
  if seq ~= reqSeq then answerReq(seq, nil, player.color) return end
  if not canAnswer(player.color) or req.kind ~= "select" then return end
  local ans = {}
  for i in pairs(picked) do ans[#ans + 1] = i end
  table.sort(ans)
  if #ans < req.min or #ans > req.max then
    broadcastToColor("Choose between " .. req.min .. " and " .. req.max .. ".", player.color, { 1, 0.6, 0.3 })
    return
  end
  answerReq(seq, ans, player.color)
end

function uiNone(player, value)
  local seq = tonumber(value)
  if seq ~= reqSeq then answerReq(seq, nil, player.color) return end
  if not canAnswer(player.color) or req.kind ~= "select" or req.min > 0 then return end
  answerReq(seq, {}, player.color)
end

function uiFormat(player, value)
  lobby.format = value
  for i = 1, 2 do
    local ok = D.preset(lobby.deck[i])
    if not ok or ok.format ~= value then
      local n = 0
      for _, pr in ipairs(D.presets) do
        if pr.format == value then n = n + 1 if n == i or (n == 1 and i == 2) then lobby.deck[i] = pr.key end end
      end
    end
  end
  renderUI()
end

function uiDeck(player, value)
  local i, key = value:match("^(%d)_(.+)$")
  lobby.deck[tonumber(i)] = key
  renderUI()
end

function uiDeckText1(player, value) lobby.text[1] = value end
function uiDeckText2(player, value) lobby.text[2] = value end
function uiSolo() lobby.solo = not lobby.solo renderUI() end
function uiBot() lobby.bot = not lobby.bot renderUI() end
function uiStart() startGame() end
-- if the mat image appears turned around in your TTS, rotate it (zones stay aligned: the layout is point-symmetric)
function uiFlipMat()
  if mat and not (mat.isDestroyed and mat.isDestroyed()) then
    local r = mat.getRotation()
    mat.setRotation({ 0, ((r.y or 0) + 180) % 360, 0 })
  end
end

function uiConcede(player)
  if not game or not co then return end
  local pidx = pidxOf(player.color) or (lobby.solo and game.turnPlayer)
  if not pidx then return end
  game.over = true
  game:log(game.players[pidx].name .. " concedes. " .. game.players[3 - pidx].name .. " wins!")
  co = nil
  req = nil
  refresh()
end

function uiView(player, what)
  if not game then return end
  local pidx = pidxOf(player.color) or game.turnPlayer
  local p = game.players[pidx]
  local list, title = {}, ""
  if what == "soul" then list, title = p.soul, "Your soul"
  elseif what == "drop" then list, title = p.drop, "Your drop zone"
  elseif what == "odrop" then list, title = game.players[3 - pidx].drop, "Opponent's drop zone"
  elseif what == "gzone" then list, title = p.gzone, "Your G zone"
  elseif what == "damage" then list, title = p.damage, "Your damage zone" end
  local lines = {}
  for _, c in ipairs(list) do
    local t = c.def.name .. "  (G" .. (c.def.grade or 0) .. ")"
    if what == "damage" or what == "gzone" then t = t .. (c.faceUp and "  [face up]" or "  [face down]") end
    lines[#lines + 1] = { text = t, tip = c.def.text }
  end
  if #lines == 0 then lines[1] = { text = "(empty)" } end
  viewer[player.color] = { title = title .. " (" .. #list .. ")", lines = lines }
  renderUI()
end

function uiCloseViewer(player)
  viewer[player.color] = nil
  renderUI()
end

---------------------------------------------------------------------------
-- TTS lifecycle
---------------------------------------------------------------------------
function onLoad()
  if os and os.time then math.randomseed(os.time()) end
  local hits = Physics.cast({ origin = { 0, 20, 0 }, direction = { 0, -1, 0 }, type = 1, max_distance = 40 })
  for _, h in ipairs(hits or {}) do
    if h.point and h.point.y and h.point.y < 5 then TABLE_Y = h.point.y break end
  end
  clearTable()
  spawnMat()
  renderUI()
  printToAll("Cardfight!! Vanguard automated table loaded. Choose decks and press START GAME.", { 1, 0.85, 0.3 })
end

-- Engine state cannot be saved mid-game (coroutines); a reload returns to the lobby.
function onSave() return "" end
