--!strict
-- What the player owns in one save. Nothing "spent" is stored: the balance is what was earned minus the prices paid, and every price is kept with
-- its node, so an update that makes a node dearer takes nothing from what was bought before.
-- Rules for every update: an id that is not known stays in the save (only a row in data/ids.luau moves it or pays it back); a save of an older
-- form is taken over step by step; one of a later version is played as far as it can be read, and never written over.
local Ids = require("data/ids")
local S = {}
S.VERSION = 7
function S.new(earned): any
	return { earned = earned or 0, cells = {}, own = {}, choice = {}, run = 0, nano = 0, tree = Ids.tree }
end
local function sub(t, k)
	local v = t[k]
	if not v then v = {}; t[k] = v end
	return v
end
function S.own_of(st, w) return st.cells[w] or {} end
function S.put(st, w, id, price) sub(st.cells, w)[id] = price end
function S.level(st, w) return if st.own[w] then st.own[w].level else 1 end
local function spent_of(st)
	local spent = 0
	for _, l in st.cells do for _, p in l do spent += p end end
	return spent
end
function S.balance(st) return math.max(0, math.floor(st.earned) - spent_of(st)) end
local function good(n) return type(n) == "number" and n == n and n >= 0 and n < math.huge end
local FIELDS = { "level", "xp", "seen", "game", "floor", "more" }
-- A number that went wrong costs that number, never the block.
function S.pack(st)
	local cells, own, choice = {}, {}, {}
	for w, l in st.cells do
		local ids = {}
		for id, p in l do ids[#ids + 1] = id .. "=" .. p end
		table.sort(ids)
		if #ids > 0 then cells[w] = table.concat(ids, " ") end
	end
	for w, o in st.own do
		local f = {}
		for i, k in FIELDS do f[i] = string.format("%.14g", if good(o[k]) then o[k] else 0) end
		if o.away == 1 then f[#f + 1] = "1" end
		own[w] = table.concat(f, " ")
	end
	for w, l in st.choice do
		local c = {}
		for level, side in l do c[#c + 1] = level .. "=" .. side end
		table.sort(c)
		if #c > 0 then choice[w] = table.concat(c, " ") end
	end
	return { id = st.id, rev = st.rev, at = st.at, v = S.VERSION, tree = st.tree, earned = st.earned, run = st.run, nano = st.nano, cells = cells, own = own, choice = choice, news = st.news and table.concat(st.news, " "), free = if st.free then 1 else nil }
end
local function whole(n) return good(n) and n % 1 == 0 end
local function key(v): string
	if type(v) ~= "table" then return tostring(v) end
	local o = {}
	for k, x in v do o[#o + 1] = tostring(k) .. ":" .. key(x) end
	table.sort(o)
	return "{" .. table.concat(o, ",") .. "}"
end
S.key = key
-- A short word for a long text.
function S.hash(text: string): string
	local a, b = 7919, 5381
	for i = 1, #text do
		local c = string.byte(text, i)
		a = (a * 131 + c) % 4294967296
		b = (b * 33 + c) % 4294967296
	end
	return string.format("%08x%08x", a, b)
end
-- One game has one name, made once and kept in its block; `rev` rises when a write holds something new; `at` is the moment of the game it was
-- written in (Progress.print). A block of before 1.1.7 gets its name from what it holds: loaded twice it is the same game.
local names = 0
function S.name(): string
	names += 1
	local ok, t = pcall(function() return os.time() end)
	return S.hash(table.concat({ if ok then t else 0, os.clock(), math.random(), tostring({}), names }, " "))
end
-- Each entry by itself: one that cannot be read does not take the others with it.
local function parts(j, name, each): boolean
	local t = j[name]
	if t == nil then return true end
	if type(t) ~= "table" then return false end
	local fine = true
	for w, text in t do
		if type(w) == "string" and type(text) == "string" then
			if not each(w, text) then fine = false end
		else fine = false end
	end
	return fine
end
local function pairs_of(text, each): boolean
	local fine = true
	for x in string.gmatch(text, "%S+") do
		local id, p = string.match(x, "^(.+)=(.-)$")
		local n = tonumber(p)
		if id and good(n) then fine = each(id, n) and fine else fine = false end
	end
	return fine
end
-- The store, and how the block was: "now", "old", "later" or "broken" (then the store holds what could be read).
function S.read(j): (any, string)
	local st = S.new()
	if type(j) ~= "table" then return st, "broken" end
	local fine = whole(j.v) and j.v >= 1 and (j.tree == nil or whole(j.tree))
	st.tree = if whole(j.tree) then j.tree else 1
	st.id = if type(j.id) == "string" and #j.id > 0 and #j.id <= 32 then j.id else "o" .. S.hash(key(j))
	st.rev, st.at = if whole(j.rev) then j.rev else 0, if type(j.at) == "string" then j.at else nil
	st.run, st.nano = if good(j.run) then j.run else 0, if good(j.nano) then j.nano else 0
	fine = parts(j, "cells", function(w, t) return pairs_of(t, function(id, p) S.put(st, w, id, p); return true end) end) and fine
	fine = parts(j, "own", function(w, t)
		local v = {}
		for x in string.gmatch(t, "%S+") do v[#v + 1] = tonumber(x) or -1 end
		local o, all = {}, true
		for i, k in FIELDS do
			all = all and good(v[i])
			o[k] = if good(v[i]) then v[i] else 0
		end
		-- These are places in a list: a part of a number or a version that does not exist would stop the mod in play.
		for k, most in { level = 250, game = 8, floor = 8 } do
			local n = math.clamp(math.floor(o[k]), 0, most)
			if n ~= o[k] then o[k] = n; all = false end
		end
		o.level = math.max(o.level, 1)
		if v[#FIELDS + 1] == 1 then o.away = 1 end
		st.own[w] = o
		return all
	end) and fine
	fine = parts(j, "choice", function(w, t)
		return pairs_of(t, function(l, side)
			local level = tonumber(l)
			if not (whole(level) and (side == 0 or side == 1)) then return false end
			sub(st.choice, w)[level] = side
			return true
		end)
	end) and fine
	if type(j.news) == "string" then
		local n = {}
		for x in string.gmatch(j.news, "%d+") do n[#n + 1] = tonumber(x) end
		if #n == 4 then st.news = n end
	end
	st.free = j.free == 1 or nil
	st.body = if type(j.body) == "string" and #j.body < 100 then j.body else nil
	-- What is owned was paid for, so at least that much was earned.
	if good(j.earned) then st.earned = j.earned else st.earned, fine = spent_of(st), false end
	if (whole(j.v) and j.v > S.VERSION) or st.tree > Ids.tree then return st, "later" end
	return st, if not fine then "broken" elseif j.v < S.VERSION or st.tree < Ids.tree then "old" else "now"
end
local function tell(st, nodes, shards, points, broken)
	local n = st.news or { 0, 0, 0, 0 }
	st.news = { n[1] + nodes, n[2] + shards, n[3] + points, math.max(n[4], broken) }
end
local function place(name): (string, string, number?, number?)
	local w, id = string.match(name, "^([^/]+)/(.+)$")
	assert(w and id, "ids: " .. name)
	local level, side = string.match(id, "^@(%d+)/([ab])$")
	return w, id, tonumber(level), if side then (if side == "a" then 0 else 1) else nil
end
local function move(st, change)
	-- Everything is taken out before anything is put in: two nodes may have changed names with each other.
	local moved = {}
	for from, to in change do
		local w, id, level, side = place(from)
		local list = (if level then st.choice else st.cells)[w]
		local had = list and list[level or id]
		if had == nil or (level and had ~= side) then continue end
		list[level or id] = nil
		if to then moved[#moved + 1] = { to, had }
		elseif w == "ratchet" then tell(st, 0, 0, 1, 0)
		elseif not level and had > 0 then tell(st, 1, had, 0, 0) end
	end
	for _, m in moved do
		local w, id, level, side = place(m[1])
		if level then sub(st.choice, w)[level] = side; continue end
		local there = S.own_of(st, w)[id]
		if there and w == "ratchet" then tell(st, 0, 0, 1, 0)
		elseif there and math.min(there, m[2]) > 0 then tell(st, 1, math.min(there, m[2]), 0, 0) end
		S.put(st, w, id, math.max(there or 0, m[2]))
	end
end
function S.update(st)
	for tree = st.tree + 1, Ids.tree do
		if Ids.changes[tree] then move(st, Ids.changes[tree]) end
		st.tree = tree
	end
end
-- From the mod's own save block. The Shards of 0.9.x (key "am16", stays untouched) are taken over once.
-- Second value: false = the block is from a later version, do not write. `st.before`: the block as it was, to be kept beside the new one.
function S.from_save(get): (any, boolean)
	local j = get("am3")
	if j == nil then
		local old = get("am16")
		return S.new(if type(old) == "table" and good(old.earned) then old.earned else 0), true
	end
	local st, how = S.read(j)
	-- Until form 5 damage nodes came by themselves, at price 0 (Shop.drop_gifts).
	st.gifts = not (type(j) == "table" and whole(j.v) and j.v >= 6) or nil
	if how == "later" then st.later = true; return st, false end
	if how == "now" then return st, true end
	S.update(st)
	-- Until form 7 every kill after V5 counted 32 times: what was really earned stays, on the new curve (N60: 3,300 points = level 20 = V5).
	-- The level comes from the points again (G.load); what is bought stays bought.
	if type(j) == "table" and whole(j.v) and j.v < 7 then
		for _, o in st.own do
			local first = o.seen / 32
			if o.game >= 5 and o.xp > first then o.xp = first + (o.xp - first) / 32 end
		end
		st.relevel = true
	end
	if how == "broken" then tell(st, 0, 0, 0, 1); st.broken = true end
	st.before = j
	return st, true
end
-- Something of the player's is in it.
function S.used(st) return st.earned > 0 or spent_of(st) > 0 or next(st.cells.ratchet or {}) ~= nil end
-- What was earned and bought, as one word. It changes only when the player gains or spends something, not when a weapon is seen for the first
-- time: the game compares it before it lets one state take the place of another (engine omni/slot_keep.rs).
function S.progress(st): string
	local n, c = 0, 0
	for _, l in st.cells do for _ in l do n += 1 end end
	for _, l in st.choice do for _ in l do c += 1 end end
	return string.format("%.14g %d %d", st.earned, n, c)
end
function S.describe(st): string
	local n = 0
	for _, l in st.cells do for _ in l do n += 1 end end
	return math.floor(st.earned) .. " Shards earned, " .. S.balance(st) .. " free, " .. n .. " nodes"
end
-- Copies of what was there when an empty state took its place: newest first, `KEEP` of them, none twice.
S.KEEP = 5
function S.join(...): any
	local out, there = {}, {}
	for _, list in { ... } do
		if type(list) ~= "table" then continue end
		for _, e in ipairs(list) do
			if #out >= S.KEEP or type(e) ~= "table" or type(e.store) ~= "table" then continue end
			local k = key(e.store)
			if not there[k] then there[k] = true; out[#out + 1] = e end
		end
	end
	return out
end
return S
