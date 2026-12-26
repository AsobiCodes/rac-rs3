--!strict
local R = require("ram")
local MAPS = require("data/sites")
local S = {}
S.GP = 0x1dc8b0
local FIRST, STEP, MOST = 0x2f0000, 3000, 0x20000
local RETURN = 0x03e00008
local function short(w) local v = w % 65536; return if v >= 32768 then v - 65536 else v end
local function pair(hi, lo) return (bit32.lshift(hi % 65536, 16) + short(lo)) % 4294967296 end
S.short, S.pair = short, pair
function S.find(level): any
	local m = MAPS[level] or {}
	local s = { level = level, ring_head = 0, ring = 0, charge = 0, arcs = 0, idle = 0, birth = m.birth or 0, award = m.award or 0, store = m.store or 0, at = FIRST }
	if m.post then
		local a, b = R.u32(m.post), R.u32(m.post + 0x10)
		if a // 0x4000000 == 0x0f and b // 0x4000000 == 9 then s.ring_head = pair(a, b); s.ring = s.ring_head + 0x4280 end
	end
	if m.absorb then
		local w = R.u32(m.absorb + 0x10)
		if w // 0x200000 == 0x31 * 32 + 28 then s.charge = S.GP + short(w) end
	end
	if m.arcs then
		local w = R.u32(m.arcs - 8)
		if w // 0x10000 == 0xc78c then
			local at = S.GP + short(w)
			local reach = R.f32(at)
			if at % 4 == 0 and reach >= 1 and reach <= 60 then s.arcs = at end
		end
	end
	return s
end
function S.search(s)
	if s.idle ~= 0 then
		if R.u32(s.idle) ~= RETURN or R.u32(s.idle + 4) ~= 0 then s.idle = 0; s.at = FIRST end
		return
	end
	local to = math.min(s.at + 4 * STEP, FIRST + MOST)
	while s.at < to do
		if R.u32(s.at) == RETURN and R.u32(s.at + 4) == 0 then s.idle = s.at; return end
		s.at += 4
	end
end
function S.per_map(f, hi, lo, level)
	if f == 0 or level < 0 or level > 59 then return 1 end
	local a, b = R.u32(f + hi), R.u32(f + lo)
	if a // 0x4000000 ~= 0x0f or b // 0x4000000 ~= 9 then return 1 end
	local t = pair(a, b)
	if t < 0x100000 or t > 0x1ffff00 then return 1 end
	local x = R.f32(t + 4 * level)
	return if x >= 0.05 and x < 200 then x else 1
end
return S
