--!strict
local F = {}
F.TPS = 50
local function ticks(v) return math.max(0, math.round((v or 0) * F.TPS)) end
local WHOLE = { mag = 1, crate = 1, pierce = 1, refund = 1, jump = 1, sweep = 1, clean = 1, room = 1, streak = 1, crowd = 1, nth = 1, chain = 1 }
local KNOWN = { burn = 1, stun = 1, slow = 1, blast = 1, bolts = 1, drop = 1, charge = 1, killcharge = 1, reflect = 1, arcs = 1, near = 1, chain_add = 1,
	chain_hold = 1, shards = 1, burst = 1, hold = 1, catch = 1, mark = 1, rage = 1, heatcold = 1, wounded = 1, morebolts = 1, rate = 1 }
local Rules = require("rules")
local TIMES = { "s", "every", "most_s", "share_s" }
function F.effect(j): any
	local k = j.k
	if k == "rule" then return Rules.read(j) end
	if not (WHOLE[k] or KNOWN[k]) then error('unknown effect "' .. tostring(k) .. '"', 0) end
	if WHOLE[k] and not (j.n and j.n >= 1 and j.n % 1 == 0 and j.n < 10000) then error(tostring(j.n) .. " is not a whole number of shots", 0) end
	local o = table.clone(j)
	o.direct, o.price = nil, nil
	for _, t in TIMES do if o[t] then o[t] = ticks(o[t]) end end
	if k == "stun" then o.after, o.every = math.max(j.after or 1, 1), o.every or 0 end
	if k == "near" then o.m, o.far, o.less = j.m or 0, j.far or 0, j.less or 1 end
	if k == "chain_add" then o.most = ticks(j.most) end
	if k == "mark" then o.most = math.max(j.most or 99, 1) end
	if k == "chain" then
		local gaps = {}
		for i, g in j.gaps or {} do gaps[i] = { level = g.level or 1, s = ticks(g.s) } end
		if #gaps == 0 then error("a chain needs gaps {level, s}", 0) end
		o.gaps, o.x, o.boss_x, o.share = gaps, j.x or 1, j.boss_x or j.x or 1, j.share or 0
		o.share_s, o.add, o.most, o.hold = o.share_s or 0, 0, 0, 0
	end
	return o
end
function F.adds(f) return (f.k == "rule" and f.adds == true) or f.k == "chain_add" or f.k == "chain_hold" or (f.k == "mark" and f.hot == true) end
local FACTOR = { blast = 1, bolts = 1, catch = 1, mark = 1, near = 1, streak = 1, nth = 1, wounded = 1, crowd = 1, rage = 1 }
function F.dead(f, direct, base, row): string?
	local k, x, n = f.k, f.x or 0, f.n or 0
	local ammo = row.max > 0 and row.crate < 1000
	local hit = row.hit * direct
	if not ammo and (k == "mag" or k == "refund" or k == "sweep" or k == "clean") then return "the weapon has no ammo" end
	if k == "crate" and (not ammo or row.crate == 0) then return "no crate fills this weapon" end
	if k == "crate" and row.crate >= row.max then return "one crate fills it already" end
	if (k == "jump" or k == "burst") and not (x > 0 and x <= 1 and (f.m or 0) > 0) then return "it reaches nobody" end
	if k == "sweep" and (f.hits or 0) < 2 then return "every shot would be free" end
	if (k == "hold" or k == "catch" or k == "room") and base ~= 0x87 then return "only the Suck Cannon sucks" end
	if (k == "burn" or k == "heatcold") and ((f.s or 0) == 0 or x * hit < 1) then return "the burn is below 1 point of damage" end
	if (k == "stun" or k == "slow") and (f.s or 0) < 2 then return "the time is below 2 game ticks" end
	if k == "pierce" and not (x * hit > 0) then return "the further hit does no damage" end
	if (k == "hold" or k == "chain_add" or k == "chain_hold" or k == "mark") and (f.s or 0) == 0 then return "it lasts no time" end
	if FACTOR[k] and not (x > 1 and x < math.huge) then return "the factor is not above 1" end
	if k == "near" and not (f.m > 0) then return "it reaches nowhere" end
	if (k == "streak" or k == "nth" or k == "crowd") and n < 2 then return "it counts no hits" end
	if k == "chain" then
		if n < 2 or (f.s or 0) == 0 or not (f.x > 1 or (f.x == 1 and f.free and ammo)) then return "the chain gives nothing" end
		if not (f.share >= 0 and f.share < 1) then return "the chain has no fit share" end
	end
	if (k == "drop" or k == "reflect" or k == "morebolts" or k == "shards" or k == "rate") and not (x > 0 and x <= 1) then return "the share is not between 0 and 1" end
	if (k == "charge" or k == "killcharge" or k == "arcs") and not (n > 0 and n < math.huge) then return "it adds nothing" end
	if k == "rage" and (not ((f.step or 0) > 0) or (f.s or 0) == 0) then return "it adds nothing" end
	if (k == "charge" or k == "killcharge" or k == "reflect" or k == "arcs" or k == "rage") and base ~= 0x16 then return "only the Shield Charger has a shield" end
	return nil
end
return F
