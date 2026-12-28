--!strict
-- A batch ends when Progress reads the weapon's XP counter. Never keep actor
-- addresses past that point, as the game can reuse the same slot later.
local Levels = require("levels")
local B = {}
function B.add(batch, who, raw, boss)
	if not batch then batch = { total = 0, amounts = {}, by_actor = {} } end
	local sum = batch.total + raw
	local item = batch.by_actor[who]
	if not item then
		item = { amount = 0, boss = boss }
		batch.by_actor[who] = item
		batch.amounts[#batch.amounts + 1] = item
	end
	item.amount += raw
	batch.total = sum
	return batch
end

local function award(w, level, xp, gain, boss)
	if gain <= 0 or level >= w.last then return level, xp end
	local target = w.need[level + 1]
	local span = target - w.need[level]
	local left = target - xp
	local limit = if boss then 1 else 0.1
	local take = math.min(gain, span * limit)
	-- The store keeps 14 significant digits. Don't require an eleventh kill
	-- just to clear rounding error after ten full awards.
	if take < left - target * 1e-13 then return level, xp + take end
	level += 1
	if level == w.last then return level, target end
	-- At 95%, one enemy can leave at most 5% on the new bar, a boss 95%.
	-- Both must actually earn the carry, even if the new bar is more expensive.
	local nextSpan = w.need[level + 1] - target
	local carry = math.min(gain - left, (limit - left / span) * nextSpan)
	return level, target + math.max(0, carry)
end

function B.apply(w, o, batch, delta, multiplier, limited)
	local raw = if batch then batch.total else 0
	-- The RAM counter and kill hook describe the same XP in units of 1/32.
	local gain = (math.max(delta, raw) / 32) * multiplier
	if not limited or gain <= 0 then return o.xp + gain end
	local level = math.max(math.min(o.level, w.last), Levels.level_at(w, o.xp))
	local xp = math.max(o.xp, w.need[level])
	if raw <= 0 then
		-- No individual amounts. Treat one counter change as one award.
		local one = batch and #batch.amounts == 1 and batch.amounts[1]
		local _, all = award(w, level, xp, gain, one and one.boss)
		return all
	end
	for _, item in batch.amounts do
		level, xp = award(w, level, xp, gain * (item.amount / raw), item.boss)
	end
	return xp
end
return B
