--!strict
local effect = require("fx").effect
local L = {}
local GAME = { health = 1, damage = 1, bolts = 1, xp = 1, shards = 1 }
local function weapon(id, s, j)
	local n = #j.record
	assert(n > 0 and n <= 250 and #j.hit == n and (not j.max or #j.max == n) and (not j.hit_before or #j.hit_before == n), "levels: " .. id .. ": the lists do not fit")
	local has_mega = s.records[6] ~= 0
	local mega, plain = {}, {}
	for i = 1, n do
		local r = j.record[i]
		assert(s.damage[1][r] and s.damage[1][r] > 0, "levels: " .. id .. ": no record " .. r)
		assert(j.hit[i] > 0 and j.hit[i] < 1e6, "levels: " .. id .. ": hit " .. j.hit[i])
		mega[i] = { record = r, hit = j.hit[i], max = if j.max then j.max[i] else s.max[r], crate = s.crate[r] }
		local p = math.min(r, 5)
		plain[i] = if p == r then mega[i] else { record = p, hit = if j.hit_before then j.hit_before[i] else j.hit[i], max = j.max_before or s.max[p], crate = s.crate[p] }
	end
	assert(j.start > 0 and j.factor >= 1 and j.factor < 4, "levels: " .. id .. ": experience")
	local need, step = { 0 }, j.start
	for _, f in j.first or {} do
		assert(f > need[#need], "levels: " .. id .. ": the first experience steps do not rise")
		need[#need + 1] = f
	end
	while #need < n do
		need[#need + 1] = need[#need] + step
		step *= j.factor
	end
	for i = #need, n + 1, -1 do need[i] = nil end
	-- The level that brings the fifth version is the game's own step to it, to the point: level 20 of the N60 is 3,300 points, not 3,292.
	local five, own = table.find(j.record, 5), s.next_xp[4]
	if five and five > 2 and five < n and own > need[five - 1] and own < need[five + 1] and math.abs(own - need[five]) < 0.02 * own then need[five] = own end
	local traits = {}
	for i, t in j.traits or {} do traits[i] = effect(t) end
	return { id = id, base = s.base, mega = mega, plain = plain, has_mega = has_mega, need = need, last = n, by_game = #(j.first or {}) + 1, traits = traits }
end
function L.load(j, stats)
	local lv = { sets = {}, full = j.full or 0, runs = j.runs or {}, after = j.after or GAME, boss = j.boss or {}, first_start = j.first_start or {},
		inner = j.inner or 10, open_to = j.open_to or 250, stand_in = j.stand_in == true }
	assert(lv.full >= 0 and lv.full <= 0.25, "levels: full")
	for i, name in { "original", "rebalanced" } do
		local set = {}
		for id, w in j[name] do
			assert(stats[id], "levels: weapon " .. id .. " is not known")
			set[id] = weapon(id, stats[id], w)
		end
		for id in stats do assert(set[id], "levels: " .. name .. " has no " .. id) end
		lv.sets[i] = set
	end
	return lv
end
function L.set(lv, rebalanced) return lv.sets[if rebalanced then 2 else 1] end
function L.row(w, level, mega)
	return (if mega then w.mega else w.plain)[math.clamp(level, 1, w.last)]
end
function L.level_at(w, xp)
	local lo, hi = 1, w.last
	while lo < hi do
		local mid = (lo + hi + 1) // 2
		if w.need[mid] <= xp then lo = mid else hi = mid - 1 end
	end
	return lo
end
function L.way(w, o): number
	local from, to = w.need[o.level], w.need[o.level + 1]
	return if to then math.clamp((o.xp - from) / (to - from), 0, 1) else 1
end
function L.first_with(w, version)
	for i, r in w.mega do if r.record >= version then return i end end
	return w.last
end
function L.start(lv, w, v)
	return math.clamp(lv.first_start[math.max(v, 1)] or L.first_with(w, v), 1, w.last)
end
-- An empty tree is the game's own damage; every bought damage node adds the same part of `full`, whatever the level.
function L.share(lv, owned, all)
	return if all == 0 then 1 else 1 + lv.full * math.min(owned, all) / all
end
function L.run(lv, n)
	local count = #lv.runs
	if count == 0 then return GAME end
	if n < count then return lv.runs[n + 1] end
	lv.later = lv.later or {}
	if lv.later[n] then return lv.later[n] end
	local last, k, out = lv.runs[count], n - count + 1, {}
	for key in GAME do out[key] = math.min((last[key] or 1) * (lv.after[key] or 1) ^ k, 1e4) end
	lv.later[n] = out
	return out
end
function L.reward(lv, level, run)
	local b = lv.boss
	local usual = b.usual or {}
	local ahead = math.max(level - (usual[run + 1] or usual[#usual] or 255), 0)
	return if (b.ahead or 0) > 0 then 2 - math.exp(-ahead / b.ahead) else 1
end
return L
