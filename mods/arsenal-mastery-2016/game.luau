--!strict
local R, Fx, Levels, Grids, Store, Shop = require("ram"), require("fx"), require("levels"), require("grids"), require("store"), require("shop")
local Hero, Built = require("hero"), require("built")
local Progress, Perks, Fight, Suck, Sites = require("progress"), require("perks"), require("fight"), require("suck"), require("sites")
local Rate = require("rate")
local Budget = require("xp_budget")
local Rules, RULES = require("rules"), require("data/rules")
local G = {}
local HEALTH = 0x1a7430
local COMICS = { 30, 36 }
local LIMIT = 0.003
G.WAIT = 50
function G.new(host, no: any?): any
	local stats = require("data/stats")
	local lv = Levels.load(require("data/levels"), stats)
	local raw: any = {}
	for _, n in { "grids", "effects", "nodes", "positions", "milestones" } do raw[n] = require("data/" .. n) end
	raw.effects = Rules.join(raw.effects, RULES)
	if no then
		raw.effects = table.clone(raw.effects)
		for _, part in { "cells", "decisions" } do
			local t = {}
			for k, e in raw.effects[part] do if not no[e.k] and not Built.ids[k] then t[k] = e end end
			raw.effects[part] = t
		end
		raw.nodes = table.clone(raw.nodes)
		for i, w in raw.nodes.weapons do
			if not (no.blast or no.arcs) then break end
			local c = table.clone(w)
			c.nodes = {}
			for _, n in w.nodes do if not no[n.kind] then c.nodes[#c.nodes + 1] = n end end
			if i == 1 then raw.nodes.weapons = table.clone(raw.nodes.weapons) end
			raw.nodes.weapons[i] = c
		end
	end
	local d, log = Grids.load(raw, lv, stats, false)
	local g: any
	local works = pcall(require, "herofx")
	local tree = Hero.new(if works then nil else {})
	tree.attach(d)
	g = { sold = {}, limits = {}, owed = {}, changes = 0, epoch = 0, slips = 0, sure = false, print = nil, marks = {}, order = {}, lost = {}, check = nil, tree = tree, tree_works = works, host = host, lv = lv, d = d, log = log, st = Store.new(), writes = true, on = true, rebalanced = false, tick = 0, field = nil, fresh = true, limit = LIMIT, wait = 0, greet = nil, had = {}, frame = {}, old_tick = -1, old_level = -1, worth = {}, bolts = 0, rest = 0,
		p = Progress.new(), perks = Perks.new(), fight = Fight.new(), rules = Rules.new(RULES, stats, host), suck = Suck.new(), sites = Sites.find(-1), rate = Rate.new() }
	g.share = function(base) return Perks.sum(g.perks, base, "rate") end
	g.enemies = function() g.list = g.list or host.enemies(); return g.list end
	return g
end
function G.level(g, base)
	for _, w in g.d.grids do if w.base == base then return Store.level(g.st, w.id) end end
	return 1
end
function G.set(g) return Levels.set(g.lv, g.rebalanced) end
local function credit(g, k, tick)
	local x = g.fight
	local run = Levels.run(g.lv, x.run)
	local base, worth, own = k[2], k[3], k[4]
	local more = 1 + Perks.sum(g.perks, base, "shards")
	-- Half of it since 1.1.4 (player: too many Shards).
	local gain = math.min(2 + math.floor(math.sqrt(math.min(worth, 0x7fff)) / 3), 10) * more * run.shards * 0.5
	local id
	for _, w in g.d.grids do if w.base == base then id = w.id end end
	-- Both or none: a kill whose reward failed is asked again as a whole.
	local earned = g.st.earned + gain
	if id then g.worth[id] = Budget.add(g.worth[id], k[1], own, k[5]) end
	g.st.earned = earned
end
local function ask_tree(g, name, ...): (any, any)
	if g.hero_does then return g.hero_does(name, ...) end
	return nil, nil
end
local function say(g, t) if g.host.say then pcall(g.host.say, t) end end
-- One part of `settle`: an error in it must not keep the others, or the save, from being done.
local function part(g, name, f, ...): boolean
	local ok, e = pcall(f, ...)
	if ok then return true end
	g.slips += 1
	if g.slips <= 10 then say(g, "settling, fault in " .. name .. ": " .. string.sub(tostring(e), 1, 300)) end
	return false
end
-- The Shards and the experience of these kills. One whose reward fails waits in `owed` and is asked again with every tick and every `settle`.
local OWED = 256
local function pay(g, kills, tick): boolean
	local old, fine = g.owed, true
	g.owed = {}
	for _, list in { old, kills } do
		for _, k in list do
			if part(g, "Shards", credit, g, k, tick) then
				part(g, "a chain", Fight.chain_kill, g.fight, tick, g.perks, k[2], G.level(g, k[2]))
			else
				fine = false
				if #g.owed < OWED then g.owed[#g.owed + 1] = k end
			end
		end
	end
	return fine
end
-- The magazines of the vendor (G.vendor) are the game's again.
local function shut_shop(g)
	for id, w in g.sold do
		local o, v = g.st.own[id], table.find(w.stats.records, R.u8(R.CURRENT + w.base))
		if o and v then Progress.set_aside(o, R.AMMO + 4 * w.base, w.stats.max[v]) end
		g.sold[id] = nil
	end
end
local function settle_once(g): boolean
	local fine = true
	local function go(name, f, ...) if not part(g, name, f, ...) then fine = false end end
	go("rules", Rules.settle, g.rules)
	go("Ratchet's tree", ask_tree, g, "settle")
	go("perks", Perks.settle, g.perks)
	go("rate", Rate.settle, g.rate)
	go("fight", Fight.settle, g.fight)
	go("the vendor", shut_shop, g)
	local had = g.rules.ammo
	go("ammo", function() for base in had do g.had[base] = R.u32(R.AMMO + 4 * base) end end)
	go("weapons", Progress.settle, g.p, g.d, g.st)
	go("ammo", function()
		for base, n in had do
			local now = R.u32(R.AMMO + 4 * base)
			if n ~= R.NONE and now < g.had[base] then had[base] = n - (g.had[base] - now); g.had[base] = now end
		end
	end)
	go("shield", Perks.settle_shield, g.perks, g.sites)
	for _, l in g.fight.links do l.ammo = nil end
	local paid = g.fight.paid
	g.fight.paid = {}
	if not pay(g, if g.sites.award ~= 0 then paid else {}, g.tick) then fine = false end
	if next(g.worth) then
		go("experience", Progress.bank, g.p, g.d, G.set(g), g.lv, g.st, g.worth)
		if fine then table.clear(g.worth) end
	end
	return fine
end
-- Everything of ours out of the game's memory, everything earned into the store. What fails is tried once more; what fails again is put back
-- from the fixed tables. Nothing is crossed off before it is done. False: something is still ours or still owed.
function G.settle(g): boolean
	if settle_once(g) or settle_once(g) then return true end
	local left = Progress.force(g.p, g.d, g.st)
	if g.slips <= 12 then say(g, "settling failed twice: the game's own values were taken from the tables, " .. left .. " weapons could not be put back, " .. #g.owed .. " rewards wait") end
	return false
end
-- What the player owns, remembered with the moment of the game it belongs to (Progress.print). A save with a good block of its own always counts
-- as it is. One that comes in without any (the game reads its own save back after writing it, or the block is gone) gets the full state back
-- only when the memory shows exactly the moment that state was written in, and no other game was seen in the same moment. Everything else is
-- kept as a copy that the player can take himself (G.take_kept). The same for a block that says it was written in another moment than the one
-- in the memory, when a later one of the same game was written in just this moment: then the slot's file was not written with the save.
local MARKS = 12
local function remember(g)
	if not g.sure or g.check or not g.print or not g.writes or g.st.later or not Store.used(g.st) then return end
	local old = g.marks[g.print]
	if not old then
		g.order[#g.order + 1] = g.print
		if #g.order > MARKS then g.marks[table.remove(g.order, 1)] = nil end
	end
	g.st.id = g.st.id or Store.name()
	g.marks[g.print] = { pack = Store.pack(g.st), id = g.st.id, rev = g.st.rev or 0, other = old ~= nil and (old.other or old.id ~= g.st.id) }
end
function G.mark(g)
	if not g.sure or g.check then return end
	g.print = Progress.print(g.d)
	remember(g)
end
-- An empty state is about to take the place of this one: it is kept.
local function keep(g, why): any
	if not Store.used(g.st) then return nil end
	local e = { why = why, store = Store.pack(g.st) }
	g.lost = Store.join({ e }, g.lost)
	say(g, "an empty state took the place of " .. Store.describe(g.st) .. " (" .. why .. "): a copy is kept in am3_lost")
	return e
end
local function same_moment(g, c): any
	local now = Progress.print(g.d)
	local m = if now then g.marks[now] else nil
	if not m then return nil end
	if not Store.used(c.st) then return if m.other then nil else m end
	local stale = c.st.id == m.id and (c.st.rev or 0) < m.rev and c.st.at ~= nil and c.st.at ~= Store.hash(now)
	return if stale then m else nil
end
-- Until the first tick of play the memory may still be the one of before the load: asked again each time, and taken back when it was too early.
local function look_back(g)
	local c = g.check
	if not c or c.fixed then return end
	local m = same_moment(g, c)
	if m and c.given ~= m then
		G.replace(g, (Store.read(m.pack)), true)
		c.given = m
	elseif c.given and not m then
		G.replace(g, c.st, c.writes)
		c.given = nil
	end
end
local function look_last(g)
	local c = g.check
	if not c then return end
	look_back(g)
	g.check = nil
	if not c.given then
		if c.entry then g.st.kept = true end
		return
	end
	for i, e in g.lost do if e == c.entry then table.remove(g.lost, i); break end end
	say(g, "the save came in with less Mastery, but it is the same moment of the same game: given back, " .. Store.describe(g.st))
end
-- The newest copy in the place of what is there now, which is kept in its place: asked for by the player, never done alone.
function G.take_kept(g): boolean
	G.settle(g)
	local e = g.lost[1]
	if not e or g.check or not g.writes then return false end
	local st, writes = Store.from_save(function(k) return if k == "am3" then e.store else nil end)
	if not writes then return false end
	G.tidy(g, st)
	st.before = nil
	local rest = table.clone(g.lost)
	table.remove(rest, 1)
	g.lost = Store.join({ if Store.used(g.st) then { why = "changed for a copy", store = Store.pack(g.st) } else nil }, rest)
	G.replace(g, st, true)
	g.wait = G.WAIT
	say(g, "the kept copy is back: " .. Store.describe(st))
	return true
end
-- The vendor sells for the magazine the weapon really has: while he is open the versions are the game's, the magazine and the rounds are ours, so
-- his own offer, price and "maxed out" are right by themselves. `settle` takes both back.
function G.vendor(g)
	if not g.on or g.field then return end
	local items = g.host.items()
	if g.check then look_back(g) end
	if items == 0 or (not g.sure and Progress.foreign(g.d, g.st)) then return end
	local set = G.set(g)
	if g.limits.set ~= set or g.limits.st ~= g.st or g.limits.rev ~= g.changes then g.limits = { set = set, st = g.st, rev = g.changes } end
	for _, w in g.d.grids do
		local o, id = g.st.own[w.id], R.u8(R.CURRENT + w.base)
		local v = if o and R.u8(R.OWNED + w.base) ~= 0 then table.find(w.stats.records, id) else nil
		if not v or id == 0 or w.stats.max[v] == 0 or R.u8(items + R.RECORD * id) ~= 1 then continue end
		local limit = g.limits[w.id]
		if not limit then
			limit = Shop.limit(Shop.kit(g.st, w, g.lv, set))
			g.limits[w.id] = limit
		end
		if Perks.number(g.perks, items + R.RECORD * id + 0x8a, w.stats.max[v], limit) then
			g.sold[w.id] = w
			Progress.take_up(o, R.AMMO + 4 * w.base, limit)
		end
	end
end
-- In play, when the limits of all bonuses stand in the records: the rounds that waited, and the full magazine of a new version.
local function load_up(g, items)
	table.clear(g.sold)
	for _, w in g.d.grids do
		local o = g.st.own[w.id]
		if not o or (o.more <= 0 and not g.p.fill[w.id]) or not g.p.ours[w.id] or g.p.changed[w.base] or not g.perks.kits[w.base] then continue end
		local at, limit = R.AMMO + 4 * w.base, R.u16(items + R.RECORD * R.u8(R.CURRENT + w.base) + 0x8a)
		Progress.take_up(o, at, limit)
		local have = R.u32(at)
		if g.p.fill[w.id] and have ~= R.NONE and have < limit then R.w32(at, limit) end
		g.p.fill[w.id] = nil
	end
end
function G.rest(g)
	G.settle(g)
	g.field = nil
end
function G.leave(g)
	G.rest(g)
	Rate.forget(g.rate)
	g.perks.over, g.perks.native = 0, nil
	Rules.forget(g.rules)
	Fight.forget(g.fight)
	table.clear(g.fight.raised)
	ask_tree(g, "stop")
	g.wait, g.greet, g.new_map = G.WAIT, nil, true
	if g.check then g.check.fixed = nil end
end
function G.replace(g, st, writes)
	G.rest(g)
	g.sure = false
	st.id = st.id or Store.name()
	g.st, g.writes, g.p, g.fresh, g.worth = st, writes ~= false, Progress.new(), true, {}
	table.clear(g.perks.kits)
	g.rules.count, g.rules.cool, g.rules.sum, g.rules.down = {}, {}, 0, nil
	Rate.forget(g.rate)
	g.suck, g.bolts, g.rest, g.perks.over, g.perks.native = Suck.new(), 0, 0, 0, nil
	table.clear(g.sold); table.clear(g.owed)
	g.changes += 1
	g.epoch += 1
	g.body, g.slept = nil, false
	Rules.forget(g.rules)
	Fight.forget(g.fight)
	table.clear(g.fight.raised)
	ask_tree(g, "stop")
end
function G.new_game(g)
	remember(g)
	G.rest(g)
	local st, e = Store.new(), keep(g, "new game")
	G.replace(g, st, true)
	g.check = { st = st, writes = true, entry = e }
end
-- What a list of ours cannot hold: a level past the last one.
function G.tidy(g, st)
	local set = G.set(g)
	for id, o in st.own do
		if not set[id] then continue end
		if st.relevel then o.level = Levels.level_at(set[id], o.xp) end
		o.level = math.clamp(o.level, 1, set[id].last)
	end
	st.relevel = nil
end
function G.load(g, get)
	remember(g)
	G.rest(g)
	g.check = nil
	local ok, st, writes = pcall(function()
		local s, w = Store.from_save(get)
		if s.gifts then Shop.drop_gifts(s, g.d) end
		if w then G.tidy(g, s) end
		return s, w
	end)
	if not ok then st, writes = Store.new(), false end
	-- A save without a block of ours: what he had until now is kept beside the new start.
	if writes and get("am3") == nil and Store.used(g.st) then st.before = Store.pack(g.st) end
	local empty = not Store.used(st) and not st.later
	local e = if empty then keep(g, "loaded save without Mastery") else nil
	local there, old = pcall(get, "am3_lost")
	g.lost = Store.join(g.lost, if there then old else nil)
	G.replace(g, st, writes)
	if not st.later then g.check = { st = st, writes = writes, entry = e } end
	g.wait, g.greet, g.new_map = G.WAIT, nil, true
end
function G.bought(g)
	g.fresh = true
	g.changes += 1
	for _, w in g.d.grids do
		local o = g.st.own[w.id]
		local k = if o and o.more > 0 then Shop.kit(g.st, w, g.lv, G.set(g)) else nil
		if k then o.more = math.clamp(o.more, 0, math.max(Shop.limit(k) - w.stats.max[math.max(o.game, 1)], 0)) end
	end
end
function G.save(g): any
	G.settle(g)
	if g.slept then g.slept = false; Progress.rebase(g.d, g.st) end
	look_back(g)
	G.mark(g)
	if not g.writes then return nil end
	local st = g.st
	st.id = st.id or Store.name()
	local t = Store.pack(st)
	t.rev, t.at = nil, nil
	local now = Store.key(t)
	if g.wrote ~= now then g.wrote = now; st.rev = (st.rev or 0) + 1 end
	if g.sure and not g.check then
		st.at = if g.print then Store.hash(g.print) else nil
		remember(g)
	end
	t.rev, t.at = st.rev, st.at
	return t
end
-- Into the save block. The store goes before everything: when the room is short the oldest copies go. `slot`: the game packed its save some
-- moments ago (G.packs), and that moment is the one the block belongs to; a quick save holds the memory as it is now.
function G.write(g, set, slot: number?)
	local t = G.save(g)
	if not t then return end
	if slot and slot < 1000 and g.packed then
		g.st.at = g.packed
		t.at = g.packed
	end
	if slot then g.packed = nil end
	-- A quick save holds his body as it is; on the card he starts anew.
	if not slot or slot >= 1000 then
		local ok, h, most = pcall(ask_tree, g, "body")
		local p = g.perks
		if (ok and h and most) or p.over > 0 then t.body = string.format("%d %d %.14g %.14g", if ok and h then h else 0, if ok and h then most or 0 else 0, p.over, p.cap) end
	end
	local st = g.st
	for n = #g.lost, 0, -1 do
		local ok = pcall(function()
			if n > 0 or g.listed then set("am3_lost", table.move(g.lost, 1, n, 1, {})); g.listed = n > 0 end
			set("am3", t)
			-- The state from before an update, once: the block of the new version stands without it too.
			if st.before then set("am3_before", st.before) end
			set("omni_progress", Store.progress(st))
		end)
		if ok then
			for i = #g.lost, n + 1, -1 do g.lost[i] = nil end
			st.before = nil
			return
		end
	end
	set("am3", t)
end
function G.packs(g)
	G.settle(g)
	G.mark(g)
	g.packed = if g.sure and not g.check and g.print then Store.hash(g.print) else nil
end
-- The pause has begun: nothing of ours stands in the memory, and what a mod that is stopped later leaves in the save is the state of now.
function G.pause(g, set)
	G.settle(g)
	G.mark(g)
	G.write(g, set)
end
local function finish(g, f)
	local x = g.fight
	local paid = if g.sites.award ~= 0 then x.paid else nil
	f.till = f.from + g.limit + 0.001
	Rules.shots(g.rules, f, g.perks)
	Perks.finish(g.perks, g.sites, f, paid, f.from + g.limit)
	Rules.finish(g.rules, g.sites, f, g.perks)
	x.paid = {}
	Progress.finish(g.p)
	local kills = g.perks.kills
	g.perks.kills = {}
	pay(g, kills, f.tick)
	Fight.chains_end(x, f.tick, g.perks)
end
local function greet(g)
	local l = g.greet
	if not l then l = { at = 1, list = g.host.enemies() }; g.greet = l end
	for i = l.at, math.min(l.at + 15, #l.list) do Fight.born(g.fight, g.lv, l.list[i]) end
	l.at += 16
end
local function prepare(g, level)
	local n = G.WAIT - g.wait
	if g.sites.level ~= level then g.sites = Sites.find(level); return end
	if n <= 2 then g.host.enemies()
	elseif n == 3 then ask_tree(g, "warm")
	elseif n % 2 == 1 then Sites.search(g.sites)
	else
		local w = g.d.grids[n // 2 - 1]
		if w and g.st.own[w.id] then g.perks.kits[w.base] = Shop.kit(g.st, w, g.lv, G.set(g)) end
	end
end
-- What runs for a perk ends with it: asked once every kit is worked out anew.
local function sweep(g)
	local live = {}
	for _, k in g.perks.kits do
		for _, fx in k.fx do
			live[fx] = true
			for _, rule in fx.rules or {} do live[rule] = true end
		end
	end
	Perks.sweep(g.perks, live)
	Fight.sweep(g.fight, live)
end
-- The body of the save (G.write), when the memory is exactly the moment it was written in.
local function body_of(g): any
	local st, now = g.st, Progress.print(g.d)
	if not st.body or not st.at or not now or Store.hash(now) ~= st.at then return nil end
	local v = {}
	for w in string.gmatch(st.body, "%S+") do v[#v + 1] = tonumber(w) end
	return if #v == 4 and v[1] == v[1] and v[1] >= 0 and v[1] <= 999 and v[3] >= 0 and v[3] < 1e4 then v else nil
end
local function begin(g, level, items, hero, from)
	look_last(g)
	if g.slept then g.slept = false; Progress.rebase(g.d, g.st) end
	if g.body then
		local v = g.body
		g.body, g.st.body = nil, nil
		if v[2] > 0 then ask_tree(g, "resume", v[1], v[2]) end
		g.perks.over, g.perks.cap = v[3], v[4]
	end
	if Progress.foreign(g.d, g.st) then
		G.settle(g)
		local st = Store.new()
		keep(g, "another game")
		if Store.used(g.st) then st.before = Store.pack(g.st) end
		G.replace(g, st, g.writes)
	end
	g.sure = true
	if g.sites.level ~= level then g.sites = Sites.find(level); g.greet = nil end
	Sites.search(g.sites)
	local x = g.fight
	if g.old_level ~= level then Fight.forget(x) end
	g.old_level, g.new_map = level, false
	x.run, x.rebalanced = R.u8(R.RUNS), g.rebalanced
	local worth, set = g.worth, G.set(g)
	if Progress.field(g.p, items, g.d, set, g.lv, g.st, worth) then g.changes += 1 end
	table.clear(worth)
	if g.fresh then
		g.fresh = false
		Perks.set(g.perks, g.d)
		for _, w in g.d.grids do g.p.changed[w.base] = true end
		g.sweep = true
	end
	for _, w in g.d.grids do
		if g.p.changed[w.base] then
			g.p.changed[w.base] = nil
			g.perks.kits[w.base] = Shop.kit(g.st, w, g.lv, set)
			if os.clock() >= from + g.limit then break end
		end
	end
	if g.sweep and next(g.p.changed) == nil then g.sweep = false; sweep(g) end
	g.perks.scale = Levels.run(g.lv, x.run).health
	g.perks.boss = g.d.boss_health * (if x.run > 0 then Sites.per_map(g.sites.birth, 0x98, 0xa0, level) else 1)
	local f = g.frame
	f.tick, f.level, f.items, f.hero, f.enemies, f.near, f.list, f.gap, f.till_begin = g.tick, level, items, hero, g.enemies, nil, nil, g.gap, from + g.limit + 0.001
	g.gap = false
	Perks.begin(g.perks, g.sites, f)
	load_up(g, items)
	Fight.chains_begin(x, g.tick, g.perks)
	Rate.step(g.rate, hero, g.share, g.host.things, g.enemies, Perks.block)
	Rules.begin(g.rules, g.sites, f, g.perks)
	Fight.again(x)
	if not g.greet or g.greet.at <= #g.greet.list then greet(g) end
	g.field = f
	ask_tree(g, "tick")
	g.rules.health = R.u32(HEALTH)
end
function G.comic() local l = R.u32(R.LEVEL); return l >= COMICS[1] and l <= COMICS[2] end
function G.frame(g, play)
	local f, from = g.field, os.clock()
	g.list, g.frame.near = nil, nil
	if f then
		g.field = nil
		f.from = from
		if R.u32(R.LEVEL) == f.level then finish(g, f) else G.leave(g) end
	end
	local items = if play and g.on and not G.comic() then g.host.items() else 0
	local hero = if items ~= 0 then g.host.hero() else nil
	if hero and R.u32(HEALTH) == 0 then
		-- He has fallen: nothing of the fight goes on behind the restart.
		G.rest(g)
		Fight.forget(g.fight)
		Perks.forget(g.perks)
		Rules.forget(g.rules)
		g.greet, g.gap = nil, true
		return
	end
	if items == 0 or not hero then
		if f then G.rest(g) end
		if play and g.off and not g.on then g.slept = true end
		g.gap = true
		if g.check then look_back(g) end
		return
	end
	if g.sites.level >= 0 and g.sites.level ~= R.u32(R.LEVEL) and not g.new_map then G.leave(g) end
	if g.wait > 0 then
		-- The game is in the memory now; what it does with it from here on is play.
		if g.check and not g.check.fixed then look_back(g); g.check.fixed = true; g.body = body_of(g) end
		g.wait -= 1
		g.gap = true
		prepare(g, R.u32(R.LEVEL))
		return
	end
	-- The clock of all effects: it stands still in a pause, a scene and at the vendor, and what runs goes on from there.
	g.tick += 1
	begin(g, R.u32(R.LEVEL), items, hero, from)
end
local function refill(g, base)
	local a, rec = R.AMMO + 4 * base, g.field.items + R.RECORD * R.u8(R.CURRENT + base)
	local have, most = R.u32(a), R.u16(rec + 0x8a)
	if R.u8(R.OWNED + base) ~= 0 and have < most then R.w32(a, math.min(have + math.max(R.u16(rec + 0x88), 1), most)) end
end
function G.hit(g, who, record, damage)
	local f = g.field
	if not f or record == 0 then return damage end
	Perks.touch(g.perks, who)
	damage = ask_tree(g, "hit", who, record, damage) or damage
	local x = g.fight
	damage = Rules.damage(g.rules, f, g.perks, who, R.u32(record + 0x20), damage)
	local d = Fight.taken(x, f, g.lv, g.perks, function(b) return G.level(g, b) end, who, R.u32(record + 0x20), damage)
	if #x.refills > 0 then
		local held = g.host.held()
		for _ in x.refills do if held then refill(g, held) end end
		table.clear(x.refills)
	end
	return d
end
function G.kill(g, who)
	if g.field then Fight.award(g.fight, g.sites.award, g.field.level, g.perks, who) end
end
-- The game's own function failed: that kill did not happen.
function G.unkill(g, who)
	local l = g.fight.paid
	if #l > 0 and l[#l][1] == who then l[#l] = nil end
end
-- A quick save in the middle of play took everything back, and the picture of the memory is made: ours again before the game goes on. Only what
-- the game's next step reads; the rest comes with the next tick.
function G.again(g)
	local f = g.field
	if not f or not g.on then return end
	Progress.again(g.p, f.items, g.d, G.set(g), g.st)
	Perks.again(g.perks, g.sites, f.items)
	load_up(g, f.items)
	Fight.chains_begin(g.fight, f.tick, g.perks)
	Fight.again(g.fight)
end
function G.born(g, who)
	g.fight.foes[who] = nil
	Perks.born(g.perks, who)
	Rules.born(g.rules, who)
	if g.field then Fight.born(g.fight, g.lv, who) end
end
function G.drop(g, who, least, most): (number, number)
	local b = if g.field then Perks.block(who) else nil
	local base = if b then g.perks.family[R.u8(b + 0x17)] else nil
	local p, k = g.perks, if b then ask_tree(g, "bolts") or 1 else 1
	if base then k *= Perks.product(p, base, "bolts") * (1 + Perks.sum(p, base, "morebolts")) * Levels.run(g.lv, g.fight.run).bolts end
	if k ~= 1 and least >= 0 and least <= most and most < 1e6 then
		local top = most * k
		g.bolts += top % 1
		local whole = math.floor(g.bolts)
		g.bolts -= whole
		most = math.floor(top) + whole
		least = math.min(math.floor(least * k) + whole, most)
	end
	if not base then return least, most end
	g.rest += Perks.sum(p, base, "drop")
	if g.rest >= 1 then g.rest -= 1; refill(g, base) end
	return least, most
end
function G.shield(g, damage)
	if g.field and damage > 0 and damage < math.huge then
		g.perks.swallowed += damage
		Rules.swallow(g.rules, damage)
		Fight.swallowed(g.fight, g.field.tick, g.perks)
	end
end
function G.hurt(g, amount) return if g.field then Rules.hurt(g.rules, g.field, g.perks, amount) else amount end
function G.held(g, object, update)
	local k, hold = g.perks.kits[0x87], nil
	if g.field and k then for _, fx in k.fx do if fx.k == "hold" then hold = fx.s end end end
	local p = if hold then Suck.place(g.sites.store) else nil
	if not p then return update() end
	return Suck.around(g.suck, p, object, g.field.tick, hold, update)
end
return G
