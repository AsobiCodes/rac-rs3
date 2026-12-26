--!strict
local R, Hero, Perks, Sites = require("ram"), require("hero"), require("perks"), require("sites")
local X = {}
local MAX, XP, HEALTH, FLAGS = 0x142668, 0x142694, 0x1a7430, 0x1426b0
local FORM, MOBY, SAFE = 0x1a71c4, 0x1a71a0, 0x1a4dbc
local SLOT9, PRIZE = 0x1425c9, 0x14279b
X.TOP = 999
X.FIRST, X.GROWTH = 8000, 1.00655
local READY = 60e6
local EVEN, CALM, STAND, RUN, RUN_WAIT, WALK = 250, 1000, 6000, 100, 250, 250
local host: any = { playing = function() return false end }
local d: any = nil
local function new(): any
	return { t = 0, live = false, seen = false, game = 0, n = 0, ours = 0, prize = nil, fresh = true, aside = nil, bar = nil, e = nil, e_of = nil, inside = false, part = 1,
		calm = 0, stand = 0, even = -1, jack = 0, from = nil, from_class = 0, hurt_at = -100, walk = nil, long = nil, ring = { -1, -1, -1 }, posts = {}, blows = {}, packs = {}, load = 0, gun = nil,
		ran = 0, sweep = -1, blow_at = -1000, height = nil, falling = false, spot = nil, dash = false, dash_at = -1, dash_next = 0, kill = nil }
end
local x = new()
local function ptr(a) return a >= 0x100000 and a < 0x1ffff00 and a % 4 == 0 end
local function effects(): any
	local st = host.store()
	if not x.e or x.e_of ~= st then x.e, x.e_of = host.tree.effects(st), st end
	return x.e
end
local function own_form() return R.u8(FORM) == 0 end
local function flags() local n = 0; for i = 0, 9 do if R.u8(FLAGS + i) ~= 0 then n += 1 end end; return n end
local function slot9(n): number?
	return if n < 15 then nil elseif n < 40 then 0xa4 elseif n < 60 then 0xa5 elseif n < 80 then 0xc6 elseif n < 105 then 0xc7 elseif n < 140 then 0xc8 elseif n < 180 then 0xc9 else 0xca
end
local function want(n) return math.min(if R.u32(R.LEVEL) == 7 then 255 else X.TOP, n + Hero.more(n, effects().hearts)) end
local function count(original, low, high, level)
	local first = R.u32(level)
	original(low, high, level)
	if not host.playing() or first < 10 then return end
	local st, run = host.store(), R.u8(R.RUNS)
	local plain, lo0, hi0 = R.u32(level), R.u32(low), R.u32(high)
	local lvl, lo, hi, nano = plain, lo0, hi0, math.floor(st.nano or 0)
	if nano > 0 then
		local word, was = R.u32(XP), R.u8(R.RUNS)
		local ok, e = pcall(function()
			R.w32(level, first)
			R.w8(R.RUNS, math.max(was, 1))
			R.w32(XP, math.min(word // 32 + nano, READY) * 32)
			original(low, high, level)
		end)
		R.w32(XP, word); R.w8(R.RUNS, was)
		if not ok then R.w32(level, plain); R.w32(low, lo0); R.w32(high, hi0); error(e, 0) end
		lvl, lo, hi = R.u32(level), R.u32(low), R.u32(high)
	end
	local past = R.u32(XP) // 32 + nano - lo
	if (run > 0 or nano > 0) and hi <= lo and lvl - first >= 150 and past >= 0 then
		local q = X.GROWTH
		local c = X.FIRST * q ^ (lvl - first + 10 - 200)
		local k = math.clamp(math.floor(math.log(1 + past * (q - 1) / c) / math.log(q) + 1e-9), 0, X.TOP)
		lo, hi = math.floor(lo + c * (q ^ k - 1) / (q - 1)), math.floor(lo + c * (q ^ (k + 1) - 1) / (q - 1))
		lvl += k
	end
	if first >= 10 then
		local more = flags()
		x.game, x.n, x.seen = plain + more, math.min(lvl + more, X.TOP), true
		Hero.count = x.n
		if x.live then
			x.ours = want(x.n)
			R.w32(level, math.max(x.ours - more, 0))
			if x.prize == 0 and x.game >= 200 then R.w8(PRIZE, 0); x.prize = nil end
		else
			R.w32(level, plain)
		end
	end
	if x.live and (lo ~= lo0 or hi ~= hi0) then
		local a, b = (lo - nano) % 4294967296, (hi - nano) % 4294967296
		R.w32(low, a); R.w32(high, b)
		if first >= 10 then x.bar = { low, lo0, a, high, hi0, b } end
	else
		R.w32(low, lo0); R.w32(high, hi0)
		if first >= 10 then x.bar = nil end
	end
end
local function put_maximum()
	local have, new = R.u32(MAX), not x.live
	if new then
		if not x.seen or have ~= x.game or have < 10 then return end
		x.ours, x.live = want(x.n), true
		x.prize = if x.game < 200 then R.u8(PRIZE) else nil
		if x.prize == 0 and x.ours >= 200 then R.w8(PRIZE, 1) end
		if x.ours ~= have then R.w32(MAX, x.ours) end
	end
	if (new or x.aside) and own_form() then
		local h, a = R.u32(HEALTH), x.aside
		if a and h == a[2] then R.w32(HEALTH, math.min(a[1], x.ours))
		elseif not a and x.fresh and h == have then R.w32(HEALTH, x.ours)
		elseif h > x.ours then R.w32(HEALTH, x.ours) end
		x.aside, x.fresh = nil, false
	end
end
-- His health for a quick save: the memory holds no more than the game's own maximum. With `resume` it is his again after the load, and what was
-- not full is not filled up.
function X.body(): (any, any)
	if x.aside then return x.aside[1], x.aside[2] end
	if x.live or not x.seen or not own_form() then return nil, nil end
	return R.u32(HEALTH), x.game
end
function X.resume(health, game) if not x.live then x.aside = { health, game } end end
local function take_maximum()
	if not x.live then return end
	x.live = false
	if x.bar then
		if R.u32(x.bar[1]) == x.bar[3] then R.w32(x.bar[1], x.bar[2]) end
		if R.u32(x.bar[4]) == x.bar[6] then R.w32(x.bar[4], x.bar[5]) end
		x.bar = nil
	end
	local top = R.u32(MAX)
	if top ~= x.game then
		local mine, its = slot9(top), slot9(x.game)
		if mine and its and R.u8(SLOT9) == mine then R.w8(SLOT9, its) end
		R.w32(MAX, x.game)
	end
	if x.prize == 0 and R.u8(PRIZE) ~= 0 then R.w8(PRIZE, 0) end
	local at = if own_form() or x.mine == R.u32(HEALTH) then HEALTH else nil
	x.mine = nil
	if at then
		local h = R.u32(at)
		if h > x.game then x.aside = { h, x.game }; R.w32(at, x.game) end
	end
end
local function nearest(list, px, py, pz, most, but): number?
	local best, q = nil, most * most
	for _, m in list do
		if m == but or not Perks.enemy(m) then continue end
		local s = (R.f32(m + 0x10) - px) ^ 2 + (R.f32(m + 0x14) - py) ^ 2 + (R.f32(m + 0x18) - pz) ^ 2
		if s <= q then best, q = m, s end
	end
	return best
end
local function sender(amount): number?
	local s, me = host.sites(), R.u32(MOBY)
	if not s or s.ring_head == 0 or not ptr(me) then return nil end
	local to = R.u32(s.ring_head + 0x14)
	local from = if x.ring[3] >= 0 then x.ring[3] elseif x.ring[2] >= 0 then x.ring[2] else x.ring[1]
	if to > 63 or from < 0 then return nil end
	local i = to
	while i ~= from do
		i = (i - 1) % 64
		local r = s.ring + 0x40 * i
		if R.u32(r + 0x38) == me and math.floor(R.f32(r + 0x2c)) >= amount then
			local who = R.u32(r + 0x20)
			if not ptr(who) or who == me then return nil end
			if Perks.enemy(who) then return who end
			return nearest(host.enemies(), R.f32(me + 0x10), R.f32(me + 0x14), R.f32(me + 0x18), 20, 0)
		end
	end
	return nil
end
local function boss_from()
	local s = host.sites()
	return (d.boss_health or 500) * (if R.u8(R.RUNS) > 0 and s then Sites.per_map(s.birth, 0x98, 0xa0, R.u32(R.LEVEL)) else 1)
end
local function share_of(who, share, small): number
	local b = Perks.enemy(who)
	if not b then return 0 end
	local all = Perks.full(b)
	return all * share * (if all >= boss_from() then small else 1)
end
local function send(who, damage)
	if damage > 0 and #x.posts < 40 then x.posts[#x.posts + 1] = { who, damage, x.t + 10, R.u16(who + 0xaa) } end
end
local function strike_back(who, e)
	local share = e.thorns / 100 * (if e.has.hedgehog then 2 else 1)
	if share <= 0 then return end
	send(who, share_of(who, share, 1 / 15))
	if not e.has.spikes_mid then return end
	local list, px, py, pz = host.enemies(), R.f32(who + 0x10), R.f32(who + 0x14), R.f32(who + 0x18)
	local one = nearest(list, px, py, pz, 10, who)
	if not one then return end
	send(one, share_of(one, share, 1 / 15))
	local rest = {}
	for _, m in list do if m ~= one then rest[#rest + 1] = m end end
	local two = nearest(rest, px, py, pz, 10, who)
	if two then send(two, share_of(two, share, 1 / 15)) end
end
local function hurt(original, amount)
	if not host.playing() or amount <= 0 or not own_form() then return original(amount) end
	local e, before = effects(), R.u32(HEALTH)
	if before == 0 then return original(amount) end
	local who = sender(amount)
	if e.has.untouchable and x.t - x.calm >= CALM then x.calm, x.hurt_at = x.t, x.t; return end
	x.part = 1 - e.less_damage / 100
	if (e.has.close_combat_mid and x.t - x.blow_at <= 50) or (e.has.nimble_mid and x.falling) then x.part *= 0.93 end
	x.inside = true
	local ok, err = pcall(original, amount)
	x.inside = false
	if not ok then error(err, 0) end
	local now = R.u32(HEALTH)
	if now >= before then return end
	-- Walk It Off: only the last hit counts, a deadly one gives nothing (also when Last Stand saves him).
	x.walk = if e.has.thick_skin_mid and now > 0 then { back = math.max(math.floor((before - now) / 5 + 0.5), 1), at = x.t + WALK, low = now } else nil
	if now == 0 and e.has.last_stand and x.t >= x.stand then
		x.stand, now = x.t + STAND, 1
		R.w32(HEALTH, 1)
	end
	x.calm, x.hurt_at, x.jack = x.t, x.t, 0
	x.even = x.t + EVEN
	x.from = who
	if who then
		x.from_class = R.u16(who + 0xaa)
		strike_back(who, e)
	end
	return
end
local PLACES = { { 0x80, 3 }, { 0x84, 4 }, { 0x88, 5 } }
local function pack_values(p, ours)
	local e, h, top = effects(), R.u32(HEALTH), R.u32(MAX)
	local k = 1 + e.crate_heal / 100
	if e.has.good_medicine_mid and h * 4 < top then k *= 1.5 end
	for i, o in PLACES do
		local a = p.at + o[1]
		if p.now[i] ~= nil and R.u32(a) ~= p.now[i] then p.now[i] = nil; continue end
		if p.now[i] == nil then continue end
		local v = if ours then math.floor(p.full[i] * k + 0.5) else p.game[i]
		if ours and e.crate_heal > 0 and p.full[i] > 0 then v = math.max(v, p.full[i] + 1) end
		if v ~= p.now[i] then R.w32(a, v); p.now[i] = v end
	end
end
local function heal(original, from, kind, third, quarter, fifth)
	local m = original(from, kind, third, quarter, fifth)
	if not m or m == 0 or not host.playing() or not ptr(m) then return m end
	local at = R.u32(m + 0x68)
	if not ptr(at) then return m end
	local p: any = { m = m, at = at, class = R.u16(m + 0xaa), full = {}, game = {}, now = {} }
	local share = third == 0 and quarter == 0 and fifth == 0
	for i, o in PLACES do
		local v = R.u32(at + o[1])
		p.full[i], p.now[i] = v, v
		p.game[i] = if share and x.live then x.game // o[2] else v
	end
	for i = #x.packs, 1, -1 do
		if x.packs[i].m == m then table.remove(x.packs, i) end
	end
	x.packs[#x.packs + 1] = p
	pack_values(p, true)
	return m
end
local function wrench(from, record, damage) return damage == 1 and from == R.u32(MOBY) and bit32.band(R.u32(record + 0x24), 0x10000) ~= 0 end
function X.hit(who, record, damage): number
	local from = R.u32(record + 0x20)
	if from == 0 or damage <= 0 or damage >= math.huge or who == R.u32(MOBY) or not Perks.enemy(who) then return damage end
	local e = effects()
	if wrench(from, record, damage) then
		x.blows[who], x.blow_at = x.t, x.t
		local share, twice = e.wrench_share / 100, e.has.old_school
		local function blow(m) return share_of(m, share, 0.1) * (if twice then 2 else 1) end
		send(who, blow(who) + (if twice then 1 else 0))
		if e.has.heavy_wrench_mid and x.sweep ~= x.t then
			x.sweep = x.t
			local me = R.u32(MOBY)
			for _, m in host.enemies() do
				if m == who or not Perks.enemy(m) then continue end
				if (R.f32(m + 0x10) - R.f32(me + 0x10)) ^ 2 + (R.f32(m + 0x14) - R.f32(me + 0x14)) ^ 2 + (R.f32(m + 0x18) - R.f32(me + 0x18)) ^ 2 <= 9 then
					x.blows[m] = x.t
					send(m, blow(m) + (if twice then 2 else 1))
				end
			end
		end
		return damage
	end
	x.blows[who] = nil
	if x.t < x.even then damage *= 1 + e.damage_after_hit / 100 end
	if e.has.get_even_mid and who == x.from and R.u16(who + 0xaa) == x.from_class then damage *= 1.1 end
	if x.dash and x.dash_at < 0 then x.dash, x.dash_at, x.dash_next = false, x.t, x.t + RUN_WAIT end
	if x.dash_at == x.t then damage *= 1.25 end
	return damage
end
function X.kill(who)
	if not host.playing() or x.kill then return end
	local paid = Perks.enemy(who) ~= nil and R.i16(who + 0xb2) >= 0 and R.u8(who + 0xb1) < 0x80
	local k: any = { who = who, paid = paid, xp = R.u32(XP), top = nil, past = false }
	x.kill = k
	if paid and x.seen and R.u8(R.RUNS) == 0 then
		k.past = x.game >= 100
		local top = R.u32(MAX)
		if top >= 100 then k.top, k.low = top, math.min(x.game, 99); R.w32(MAX, k.low) end
	end
end
function X.cancel_kill()
	local k = x.kill
	x.kill = nil
	if k and k.top and R.u32(MAX) == k.low then R.w32(MAX, k.top) end
	if k and k.past and R.u32(XP) > k.xp then R.w32(XP, k.xp) end
end
function X.killed(who)
	local k = x.kill
	if not k or k.who ~= who then return end
	x.kill = nil
	if k.top and R.u32(MAX) == k.low then R.w32(MAX, k.top) end
	local st, got, run = host.store(), R.u32(XP) - k.xp, R.u8(R.RUNS)
	if got > 0 and k.past then
		st.nano = (st.nano or 0) + got / 32
		R.w32(XP, k.xp)
	elseif got > 0 and run > 1 then
		st.nano = (st.nano or 0) + got / 32 * (math.min(run, 7) ^ 2 - 1)
	end
	if not k.paid or not host.playing() then return end
	local e = effects()
	x.jack += 1
	if x.blows[who] and x.t - x.blows[who] <= 12 and e.wrench_ammo > 0 and x.gun then
		local at, most = R.AMMO + 4 * x.gun[1], x.gun[2]
		x.load += most * e.wrench_ammo / 100
		local whole = math.floor(x.load)
		x.load -= whole
		local have = R.u32(at)
		if whole > 0 and have < most then R.w32(at, math.min(have + whole, most)) end
	end
	x.blows[who] = nil
end
function X.bolts(): number
	local e = effects()
	return (1 + e.bolts / 100) * (1 + (if e.has.jackpot then math.min(2 * x.jack, 50) else 0) / 100)
end
local function longer_safe(e)
	if e.safe_ticks <= 0 then return end
	local v = R.i16(SAFE)
	if x.long then
		if x.long.back then
			if v <= x.long.left and x.long.left - v <= 3 then R.w16(SAFE, math.max(x.long.back - (x.long.left - v), 0)) end
			x.long.back = nil
		elseif v <= 0 then x.long = nil end
	end
	if x.t - x.hurt_at <= 2 and v >= 38 and v <= 75 and (not x.long or x.long.hit ~= x.hurt_at) then
		x.long = { more = e.safe_ticks, hit = x.hurt_at }
		R.w16(SAFE, v + e.safe_ticks)
	end
end
local function pay_posts()
	local s, p = host.sites(), host.perks or { ours = {} }
	if not s then table.clear(x.posts); return end
	local left = {}
	for _, h in x.posts do
		local who, b = h[1], Perks.enemy(h[1])
		if not b or R.u16(who + 0xaa) ~= h[4] or R.f32(b) <= 0 or x.t > h[3] then continue end
		if R.u8(who + 0xa8) ~= 0xff then left[#left + 1] = h; continue end
		local k = if p.family and p.family[R.u8(b + 0x17)] then p.scale or 1 else 1
		Perks.post(p, s, who, h[2] * k)
	end
	x.posts = left
end
local function walk_off(e)
	local w = x.walk
	if not w then return end
	local h = R.u32(HEALTH)
	-- Any other loss, another form or the perk given back ends it.
	if not e.has.thick_skin_mid or not own_form() or h == 0 or h < w.low then x.walk = nil; return end
	w.low = h
	if x.t < w.at then return end
	x.walk = nil
	R.w32(HEALTH, math.max(h, math.min(h + w.back, R.u32(MAX))))
end
function X.tick()
	x.t += 1
	x.inside = false
	X.cancel_kill()
	local e = effects()
	put_maximum()
	walk_off(e)
	if own_form() then x.mine = R.u32(HEALTH) end
	longer_safe(e)
	for i = #x.packs, 1, -1 do
		local p = x.packs[i]
		if R.u32(p.m + 0x68) ~= p.at or R.u16(p.m + 0xaa) ~= p.class or R.u8(p.m + 0x20) >= 0xfd then table.remove(x.packs, i) else pack_values(p, true) end
	end
	if #x.posts > 0 then pay_posts() end
	for m, t in x.blows do if x.t - t > 12 then x.blows[m] = nil end end
	local s = host.sites()
	if s and s.ring_head ~= 0 then x.ring[3], x.ring[2] = x.ring[2], x.ring[1]; x.ring[1] = R.u32(s.ring_head + 0x14) % 64 end
	if e.wrench_ammo > 0 then
		local held, items = host.held(), host.items()
		if held and items ~= 0 then
			local most = R.u16(items + R.RECORD * R.u8(R.CURRENT + held) + 0x8a)
			if most > 0 and most < 5000 then x.gun = { held, most } end
		end
	end
	if e.has.nimble_mid then
		local me = R.u32(MOBY)
		local z = if ptr(me) then R.f32(me + 0x18) else nil
		x.falling = z ~= nil and x.height ~= nil and math.abs(z - x.height) > 0.12
		x.height = z
	end
	if e.has.flying_start then
		local me = R.u32(MOBY)
		if ptr(me) and own_form() then
			local a, b = R.f32(me + 0x10), R.f32(me + 0x14)
			if x.spot then
				local q = (a - x.spot[1]) ^ 2 + (b - x.spot[2]) ^ 2
				x.ran = if q > 0.0036 and q < 1 then x.ran + 1 else 0
			end
			x.spot = { a, b }
			if x.dash_at >= 0 and x.dash_at < x.t then x.dash_at = -1 end
			if x.t >= x.dash_next then x.dash = x.ran >= RUN else x.dash = false end
		else x.ran, x.spot, x.dash = 0, nil, false end
	end
end
function X.warm() effects() end
function X.settle()
	x.inside = false
	X.cancel_kill()
	for _, p in x.packs do
		if R.u16(p.m + 0xaa) == p.class and R.u32(p.m + 0x68) == p.at then pack_values(p, false) end
	end
	if x.long and x.long.back == nil then
		local v = R.i16(SAFE)
		if v > 0 then
			x.long.left = math.max(v - x.long.more, 0)
			x.long.back = v
			R.w16(SAFE, x.long.left)
		end
	end
	take_maximum()
	x.e = nil
end
function X.stop()
	X.settle()
	x = new()
	Hero.count = nil
end
function X.start(h, data)
	host, d = h, data
	x = new()
	local function hook(id, f)
		if not omni.has(id) then h.say(id .. " is missing"); return end
		omni.hook(id, f)
	end
	local function guarded(f)
		return function(original, ...)
			local called, whole, out = false, true, nil
			local function once(...) called, whole = true, false; out = original(...); whole = true; return out end
			local ok, r = pcall(f, once, ...)
			if ok then return r end
			if not whole then
				if h.broken then h.broken() end
				error(r, 0)
			end
			if not called then return original(...) end
			h.say("Ratchet's tree: " .. string.sub(tostring(r), 1, 200))
			return out
		end
	end
	hook("rac3.am3.full", guarded(count))
	hook("rac3.am3.hurt", guarded(hurt))
	hook("rac3.am3.heal_crate", guarded(heal))
	hook("rac3.am3.armor", function(original, index)
		local left = original(index)
		return if x.inside and type(left) == "number" then left * x.part else left
	end)
end
return X
