-- Helpers for writing card definitions. See docs/CARD_SCRIPTING.md.
local L = {}

-- Build the printed text of a card from its abilities.
function L.finish(d)
  d.type = d.type or "unit"
  d.critical = d.critical or 1
  if d.shield == nil and d.type == "unit" then
    d.shield = ((d.grade or 0) >= 3) and 0 or ((d.grade or 0) == 2 and 5000 or 10000)
  end
  if not d.text then
    local parts = {}
    for _, ab in ipairs(d.abilities or {}) do
      local head = "[" .. ab.type .. "]"
      if ab.zones then head = head .. "(" .. table.concat(ab.zones, "/") .. ")" end
      if ab.once then head = head .. "[1/Turn]" end
      parts[#parts + 1] = head .. ": " .. (ab.text or "")
    end
    if d.order and d.order.text then parts[#parts + 1] = d.order.text end
    d.text = table.concat(parts, "\n")
  end
  return d
end

-- Perfect-guard sentinel ability (used by many cards).
function L.perfectGuard()
  return {
    type = "AUTO", on = "placed", zones = { "GC" }, cost = { discard = 1 },
    text = "When placed, COST [discard a card from your hand], choose one of your units, and it cannot be hit until end of that battle.",
    filter = function(ctx, ev) return ev.by == "guard" end,
    effect = function(ctx)
      local b = ctx:battle()
      local list = b and b.targets or ctx:units("me", "field")
      local u = ctx:choose(list, 1, 1, "Choose a unit that cannot be hit")[1]
      if u then ctx:cannotBeHit(u) end
    end,
  }
end

-- "When this unit is rode upon, if you went second, draw a card."
function L.starterDraw()
  return {
    type = "AUTO", on = "rode_upon", text = "When this unit is rode upon, if you went second, draw a card.",
    condition = function(ctx) return ctx:wentSecond() end,
    effect = function(ctx) ctx:draw(1) end,
  }
end

-- "When this unit is rode upon, you may call this card to a rear-guard circle."
function L.rideCall()
  return {
    type = "AUTO", on = "rode_upon", optional = true,
    text = "When this unit is rode upon, you may call this card to a rear-guard circle.",
    effect = function(ctx) if ctx.card.zone == "soul" then ctx:call(ctx.card) end end,
  }
end

-- Forerunner (14.8)
function L.forerunner()
  return {
    type = "AUTO", on = "rode_upon", optional = true,
    text = "Forerunner (When a unit of the same clan rides this unit, you may call this unit to a rear-guard circle).",
    filter = function(ctx, ev) return ev.by and ev.by.def.clan == ctx.card.def.clan end,
    effect = function(ctx) if ctx.card.zone == "soul" then ctx:call(ctx.card) end end,
  }
end

function L.trigger(t, extra)
  local d = extra or {}
  d.grade = 0
  d.trigger = t
  d.skill = d.skill or "boost"
  return d
end

return L
