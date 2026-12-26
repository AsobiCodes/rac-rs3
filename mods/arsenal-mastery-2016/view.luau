--!strict
local Fx, Levels, Shop, Store = require("fx"), require("levels"), require("shop"), require("store")
local About, Slice = require("data/view"), require("slice")
local V = {}
local SIGN = { mag = "ammo", damage = "damage", blast = "blast", charge = "charge", arcs = "arcs", morebolts = "bolts", shards = "shards", rate = "speed" }
-- What gets faster, where it is not the next shot.
local RATE = { plasma_whip = "Swing speed", qwack_o_ray = "Ray speed", shield_charger = "Shield strike rate" }
-- What ten nodes were measured to give, as a part of what they ask for: a round of the N60 takes 6 ticks at best (x1.33, not x1.50), and the
-- strokes of the whip that end on their own ticks go no faster (x1.52, not x1.80). The page says what the weapon does.
local GIVES = { n60_storm = 0.66, plasma_whip = 0.65 }
local function cut(v, digits)
	local t = string.format("%." .. digits .. "f", v)
	return if digits > 0 then (string.gsub(string.gsub(t, "0+$", ""), "%.$", "")) else t
end
local function num(v) return cut(v, if v >= 1000 then 0 elseif v >= 100 then 1 else 2) end
local function percent(v) return cut(v * 100, 1) .. "%" end
local function plus(v) return "+" .. percent(v) end
local function secs(ticks) return cut(ticks / Fx.TPS, 2) .. " s" end
local function many(n, one, more) return num(n) .. " " .. (if n == 1 then one else more or one .. "s") end
local function first_up(t) return string.upper(string.sub(t, 1, 1)) .. string.sub(t, 2) end
local function shots(g, n)
	local a = About[g.id]
	return many(n, a.one or "shot", a.many)
end
local function values(g, k, form, all): any
	local function sum(kind) local s = 0; for _, f in k.fx do if f.k == kind then s += f.n or f.x end end; return s end
	local function product(kind) local s = 1; for _, f in k.fx do if f.k == kind then s *= f.x end end; return s end
	local out = {}
	local function put(id, name, kind, v, text, own) if all[id] then out[id] = { name = name, kind = kind, v = v, text = text, own = own } end end
	local hit = math.max(k.hit * k.direct, 1)
	put("damage", "Damage of a hit", "damage", hit, num(hit), nil)
	if k.max > 0 then
		put("mag", "Magazine", "ammo", k.max + sum("mag"), shots(g, k.max + sum("mag")), sum("mag") / k.max)
		put("crate", "From an ammo crate", "ammo", k.crate + sum("crate"), shots(g, k.crate + sum("crate")), nil)
	end
	local faster = sum("rate") * (GIVES[g.id] or 1)
	put("rate", RATE[g.id] or "Fire rate", "speed", 1 + faster, percent(1 + faster), faster)
	put("blast", "Width of the blast", "blast", product("blast"), percent(product("blast")), product("blast") - 1)
	local shield = 150 + 75 * form
	put("charge", "The shield withstands", "charge", shield + sum("charge"), num(shield + sum("charge")) .. " damage", sum("charge") / shield)
	put("arcs", "Reach of the lightning", "arcs", sum("arcs"), "+" .. cut(sum("arcs"), 1) .. " m", nil)
	local bolts = product("bolts") * (1 + sum("morebolts"))
	put("bolts", "Bolts from enemies", "bolts", bolts, percent(bolts), bolts - 1)
	put("shards", "Raritanium Shards", "shards", 1 + sum("shards"), percent(1 + sum("shards")), sum("shards"))
	return out
end
local ORDER = { "damage", "rate", "mag", "blast", "charge", "bolts", "shards" }
local ROW = { morebolts = "bolts" }
local function row_of(f) return ROW[f.k] or f.k end
local SAY = {}
function SAY.pierce(f) return "1 enemy", if f.n >= 30 then "everybody in the line" else many(f.n + 1, "enemy", "enemies"), "each one further back takes " .. percent(f.x) .. " of the hit before" end
function SAY.stun(f)
	return "0 s", secs(f.s) .. (if f.after > 1 then " after " .. f.after .. " hits" else ""), (if f.every > 0 then "once every " .. secs(f.every) .. " per enemy, " else "") .. "not on bosses"
end
function SAY.slow(f) return "0 s", secs(f.s) .. " at half speed", "not on bosses" end
function SAY.refund(f, g) return shots(g, 0), shots(g, f.n), if f.last then "only when the magazine was empty" else nil end
function SAY.sweep(f, g) return "costs " .. shots(g, 1), if f.n == 1 then "costs nothing" else shots(g, f.n) .. " back" end
SAY.clean = SAY.sweep
function SAY.rule(f) return f.say[1], f.say[2], f.say[3] end
function SAY.burn(f) return "0 s", percent(f.x) .. " of the hit over " .. secs(f.s) end
function SAY.heatcold(f, _, form)
	if form >= 5 then return "0 s", secs(f.s) .. " at half speed", "not on bosses" end
	return SAY.burn(f)
end
function SAY.killcharge(f) return "0 per kill", num(f.n) .. " per kill", "never above a full shield" end
function SAY.reflect(f) return "0%", percent(f.x) end
function SAY.jump(f, _, _, direct)
	return "1 enemy", if f.n >= 99 then "all within " .. cut(f.m, 1) .. " m" else f.n + 1 .. " enemies within " .. cut(f.m, 1) .. " m", "the others take " .. percent(f.x * direct) .. " of a normal hit"
end
function SAY.burst(f) return "0%", percent(f.x) .. " of its health, within " .. cut(f.m, 1) .. " m" end
function SAY.hold() return "with enemies inside you can only shoot", "hold = suck, short press = shoot" end
function SAY.catch(f) return "100% wide", percent(f.x) .. " wide" end
function SAY.mark(f) return "100% damage", percent(f.x) .. " for " .. secs(f.s), if f.most < 99 then "only " .. many(f.most, "mark") .. " at a time" else nil end
function SAY.near(f)
	local with = plus(f.x - 1) .. (if f.m < 1000 then " within " .. cut(f.m, 1) .. " m" else "")
	return "+0%", with, if f.far > 0 then percent(1 - f.less) .. " less beyond " .. cut(f.far, 1) .. " m" else nil
end
function SAY.streak(f) return "+0%", "up to " .. plus(f.x - 1) .. " at the " .. f.n .. "th hit", "1 s without a hit starts the count again" end
function SAY.crowd(f) return "+0%", "up to " .. plus(f.x - 1) .. " at the " .. f.n .. "th hit", "2 s without a hit start the count again" end
function SAY.nth(f) return "all hits equal", "every " .. f.n .. "th hit x" .. cut(f.x, 2), "1 s without a hit starts the count again" end
function SAY.chain_add(f) return "+0 s per kill", "+" .. secs(f.s) .. " per kill, up to " .. secs(f.most) end
function SAY.chain_hold(f) return "ends on time", "goes on while a kill comes every " .. secs(f.s) end
function SAY.rage(f) return "+0%", plus(f.step) .. " a hit, up to " .. plus(f.x - 1), "ends " .. secs(f.s) .. " after the last hit" end
function SAY.chain(f, _, _, _, level)
	local gap = f.gaps[1].s
	for _, x in f.gaps do if x.level <= level then gap = x.s end end
	return "every hit counts once", "hits do " .. f.x .. " times the damage" .. (if f.boss_x ~= f.x then ", " .. f.boss_x .. " times against a boss" else "") .. (if f.free then ", no ammo is used" else "") .. ", for " .. secs(f.s), "a longer pause starts the row again",
		"Kill " .. f.n .. " enemies in a row, at most " .. secs(gap) .. " from one to the next: for " .. secs(f.s) .. " every hit does " .. f.x .. " times the damage" .. (if f.free then " and no ammo is used." else ".")
		.. (if f.share > 0 then " Every " .. percent(f.share) .. " of a boss's health counts as a kill." else "")
end
local RATE_LINE = {
	plasma_whip = "You swing the whip faster.",
	plasma_coil = "The next orb comes sooner. At most two are in the air at once.",
	qwack_o_ray = "The ray works faster and moves on to the next enemy sooner.",
	shield_charger = "The shield strikes who touches it more often, its lightning too.",
	lava_gun = "The lava hurts more often. It uses ammo faster too.",
}
local LINE = {
	mag = function(f, g) return "You carry " .. shots(g, f.n) .. " more." end,
	crate = function(f, g) return "An ammo crate gives " .. shots(g, f.n) .. " more." end,
	shards = function() return "Enemies killed by this weapon give more Raritanium Shards." end,
	rate = function(_, g) return RATE_LINE[g.id] or "The next shot comes sooner." end,
}
local TRUE = {
	["shock_blaster/s2"] = "A hit stuns the enemy.", ["shock_blaster/50/b"] = "A hit holds the enemy in front of you.",
	["flux_rifle/s2"] = "Enemies you hit stop where they are.",
}
local BROUGHT = "Your choice already gives you this. Buying it changes nothing as long as you keep that choice."
local function closed(p, e, level, balance)
	local k = e.no
	if k == "Level" then p.closed, p.closed2 = "Opens at level " .. e.n, "This weapon is at level " .. level
	elseif k == "Mega" then p.closed, p.closed2 = "Opens with the Mega version", if level < e.n then "and at level " .. e.n else nil
	elseif k == "Nodes" then p.closed, p.closed2, p.have, p.need = "Opens with " .. e.m - e.n .. " more " .. (if e.m - e.n == 1 then "node" else "nodes"), "around it", e.n, e.m
	elseif k == "NoPath" then p.closed = if e.n then "Needs an unbroken way from the start" else "Take a node next to it first"
	elseif k == "Shards" then p.closed, p.closed2 = "You need " .. many(e.n, "more Shard"), "Price: " .. many(balance + e.n, "Shard")
	elseif k == "Fork" then p.swap = true
	elseif k == "Later" then p.closed = "Not with this version of the mod"
	else p.closed = "You do not have this weapon yet" end
end
function V.new(env): any
	local d, lv = env.data, env.levels
	local shown = {}
	for _, g in d.grids do
		local all = { damage = true }
		for _, n in g.nodes do all[row_of(n.fx)] = true end
		for _, c in g.cells do if c.fx then all[row_of(c.fx)] = true end end
		shown[g.id] = all
	end
	local function numbers(st, g, ids, drop: string?): any
		Slice.step()
		local try = st
		if ids then
			local own = table.clone(Store.own_of(st, g.id))
			for _, id in ids do own[id] = 0 end
			if drop then own[drop] = nil end
			try = table.clone(st)
			try.cells = table.clone(st.cells)
			try.cells[g.id] = own
		end
		local k = Shop.kit(try, g, lv, env.set())
		if not k then return nil end
		local form = k.record
		local v = values(g, k, math.max(form, st.own[g.id].floor, 1), shown[g.id])
		v.damage.own = Levels.share(lv, Shop.damage_nodes(try, g)) - 1
		return v
	end
	local function form_of(st, g)
		local o, w = st.own[g.id], env.set()[g.id]
		if not o then return 1 end
		return math.clamp(math.max(Levels.row(w, o.level, Shop.mega(st, g)).record, o.floor), 1, if g.stats.records[6] == 0 then 5 else 8)
	end
	local function decision(g, id): (any, number, any)
		local l, s = string.match(id or "", "^(%d+)/([ab])$")
		if not l then return nil, 0, nil end
		for _, m in g.miles do
			if m.level == tonumber(l) then
				local n = if s == "a" then 1 else 2
				return if m.sides[n].fx then m else nil, n - 1, m.sides[n]
			end
		end
		return nil, 0, nil
	end
	local function choice(st, g, level): number?
		local c = st.choice[g.id]
		return c and c[level]
	end
	local function choice_why(st, g, m): any
		if not st.own[g.id] then return { no = "Unknown" } end
		if not Shop.mega(st, g) then return { no = "Mega", n = m.level } end
		return if Store.level(st, g.id) < m.level then { no = "Level", n = m.level } else nil
	end
	local function rests(st, g, id): string?
		local c, own = g.cell[id], Store.own_of(st, g.id)
		for _, o in g.cells do if c and c.fork and o.fork == c.fork and o.id ~= id and own[o.id] then return o.id end end
		return nil
	end
	local function look(st, g, id, level, on: any?): (string, any)
		if Store.own_of(st, g.id)[id] then return "own", nil end
		if not st.own[g.id] then return "lock", { no = "Unknown" } end
		local p, e = Shop.can_buy(st, g, lv, id, level, on)
		if p then return "buy", nil end
		return if e.no == "Shards" then "near" elseif e.no == "Fork" then "off" else "lock", e
	end
	local function title(g, n)
		local f = n.fx
		if f.k == "damage" then
			return "Damage " .. plus(Levels.share(lv, 1, (select(2, Shop.damage_nodes({ cells = {} }, g)))) - 1)
		elseif f.k == "mag" then return "Magazine +" .. f.n
		elseif f.k == "blast" then return "Blast " .. plus(f.x - 1)
		elseif f.k == "charge" then return "Shield +" .. num(f.n)
		elseif f.k == "arcs" then return "Lightning +" .. cut(f.n, 1) .. " m"
		elseif f.k == "rate" then return (RATE[g.id] or "Fire rate") .. " " .. plus(f.x * (GIVES[g.id] or 1)) end
		return (if f.k == "shards" then "Shards " else "Bolts ") .. plus(f.x)
	end
	local function about(p, g, id, s, form, level)
		local f, direct, say = s.fx, s.direct, SAY[s.fx.k]
		local now, with, gives, line
		if say then now, with, gives, line = say(f, g, form, direct, level) elseif LINE[f.k] then line = LINE[f.k](f, g) end
		p.now, p.with, p.text = now, with, line or TRUE[g.id .. "/" .. id] or s.line
		if f.k == "rule" and not TRUE[g.id .. "/" .. id] then
			local cost = if string.sub(s.cost, 1, 7) == "nothing" or s.cost == "" then nil else s.cost
			if now ~= s.before or with ~= s.after or gives ~= cost then p.text = first_up(with) .. (if string.find(with, "[%.!]$") then "" else ".") end
		end
		local less = if direct < 1 then "its own hits do " .. percent(1 - direct) .. " less" else nil
		p.gives_up = if gives and less then gives .. "; " .. less else gives or less
	end
	local function panel_node(st, g, id, level, form, v)
		local c, n = g.cell[id], g.node[id]
		local t = c or n
		local p: any = {}
		local kind, why = look(st, g, id, level)
		local now = numbers(st, g, nil)
		local with = if why and (why.no == "Level" or why.no == "Mega" or why.no == "Unknown") then nil else numbers(st, g, { id }, if why and why.no == "Fork" then rests(st, g, id) else nil)
		if c then
			p.top, p.title = "Weapon perk", c.name
			about(p, g, id, c, form, level)
			local o = g.opens[id]
			if o and #o.nodes > 0 then
				p.around = {}
				for i, a in o.nodes do p.around[i] = { kind = v.nodes[a].kind, look = v.nodes[a].look } end
			end
			for _, q in v.pairs do
				if q[1] == id or q[2] == id then p.pair = { { id = q[1], name = g.cell[q[1]].name }, { id = q[2], name = g.cell[q[2]].name } } end
			end
		else
			p.top, p.title, p.big = "Small node", v.nodes[id].name, true
			if t.fx.k == "rate" then p.text = LINE.rate(t.fx, g) end
		end
		local r = row_of(t.fx)
		if now and not SAY[t.fx.k] then
			p.sum = now[r].name
			p.now = now[r].text
			if kind ~= "own" and with then p.with = with[r].text end
		end
		if n and now then
			local all = {}
			for _, x in g.nodes do all[#all + 1] = x.id end
			for _, x in g.cells do if x.fx and x.direct == 1 then all[#all + 1] = x.id end end
			local full = numbers(st, g, all)
			p.sums = {}
			for _, k in ORDER do
				local a = now[k]
				if not a or not a.own or full[k].own <= 0 or (#p.sums == 4 and k ~= r) then continue end
				if #p.sums == 4 then table.remove(p.sums) end
				p.sums[#p.sums + 1] = { kind = a.kind, name = a.name, value = plus(a.own), share = math.clamp(a.own / full[k].own, 0, 1),
					with_share = if k == r and with and kind ~= "own" then math.clamp(with[k].own / full[k].own, 0, 1) else nil }
			end
		end
		if kind == "own" then
			local list = Shop.falls(st, g, id)
			if c and p.with then p.now, p.with = p.with, nil end
			do
				local sum, own = 0, Store.own_of(st, g.id)
				for _, x in list do sum += own[x] end
				p.falls = "Give back: " .. many(sum, "Shard") .. (if #list > 1 then ", with " .. many(#list - 1, "node") .. " that " .. (if #list == 2 then "needs" else "need") .. " it" else "")
			end
			return p
		end
		if why and why.no == "Fork" then
			local sum, own, list = 0, Store.own_of(st, g.id), Shop.swap_falls(st, g, id)
			for _, x in list do sum += own[x] end
			if #list > 0 then p.falls = many(#list, "node goes", "nodes go") .. " with the swap, " .. many(sum, "Shard") .. " back" end
		else
			p.price = many(t.price, "Shard")
			if c and (kind == "buy" or kind == "near") and Shop.brought(st, g, lv, id) then p.falls = BROUGHT end
		end
		p.can = why == nil
		if why then
			closed(p, why, level, Store.balance(st))
			if why.no == "NoPath" then
				local way, sum = Shop.plan(st, g, lv, id, level)
				if way then
					p.closed2 = "The whole way: " .. many(#way, "node") .. ", " .. many(sum, "Shard")
				end
			end
		end
		return p
	end
	local function panel_side(st, g, id, level, form, v)
		local m, side, s = decision(g, id)
		local other = m.sides[2 - side]
		local p: any = { top = "Choice at level " .. m.level, title = s.name }
		about(p, g, id, s, form, level)
		local base = s.base and g.cell[s.base]
		if base and not Store.own_of(st, g.id)[s.base] then
			if Fx.adds(s.fx) then p.text = (if p.text then p.text .. " " else "") .. "Brings " .. base.name .. " with it." end
		elseif base and base.fx and base.fx.k == s.fx.k then
			p.now = select(2, SAY[s.fx.k](base.fx, g, form, base.direct, level))
		end
		if other.fx then p.pair = { { id = m.level .. "/a", name = m.sides[1].name }, { id = m.level .. "/b", name = m.sides[2].name } } end
		local now, why = choice(st, g, m.level), choice_why(st, g, m)
		if now == side then
			p.now, p.with, p.falls = p.with or p.now, nil, "Giving it back is free"
		elseif why then closed(p, why, level, 0)
		elseif now then p.swap = true
		else p.can, p.price = true, "free" end
		return p
	end
	local out = {}
	local KEPT = "This save came without its Mastery. A copy is kept: mod settings, Take the kept copy."
	local function news(st): { string }?
		if st.later then return { "This save comes from a newer version of Arsenal Mastery. What you earn now is not saved." } end
		local n, list = st.news, {}
		if st.kept then return { KEPT } end
		if st.free then list[1] = "The free nodes of the old version are off. Levels, Shards and bought nodes stay." end
		if not n then return if st.free then list else nil end
		if n[1] > 0 then list[#list + 1] = many(n[1], "node was", "nodes were") .. " removed in this update, " .. many(n[2], "Shard") .. " returned" end
		if n[3] > 0 then list[#list + 1] = many(n[3], "node", "nodes") .. " of Ratchet removed in this update, " .. many(n[3], "point") .. " returned" end
		if n[4] > 0 then list[#list + 1] = "Arsenal Mastery could not read all of this save. A copy of it was kept." end
		return list
	end
	-- The page was open: what it had to tell is told.
	function out.told() local st = env.store(); st.news, st.free, st.kept = nil, nil, nil end
	-- How many nodes go when this one takes the place of the other of its pair.
	function out.swap_falls(grid, id): number
		local g = d.by[grid]
		return if grid ~= "ratchet" and g and g.cell[id] then #Shop.swap_falls(env.store(), g, id) else 0
	end
	-- What exactly goes, as one word: a warning counts for this and nothing else.
	function out.swap_list(grid, id): string
		local g = d.by[grid]
		return if grid ~= "ratchet" and g and g.cell[id] then grid .. "/" .. id .. ":" .. table.concat(Shop.swap_falls(env.store(), g, id), " ") else ""
	end
	function out.view(grid, chosen): any
		local st = env.store()
		if grid == "ratchet" and env.hero then
			local v = env.hero.view(st, chosen)
			v.lang, v.strip, v.news = env.lang and env.lang() or 0, out.strip(st), news(st)
			return v
		end
		local g = d.by[grid]
		if not g then return nil end
		local a, o, w = About[g.id], st.own[g.id], env.set()[g.id]
		local level, form, own = Store.level(st, g.id), form_of(st, g), Store.own_of(st, g.id)
		local v: any = { kind = "weapon", grid = g.id, lang = env.lang and env.lang() or 0, name = if form >= 5 then a.name5 else a.name, class = a.model[form] or a.model[1], form = "V" .. form, level = level,
			known = o ~= nil, shards = Store.balance(st), nodes = {}, links = {}, pairs = {}, segments = {}, lines = g.lines, through = {}, strip = out.strip(st), way = 0, news = news(st) }
		if o then v.way = Levels.way(w, o) end
		local perks, small, on = { 0, 0 }, { 0, 0 }, Shop.reached(g, own)
		local function put(id, count): any
			Slice.step()
			local l, why = look(st, g, id, level, on)
			count[2] += 1
			if l == "own" then count[1] += 1 end
			local n = { look = l, mega = if why and why.no == "Mega" then true else nil }
			v.nodes[id] = n
			return n
		end
		local forks = {}
		for _, c in g.cells do
			if c.fx then
				local n = put(c.id, perks)
				n.layer, n.icon = c.layer, a.icons[c.id]
				n.have, n.need = Shop.around(g, on, c.id)
				if c.fork then
					if forks[c.fork] then v.pairs[#v.pairs + 1] = { forks[c.fork], c.id } else forks[c.fork] = c.id end
				end
			else
				-- Not built: a bend in the line, with as much light as the owned nodes around it give.
				local near, have = g.bend[c.id] or {}, 0
				for _, id in near do if id == "start" or own[id] then have += 1 end end
				if #near > 1 then v.through[c.id] = if have > 1 then "own" elseif have > 0 then "near" else "lock" end
			end
			for _, l in c.links do v.links[#v.links + 1] = { l, c.id } end
		end
		for _, f in g.first do v.links[#v.links + 1] = { "start", f } end
		for _, n in g.nodes do
			put(n.id, small).kind = SIGN[n.fx.k]
			v.segments[n.id] = { n.ends[1], n.ends[2] }
		end
		v.perks, v.small, v.decisions = perks, small, {}
		for _, m in g.miles do
			local why, now, ids = choice_why(st, g, m), choice(st, g, m.level), {}
			for i, s in m.sides do
				if not s.fx then continue end
				local id = m.level .. "/" .. (if i == 1 then "a" else "b")
				ids[#ids + 1] = id
				v.nodes[id] = { layer = 4, decision = m.level, icon = a.icons[id], look = if why then "lock" elseif now == i - 1 then "own" elseif now then "off" else "buy", mega = if why and why.no == "Mega" then true else nil }
			end
			if #ids > 0 then v.decisions[#v.decisions + 1] = { level = m.level, ids = ids } end
		end
		if chosen and v.nodes[chosen] then
			local n = v.nodes[chosen]
			if n.decision then
				n.name = select(3, decision(g, chosen)).name
				v.panel = panel_side(st, g, chosen, level, form, v)
			else
				n.name = if g.cell[chosen] then g.cell[chosen].name else title(g, g.node[chosen])
				v.panel = panel_node(st, g, chosen, level, form, v)
			end
			if st.later and (v.panel.can or v.panel.swap) then v.panel.can, v.panel.swap = nil, nil; closed(v.panel, { no = "Later" }, level, 0) end
			if v.panel.gives_up then v.panel.gives_up = first_up(v.panel.gives_up) .. "." end
		end
		return v
	end
	function out.strip(st)
		local list = {}
		if env.hero then list[1] = { grid = "ratchet", class = 0 } end
		for _, g in d.grids do
			if st.own[g.id] then
				local m = About[g.id].model
				list[#list + 1] = { grid = g.id, class = m[form_of(st, g)] or m[1] }
			end
		end
		return list
	end
	local function act(st, g, key, id): (any, any)
		if not st.own[g.id] then return nil, { no = "Unknown" } end
		local m, side = decision(g, id)
		if m then
			if key == "back" then
				if choice(st, g, m.level) ~= side then return nil, { no = "NotOwned" } end
				return Shop.unchoose(st, g, m.level)
			end
			if choice(st, g, m.level) == side then return nil, { no = "Owned" } end
			return Shop.choose(st, g, lv, m.level, side)
		end
		local level = Store.level(st, g.id)
		if key == "back" then return Shop.take_back(st, g, id) end
		-- Only a swap that takes nothing along is done without having been asked for as one.
		if key == "swap" or (look(st, g, id, level) == "off" and #Shop.swap_falls(st, g, id) == 0) then return Shop.swap(st, g, lv, id, level) end
		if key == "take" then return Shop.buy(st, g, lv, id, level) end
		local ids, e = Shop.plan(st, g, lv, id, level)
		if not ids then return nil, e end
		return Shop.buy_many(st, g, lv, ids, level)
	end
	function out.press(key, grid, id): (boolean, any)
		local st = env.store()
		if not id or not (key == "take" or key == "way" or key == "swap" or key == "back") then return false, { no = "Unknown" } end
		-- What is bought in a save that cannot be written would be gone with the next load.
		if st.later then return false, { no = "Later" } end
		local ok, e
		if grid == "ratchet" and env.hero then ok, e = env.hero.press(st, key, id)
		elseif d.by[grid] then ok, e = act(st, d.by[grid], key, id)
		else return false, { no = "Unknown" } end
		if not ok then return false, e end
		if env.changed then env.changed() end
		return true, nil
	end
	return out
end
return V
