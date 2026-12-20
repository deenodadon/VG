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
BUILD_VERSION = "dev" -- stamped by tools/build.py
local HL = { action = { 0.2, 1, 0.3 }, effect = { 1, 0.45, 0 }, standby = { 1, 0.85, 0 }, select = { 0.2, 0.8, 1 }, picked = { 1, 0.2, 0.9 } }

---------------------------------------------------------------------------
-- state
---------------------------------------------------------------------------
local game, co = nil, nil
local req = nil              -- current decision request
local picked = {}            -- multi-select: option index -> true
local ringSig = ""          -- circles currently ringed on the mats
local reqSeq = 0             -- increases with every new prompt; stale clicks are ignored
local advancing = false
local objs = {}              -- uid -> TTS object
local lastTf = {}            -- uid -> cached target key
local inHand = {}            -- uid -> true when sent to hand
local labels = {}            -- key -> 3D text object
local TABLE_Y = 1.0
CARD_Y = nil                 -- top of the mat (set once it has loaded)
local lobby = { format = "standard", deck = { "flame", "radiant" }, text = { "", "" }, mat = { "", "" }, solo = false, bot = false }
local viewer = {}            -- colour -> {title, lines}
local errorMsg = nil
local manualOpen = {}       -- colour -> true when the Manual panel is open
local cardMenu = nil         -- {color, uid, seq}: the per-card action menu that is open
local hoverInfo = {}         -- colour -> uid of the card shown in that player's Card Info panel
local cardInfoHidden = {}    -- colour -> true when that player closed the Card Info panel
local powersHidden = {}     -- colour -> true when that player hid the Field power panel

---------------------------------------------------------------------------
-- board geometry (player 1 coordinates; player 2 is mirrored)
---------------------------------------------------------------------------
-- Layout: zone centres in PIXELS of one player's playmat image (875 x 495,
-- the standard Bushiroad mat layout, viewed by its owner with the guardian
-- circle at the top). Converted to table units at runtime from the measured
-- card width, so cards land on the printed zones of any mat with this layout.
MAT_PX = { w = 875, h = 495, cardW = 88 }
local PX = {
  VC = { 437, 192 }, FL = { 270, 192 }, FR = { 604, 192 },
  BL = { 270, 385 }, BC = { 437, 385 }, BR = { 604, 385 },
  GC = { 437, 35 },
  A1 = { -75, 192 }, A2 = { 960, 192 }, A3 = { -75, 385 }, A4 = { 960, 385 },
  order = { 120, 141 }, damage = { 120, 277 }, trigger = { 755, 80 },
  deck = { 755, 202 }, drop = { 755, 367 }, ridedeck = { 849, 203 },
  soul = { 437, 192 }, gzone = { -75, 385 }, gfaceup = { -75, 60 },
}
CARD_W = 2.2        -- width of a card on the table (measured from the first card spawned)
MAT_GAP = 0.8       -- distance from the table centre line to each mat's top edge
local CIRCLE_POS, ZONE_POS = {}, {}
local S = CARD_W / MAT_PX.cardW   -- table units per mat pixel

function computeLayout()
  S = CARD_W / MAT_PX.cardW
  -- keep the two guardian rows apart: guardian centre at least 0.78 card-heights from the centre line
  MAT_GAP = math.max(0.3, CARD_W * 1.42 * 0.56 - PX.GC[2] * S)
  local function conv(pt) return { (pt[1] - PX.VC[1]) * S, -(MAT_GAP + pt[2] * S) } end
  for _, n in ipairs({ "VC", "FL", "FR", "BL", "BC", "BR", "GC", "A1", "A2", "A3", "A4" }) do CIRCLE_POS[n] = conv(PX[n]) end
  for _, n in ipairs({ "order", "damage", "trigger", "deck", "drop", "ridedeck", "soul", "gzone", "gfaceup" }) do ZONE_POS[n] = conv(PX[n]) end
  MAT_W, MAT_H = MAT_PX.w * S, MAT_PX.h * S
  MAT_CENTER = conv({ MAT_PX.w / 2, MAT_PX.h / 2 })
end
computeLayout()

local function world(pidx, xz, dy)
  local x, z = xz[1], xz[2]
  if pidx == 2 then x, z = -x, -z end
  return { x, (CARD_Y or (TABLE_Y + 0.25)) + 0.03 + (dy or 0), z }
end

-- world position of a circle (used by tests and handy for debugging)
function circleWorld(pidx, name) return world(pidx, CIRCLE_POS[name]) end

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
      local off = (i - (n + 1) / 2) * CARD_W * 1.15
      local xz = { CIRCLE_POS.GC[1] + off, CIRCLE_POS.GC[2] }
      return { pos = world(c.owner, xz), rot = { 0, yaw + (c.rest and 90 or 0), 0 } }
    end
    return { pos = world(c.owner, CIRCLE_POS[c.circle] or { 0, 0 }, 0.04),
      rot = { 0, yaw + (c.rest and 90 or 0), 0 } }
  end
  if c.zone == "damage" then
    local i = U.indexOf(p.damage, c) or 1
    local xz = { ZONE_POS.damage[1], ZONE_POS.damage[2] - (i - 1) * 29 * S }
    return { pos = world(c.owner, xz, i * 0.01), rot = { 0, yaw + 90, face } }
  end
  if c.zone == "drop" then
    local i = U.indexOf(p.drop, c) or 1
    return { pos = world(c.owner, ZONE_POS.drop, i * 0.02), rot = { 0, yaw, 0 } }
  end
  if c.zone == "order" then
    local i = U.indexOf(p.order, c) or 1
    local xz = { ZONE_POS.order[1] + (i - 1) * 0.25 * CARD_W, ZONE_POS.order[2] }
    return { pos = world(c.owner, xz, i * 0.02), rot = { 0, yaw + (c.rest and 90 or 0), 0 } }
  end
  if c.zone == "trigger" then
    local i = U.indexOf(p.trigger, c) or 1
    return { pos = world(c.owner, { ZONE_POS.trigger[1] - (i - 1) * CARD_W * 1.1, ZONE_POS.trigger[2] }, 0.1), rot = { 0, yaw, 0 } }
  end
  if c.zone == "ridedeck" then
    local i = U.indexOf(p.ridedeck, c) or 1
    local xz = { ZONE_POS.ridedeck[1], ZONE_POS.ridedeck[2] - (i - 1) * 0.12 * CARD_W }
    return { pos = world(c.owner, xz, i * 0.01), rot = { 0, yaw, 180 } }
  end
  if c.zone == "gzone" then
    if c.faceUp then
      local ups = U.filter(p.gzone, function(x) return x.faceUp end)
      local i = U.indexOf(ups, c) or 1
      local xz = { ZONE_POS.gfaceup[1], ZONE_POS.gfaceup[2] - (i - 1) * 0.34 * CARD_W }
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
  measureCard(obj)
  if resetButtonCacheFor then resetButtonCacheFor(c.uid) end
  return obj
end

local syncErrors = {}
function syncCards()
  if not game then return end
  for uid, c in pairs(game.cards) do
    local ok, err = pcall(syncOne, uid, c)
    if not ok then syncErrors[#syncErrors + 1] = c.def.name .. ": " .. tostring(err) end
  end
  -- objects for cards that no longer exist (erased pseudo-cards)
  for uid, obj in pairs(objs) do
    if not game.cards[uid] then
      if obj and not (obj.isDestroyed and obj.isDestroyed()) then pcall(obj.destruct) end
      objs[uid] = nil lastTf[uid] = nil
    end
  end
end

function syncOne(uid, c)
  do
    local tf = layout(c)
    local obj = objs[uid]
    if obj and obj.isDestroyed and obj.isDestroyed() then obj = nil objs[uid] = nil lastTf[uid] = nil end
    if not tf then
      if obj then obj.destruct() objs[uid] = nil lastTf[uid] = nil inHand[uid] = nil end
    else
      local key = tfKey(tf)
      -- A card in a hand zone cannot be slid out by script: the hand pulls it
      -- back. When a card leaves the hand for the table, replace its object
      -- with a fresh one created on the right spot (as Fix board does).
      if obj and inHand[uid] and not tf.hand then
        obj.destruct()
        obj, objs[uid] = nil, nil
        inHand[uid] = nil
        if resetButtonCacheFor then resetButtonCacheFor(uid) end
      end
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
end

---------------------------------------------------------------------------
-- the mat: one printed image (assets/cards/mat.png) for both players,
-- scaled after loading so its zones line up with the coordinates above
---------------------------------------------------------------------------
-- two copies of a one-player mat: player 2's is turned 180 degrees
local mats = {}
local matFlip = { false, false }

local function matAlive(i) return mats[i] and not (mats[i].isDestroyed and mats[i].isDestroyed()) end

function matURL(i)
  local u = lobby.mat and lobby.mat[i]
  if u and u:find("%S") then return u end
  return IMAGE_BASE .. "mat_player.png"
end

-- TTS objects read upright for White when turned 180 degrees (as cards are,
-- see YAW), so player 1's mat uses 180 and player 2's (opposite seat) 0
local function matRot(i)
  local y = (i == 1) and 180 or 0
  if matFlip[i] then y = y + 180 end
  return { 0, y % 360, 0 }
end

function spawnMat()
  for i = 1, 2 do
    if matAlive(i) then mats[i].destruct() end
    local c = world(i, MAT_CENTER)
    local m = spawnObjectData({ data = {
      Name = "Custom_Tile", GMNotes = "vg:mat", Nickname = "Playmat " .. i, Locked = true, Tooltip = false,
      Grid = false, Snap = false,
      Transform = { posX = c[1], posY = TABLE_Y + 0.05, posZ = c[3], rotX = 0, rotY = matRot(i)[2], rotZ = 0, scaleX = 5, scaleY = 1, scaleZ = 5 },
      CustomImage = { ImageURL = matURL(i), ImageSecondaryURL = "", ImageScalar = 1.0, WidthScale = 0,
        CustomTile = { Type = 0, Thickness = 0.1, Stackable = false, Stretch = true } },
    }, position = { c[1], TABLE_Y + 0.05, c[3] }, rotation = matRot(i) })
    mats[i] = m
    Wait.condition(function() fitMat(i) end, function()
      return not matAlive(i) or not mats[i].loading_custom
    end, 20, function() fitMat(i) end)
  end
end

-- stretch a mat to the layout size; mats lie under the cards
function fitMat(i)
  if not matAlive(i) then return end
  local m = mats[i]
  m.setRotation(matRot(i))
  local b = m.getBounds()
  local sc = m.getScale()
  if b and b.size and b.size.x > 0.01 and b.size.z > 0.01 then
    m.setScale({ sc.x * MAT_W / b.size.x, sc.y, sc.z * MAT_H / b.size.z })
  end
  local c = world(i, MAT_CENTER)
  m.setPosition({ c[1], TABLE_Y + 0.05, c[3] })
  m.setLock(true)
  Wait.frames(function()
    if not matAlive(i) then return end
    local bb = mats[i].getBounds()
    if bb and bb.center and bb.size then
      local top = bb.center.y + bb.size.y / 2 + 0.02
      if not CARD_Y or top > CARD_Y then CARD_Y = top end
    end
    lastTf = {}
    if game then refresh() end
  end, 5)
end

function fitMats() for i = 1, 2 do fitMat(i) end end

-- measure a real card once and rescale the layout to it. Uses the card's
-- unrotated bounds, so a card that is still flipping or turning (on its way
-- to a hand, or resting) cannot give a wrong size.
local measured, measuring = false, false
function measureCard(obj)
  if measured or measuring then return end
  if not obj or not obj.getBoundsNormalized then return end
  measuring = true
  Wait.condition(function()
    measuring = false
    if measured or not obj or (obj.isDestroyed and obj.isDestroyed()) then return end
    local b = obj.getBoundsNormalized()
    local w = b and b.size and b.size.x
    if not w or w < 1.5 or w > 3.2 then return end -- implausible: keep the default
    measured = true
    if math.abs(w - CARD_W) / CARD_W > 0.03 then
      CARD_W = w
      computeLayout()
      lastTf = {}
      fitMats()
    end
  end, function() return not obj or (obj.isDestroyed and obj.isDestroyed()) or not obj.loading_custom end, 20,
  function() measuring = false end)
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

-- two copies of the label, one at each end of the card, so the text reads
-- upright for both players whichever way the card faces
function cardLabelButtons(c, clickFn)
  local t, col = cardLabel(c)
  if not t then return {} end
  local fn = clickFn or "noopClick"
  local r = {}
  for _, side in ipairs({ { 1.05, 0 }, { -1.05, 180 } }) do
    r[#r + 1] = { click_function = fn, function_owner = Global, label = t,
      position = { 0, 0.35, side[1] }, rotation = { 0, side[2], 0 }, width = 1050, height = 280, font_size = 180,
      color = { 0, 0, 0, 0.85 }, font_color = col, tooltip = c.def.name }
  end
  return r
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
  cardMenu = nil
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

-- a second look shortly after the cards were moved: any table card that is
-- not where it belongs (caught by a hand, knocked away) is put back
local verifyPending = false
function verifyBoard()
  verifyPending = false
  if not game then return end
  for uid, c in pairs(game.cards) do
    local obj = objs[uid]
    local tf = layout(c)
    if obj and tf and not tf.hand and not (obj.isDestroyed and obj.isDestroyed()) and not obj.held_by_color then
      local p = obj.getPosition()
      local dx, dz = p.x - tf.pos[1], p.z - tf.pos[3]
      if dx * dx + dz * dz > 0.25 then
        -- an instant move also gets a card out of a hand zone
        inHand[uid] = nil
        obj.setLock(true)
        obj.setPosition(tf.pos)
        obj.setRotation(tf.rot)
        lastTf[uid] = tfKey(tf)
        verifyFixes = (verifyFixes or 0) + 1
      end
    end
  end
  updateHighlights()
end

local lastAutoFix = -100
function refresh()
  syncErrors = {}
  local ok, err = pcall(function()
    syncCards()
    syncLabels()
    updateHighlights()
  end)
  if not ok then syncErrors[#syncErrors + 1] = tostring(err) end
  if #syncErrors > 0 then
    printToAll("[Vanguard table error] " .. table.concat(syncErrors, " | "), { 1, 0.4, 0.4 })
    -- rebuild the board by itself (at most once every few seconds)
    local now = (Time and Time.time) or (os and os.clock and os.clock()) or 0
    if now - lastAutoFix > 5 then
      lastAutoFix = now
      printToAll("Rebuilding the board automatically...", { 0.6, 0.9, 1 })
      Wait.frames(function() fixBoard() end, 10)
    end
  end
  if game and not verifyPending then
    verifyPending = true
    Wait.time(function() local okv, e = pcall(verifyBoard) verifyPending = false
      if not okv then printToAll("[Vanguard table error] " .. tostring(e), { 1, 0.4, 0.4 }) end end, 1.5)
  end
  local ok2, err2 = pcall(renderUI)
  if not ok2 then printToAll("[Vanguard UI error] " .. tostring(err2), { 1, 0.4, 0.4 }) end
end

-- destroy every card object and respawn them from the engine state
function fixBoard()
  for uid, o in pairs(objs) do
    if o and not (o.isDestroyed and o.isDestroyed()) then o.destruct() end
  end
  objs, lastTf, inHand = {}, {}, {}
  resetButtonCache()
  if matAlive(1) and matAlive(2) then fitMats() else spawnMat() end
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
  if lobbyMode() == "pvp" then
    for i = 1, 2 do
      if not (Player[SEATS[i]] and Player[SEATS[i]].seated) then
        broadcastToAll("PvP: nobody is seated at " .. SEATS[i] .. " yet. Player " .. i .. " must take the " .. SEATS[i] .. " seat to answer their prompts.", { 1, 0.6, 0.3 })
      end
    end
  end
  broadcastToAll("Starting " .. lobby.format .. " game - mode: " .. modeLabel() .. ".", { 0.6, 0.9, 1 })
  clearTable()
  spawnMat()
  game = G.new({ seed = math.random(1, 2147483646), format = fmt, db = DB, decks = decks,
    listeners = { log = function(msg) printToAll(msg, { 0.85, 0.85, 0.85 }) end,
      trigger = function(p, c, t) broadcastToAll(p.name .. ": " .. t:upper() .. " TRIGGER! (" .. c.def.name .. ")", { 1, 0.85, 0.2 }) end,
      manual = function(c, text)
        broadcastToAll(c.def.name .. ": finish this part by hand with the Manual panel - " .. text, { 1, 0.6, 0.2 })
      end } })
  hoverInfo = {}
  registerCardImages()
  co = coroutine.create(function() game:run() end)
  errorMsg = nil
  advance(nil)
end

function clearTable()
  for _, o in ipairs(getAllObjects()) do
    local n = o.getGMNotes and o.getGMNotes() or ""
    if n:sub(1, 3) == "vg:" and n ~= "vg:mat" then o.destruct() end
    if n == "vg:mat" and o ~= mats[1] and o ~= mats[2] then o.destruct() end
  end
  objs, lastTf, inHand, labels = {}, {}, {}, {}
  ringSig = ""
  if resetButtonCache then resetButtonCache() end
  Global.setVectorLines({})
end

---------------------------------------------------------------------------
-- highlighting and on-card click buttons
---------------------------------------------------------------------------
-- Buttons and highlights are only re-sent when they actually change: every
-- change is a network message to the other players, and re-creating every
-- button on every update could leave clients showing no labels at all.
local btnSig, hlSig = {}, {}

local function sigOf(list)
  local parts = {}
  for _, b in ipairs(list) do
    parts[#parts + 1] = table.concat({ b.click_function, b.label, b.tooltip or "", tostring(b.position[2]), tostring(b.position[3]),
      tostring(b.font_color and b.font_color[1] or ""), tostring(b.font_color and b.font_color[2] or "") }, "|")
  end
  return table.concat(parts, ";")
end

function resetButtonCache() btnSig, hlSig = {}, {} end
function resetButtonCacheFor(uid) btnSig[uid] = nil hlSig[uid] = nil end

-- rings drawn on the mat around the circles of a pending circle choice
local RING_COLORS = { { 0.3, 0.7, 1 }, { 1, 0.35, 0.35 } }
function updateCircleRings()
  local lines, sig = {}, ""
  if game and req and isCircleChoice(req) then
    local r = CARD_W * 0.95
    for _, o in ipairs(req.options) do
      local pos = CIRCLE_POS[o.circle]
      if pos then
        sig = sig .. req.player .. o.circle .. ","
        local c = world(req.player, pos, 0.05)
        local pts = {}
        for k = 0, 23 do
          local a = k / 24 * 2 * math.pi
          pts[#pts + 1] = { c[1] + math.cos(a) * r, c[2], c[3] + math.sin(a) * r }
        end
        lines[#lines + 1] = { points = pts, color = RING_COLORS[req.player] or { 1, 1, 0 }, thickness = 0.12, loop = true }
      end
    end
  end
  if sig ~= ringSig then
    ringSig = sig
    Global.setVectorLines(lines)
  end
end

function updateHighlights()
  updateCircleRings()
  local clickable, effectReady = {}, {}
  if req and req.kind ~= "wait" and req.kind ~= "yesno" and req.options then
    for i, opt in ipairs(req.options) do
      if opt.card and not clickable[opt.card.uid] then clickable[opt.card.uid] = i end
      if opt.card and opt.kind == "act" then effectReady[opt.card.uid] = true end
    end
  end
  -- "Use X's ability?" questions light up the card they come from
  local asking = req and req.kind == "yesno" and req.source and req.source.uid
  for uid, o in pairs(objs) do
    if o and not (o.isDestroyed and o.isDestroyed()) then
      local c = game.cards[uid]
      local i = clickable[uid]
      local want, hl = {}, nil
      if c and i then
        local opt = req.options[i]
        hl = HL.select
        if req.kind == "action" then hl = HL.action end
        if req.standby then hl = HL.standby end
        if effectReady[uid] then hl = HL.effect end
        if picked[i] then hl = HL.picked end
        if cardMenu and cardMenu.uid == uid then hl = HL.picked end
        if c.zone ~= "hand" then
          local up = c.faceUp ~= false
          want[#want + 1] = { click_function = "cardClick" .. i, function_owner = Global, label = "",
            position = { 0, up and 0.3 or -0.3, 0 }, rotation = { 0, 0, up and 0 or 180 },
            width = 750, height = 1050, color = { 1, 1, 1, 0.02 }, tooltip = opt.label or "" }
        end
      end
      if c and asking == uid then hl = HL.standby end
      if c then
        for _, b in ipairs(cardLabelButtons(c, i and ("cardClick" .. i) or nil)) do want[#want + 1] = b end
        if effectReady[uid] and c.zone ~= "hand" then
          for _, side in ipairs({ { 0.55, 0 }, { -0.55, 180 } }) do
            want[#want + 1] = { click_function = "cardClick" .. i, function_owner = Global, label = "EFFECT READY",
              position = { 0, 0.36, side[1] }, rotation = { 0, side[2], 0 }, width = 1000, height = 200, font_size = 130,
              color = { 1, 0.45, 0, 0.9 }, font_color = { 0, 0, 0 }, tooltip = "Click to activate" }
          end
        end
      end
      local sig = sigOf(want)
      if btnSig[uid] ~= sig then
        btnSig[uid] = sig
        o.clearButtons()
        for _, b in ipairs(want) do o.createButton(b) end
      end
      local hs = hl and table.concat(hl, ",") or "off"
      if hlSig[uid] ~= hs then
        hlSig[uid] = hs
        if hl then o.highlightOn(hl) else o.highlightOff() end
      end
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
    if req.kind == "action" then
      local list, hasAct = {}, false
      for k, x in ipairs(req.options) do
        if x.card and x.card.uid == o.card.uid then list[#list + 1] = k if x.kind == "act" then hasAct = true end end
      end
      if hasAct or #list > 1 then
        if not canAnswer(color) then return end
        if cardMenu and cardMenu.uid == o.card.uid and cardMenu.color == color then cardMenu = nil
        else cardMenu = { color = color, uid = o.card.uid, seq = reqSeq } end
        refresh()
        return
      end
    end
    chooseOption(color, i, reqSeq)
  end
end

function uiCardMenu(player, value)
  local seq, i = value:match("^(%d+)_(%d+)$")
  seq, i = tonumber(seq), tonumber(i)
  cardMenu = nil
  if not seq then refresh() return end
  chooseOption(player.color, i, seq)
end

function uiCardMenuClose()
  cardMenu = nil
  refresh()
end

function canAnswer(color)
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
  local best, bd = nil, CARD_W * 1.3
  local p = game.players[pidx]
  local names = U.copy(p.circleList)
  names[#names + 1] = "GC"
  for _, n in ipairs(names) do
    local w = world(pidx, CIRCLE_POS[n] or { 0, 0 })
    local dx, dz = pos.x - w[1], pos.z - w[3]
    local d = math.sqrt(dx * dx + dz * dz)
    if n == "GC" then d = math.max(0, math.abs(dz) - 0.5) + math.max(0, math.abs(dx) - 2.5 * CARD_W) end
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
  if not game then return "Cardfight!! Vanguard - Automated  (lobby - mode: " .. modeLabel() .. ")   build " .. BUILD_VERSION end
  local parts = { "[" .. modeLabel() .. "]  build " .. BUILD_VERSION .. "   Turn " .. game.turn .. " - " .. (game.players[game.turnPlayer].name) .. " - " .. game.phase:upper() .. " PHASE" }
  for i, p in ipairs(game.players) do
    local s = string.format("%s [%s]  DMG %d  Hand %d  Deck %d  Soul %d  Drop %d", p.name, SEATS[i], #p.damage, #p.hand, #p.deck, #p.soul, #p.drop)
    if game.format == "standard" then s = s .. "  Energy " .. p.energy end
    if game.format == "premium" then s = s .. "  GB " .. game:gbCount(p) end
    parts[#parts + 1] = s
  end
  return table.concat(parts, "\n")
end

-- a circle choice (every option names a circle): laid out like the mat
function isCircleChoice(r)
  if not r or r.kind ~= "select" or not r.options or #r.options == 0 then return false end
  for _, o in ipairs(r.options) do if not o.circle or o.card or not o.row then return false end end
  return true
end

local function circleGrid(pidx)
  local x = {}
  local byPos, cols = {}, { [1] = true, [2] = true, [3] = true }
  for i, o in ipairs(req.options) do
    byPos[o.row .. ":" .. o.col] = i
    cols[o.col] = true
  end
  local colList = {}
  for c in pairs(cols) do colList[#colList + 1] = c end
  table.sort(colList)
  local p = game.players[pidx]
  x[#x + 1] = '<Text fontSize="13" color="#ff9999" preferredHeight="20">^ opponent\'s side ^</Text>'
  for row = 1, 2 do
    x[#x + 1] = '<Text fontSize="12" color="#aaaaaa" preferredHeight="16">' .. (row == 1 and "FRONT ROW" or "BACK ROW") .. '</Text>'
    x[#x + 1] = '<HorizontalLayout preferredHeight="62" spacing="3">'
    for _, col in ipairs(colList) do
      local i = byPos[row .. ":" .. col]
      if i then
        local o = req.options[i]
        local col2 = picked[i] and "#8a2a7a" or "#2a5a8a"
        x[#x + 1] = '<Button fontSize="12" colors="' .. col2 .. '|#4a8aca|#223344|#222222" textColor="#ffffff" onClick="uiOption(' .. reqSeq .. '_' .. i .. ')">' .. esc(o.short .. "\n" .. o.detail) .. '</Button>'
      else
        local n
        for k, info in pairs(G.CIRCLE_INFO) do if info.row == row and info.col == col then n = k end end
        local u = n and p.circles[n]
        local t = n and (G.CIRCLE_INFO[n].name:gsub(" %(.*", "") .. "\n" .. (u and u.def.name or "-")) or ""
        x[#x + 1] = '<Button fontSize="11" interactable="false" colors="#1a1a22|#1a1a22|#1a1a22|#1a1a22" textColor="#777777">' .. esc(t) .. '</Button>'
      end
    end
    x[#x + 1] = '</HorizontalLayout>'
  end
  x[#x + 1] = '<Text fontSize="13" color="#99ccff" preferredHeight="20">v your side (you sit here) v</Text>'
  return table.concat(x)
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
        x[#x + 1] = '<Text fontSize="16" fontStyle="Bold" color="#ffa040" preferredHeight="24">EFFECTS YOU CAN USE NOW: ' .. nAct .. ' (orange cards)</Text>'
      end
      x[#x + 1] = '<Text fontSize="13" color="#aaaaaa" preferredHeight="34">Click an option, click a glowing card, or drag a glowing hand card onto a circle.</Text>'
    elseif req.kind == "select" and req.max > 1 then
      local n = 0
      for _ in pairs(picked) do n = n + 1 end
      x[#x + 1] = '<Text fontSize="14" color="#aaaaaa" preferredHeight="22">Choose ' .. req.min .. ' to ' .. req.max .. ' (selected ' .. n .. ')</Text>'
    end
    if isCircleChoice(req) then
      x[#x + 1] = '<Text fontSize="13" color="#aaaaaa" preferredHeight="20">The glowing rings on your mat show the same circles.</Text>'
      x[#x + 1] = circleGrid(pidx)
    end
    x[#x + 1] = '<VerticalScrollView preferredHeight="' .. (isCircleChoice(req) and 140 or 330) .. '" color="#00000000"><VerticalLayout spacing="3" childForceExpandHeight="false" preferredHeight="' .. (#req.options * 40) .. '">'
    -- effects first, then everything else (indices stay the engine's)
    local order = {}
    for i, o in ipairs(req.options) do if o.kind == "act" then order[#order + 1] = i end end
    for i, o in ipairs(req.options) do if o.kind ~= "act" then order[#order + 1] = i end end
    for _, i in ipairs(order) do
      local o = req.options[i]
      local col = "#334455"
      if o.kind == "act" then col = "#b85a00" end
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

MODES = {
  { key = "pvp", label = "PvP (2 players)", help = "Two people: Player 1 sits at " .. SEATS[1] .. ", Player 2 at " .. SEATS[2] .. ". Each answers only their own prompts." },
  { key = "solo", label = "Solo (both sides)", help = "One person controls both sides. Handy for testing decks." },
  { key = "bot", label = "Vs Bot (practice)", help = "You play Player 1 (" .. SEATS[1] .. "); a simple bot plays Player 2." },
}
function lobbyMode() return lobby.bot and "bot" or (lobby.solo and "solo" or "pvp") end
function modeLabel()
  local m = lobbyMode()
  return m == "pvp" and "PvP" or (m == "solo" and "Solo" or "Vs Bot")
end

local function lobbyPanel()
  local x = {}
  x[#x + 1] = '<Panel width="640" height="670" color="#101020f0" id="lobby">'
  x[#x + 1] = '<VerticalLayout padding="14 14 14 14" spacing="6" childForceExpandHeight="false">'
  x[#x + 1] = '<Text fontSize="26" fontStyle="Bold" color="#ffd760" preferredHeight="40">Cardfight!! Vanguard - Automated Table</Text>'
  x[#x + 1] = '<Text fontSize="13" color="#9999bb" preferredHeight="18">build ' .. esc(BUILD_VERSION) .. '</Text>'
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
  local mode = lobbyMode()
  x[#x + 1] = '<Text fontSize="16" fontStyle="Bold" color="#ffffff" preferredHeight="24">Game mode:</Text>'
  x[#x + 1] = '<HorizontalLayout preferredHeight="40" spacing="6">'
  for _, m in ipairs(MODES) do
    local on = mode == m.key
    x[#x + 1] = button((on and "> " or "") .. m.label, "uiMode(" .. m.key .. ")", 'fontSize="14" fontStyle="' .. (on and "Bold" or "Normal") .. '" colors="' .. (on and "#8a6a1a" or "#333344") .. '|#aa8a3a|#5a4a1a|#222222" textColor="#ffffff"')
  end
  x[#x + 1] = '</HorizontalLayout>'
  for _, m in ipairs(MODES) do
    if m.key == mode then x[#x + 1] = '<Text fontSize="13" color="#ffd760" preferredHeight="22">' .. esc(m.help) .. '</Text>' end
  end
  x[#x + 1] = '<HorizontalLayout preferredHeight="30" spacing="4">'
  for i = 1, 2 do
    x[#x + 1] = '<InputField fontSize="11" onEndEdit="uiMat' .. i .. '" placeholder="Player ' .. i .. ' playmat image URL (blank = default)">' .. esc(lobby.mat[i]) .. '</InputField>'
  end
  x[#x + 1] = '</HorizontalLayout>'
  x[#x + 1] = button("Rotate mats 180 (if the zones on the mat face the wrong way)", "uiFlipMat", 'preferredHeight="28" fontSize="13"')
  x[#x + 1] = button("START GAME (" .. modeLabel() .. ")", "uiStart", 'preferredHeight="50" fontSize="22" colors="#2a7a2a|#3a9a3a|#1a5a1a|#222222" textColor="#ffffff"')
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end

local function viewerPanel(color)
  local v = viewer[color]
  if not v then return "" end
  local x = { '<Panel rectAlignment="MiddleLeft" offsetXY="390 0" width="360" height="460" color="#101018f0" visibility="' .. color .. '">' }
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

-- screen-space list of every unit's power for both players (does not depend on card labels)
local ALL_COLORS = { "White", "Red", "Blue", "Green", "Yellow", "Orange", "Purple", "Pink", "Teal", "Brown", "Grey", "Black" }

-- the menu that opens when you click a card with an effect (or several actions)
local function cardMenuPanel()
  if not cardMenu or cardMenu.seq ~= reqSeq or not req or req.kind ~= "action" then return "" end
  local c = game.cards[cardMenu.uid]
  if not c then return "" end
  local items = {}
  for i, o in ipairs(req.options) do if o.card == c then items[#items + 1] = i end end
  table.sort(items, function(a, b)
    local ka, kb = req.options[a].kind == "act" and 0 or 1, req.options[b].kind == "act" and 0 or 1
    if ka ~= kb then return ka < kb end
    return a < b
  end)
  local x = {}
  local vis = lobby.solo and "" or (' visibility="' .. cardMenu.color .. '|Black"')
  x[#x + 1] = '<Panel rectAlignment="MiddleCenter" offsetXY="0 40" width="560" height="' .. (150 + #items * 50) .. '" color="#151008f4"' .. vis .. ' id="cardMenu">'
  x[#x + 1] = '<VerticalLayout padding="10 10 10 10" spacing="5" childForceExpandHeight="false">'
  x[#x + 1] = '<Text fontSize="19" fontStyle="Bold" color="#ffb060" preferredHeight="28">' .. esc(c.def.name) .. '</Text>'
  x[#x + 1] = '<Text fontSize="12" color="#dddddd" preferredHeight="60" alignment="UpperLeft">' .. esc((c.def.text or ""):sub(1, 400)) .. '</Text>'
  for _, i in ipairs(items) do
    local o = req.options[i]
    local act = o.kind == "act"
    local label = act and ("ACTIVATE: " .. (o.label or ""):gsub("^Activate ", "")) or (o.label or "")
    x[#x + 1] = '<Button preferredHeight="44" fontSize="14" colors="' .. (act and "#b85a00" or "#334455") .. '|#e07a20|#6a3500|#222222" textColor="#ffffff" onClick="uiCardMenu(' .. reqSeq .. '_' .. i .. ')">' .. esc(label) .. '</Button>'
  end
  x[#x + 1] = button("Cancel", "uiCardMenuClose", 'preferredHeight="32" fontSize="14" colors="#553333|#774444|#332222|#222222" textColor="#ffffff"')
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end

---------------------------------------------------------------------------
-- Card Info panel (like Dueling Nexus): hovering a card shows it large, with
-- live stats and its text. Only shows what that player is allowed to see.
---------------------------------------------------------------------------
-- card pictures for the panel are registered as UI assets once per game
function registerCardImages()
  local seen, list = {}, { { name = "card_back", url = IMAGE_BASE .. "back.png" } }
  for _, c in pairs(game.cards) do
    if not seen[c.def.id] then
      seen[c.def.id] = true
      list[#list + 1] = { name = "card_" .. c.def.id:gsub("[^%w]", "_"), url = faceURL(c.def) }
    end
  end
  if UI.setCustomAssets then UI.setCustomAssets(list) end
end

local function assetOf(def) return "card_" .. def.id:gsub("[^%w]", "_") end

-- may the player at `color` see this card's face?
function canSeeCard(color, c)
  if c.zone == "deck" then return false end
  if c.zone == "field" then return true end
  local pidx = pidxOf(color)
  local own = lobby.solo or pidx == c.owner or color == "Black"
  if c.zone == "hand" or c.zone == "ridedeck" then return own end
  return c.faceUp or own
end

local function rich(s) return (tostring(s or ""):gsub("<", "‹"):gsub(">", "›")) end

-- card text with the parts Dueling Nexus highlights: ability headers,
-- the timing / condition (up to the first comma) and the cost
function richCardText(text)
  local t = rich(text):gsub("\r", "")
  -- each ability on its own paragraph
  t = t:gsub("%s*(%[AUTO%])", "\n%1"):gsub("%s*(%[ACT%])", "\n%1"):gsub("%s*(%[CONT%])", "\n%1")
  t = t:gsub("%s*(【)", "\n%1"):gsub("^\n+", "")
  local out = {}
  for line in (t .. "\n"):gmatch("([^\n]*)\n") do
    if line:find("%S") then
      -- header: [AUTO](VC)[1/Turn]:
      local head, rest = line:match("^(%[%a+%][^:]-:)%s*(.*)$")
      if not head then head, rest = "", line end
      -- timing / condition up to the first comma
      local lead, tail = rest:match("^(When[^,]-,)(.*)$")
      if not lead then lead, tail = rest:match("^(At [^,]-,)(.*)$") end
      if not lead then lead, tail = rest:match("^(During [^,]-,)(.*)$") end
      if not lead then lead, tail = rest:match("^(Limit Break %d[^:]-:)(.*)$") end
      if not lead then lead, tail = "", rest end
      tail = tail:gsub("(COST %b[])", "<color=#ff8c8c>%1</color>")
      out[#out + 1] = (head ~= "" and ("<color=#ffa040><b>" .. head .. "</b></color> ") or "")
        .. (lead ~= "" and ("<color=#ffe066>" .. lead .. "</color>") or "") .. tail
    end
  end
  return table.concat(out, "\n")
end

local SKILL_NAME = { boost = "Boost", intercept = "Intercept", twin = "Twin Drive", triple = "Triple Drive" }
local TRIGGER_NAME = { crit = "Critical", draw = "Draw", stand = "Stand", heal = "Heal", front = "Front", over = "Over" }

function cardInfoBody(color)
  local c = game and hoverInfo[color] and game.cards[hoverInfo[color]]
  if not c then return nil end
  local d = c.def
  if not canSeeCard(color, c) then
    return { image = "card_back", name = "Face-down card", stats = "", text = "" }
  end
  local st = {}
  local kind = d.type == "g" and "G Unit" or (d.type == "order" and "Order" or "Unit")
  st[#st + 1] = "<b>" .. kind .. (d.grade and ("  Grade " .. d.grade) or "") .. "</b>"
  local tribe = {}
  for _, k in ipairs({ "nation", "clan", "race" }) do if d[k] and d[k] ~= "" then tribe[#tribe + 1] = rich(d[k]) end end
  if #tribe > 0 then st[#st + 1] = table.concat(tribe, " / ") end
  if d.type ~= "order" then
    local pw = d.power or 0
    local line = "Power " .. pw
    if c.zone == "field" and not c.heart then
      local now = game:power(c)
      if now ~= pw then line = line .. "  <color=" .. (now > pw and "#7dff7d" or "#ff7d7d") .. "><b>(now " .. now .. ")</b></color>" end
    end
    if d.shield and d.shield > 0 then line = line .. "   Shield " .. d.shield end
    local cr = (c.zone == "field" and not c.heart) and game:critical(c) or (d.critical or 1)
    line = line .. "   Critical " .. cr
    st[#st + 1] = line
  end
  local extra = {}
  if d.skill and SKILL_NAME[d.skill] then extra[#extra + 1] = SKILL_NAME[d.skill] end
  if d.trigger then extra[#extra + 1] = (TRIGGER_NAME[d.trigger] or d.trigger) .. " Trigger" end
  if d.sentinel then extra[#extra + 1] = "Sentinel" end
  if d.persona then extra[#extra + 1] = "Persona Ride" end
  if d.gift then extra[#extra + 1] = "Imaginary Gift: " .. d.gift:sub(1, 1):upper() .. d.gift:sub(2) end
  if #extra > 0 then st[#st + 1] = table.concat(extra, "  |  ") end
  local text = richCardText(d.text or "")
  local notes = {}
  if req and req.kind == "action" and pidxOf(color) == req.player then
    for _, o in ipairs(req.options) do
      if o.card == c and o.kind == "act" then notes[#notes + 1] = "<color=#ffa040><b>EFFECT READY - click the card to activate</b></color>" break end
    end
  end
  if d.textReport and #d.textReport.notes > 0 then
    notes[#notes + 1] = "<color=#ff9a50>Not fully automated: " .. rich(table.concat(d.textReport.notes, "; ")) .. "</color>"
  end
  if #notes > 0 then text = text .. "\n\n" .. table.concat(notes, "\n") end
  return { image = assetOf(d), name = rich(d.name), stats = table.concat(st, "\n"), text = text,
    id = d.id }
end

function cardInfoText(b)
  local t = b.stats ~= "" and ("<color=#d8d8ff>" .. b.stats .. "</color>") or ""
  if b.text ~= "" then t = t .. (t ~= "" and "\n\n" or "") .. b.text end
  return t
end

-- XML for one player's panel (rendered with the rest of the UI)
local function cardInfoPanel(color)
  if cardInfoHidden[color] then return "" end
  local b = cardInfoBody(color)
  local active = b and "true" or "false"
  b = b or { image = "card_back", name = "", stats = "", text = "" }
  local x = {}
  x[#x + 1] = '<Panel id="ci_' .. color .. '" active="' .. active .. '" visibility="' .. color .. '" rectAlignment="UpperLeft" offsetXY="20 -10" width="360" height="700" color="#0c0c18f2">'
  x[#x + 1] = '<VerticalLayout padding="12 12 10 10" spacing="4" childForceExpandHeight="false" childForceExpandWidth="true" childAlignment="UpperLeft">'
  x[#x + 1] = '<HorizontalLayout preferredHeight="30" spacing="4"><Text id="ciName_' .. color .. '" fontSize="17" fontStyle="Bold" color="#ffffff" alignment="MiddleLeft" flexibleWidth="1" resizeTextForBestFit="true" resizeTextMinSize="11" resizeTextMaxSize="17">' .. esc(b.name) .. '</Text>'
  x[#x + 1] = button("x", "uiCardInfoClose", 'preferredWidth="30" flexibleWidth="0" fontSize="14"') .. '</HorizontalLayout>'
  x[#x + 1] = '<Image id="ciImg_' .. color .. '" image="' .. b.image .. '" preserveAspect="true" preferredHeight="280"/>'
  -- stats and card text share one text box (the stats line is known to
  -- display; the text wraps and shrinks to fit instead of scrolling)
  x[#x + 1] = '<Text id="ciBody_' .. color .. '" fontSize="14" color="#ffffff" preferredHeight="340" flexibleHeight="1" alignment="UpperLeft" horizontalOverflow="Wrap" verticalOverflow="Truncate" resizeTextForBestFit="true" resizeTextMinSize="9" resizeTextMaxSize="14">' .. esc(cardInfoText(b)) .. '</Text>'
  x[#x + 1] = '</VerticalLayout></Panel>'
  return table.concat(x)
end

-- update just that player's panel without rebuilding the whole UI
local function pushCardInfo(color)
  local b = cardInfoBody(color)
  if not b or cardInfoHidden[color] then return end
  UI.setAttribute("ciImg_" .. color, "image", b.image)
  UI.setValue("ciName_" .. color, b.name)
  UI.setValue("ciBody_" .. color, cardInfoText(b))
  UI.setAttribute("ci_" .. color, "active", "true")
end

function onObjectHover(color, obj)
  if not game or not color or color == "Grey" then return end
  local uid = uidOf(obj)
  if not uid or not game.cards[uid] then return end -- keep showing the last card
  if hoverInfo[color] == uid then return end
  hoverInfo[color] = uid
  pcall(pushCardInfo, color)
end

function uiCardInfoClose(player)
  cardInfoHidden[player.color] = true
  renderUI()
end

function uiCardInfoToggle(player)
  cardInfoHidden[player.color] = not cardInfoHidden[player.color] or nil
  renderUI()
end

local function fieldPowerPanel()
  if not game then return "" end
  local lines = {}
  for i, p in ipairs(game.players) do
    lines[#lines + 1] = "<b>" .. p.name .. "</b>"
    for _, n in ipairs(p.circleList) do
      local u = p.circles[n]
      if u then
        local t = n .. "  " .. u.def.name .. "  <b>" .. fmtK(game:power(u)) .. "</b>"
        local cr = game:critical(u)
        if cr ~= 1 then t = t .. "  C" .. cr end
        if u.rest then t = t .. "  (rest)" end
        lines[#lines + 1] = t
      end
    end
    if #p.gc > 0 then
      local sh = 0
      for _, g in ipairs(p.gc) do sh = sh + game:shield(g) end
      lines[#lines + 1] = "GC  " .. #p.gc .. " guardian(s), shield <b>" .. fmtK(sh) .. "</b>"
    end
  end
  local vis = {}
  local anyHidden = false
  for _, c in ipairs(ALL_COLORS) do if powersHidden[c] then anyHidden = true else vis[#vis + 1] = c end end
  local va = anyHidden and (' visibility="' .. table.concat(vis, "|") .. '"') or ""
  return '<Panel rectAlignment="UpperRight" offsetXY="-10 -10" width="330" height="' .. (24 + #lines * 19) .. '" color="#000000b8"' .. va .. '>'
    .. '<Text fontSize="13" alignment="UpperLeft" color="#ffffff" rectAlignment="UpperLeft" offsetXY="6 -4">'
    .. esc(table.concat(lines, "\n")) .. '</Text></Panel>'
end

function uiPowers(player)
  powersHidden[player.color] = not powersHidden[player.color] or nil
  renderUI()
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
    x[#x + 1] = fieldPowerPanel()
    for _, color in ipairs(SEATS) do x[#x + 1] = cardInfoPanel(color) end
    if (not lobby.solo) then x[#x + 1] = cardInfoPanel("Black") end
    x[#x + 1] = cardMenuPanel()
    if lobby.solo then
      -- one person plays both sides: show whichever player is being asked
      x[#x + 1] = decisionPanel((req and req.player) or 1)
    else
      x[#x + 1] = decisionPanel(1)
      x[#x + 1] = decisionPanel(2)
    end
    -- log
    local logs = {}
    for i = math.max(1, #game.logLines - 9), #game.logLines do logs[#logs + 1] = game.logLines[i] end
    x[#x + 1] = '<Panel rectAlignment="LowerLeft" offsetXY="10 90" width="440" height="230" color="#000000a8"><Text fontSize="12" alignment="LowerLeft" color="#e0e0e0">' .. esc(table.concat(logs, "\n")) .. '</Text></Panel>'
    -- viewer buttons
    x[#x + 1] = '<HorizontalLayout rectAlignment="LowerLeft" offsetXY="10 330" width="660" height="30" spacing="3">'
    for _, z in ipairs({ { "soul", "My Soul" }, { "drop", "My Drop" }, { "odrop", "Opp Drop" }, { "gzone", "G Zone" }, { "damage", "Damage" } }) do
      x[#x + 1] = button(z[2], "uiView(" .. z[1] .. ")", 'fontSize="12"')
    end
    x[#x + 1] = button("Powers", "uiPowers", 'fontSize="12"')
    x[#x + 1] = button("Card Info", "uiCardInfoToggle", 'fontSize="12"')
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
function uiMat1(player, value) lobby.mat[1] = value or "" spawnMat() end
function uiMat2(player, value) lobby.mat[2] = value or "" spawnMat() end
function uiMode(player, value)
  lobby.solo, lobby.bot = value == "solo", value == "bot"
  renderUI()
end
function uiSolo() uiMode(nil, lobby.solo and "pvp" or "solo") end
function uiBot() uiMode(nil, lobby.bot and "pvp" or "bot") end
function uiStart() startGame() end
-- if the mats appear turned around in your TTS, turn each one 180 degrees in place
function uiFlipMat()
  matFlip[1], matFlip[2] = not matFlip[1], not matFlip[2]
  fitMats()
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
function onLoad(saved)
  if saved and saved ~= "" and JSON and JSON.decode then
    local ok, st = pcall(JSON.decode, saved)
    if ok and type(st) == "table" then
      lobby.mat = st.mat or lobby.mat
      lobby.text = st.text or lobby.text
      lobby.deck = st.deck or lobby.deck
      lobby.format = st.format or lobby.format
      lobby.solo, lobby.bot = st.solo == true, st.bot == true
      if st.flip then matFlip = st.flip end
    end
  end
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
function onSave()
  return JSON.encode({ mat = lobby.mat, text = lobby.text, deck = lobby.deck, format = lobby.format, flip = matFlip, solo = lobby.solo, bot = lobby.bot })
end
