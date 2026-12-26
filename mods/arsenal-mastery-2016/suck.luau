--!strict
local R, Sites = require("ram"), require("sites")
local S = {}
local HELD, KEYS, ROOM = 0x1a5df0, 0x1d52fc, 20
S.ROOM = ROOM
function S.new(): any return { since = nil, own = false, was = false, shot = false, full_held = false } end
function S.place(count): any
	if count == 0 then return nil end
	local function imm(o) return Sites.short(R.u32(count + o)) end
	local inside, coming = Sites.pair(R.u32(count + 0x0c), R.u32(count + 0x10)), Sites.pair(R.u32(count + 0x48), R.u32(count + 0x50))
	if inside ~= coming + 0xa0 or inside < 0x100000 or inside > 0x1ffff00 then return nil end
	return { limit = Sites.GP + imm(0), inside = inside, coming = coming }
end
local function fire() return R.u32(R.u32(KEYS) + 0x1a0) end
function S.view(p, object): any
	local limit = math.min(R.u32(p.limit), ROOM)
	local function slots(t) local n = 0; for i = 0, limit - 1 do if R.u32(t + 4 * i) ~= 0 then n += 1 end end; return n end
	local pause = R.u32(R.u32(object + 0x68) + 0x34)
	return { down = bit32.band(R.u32(HELD), fire()) ~= 0, state = R.u8(object + 0x20), inside = slots(p.inside), coming = slots(p.coming) > 0, limit = limit,
		pause = if pause >= 0x80000000 then pause - 0x100000000 else pause }
end
local function press(s, down, tick, hold): string
	if down then
		s.since = s.since or tick
		return if tick - s.since >= hold then "long" else "wait"
	end
	local t = s.since
	s.since = nil
	return if t and tick - t < hold then "short" else "up"
end
function S.step(s, v, tick, hold): (boolean?, number?)
	if v.state == 0 then
		s.since, s.own, s.was, s.shot, s.full_held = nil, false, false, false, false
		return nil, nil
	end
	if v.down and not s.was then s.own = v.inside == 0 and not v.coming end
	s.was, s.full_held = v.down, false
	local now = press(s, v.down, tick, hold)
	if s.own then s.own = v.down; return nil, nil end
	if now == "short" then s.shot = true end
	if v.inside == 0 then s.shot = false end
	if s.shot and now ~= "long" then
		if v.coming or v.pause > 1 then return false, nil end
		s.shot = false
		return true, 2
	end
	if now == "wait" then return false, nil end
	if now ~= "long" then return nil, nil end
	if v.inside < v.limit or v.coming then return true, 1 end
	s.full_held = true
	return false, nil
end
function S.around(s, p, object, tick, hold, update)
	local f, state = S.step(s, S.view(p, object), tick, hold)
	if f == nil then return update() end
	local was, key, pad = R.u32(HELD), fire(), R.u32(KEYS) + 0x1a0
	local before = R.u8(object + 0x20)
	local ok, r = pcall(function()
		R.w32(HELD, if f then bit32.bor(was, key) else bit32.band(was, bit32.bnot(key)))
		if f then R.w32(pad, bit32.bor(key, was)) end
		if state then R.w8(object + 0x20, state) end
		return update()
	end)
	R.w32(HELD, was)
	if f then R.w32(pad, key) end
	if not ok then
		if state and R.u8(object + 0x20) == state then R.w8(object + 0x20, before) end
		error(r, 0)
	end
	return r
end
return S
