--!strict
local omni = omni
local function say(t) omni.log("[mastery] " .. t) end
if not (omni.has("omni.events") and omni.has("omni.mobys") and omni.has("rac3.item_table") and omni.has("rac3.am3.save_pack")) then
	say("this version of the game has no place for the mod: it does nothing")
	return
end
local G, Built = require("game"), require("built")
local host = {
	items = function() local ok, v = pcall(function() return omni.fields.rac3.item_table end); return if ok and type(v) == "number" then v else 0 end,
	hero = function() return omni.mobys({ class = 0, max = 1 })[1] end,
	enemies = function() return omni.mobys({ enemy = true, max = 256 }) end,
	held = function(): number?
		local v = omni.fields.rac3.hero.in_hand_slot
		return if v >= 0 then v else nil
	end,
	things = function(classes) return omni.mobys({ class = classes, max = 256 }) end,
	cast = if omni.has("omni.raycast") then omni.raycast else nil,
}
local g = G.new(host, Built.off)
for _, l in g.log do say(l) end
g.rebalanced = omni.setting("balance") == "rebalanced"
g.lv.xp_limit = omni.setting("xp_limit") ~= false
g.on = omni.setting("active") ~= false
g.off = not g.on
local herofx: any = nil
local function hero_does(name, ...): (any, any)
	if not herofx or not herofx[name] then return nil end
	local ok, r, s = pcall(herofx[name], ...)
	if ok then return r, s end
	local x = herofx
	herofx = nil
	pcall(x.settle)
	say("Ratchet's tree, fault in " .. name .. ", off until the next start: " .. string.sub(tostring(r), 1, 300))
	return nil
end
g.hero_does = hero_does
host.store = function() return g.st end
local faults = 0
-- A hook failed inside a function of the game: off until the next start, whatever the setting says.
host.broken = function()
	faults = math.max(faults, 3)
	pcall(G.rest, g)
	g.on = false
	-- The loader may stop the mod now, `saving` too: what the save gets then is this.
	pcall(G.write, g, omni.save.set)
end
host.playing = function() return g.field ~= nil and herofx ~= nil end
host.tree, host.sites, host.say = g.tree, function() return g.sites end, say
if g.tree_works then
	local ok, x = pcall(require, "herofx")
	herofx = if ok then x else nil
	host.perks = g.perks
	hero_does("start", host, g.d)
end
G.leave(g)
local ALWAYS = { [G.settle] = true, [G.rest] = true, [G.leave] = true, [G.load] = true, [G.replace] = true, [G.save] = true, [G.write] = true, [G.pause] = true, [G.mark] = true, [G.new_game] = true, [G.packs] = true }
local function safe(f, ...): any
	if faults >= 3 and not ALWAYS[f] then return nil end
	local ok, r, s = pcall(f, ...)
	if ok then return r, s end
	faults += 1
	say("fault " .. faults .. ": " .. string.sub(tostring(r), 1, 300))
	g.field = nil
	pcall(G.settle, g)
	if faults >= 3 then g.on = false; say("switched off until the next start") end
	return nil
end
local pages: any = nil
do
	local ok, e = pcall(function()
		local Page, View, Pages = require("page"), require("view"), require("pages")
		local names = {}
		for _, w in g.d.grids do names[w.base] = w.id end
		local logic = View.new({ data = g.d, levels = g.lv, hero = if g.tree_works then g.tree else nil, store = function() return g.st end, set = function() return G.set(g) end,
			lang = function()
				local b = omni.read("u8", 0x143a07)
				return if b >= 2 and b <= 5 then b - 1 else 0
			end, changed = function() G.bought(g) end })
		pages = Pages.new({ page = Page, logic = logic, say = say, base_of = function(base) return names[base] end, known = function(id) return g.st.own[id] ~= nil end,
			first = function(hero)
				local l = logic.strip(g.st)
				if not hero then
					local ok, held = pcall(host.held)
					local id = ok and held and names[held]
					if id and g.st.own[id] then return id end
					for _, entry in l do if entry.grid ~= "ratchet" then return entry.grid end end
				end
				return l[1] and l[1].grid
			end })
	end)
	if not ok then say("the pages are not there: " .. string.sub(tostring(e), 1, 300)) end
end
local function hook(id, f)
	if not omni.has(id) then say(id .. " is missing"); return end
	omni.hook(id, function(...)
		local r = table.pack(pcall(f, ...))
		if r[1] then return table.unpack(r, 2, r.n) end
		host.broken()
		error(r[2], 0)
	end)
end
hook("rac3.am3.save_pack", function(original, to) safe(G.packs, g); return original(to) end)
hook("rac3.am3.hit", function(original, who, record)
	local d = original(who, record)
	return if d == nil then nil else safe(G.hit, g, who, record, d) or d
end)
hook("rac3.am3.kill", function(original, who, flags, extra)
	safe(G.kill, g, who)
	hero_does("kill", who)
	local ok, r = pcall(original, who, flags, extra)
	if not ok then G.unkill(g, who); hero_does("cancel_kill"); error(r, 0) end
	hero_does("killed", who)
	return r
end)
hook("rac3.am3.birth", function(original, who) local r = original(who); safe(G.born, g, who); return r end)
hook("rac3.am3.bolts", function(original, who, least, most)
	local a, b = safe(G.drop, g, who, least, most)
	return original(who, a or least, b or most)
end)
hook("rac3.am3.shield", function(original, damage) safe(G.shield, g, damage); return original(damage) end)
if omni.has("rac3.am3.hurt") then hook("rac3.am3.hurt", function(original, amount)
	local left = safe(G.hurt, g, amount) or amount
	if left >= 0.5 then original(math.round(left)) end
end) end
hook("rac3.am3.held_update", function(original, object)
	local ran = false
	safe(G.held, g, object, function() ran = true; return original(object) end)
	return if ran then nil else original(object)
end)
omni.on("mode", function(new)
	if new == "pause" then safe(G.pause, g, omni.save.set)
	elseif new ~= "gameplay" then safe(G.rest, g)
	else safe(G.again, g) end
	if new == "vendor" then safe(G.vendor, g) end
end)
omni.on("level_unloading", function() safe(G.settle, g); safe(G.mark, g); safe(G.leave, g) end)
omni.on("new_game", function(plus) if not plus then safe(G.new_game, g) end end)
omni.on("save_loaded", function() safe(G.load, g, omni.save.get) end)
omni.on("saving", function(slot) safe(G.write, g, omni.save.set, if type(slot) == "number" then slot else nil) end)
local copy = omni.setting("kept_copy")
omni.on("setting", function(key, value)
	if key == "kept_copy" and value ~= copy then
		copy = value
		if value == true then safe(G.take_kept, g) end
	end
	if key == "xp_limit" then g.lv.xp_limit = value ~= false; g.changes += 1 end
	if key == "balance" then g.rebalanced = value == "rebalanced"; g.fresh = true end
	if key == "active" then
		g.on = faults < 3 and value ~= false
		g.off = value == false
		if not g.on then safe(G.rest, g) end
	end
end)
omni.on_frame(function()
	local mode = omni.mode()
	safe(G.frame, g, mode == "gameplay")
	if mode == "vendor" then safe(G.vendor, g) end
end)
local card: any = nil
omni.on_frame(function()
	if card == nil then
		local ok, v = pcall(function() return omni.fields.rac3.pc.hud_items end)
		card = if ok and type(v) == "number" and v >= 1 then require("hud").new(v >= 2, v >= 3) else false
	end
	if not card or not g.on or G.comic() then return end
	local text = safe(require("hud").text, card, g.d.grids, g.st, G.set(g), g.lv, g.changes, g.epoch, g.p.risen)
	if text then omni.draw.text(0, 0, text) end
end)
omni.on_frame(function()
	local mode = omni.mode()
	if pages and g.on and not G.comic() then
		local text = require("pages").tick(pages, mode, omni.setting("open_key"))
		if text then omni.draw.text(0, 0, text) end
	elseif pages then
		require("pages").close(pages)
	end
end)
if pages and omni.on_pad then omni.on_pad(function(port, report) require("pages").pad(pages, port, report) end) end
say("ready")
