-- Card database: every card file is merged here by id.
local DB = {}
local files = { "cards.core", "cards.demo_standard", "cards.demo_premium", "cards.imported", "cards.custom" }
for _, f in ipairs(files) do
  for _, d in ipairs(require(f)) do
    if DB[d.id] then error("duplicate card id " .. d.id) end
    DB[d.id] = d
  end
end
return DB
