--!strict
local R, World, Suck, Perks = require("ram"), require("world"), require("suck"), require("perks")
local Z = {}
Z.omni = omni :: any
local TPS = 50
Z.HEALTH, Z.FULL, Z.BOLTS = 0x1a7430, 0x142668, 0x142660
local PAD, KEYS = 0x1a5df0, 0x1d52fc
local ZONES, TASKS = 24, 64
local ON = { shot = {}, round = {}, damage = {}, hit = {}, kill = {}, ended = { role = "s" }, born = { role = "s" }, tick = {}, broken = {}, hurt = {}, swallowed = {}, caught = {}, healed = {}, sick = {}, cured = {} }
local IF = { near = "n", far = "n", below = "n", hero_below = "n", boss = "b", held = "b", firing = "n", round = "t", alone = "n", crowd = "t", kills = "t", alive = "t",
	pause = "n", each = "n", from = "s", row = "n", ammo = "n", fresh = "b", turned = "b", trigger = "n", store = "t", sick = "b", shot = "b", dead = "b", missed = "n", by = "t" }
local DO = {
	more = { x = "n!", by = "s" },
	blast = { m = "n!", x = "n!", of = "s", at = "s", n = "n", less = "n", wait = "n", line = "b", skip = "b", row = "t", again = "t", hold = "n", slow = "n", most = "n", ahead = "n" },
	chain = { m = "n!", x = "n!", n = "n!", of = "s", at = "s", keep = "n", line = "b", most = "n" },
	zone = { m = "n!", x = "n!", s = "n!", every = "n!", of = "s", at = "s", follow = "b", max = "n", once = "b", hold = "n", slow = "n", high = "n", wait = "n", line = "b", ahead = "n", infect = "n", uses = "n" },
	infect = { x = "n", m = "n", n = "n", at = "s", skip = "b" }, ill = { x = "n", s = "n", keep = "n" },
	hold = { s = "n!", m = "n", at = "s", n = "n", skip = "b" }, slow = { s = "n!", m = "n", at = "s", n = "n", skip = "b" },
	burn = { x = "n!", s = "n!" }, unstore = { n = "n!" },
	push = { m = "n!", s = "n", to = "s", reach = "n", n = "n", at = "s" },
	refund = { n = "n", crate = "b", weapon = "s" }, pay = { n = "n!" }, bolts = { n = "n!" }, health = { n = "n", x = "n" },
	block = { x = "n", unit = "s", reach = "n", store = "b" },
	record = { at = "n!", x = "n!" },
	word = { at = "n!", type = "s!", add = "n", x = "n", set = "n", state = "n", least = "n" },
	turn = { deg = "n!", rate = "n", reach = "n!", cone = "n" },
	wait = { s = "n!", reach = "n", most = "n" },
	move = { v = "n!", to = "s!", stop = "n" },
	shot = { make = "s!", x = "n!", n = "n", fan = "n", side = "n", size = "n" },
}
local OF = { hit = 1, amount = 1, health = 1, swallowed = 1 }
local AT = { event = 1, hero = 1, wall = 1 }
local WHERE = { ended = 1, born = 1 }
local THING = { word = 1, turn = 1, wait = 1, move = 1 }
local FROM = { shot = 1, born = 1 }
local MAKE = { n60 = { 0x360b20, "u32(u32,u32,u32,i32,i32,f32,f32)" }, rocket = { 0x39d458, "u32(u32,u32,u32,i32,u32)" }, rift = { 0x37a1c0, "u32(u32,u32,u32,f32)" },
	suck = { 0x39c328, "u32(u32,i32,u32,u32,i32,i32)" }, dome = { 0x2faff8, "u32(u32,u32,u32,i32,i32,i32,i32,i32,f32)" } }
local GUN = 0x1a5de0
Z.SWITCH = require("data/calls") :: any
function Z.calls(make): boolean
	if not (Z.SWITCH.all or Z.SWITCH[make]) then return false end
	local o = Z.omni
	local ok, yes = pcall(function() return o.has("omni.call") and o.fn ~= nil and o.with_stack ~= nil end)
	return ok and yes == true
end
local OTHER = { damage = 1, hit = 1, kill = 1 }
local TYPES = { u8 = 1, u16 = 1, i16 = 1, u32 = 1, f32 = 1 }
Z.ON, Z.IF, Z.DO = ON, IF, DO
local function fail(t) error("rule: " .. t, 0) end
local function fields(what, t, allow, skip)
	for k, v in t do
		if skip[k] then continue end
		local a = allow[k]
		if not a then fail(what .. ' has no "' .. tostring(k) .. '"') end
		local want = ({ n = "number", b = "boolean", s = "string", t = "table" })[string.sub(a, 1, 1)]
		if type(v) ~= want or (want == "number" and not (v > -1e6 and v < 1e6)) then fail(what .. "." .. k .. " is no " .. want) end
	end
	for k, a in allow do if string.sub(a, 2) == "!" and t[k] == nil then fail(what .. ' needs "' .. k .. '"') end end
end
local HEAD = { on = 1, ["if"] = 1, ["do"] = 1, every = 1, per = 1, other = 1, instead = 1, cost = 1 }
local function ticks(v) return math.max(0, math.round(v * TPS)) end
local function read_action(a, on)
	local allow = DO[a.a]
	if not allow then fail('no action "' .. tostring(a.a) .. '"') end
	fields(a.a, a, allow, { a = 1 })
	if a.of and not OF[a.of] then fail('of "' .. a.of .. '"') end
	if a.at and type(a.at) == "string" and not AT[a.at] then fail('at "' .. a.at .. '"') end
	if a.at == "wall" and a.a ~= "blast" then fail("at wall only for a blast") end
	if a.of == "amount" and on ~= "hit" then fail("of = amount only after hit") end
	if a.of == "swallowed" and on ~= "broken" and on ~= "swallowed" then fail("of = swallowed only for the shield") end
	if a.a == "more" and on ~= "damage" then fail("more only with on = damage") end
	if a.a == "burn" and on ~= "hit" then fail("burn only after hit") end
	if a.a == "health" and not (a.n or (a.x and on == "healed")) then fail("health needs n, or x after healed") end
	if a.a == "ill" and on ~= "sick" then fail("ill only after sick") end
	if on == "damage" and a.a ~= "more" then fail("with on = damage only more") end
	if a.a == "block" and on ~= "hurt" then fail("block only with on = hurt") end
	if a.a == "record" and on ~= "tick" then fail("record only with on = tick") end
	if a.a == "shot" and not (FROM[on] and MAKE[a.make] and a.make ~= "dome" and (a.n or 1) <= 4) then fail("shot: only after shot and born, with a known make") end
	if a.a == "move" and a.to ~= "hero" and a.to ~= "enemy" then fail("move: to") end
	if THING[a.a] and on ~= "born" then fail(a.a .. " only with on = born") end
	if a.a == "word" and (not TYPES[a.type] or a.at % (if a.type == "u8" then 1 elseif a.type == "u16" or a.type == "i16" then 2 else 4) ~= 0) then fail("word: type or place") end
	if a.a == "record" and (a.at % 4 ~= 0 or a.at < 0 or a.at > 0xec) then fail("record: place") end
	if a.a == "refund" and not (a.n or a.crate) then fail("refund needs n or crate") end
	if a.a == "zone" and a.every < 0.16 then fail("the game takes one hit per object in 8 ticks: every >= 0.16") end
	local o = table.clone(a)
	for _, k in { "s", "wait", "every", "hold", "slow" } do if type(o[k]) == "number" then o[k] = ticks(o[k]) end end
	if o.a == "push" then o.s = o.s or 10 end
	if o.row then o.row = { n = o.row.n, step = o.row.step, s = ticks(o.row.s or 0) } end
	if o.again then o.again = { n = o.again.n, s = ticks(o.again.s) } end
	return o
end
function Z.read(j): any
	if type(j.rules) ~= "table" or #j.rules == 0 then fail("no rules") end
	local out = { k = "rule", rules = {}, adds = j.adds == true, say = j.say }
	for i, r in j.rules do
		if not ON[r.on] then fail('no trigger "' .. tostring(r.on) .. '"') end
		for k in r do if not HEAD[k] and not ON[r.on][k] then fail(r.on .. ' has no "' .. tostring(k) .. '"') end end
		if WHERE[r.on] and not r.role then fail(r.on .. " needs role") end
		if r.every and not (r.every >= 2 and r.every % 1 == 0) then fail("every is no whole number above 1") end
		if (r.instead or r.cost) and r.on ~= "shot" then fail("instead and cost only with on = shot") end
		if r.instead and r["if"] then fail("instead takes no condition: the hits land before it could be asked") end
		if r.other and not OTHER[r.on] then fail("other only with damage, hit, kill") end
		if r.per and not (r.on == "swallowed" and r.per > 0) then fail("per only with on = swallowed") end
		if type(r["do"]) ~= "table" or #r["do"] == 0 then fail("nothing to do") end
		local c = table.clone(r["if"] or {})
		fields("if", c, IF, {})
		for _, k in { "firing", "pause", "each", "trigger", "missed" } do if c[k] then c[k] = ticks(c[k]) end end
		if c.row and r.on ~= "damage" then fail("row only with on = damage") end
		if c.turned ~= nil and r.on ~= "damage" then fail("turned only with on = damage") end
		if c.from and r.on ~= "damage" then fail("from only with on = damage") end
		if (c.shot ~= nil or c.dead ~= nil) and r.on ~= "cured" and r.on ~= "sick" then fail("shot and dead only with sick and cured") end
		if c.by and not (type(c.by.role) == "string" and type(c.by.m) == "number") then fail("by needs role and m") end
		if c.kills then c.kills = { n = c.kills.n, s = ticks(c.kills.s) } end
		local acts = {}
		for n, a in r["do"] do acts[n] = read_action(a, r.on) end
		local pays = 0
		for _, a in acts do if a.a == "pay" then pays += a.n end end
		out.rules[i] = { pays = pays, on = r.on, role = r.role, every = r.every, per = r.per, other = r.other == true, instead = r.instead == true, cost = r.cost or 0, when = c, acts = acts }
	end
	-- A perk that asks for more ammo with every shot does something only for a shot that paid for it.
	local payer
	for _, r in out.rules do if r.on == "shot" and r.pays > 0 and not r.every and not r.instead then payer = r end end
	for _, r in out.rules do if payer and r.on ~= "shot" then r.payer = payer end end
	return out
end
function Z.join(effects, all): any
	local function there(v): boolean
		for _, r in v.rules do for _, a in r["do"] do if a.a == "shot" and not Z.calls(a.make) then return false end end end
		return true
	end
	local e = table.clone(effects)
	e.cells, e.decisions = table.clone(e.cells or {}), table.clone(e.decisions or {})
	for id, w in all do
		for _, part in { "cells", "decisions" } do
			for k, v in w[part] or {} do
				local key = id .. "/" .. k
				if not e[part][key] and there(v) then
					local o = table.clone(v)
					o.k = "rule"
					e[part][key] = o
				end
			end
		end
	end
	return e
end
function Z.new(all, stats, host): any
	local things = {}
	for id, w in all do
		for role, l in w.things or {} do
			for _, c in l.class do things[c] = { base = stats[id].base, role = role, hand = l.hand } end
		end
	end
	local base = {}
	for id, s in stats do base[id] = s.base end
	local r = { things = things, base = base, host = host, live = {}, w = World.new(), kits = nil, on = {}, count = {}, cool = {}, asleep = true, tick = nil, level = nil, hooked = false }
	Z.forget(r)
	return r
end
local function clear(r)
	r.zones, r.tasks, r.pushes, r.turns, r.waits, r.moves, r.made, r.again, r.due, r.fire, r.kills, r.rows, r.mute = {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}
	r.domes, r.late, r.ill, r.ill_new, r.pending, r.bill = {}, nil, {}, true, {}, {}
	r.ammo, r.each, r.health, r.charge, r.swallowed, r.still, r.casts = {}, {}, nil, 0, 0, {}, 0
end
function Z.forget(r)
	Z.settle(r)
	r.words, r.now = {}, r.now or 0
	clear(r)
	World.forget(r.w)
end
local TYPE_R = { u8 = R.u8, u16 = R.u16, i16 = R.i16, u32 = R.u32, f32 = R.f32 }
local TYPE_W = { u8 = R.w8, u16 = R.w16, i16 = R.w16, u32 = R.w32, f32 = R.wf }
local function undo(r)
	for i = #(r.still or {}), 1, -1 do
		local u = r.still[i]
		if R.u32(u[1]) == u[3] then R.w32(u[1], u[2]) end
	end
	r.still = {}
end
function Z.settle(r)
	undo(r)
	for _, u in r.words or {} do
		if u.ours and R.u16(u.m + 0xaa) == u.class and TYPE_R[u.type](u.a) == u.new then TYPE_W[u.type](u.a, u.old) end
		u.ours = false
	end
end
-- What was given back ends at once: whatever still runs, waits or flies for a rule that no kit has any more. The rules are the data's own tables,
-- so one that stays in the kit is the same one.
local function drop(r)
	local live = r.live
	for _, name in { "zones", "tasks", "pending" } do
		local left = {}
		for _, o in r[name] do if live[o.rule] then left[#left + 1] = o end end
		r[name] = left
	end
	for _, name in { "turns", "waits", "moves", "pushes" } do
		for m, o in r[name] do if not live[o.rule] then r[name][m] = nil end end
	end
	for i = #r.words, 1, -1 do
		local u = r.words[i]
		if live[u.rule] then continue end
		if u.ours and R.u16(u.m + 0xaa) == u.class and TYPE_R[u.type](u.a) == u.new then TYPE_W[u.type](u.a, u.old) end
		table.remove(r.words, i)
	end
	for _, o in r.ill do if o.keep and not live[o.rule] then o.keep = nil end end
	for i = #r.again, 1, -1 do if not live[r.again[i][6]] then table.remove(r.again, i) end end
	if r.asleep then r.due, r.late, r.made, r.domes = {}, nil, {}, {} end
end
-- A new enemy in the place of an old one.
function Z.born(r, who)
	r.due[who], r.ill[who], r.pushes[who] = nil, nil, nil
	for _, l in r.each do l[who] = nil end
	for _, z in r.zones do
		if z.on == who then z.till = 0 end
		z.seen[who] = nil
	end
	local l = r.late or {}
	for i = #l, 1, -1 do if l[i].who == who then table.remove(l, i) end end
end
local function set(r, p)
	r.live = {}
	r.kits, r.on, r.asleep = table.clone(p.kits), {}, true
	r.watch_ill = false
	local need = {}
	for base, k in p.kits do
		for _, fx in k.fx do
			if fx.k ~= "rule" then continue end
			r.asleep = false
			for _, rule in fx.rules do
				r.live[rule] = true
				local l = r.on[rule.on]
				if not l then l = {}; r.on[rule.on] = l end
				l[#l + 1] = { base = base, rule = rule }
				local c = rule.when
				for _, role in { rule.role or "", c.from or "", if c.alive then c.alive.role else "", if c.by then c.by.role else "" } do need[base .. role] = true end
				if rule.on == "sick" or rule.on == "cured" or c.missed then r.watch_ill = true end
				for _, a in rule.acts do
					if a.unit then need[base .. a.unit] = true end
					if a.a == "infect" or a.infect then r.watch_ill = true end
				end
			end
		end
	end
	local roles = {}
	for c, o in r.things do if need[o.base .. o.role] then roles[c] = o end end
	World.set(r.w, roles)
	drop(r)
end
local function ptr(a) return a >= 0x100000 and a < 0x1ffff00 and a % 4 == 0 end
local function block(m): number?
	if R.u8(m + 0x20) >= 0xfd or bit32.band(R.u16(m + 0x34), 0x20) == 0 then return nil end
	local v = R.u32(m + 0x68)
	local d = if ptr(v) then R.u32(v) else 0
	return if ptr(d) then d else nil
end
local function enemy(m): number?
	local head = R.u32(m + 0x24)
	return if ptr(head) and R.u8(head + 0x46) == 5 then block(m) else nil
end
local function full(b) return math.max(R.i16(b + 4), 0) end
local function spots(f) return f.near or Perks.spots(f.places, f) end
local function by_d(a, b) return if a.d ~= b.d then a.d < b.d else a.m < b.m end
-- `any`: the order does not count.
local function around(f, x, y, z, far, but, any: boolean?): { any }
	local out, n, most = {}, 0, far * far
	for _, t in spots(f) do
		local d = (t.x - x) ^ 2 + (t.y - y) ^ 2 + (t.z - z) ^ 2
		if d > most or (but and but[t.m]) then continue end
		n += 1
		out[n], t.d = t, d
	end
	if n > 1 and not any then table.sort(out, by_d) end
	return out
end
local function how_many(f, x, y, z, far, but): number
	local n, most = 0, far * far
	for _, t in spots(f) do
		if (t.x - x) ^ 2 + (t.y - y) ^ 2 + (t.z - z) ^ 2 <= most and not (but and but[t.m]) then n += 1 end
	end
	return n
end
-- The nearest one that `fits`.
local function nearest(f, x, y, z, far, but, fits): any
	local out = {}
	while true do
		local best, d = nil :: any, far * far
		for _, t in spots(f) do
			local q = (t.x - x) ^ 2 + (t.y - y) ^ 2 + (t.z - z) ^ 2
			if q > d or (but and but[t.m]) or out[t.m] or (best and q == d and t.m > best.m) then continue end
			best, d = t, q
		end
		if not best or fits(best) then return best end
		out[best.m] = true
	end
end
local function free(r, x, y, z, u, v, w): boolean
	if (x - u) ^ 2 + (y - v) ^ 2 + (z - w) ^ 2 < 0.01 then return true end
	if not r.host.cast or r.casts >= 40 then return r.host.cast == nil end
	r.casts += 1
	return r.host.cast(x, y, z + 1, u, v, w + 1) == false
end
local function owe(r, t, base, amount)
	if not (amount > 0 and amount < 1e7) then return end
	local d = r.due[t.m]
	if not d or d.class ~= R.u16(t.m + 0xaa) then d = { class = R.u16(t.m + 0xaa), by = {} }; r.due[t.m] = d end
	d.by[base] = (d.by[base] or 0) + amount
end
local function pay_due(r, s, p)
	if s.ring_head == 0 then r.due = {}; return end
	for m, d in r.due do
		local b = if R.u16(m + 0xaa) == d.class then enemy(m) else nil
		if not b or R.f32(b) <= 0 then r.due[m] = nil; continue end
		if R.u8(m + 0xa8) ~= 0xff then continue end
		local i = R.u32(s.ring_head + 0x14)
		if i > 63 or Perks.busy(s, i) then return end
		local base, amount = next(d.by)
		if not base then r.due[m] = nil; continue end
		local a = s.ring + 0x40 * i
		for o = 0, 0x3c, 4 do R.w32(a + o, 0) end
		R.w32(a + 0x24, 0x10000)
		R.wf(a + 0x2c, amount); R.wf(a + 0x34, amount)
		R.w32(a + 0x38, m)
		R.w8(b + 0x17, base)
		R.w8(m + 0xa8, i)
		R.w32(s.ring_head + 0x14, (i + 1) % 64)
		p.ours[m] = true
		d.by[base] = nil
	end
end
local GOO = 0x37
Z.LATE = 1024
local NEVER = { [0x189b] = 1, [0x1bc3] = 1, [0x1d86] = 1, [0x188a] = 1, [0x1886] = 1 }
local function ill(b): boolean return R.u8(b + 0x2f) == 1 and R.u32(b + 0x38) > 0 end
local function infect(r, p, t, x): boolean
	if ill(t.b) or r.goo <= 0 or R.f32(t.b) <= 2 or R.i16(t.b + 6) ~= 0 or NEVER[R.u16(t.m + 0xaa)] or full(t.b) >= p.boss then return false end
	R.w8(t.b + 0x2f, 1)
	R.w32(t.b + 0x38, math.clamp(math.floor(600 * r.goo / R.f32(t.b) * x), 1, 30000))
	r.ill[t.m] = { m = t.m, b = t.b, class = R.u16(t.m + 0xaa), x = t.x, y = t.y, z = t.z, shot = false }
	return true
end
local function held(f, p, t, still, slow, by)
	if p.boss and full(t.b) >= p.boss then return end
	local h = p.holds[t.m]
	local class = R.u16(t.m + 0xaa)
	if not h or h.class ~= class then h = { class = class, still = 0, slow = 0, ready = 0, keep = 0, hits = 0 }; p.holds[t.m] = h end
	if still then h.still, h.by_still = math.max(h.still, f.tick + still), by end
	if slow then h.slow, h.by_slow = math.max(h.slow, f.tick + slow), by end
end
local function hero_health() return R.u32(Z.HEALTH), math.max(R.u32(Z.FULL), 1) end
local function kills_in(r, base, f, s)
	local n = 0
	for _, t in r.kills[base] or {} do if r.now - t <= s then n += 1 end end
	return n
end
local function under_way(r, base): number
	local was, now = r.ammo[base], R.u32(R.AMMO + 4 * base)
	return if was and was ~= R.NONE and now < was then was - now else 0
end
local function rounds(r, f, base): number
	local x, n = r.fire[base], under_way(r, base)
	if not x or (n > 0 and r.now - x.last > x.gap) then return n end
	return x.n + (if r.shot_at == r.now then 0 else n)
end
local function inside(p, take): (number, number)
	if not p then return 0, 0 end
	local limit, n = math.min(R.u32(p.limit), Suck.ROOM), 0
	for i = limit - 1, 0, -1 do
		local a = p.inside + 4 * i
		if R.u32(a) == 0 then continue end
		if take > 0 then take -= 1; R.w32(a, 0) else n += 1 end
	end
	return n, limit
end
local function fits(r, f, p, e, c): boolean
	local base = e.base
	if e.rule.payer and r.bill[base] and not r.bill[base].paid[e.rule.payer] then return false end
	if c.held ~= nil and (f.in_hand == base) ~= c.held then return false end
	if c.near or c.far then
		local q = (e.x - R.f32(f.hero + 0x10)) ^ 2 + (e.y - R.f32(f.hero + 0x14)) ^ 2 + (e.z - R.f32(f.hero + 0x18)) ^ 2
		if (c.near and q > c.near * c.near) or (c.far and q <= c.far * c.far) then return false end
	end
	if e.b then
		local all = full(e.b)
		if c.boss ~= nil and (all > 0 and all >= p.boss) ~= c.boss then return false end
		if c.below and not (all > 0 and R.f32(e.b) < c.below * all) then return false end
		if c.fresh and not (all > 0 and R.f32(e.b) >= all - 0.5) then return false end
	elseif c.boss ~= nil or c.below or c.fresh then return false end
	if c.hero_below then
		local h, all = hero_health()
		if h >= c.hero_below * all then return false end
	end
	local x = r.fire[base]
	if c.firing and not (x and r.now - x.last <= x.gap and r.now - x.from >= c.firing) then return false end
	if c.round then
		local n = rounds(r, f, base)
		if n < (c.round.from or 1) or n > (c.round.to or math.huge) then return false end
	end
	if c.trigger and not (r.down and r.now - r.down >= c.trigger) then return false end
	if c.store then
		local n, limit = inside(r.store, 0)
		if n < (c.store.least or 0) or n > (c.store.most or 999) or n < (c.store.share or 0) * limit then return false end
	end
	if c.turned ~= nil then
		local t = if e.source then r.turns[e.source] else nil
		if (t ~= nil and t.left < t.a.deg) ~= c.turned then return false end
	end
	if c.ammo and R.u32(R.AMMO + 4 * base) > c.ammo then return false end
	if c.alone and how_many(f, e.x, e.y, e.z, c.alone, if e.who then { [e.who] = true } else nil) > 0 then return false end
	if c.crowd and how_many(f, e.x, e.y, e.z, c.crowd.m, nil) < c.crowd.n then return false end
	if c.kills and kills_in(r, base, f, c.kills.s) < c.kills.n then return false end
	if c.alive then
		local n = #World.alive(r.w, base, c.alive.role)
		if n < (c.alive.least or 0) or n > (c.alive.most or math.huge) then return false end
	end
	if c.from then
		local t = if e.source then r.w.by[e.source] else nil
		if not t or t.role ~= c.from then return false end
	end
	if c.sick ~= nil and (e.b ~= nil and ill(e.b)) ~= c.sick then return false end
	if c.shot ~= nil and e.shot ~= c.shot then return false end
	if c.dead ~= nil and (e.dead == true) ~= c.dead then return false end
	if c.missed and r.now - (r.sick_at or -9999) < c.missed then return false end
	if c.by then
		local ok = false
		for _, t in r.w.by do if t.base == base and t.role == c.by.role and (t.x - e.x) ^ 2 + (t.y - e.y) ^ 2 + (t.z - e.z) ^ 2 <= c.by.m ^ 2 then ok = true; break end end
		if not ok then return false end
	end
	if c.row and not (e.row and e.row % c.row == 0) then return false end
	if c.pause and r.now < (r.cool[e.rule] or 0) then return false end
	if c.each and e.who then
		local l = r.each[e.rule]
		if l and r.now < (l[e.who] or 0) then return false end
	end
	if c.pause then r.cool[e.rule] = r.now + c.pause end
	if c.each and e.who then
		r.each[e.rule] = r.each[e.rule] or {}
		r.each[e.rule][e.who] = r.now + c.each
	end
	return true
end
local function worth(r, p, e, a, t): number
	local k = p.kits[e.base]
	if a.of == "amount" then return (e.amount or 0) * a.x end
	if a.of == "health" then return (if e.b then full(e.b) else 0) * a.x * p.scale end
	if a.of == "swallowed" then return (e.amount or 0) * a.x end
	return if k then k.hit * k.direct * a.x else 0
end
local function place(f, e, a)
	if a.at == "wall" then
		local x, y, z, u, v = R.f32(f.hero + 0x10), R.f32(f.hero + 0x14), R.f32(f.hero + 0x18), R.f32(f.hero + 0xc0), R.f32(f.hero + 0xc4)
		local l, d = math.max(math.sqrt(u * u + v * v), 1e-3), a.ahead or 32
		if not f.cast then return nil :: any, 0, 0 end
		local hit, wx, wy = f.cast(x, y, z + 1, x + u / l * d, y + v / l * d, z + 1)
		if not hit or type(wx) ~= "number" or type(wy) ~= "number" then return nil :: any, 0, 0 end
		return wx - u / l * 0.3, wy - v / l * 0.3, z
	end
	if a.ahead then
		local u, v = R.f32(f.hero + 0xc0), R.f32(f.hero + 0xc4)
		local l = math.max(math.sqrt(u * u + v * v), 1e-3)
		return R.f32(f.hero + 0x10) + u / l * a.ahead, R.f32(f.hero + 0x14) + v / l * a.ahead, R.f32(f.hero + 0x18)
	end
	if a.at == "hero" or not e.x then return R.f32(f.hero + 0x10), R.f32(f.hero + 0x14), R.f32(f.hero + 0x18) end
	return e.x, e.y, e.z
end
local fns, logged = {}, 0
local function say(t) if logged < 40 then logged += 1; pcall(function() Z.omni.log("[mastery] calls " .. t) end) end end
local function count(t) local n = 0; for _ in t do n += 1 end; return n end
local function call(r, make, room, go, done, tries: number?, rule: any?)
	local ok, o = pcall(function()
		local fn = fns[make] or Z.omni.fn(MAKE[make][1], MAKE[make][2])
		fns[make] = fn
		return Z.omni.with_stack(room, function(at) return go(fn, at) end)
	end)
	if ok then
		if type(o) ~= "number" or not ptr(o) then say(make .. ": no room"); return end
		say(string.format("%s: object 0x%x class 0x%x", make, o, R.u16(o + 0xaa)))
		if done then done(o) end
	elseif (tries or 1) < 4 and #r.again < 16 then
		r.again[#r.again + 1] = { make, room, go, done, (tries or 1) + 1, rule }
	else say(make .. ": refused: " .. tostring(o)) end
end
Z.DOME = 1
local function dome(r, x, y, z, m, rule)
	if m < 2 or not Z.calls("dome") then return end
	for i = #r.domes, 1, -1 do if r.now >= r.domes[i] then table.remove(r.domes, i) end end
	if #r.domes >= 6 then return end
	r.domes[#r.domes + 1] = r.now + 13
	call(r, "dome", 48, function(fn, at)
		for i, w in { x, y, z + 0.5, 0, 0, 0, 0, 0 } do R.wf(at + 4 * i - 4, w) end
		return fn(0, at, at + 16, 13, 255, 160, 60, 0x20, m * Z.DOME)
	end, nil, nil, rule)
end
local function blast(r, f, p, e, a, x, y, z)
	local but = if a.skip and e.who then { [e.who] = true } else nil
	local n, amount = 0, worth(r, p, e, a)
	if amount > 0 then dome(r, x, y, z, a.m, e.rule) end
	local function strike(t): boolean
		if a.line and not free(r, x, y, z, t.x, t.y, t.z) then return false end
		n += 1
		owe(r, t, e.base, if a.most then math.min(amount, a.most * p.kits[e.base].hit) else amount)
		if a.hold or a.slow then held(f, p, t, a.hold, a.slow, e.rule) end
		if a.less then amount *= a.less end
		return true
	end
	if a.n == 1 then nearest(f, x, y, z, a.m, but, strike); return end
	for _, t in around(f, x, y, z, a.m, but, not (a.n or a.line or a.less)) do
		if n >= (a.n or math.huge) then break end
		strike(t)
	end
end
local function task(r, at, rule, go) if #r.tasks < TASKS then r.tasks[#r.tasks + 1] = { at = at, rule = rule, go = go } end end
local ACT = {}
function ACT.blast(r, f, p, e, a)
	local x, y, z = place(f, e, a)
	if not x then return end
	if not a.wait and not a.row and not a.again then blast(r, f, p, e, a, x, y, z); return end
	local dx, dy = x - R.f32(f.hero + 0x10), y - R.f32(f.hero + 0x14)
	local len = math.sqrt(dx * dx + dy * dy)
	if len < 0.1 then dx, dy, len = 1, 0, 1 end
	local row, again = a.row or { n = 1, step = 0, s = 0 }, a.again or { n = 1, s = 0 }
	for i = 0, row.n - 1 do
		for j = 0, again.n - 1 do
			local u, v = x + dx / len * row.step * i, y + dy / len * row.step * i
			task(r, r.now + (a.wait or 0) + i * row.s + j * again.s, e.rule, function(now) if p.kits[e.base] then blast(r, now, p, e, a, u, v, z) end end)
		end
	end
end
function ACT.chain(r, f, p, e, a)
	local x, y, z = place(f, e, a)
	local but, amount = {}, worth(r, p, e, a)
	if e.who then but[e.who] = true end
	for _ = 1, a.n do
		local t = nearest(f, x, y, z, a.m, but, function(t) return not a.line or free(r, x, y, z, t.x, t.y, t.z) end)
		if not t then return end
		but[t.m] = true
		owe(r, t, e.base, amount)
		x, y, z = t.x, t.y, t.z
		amount *= a.keep or 1
	end
end
function ACT.zone(r, f, p, e, a)
	local x, y, z = place(f, e, a)
	local mine = 0
	for _, o in r.zones do if o.a == a and r.now < o.till then mine += 1 end end
	if mine >= (a.max or ZONES) or #r.zones >= ZONES then
		for i, o in r.zones do if mine < (a.max or ZONES) or o.a == a then table.remove(r.zones, i); break end end
	end
	local from = r.now + (a.wait or 0)
	r.zones[#r.zones + 1] = { a = a, rule = e.rule, base = e.base, x = x, y = y, z = z, next = from, till = from + a.s, amount = worth(r, p, e, a), seen = {}, uses = a.uses or math.huge,
		on = if a.follow then (if a.at == "hero" then f.hero else e.who) else nil, class = if a.follow and e.who then R.u16(e.who + 0xaa) else nil }
end
local function targets(f, e, a)
	if a.m == nil and not a.reach then
		if not (e.who and e.b) then return {} end
		return { { m = e.who, b = e.b, x = e.x, y = e.y, z = e.z } }
	end
	local x, y, z = place(f, e, a)
	local l = around(f, x, y, z, a.reach or a.m, if a.skip and e.who then { [e.who] = true } else nil)
	for i = #l, (a.n or #l) + 1, -1 do l[i] = nil end
	return l
end
function ACT.infect(r, f, p, e, a)
	local n = 0
	for _, t in targets(f, e, { m = a.m, at = a.at, skip = a.skip }) do
		if n >= (a.n or math.huge) then break end
		if infect(r, p, t, a.x or 1) then n += 1 end
	end
end
function ACT.ill(r, _, p, e, a)
	local o = r.ill[e.who]
	if not o or not e.b then return end
	R.w32(e.b + 0x38, math.clamp(math.floor(R.u32(e.b + 0x38) * (a.x or 1) + (a.s or 0)), 1, 30000))
	if not a.keep or full(e.b) >= p.boss then return end
	o.keep = r.now
	o.rule = e.rule
	local n, old = 0, o
	for _, q in r.ill do if q.keep then n += 1; if q.keep < old.keep then old = q end end end
	if n > a.keep then old.keep = nil end
end
function ACT.hold(r, f, p, e, a) for _, t in targets(f, e, a) do held(f, p, t, a.s, nil, e.rule) end end
function ACT.slow(r, f, p, e, a) for _, t in targets(f, e, a) do held(f, p, t, nil, a.s, e.rule) end end
function ACT.push(r, f, p, e, a)
	local hx, hy = R.f32(f.hero + 0x10), R.f32(f.hero + 0x14)
	local ox, oy = hx, hy
	if a.to == "out" then ox, oy = place(f, e, a) end
	local l = if a.reach then targets(f, e, a) else targets(f, e, { a = a.a })
	for _, t in l do
		if full(t.b) >= p.boss or R.f32(t.b) <= 0 then continue end
		local dx, dy, m = t.x - ox, t.y - oy, a.m
		local len = math.sqrt(dx * dx + dy * dy)
		if len < 0.05 then continue end
		if a.to == "hero" then dx, dy, m = -dx, -dy, math.min(m, math.max(len - 1.5, 0)) end
		if m <= 0 then continue end
		r.pushes[t.m] = { rule = e.rule, class = R.u16(t.m + 0xaa), dx = dx / len * m / a.s, dy = dy / len * m / a.s, left = a.s, step = m / a.s }
	end
end
function ACT.refund(r, f, p, e, a)
	local base = if a.weapon == "hand" then f.in_hand elseif a.weapon then r.base[a.weapon] else e.base
	if not base then return end
	local rec = f.items + R.RECORD * R.u8(R.CURRENT + base)
	local at, cap = R.AMMO + 4 * base, R.u16(rec + 0x8a)
	local have, n = R.u32(at), if a.crate then R.u16(rec + 0x88) else a.n
	if R.u8(R.OWNED + base) ~= 0 and have < cap then R.w32(at, math.min(have + n, cap)) end
end
function ACT.pay(r, f, p, e, a)
	local at = R.AMMO + 4 * e.base
	local have = R.u32(at)
	if have ~= R.NONE then R.w32(at, math.max(have - a.n, 0)) end
end
function ACT.bolts(r, _, _, _, a)
	local have = R.u32(Z.BOLTS)
	if have < 0x7f000000 then R.w32(Z.BOLTS, have + a.n) end
end
function ACT.health(r, _, _, e, a)
	local h, all = hero_health()
	local n = a.n
	if not n then
		local sum = (r.count[a] or 0) + e.amount * math.abs(a.x)
		n = math.floor(sum)
		r.count[a] = sum - n
		if a.x < 0 then n = -n end
	end
	if h > 0 and (h < all or n < 0) then R.w32(Z.HEALTH, math.clamp(h + n, 1, math.max(all, h))) end
end
function ACT.unstore(r, _, _, _, a) inside(r.store, a.n) end
function ACT.burn(r, f, p, e, a)
	local n = math.min(math.max(a.s // 25, 1), math.floor(a.x * e.amount))
	if not e.dead and n > 0 and not p.burns[e.who] then p.burns[e.who] = { class = R.u16(e.who + 0xaa), next = f.tick + 25, left = n, each = a.x * e.amount / n, by = e.rule } end
end
local function in_state(t, a): boolean
	local v = R.u32(t.m + 0x68)
	return ptr(v) and (not a.state or R.u8(t.m + 0x20) == a.state) and (not a.least or TYPE_R[a.type](v + a.at) >= a.least)
end
function ACT.word(r, f, p, e, a)
	local t = e.thing
	if a.state or a.least then
		if #r.pending < 64 then r.pending[#r.pending + 1] = { t = t, a = a, rule = e.rule } end
		return
	end
	local v = R.u32(t.m + 0x68)
	if #r.words >= 128 or not ptr(v) then return end
	local at = v + a.at
	local old = TYPE_R[a.type](at)
	local new = if a.set then a.set else old * (a.x or 1) + (a.add or 0)
	if old ~= old or math.abs(old) > 1e6 then return end
	TYPE_W[a.type](at, new)
	r.words[#r.words + 1] = { rule = e.rule, m = t.m, class = t.class, a = at, type = a.type, old = old, new = TYPE_R[a.type](at), ours = true }
end
function ACT.turn(r, f, p, e, a) r.turns[e.thing.m] = { rule = e.rule, t = e.thing, a = a, left = a.deg } end
function ACT.move(r, f, p, e, a) r.moves[e.thing.m] = { rule = e.rule, t = e.thing, a = a } end
function ACT.shot(r, f, p, e, a)
	local gun, k = R.u32(GUN), p.kits[e.base]
	if not ptr(gun) or f.in_hand ~= e.base or not k then return end
	local hx, hy = R.f32(f.hero + 0xc0), R.f32(f.hero + 0xc4)
	local l = math.max(math.sqrt(hx * hx + hy * hy), 1e-3)
	hx, hy = hx / l, hy / l
	local x, y, z, up, aim, far = e.x, e.y, e.z, 0, nil :: any, 30
	if not e.thing then
		z += 1.2
		nearest(f, e.x, e.y, e.z, 40, nil, function(t)
			local d = math.sqrt((t.x - x) ^ 2 + (t.y - y) ^ 2)
			if not (d > 0.5 and (t.x - x) * hx + (t.y - y) * hy > 0.85 * d) then return false end
			aim = { m = t.m, class = R.u16(t.m + 0xaa) }
			hx, hy, far, up = (t.x - x) / d, (t.y - y) / d, d, (t.z + 0.8 - z) / d
			return true
		end)
	end
	for i = 1, a.n or 1 do
		local w = (i + 1) // 2 * (if i % 2 == 1 then 1 else -1)
		local c, q = math.cos(math.rad((a.fan or 0) * w)), math.sin(math.rad((a.fan or 0) * w))
		local dx, dy = hx * c - hy * q, hx * q + hy * c
		local u, v, n = x - hy * (a.side or 0) * w, y + hx * (a.side or 0) * w, math.sqrt(1 + up * up)
		if count(r.made) + #r.again >= 12 then return end
		call(r, a.make, 48, function(fn, at)
			if not ptr(R.u32(GUN)) or R.u32(GUN) ~= gun then return 0 end
			for j, w in { u, v, z, 0, dx / n * 1.4, dy / n * 1.4, up / n * 1.4, 0, x + dx * far, y + dy * far, z + up * far, 0 } do R.wf(at + 4 * j - 4, w) end
			if a.make == "n60" then return fn(gun, at, at + 16, 0x10000, 0, k.hit, 0.75) end
			if a.make == "rift" then return fn(gun, at, at + 16, a.size or 0.5) end
			if a.make == "suck" then
				local v = R.u32(gun + 0x68)
				local class = if ptr(v) then R.u32(v + 0x50) else 0
				if class == 0 or class > 0x2fff or R.u8(f.items + R.RECORD * R.u8(R.CURRENT + e.base) + 1) < 4 then return 0 end
				return fn(gun, class, at, at + 16, 0, 0)
			end
			local o = fn(gun, at, if aim and R.u16(aim.m + 0xaa) == aim.class then aim.m else 0, 0, at + 32)
			if ptr(o) then R.w32(o + 0xb8, gun) end
			return o
		end, function(o) r.made[o] = { class = R.u16(o + 0xaa), x = a.x } end, nil, e.rule)
	end
end
function ACT.wait(r, f, p, e, a)
	local mine, oldest = 0, nil :: any
	for _, o in r.waits do if o.a == a then mine += 1; if not oldest or o.till < oldest.till then oldest = o end end end
	if a.most and mine >= a.most and oldest then r.waits[oldest.t.m] = nil end
	r.waits[e.thing.m] = { rule = e.rule, t = e.thing, a = a, till = r.now + a.s }
end
local function pending(r)
	for i = #r.pending, 1, -1 do
		local t, a = r.pending[i].t, r.pending[i].a
		if r.w.by[t.m] ~= t then table.remove(r.pending, i); continue end
		if not in_state(t, a) then continue end
		local at = R.u32(t.m + 0x68) + a.at
		TYPE_W[a.type](at, if a.set then a.set else TYPE_R[a.type](at) * (a.x or 1) + (a.add or 0))
		table.remove(r.pending, i)
	end
end
local function run(r, f, p, e)
	local rule = e.rule
	if not fits(r, f, p, e, rule.when) then return end
	if rule.per then
		local n = (r.count[rule] or 0) + e.amount
		r.count[rule] = n % rule.per
		if n < rule.per then return end
	end
	if rule.every then
		local n = (r.count[rule] or 0) + 1
		r.count[rule] = n % rule.every
		if n % rule.every ~= 0 then return end
		-- Not enough ammo for it: it is still owed.
		if rule.pays > 0 and rule.on ~= "shot" and R.u32(R.AMMO + 4 * e.base) < rule.pays then r.count[rule] = n - 1; return end
	end
	for _, a in rule.acts do local go = ACT[a.a]; if go then go(r, f, p, e, a) end end
end
local function each(r, f, p, on, base, make)
	for _, o in r.on[on] or {} do
		if base and (o.base ~= base) ~= o.rule.other then continue end
		local e = make(o)
		if e then e.base, e.rule = o.base, o.rule; run(r, f, p, e) end
	end
end
local function same(r, m, t): boolean
	return r.w.by[m] == t and R.u16(m + 0xaa) == t.class and R.u8(m + 0x20) < 0xfd
		and math.abs(R.f32(m + 0x10) - t.x) + math.abs(R.f32(m + 0x14) - t.y) + math.abs(R.f32(m + 0x18) - t.z) < 0.5
end
local function turn(r, f)
	for m, o in r.turns do
		local t, a = r.w.by[m], o.a
		if t ~= o.t or not same(r, m, t) then r.turns[m] = nil; continue end
		local dx, dy, dz = t.dx, t.dy, t.dz
		local len = math.sqrt(dx * dx + dy * dy + dz * dz)
		if len < 0.01 then continue end
		if o.far then
			dx, dy, dz = o.dx * len, o.dy * len, o.dz * len
		end
		local best, far, cos = nil :: any, a.reach * a.reach, math.cos(math.rad(a.cone or 45))
		if o.left > 0 then
			for _, q in spots(f) do
				local u, v, w = q.x - t.x, q.y - t.y, q.z + 1 - t.z
				local l = u * u + v * v + w * w
				if l < far and l > 0.01 and (u * dx + v * dy + w * dz) > cos * len * math.sqrt(l) then best, far = q, l end
			end
			if best then
				local l = math.sqrt(far)
				best = { (best.x - t.x) / l, (best.y - t.y) / l, (best.z + 1 - t.z) / l }
			end
		end
		if best then
			local x, y, z = dx / len, dy / len, dz / len
			local dot = math.clamp(x * best[1] + y * best[2] + z * best[3], -1, 1)
			local angle = math.deg(math.acos(dot))
			local by = math.min(angle, a.rate or 1, o.left)
			if angle > 0.05 then
				local k, s = by / angle, math.sin(math.rad(angle))
				local A, B = math.sin(math.rad(angle * (1 - k))) / s, math.sin(math.rad(angle * k)) / s
				x, y, z = x * A + best[1] * B, y * A + best[2] * B, z * A + best[3] * B
				o.left -= by
			end
			o.dx, o.dy, o.dz, o.far = x, y, z, true
		elseif not o.far then continue end
		local px, py, pz = t.x - t.dx + o.dx * len, t.y - t.dy + o.dy * len, t.z - t.dz + o.dz * len
		R.wf(m + 0x10, px); R.wf(m + 0x14, py); R.wf(m + 0x18, pz)
		t.x, t.y, t.z = px, py, pz
	end
end
local function moves(r, f)
	for m, o in r.moves do
		local t = o.t
		if not same(r, m, t) then r.moves[m] = nil; continue end
		local x, y, z = R.f32(f.hero + 0x10), R.f32(f.hero + 0x14), R.f32(f.hero + 0x18)
		if o.a.to == "enemy" then
			local best, far = nil :: any, 625
			for _, q in spots(f) do local d = (q.x - t.x) ^ 2 + (q.y - t.y) ^ 2 + (q.z - t.z) ^ 2; if d < far then best, far = q, d end end
			if not best then continue end
			x, y, z = best.x, best.y, best.z
		end
		local dx, dy = x - t.x, y - t.y
		local d = math.sqrt(dx * dx + dy * dy)
		local step = math.min(o.a.v / TPS, d - (o.a.stop or 1))
		if step <= 0 then continue end
		local u, v = t.x + dx / d * step, t.y + dy / d * step
		if r.host.cast and (r.casts > 38 or not free(r, t.x, t.y, t.z, t.x + dx / d * (step + 0.5), t.y + dy / d * (step + 0.5), t.z)) then continue end
		R.wf(m + 0x10, u); R.wf(m + 0x14, v)
		t.x, t.y = u, v
	end
end
local function pushes(r, f)
	for m, o in r.pushes do
		local b = if R.u16(m + 0xaa) == o.class then enemy(m) else nil
		if not b or R.f32(b) <= 0 or o.left <= 0 then r.pushes[m] = nil; continue end
		local x, y, z = R.f32(m + 0x10), R.f32(m + 0x14), R.f32(m + 0x18)
		local u, v = x + o.dx / o.step * (o.step + 0.5), y + o.dy / o.step * (o.step + 0.5)
		if r.host.cast then
			if r.casts > 38 then continue end
			r.casts += 1
			if not free(r, x, y, z, u, v, z) or not r.host.cast(u, v, z + 1, u, v, z - 1.5) then r.pushes[m] = nil; continue end
		end
		R.wf(m + 0x10, x + o.dx); R.wf(m + 0x14, y + o.dy)
		o.left -= 1
	end
end
local function waits(r, s, f)
	for m, o in r.waits do
		if not same(r, m, o.t) or r.now >= o.till or (o.a.reach and how_many(f, o.t.x, o.t.y, o.t.z, o.a.reach, nil) > 0) then r.waits[m] = nil; continue end
		local update = R.u32(m + 0x64)
		if s.idle ~= 0 and ptr(update) and update ~= s.idle then
			R.w32(m + 0x64, s.idle)
			r.still[#r.still + 1] = { m + 0x64, update, s.idle }
		end
	end
end
local function zones(r, f, p, late)
	local left = {}
	for _, z in r.zones do
		if r.now >= z.till then continue end
		if z.on then
			if z.on ~= f.hero and (R.u16(z.on + 0xaa) ~= z.class or not enemy(z.on)) then continue end
			z.x, z.y, z.z = R.f32(z.on + 0x10), R.f32(z.on + 0x14), R.f32(z.on + 0x18)
		end
		if z.on and z.on ~= f.hero and z.a.infect and not r.ill[z.on] then continue end
		left[#left + 1] = z
		-- Out of time: it strikes with the next tick, and stands as much longer.
		if r.now < z.next then continue end
		if late() then z.till += 1; continue end
		z.next = r.now + z.a.every
		for _, t in around(f, z.x, z.y, z.z, z.a.m, nil, not (z.a.line or z.a.infect)) do
			if z.a.once and z.seen[t.m] then continue end
			if z.a.high and math.abs(t.z - z.z) > z.a.high then continue end
			if z.a.line and not free(r, z.x, z.y, z.z, t.x, t.y, t.z) then continue end
			if not z.seen[t.m] and z.a.hold then held(f, p, t, z.a.hold, nil, z.rule) end
			if z.a.slow then held(f, p, t, nil, z.a.slow, z.rule) end
			z.seen[t.m] = true
			if z.a.infect and infect(r, p, t, z.a.infect) then
				z.uses -= 1
				if z.uses <= 0 then z.till = 0; break end
			end
			owe(r, t, z.base, z.amount)
		end
	end
	r.zones = left
end
function Z.begin(r, s, f, p)
	local old, same = r.kits, r.kits ~= nil
	if old then
		for base, k in p.kits do if old[base] ~= k then same = false; break end end
		for base in old do if not p.kits[base] then same = false; break end end
	end
	if not same then set(r, p) end
	if r.level ~= f.level then Z.forget(r)
	elseif f.gap or f.tick ~= r.tick + 1 then World.gap(r.w) end
	r.now += 1
	r.tick, r.level = f.tick, f.level
	r.casts, f.places = 0, p
	r.goo = R.f32(f.items + R.RECORD * R.u8(R.CURRENT + GOO) + 0x6c)
	if r.asleep then return end
	f.cast = r.host.cast
	f.in_hand = r.host.held and r.host.held() or nil
	if r.store_of ~= s.store then r.store_of = s.store; r.store = Suck.place(s.store) end
	local keys = R.u32(KEYS)
	local down = keys >= 0x100000 and keys < 0x1fffe00 and bit32.band(R.u32(PAD), R.u32(keys + 0x1a0)) ~= 0
	r.down = if down then r.down or r.now else nil
	for i = #r.words, 1, -1 do
		local u = r.words[i]
		if R.u16(u.m + 0xaa) ~= u.class or R.u8(u.m + 0x20) >= 0xfd then table.remove(r.words, i)
		elseif not u.ours and TYPE_R[u.type](u.a) == u.old then TYPE_W[u.type](u.a, u.new); u.ours = true end
	end
	local again = r.again
	r.again = {}
	for _, c in again do call(r, c[1], c[2], c[3], c[4], c[5], c[6]) end
	local tasks = r.tasks
	r.tasks = {}
	-- What does not fit into this tick comes with the next one, the first one always goes.
	local till, one = f.till_begin or math.huge, false
	local function late(): boolean
		if one and os.clock() >= till then return true end
		one = true
		return false
	end
	for _, t in tasks do if r.now >= t.at and not late() then t.go(f) else r.tasks[#r.tasks + 1] = t end end
	zones(r, f, p, late)
	turn(r, f)
	pushes(r, f)
	moves(r, f)
	waits(r, s, f)
	pay_due(r, s, p)
	for _, o in r.on.tick or {} do
		local e = { base = o.base, rule = o.rule, x = R.f32(f.hero + 0x10), y = R.f32(f.hero + 0x14), z = R.f32(f.hero + 0x18) }
		local rec = false
		for _, a in o.rule.acts do if a.a == "record" then rec = true end end
		if not rec then continue end
		if not fits(r, f, p, e, o.rule.when) then continue end
		for _, a in o.rule.acts do
			if a.a ~= "record" then continue end
			local at = f.items + R.RECORD * R.u8(R.CURRENT + o.base) + a.at
			local was, old = R.f32(at), R.u32(at)
			if was > 1e-3 and was < 1e6 then
				R.wf(at, was * a.x)
				r.still[#r.still + 1] = { at, old, R.u32(at) }
			end
		end
	end
	for base in p.kits do r.ammo[base] = R.u32(R.AMMO + 4 * base) end
	r.health = R.u32(Z.HEALTH)
	r.inside = if r.on.caught then (inside(r.store, 0)) else 0
	r.charge = if s.charge ~= 0 then R.f32(s.charge) else 0
end
-- What the shot that is on its way in this tick can pay for, settled once, before its first hit: a shot that goes off as something else (`instead`)
-- pays for that alone, any other for the perks that ask for more ammo, as long as there is some. It counts until the next shot.
local function bill(r, base): any
	local b = r.bill[base]
	if b and b.at == r.now then return b end
	local have = R.u32(R.AMMO + 4 * base)
	b = { at = r.now, ring = nil, paid = {} }
	r.bill[base] = b
	for _, o in r.on.shot or {} do
		local rule = o.rule
		if o.base == base and rule.instead and not b.ring and (r.count[rule] or 0) + 1 >= (rule.every or 1) and have >= rule.cost then b.ring = rule end
	end
	if b.ring then return b end
	for _, o in r.on.shot or {} do
		if o.base == base and o.rule.pays > 0 and not o.rule.every and have >= o.rule.pays then b.paid[o.rule] = true; have -= o.rule.pays end
	end
	return b
end
function Z.damage(r, f, p, who, source, damage): number
	if r.asleep or source == 0 or not (damage > 0 and damage < math.huge) then return damage end
	local mine = r.made[source]
	if mine and R.u16(source + 0xaa) == mine.class then say(string.format("hit by a shot of ours, class 0x%x, %.2f x %.2f", mine.class, damage, mine.x)); return damage * mine.x end
	local b = enemy(who)
	local base = if b then p.family[R.u8(b + 0x17)] else nil
	if not b or not base then return damage end
	if r.now < (r.mute[base] or 0) then return 0 end
	if under_way(r, base) > 0 and bill(r, base).ring then return 0 end
	local rows = r.rows[base]
	if not rows then rows = {}; r.rows[base] = rows end
	for _, o in r.on.damage or {} do
		if (o.base ~= base) ~= o.rule.other then continue end
		local row, c = nil, o.rule.when
		local e = { base = o.base, rule = o.rule, who = who, b = b, x = R.f32(who + 0x10), y = R.f32(who + 0x14), z = R.f32(who + 0x18), source = source, row = nil :: number? }
		if c.row then
			local bare = table.clone(c)
			bare.row = nil
			if not fits(r, f, p, e, bare) then rows[o.rule] = 0; continue end
			row = (rows[o.rule] or 0) + 1
			rows[o.rule] = row
			if row % c.row ~= 0 then continue end
		elseif not fits(r, f, p, e, c) then continue end
		for _, a in o.rule.acts do
			if a.by == "hero_health" then
				local h, all = hero_health()
				damage *= a.x - (a.x - 1) * math.clamp(h / all, 0, 1)
			else
				damage *= a.x
			end
		end
	end
	return damage
end
local function guard(r, f, p, amount): number
	for _, o in r.on.hurt or {} do
		local e = { base = o.base, rule = o.rule, x = R.f32(f.hero + 0x10), y = R.f32(f.hero + 0x14), z = R.f32(f.hero + 0x18), amount = amount }
		if amount <= 0 or not fits(r, f, p, e, o.rule.when) then continue end
		for _, a in o.rule.acts do
			if a.a == "block" then
				if a.unit then
					local found = nil
					for _, t in World.alive(r.w, o.base, a.unit) do
						if not t.spent and (t.x - e.x) ^ 2 + (t.y - e.y) ^ 2 + (t.z - e.z) ^ 2 <= (a.reach or 3) ^ 2 then found = t; break end
					end
					if not found then continue end
					found.spent = true
				end
				if a.store then
					if inside(r.store, 0) < 1 then continue end
					inside(r.store, 1)
				end
				amount *= 1 - (a.x or 1)
			elseif ACT[a.a] then ACT[a.a](r, f, p, e, a) end
		end
	end
	return amount
end
function Z.hurt(r, f, p, amount): number
	r.hooked = true
	if r.asleep or not (amount > 0 and amount < math.huge) then return amount end
	return guard(r, f, p, amount)
end
function Z.swallow(r, damage) if not r.asleep and damage > 0 and damage < 1e6 then r.swallowed += damage; r.sum = (r.sum or 0) + damage end end
function Z.shots(r, f, p)
	undo(r)
	r.shot, f.near = {}, nil
	if r.asleep then return end
	for base in p.kits do
		local n = under_way(r, base)
		if n > 0 then r.shot[base] = n end
	end
end
local function at_hero(f) return R.f32(f.hero + 0x10), R.f32(f.hero + 0x14), R.f32(f.hero + 0x18) end
local function illness(r, f, p)
	local seen, first = {}, r.ill_new
	r.ill_new = false
	for _, t in spots(f) do
		if not ill(t.b) then continue end
		local o, class = r.ill[t.m], R.u16(t.m + 0xaa)
		seen[t.m] = true
		if not o or o.class ~= class then
			o = { m = t.m, class = class, shot = true }
			r.ill[t.m] = o
			if not first then
				r.sick_at = r.now
				each(r, f, p, "sick", GOO, function() return { who = t.m, b = t.b, x = t.x, y = t.y, z = t.z, shot = true } end)
			end
		end
		o.b, o.x, o.y, o.z = t.b, t.x, t.y, t.z
		if o.keep then
			R.w32(t.b + 0x38, math.max(R.u32(t.b + 0x38), 100))
			local v = R.u32(t.m + 0x68)
			local c = if ptr(v) then R.u32(v + 0xc) else 0
			if ptr(c) and R.i16(c + 0x1e) > 1 then R.w16(c + 0x1e, 1) end
		end
	end
	local over = {}
	for m, o in r.ill do if not seen[m] and not (o.b and R.u16(m + 0xaa) == o.class and enemy(m) == o.b and ill(o.b) and R.f32(o.b) > 0) then over[#over + 1] = o; r.ill[m] = nil end end
	table.sort(over, function(a, b) return a.m < b.m end)
	for _, o in over do
		local b = if R.u16(o.m + 0xaa) == o.class then enemy(o.m) else nil
		if b and R.f32(b) <= 0 then b = nil end
		each(r, f, p, "cured", GOO, function() return { who = o.m, b = b, dead = b == nil, x = o.x, y = o.y, z = o.z, shot = o.shot } end)
	end
end
function Z.finish(r, s, f, p)
	if r.asleep then return end
	if r.host.things then World.look(r.w, r.now, r.host.things, f.in_hand) end
	for _, t in r.w.born do if r.made[t.m] and r.made[t.m].class == t.class then t.made = true end end
	for m, o in r.made do if R.u16(m + 0xaa) ~= o.class or R.u8(m + 0x20) >= 0xfd then r.made[m] = nil end end
	local hx, hy, hz = at_hero(f)
	local healed = if r.health and r.health > 0 then R.u32(Z.HEALTH) - r.health else 0
	r.shot_at = r.now
	for base, n in r.shot do
		local x = r.fire[base]
		if not x or r.now - x.last > 25 then x = { from = r.now, n = 0, last = r.now, gap = 25 }; r.fire[base] = x end
		x.n += n
		x.last = r.now
		local b = bill(r, base)
		for _, o in r.on.shot or {} do
			if o.base ~= base then continue end
			local rule = o.rule
			local c = (r.count[rule] or 0) + 1
			if c >= (rule.every or 1) then
				local at = R.AMMO + 4 * base
				if rule.instead and b.ring ~= rule then continue end
				local have = R.u32(at)
				if have < rule.cost then continue end
				c = 0
				if rule.pays > 0 and not rule.every and not b.paid[rule] then r.count[rule] = c; continue end
				if fits(r, f, p, { base = base, rule = rule, x = hx, y = hy, z = hz }, rule.when) then
					if rule.cost > 0 then R.w32(at, have - rule.cost) end
					if rule.instead then r.mute[base] = r.now + 10 end
					for _, a in rule.acts do ACT[a.a](r, f, p, { base = base, rule = rule, x = hx, y = hy, z = hz }, a) end
				end
			end
			r.count[rule] = c
		end
	end
	if r.watch_ill then illness(r, f, p) end
	if #r.w.born > 0 then
		for _, t in r.w.born do if t.made then continue end; each(r, f, p, "born", t.base, function(o) return if o.rule.role == t.role then { x = t.x, y = t.y, z = t.z, thing = t } else nil end) end
	end
	if #r.w.gone > 0 then
		for _, t in r.w.gone do
			if not t.old and not t.made then each(r, f, p, "ended", t.base, function(o) return if o.rule.role == t.role then { x = t.x, y = t.y, z = t.z, thing = t } else nil end) end
		end
	end
	pending(r)
	local late, till = r.late or {}, f.till or math.huge
	for _, h in p.new or {} do late[#late + 1] = h end
	r.late = nil
	for i, h in late do
		if i > 1 and os.clock() >= till then
			-- The next ticks go on from here; with very many, hits of the same weapon on the same enemy wait as one.
			local rest, by = {}, {}
			for k = i, #late do
				local o = late[k]
				local key = o.who * 256 + o.base
				local same = if #late - i >= Z.LATE then by[key] else nil
				if same and same.class == o.class then
					same.amount += o.amount
					same.dead = same.dead or o.dead
				else
					local c = table.clone(o)
					rest[#rest + 1], by[key] = c, c
				end
			end
			r.late = rest
			break
		end
		if (r.now < (r.mute[h.base] or 0) and h.amount <= 0) or R.u16(h.who + 0xaa) ~= h.class then continue end
		each(r, f, p, "hit", h.base, function()
			return { who = h.who, b = block(h.who), amount = h.amount, dead = h.dead, x = R.f32(h.who + 0x10), y = R.f32(h.who + 0x14), z = R.f32(h.who + 0x18) }
		end)
	end
	for _, k in p.kills do
		local base = k[2]
		local l = r.kills[base]
		if not l then l = {}; r.kills[base] = l end
		l[#l + 1] = r.now
		if #l > 16 then table.remove(l, 1) end
		each(r, f, p, "kill", base, function() return { who = k[1], b = block(k[1]), x = R.f32(k[1] + 0x10), y = R.f32(k[1] + 0x14), z = R.f32(k[1] + 0x18) } end)
	end
	if r.on.tick then
		each(r, f, p, "tick", nil, function(o)
			for _, a in o.rule.acts do if a.a == "record" then return nil end end
			return { x = hx, y = hy, z = hz }
		end)
	end
	if r.on.caught then
		for _ = r.inside + 1, (inside(r.store, 0)) do each(r, f, p, "caught", 0x87, function() return { x = hx, y = hy, z = hz } end) end
	end
	if r.on.healed and healed > 0 then each(r, f, p, "healed", nil, function() return { x = hx, y = hy, z = hz, amount = healed } end) end
	local h = R.u32(Z.HEALTH)
	if r.on.hurt and not r.hooked and r.health and h > 0 and h < r.health and r.health < 10000 then
		local lost = r.health - h
		local take = math.clamp(math.ceil(guard(r, f, p, lost)), 0, lost)
		R.w32(Z.HEALTH, math.min(R.u32(Z.HEALTH) + lost - take, r.health))
	end
	if s.charge ~= 0 then
		local now = R.f32(s.charge)
		if r.swallowed > 0 then local n = r.swallowed; each(r, f, p, "swallowed", 0x16, function() return { x = hx, y = hy, z = hz, amount = n } end) end
		if r.charge > 0 and now <= 0 then
			local n = r.sum or 0
			r.sum = 0
			each(r, f, p, "broken", 0x16, function() return { x = hx, y = hy, z = hz, amount = n } end)
		end
	end
	r.swallowed = 0
end
return Z
