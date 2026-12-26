--!strict
local Fx, Levels = require("fx"), require("levels")
local G = {}
local NODE = { damage = "damage", ammo = "mag", blast = "blast", charge = "charge", arcs = "arcs", bolts = "morebolts", shards = "shards", rate = "rate" }
local function dead(lv, w_id, f, direct, base, from): string?
	for _, set in lv.sets do
		local w = set[w_id]
		for l = math.max(from, 1), math.max(w.last, from) do
			for _, mega in { false, true } do
				local r = Levels.row(w, l, mega)
				local why = if f.k == "damage" then (if r.hit < 1 then "a hit below 1 counts as 1 anyway" else nil) else Fx.dead(f, direct, base, r)
				if why then return "no change at level " .. l .. ": " .. why end
			end
		end
	end
	return nil
end
local function bridge(g, raw)
	local all, first, start = {}, {}, {}
	for _, c in raw.cells do all[c.id] = c.links or {} end
	for _, f in g.first do
		first[f] = true
		if g.cell[f] then start[#start + 1] = f end
	end
	for _, c in g.cells do
		local open, seen, out = table.clone(c.links), {}, {}
		while #open > 0 do
			local l = table.remove(open) :: string
			if seen[l] then continue end
			seen[l] = true
			if g.cell[l] then out[#out + 1] = l; continue end
			if first[l] and not table.find(start, c.id) then start[#start + 1] = c.id end
			for _, o in all[l] or {} do open[#open + 1] = o end
		end
		table.sort(out)
		c.links = out
	end
	g.first = start
end
-- The drawn lines, node by node, and who stands next to whom. A perk that is not built is only a bend: the nodes around it are next to each other.
-- `joins`: extra lines from node to node, where one half of an either-or pair would else be the only way.
local function wire(g, joins)
	local by, touch = {}, {}
	local function line(a, b)
		local k = a .. ">" .. b
		if not by[k] then by[k] = { a, b, {} }; g.lines[#g.lines + 1] = by[k] end
		return by[k][3]
	end
	local function real(id) return id == "start" or g.node[id] ~= nil or (g.cell[id] ~= nil and g.cell[id].fx ~= nil) end
	for _, f in g.first do line("start", f) end
	for _, c in g.cells do for _, l in c.links do line(l, c.id) end end
	for _, n in g.nodes do
		local l = line(n.ends[1], n.ends[2])
		-- A leaf: its own line ends in it, nothing lies behind.
		if n.ends[2] ~= n.id then l[#l + 1] = n.id end
	end
	for _, j in joins do if g.node[j[1]] and g.node[j[2]] then line(j[1], j[2]) end end
	local function join(a, b)
		touch[a], touch[b] = touch[a] or {}, touch[b] or {}
		touch[a][b], touch[b][a] = true, true
	end
	for _, l in g.lines do
		table.sort(l[3], function(a, b)
			local x, y = g.node[a].place, g.node[b].place
			return if x ~= y then x < y else a < b
		end)
		local at = l[1]
		for _, id in l[3] do join(at, id); at = id end
		join(at, l[2])
	end
	for id in touch do
		if id == "start" then continue end
		local near, seen, todo = {}, { [id] = true }, { id }
		while #todo > 0 do
			for o in touch[table.remove(todo) :: string] do
				if seen[o] then continue end
				seen[o] = true
				if real(o) then near[#near + 1] = o else todo[#todo + 1] = o end
			end
		end
		if real(id) then g.near[id] = near else g.bend[id] = near end
	end
	for _, l in g.near do table.sort(l) end
end
-- A perk never asks for more nodes around it than can be had before it.
local function reachable(g)
	for perk, o in g.opens do
		if not (g.cell[perk] and g.cell[perk].fx) then continue end
		local got, more = { start = true }, true
		while more do
			more = false
			for id, near in g.near do
				if got[id] or id == perk then continue end
				for _, n in near do if got[n] then got[id] = true; more = true; break end end
			end
		end
		local have = 0
		for _, n in o.nodes do if got[n] then have += 1 end end
		o.need = math.min(o.need, have)
	end
end
local function read_node(j)
	local kind = NODE[j.kind]
	if not kind then error('unknown kind "' .. tostring(j.kind) .. '"', 0) end
	if #j.segment ~= 2 or j.level < 1 or j.price < 1 then error("no level, price or place", 0) end
	local f: any = { k = kind }
	if kind == "mag" or kind == "charge" or kind == "arcs" then f.n = j.value elseif kind ~= "damage" then f.x = j.value end
	return { id = j.id, label = j.label, level = j.level, price = j.price, place = j.place or 0, ends = j.segment, outline = j.outline == true, fx = f }
end
function G.load(raw, lv, stats, check): (any, { string })
	local log, d = {}, { grids = {}, by = {}, boss_health = raw.effects.boss_health or math.huge }
	local fxs, prices = raw.effects.cells or {}, raw.effects.prices or {}
	local small = {}
	for _, w in (raw.nodes or { weapons = {} }).weapons do small[w.id] = w end
	for _, w in raw.grids.weapons do
		local s, id = stats[w.id], w.id
		if not s then log[#log + 1] = 'weapon "' .. id .. '" is not known, left out'; continue end
		local place = ((raw.positions or {}).weapons or {})[id] or {}
		local at = place.start
		local g = { id = id, base = s.base, stats = s, start = at or { w.start.x or 0, w.start.y or 0 }, first = w.start.links or {}, cells = {}, cell = {}, nodes = {}, node = {}, opens = {}, near = {}, bend = {}, lines = {}, miles = {} }
		local mine = small[id] or { nodes = {}, perks = {} }
		for _, c in w.cells do
			local ok, why = pcall(function()
				local e = fxs[id .. "/" .. c.id]
				local level = (mine.perks[c.id] or {}).level or c.level
				if (c.before or "") == (c.after or "") then error("before and after are the same", 0) end
				if g.cell[c.id] then error("the id is there twice", 0) end
				local f, direct = if e then Fx.effect(e) else nil, if e then e.direct or 1 else 1
				if not (direct > 0 and direct <= 1) then error("the cost factor is not in 0..1", 0) end
				local bad = if check and f then dead(lv, id, f, direct, s.base, level) else nil
				if bad then error(bad, 0) end
				local by = prices[tostring(c.layer)] or prices[c.layer] or {}
				local xy = (place.cells or {})[c.id]
				local o = { id = c.id, at = xy or { c.x or 0, c.y or 0 }, layer = c.layer, level = level, links = c.links or {}, fork = c.either_or, name = c.name or "", line = c.line or "",
					before = c.before or "", after = c.after or "", cost = c.cost or "", fx = f, direct = direct, price = (e and e.price) or (mine.perks[c.id] or {}).price or by[level] or by[#by] or 0 }
				g.cells[#g.cells + 1], g.cell[c.id] = o, o
			end)
			if not ok then log[#log + 1] = id .. "/" .. c.id .. " refused: " .. tostring(why) end
		end
		bridge(g, w)
		for _, j in mine.nodes do
			local ok, n = pcall(read_node, j)
			local why = if not ok then n elseif g.cell[j.id] or g.node[j.id] then "the id is there twice" elseif check then dead(lv, id, n.fx, 1, s.base, n.level) else nil
			if why then log[#log + 1] = id .. "/" .. j.id .. " refused: " .. tostring(why); continue end
			g.nodes[#g.nodes + 1], g.node[j.id] = n, n
		end
		for p, o in mine.perks do
			if not o.opens_with then continue end
			local nodes = {}
			for _, n in o.opens_with.nodes do if g.node[n] then nodes[#nodes + 1] = n end end
			g.opens[p] = { nodes = nodes, need = math.min(o.opens_with.need or 1, #nodes) }
		end
		wire(g, mine.joins or {})
		reachable(g)
		d.grids[#d.grids + 1], d.by[id] = g, g
	end
	G.decisions(raw, d, lv, check, log)
	for k in fxs do
		local w, c = string.match(k, "^(.-)/(.+)$")
		if not (w and d.by[w] and d.by[w].cell[c]) and not check then log[#log + 1] = 'effect "' .. k .. '" has no cell' end
	end
	return d, log
end
function G.decisions(raw, d, lv, check, log)
	local fxs, used = raw.effects.decisions or {}, {}
	for _, j in (raw.milestones or { milestones = {} }).milestones do
		local g = d.by[j.weapon]
		if not g then continue end
		local m = { level = j.level, sign = j.sign or "", sides = {} }
		for i, name in { "a", "b" } do
			local s = j[name]
			local side = { name = s.name, line = s.line or "", before = s.before or "", after = s.after or "", cost = s.cost or "", base = s.base, direct = 1 } :: any
			local key = j.weapon .. "/" .. j.level .. "/" .. name
			local e = fxs[key]
			used[key] = true
			if e then
				local f = Fx.effect(e)
				local b = s.base and g.cell[s.base]
				local why = if check then dead(lv, g.id, f, e.direct or 1, g.base, j.level) else nil
				if Fx.adds(f) and not (b and b.fx) then why = "it adds to a perk that is not built" end
				if why then log[#log + 1] = "decision " .. key .. " refused: " .. why else side.fx, side.direct = f, e.direct or 1 end
			end
			m.sides[i] = side
		end
		g.miles[#g.miles + 1] = m
	end
	for _, g in d.grids do table.sort(g.miles, function(a, b) return a.level < b.level end) end
	for k in fxs do if not used[k] and raw.milestones then log[#log + 1] = 'effect "' .. k .. '" has no decision' end end
end
return G
