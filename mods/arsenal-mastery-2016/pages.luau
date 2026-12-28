--!strict
local Slice = require("slice")
local S = {}
local SHARE = 0.006
local ALL, R3, L3, NONE = 0xffff, 0x0400, 0x0200, 0xffffffff
local HERO, HERO_KEY = 255, "KeyH"
local LATER = 6
function S.new(env): any
	return { env = env, up = false, last = nil, down = false, mask = 0, later = 0, held = 0, want = nil, faults = 0, waits = 0, job = nil, text = nil }
end
local function pc(name): any
	local ok, v = pcall(function() return omni.fields.rac3.pc[name] end)
	return if ok and type(v) == "number" then v else nil
end
function S.close(p)
	if not p.up then return end
	p.up, p.job, p.text = false, nil, nil
	p.later, p.waits = LATER, LATER
	p.mask = bit32.bor(p.mask, p.held)
	pcall(p.env.page.close)
end
local function fault(p, e)
	p.faults += 1
	if p.faults <= 20 then p.env.say("page, fault " .. p.faults .. ": " .. string.sub(tostring(e), 1, 300)) end
	p.env.page.live = false
	S.close(p)
end
local function target(p, base)
	local id = if base and base ~= NONE and base ~= HERO then p.env.base_of(base) else nil
	return if id and p.env.known(id) then id else p.env.first(base == HERO)
end
local function open(p, grid)
	p.up = true
	p.job = Slice.job(function()
		p.env.page.open(p.env.logic, grid)
		return p.env.page.tick()
	end)
end
local function key_down(names)
	for name in string.gmatch(tostring(names or ""), "[^,%s]+") do
		local ok, v = pcall(omni.key, name)
		if ok and v then return true end
	end
	return false
end
local last: any = nil
function S.busy() return last ~= nil and last.up and last.job ~= nil end
function S.tick(p, mode, keys): string?
	-- At the vendor only while the offers are there to choose from: not over his question, the armor or his way in and out.
	local there = (mode == "pause" or (mode == "vendor" and pc("shop_offers") ~= 0)) and p.env.page ~= nil
	last = p
	if p.waits > 0 then p.waits -= 1 end
	if not there then
		S.close(p)
		p.down, p.hero, p.want = true, true, nil
		p.last = pc("upgrade_request")
		return nil
	end
	local ask = pc("upgrade_request")
	local base = nil
	if ask and p.last and ask ~= p.last and ask ~= 0 then base = ask % 256 end
	p.last = ask
	local down, hero = key_down(keys), key_down(HERO_KEY)
	local key = down and not p.down
	if hero and not p.hero and (not key or (p.up and p.env.page.chosen() ~= "ratchet")) then p.want = HERO end
	local pressed = key or p.want
	if not base and p.want == HERO then base = HERO end
	p.down, p.hero, p.want = down, hero, nil
	if not p.up then
		if (base or pressed) and p.waits == 0 then
			local grid = target(p, base or pc("weapon_cursor"))
			if grid then open(p, grid) end
		end
		if not p.up then return nil end
	else
		local page = p.env.page
		-- Sample on every field, including while a previous draw is yielding.
		-- Never change its grid until the page next consumes input.
		local tab = page.tabs()
		if (base or pressed) and not tab then
			local grid = target(p, base or pc("weapon_cursor"))
			local current = page.chosen()
			if grid and current and (current == "ratchet") ~= (grid == "ratchet") then
				page.jump(grid, not (down or hero))
			elseif key or (hero and base == HERO) then
				S.close(p)
				return nil
			end
		end
	end
	p.job = p.job or Slice.job(p.env.page.tick)
	local done, ok, t = Slice.run(p.job, SHARE)
	if not done then
		if p.text then
			pcall(omni.capture_mouse, true)
			pc("mod_overlay")
		end
		return p.text
	end
	p.job = nil
	if not ok then fault(p, t); return nil end
	p.text = t
	if not t then S.close(p) end
	return t
end
function S.pad(p, port, report)
	if port ~= 0 then return end
	local now = bit32.bxor(buffer.readu8(report, 0) * 256 + buffer.readu8(report, 1), ALL)
	local new = bit32.band(now, bit32.bnot(p.held))
	p.held = now
	local sticks = 0
	if buffer.len(report) >= 6 then
		local x, y = buffer.readu8(report, 4) - 127, buffer.readu8(report, 5) - 127
		if math.abs(x) > 47 then sticks = if x < 0 then 0x8000 else 0x2000 end
		if math.abs(y) > 47 then sticks = bit32.bor(sticks, if y < 0 then 0x1000 else 0x4000) end
	end
	if p.env.page then p.env.page.pad = bit32.bor(now, sticks) end
	if p.up then
		if bit32.band(new, R3 + L3) ~= 0 then p.want = if bit32.band(new, L3) ~= 0 then HERO else R3 end
		p.mask = now
		buffer.writeu8(report, 0, 0xff)
		buffer.writeu8(report, 1, 0xff)
		for i = 2, math.min(buffer.len(report), 6) - 1 do buffer.writeu8(report, i, 0x80) end
		for i = 6, buffer.len(report) - 1 do buffer.writeu8(report, i, 0) end
		return
	end
	local ok, mode = pcall(omni.mode)
	if ok and (mode == "pause" or mode == "vendor") and bit32.band(new, R3 + L3) ~= 0 then p.want = if bit32.band(new, L3) ~= 0 then HERO else R3 end
	if p.later > 0 then
		p.later -= 1
		p.mask = bit32.bor(p.mask, now)
	end
	p.mask = bit32.band(p.mask, now)
	if p.mask ~= 0 then
		local w = bit32.bxor(bit32.band(now, bit32.bnot(p.mask)), 0xffff)
		buffer.writeu8(report, 0, w // 256)
		buffer.writeu8(report, 1, w % 256)
	end
end
return S
