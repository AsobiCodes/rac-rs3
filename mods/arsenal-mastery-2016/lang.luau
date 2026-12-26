--!nonstrict
local Slice = require("slice")
local RAW = { require("data/lang_1"), require("data/lang_2"), require("data/lang_3"), require("data/lang_4") }
local Lang = {}
local words = {} :: { [string]: string }
local now = 0
local known = {} :: { [string]: string }
function Lang.use(n): boolean
	if n == now then return n ~= 0 end
	now, words, known = 0, {}, {}
	if not RAW[n] then return false end
	local rows, count = {}, 0
	for a, b in string.gmatch(RAW[n], "([^\t\n]+)\t([^\n]*)\n") do
		rows[a] = b
		count += 1
		if count % 40 == 0 then Slice.step() end
	end
	words, now = rows, n
	return true
end
local function lookup(t)
	local r = words[t]
	if r then return r end
	if not string.find(t, "%d") then return nil end
	local values = {}
	local key = string.gsub(t, "%d+%.?%d*", function(n)
		local tail = string.sub(n,-1) == "."
		values[#values+1] = if tail then string.sub(n,1,-2) else n
		return if tail then "#." else "#"
	end)
	r = words[key]
	if not r then return nil end
	local i = 0
	return (string.gsub(r, "#", function() i += 1; return values[i] end))
end
local function resolve(t)
	local result = lookup(t)
	if result then return result end
	local group, count = string.match(t, "^(.-)(  %d+ / %d+)$")
	if group then
		local g = lookup(group)
		if g then return g .. count end
	end
	local name = string.match(t, "^of (.+)$")
	local line, base = string.match(t, "^(.-) Brings (.+) with it%.$")
	if not base then base = string.match(t,"^Brings (.+) with it%.$") end
	if name or base then
		local n = lookup(name or base)
		local before = if line then resolve(line) else ""
		if before and n then
			local pattern = words[if base then "Brings {name} with it." else "of {name}"]
			return before .. (if base then " " else "") .. string.gsub(pattern,"{name}",function() return n end)
		end
	end
	local main, boss = string.match(t, "^(.-) (Every .+ of a boss's health counts as a kill%.)$")
	if main then
		local a,b = lookup(main),lookup(boss)
		if a and b then return a .. " " .. b end
	end
	local bare = string.match(t,"^(.*)%.$") or t
	local first, penalty = string.match(bare,"^(.*); (its own hits do .+ less)$")
	local s = first or bare
	local a = lookup(s) or lookup(string.lower(string.sub(s,1,1)) .. string.sub(s,2))
	local b = if penalty then lookup(penalty) else ""
	if a and b then return a .. (if penalty then ", " .. b else "") .. (if bare ~= t then "." else "") end
	return nil
end
function Lang.tr(t)
	if now == 0 or type(t) ~= "string" then return t end
	local r = known[t]
	if not r then
		r = resolve(t) or t
		known[t] = r
	end
	return r
end
local PANEL = { "top", "title", "text", "now", "with", "sum", "gives_up", "price", "closed", "closed2", "falls" }
function Lang.view(v)
	if not v or not Lang.use(v.lang or 0) then return v end
	local tr = Lang.tr
	v.name = tr(v.name)
	for _, n in v.nodes do n.name = tr(n.name) end
	for i, t in v.news or {} do v.news[i] = tr(t) end
	local p = v.panel
	if p then
		for _, k in PANEL do p[k] = tr(p[k]) end
		for _, q in p.sums or {} do q.name, q.value = tr(q.name), tr(q.value) end
		for _, q in p.pair or {} do q.name = tr(q.name) end
	end
	return v
end
function Lang.resolve(t) return resolve(t) end
return Lang
