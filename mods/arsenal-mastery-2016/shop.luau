--!strict
local Store, Fx = require("store"), require("fx")
local P = {}
local function no(kind, n: any?, m: any?): any return { no = kind, n = n, m = m } end
function P.mega(st, g)
	local o = st.own[g.id]
	return o ~= nil and (if g.stats.records[6] == 0 then st.run > 0 else o.game >= 6)
end
function P.reach(st, g, lv, level: number?)
	local l = level or Store.level(st, g.id)
	-- For the choices at 25, 50, 75 and 99: none without the Mega version, also where the weapon is past 25 already.
	return if P.mega(st, g) then l else math.min(l, lv.open_to, 24)
end
local function too_low(st, g, lv, need, level): any
	if need > lv.open_to and not P.mega(st, g) then return no("Mega", need) end
	return if level < need then no("Level", need) else nil
end
-- The one rule of the way: an unbroken chain of owned nodes on drawn lines leads from the start to it. `on` = the owned nodes that hang on
-- such a chain (P.reached): only they open anything. An owned node outside of it works, and opens nothing until the chain comes to it.
local function around(g, on, perk): (number?, number?)
	local o = g.opens[perk]
	if not o or o.need == 0 then return nil, nil end
	local have = 0
	for _, n in o.nodes do if on[n] then have += 1 end end
	return have, o.need
end
P.around = around
local function linked(g, on, id)
	for _, n in g.near[id] or {} do if n == "start" or on[n] then return true end end
	return false
end
local function way(g, on, id)
	if not linked(g, on, id) then return false end
	if g.node[id] then return true end
	local have, need = around(g, on, id)
	return have == nil or have >= need
end
local function spread(g, own, on, drop: string?)
	local more = true
	while more do
		more = false
		for id in own do if not on[id] and id ~= drop and way(g, on, id) then on[id] = true; more = true end end
	end
	return on
end
-- Always walked anew from the start; `drop`: as if this one were not owned.
function P.reached(g, own, drop: string?): any return spread(g, own, {}, drop) end
local function other_arm(g, own, id): string?
	local c = g.cell[id]
	if not c or not c.fork then return nil end
	for _, o in g.cells do if o.fork == c.fork and o.id ~= id and own[o.id] then return o.id end end
	return nil
end
-- NoPath with n = 1: an owned node stands next to it, but no way from the start leads there.
local function no_way(g, own, on, id): any
	local have, need = around(g, on, id)
	if linked(g, on, id) then return no("Nodes", have, need) end
	return no("NoPath", if linked(g, own, id) then 1 else nil)
end
local function why_not(st, g, lv, own, on, id, level): (number?, any)
	local c, n = g.cell[id], g.node[id]
	local t = c or n
	if not t then return nil, no("Unknown") end
	if own[id] then return nil, no("Owned") end
	if c and not c.fx then return nil, no("NotReady") end
	local low = too_low(st, g, lv, t.level, level)
	if low then return nil, low end
	local arm = other_arm(g, own, id)
	if arm then
		-- The other one of a pair: only with a way of its own that does not lead through the first.
		local rest = P.reached(g, own, arm)
		return nil, if way(g, rest, id) then no("Fork") else no_way(g, own, rest, id)
	end
	if not way(g, on, id) then return nil, no_way(g, own, on, id) end
	return t.price, nil
end
-- `on`: P.reached of what is owned now, for who asks about many nodes at once.
function P.can_buy(st, g, lv, id, level, on: any?): (number?, any)
	local own = Store.own_of(st, g.id)
	local p, e = why_not(st, g, lv, own, on or P.reached(g, own), id, level)
	if not p then return nil, e end
	local short = p - Store.balance(st)
	if short > 0 then return nil, no("Shards", short) end
	return p, nil
end
function P.buy(st, g, lv, id, level): (number?, any)
	local p, e = P.can_buy(st, g, lv, id, level)
	if p then Store.put(st, g.id, id, p) end
	return p, e
end
local function distances(g, to)
	local out, line, i = { [to] = 0 }, { to }, 1
	while line[i] do
		local at = line[i]
		i += 1
		for _, id in g.near[at] or {} do
			if id ~= "start" and not out[id] then out[id] = out[at] + 1; line[#line + 1] = id end
		end
	end
	return out
end
local function in_order(st, g, lv, start, from, list, id, level): { string }?
	local own, on, out, left = table.clone(start), table.clone(from), {}, table.clone(list)
	while true do
		local at
		for i, n in left do if why_not(st, g, lv, own, on, n, level) then at = i; break end end
		if not at then break end
		local n = table.remove(left, at) :: string
		own[n] = 0
		spread(g, own, on)
		out[#out + 1] = n
	end
	return if #left == 0 and why_not(st, g, lv, own, on, id, level) then out else nil
end
function P.plan(st, g, lv, id, level): ({ string }?, any)
	local start = Store.own_of(st, g.id)
	local from = P.reached(g, start)
	local p, blocked = why_not(st, g, lv, start, from, id, level)
	if p then return { id }, p end
	if (blocked.no ~= "NoPath" and blocked.no ~= "Nodes") or other_arm(g, start, id) then return nil, blocked end
	local far, own, on, added = distances(g, id), table.clone(start), table.clone(from), {}
	while not why_not(st, g, lv, own, on, id, level) do
		local best, bd
		for _, list in { g.nodes, g.cells } do
			for _, n in list do
				if n.id == id or (g.cell[id] and g.cell[id].fork and n.fork == g.cell[id].fork) or not why_not(st, g, lv, own, on, n.id, level) then continue end
				local d = far[n.id] or math.huge
				if not best or d < bd or (d == bd and (n.price < best.price or (n.price == best.price and n.id < best.id))) then best, bd = n, d end
			end
		end
		if not best then return nil, blocked end
		own[best.id] = 0
		spread(g, own, on)
		added[#added + 1] = best.id
	end
	local order, pos = table.clone(added), {}
	for i, n in added do pos[n] = i end
	table.sort(order, function(a, b)
		local x, y = far[a] or math.huge, far[b] or math.huge
		return if x ~= y then x > y else pos[a] < pos[b]
	end)
	for _, n in order do
		local less = {}
		for _, a in added do if a ~= n then less[#less + 1] = a end end
		added = in_order(st, g, lv, start, from, less, id, level) or added
	end
	added[#added + 1] = id
	local sum = 0
	for _, a in added do sum += (g.cell[a] or g.node[a]).price end
	return added, sum
end
function P.buy_many(st, g, lv, ids, level): (number?, any)
	local before, sum = table.clone(Store.own_of(st, g.id)), 0
	for _, id in ids do
		local p, e = P.buy(st, g, lv, id, level)
		if not p then st.cells[g.id] = before; return nil, e end
		sum += p
	end
	return sum, nil
end
-- What falls when `id` takes the place of the other one of its pair: what hung on that one and has no other way.
local function swap_falls(g, own, id, old)
	local before, new, out = P.reached(g, own), table.clone(own), {}
	new[id], new[old] = own[old], nil
	local after = P.reached(g, new)
	for n in own do if n ~= old and before[n] and not after[n] then out[#out + 1] = n end end
	table.sort(out)
	return out
end
function P.swap_falls(st, g, id): { string }
	local own = Store.own_of(st, g.id)
	local old = other_arm(g, own, id)
	return if old then swap_falls(g, own, id, old) else {}
end
function P.swap(st, g, lv, id, level): (string?, any)
	local own, c = Store.own_of(st, g.id), g.cell[id]
	if not c then return nil, no("Unknown") end
	if own[id] then return nil, no("Owned") end
	if not c.fx then return nil, no("NotReady") end
	local low = too_low(st, g, lv, c.level, level)
	if low then return nil, low end
	local old = other_arm(g, own, id)
	if not old then return nil, no("NotOwned") end
	local _, e = why_not(st, g, lv, own, own, id, level)
	if e.no ~= "Fork" then return nil, e end
	local gone = swap_falls(g, own, id, old)
	own[id], own[old] = own[old], nil
	for _, n in gone do own[n] = nil end
	return old, nil
end
-- Only what hung on this node falls with it: what stood without a way before (bought under the old rules) stays.
function P.falls(st, g, id): ({ string }?, any)
	local own = Store.own_of(st, g.id)
	if not own[id] then return nil, no("NotOwned") end
	local before, after = P.reached(g, own), P.reached(g, own, id)
	local out = { id }
	for n in own do if n ~= id and before[n] and not after[n] then out[#out + 1] = n end end
	table.sort(out)
	return out, nil
end
function P.take_back(st, g, id): (number?, any)
	local list, e = P.falls(st, g, id)
	if not list then return nil, e end
	local own, sum = st.cells[g.id], 0
	for _, n in list do sum += own[n]; own[n] = nil end
	return sum, list
end
-- Saves of form 5 and older: damage nodes came by themselves (price 0). One that bought nodes hang on stays as if it were bought, the others go.
-- Hanging was not asked for from the start then: every gift was a beginning of its own, so both ways are looked at. One that lies on a line
-- between two bought nodes stays too: no hole in a way that was bought.
local function seeded(g, own, drop: string?)
	local on = {}
	for id, p in own do if p == 0 and id ~= drop then on[id] = true end end
	return spread(g, own, on, drop)
end
local function between(g, own, id)
	local by = {}
	for _, n in g.near[id] or {} do if n == "start" or (own[n] or 0) > 0 then by[#by + 1] = n end end
	for i, a in by do
		for k = 1, i - 1 do
			local b = by[k]
			if not table.find(g.near[if a == "start" then b else a] or {}, if a == "start" then a else b) then return true end
		end
	end
	return false
end
function P.drop_gifts(st, d)
	for _, g in d.grids do
		local own, gifts = st.cells[g.id], {}
		for id, p in own or {} do if p == 0 and g.node[id] then gifts[#gifts + 1] = id end end
		table.sort(gifts, function(a, b) return a > b end) -- where two would do, the one nearer to the start stays
		for _, id in gifts do
			local carries = between(g, own, id)
			for _, f in { P.reached, seeded } do
				local with, without = f(g, own), f(g, own, id)
				for n, p in own do if p > 0 and with[n] and not without[n] then carries = true end end
			end
			if not carries then own[id] = nil; st.free = true end
		end
	end
	st.gifts = nil
end
function P.damage_nodes(st, g): (number, number)
	local have, all, own = 0, 0, Store.own_of(st, g.id)
	for _, x in g.nodes do
		if x.fx.k ~= "damage" then continue end
		all += 1
		if own[x.id] then have += 1 end
	end
	return have, all
end
local function mile(g, level): any
	for _, m in g.miles do if m.level == level then return m end end
	return nil
end
function P.choose(st, g, lv, level, side): (boolean, any)
	local m = mile(g, level)
	local s = m and m.sides[side + 1]
	if not s then return false, no("Unknown") end
	if not P.mega(st, g) then return false, no("Mega", level) end
	local low = too_low(st, g, lv, level, Store.level(st, g.id))
	if low then return false, low end
	if not s.fx then return false, no("NotReady") end
	st.choice[g.id] = st.choice[g.id] or {}
	st.choice[g.id][level] = side
	return true, nil
end
function P.unchoose(st, g, level): (boolean, any)
	local c = st.choice[g.id]
	if not c or not c[level] then return false, no("NotOwned") end
	c[level] = nil
	return true, nil
end
-- The version a weapon really has: the level's own, never below what the game itself gave.
function P.version(st, g, row): number
	return math.clamp(math.max(row.record, st.own[g.id].floor), 1, if g.stats.records[6] == 0 then 5 else 8)
end
-- The full magazine, everything counted. The one number for play, vendor, page and HUD.
function P.limit(k): number
	local n = k.max
	for _, f in k.fx do if f.k == "mag" then n += f.n end end
	return n
end
-- Does a choice he made do this already, by bringing the perk with it or standing in its place? Then buying the perk changes nothing for now.
function P.brought(st, g, lv, id): boolean
	local reach, chosen = P.reach(st, g, lv), st.choice[g.id] or {}
	for _, m in g.miles do
		local s = if m.level <= reach and chosen[m.level] then m.sides[chosen[m.level] + 1] else nil
		if s and s.fx and s.base == id then return true end
	end
	return false
end
function P.kit(st, g, lv, set): any
	local w, o = set[g.id], st.own[g.id]
	if not w or not o then return nil end
	local Levels = require("levels")
	local mega = P.mega(st, g)
	local reach, own, row = P.reach(st, g, lv), Store.own_of(st, g.id), Levels.row(w, o.level, mega)
	local have, all = P.damage_nodes(st, g)
	local floor = g.stats.damage[1][o.floor] or 0
	local v, most, crate = P.version(st, g, row), row.max, row.crate
	if v > row.record then most, crate = math.max(most, g.stats.max[v]), math.max(crate, g.stats.crate[v]) end
	local k = { id = g.id, base = g.base, fx = table.clone(w.traits), direct = 1, hit = math.max(row.hit, floor) * Levels.share(lv, have, all), max = most, crate = crate, record = row.record, version = v }
	local sides, instead, along, chosen = {}, {}, {}, st.choice[g.id] or {}
	for _, m in g.miles do
		local s = if m.level <= reach and chosen[m.level] then m.sides[chosen[m.level] + 1] else nil
		if s and s.fx then
			sides[#sides + 1] = s
			if s.base then (if Fx.adds(s.fx) then along else instead)[s.base] = true end
		end
	end
	for _, c in g.cells do
		if c.fx and not instead[c.id] and (along[c.id] or own[c.id]) then
			k.fx[#k.fx + 1] = c.fx
			k.direct *= c.direct
		end
	end
	for _, n in g.nodes do if n.fx.k ~= "damage" and own[n.id] then k.fx[#k.fx + 1] = n.fx end end
	for _, s in sides do k.fx[#k.fx + 1] = s.fx; k.direct *= s.direct end
	return k
end
return P
