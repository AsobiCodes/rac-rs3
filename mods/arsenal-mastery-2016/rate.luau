--!strict
-- Rate of fire, one rule for all: whenever the game takes something off the counter to the next shot, the node's share of it is taken off too.
-- Fractions are kept for the next tick. The last step is always the game's own, so its sounds and checks at 0 stay.
local R, Sites = require("ram"), require("sites")
local T = {}
local OBJECT, BASE, STATE, TICKS, KEY = 0x1a5de0, 0x1a5e08, 0x1a71a4, 0x1a4d98, 0x1a57e4
local WHIP, SHIELD, LAVA = 0x7f, 0x16, 0x11
-- By class of the held object. at: place in its data; code: place in its update function where the address of the counter is loaded (another
-- address on every map); state: only there; stop: never past this value in one step (the game does something at the one below it); x: the time of the shot
-- that lies outside of this counter; same: only while this word does not change; fire: the shot waits for the firing move too, and how much of the share that takes.
local C: { [number]: any } = {
	[0x1863] = { { at = 0x00, f = true }, { at = 0x5c, x = 1.6, state = 6 } },
	[0x1882] = { { at = 0x04, h = true, x = 2.1, state = 6 } },
	[0x18be] = { { code = 0x5d8 } }, [0x184f] = { { code = 0x488 }, fire = 1.4 },
	[0x1861] = { { at = 0x00 } }, [0x1886] = { { at = 0x20, f = true } },
	[0x1864] = { { at = 0x00, f = true, x = 1.1 }, fire = 1.15 }, [0x1887] = { { at = 0x00, f = true, x = 1.1 }, fire = 1.15 },
	[0x184e] = { { at = 0x44, stop = 28, x = 3 } }, [0x1b4f] = { { at = 0x44, stop = 28, x = 3 } },
	[0x1866] = { { at = 0x00, x = 1.05 }, fire = 1.1 }, [0x1c44] = { { at = 0x00, x = 1.05 }, fire = 1.1 },
	[0x1852] = { { at = 0x30, x = 1.2 }, { at = 0x20, x = 1.4 } },
	[0x1c67] = { { code = 0xe4 } }, [0x186a] = { { code = 0xe4 } },
	[0x1868] = { { at = 0x20, x = 1.15 } }, [0x1c65] = { { at = 0x20, x = 1.15 } },
	[0x0c04] = { { at = 0x04, f = true, x = 1.1 } },
	[0x1865] = { { at = 0x20, f = true } }, [0x1885] = { { at = 0x20, f = true } },
	[0x185b] = { { at = 0x34 } }, [0x1892] = { { at = 0x34 } },
	[0x1870] = { { at = 0x18, f = true, same = 0x10 }, { at = 0x44 } }, [0x1c63] = { { at = 0x18, f = true, same = 0x10 }, { at = 0x44 } },
	[0x1871] = { { at = 0x00, f = true }, fire = 1 }, [0x1de1] = { { at = 0x00, f = true }, fire = 1 },
	[0x0c4a] = { { at = 0x00, f = true } }, [0x05ca] = { { at = 0x00, f = true } },
	[0x0e14] = { { at = 0x20, f = true }, fire = 1 }, [0x0e9e] = { { at = 0x20, f = true }, fire = 1 },
	[0x0c5a] = { { at = 0x20, x = 1.4 } }, [0x0a65] = { { at = 0x20, x = 1.4 } },
}
-- The standing shield: the blow for who touches it, and the lightning.
local DOME = { { at = 0x10, f = true }, { at = 0x14 }, { at = 0x18, h = true }, { at = 0x1a, h = true }, { at = 0x1c, h = true }, { at = 0x1e, h = true } }
T.CLASSES, T.DOME = C, DOME
local LAST, PACE = 0.001, 1.32 -- PACE: 1.2 of the game, 1.1 of the whip
local function ptr(a) return a >= 0x100000 and a < 0x1ffff00 and a % 4 == 0 end
function T.new(): any return { held = {}, seen = {}, moves = {}, owed = {}, foes = {}, domes = {}, look = 0 } end
local function signed(v) return if v >= 0x80000000 then v - 0x100000000 else v end
function T.place(object, data, c): number?
	if c.at then return data + c.at end
	local update = R.u32(object + 0x64)
	if not ptr(update) then return nil end
	local hi, lo = R.u32(update + c.code), R.u32(update + c.code + 4)
	if hi // 0x10000 ~= 0x3c04 or lo // 0x10000 ~= 0x2484 then return nil end
	local a = Sites.pair(hi, lo)
	return if ptr(a) then a else nil
end
local function count(r, key, a, c, share, state, data)
	local now = if c.f then R.f32(a) elseif c.h then R.i16(a) else signed(R.u32(a))
	local with = if c.same then R.u32(data + c.same) else 0
	local s = r.seen[key]
	if not s or s.a ~= a or s.with ~= with or now ~= now then
		r.seen[key] = { a = a, v = now, owed = 0, with = with }
		return
	end
	local least = if c.f then LAST else 1
	if (not c.state or c.state == state) and now < s.v then
		s.owed += (s.v - math.max(now, 0)) * share * (c.x or 1)
		if now > least then
			local pay = math.min(if c.f then s.owed else math.floor(s.owed), now - (if c.stop and now >= c.stop then c.stop else least))
			if pay > 0 then
				s.owed -= pay
				now -= pay
				if c.f then R.wf(a, now) elseif c.h then R.w16(a, now) else R.w32(a, now) end
			end
		end
	end
	-- Nothing is saved up while the weapon rests: at most one tick waits for the next shot.
	if now <= 0 then s.owed = math.min(s.owed, if c.f then 0.02 else 1) end
	s.v = now
end
-- The speed of a move, set back to the game's own by T.settle. The game writes it anew with every move. A move ends on a whole tick, so a
-- small share alone would change nothing: the share is saved up, and for every whole tick of it the move runs one tick more at once.
-- What is left goes on to the next shot.
local function pace(r, a, share): number
	local now, s = R.f32(a), r.moves[a]
	if s and s.ours ~= now then s.was = now end
	if not s then s = { was = now, ours = now }; r.moves[a] = s end
	local was = s.was
	if not (was > 0.001 and was < 8) then r.moves[a] = nil; return 0 end
	local owed = (r.owed[a] or 0) + share
	local more = math.min(math.floor(owed), 2)
	r.owed[a] = math.min(owed - more, 2)
	local want = was * (1 + more)
	if want ~= now then R.wf(a, want) end
	s.ours, s.more = R.f32(a), more
	return more
end
local function calm(r, a)
	local s = r.moves[a]
	-- The object may be gone and its place somebody else's: then nothing is written.
	if s and s.ours ~= s.was and R.f32(a) == s.ours and (not s.class or (R.u16(a - 0x48 + 0xaa) == s.class and R.u8(a - 0x48 + 0x20) < 0xfd)) then R.wf(a, s.was) end
	r.moves[a] = nil
end
-- The whip's swing is Ratchet's own move (0x17, 0x18, 0x19). The game reads the speed of the piece of the move at KEY and writes it anew with
-- every piece. The clock of the swing runs along, but the ticks 8 and 25 (the waves of the fifth version) are always the game's own.
local function swing(r, hero, x)
	local s, now = r.moves[KEY], R.f32(KEY)
	if s and s.more > 0 and s.ours ~= now and now > 0.001 then
		-- A new piece began in the middle of a faster tick: the rest of that tick ran at the game's own speed. It is still owed.
		r.owed[KEY] += math.clamp(R.f32(hero + 0x44) / (now * PACE), 0, 1) * s.more
	end
	local more, t = pace(r, KEY, x), signed(R.u32(TICKS))
	if more > 0 and t > 0 and t < 60 then
		local to = math.min(t + more, if t <= 7 then 7 elseif t <= 24 then 24 else 60)
		if to > t then R.w32(TICKS, to) end
	end
end
function T.settle(r) for a in r.moves do calm(r, a) end end
function T.forget(r) table.clear(r.owed); table.clear(r.seen); table.clear(r.moves); table.clear(r.foes); r.domes, r.look, r.held = {}, 0, {} end
-- The lava is one stream: every foe in it can be hurt again after 8 ticks, one shot is gone every 10. Both faster by the same share.
local function lava(r, object, data, share, enemies, block)
	local a = data + 0x60
	local now, s = R.u32(a), r.seen.lava
	if not s or s.m ~= object or now <= s.v then
		if not s or s.m ~= object or now < s.v then r.seen.lava = { m = object, v = now, owed = 0 } end
		return
	end
	s.owed = math.min(s.owed + share * (now - s.v), 2)
	-- At a full ten the game takes the shot: never past it.
	if s.owed >= 1 and now % 10 ~= 0 then s.owed -= 1; now += 1; R.w32(a, now) end
	s.v = now
	for _, m in enemies() do
		local b = block(m)
		if not b or R.u32(b + 0x18) ~= object then r.foes[m] = nil; continue end
		local t = R.i16(b + 0x1c)
		if t < 1 or t >= 8 then continue end
		local o = (r.foes[m] or 0) + share
		if o >= 1 and t < 7 then o -= 1; R.w16(b + 0x1c, t + 1) end
		r.foes[m] = math.min(o, 2)
	end
end
-- share(base): what the owned nodes of that weapon give. Once a tick, between two updates of the game.
function T.step(r, hero, share, things, enemies, block)
	local object = R.u32(OBJECT)
	local base = R.u32(BASE)
	for a in r.moves do if a ~= object + 0x48 and a ~= KEY then calm(r, a); r.owed[a] = nil end end
	local x = if ptr(object) then share(base) else 0
	-- Another object in the hand, also one in the place of the old: its counters are not the old one's.
	local class, h = if ptr(object) then R.u16(object + 0xaa) else 0, r.held
	if h.object ~= object or h.class ~= class or h.base ~= base then
		h.object, h.class, h.base = object, class, base
		r.seen[1], r.seen[2], r.seen.lava, r.owed[object + 0x48] = nil, nil, nil, nil
	end
	if x > 0 then
		local data, state = R.u32(object + 0x68), R.u8(object + 0x20)
		if ptr(data) then
			if base == LAVA then lava(r, object, data, x, enemies, block) end
			local l = C[R.u16(object + 0xaa)]
			for i, c in l or {} do
				if type(i) ~= "number" then continue end
				local a = T.place(object, data, c)
				if a then count(r, i, a, c, x, state, data) end
			end
			if l and l.fire then
				if R.u8(object + 0x43) == 2 then
					pace(r, object + 0x48, x * l.fire)
					if r.moves[object + 0x48] then r.moves[object + 0x48].class = class end
				else calm(r, object + 0x48) end
			end
		end
	end
	if x <= 0 then calm(r, object + 0x48) end
	local move = if base == WHIP and hero and x > 0 and R.u32(STATE) == 0x13 then R.u8(hero + 0x43) else 0
	if move >= 0x17 and move <= 0x19 then swing(r, hero, x * 1.5) else calm(r, KEY) end
	local dome = share(SHIELD)
	if dome > 0 then
		r.look -= 1
		if r.look <= 0 then r.look = 10; r.domes = if things then things({ 0xa5c }) else {} end
		for _, m in r.domes do
			local data = R.u32(m + 0x68)
			if R.u16(m + 0xaa) ~= 0xa5c or R.u8(m + 0x20) >= 0xfd or not ptr(data) then continue end
			for i, c in DOME do count(r, m * 16 + i, data + c.at, c, dome, 0, data) end
		end
	end
end
return T
