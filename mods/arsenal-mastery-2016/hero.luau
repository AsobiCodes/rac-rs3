--!strict
local R, Store = require("ram"), require("store")
local Data = require("data/hero")
local H = {}
H.KEY = "ratchet"
H.NANOTECH = 0x142668
H.HIGHEST = 999
H.count = nil :: number?
H.FIRST_CROWN = 6
H.built = require("built").hero
local TPS = 50
local function cut(v, digits)
	local t = string.format("%." .. digits .. "f", v)
	return if digits > 0 then (string.gsub(string.gsub(t, "0+$", ""), "%.$", "")) else t
end
local function points(n) return if n == 1 then "1 point" else n .. " points" end
local function per(v) return cut(v, 1) .. "%" end
local function plus(v) return "+" .. per(v) end
local ROWS = {
	{ "max_nanotech", "Nanotech", plus }, { "crate_heal", "Healing from crates", plus }, { "less_damage", "Less damage", per },
	{ "thorns", "Thrown back", function(v) return per(v) .. " of its health (bosses " .. per(v / 15) .. ")" end }, { "damage_after_hit", "Weapon damage after a hit", function(v) return plus(v) .. " for 5 s" end },
	{ "wrench_share", "A blow of the wrench", function(v) return per(v) .. " of its health (bosses " .. per(v / 10) .. ")" end }, { "wrench_ammo", "Ammo from a wrench kill", per },
	{ "run_speed", "Running speed", plus }, { "safe_ticks", "Safe after a hit", function(v) return cut((64 + v) / TPS, 2) .. " s" end },
	{ "bolts", "Bolts from enemies", plus }, { "crate_ammo", "Ammo from crates", plus },
}
local SAYS = {
	thorns = "An enemy that hits you loses 3% of its health, a boss 0.2%",
	wrench_share = "A blow of the wrench takes 3% of an enemy's health, 0.3% of a boss's",
	wrench_ammo = "A kill with the wrench loads 2% of a full magazine into the weapon you held",
	crate_heal = "Nanotech crates heal 4% more",
	spikes_mid = "What you throw back also hits the two nearest enemies within 10 metres.",
	close_combat_mid = "For a second after your wrench hits an enemy, hits on you hurt 7% less.",
	nimble_mid = "Hits while you rise or fall fast hurt 7% less.",
	old_school = "The wrench hits twice as hard.",
	flying_start = "After 2 seconds on the move your next hit is 25% harder. Once every 5 seconds.",
	get_even_mid = "The enemy that hit you last takes 10% more damage from your weapons.",
} :: { [string]: string }
local KIND = { "robots", "Tyhrranoids", "animals", "turrets and ships", "hot and electric ground", "bosses" }
local function row_of(effect): any
	for _, r in ROWS do if r[1] == effect then return r end end
	local k = string.match(effect, "^less_from_(%d)$")
	if not k then return nil end
	return { effect, "Less from " .. KIND[tonumber(k) :: number], per }
end
function H.nanotech()
	if H.count then return H.count end
	local n = R.u32(H.NANOTECH)
	return if n >= 10 and n <= 1000 then n else 0
end
function H.more(n, nodes): number
	local sum = 0
	for _, v in nodes do sum += math.max(1, math.floor(n * v / 100 + 0.5)) end
	return math.min(sum, math.max(H.HIGHEST - n, 0))
end
H.PER_POINT = 5
function H.points(nanotech) return if nanotech >= H.HIGHEST then 100 else math.min(nanotech // H.PER_POINT, 100) end
function H.new(built: any?): any
	local on = built or H.built
	local T = { node = {} :: any, order = {} :: { string } }
	local node, sides = T.node, {}
	for _, g in Data.groups do
		sides[g.side] = sides[g.side] or { strong = {}, all = {} }
		local side = sides[g.side]
		local ids = {}
		for _, s in g.small do
			node[s.id] = { id = s.id, group = g, small = s, after = s.after, shown = on[s.effect] == true, title = SAYS[s.effect] or s.text }
			ids[#ids + 1] = s.id
		end
		local m = g.strong
		node[m.id] = { id = m.id, group = g, strong = m, ids = ids, shown = on[m.id] == true, title = m.name }
		local any = false
		for _, s in g.small do any = any or on[s.effect] == true end
		if any then node[m.id].before = g.small[2].id end
		side.strong[#side.strong + 1] = m.id
		ids = table.clone(ids)
		ids[#ids + 1] = m.id
		for _, id in ids do
			T.order[#T.order + 1] = id
			if node[id].shown then side.all[#side.all + 1] = id end
		end
	end
	for _, c in Data.crowns do
		local side = sides[c.side]
		node[c.id] = { id = c.id, crown = c, side = side, shown = on[c.id] == true and #side.all >= H.FIRST_CROWN, title = c.name }
		T.order[#T.order + 1] = c.id
	end
	local count = 0
	for _, n in node do if n.shown then count += 1 end end
	local function own_of(st) return Store.own_of(st, H.KEY) end
	local function taken(own, ids) local n, all = 0, 0; for _, id in ids do if node[id].shown then all += 1; if own[id] then n += 1 end end end; return n, all end
	local function needs(own, n): (number?, number?)
		if n.strong then
			local have, all = taken(own, n.ids)
			return have, math.min(n.strong.need, all)
		elseif n.crown then
			return (taken(own, n.side.all)), H.FIRST_CROWN
		end
		return nil, nil
	end
	local open
	-- Owned, or not built: then it is only a bend in the line and what stands before it has to be owned; a group without one built node is not there at all.
	local function passes(own, id): boolean
		local n = node[id]
		if n.shown or own[id] then return own[id] ~= nil end
		if n.small then return n.after == "" or passes(own, n.after) end
		return n.before == nil or passes(own, n.before)
	end
	function open(own, id): boolean
		local n = node[id]
		if n.small then return n.after == "" or passes(own, n.after) end
		local have, need = needs(own, n)
		if (have :: number) < (need :: number) or (n.before and not passes(own, n.before)) then return false end
		if n.crown then for _, s in n.side.strong do if not passes(own, s) then return false end end end
		return true
	end
	function T.attach(d)
		local g = { id = H.KEY, node = {}, cell = {} }
		for id, n in node do if n.shown then g.node[id] = n end end
		d.by[H.KEY] = g
	end
	function T.left(st) return math.max(0, H.points(H.nanotech()) - (taken(own_of(st), T.order))) end
	-- What hangs on an unbroken way of owned nodes, walked anew from the beginning; only that opens anything. `drop`: as if it were not owned.
	local function spread(own, on, drop: string?)
		local more = true
		while more do
			more = false
			for _, x in T.order do if own[x] and x ~= drop and not on[x] and open(on, x) then on[x] = 0; more = true end end
		end
		return on
	end
	function T.reached(own, drop: string?): any return spread(own, {}, drop) end
	function T.can(st, id, on: any?): (boolean, any)
		local n, own = node[id], own_of(st)
		if not n or not n.shown then return false, { no = "Unknown" } end
		if own[id] then return false, { no = "Owned" } end
		own = on or T.reached(own)
		if not open(own, id) then
			local at = n
			local have, need = needs(own, at)
			if have and (at.crown or not at.before or passes(own, at.before)) and have < (need :: number) then return false, { no = "Nodes", n = have, m = need } end
			return false, { no = "NoPath" }
		end
		if T.left(st) < 1 then return false, { no = "Points", n = 1 } end
		return true, nil
	end
	function T.plan(st, id): { string }?
		if not node[id] or not node[id].shown or own_of(st)[id] then return nil end
		local have_now, list = own_of(st), {}
		local own = T.reached(have_now)
		local function take(x)
			if own[x] then return end
			local n = node[x]
			if n.small then
				if n.after ~= "" then take(n.after) end
			else
				if n.before then take(n.before) end
				if n.crown then for _, s in n.side.strong do take(s) end end
				if not n.shown then return end
				local from = if n.crown then n.side.all else n.ids
				while true do
					local have, need = needs(own, n)
					if (have :: number) >= (need :: number) then break end
					local before = have
					for _, y in from do
						if node[y].shown and not own[y] and open(own, y) then take(y); break end
					end
					if needs(own, n) == before then break end
				end
			end
			if n.shown then
				own[x] = 0
				if not have_now[x] then list[#list + 1] = x end
				spread(have_now, own)
			end
		end
		take(id)
		return list
	end
	function T.take(st, id): (boolean, any)
		local ok, e = T.can(st, id)
		if ok then Store.put(st, H.KEY, id, 0) end
		return ok, e
	end
	function T.way(st, id): (boolean, any)
		local list = T.plan(st, id)
		if not list then return T.can(st, id) end
		local short = #list - T.left(st)
		if short > 0 then return false, { no = "Points", n = short } end
		local before = table.clone(own_of(st))
		for _, x in list do
			local ok, e = T.take(st, x)
			if not ok then st.cells[H.KEY] = before; return false, e end
		end
		return true, nil
	end
	function T.falls(st, id): { string }?
		local own = own_of(st)
		if not own[id] then return nil end
		-- Only what hung on this node falls with it; what stood without a way before stays.
		local before, after = T.reached(own), T.reached(own, id)
		local out = {}
		for _, x in T.order do if x == id or (own[x] and before[x] and not after[x]) then out[#out + 1] = x end end
		return out
	end
	function T.back(st, id): (boolean, any)
		local list = T.falls(st, id)
		if not list then return false, { no = "NotOwned" } end
		for _, x in list do st.cells[H.KEY][x] = nil end
		return true, nil
	end
	function T.effects(st, own: any?): any
		local o = own or own_of(st)
		local e: any = { has = {}, hearts = {} }
		for _, r in ROWS do e[r[1]] = 0 end
		for i = 1, 6 do e["less_from_" .. i] = 0 end
		for id in o do
			local n = node[id]
			if n and n.shown then
				if n.small then
					e[n.small.effect] += n.small.value
					if n.small.effect == "max_nanotech" then e.hearts[#e.hearts + 1] = n.small.value end
				else e.has[id] = true end
			end
		end
		return e
	end
	function T.hurt(st, hit, armor, _full, from: any?): number
		local e, f = T.effects(st), from or {}
		local left = hit * armor * (1 - e.less_damage / 100)
		if f.kind then left *= 1 - e["less_from_" .. f.kind] / 100 end
		if (f.again and e.has.old_enemies_mid) or (f.swing and e.has.close_combat_mid) or (f.air and e.has.nimble_mid) then left *= 1 - 0.07 end
		return left
	end
	local function look(st, id, on: any?): (string, any)
		if own_of(st)[id] then return "own", nil end
		local ok, e = T.can(st, id, on)
		return if ok then "buy" elseif e.no == "Points" then "near" else "lock", e
	end
	local function panel(st, id): any
		local n, own = node[id], own_of(st)
		local kind, why = look(st, id)
		local e = T.effects(st)
		local more = table.clone(own)
		more[id] = 0
		local then_ = T.effects(st, more)
		local p: any = { title = n.title, sums = {} }
		if n.small then
			local have, all = 0, 0
			for _, s in n.group.small do if node[s.id].shown then all += 1; if own[s.id] then have += 1 end end end
			p.top = n.group.name .. "  " .. (if kind == "own" then have else have + 1) .. " / " .. all
			local r = row_of(n.small.effect)
			p.big, p.sum, p.now = true, r[2], r[3](e[r[1]])
			if kind ~= "own" then p.with = r[3](then_[r[1]]) end
			local real = H.nanotech()
			if r[1] == "max_nanotech" and real > 0 then
				p.now = tostring(real + H.more(real, e.hearts))
				if p.with then p.with = tostring(real + H.more(real, then_.hearts)) end
			end
		else
			p.top, p.text = if n.crown then "Crown" else n.group.name, SAYS[id] or (n.strong or n.crown).text
		end
		local own_row = n.small and n.small.effect
		for _, g in Data.groups do
			local effect = g.small[1].effect
			local r, full = row_of(effect), 0
			if string.find(effect, "^less_from_") or not node[g.small[1].id].shown then continue end
			for _, s in g.small do full += s.value end
			p.sums[#p.sums + 1] = { kind = g.kind, name = r[2], value = if effect == "max_nanotech" and H.nanotech() > 0 then "+" .. H.more(H.nanotech(), e.hearts) else r[3](e[effect]), share = e[effect] / full, with_share = if effect == own_row and kind ~= "own" then then_[effect] / full else nil }
		end
		local i = #p.sums
		while #p.sums > (if n.small then 5 else 4) and i > 0 do
			if p.sums[i].name ~= p.sum then table.remove(p.sums, i) end
			i -= 1
		end
		if kind == "own" then
			local list = T.falls(st, id) :: { string }
			p.falls = "Give back: " .. points(#list) .. (if #list > 1 then ", with " .. #list - 1 .. (if #list == 2 then " node that needs it" else " nodes that need it") else "")
			return p
		end
		p.price, p.can = "1 point", why == nil
		if why and why.no == "Points" then
			p.closed = "No point left"
			local next_point = T.next()
			p.closed2 = if next_point then "The next one comes at nanotech " .. next_point else nil
		elseif why then
			if why.no == "Nodes" then
				local k = why.m - why.n
				p.closed, p.have, p.need = "Opens with " .. k .. " more " .. (if k == 1 then "node" else "nodes"), why.n, why.m
				p.closed2 = if n.crown then "of its side" else "of " .. n.group.name
			else
				p.closed = if n.crown and node[n.side.strong[1]].shown and node[n.side.strong[2]].shown then "Needs both strong nodes of its side" else "Take the node before it first"
				local list = T.plan(st, id)
				if list and #list > 1 then p.closed2 = "The whole way: " .. points(#list) end
			end
		end
		return p
	end
	function T.next(): number?
		local n = H.nanotech()
		return if n > 0 and H.points(n) < 100 then math.min((n // H.PER_POINT + 1) * H.PER_POINT, H.HIGHEST) else nil
	end
	function T.view(st, chosen): any
		local n = H.nanotech()
		local next_point = T.next()
		local v: any = { kind = "ratchet", grid = H.KEY, name = "Ratchet", nanotech = n, next_point = next_point, bar = if next_point then n % H.PER_POINT / (next_point - n // H.PER_POINT * H.PER_POINT) elseif n > 0 then 1 else 0, points = T.left(st),
			taken = { taken(own_of(st), T.order), count }, nodes = {} }
		local on = T.reached(own_of(st))
		for id, x in node do
			if not x.shown then continue end
			local l = look(st, id, on)
			local have, need = needs(on, x)
			v.nodes[id] = { look = l, have = have, need = need, icon = if x.crown then x.crown.icon elseif x.strong then x.group.icon else nil, kind = if x.small then x.group.kind else nil }
		end
		v.through = {}
		for id, x in node do
			if x.strong and not x.shown then
				for _, s in x.ids do if node[s].shown then v.through[id] = if passes(on, id) then "own" else "lock"; break end end
			end
		end
		if chosen and v.nodes[chosen] then
			v.nodes[chosen].name = if node[chosen].small then node[chosen].group.name else node[chosen].title
			v.panel = panel(st, chosen)
		end
		return v
	end
	function T.press(st, key, id): (boolean, any)
		if key == "take" then return T.take(st, id) elseif key == "way" then return T.way(st, id) elseif key == "back" then return T.back(st, id) end
		return false, { no = "Unknown" }
	end
	return T
end
return H
