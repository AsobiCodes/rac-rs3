--!strict
local R, Sites = require("ram"), require("sites")
local P = {}
local HIT, HERO = 0x10000, 0x16
local WORDS = { 0x6c, 0x70, 0x74, 0x78 }
function P.new(): any
	return { kits = {}, family = {}, scale = 1, boss = 500, tick = -1, level = -1, health = {}, classes = {}, before = {}, before_classes = {}, swept = {}, ours = {}, burns = {}, holds = {},
		undo = {}, undos = 0, records = {}, charge = 0, ring_at = 0, kills = {}, swallowed = 0, touched = {}, stats = {}, seen = {}, todo = {}, at = 1, n = 0, places = {}, count = 0, out = {}, shots = {}, live = {}, over = 0, cap = 0 }
end
function P.set(p, d)
	p.family, p.stats = {}, {}
	for _, g in d.grids do
		p.stats[g.base] = g.stats
		for _, id in g.stats.records do if id ~= 0 then p.family[id] = g.base end end
	end
end
function P.sum(p, base, kind)
	local k, n = p.kits[base], 0
	if k then for _, f in k.fx do if f.k == kind then n += f.n or f.x end end end
	return n
end
function P.product(p, base, kind)
	local k, n = p.kits[base], 1
	if k then for _, f in k.fx do if f.k == kind then n *= f.x end end end
	return n
end
local function ptr(a) return a >= 0x100000 and a < 0x1ffff00 and a % 4 == 0 end
function P.block(m): number?
	if R.u8(m + 0x20) >= 0xfd or bit32.band(R.u16(m + 0x34), 0x20) == 0 then return nil end
	local v = R.u32(m + 0x68)
	if not ptr(v) then return nil end
	local d = R.u32(v)
	return if ptr(d) then d else nil
end
local block = P.block
function P.enemy(m): number?
	local head = R.u32(m + 0x24)
	return if ptr(head) and R.u8(head + 0x46) == 5 then block(m) else nil
end
local enemy = P.enemy
function P.full(b) return math.max(R.i16(b + 4), 0) end
function P.is_boss(p, hp) return hp > 0 and hp >= p.boss end
-- A pause, a scene: what the enemies had before it says nothing any more. What runs goes on, its time stood still (G.frame).
local function gap(p)
	for _, t in { p.health, p.classes, p.before, p.before_classes, p.touched } do table.clear(t) end
	p.charge, p.swallowed = 0, 0
end
function P.forget(p)
	gap(p)
	for _, t in { p.ours, p.burns, p.holds, p.swept } do table.clear(t) end
	p.at, p.n = 1, 0
end
-- What was bought or given back changed the kits: an effect whose perk is not there any more ends.
function P.sweep(p, live)
	for m, b in p.burns do if b.by and not live[b.by] then p.burns[m] = nil end end
	for m, h in p.holds do
		if h.by_still and not live[h.by_still] then h.still, h.ready, h.by_still = 0, 0, nil end
		if h.by_slow and not live[h.by_slow] then h.slow, h.by_slow = 0, nil end
	end
end
-- A new enemy in the place of an old one: nothing that was on its way to the old one reaches it.
function P.born(p, who)
	for _, t in { p.holds, p.burns, p.health, p.classes, p.before, p.before_classes, p.touched, p.ours } do t[who] = nil end
	for i = p.at, p.n do local h = p.todo[i]; if h.who == who then h.gone = true end end
end
function P.settle_shield(p, s)
	if s.charge == 0 or not p.kits[HERO] then return end
	local st = p.stats[HERO]
	local v = if st then table.find(st.records, R.u8(R.CURRENT + HERO)) else nil
	local cap = if v and st.records[v] ~= 0 then 225 + 75 * (v - 1) else p.native
	if not cap then return end
	local now = R.f32(s.charge)
	if now > cap and now < 1e6 then
		p.over, p.cap = now - cap, cap
		R.wf(s.charge, cap)
	end
end
function P.resume_shield(p, s)
	if p.over > 0 and s.charge ~= 0 and R.u8(R.OWNED + HERO) ~= 0 and R.f32(s.charge) == p.cap then
		p.charge = math.min(p.cap + p.over, P.full_charge(p))
		R.wf(s.charge, p.charge)
	end
	p.over = 0
end
local function undo(p)
	local u = p.undo
	for i = p.undos, 3, -3 do
		if R.u32(u[i - 2]) == u[i] then R.w32(u[i - 2], u[i - 1]) end
		p.undos = i - 3
	end
end
local function keep(p, at, was, ours)
	local u, n = p.undo, p.undos
	u[n + 1], u[n + 2], u[n + 3] = at, was, ours
	p.undos = n + 3
end
function P.settle(p)
	undo(p)
	for a, r in p.records do
		if R.u16(a) == r[2] then R.w16(a, r[1]) end
		p.records[a] = nil
	end
end
-- `now` = what stands at `a`: the game's number or ours becomes ours, anything else is left alone.
local function number(p, a, game, ours): boolean
	local r, now = p.records[a], R.u16(a)
	if now ~= game and not (r and r[2] == now) then return false end
	if ours == game then
		if r then R.w16(a, game); p.records[a] = nil end
	else
		if not r or r[2] ~= ours then p.records[a] = { game, ours } end
		if now ~= ours then R.w16(a, ours) end
	end
	return true
end
P.number = number
local function shots(p, k, rec, v)
	local st = p.stats[k.base]
	local mag, crate = P.sum(p, k.base, "mag"), P.sum(p, k.base, "crate")
	for i = 1, 2 do
		local a = rec + (if i == 1 then 0x8a else 0x88)
		p.live[a] = true
		local game, ours = if i == 1 then st.max[v] else st.crate[v], if i == 1 then k.max + mag else k.crate + crate
		if st.max[v] == 0 then continue end
		number(p, a, game, ours)
	end
end
local BITS = buffer.create(4)
local function write_records(p, items)
	table.clear(p.live)
	for base, k in p.kits do
		if R.u8(R.OWNED + base) == 0 then continue end
		local id = R.u8(R.CURRENT + base)
		local rec = items + R.RECORD * id
		if p.family[id] ~= base or R.u8(rec) ~= 1 then continue end
		local v = R.u8(rec + 1) + 1
		if v > 8 then continue end
		shots(p, k, rec, v)
		local d = p.stats[base].damage
		local x = k.hit * k.direct / math.max(d[1][v], 0.001)
		if math.abs(x - 1) < 1e-4 then continue end
		local same = true
		for i = 2, 5 do if d[2][i] ~= d[2][1] then same = false end end
		for i, o in WORDS do
			if i == 2 and same then continue end
			local a = rec + o
			local was = R.f32(a)
			if was > 0.01 and was < 1e7 then
				local old = R.u32(a)
				buffer.writef32(BITS, 0, was * x)
				keep(p, a, old, buffer.readu32(BITS, 0))
				R.wf(a, was * x)
			end
		end
	end
end
local function old_records(p)
	for a, r in p.records do
		if not p.live[a] then
			if R.u16(a) == r[2] then R.w16(a, r[1]) end
			p.records[a] = nil
		end
	end
end
function P.busy(s, i)
	local who = R.u32(s.ring + 0x40 * i + 0x38)
	return ptr(who) and R.u8(who + 0xa8) == i
end
local function post(p, s, who, damage): boolean
	if s.ring_head == 0 or R.u8(who + 0xa8) ~= 0xff then return false end
	local i = R.u32(s.ring_head + 0x14)
	if i > 63 or P.busy(s, i) then return false end
	local r = s.ring + 0x40 * i
	for o = 0, 0x3c, 4 do R.w32(r + o, 0) end
	R.w32(r + 0x24, HIT)
	R.wf(r + 0x2c, damage)
	R.wf(r + 0x34, damage)
	R.w32(r + 0x38, who)
	R.w8(who + 0xa8, i)
	R.w32(s.ring_head + 0x14, (i + 1) % 64)
	p.ours[who] = true
	return true
end
P.post = post
local function pass_on(p, s, t, base, damage)
	if post(p, s, t.m, damage) then R.w8(t.b + 0x17, base) end
end
local function pay_burns(p, s, f)
	for m, b in p.burns do
		local d = if R.u16(m + 0xaa) == b.class then enemy(m) else nil
		if not d or R.f32(d) <= 0 then p.burns[m] = nil; continue end
		if f.tick >= b.next and R.u8(m + 0xa8) == 0xff then
			if post(p, s, m, b.each) then
				b.left -= 1
				b.next = f.tick + 25
			end
		end
		if b.left <= 0 then p.burns[m] = nil end
	end
end
local function hold(p, s, f)
	for m, h in p.holds do
		local d = if R.u16(m + 0xaa) == h.class then enemy(m) else nil
		if not d or R.f32(d) <= 0 then p.holds[m] = nil; continue end
		if s.idle ~= 0 and (f.tick < h.still or (f.tick < h.slow and f.tick % 2 == 0)) and R.u8(m + 0xa8) == 0xff then
			local update = R.u32(m + 0x64)
			if ptr(update) and update ~= s.idle then
				keep(p, m + 0x64, update, s.idle)
				R.w32(m + 0x64, s.idle)
			end
		end
		if f.tick >= math.max(h.still, h.slow, h.ready, h.keep) then p.holds[m] = nil end
	end
end
-- After a save in the middle of a tick took them back.
function P.again(p, s, items)
	undo(p)
	write_records(p, items)
	P.resume_shield(p, s)
end
function P.begin(p, s, f)
	if p.level ~= f.level then P.forget(p) elseif f.gap or f.tick ~= p.tick + 1 then gap(p) end
	p.tick, p.level = f.tick, f.level
	undo(p)
	write_records(p, f.items)
	local more = P.sum(p, HERO, "arcs")
	if more > 0 and s.arcs ~= 0 and R.u8(R.OWNED + HERO) ~= 0 then
		local old = R.u32(s.arcs)
		buffer.writef32(BITS, 0, R.f32(s.arcs) + more)
		keep(p, s.arcs, old, buffer.readu32(BITS, 0))
		R.wf(s.arcs, buffer.readf32(BITS, 0))
	end
	old_records(p)
	pay_burns(p, s, f)
	hold(p, s, f)
	P.resume_shield(p, s)
	p.ring_at = if s.ring_head ~= 0 then R.u32(s.ring_head + 0x14) else 0
end
-- Where everybody stands: one list for perks and rules, made when the first one asks (`f.near = nil`: anew).
function P.spots(p, f): { any }
	local l = f.near
	if not l then
		l = {}
		local pool = p.places
		for _, m in f.list or f.enemies() do
			local b = enemy(m)
			if b and R.f32(b) > 0 then
				local n = #l + 1
				local t = pool[n]
				if not t then t = {}; pool[n] = t end
				t.m, t.b, t.x, t.y, t.z, t.d = m, b, R.f32(m + 0x10), R.f32(m + 0x14), R.f32(m + 0x18), 0
				l[n] = t
			end
		end
		f.near = l
	end
	return l
end
local function spots(p, f)
	local l = P.spots(p, f)
	return l, #l
end
local function by_d(a, b) return if a.d ~= b.d then a.d < b.d else a.m < b.m end
local function near(p, f, who, far)
	local x, y, z, out = R.f32(who + 0x10), R.f32(who + 0x14), R.f32(who + 0x18), p.out
	table.clear(out)
	local l, n = spots(p, f)
	for i = 1, n do
		local t = l[i]
		if t.m == who then continue end
		local d = (t.x - x) ^ 2 + (t.y - y) ^ 2 + (t.z - z) ^ 2
		if d <= far * far then t.d = d; out[#out + 1] = t end
	end
	table.sort(out, by_d)
	return out
end
local function pierce(p, s, f, who, amount, base, fx)
	local x, y, z = R.f32(who + 0x10), R.f32(who + 0x14), R.f32(who + 0x18)
	local a, b, c = x - R.f32(f.hero + 0x10), y - R.f32(f.hero + 0x14), z - R.f32(f.hero + 0x18)
	local len = math.sqrt(a * a + b * b + c * c)
	if not (len >= 0.1 and len < 200) then return end
	local out = p.out
	table.clear(out)
	local l, n = spots(p, f)
	for i = 1, n do
		local t = l[i]
		if t.m == who then continue end
		local u, v, w = t.x - x, t.y - y, t.z - z
		local along = (u * a + v * b + w * c) / len
		if along >= 0.2 and along < 12 and u * u + v * v + w * w - along * along < 1 then t.d = along; out[#out + 1] = t end
	end
	table.sort(out, by_d)
	for i = 1, math.min(fx.n, #out) do
		amount *= fx.x
		pass_on(p, s, out[i], base, amount)
	end
end
local function refund(f, base, n)
	local a, have = R.AMMO + 4 * base, R.u32(R.AMMO + 4 * base)
	local cap = R.u16(f.items + R.RECORD * R.u8(R.CURRENT + base) + 0x8a)
	if R.u8(R.OWNED + base) ~= 0 and have < cap then R.w32(a, math.min(have + n, cap)) end
end
local function held(p, who, class)
	local h = p.holds[who]
	if not h then h = { class = class, still = 0, slow = 0, ready = 0, keep = 0, hits = 0 }; p.holds[who] = h end
	h.class = class
	return h
end
local ON = {}
function ON.burn(p, _, f, h, fx)
	local n = math.min(math.max(fx.s // 25, 1), math.floor(fx.x * h.amount))
	if not h.dead and n > 0 and not p.burns[h.who] then p.burns[h.who] = { class = h.class, next = f.tick + 25, left = n, each = fx.x * h.amount / n, by = fx } end
end
function ON.slow(p, _, f, h, fx)
	if h.dead or h.boss then return end
	local o = held(p, h.who, h.class)
	o.slow, o.by_slow = f.tick + fx.s, fx
end
function ON.heatcold(p, s, f, h, fx)
	local cold = R.u8(f.items + R.RECORD * R.u8(R.CURRENT + h.base) + 1) >= 4
	if cold then ON.slow(p, s, f, h, fx) else ON.burn(p, s, f, h, fx) end
end
function ON.stun(p, _, f, h, fx)
	if h.dead or h.boss then return end
	local o = held(p, h.who, h.class)
	if f.tick < o.ready then return end
	o.hits += 1
	if o.hits >= fx.after then
		o.still, o.ready, o.hits, o.by_still = f.tick + fx.s, f.tick + math.max(fx.every, fx.s), 0, fx
	else
		o.keep = f.tick + 100
	end
end
function ON.jump(p, s, f, h, fx)
	local l = near(p, f, h.who, fx.m)
	for i = 1, math.min(fx.n, #l) do pass_on(p, s, l[i], h.base, h.amount * fx.x) end
end
function ON.pierce(p, s, f, h, fx) pierce(p, s, f, h.who, h.amount, h.base, fx) end
function ON.sweep(p, _, f, h, fx)
	local w = p.swept[h.base]
	if not w or f.tick >= w.to then w = { to = f.tick + 10, n = 0, seen = {} }; p.swept[h.base] = w end
	if w.seen[h.who] then return end
	w.seen[h.who] = true
	w.n += 1
	if w.n == fx.hits then refund(f, h.base, fx.n) end
end
-- `shot`: one table for all kills of this weapon in the same tick. "A kill with one single shot costs no ammo" gives that one shot back once,
-- whichever of them it was; "a kill gives rounds back" counts every kill.
local function health_of(who)
	local v = R.u32(who + 0x68)
	local b = if ptr(v) then R.u32(v) else 0
	return if ptr(b) then P.full(b) else 0
end
local function killed(p, s, f, h)
	local who, base, shot, was, all, gone = h.who, h.base, h.first, h.was, h.all, h.gone
	local k = p.kits[base]
	if k then
		for _, fx in k.fx do
			if fx.k == "burst" then
				local h = p.holds[who]
				if gone then continue end
				if p.burns[who] or (h and f.tick < h.slow + 2) then
					for _, t in near(p, f, who, fx.m) do pass_on(p, s, t, base, all * fx.x * p.scale) end
				end
			elseif fx.k == "clean" then
				if not shot.clean and was and all > 0 and was >= all - 0.5 then shot.clean = true; refund(f, base, fx.n) end
			elseif fx.k == "refund" and (not fx.last or R.u32(R.AMMO + 4 * base) == 0) then
				refund(f, base, fx.n)
			end
		end
	end
	local n = P.sum(p, HERO, "killcharge")
	if n > 0 and s.charge ~= 0 and p.charge > 0 then
		local c = R.f32(s.charge)
		if c > 0 then
			local full = P.full_charge(p)
			p.native = full - P.sum(p, HERO, "charge")
			R.wf(s.charge, math.max(math.min(c + n, full), c))
		end
	end
end
function P.full_charge(p)
	local st = p.stats[HERO]
	local v = if st then table.find(st.records, R.u8(R.CURRENT + HERO)) else nil
	return 225 + 75 * ((v or 1) - 1) + P.sum(p, HERO, "charge")
end
local function attacker(p, s, f): number?
	if s.ring_head ~= 0 then
		local i, to = p.ring_at, R.u32(s.ring_head + 0x14)
		while i ~= to and i < 64 and to < 64 do
			local r = s.ring + 0x40 * i
			local from = R.u32(r + 0x20)
			if R.u32(r + 0x38) == f.hero and ptr(from) and from ~= f.hero then
				local l, n = spots(p, f)
				for k = 1, n do if l[k].m == from then return from end end
			end
			i = (i + 1) % 64
		end
	end
	local l = near(p, f, f.hero, 20)
	return if l[1] then l[1].m else nil
end
local function shield(p, s, f)
	if s.charge == 0 or not p.kits[HERO] then p.swallowed = 0; return end
	local more, now = P.sum(p, HERO, "charge"), R.f32(s.charge)
	if more > 0 and now > p.charge and now == P.full_charge(p) - more then
		p.native = now
		R.wf(s.charge, now + more)
	end
	local taken = p.swallowed * P.sum(p, HERO, "reflect")
	p.swallowed = 0
	if taken >= 1 then
		local m = attacker(p, s, f)
		if m then post(p, s, m, taken) end
	end
	p.charge = R.f32(s.charge)
end
-- What waits for its effects. The places of what is done are used again (`tidy`). With more than QUEUE waiting, a hit is added to one that
-- waits already for the same enemy from the same weapon; what finds none is counted in `lost`. A kill always gets its place.
P.QUEUE = 512
local function later(p, who, base, class, amount, dead, boss, kill, first, was): any
	if not kill and p.n - p.at + 1 >= P.QUEUE then
		if not p.waits then
			p.waits = {}
			for i = p.at, p.n do local h = p.todo[i]; if not h.kill and not h.gone then p.waits[h.who * 256 + h.base] = h end end
		end
		local h = p.waits[who * 256 + base]
		if h and h.class == class then
			h.amount += amount
			h.dead = h.dead or dead
			return { who = who, base = base, class = class, amount = amount, dead = dead, boss = boss }
		end
		p.lost = (p.lost or 0) + 1
		return { who = who, base = base, class = class, amount = amount, dead = dead, boss = boss }
	end
	p.n += 1
	local h = p.todo[p.n]
	if not h then h = {}; p.todo[p.n] = h end
	h.who, h.base, h.class, h.amount, h.dead, h.boss, h.kill, h.first, h.was, h.gone, h.all = who, base, class, amount, dead, boss, kill, first, was, false, 0
	return h
end
local function tidy(p)
	local by = p.at - 1
	if by <= 0 then return end
	local l, n = p.todo, p.n
	for i = p.at, n do l[i - by], l[i] = l[i], l[i - by] end
	p.at, p.n = 1, n - by
end
local function look(p, m, always)
	if p.seen[m] then return end
	p.seen[m] = true
	local d = enemy(m)
	if not d then return end
	local class, hp, old = R.u16(m + 0xaa), R.f32(d), p.before[m]
	if hp ~= hp then return end
	if always or p.burns[m] or p.holds[m] then p.classes[m], p.health[m] = class, hp end
	if not old or p.before_classes[m] ~= class or old <= 0 or hp >= old or (p.ours[m] and hp > 0) then return end
	local base = p.family[R.u8(d + 0x17)]
	if not base then return end
	local dead = hp <= 0
	if p.kits[base] or dead then p.new[#p.new + 1] = later(p, m, base, class, (old - hp) * p.scale, dead, P.is_boss(p, P.full(d)), false, nil, nil) end
end
local function watch(p, f)
	p.before, p.health = p.health, p.before
	p.before_classes, p.classes = p.classes, p.before_classes
	table.clear(p.health)
	table.clear(p.classes)
	table.clear(p.seen)
	f.list = f.enemies()
	for _, m in f.list do look(p, m, true) end
	for m in p.touched do look(p, m, true) end
	for m in p.before do look(p, m, false) end
	for m in p.ours do if R.u8(m + 0xa8) == 0xff then p.ours[m] = nil end end
	table.clear(p.touched)
end
function P.touch(p, m)
	p.touched[m] = true
	if not p.health[m] then
		local d = enemy(m)
		if d then p.classes[m], p.health[m] = R.u16(m + 0xaa), R.f32(d) end
	end
end
local function work(p, s, f, till)
	while p.at <= p.n do
		local h = p.todo[p.at]
		p.at += 1
		if h.kill then
			if not h.done then h.done = true; killed(p, s, f, h) end
		elseif h.gone then
			continue
		elseif h.dead or R.u16(h.who + 0xaa) == h.class then
			local k = p.kits[h.base]
			if k then for _, fx in k.fx do local go = ON[fx.k]; if go then go(p, s, f, h, fx) end end end
		end
		if os.clock() >= till then break end
	end
end
function P.finish(p, s, f, paid, till: number?)
	undo(p)
	f.near = nil
	table.clear(p.kills)
	table.clear(p.shots)
	tidy(p)
	local behind = p.n > 0
	-- The hits of this tick, for the rules.
	p.new, p.waits = {}, nil
	watch(p, f)
	if paid then
		for i, k in paid do p.kills[i] = k end
	else
		for _, h in p.new do
			if h.dead then
				local worth = R.u16(h.who + 0xb6)
				p.kills[#p.kills + 1] = { h.who, h.base, worth, worth, h.boss }
			end
		end
	end
	for _, k in p.kills do
		local shot = p.shots[k[2]]
		if not shot then shot = {}; p.shots[k[2]] = shot end
		local h = later(p, k[1], k[2], 0, 0, true, false, true, shot, p.before[k[1]])
		h.done, h.all = false, health_of(k[1])
	end
	-- Hits of earlier ticks still wait: the kills are settled first.
	if behind then
		for i = p.at, p.n do local h = p.todo[i]; if h.kill and not h.done then h.done = true; killed(p, s, f, h) end end
	end
	work(p, s, f, till or math.huge)
	shield(p, s, f)
	f.list = nil
end
return P
