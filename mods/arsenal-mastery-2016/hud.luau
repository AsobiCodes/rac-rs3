--!strict
local Levels, Shop = require("levels"), require("shop")
local H = {}
-- What the mod tells the game's own pages of its weapons: the one source for the HUD, the wheel, the weapon page and the pause (engine
-- omni/hud_items.rs). `full`: the weapon page reads the version, the damage, the way to the next level and the magazine too. `all`: also the
-- rounds that wait outside of the game's magazine while the memory holds the game's numbers, the damage of a hit itself, and which rise of
-- the version was a real one: `EPOCH RISES FROM`, a new epoch with every load.
function H.new(full: boolean?, all: boolean?): any return { set = nil, st = nil, rev = nil, run = nil, seen = {}, rows = {}, text = nil, full = full == true, all = all == true } end
local WATCH = { "level", "xp", "game", "floor", "more" }
-- The damage as a share of the game's own for the same version: the game's "Power" times this is the real one.
local function page_part(h, st, g, lv, set, epoch, r): string
	local k, o, w = Shop.kit(st, g, lv, set), st.own[g.id], set[g.id]
	local from, to = w.need[o.level], w.need[o.level + 1]
	local hit = math.max(k.hit * k.direct, 1)
	local span = if to then math.max(math.ceil(to - from), 1) else 0
	local have = if to then math.max(o.xp - from, 0) else 0
	-- The weapon page accepts only whole numbers. Round the same fraction
	-- as the bar against the displayed target, never show full before a rise.
	if span > 0 and lv.xp_limit ~= false then
		have = math.min(span - 1, math.floor(Levels.way(w, o) * span + 0.5))
	end
	return string.format(" %d %.4f %d %d %d", k.version, hit / math.max(g.stats.damage[1][k.version] or 1, 0.001),
		have, span, Shop.limit(k))
		.. (if h.all then string.format(" %d %.4f %d %d %d", o.more, hit, epoch or 0, if r then r.n else 0, if r then r.from else k.version) else "")
end
-- `rev` rises with every purchase, every node given back, every version and every load (G.changes).
function H.text(h, grids, st, set, lv, rev: number?, epoch: number?, risen: any?): string?
	local all = h.st ~= st or h.set ~= set or h.rev ~= rev or h.run ~= st.run
	h.st, h.set, h.rev, h.run = st, set, rev, st.run
	local new = all
	for i, g in grids do
		local o, seen = st.own[g.id], h.seen[i]
		if not seen then seen = {}; h.seen[i] = seen end
		local other = all or seen.own ~= o
		seen.own = o
		for _, k in WATCH do
			local v = if o then o[k] else nil
			if seen[k] ~= v then seen[k], other = v, true end
		end
		if other then
			new = true
			h.rows[i] = if o then string.format("%d %.4f %d", g.base, Levels.way(set[g.id], o), o.level) .. (if h.full and lv then page_part(h, st, g, lv, set, epoch, risen and risen[g.id]) else "") else false
		end
	end
	if not new then return h.text end
	local rows = {}
	for i in grids do if h.rows[i] then rows[#rows + 1] = h.rows[i] end end
	h.text = if #rows > 0 then "\1hud1\n" .. table.concat(rows, "\n") else nil
	return h.text
end
return H
