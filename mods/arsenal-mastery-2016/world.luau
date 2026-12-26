--!strict
local R = require("ram")
local W = {}
W.JUMP = 12
function W.new(): any
	return { roles = {}, ask = {}, by = {}, born = {}, gone = {}, first = true }
end
function W.set(w, roles)
	local all = {}
	for c in roles do all[#all + 1] = c end
	table.sort(all)
	w.roles, w.ask = roles, {}
	for i, c in all do
		local q = (i - 1) // 16 + 1
		w.ask[q] = w.ask[q] or {}
		table.insert(w.ask[q], c)
	end
	for m, t in w.by do if not roles[t.class] then w.by[m] = nil end end
	w.first = true
end
function W.forget(w) w.by, w.born, w.gone, w.first = {}, {}, {}, true end
function W.gap(w)
	w.first = true
	for _, t in w.by do t.quiet = true end
end
function W.look(w, tick, things, held)
	w.born, w.gone = {}, {}
	if #w.ask == 0 then return end
	local first, seen = w.first, {}
	w.first = false
	for _, q in w.ask do
		for _, m in things(q) do
			local class = R.u16(m + 0xaa)
			local role = w.roles[class]
			if not role or R.u8(m + 0x20) >= 0xfd then continue end
			local x, y, z, t = R.f32(m + 0x10), R.f32(m + 0x14), R.f32(m + 0x18), w.by[m]
			if x ~= x or y ~= y or z ~= z then continue end
			if t and (t.class ~= class or (x - t.x) ^ 2 + (y - t.y) ^ 2 + (z - t.z) ^ 2 > W.JUMP * W.JUMP) then
				w.gone[#w.gone + 1] = t
				w.by[m], t = nil, nil
			end
			if not t then
				if role.hand and role.hand ~= held then continue end
				t = { m = m, class = class, base = role.base, role = role.role, x = x, y = y, z = z, dx = 0, dy = 0, dz = 0, born = tick, old = first }
				w.by[m] = t
				if not first then w.born[#w.born + 1] = t end
			else
				t.dx, t.dy, t.dz = x - t.x, y - t.y, z - t.z
				t.x, t.y, t.z = x, y, z
			end
			seen[m] = true
		end
	end
	for m, t in w.by do
		if seen[m] then t.quiet = nil end
		if not seen[m] then if not (first and t.quiet) then w.gone[#w.gone + 1] = t end; w.by[m] = nil end
	end
	table.sort(w.gone, function(a, b) return a.m < b.m end)
	table.sort(w.born, function(a, b) return a.m < b.m end)
end
function W.alive(w, base, role): { any }
	local l = {}
	for _, t in w.by do if t.base == base and t.role == role and not t.made then l[#l + 1] = t end end
	table.sort(l, function(a, b) return if a.born ~= b.born then a.born < b.born else a.m < b.m end)
	return l
end
return W
