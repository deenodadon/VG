-- Small helpers shared by the engine. Pure Lua 5.2 (MoonSharp-compatible: no goto, no bit ops).
local U = {}

function U.copy(t)
  local r = {}
  for k, v in pairs(t) do r[k] = v end
  return r
end

function U.indexOf(list, v)
  for i = 1, #list do if list[i] == v then return i end end
  return nil
end

function U.removeValue(list, v)
  local i = U.indexOf(list, v)
  if i then table.remove(list, i) end
  return i
end

function U.filter(list, fn)
  local r = {}
  for i = 1, #list do if fn(list[i]) then r[#r + 1] = list[i] end end
  return r
end

function U.map(list, fn)
  local r = {}
  for i = 1, #list do r[i] = fn(list[i]) end
  return r
end

function U.contains(list, v) return U.indexOf(list, v) ~= nil end

function U.count(list, fn)
  local n = 0
  for i = 1, #list do if fn(list[i]) then n = n + 1 end end
  return n
end

function U.join(list, sep)
  local parts = {}
  for i = 1, #list do parts[i] = tostring(list[i]) end
  return table.concat(parts, sep or ", ")
end

-- Deterministic RNG (Park-Miller) so games can be replayed from a seed.
local RNG = {}
RNG.__index = RNG
function U.rng(seed)
  local s = math.floor(seed or os.time()) % 2147483647
  if s <= 0 then s = s + 2147483646 end
  return setmetatable({ s = s }, RNG)
end
function RNG:next()
  self.s = (self.s * 16807) % 2147483647
  return self.s
end
function RNG:int(a, b) -- inclusive
  return a + (self:next() % (b - a + 1))
end
function RNG:shuffle(list)
  for i = #list, 2, -1 do
    local j = self:int(1, i)
    list[i], list[j] = list[j], list[i]
  end
end

function U.fmtPower(n)
  if n >= 100000000 then return tostring(n) end
  return tostring(n)
end

return U
