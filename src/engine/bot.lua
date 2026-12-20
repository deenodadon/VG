-- Simple decision-maker used for automated testing (and an optional practice opponent).
local B = {}

local function score(opt)
  local k = opt.kind
  if k == "rideDeck" then return 100 end
  if k == "ride" then return 90 + (opt.card.def.grade or 0) end
  if k == "stride" then return 95 end
  if k == "call" then return 50 + (opt.card.def.power or 0) / 1000 end
  if k == "act" then return 40 end
  if k == "order" then return 30 end
  if k == "attack" then return 60 + (opt.card.circle == "VC" and 0 or 5) end
  if k == "move" then return -1 end
  if k == "skip" then return 0 end
  return 1 -- end / pass
end

function B.decide(game, req, rng)
  local n = #req.options
  if req.kind == "yesno" then return { 1 } end
  if req.kind == "action" then
    local p = game.players[req.player]
    if req.phase == "guard" then
      local b = game.battle
      local t = b and b.targets[1]
      if t then
        local need = game:power(b.attacker) - (game:power(t) + game:guardShield(t))
        if need >= 0 and (t.circle == "VC" and #p.damage >= 3) then
          for i, o in ipairs(req.options) do
            if o.kind == "guard" or o.kind == "intercept" or o.kind == "gguard" then return { i } end
          end
        end
      end
      return { n }
    end
    local best, bi = -1e9, n
    for i, o in ipairs(req.options) do
      local s = score(o)
      if o.kind == "call" and req.phase == "main" then
        -- don't overwrite own units endlessly
        local free = false
        for _, c in ipairs(o.circles) do if not p.circles[c] then free = true end end
        if not free then s = -5 end
      end
      if o.kind == "act" and (o.card.used and false) then s = -5 end
      if s > best then best, bi = s, i end
    end
    local ans = { bi }
    local o = req.options[bi]
    if o.kind == "call" then
      for _, c in ipairs(o.circles) do if not p.circles[c] then ans.circle = c break end end
    end
    return ans
  end
  -- select: prefer first options, take max for "up to", min otherwise
  local k = req.min
  if req.min == 0 and req.max > 0 then k = req.max end
  if req.prompt and req.prompt:find("Mulligan") then k = 0 end
  local ans = {}
  for i = 1, k do ans[i] = i end
  -- randomise a bit so different paths get exercised
  if rng and k == 1 and n > 1 then ans[1] = rng:int(1, n) end
  if k == 0 and req.min == 0 then return {} end
  return ans
end

return B
