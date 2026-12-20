-- Prints the card database as JSON (used by gen_assets.py).
package.path = "./src/?.lua;./src/?/init.lua;" .. package.path
local DB = require("cards")
local function esc(s) return (s:gsub('\\', '\\\\'):gsub('"', '\\"'):gsub('\n', '\\n')) end
local out = {}
local ids = {}
for id in pairs(DB) do ids[#ids + 1] = id end
table.sort(ids)
for _, id in ipairs(ids) do
  local d = DB[id]
  local f = {}
  local function add(k, v)
    if v == nil then return end
    if type(v) == "string" then f[#f + 1] = '"' .. k .. '":"' .. esc(v) .. '"'
    elseif type(v) == "boolean" then f[#f + 1] = '"' .. k .. '":' .. tostring(v)
    elseif type(v) == "number" then f[#f + 1] = '"' .. k .. '":' .. v end
  end
  add("id", d.id) add("name", d.name) add("grade", d.grade) add("power", d.power) add("shield", d.shield)
  add("critical", d.critical) add("trigger", d.trigger) add("triggerPower", d.triggerPower) add("skill", d.skill)
  add("type", d.type) add("subtype", d.subtype) add("sentinel", d.sentinel) add("gift", d.gift) add("persona", d.persona)
  add("nation", d.nation) add("clan", d.clan) add("text", d.text) add("gguardian", d.gguardian) add("image", d.image)
  out[#out + 1] = "{" .. table.concat(f, ",") .. "}"
end
print("[" .. table.concat(out, ",\n") .. "]")
