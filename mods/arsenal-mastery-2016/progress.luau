--!strict
local R, Levels, Shop = require("ram"), require("levels"), require("shop")
local Budget = require("xp_budget")
local P = {}
function P.new(): any
	return { ours = {}, last = {}, fill = {}, risen = {}, quiet = {}, quiets = 0, rises = {}, changed = {} }
end
local function version(s, id): number?
	if id == 0 then return nil end
	return table.find(s.records, id)
end
local function count_records(s) return if s.records[6] == 0 then 5 else 8 end
local function walk(s, v, xp)
	while true do
		local t = s.next_xp[v]
		if not t or t == 0 or xp // 32 < t or (s.records[v + 1] or 0) == 0 then return v end
		v += 1
	end
end
-- The game in the memory is not the one of the store: every weapon that had experience has less now. Buying the Mega version sets a weapon's
-- experience back to 0, so one that stands at V6 or higher says nothing. At the very start of the story one weapon is enough, and one
-- that was trained and is not owned any more counts too.
function P.foreign(d, st)
	-- One more time through the story: that is no other game, whatever the memory shows on the way there.
	if R.u8(R.RUNS) > st.run and st.run >= 0 then return false end
	local less, all = 0, 0
	local start = R.u32(R.LEVEL) == 1 and R.u32(R.NANOTECH) == 10 and R.u8(R.RUNS) == 0
	for _, g in d.grids do
		local o = st.own[g.id]
		if not o or o.seen <= 0 then continue end
		if R.u8(R.OWNED + g.base) == 0 then
			if start then all += 1; less += 1 end
		elseif (start or o.away ~= 1) and (version(g.stats, R.u8(R.CURRENT + g.base)) or 1) < 6 then
			all += 1
			if R.u32(R.XP + 4 * g.base) < o.seen then less += 1 end
		end
	end
	return less >= (if start then 1 else 2) and less == all
end
-- Which moment of which game stands in the memory: runs, bolts, owned weapons, the experience and the ammunition of each. nil without any
-- experience. Asked for only while nothing of ours stands there.
function P.print(d): string?
	local t, any = { R.u8(R.RUNS), R.u32(R.BOLTS) }, 0
	for i, g in d.grids do
		local xp = R.u32(R.XP + 4 * g.base)
		any += xp
		t[#t + 1] = xp * 2 + (if R.u8(R.OWNED + g.base) ~= 0 then 1 else 0)
		t[#t + 1] = R.u32(R.AMMO + 4 * g.base)
	end
	return if any > 0 then table.concat(t, " ") else nil
end
local function look(p, g, w, lv, st, now, pending)
	local s, xp = g.stats, R.u32(R.XP + 4 * g.base)
	local ours = if p.ours[g.id] then version(s, p.ours[g.id]) else nil
	local o = st.own[g.id]
	if not o then
		-- A first kill already in the pending list is counted below, never imported twice.
		local prior = if pending and lv.xp_limit ~= false then math.max(0, xp - pending.total) else xp
		local v = if ours then 1 else now
		local level = Levels.start(lv, w, v)
		st.own[g.id] = { level = level, xp = math.max(w.need[level], if level < w.by_game then prior // 32 else 0), seen = xp, game = v, floor = v, more = 0 }
		return true
	end
	local game, floor = o.game, o.floor
	if ours and ours == now then
		o.game = walk(s, math.max(o.game, 1), xp)
	elseif ours then
		o.game = math.min(o.game + 1, count_records(s))
		o.floor = math.max(o.floor, o.game)
		p.ours[g.id] = nil
	else
		if now > o.game then o.floor = math.max(o.floor, now) end
		o.game = now
	end
	return game ~= o.game or floor ~= o.floor
end
local function count(p, g, w, lv, st, worth)
	local o = st.own[g.id]
	local away = if R.u8(R.OWNED + g.base) == 0 then 1 else nil
	local xp = if away then o.seen else R.u32(R.XP + 4 * g.base)
	local more = math.max(xp - o.seen, 0)
	local all = Budget.apply(w, o, worth[g.id], more, Levels.run(lv, st.run).xp, lv.xp_limit ~= false)
	local to = math.max(Levels.level_at(w, all), math.min(o.level, w.last))
	all = math.max(all, w.need[to])
	-- Everything is known: from here on nothing can fail, so no kill is counted twice or not at all.
	local from = o.level
	o.away, o.seen, o.xp, o.level, worth[g.id] = away, xp, all, to, nil
	if to > from then
		if #p.rises > 31 then table.remove(p.rises, 1) end
		p.rises[#p.rises + 1] = { id = g.id, base = g.base, from = from, to = to }
	end
	return to ~= from
end
-- The mod was switched off in between: what the weapons learned then belongs to the time without it, and is not counted afterwards.
function P.rebase(d, st)
	for _, g in d.grids do
		local o, xp = st.own[g.id], R.u32(R.XP + 4 * g.base)
		if o and R.u8(R.OWNED + g.base) ~= 0 and xp > o.seen then o.seen = xp end
	end
end
local function put(p, items, g, w, st)
	local s, o = g.stats, st.own[g.id]
	local v = Shop.version(st, g, Levels.row(w, o.level, Shop.mega(st, g)))
	local id, at = s.records[v], R.CURRENT + g.base
	local was = p.ours[g.id]
	p.ours[g.id] = id
	if R.u8(at) ~= id then R.w8(at, id) end
	-- A new version comes with a full magazine, also when a pause lay between: filled when the real limit stands (game.luau).
	local last = p.last[g.id]
	if last and last < v then
		local r = p.risen[g.id]
		p.risen[g.id] = { n = if r then r.n + 1 else 1, from = last }
		if s.max[v] > 0 then p.fill[g.id] = true end
	end
	p.last[g.id] = v
	local rec = items + R.RECORD * id
	if items ~= 0 and R.u8(rec) == 1 then
		local t = R.u32(rec + 0x68)
		if t ~= 0 then
			p.quiet[p.quiets + 1], p.quiet[p.quiets + 2] = rec + 0x68, t
			p.quiets += 2
			R.w32(rec + 0x68, 0)
		end
	end
	return was ~= id
end
local function restore(d, st, id, rec)
	local g, o = d.by[id], st.own[id]
	if not o then return end
	local at, ammo = R.CURRENT + g.base, R.AMMO + 4 * g.base
	local v, now = math.clamp(o.game, 1, count_records(g.stats)), R.u8(at)
	if now == rec then
		if R.u8(R.OWNED + g.base) ~= 0 then
			v = walk(g.stats, v, R.u32(R.XP + 4 * g.base))
			o.game = v
		end
		local game = g.stats.records[v]
		if game ~= 0 and game ~= now then R.w8(at, game) end
	else
		v = version(g.stats, now) or v
	end
	P.set_aside(o, ammo, g.stats.max[v])
end
-- What lies above the game's own magazine waits in `more`. Rounds that wait there already are counted with it.
function P.set_aside(o, ammo, most)
	local have = R.u32(ammo)
	if most <= 0 or have == R.NONE or have + o.more <= most and o.more == 0 then return end
	local all = have + o.more
	if have ~= math.min(all, most) then R.w32(ammo, math.min(all, most)) end
	o.more = math.max(all - most, 0)
end
-- The other way: into the magazine, never above `limit`, and nothing that lies in it is taken.
function P.take_up(o, ammo, limit)
	local have = R.u32(ammo)
	if o.more <= 0 or limit <= 0 or have == R.NONE then return end
	local all = math.max(have, math.min(have + o.more, limit))
	if all ~= have then R.w32(ammo, all) end
	o.more = 0
end
function P.field(p, items, d, set, lv, st, kills)
	st.run = R.u8(R.RUNS)
	local any = false
	for _, g in d.grids do
		local w, changed = set[g.id], false
		if R.u8(R.OWNED + g.base) == 0 then
			if p.ours[g.id] then restore(d, st, g.id, p.ours[g.id]); p.ours[g.id] = nil end
			if st.own[g.id] then count(p, g, w, lv, st, kills) end
			continue
		end
		local now = version(g.stats, R.u8(R.CURRENT + g.base))
		if not now then continue end
		if look(p, g, w, lv, st, now, kills[g.id]) then changed = true end
		if count(p, g, w, lv, st, kills) then changed = true end
		if put(p, items, g, w, st) then changed = true end
		if changed then p.changed[g.base] = true; any = true end
	end
	return any
end
function P.bank(p, d, set, lv, st, kills)
	for _, g in d.grids do
		if st.own[g.id] and count(p, g, set[g.id], lv, st, kills) then p.changed[g.base] = true end
	end
end
function P.finish(p)
	for i = p.quiets - 1, 1, -2 do
		if R.u32(p.quiet[i]) == 0 then R.w32(p.quiet[i], p.quiet[i + 1]) end
		p.quiets = i - 1
	end
end
-- In the middle of a tick, after a save took everything back: ours again.
function P.again(p, items, d, set, st)
	for _, g in d.grids do
		if st.own[g.id] and R.u8(R.OWNED + g.base) ~= 0 and version(g.stats, R.u8(R.CURRENT + g.base)) then put(p, items, g, set[g.id], st) end
	end
end
function P.settle(p, d, st)
	P.finish(p)
	local slip
	for id, rec in p.ours do
		local ok, e = pcall(restore, d, st, id, rec)
		if ok then p.ours[id] = nil else slip = slip or e end
	end
	if slip then error(slip, 0) end
end
-- `settle` failed twice: the game's own version and magazine out of the fixed tables, for what is still ours. What even that cannot put back
-- stays in `ours`. The number of them.
function P.force(p, d, st): number
	local left = 0
	for id, rec in p.ours do
		local ok = pcall(function()
			local g, o = d.by[id], st.own[id]
			local v = if o and type(o.game) == "number" and o.game == o.game then math.clamp(math.floor(o.game), 1, count_records(g.stats)) else walk(g.stats, 1, R.u32(R.XP + 4 * g.base))
			if R.u8(R.CURRENT + g.base) == rec then R.w8(R.CURRENT + g.base, g.stats.records[v]) end
			local ammo = R.AMMO + 4 * g.base
			local have, most = R.u32(ammo), g.stats.max[v]
			if most > 0 and have ~= R.NONE and have > most then
				R.w32(ammo, most)
				if o then o.more = have - most end
			end
			if o then o.game = v end
		end)
		if ok then p.ours[id] = nil else left += 1 end
	end
	return left
end
return P
