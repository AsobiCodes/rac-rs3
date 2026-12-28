--!strict
local R, Fx, Levels, Perks, Sites = require("ram"), require("fx"), require("levels"), require("perks"), require("sites")
local F = {}
local enemy, block, full = Perks.enemy, Perks.block, Perks.full
function F.new(): any
	return { foes = {}, links = {}, crowd = {}, rage = 0, rage_to = 0, paid = {}, refills = {}, raised = {}, run = 0, rebalanced = false }
end
function F.forget(x)
	for _, t in { x.foes, x.links, x.crowd, x.paid, x.refills } do table.clear(t) end
	x.rage, x.rage_to = 0, 0
end
-- Before the game's step: what lies in the magazine now is what a running Red Hot keeps there. Asked again after a pause and after a save, which
-- take the count away.
function F.chains_begin(x, tick, p)
	for base, l in x.links do
		if l.ammo or tick >= l.till or R.u8(R.OWNED + base) == 0 then continue end
		local c, have = F.chain(p, base), R.u32(R.AMMO + 4 * base)
		if c and c.free and have ~= R.NONE then l.ammo = have end
	end
end
-- What was bought or given back changed the kits: a mark or a rage whose perk is gone ends.
function F.sweep(x, live)
	for _, o in x.foes do if o.soft_by and not live[o.soft_by] then o.soft, o.soft_to, o.soft_by = 0, 0, nil end end
	if x.rage_by and not live[x.rage_by] then x.rage, x.rage_to, x.rage_by = 0, 0, nil end
end
function F.chain(p, base): any
	local k = p.kits[base]
	if not k then return nil end
	if k.chain == nil then
		local c: any = false
		for _, f in k.fx do if f.k == "chain" then c = table.clone(f) end end
		if c then
			for _, f in k.fx do
				if f.k == "chain_add" then c.add, c.most = f.s, math.max(f.most, c.s) elseif f.k == "chain_hold" then c.hold = f.s end
			end
		end
		k.chain = c
	end
	return k.chain or nil
end
local function gap(c, level)
	local s = 0
	for _, g in c.gaps do if level >= g.level then s = g.s end end
	return s
end
local function mark(x, base, tick, c, level, slice)
	local l = x.links[base]
	if not l then l = { lit = 0, last = 0, gap = 0, till = 0 }; x.links[base] = l end
	if tick < l.till then
		if not slice then l.till = math.max(math.min(l.till + c.add, math.max(l.till, tick + c.most)), tick + c.hold) end
		return
	end
	l.lit = if l.lit > 0 and tick <= l.last + l.gap then l.lit + 1 else 1
	l.last, l.gap = tick, if slice then c.share_s else gap(c, level)
	if l.lit >= c.n then l.lit, l.till, l.ammo = 0, tick + math.max(c.s, c.hold), nil end
end
function F.chain_kill(x, tick, p, base, level)
	local c = F.chain(p, base)
	if c then mark(x, base, tick, c, level, false) end
end
local function situation(f, k, who, row, crowd)
	local d = 1
	for _, fx in k.fx do
		local t = fx.k
		if t == "near" then
			local q = (R.f32(who + 0x10) - R.f32(f.hero + 0x10)) ^ 2 + (R.f32(who + 0x14) - R.f32(f.hero + 0x14)) ^ 2 + (R.f32(who + 0x18) - R.f32(f.hero + 0x18)) ^ 2
			if q <= fx.m * fx.m then d *= fx.x elseif fx.far > 0 and q > fx.far * fx.far then d *= fx.less end
		elseif t == "streak" then
			d *= 1 + (fx.x - 1) * (math.min(row, fx.n) - 1) / (fx.n - 1)
		elseif t == "crowd" then
			d *= 1 + (fx.x - 1) * (math.min(crowd, fx.n) - 1) / (fx.n - 1)
		elseif t == "nth" then
			if row % fx.n == 0 then d *= fx.x end
		elseif t == "wounded" then
			local b = block(f.hero)
			local h, all = if b then R.f32(b) else 0, if b then full(b) else 0
			if h > 0 and all > 0 then d *= fx.x - (fx.x - 1) * math.min(h / all, 1) end
		end
	end
	return d
end
local function own_hit(x, f, p, base, k, foe, who, damage, boss): (number, number)
	foe.row = if foe.base == base and f.tick <= foe.last + 50 then foe.row + 1 else 1
	foe.base, foe.last = base, f.tick
	local cr = x.crowd[base]
	if not cr then cr = { n = 0, last = -1000 }; x.crowd[base] = cr end
	cr.n = if f.tick <= cr.last + 100 then cr.n + 1 else 1
	cr.last = f.tick
	local d = damage * (if k then situation(f, k, who, foe.row, cr.n) else 1)
	if f.tick < x.rage_to then d *= 1 + x.rage end
	local l, c = x.links[base], F.chain(p, base)
	local hot = l ~= nil and f.tick < l.till
	if hot and c then d *= if boss then c.boss_x else c.x end
	if f.tick < foe.soft_to then d *= foe.soft end
	local marks = 0
	if k then
		for _, fx in k.fx do
			if fx.k == "mark" and (hot or not Fx.adds(fx)) and (fx.x >= foe.soft or f.tick >= foe.soft_to) then
				foe.soft, foe.soft_to, foe.soft_by = fx.x, f.tick + fx.s, fx
				marks = fx.most
			end
		end
	end
	return d, marks
end
function F.taken(x, f, lv, p, level_of, who, source, damage)
	local b = if damage > 0 and damage < math.huge then enemy(who) else nil
	local base = if b then p.family[R.u8(b + 0x17)] else nil
	if not b or not base then return damage end
	local run, set = Levels.run(lv, x.run), lv.boss
	local on = x.rebalanced or x.run > 0
	local share, refill = if on then set.share or 0 else 0, if on then set.refill or 0 else 0
	local seconds = if x.rebalanced then set.seconds or 0 else 0
	local class, foe = R.u16(who + 0xaa), x.foes[who]
	if not foe or foe.class ~= class then
		foe = { class = class, row = 0, base = -1, last = -1000, at = f.tick, budget = math.huge, lost = 0, marked = 0, soft = 0, soft_to = 0 }
		x.foes[who] = foe
	end
	local all, d, marks = full(b), damage, 0
	local boss = Perks.is_boss(p, all)
	if source ~= 0 then d, marks = own_hit(x, f, p, base, p.kits[base], foe, who, damage, boss) end
	d /= run.health
	if boss then
		if share > 0 then d = math.min(d, share * all) end
		if seconds > 0 then
			local second = all / seconds * Levels.reward(lv, level_of(base), x.run)
			foe.budget = math.min(foe.budget + second * (f.tick - foe.at) / Fx.TPS, math.max(second, share * all))
			foe.at = f.tick
			d = math.min(d, foe.budget)
			foe.budget -= d
		end
		foe.lost += d
		if refill > 0 and foe.lost >= refill * all then foe.lost -= refill * all; x.refills[#x.refills + 1] = who end
		local c = F.chain(p, base)
		if c and c.share > 0 then
			foe.marked += d
			while foe.marked >= c.share * all do
				foe.marked -= c.share * all
				mark(x, base, f.tick, c, level_of(base), true)
			end
		end
	end
	if marks > 0 then
		local l = {}
		for m, o in x.foes do if f.tick < o.soft_to then l[#l + 1] = { m = m, t = o.soft_to } end end
		if #l > marks then
			table.sort(l, function(a, c) return if a.t ~= c.t then a.t > c.t elseif (a.m == who) ~= (c.m == who) then a.m == who else a.m < c.m end)
			for i = marks + 1, #l do local o = x.foes[l[i].m]; o.soft, o.soft_to = 0, 0 end
		end
	end
	return d
end
function F.swallowed(x, tick, p)
	local k = p.kits[0x16]
	if not k then return end
	for _, fx in k.fx do
		if fx.k == "rage" then
			x.rage = math.min((if tick < x.rage_to then x.rage else 0) + fx.step, fx.x - 1)
			x.rage_to, x.rage_by = tick + fx.s, fx
		end
	end
end
function F.award(x, pay, level, p, who)
	if R.i16(who + 0xb2) < 0 or R.u8(who + 0xb1) >= 0x80 then return end
	local head, v = R.u32(who + 0x24), R.u32(who + 0x68)
	if head < 0x100000 or head > 0x1ffff00 or R.u8(head + 0x46) ~= 5 or v < 0x100000 or v > 0x1ffff00 then return end
	local b = R.u32(v)
	local base = if b >= 0x100000 and b < 0x1ffff00 then p.family[R.u8(b + 0x17)] else nil
	if not base then return end
	local worth = R.u16(who + 0xb6)
	-- Capture the same classification used for damage while the enemy block is still valid.
	local boss = Perks.is_boss(p, full(b))
	local amount = worth * (if x.run > 0 then Sites.per_map(pay, 0x284, 0x28c, level) else 1)
	x.paid[#x.paid + 1] = { who, base, worth, amount, boss }
end
function F.born(x, lv, who)
	local k = Levels.run(lv, x.run).damage
	local b = if k ~= 1 then enemy(who) else nil
	if not b then return end
	F.again(x)
	local class = R.u16(who + 0xaa)
	for a = b + 0x14, b + 0x16 do
		local was, r = R.u8(a), x.raised[a]
		if r and r[3] == who and r[4] == class and r[2] == was and r[1] ~= was then continue end
		x.raised[a] = { was, math.clamp(math.round(was * k), 0, 255), who, R.u16(who + 0xaa) }
		R.w8(a, x.raised[a][2])
	end
end
function F.settle(x)
	for a, r in x.raised do
		local v = if R.u16(r[3] + 0xaa) == r[4] then R.u32(r[3] + 0x68) else 0
		local b = if v >= 0x100000 and v < 0x1ffff00 and v % 4 == 0 then R.u32(v) else 0
		if a - b >= 0x14 and a - b <= 0x16 and R.u8(a) == r[2] then R.w8(a, r[1]) end
	end
	x.low = true
end
function F.again(x)
	if not x.low then return end
	x.low = false
	for a, r in x.raised do
		local b = if R.u16(r[3] + 0xaa) == r[4] then enemy(r[3]) else nil
		if b and a - b >= 0x14 and a - b <= 0x16 and R.u8(a) == r[1] then R.w8(a, r[2]) else x.raised[a] = nil end
	end
end
function F.chains_end(x, tick, p)
	for base, l in x.links do
		local c = F.chain(p, base)
		if not c then x.links[base] = nil; continue end
		if l.lit > 0 and tick > l.last + l.gap then l.lit = 0 end
		if tick < l.till and c.free then
			local at = R.AMMO + 4 * base
			local have = R.u32(at)
			if have == R.NONE or R.u8(R.OWNED + base) == 0 then l.ammo = nil; continue end
			local keep = math.max(l.ammo or have, have)
			if have ~= R.NONE and keep > have then R.w32(at, keep) end
			l.ammo = keep
		else
			l.ammo = nil
		end
		if l.lit == 0 and tick >= l.till then x.links[base] = nil end
	end
end
function F.now(x, tick, p, base): any
	local c = F.chain(p, base)
	if not c then return nil end
	local l = x.links[base] or { lit = 0, last = 0, gap = 0, till = 0 }
	return { lit = l.lit, need = c.n, gap_left = if l.lit > 0 then math.max(l.last + l.gap - tick, 0) / Fx.TPS else 0, left = math.max(l.till - tick, 0) / Fx.TPS }
end
return F
