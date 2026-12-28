--!nonstrict
local Shapes, Slice, Lang = require("page_shapes"), require("slice"), require("lang")
local Page = {}
local LIVE = true
Page.live = LIVE
local FONT = { head = "ChakraPetch-Bold", bold = "ChakraPetch-SemiBold", plain = "ChakraPetch-Medium", size = 0.92, head_size = 0.86 }
local WORDS = {
	{ nanotech = "Nanotech", next_at = "next point at", left = "Points left", now = "Now", node = "With this node", perk = "With this perk", gives = "Gives up:", one = "Choose one · swap for free", around = "Nodes around it", all = "All your nodes together", price = "Price", take = "Take", buy = "Buy", swap = "Swap", nodes = "nodes", perks = "perks", small = "small nodes",
		k = { arrows = "Arrows", stick = "Stick", enter = "Enter", back = "Backspace", space = "Space", esc = "Esc" }, h = { choose = "Choose", pair = "Swap pair", back = "Give back", weapon = "Weapon", weapons = "Weapons", leave = "Back" } },
	{ nanotech = "Nanotech", next_at = "prochain point à", left = "Points restants", now = "Actuel", node = "Avec ce nœud", perk = "Avec cet atout", gives = "En échange :", one = "Un seul choix · échange gratuit", around = "Nœuds autour", all = "Tous vos nœuds réunis", price = "Prix", take = "Prendre", buy = "Acheter", swap = "Échanger", nodes = "nœuds", perks = "atouts", small = "petits nœuds",
		k = { arrows = "Flèches", stick = "Stick", enter = "Entrée", back = "Retour arr.", space = "Espace", esc = "Échap" }, h = { choose = "Choisir", pair = "Échanger", back = "Rendre", weapon = "Arme", weapons = "Armes", leave = "Retour" } },
	{ nanotech = "Nanotech", next_at = "nächster Punkt bei", left = "Punkte übrig", now = "Jetzt", node = "Mit dem Knoten", perk = "Mit der Fähigkeit", gives = "Dafür:", one = "Eins wählen · Wechsel gratis", around = "Knoten ringsum", all = "Alle deine Knoten zusammen", price = "Preis", take = "Nehmen", buy = "Kaufen", swap = "Wechseln", nodes = "Knoten", perks = "Fähigkeiten", small = "kleine",
		k = { arrows = "Pfeile", stick = "Stick", enter = "Enter", back = "Rücktaste", space = "Leer", esc = "Esc" }, h = { choose = "Wählen", pair = "Wechseln", back = "Zurückgeben", weapon = "Waffe", weapons = "Waffen", leave = "Zurück" } },
	{ nanotech = "Nanotech", next_at = "próximo punto a los", left = "Puntos libres", now = "Ahora", node = "Con este nodo", perk = "Con esta mejora", gives = "A cambio:", one = "Elige una · cambio gratis", around = "Nodos cercanos", all = "Todos tus nodos juntos", price = "Precio", take = "Tomar", buy = "Comprar", swap = "Cambiar", nodes = "nodos", perks = "mejoras", small = "nodos peq.",
		k = { arrows = "Flechas", stick = "Stick", enter = "Intro", back = "Retroceso", space = "Espacio", esc = "Esc" }, h = { choose = "Elegir", pair = "Cambiar", back = "Devolver", weapon = "Arma", weapons = "Armas", leave = "Atrás" } },
	{ nanotech = "Nanotech", next_at = "prossimo punto a", left = "Punti rimasti", now = "Adesso", node = "Con questo nodo", perk = "Con questo bonus", gives = "In cambio:", one = "Scegline uno · cambio gratis", around = "Nodi intorno", all = "Tutti i tuoi nodi insieme", price = "Prezzo", take = "Prendi", buy = "Compra", swap = "Scambia", nodes = "nodi", perks = "bonus", small = "nodi piccoli",
		k = { arrows = "Frecce", stick = "Levetta", enter = "Invio", back = "Backspace", space = "Spazio", esc = "Esc" }, h = { choose = "Scegli", pair = "Scambia", back = "Restituisci", weapon = "Arma", weapons = "Armi", leave = "Indietro" } },
}
local L = WORDS[1]
local ICE, GOLD, WHITE, PALE = "70edffff", "ffd36cff", "f3fcffff", "c3d6e6ff"
local NONE = "00000000"
local W, H = 2560, 1440
local out = {} :: { string }
local s = nil :: any
local beat: () -> ()
local f, floor, cos, sin, rad = string.format, math.floor, math.cos, math.sin, math.rad
local function put(t)
	out[#out + 1] = t
	if #out % 8 == 0 then Slice.step() end
end
local function n1(v) return f("%.1f", v) end
local OUTLINE, PAGE = 160, 12000
local points, longest = 0, 0
local function room(n)
	if points + n > PAGE then return false end
	points += n
	longest = math.max(longest, n)
	return true
end
local function thin(p)
	local n = #p / 2
	if n <= OUTLINE then return p end
	local step, q = math.ceil(n / (OUTLINE - 1)), {}
	for i = 0, n - 1, step do q[#q + 1] = p[2 * i + 1]; q[#q + 1] = p[2 * i + 2] end
	if (n - 1) % step ~= 0 then q[#q + 1] = p[2 * n - 1]; q[#q + 1] = p[2 * n] end
	return q
end
local function dim(c, k)
	return k >= 1 and c or string.sub(c, 1, 6) .. f("%02x", floor(tonumber(string.sub(c, 7, 8), 16) * k + 0.5))
end
local function pts(p, x, y, k)
	local r = table.create(#p)
	for i = 1, #p, 2 do
		r[i] = n1(x + p[i] * k)
		r[i + 1] = n1(y + p[i + 1] * k)
	end
	return table.concat(r, " ")
end
local function line(p, w, c, x, y, k, closed) p = thin(p); if not room(#p / 2) then return end; put(f("%s %.2f %s %s", closed and "O" or "L", w, c, pts(p, x or 0, y or 0, k or 1))) end
local function dash(p, w, c, on, off, x, y, k) p = thin(p); if not room(#p / 2) then return end; put(f("D %.2f %s %.1f %.1f %s", w, c, on, off, pts(p, x or 0, y or 0, k or 1))) end
local function fill(p, a, b, x, y, k) p = thin(p); if not room(#p / 2) then return end; put(f("F %s %s %s", a, b or a, pts(p, x or 0, y or 0, k or 1))) end
local function gon(n, r, turn, a, b, w, edge, x, y)
	if n < 3 then n = math.clamp(math.ceil(4.6 * math.sqrt(r)), 14, 64) end
	if not room(n) then return end
	put(f("N %d %.1f %d %.2f %s %s %s %.1f %.1f", n, r, turn, w, a, b, edge, x, y))
end
local function disc(r, a, b, w, edge, x, y) gon(0, r, 0, a, b, w, edge, x, y) end
local function glow(rx, ry, c, x, y) put(f("G %.1f %.1f %s %.1f %.1f", rx, ry, c, x, y)) end
local function arc(rx, ry, a0, a1, w, c, x, y) if not room(math.clamp(2 * math.max(rx, ry), 24, 160)) then return end; put(f("A %.1f %.1f %.1f %.1f %.2f %s %.1f %.1f", rx, ry, a0, a1, w, c, x, y)) end
local function width(t, size, face)
	face = face or "plain"
	local a, w = Shapes.advance[FONT[face]], 0
	for _, c in utf8.codes(t) do w += a and a[utf8.char(c)] or 0.6 end
	return w * size * (face == "head" and FONT.head_size or FONT.size)
end
local function text(face, size, al, c, x, y, t, max)
	if max and max > 0 then
		local wide = width(t, size, face)
		if wide > max * 1.5 then size *= max * 1.5 / wide * 1.45 / 1.5 end
	end
	put(f("T %s %.1f %s %.0f %s %.1f %.1f %s", FONT[face], size * (face == "head" and FONT.head_size or FONT.size), al, max or 0, c, x, y, t))
end
local tight = 1
local function has(look) return look == "own" or look == "off" end
-- What can be bought now: a ring that breathes, laid over the finished picture (`beat`).
local function ready(n, r, turn, c, x, y)
	if n < 3 then n = 48 end
	s.ready[#s.ready + 1] = { n, r, turn, c, x, y }
end
local function wrap(face, size, c, x, y, step, max, t, indent)
	local now, dx = "", indent or 0
	size, step = size * tight, step * tight
	for word in string.gmatch(t, "%S+") do
		local try = now == "" and word or now .. " " .. word
		if (now ~= "" or dx > 0) and width(try, size, face) > max - dx then
			if now ~= "" then text(face, size, "l", c, x + dx, y, now, max - dx) end
			y += step
			now, dx = word, 0
		else
			now = try
		end
	end
	if now ~= "" then text(face, size, "l", c, x + dx, y, now, max - dx) end
	return y + step
end
local function lines(face, size, max, t)
	local now, n = "", 1
	size *= tight
	for word in string.gmatch(t, "%S+") do
		local try = now == "" and word or now .. " " .. word
		if now ~= "" and width(try, size, face) > max then n += 1; now = word else now = try end
	end
	return n
end
local function icon(name, k, c, w, x, y)
	for _, q in Shapes.icons[name] or {} do line(q[2], w, c, x, y, k, q[1] == 1) end
end
local function sign(kind, k, c, x, y)
	local r = {}
	local shape = Shapes.kinds[kind] or Shapes.kinds.damage
	for _, q in shape do
		if q[1] == 1 then
			local p = thin(q[2])
			if room(#p / 2) then r[#r + 1] = pts(p, x, y, k) end
		else line(q[2], 1.6, c, x, y, k) end
	end
	if #r > 0 then put(f("H %s %s %s", c, c, table.concat(r, " | "))) end
end
local function plate(x, y, w, h, cut, lean, a, b, lw, edge)
	local l, r = math.max(lean, 0), math.max(-lean, 0)
	local p = { cut, l, w - cut, r, w, r + cut, w, h - r - cut, w - cut, h - r, cut, h - l, 0, h - l - cut, 0, l + cut }
	fill(p, a, b, x, y)
	if lw > 0 then line(p, lw, edge, x, y, 1, true) end
end
local function box(x, y, w, h, a, b, lw, edge)
	local p = { 0, 0, w, 0, w, h, 0, h }
	fill(p, a, b, x, y)
	if lw > 0 then line(p, lw, edge, x, y, 1, true) end
end
local function bar(x, y, w, h, share, with)
	box(x, y, w, h, "041226cc", "041226cc", 1.6, "3f7f9fff")
	local a = math.clamp(share, 0, 1) * w
	if a > 1 then box(x, y, a, h, "2f9bd6ff", "5fd6f2ff", 0, NONE) end
	if with and with > share then box(x + a, y, (math.clamp(with, 0, 1) - share) * w, h, GOLD, GOLD, 0, NONE) end
end
local LAYER = { { 4, 0 }, { 0, 0 }, { 6, 30 }, { 6, 30 } }
local function ears(q, small, x, y)
	for t = 45, 315, 90 do
		local c, d = cos(rad(t)), sin(rad(t))
		local a, b, m = q * 1.1, q * 1.32, small
		fill({ a * c + m * d, a * d - m * c, b * c, b * d, a * c - m * d, a * d + m * c }, GOLD, GOLD, x, y)
	end
end
local function badge(name, r, x, y, k, edge, c)
	disc(r * 0.36, "081c34ff", "081c34ff", 1.8, dim(edge, k), x + r * 0.83, y + r * 0.83)
	icon(name, r * 0.36 / 19, dim(c, k), 2.6, x + r * 0.83, y + r * 0.83)
end
local function crown(r, own, ic, x, y, k)
	glow(r * 3, r * 3, dim("ffa030e0", own and 1 or k), x, y)
	for t = 0, 350, 10 do
		local b = t % 30 == 0 and 1.78 or 1.62
		local c, d = cos(rad(t)), sin(rad(t))
		line({ r * 1.42 * c, r * 1.42 * d, r * b * c, r * b * d }, 1.6, dim(GOLD, 0.85 * k), x, y)
	end
	gon(6, r * 1.32, 30, dim("1a1430ff", 0.86 * k), dim("1a1430ff", 0.86 * k), 1.6, dim("b98328ff", k), x, y)
	if own then
		gon(6, r * 1.13, 30, "ffe99aff", "e59426ff", 4, "fff3c4ff", x, y)
		icon(ic, r / 37, "2a1a06ff", 4, x, y)
		badge("check", r * 1.1, x, y, 1, "c9fbffff", "8df5ffff")
	else
		gon(6, r * 1.12, 30, dim("5e3a14ff", k), dim("2a1826ff", k), math.max(2.4, r * 0.09), dim("ffc64dff", k), x, y)
		gon(6, r * 0.94, 30, NONE, NONE, 1, dim("ffe9a6ff", 0.45 * k), x, y)
		icon(ic, r / 30, dim("ffe08aff", k), 3.4, x, y)
	end
	for t = 30, 330, 60 do disc(math.max(1.8, r * 0.075), dim("ffe9a6ff", k), dim("ffe9a6ff", k), 0, NONE, x + r * 1.32 * cos(rad(t)), y + r * 1.32 * sin(rad(t))) end
end
local function perk(layer, r, look, ic, on, x, y, mega)
	local n, turn = LAYER[layer][1], LAYER[layer][2]
	local k = look == "lock" and 0.38 or 1
	if on then glow(r * 2.7, r * 2.7, "ffb23cb0", x, y) end
	if layer == 4 then
		crown(r, look == "own", ic, x, y, look == "lock" and (on and 0.75 or 0.4) or look == "near" and 0.75 or 1)
	else
		if on and k < 1 then k = 0.8 end
		local col = "c9f8ffff"
		if look == "own" then
			glow(r * 2.1, r * 2.1, "4fd9ffb0", x, y)
			gon(n, r * 1.2, turn, "06182fbf", "06182fbf", 1.8, "2f9fc4ff", x, y)
			gon(n, r, turn, "c0f8ffff", "1f9cc9ff", math.max(1.8, r * 0.085), "d6fbffff", x, y)
			col = "04223bff"
		elseif look == "buy" then
			gon(n, r * 1.2, turn, "06182fcc", "06182fcc", 0, NONE, x, y)
			gon(n, r, turn, "07203eff", "07203eff", math.max(2.4, r * 0.11), ICE, x, y)
			col = "9fe6f7ff"
		elseif look == "near" then
			gon(n, r * 1.2, turn, "06182fcc", "06182fcc", 0, NONE, x, y)
			gon(n, r, turn, "07203eff", "07203eff", math.max(1.8, r * 0.07), "4f9db8ff", x, y)
			col = "76afc4ff"
		elseif look == "off" then
			gon(n, r * 1.2, turn, "06182fd8", "06182fd8", 1.6, "2f6f8fff", x, y)
			gon(n, r, turn, "0a2440ff", "0a2440ff", math.max(1.6, r * 0.06), "4a8199ff", x, y)
			col = "6d9db3ff"
		else
			gon(n, r * 1.2, turn, dim("050f22ff", 0.8 * k), dim("050f22ff", 0.8 * k), 1.4, dim("2c4a66ff", k), x, y)
			gon(n, r, turn, dim("13233dff", k), dim("13233dff", k), math.max(1.6, r * 0.06), dim("5d7f9aff", k), x, y)
			col = dim("9fbdd2ff", k)
		end
		icon(ic, r / (layer == 1 and 38 or 33), col, 3.4, x, y)
		if look == "own" and layer ~= 1 then badge("check", r, x, y, 1, "c9fbffff", "8df5ffff") end
	end
	if look == "lock" and not mega then badge("lock", r, x, y, k, "6f90a9ff", "b4cbdcff") end
	if look == "buy" then ready(n, r * 1.2, turn, layer == 4 and "ffd36c" or "8ff4ff", x, y) end
	if on then
		gon(n, r * 1.52, turn, NONE, NONE, r * 0.1, GOLD, x, y)
		ears(r * 1.52, r * 0.16, x, y)
	end
end
local function dot(kind, r, look, on, x, y, still)
	local k = look == "lock" and (on and 0.7 or 0.32) or 1
	if on then glow(r * 3.6, r * 3.6, "ffb23cb0", x, y) end
	if look == "own" or look == "off" then
		glow(r * 1.9, r * 1.9, "4fd9ff90", x, y)
		gon(6, r * 1.16, 0, "8ff0fdff", "6fdcf2ff", r * 0.1, "e6fdffff", x, y)
		sign(kind, r * 0.065, "062a45ff", x, y)
	elseif look == "buy" then
		gon(6, r * 1.1, 0, "07203eff", "07203eff", r * 0.15, ICE, x, y)
		sign(kind, r * 0.06, "9fe6f7ff", x, y)
		if not still then ready(6, r * 1.42, 0, "8ff4ff", x, y) end
	elseif look == "near" then
		gon(6, r * 1.1, 0, "07203eff", "07203eff", r * 0.12, "4f9db8ff", x, y)
		sign(kind, r * 0.06, "76afc4ff", x, y)
	else
		gon(6, r * 1.1, 0, dim("0e2240ff", k), dim("0e2240ff", k), 1.8, dim("48708fff", k), x, y)
		sign(kind, r * 0.065, dim("7396b0ff", k), x, y)
	end
	if on then
		gon(6, r * 1.62, 0, NONE, NONE, r * 0.2, GOLD, x, y)
		ears(r * 1.68, r * 0.26, x, y)
	end
end
local function mega(r, x, y)
	disc(math.max(9, r * 0.36), "2a1a06ff", "2a1a06ff", 1.8, "ffc64dff", x + r * 0.83, y + r * 0.83)
	icon("lock", math.max(9, r * 0.36) / 21, "ffe08aff", 2.2, x + r * 0.83, y + r * 0.83)
end
local function side(r, look, ic, on, x, y, shut)
	local k = look == "lock" and (on and 0.85 or 0.55) or 1
	if on or look == "own" then glow(r * 2.6, r * 2.6, "ffb23cb0", x, y) end
	gon(6, r * 1.2, 30, dim("150f24ff", 0.9 * k), dim("150f24ff", 0.9 * k), 1.6, dim("8a6428ff", k), x, y)
	if look == "own" then
		gon(6, r, 30, "ffe99aff", "e59426ff", 2.6, "fff3c4ff", x, y)
		icon(ic, r / 35, "2a1a06ff", 3, x, y)
	else
		gon(6, r, 30, dim("5e3a14ff", k), dim("2a1826ff", k), look == "buy" and 3 or 2, dim(look == "off" and "b98a3eff" or "ffc64dff", k), x, y)
		icon(ic, r / 35, dim(look == "off" and "c9a463ff" or "ffe08aff", k), 2.8, x, y)
	end
	if look == "buy" then ready(6, r * 1.2, 30, "ffd36c", x, y) end
	if look == "lock" and not shut then badge("lock", r, x, y, k, "8a6428ff", "ffe08aff") end
	if on then
		gon(6, r * 1.5, 30, NONE, NONE, r * 0.12, GOLD, x, y)
		ears(r * 1.52, r * 0.2, x, y)
	end
end
local function gauge(r, x, y)
	for a0 = -82, 98, 180 do
		arc(r, r, a0, a0 + 164, 8, "04122aff", x, y)
		arc(r, r, a0, a0 + 164, 4, "35597aff", x, y)
	end
end
local function disc2(x, y, rx, ry, c)
	local e = {}
	for t = 0, 354, 6 do e[#e + 1] = rx * cos(rad(t)); e[#e + 1] = ry * sin(rad(t)) end
	fill(e, c, c, x, y)
end
local function ring(x, y, rx, ry, hole)
	glow(rx * 1.35, ry * 2.2, "1a7fd070", x, y)
	local p = {}
	for t = 0, 180, 6 do p[#p + 1] = rx * cos(rad(t)); p[#p + 1] = ry * sin(rad(t)) + ry * 0.42 end
	p[#p + 1] = -rx; p[#p + 1] = 0; p[#p + 1] = rx; p[#p + 1] = 0
	fill(p, "061426ff", "061426ff", x, y)
	local function el(k, w, c, on, off, a0, a1, dy)
		local e = {}
		for t = a0 or 0, a1 or 360, (a1 or 360) == 360 and 9 or 4 do e[#e + 1] = rx * k * cos(rad(t)); e[#e + 1] = ry * k * sin(rad(t)) + (dy or 0) end
		if on then dash(e, w, c, on, off, x, y) else line(e, w, c, x, y) end
	end
	el(1, 8, "3fd3ffe6", 86, 16, 4, 176, ry * 0.3)
	disc2(x, y, rx, ry, "0b2f63ff")
	el(1, 5, "8df1ffff")
	el(0.95, 13, "46c9ffbf", 40, 5); el(0.85, 9, "46c9ffa6", 5, 8)
	el(0.74, 16, "46c9ff8c", 120, 30); el(0.6, 7, "46c9ff80", 3, 11)
	disc2(x, y, rx * 0.55, ry * 0.55, hole)
	el(0.55, 4, "8df1ffff")
end
local function plate_name(x, y, t)
	local w = width(t, 26) + 44
	x = math.clamp(x, w / 2 + 40 - s.ox, 1870 - w / 2)
	fill({ 11, 0, w, 0, w, 37, w - 11, 48, 0, 48, 0, 11 }, "0a2a52f2", "0a2a52f2", x - w / 2, y - 24)
	line({ 11, 0, w, 0, w, 37, w - 11, 48, 0, 48, 0, 11 }, 2, "58d6f2ff", x - w / 2, y - 24, 1, true)
	text("plain", 26, "c", WHITE, x, y, t)
end
local GATE = { x = 1288, y = 1254, step = 244 }
local function gate_x(v, i) return GATE.x + (i - (#v.decisions + 1) / 2) * GATE.step end
local function places(v)
	local at = {}
	if v.kind == "ratchet" then
		for id, p in Shapes.ratchet.nodes do at[id] = p end
		return at
	end
	local g = Shapes.weapons[v.grid]
	local R = { 25, 32, 39, 54 }
	for k, d in v.decisions or {} do
		local x = gate_x(v, k)
		for i, id in d.ids do at[id] = { #d.ids == 1 and x or x + (i == 1 and -42 or 42), GATE.y, 25 } end
	end
	for id, node in v.nodes do
		local p = g.at[id] or g.nodes[id]
		if p then at[id] = { 742 + p[1] * 10.9, 267 + p[2] * 10.9, node.layer and R[node.layer] or 17 } end
	end
	return at
end
local MOTIF = {
	m = { 2.2, "5fd2f2b8" }, m2 = { 1.3, "5fc4ea73" }, f0 = { 9, "5fd2f221" }, f1 = { 2.6, "5fd2f26b" }, f2 = { 17, "5fd2f213" },
	fill = { 1.5, "6fdcf780", "48bdf021" }, fill2 = { 2.6, "74e2fbd1", "2f9be026" }, brick = { 1.4, "6fd9f58c", "4cc3f221" }, hex = { 1.2, "62cdf04d", "48bdf00d" },
	shell = { 3, "8beeffbf", "4fd4ff1a" }, neck = { 109, "74e2fb80" }, neck2 = { 101, "0d3463ed" }, whip = { 50, "59d2ff47" }, whip2 = { 18, "b6f5ff99" },
	trail = { 7, "6fdcf73d" }, ghost = { 1.6, "8beeff80", "56c7f229" }, dot = { 0, NONE, "a6f4ff66" }, flame = { 1.8, "ffc65a99", "ff9a3a40" },
	glow = { 0, NONE, "4a7cff29" }, hole = { 2.6, "c4b1ffff", "17104aff" }, spark = { 2.6, "ffe08ae6" },
}
local function motif(g, x, y, k)
	for _, q in g.motif do
		local st = MOTIF.m
		for c in string.gmatch(q[2], "%S+") do st = MOTIF[c] or st end
		if st[3] then fill(q[3], st[3], st[3], x, y, k) end
		if st[1] > 0 then line(q[3], st[1], st[2], x, y, k, q[1] == 1) end
	end
end
-- A drawn line in pieces from node to node: each piece ends exactly in the middle of its nodes, also of one that stands a little beside it.
local function pieces(p, stops)
	local cuts, long = {}, { 0 }
	for i = 1, #p - 3, 2 do long[#long + 1] = long[#long] + math.sqrt((p[i + 2] - p[i]) ^ 2 + (p[i + 3] - p[i + 1]) ^ 2) end
	for q, n in stops do
		local far, at, x, y, dx, dy = math.huge, 0, n[1], n[2], 0, 0
		for i = 1, #p - 3, 2 do
			local u, w = p[i + 2] - p[i], p[i + 3] - p[i + 1]
			local z = math.clamp(((x - p[i]) * u + (y - p[i + 1]) * w) / math.max(u * u + w * w, 1e-6), 0, 1)
			local ex, ey = x - p[i] - z * u, y - p[i + 1] - z * w
			local e = ex * ex + ey * ey
			local seg = (i + 1) / 2
			if e < far then far, at, dx, dy = e, long[seg] + z * (long[seg + 1] - long[seg]), ex, ey end
		end
		cuts[q] = { at, dx, dy }
	end
	local out = {}
	for q = 1, #cuts - 1 do
		local a, b = cuts[q], cuts[q + 1]
		local span = math.max(b[1] - a[1], 1e-6)
		local one = { stops[q][1], stops[q][2] }
		for i = 1, #p, 2 do
			local d = long[(i + 1) / 2]
			if d > a[1] + 0.3 and d < b[1] - 0.3 then
				local z = (d - a[1]) / span
				one[#one + 1] = p[i] + a[2] + (b[2] - a[2]) * z
				one[#one + 1] = p[i + 1] + a[3] + (b[3] - a[3]) * z
			end
		end
		one[#one + 1], one[#one + 2] = stops[q + 1][1], stops[q + 1][2]
		out[q] = one
	end
	return out
end
local function weapon_grid(v, at)
	local g = Shapes.weapons[v.grid]
	local x, y, k = 742, 267, 10.9
	motif(g, x, y, k)
	local look = function(id) return id == "start" and "own" or (v.nodes[id] and v.nodes[id].look) or (v.through and v.through[id]) or "lock" end
	-- Bright = both ends are owned, dashed = the way goes on here, dim = not yet. A bend is a perk that is not built.
	local late, bends = {}, {}
	for _, e in v.lines do
		local from, to = g.at[e[1]] or g.nodes[e[1]], g.at[e[2]] or g.nodes[e[2]]
		local ids, stops = { e[1] }, { from }
		for _, id in e[3] do ids[#ids + 1], stops[#stops + 1] = id, g.nodes[id] end
		ids[#ids + 1], stops[#stops + 1] = e[2], to
		local list = pieces(g.curves[e[1] .. ">" .. e[2]] or { from[1], from[2], to[1], to[2] }, stops)
		for i, p in list do
			local a, b = ids[i], ids[i + 1]
			local none = false
			for _, id in { a, b } do
				if id ~= "start" and not v.nodes[id] then
					if v.through[id] then bends[id] = true else none = true end
				end
			end
			if none then continue end
			local m, n = look(a), look(b)
			if m == "own" and n == "own" then
				late[#late + 1] = function() line(p, 14, "2fbdf059", x, y, k); line(p, 5.5, "a5f6ffff", x, y, k) end
			elseif (m == "own" and (n == "buy" or n == "near")) or (n == "own" and (m == "buy" or m == "near")) then
				late[#late + 1] = function() line(p, 7, "071a33ff", x, y, k); dash(p, 3.4, "55c9e6ff", 11, 7, x, y, k) end
			else
				line(p, 6, "071327bf", x, y, k)
				line(p, 2.4, "6f97b3a0", x, y, k)
			end
		end
	end
	for _, d in late do d() end
	for id in bends do
		local c = look(id) == "own" and "a5f6ffff" or "5f87a3ff"
		disc(5.5, c, c, 0, NONE, x + g.at[id][1] * k, y + g.at[id][2] * k)
	end
	for _, e in v.pairs or {} do
		local a, b = at[e[1]], at[e[2]]
		if a and b then
			line({ a[1], a[2], b[1], b[2] }, 121, "9fe9ff80")
			line({ a[1], a[2], b[1], b[2] }, 117, "0c2f57ff")
		end
	end
	local p = g.at.start
	disc(33.7, "06182fff", "06182fff", 2.2, ICE, x + p[1] * k, y + p[2] * k)
	disc(15.9, ICE, ICE, 0, NONE, x + p[1] * k, y + p[2] * k)
	local px, lit
	for k, d in v.decisions or {} do
		local cx, two = gate_x(v, k), #d.ids == 2
		local made = false
		for _, id in d.ids do made = made or look(id) == "own" end
		local half = two and 92 or 50
		if px then line({ px, GATE.y, cx - half, GATE.y }, lit and made and 4 or 2, lit and made and "ffd36cd0" or "8a642880") end
		plate(cx - half, GATE.y - 41, half * 2, 82, 14, 0, "0f2c50d8", "081c38d8", 1.8, made and "ffd36cd0" or "8a6428c0")
		fill({ -27, 0, 27, 0, 21, 24, -21, 24 }, "150f24f0", "150f24f0", cx, GATE.y - 53)
		line({ -27, 0, 27, 0, 21, 24, -21, 24 }, 1.6, made and "ffd36cd0" or "8a6428c0", cx, GATE.y - 53, 1, true)
		text("bold", 20, "c", made and "ffeec2ff" or "d9b469ff", cx, GATE.y - 41, tostring(d.level))
		px, lit = cx + half, made
	end
end
local function ratchet_tree(v)
	local r = Shapes.ratchet
	local late = {}
	local through = v.through or {}
	for _, e in r.links do
		local n = v.nodes[e[2]]
		if not (n or through[e[2]]) or (e[1] ~= "" and not v.nodes[e[1]] and not through[e[1]]) then continue end
		local look = n and n.look or through[e[2]]
		local from = e[1] == "" and "own" or v.nodes[e[1]] and v.nodes[e[1]].look or through[e[1]]
		if look == "own" and from == "own" then late[#late + 1] = e[3]
		elseif from == "own" and look ~= "lock" then dash(e[3], 3, "55c9e6ff", 11, 7)
		else line(e[3], 2, "7fa6c466") end
	end
	for _, p in late do line(p, 13, "2fc4f561") end
	for _, p in late do line(p, 4.5, "a9f7ffff") end
end
local function sign_of(v, id)
	local n, own = v.nodes[id], Shapes.signs[v.grid]
	if own and own[id] then return own[id] end
	if n and n.icon and Shapes.icons[n.icon] then return n.icon end
	if v.kind == "ratchet" then return Shapes.ratchet.icons[id] or Shapes.ratchet.icons[string.gsub(id, "_mid$", "")] or "burst" end
	return Shapes.weapons[v.grid].icons[id] or "burst"
end
local function nodes(v, at)
	local ids = {}
	for id in at do ids[#ids + 1] = id end
	table.sort(ids, function(a, b)
		if (a == s.sel) ~= (b == s.sel) then return b == s.sel end
		return a < b
	end)
	for _, id in ids do
		local n, p = v.nodes[id], at[id]
		if n then
			local on = id == s.sel
			local layer = n.layer
			if v.kind == "ratchet" then layer = p[3] >= 60 and 4 or p[3] >= 30 and 2 or nil end
			if n.decision then side(p[3], n.look, sign_of(v, id), on, p[1], p[2], n.mega)
			elseif layer then
				perk(layer, v.kind == "ratchet" and (layer == 4 and 39 or 31) or p[3], n.look, sign_of(v, id), on, p[1], p[2], n.mega)
				if n.need and n.need > 0 and not on and not has(n.look) and v.kind ~= "ratchet" then gauge(p[3] * (layer == 4 and 1.5 or 1.36) + 2, p[1], p[2]) end
			else
				dot(n.kind, v.kind == "ratchet" and 15.5 or 17, n.look, on, p[1], p[2])
			end
			if n.mega and n.look ~= "own" then mega(layer and p[3] or n.decision and p[3] or 17, p[1], p[2]) end
		end
	end
	s.cut = #out
	local p = at[s.sel]
	if p and v.nodes[s.sel].name then
		local t = v.nodes[s.sel].name
		local w = width(t, 26) + 44
		local r = p[3] * 1.8
		local spots = { { p[1] + r + w / 2, p[2] }, { p[1], p[2] - r - 34 }, { p[1] - r - w / 2, p[2] }, { p[1], p[2] + r + 30 } }
		if not v.nodes[s.sel].layer or v.nodes[s.sel].decision then spots[1], spots[2] = spots[2], spots[1] end
		local best, least
		for i, q in spots do
			local bad = i * 0.1
			if q[1] - w / 2 < 60 - s.ox or q[1] + w / 2 > 1882 or q[2] < 215 or q[2] > 1300 then bad += 9 end
			for id, e in at do
				if id ~= s.sel and v.nodes[id] then
					local dx, dy = math.max(0, math.abs(e[1] - q[1]) - w / 2), math.max(0, math.abs(e[2] - q[2]) - 24)
					if dx * dx + dy * dy < e[3] * e[3] then bad += v.nodes[id].layer and 2 or 1 end
				end
			end
			if not least or bad < least then best, least = q, bad end
		end
		plate_name(best[1], best[2], t)
	end
end
-- The tree uses the centre of its header for Nanotech, so it has no
-- weapon carousel. Keep a direct, clickable route in both directions.
local EMPTY = {
	"Resume play with a weapon", "Reprenez le jeu avec une arme",
	"Mit einer Waffe weiterspielen", "Vuelve al juego con un arma",
	"Riprendi il gioco con un’arma",
}
local function shortcut(v, y)
	local tree = v.kind == "ratchet"
	local target
	for _, entry in v.strip do
		if (entry.grid ~= "ratchet") == tree then target = entry.grid; break end
	end
	if not tree and not target then return end
	local x, half = tree and 816 or 768, tree and 158 or 110
	local label = if tree then L.h.weapons else "Ratchet"
	local edge = if target then GOLD else "668699ff"
	box(x - half, y - 48, half * 2, 96, "113c5bff", "072643ff", 2, edge)
	text("bold", 31, "c", edge, x, y - 19, label)
	if target then
		local key = if tree then (if s.pad then "L1 / R1" else "Q / E") else (if s.pad then "L3" else "H")
		s.keycap(x, y + 20, key)
		s.strip[#s.strip + 1] = { x, y, target, half, 48 }
	else
		text("plain", 22, "c", PALE, x, y + 18, EMPTY[(v.lang or 0) + 1] or EMPTY[1], 292)
	end
end
local function header(v)
	local l, r, y = 46 - s.ox, 2514 + s.ox, 46 - s.oy
	fill({ 30, 0, r - l, 0, r - l, 106, r - l - 30, 130, 0, 130, 0, 26 }, "15517aee", "04152ef0", l, y)
	line({ 30, 0, r - l, 0, r - l, 106, r - l - 30, 130, 0, 130, 0, 26 }, 2.5, "3a9dbdff", l, y, 1, true)
	local x, m = l + 75, y + 65
	glow(90, 90, "4fd9ff60", x, m)
	gon(6, 53, 30, "0d6a7eff", "0b4b66ff", 5, ICE, x, m)
	local star = {}
	for i = 0, 9 do
		local q = i % 2 == 0 and 28 or 12.5
		star[#star + 1] = q * sin(rad(36 * i)); star[#star + 1] = -q * cos(rad(36 * i))
	end
	fill(star, "ffe08aff", "ffc04aff", x, m)
	text("head", 57, "l", WHITE, l + 160, m + 3, "ARSENAL MASTERY", 430)
	shortcut(v, m)
	if v.kind == "ratchet" then
		text("plain", 28, "l", PALE, 1010, y + 44, L.nanotech)
		text("bold", 35, "l", WHITE, 1022 + width(L.nanotech, 28), y + 42, tostring(v.nanotech))
		if v.next_point then
			text("bold", 28, "r", GOLD, 1810, y + 38, tostring(v.next_point))
			text("plain", 28, "r", PALE, 1798 - width(tostring(v.next_point), 28, "bold"), y + 38, L.next_at)
		end
		box(1010, y + 74, 800, 18, "041226cc", "041226cc", 2, "4f8fb0ff")
		box(1011, y + 75, 798 * math.clamp(v.bar or 0, 0, 1), 16, "5fdcf4ff", "2fa9e0ff", 0, NONE)
		text("bold", 68, "r", GOLD, r - 54, y + 64, tostring(v.points))
		text("plain", 28, "r", PALE, r - 54 - width(tostring(v.points), 68, "bold") - 20, y + 78, L.left)
	elseif v.shards then
		text("bold", 46, "r", WHITE, r - 46, y + 66, tostring(v.shards))
		local q = r - 46 - width(tostring(v.shards), 46, "bold") - 50
		sign("shards", 2.3, "b48cffff", q, y + 66)
	end
	if v.kind ~= "weapon" then return end
	local n = #v.strip
	local here = 1
	for i, e in v.strip do if e.grid == v.grid then here = i end end
	local first = math.clamp(here - 3, 1, math.max(1, n - 6))
	local x0 = 1417 - (math.min(n, 7) - 1) * 64.5
	for i = first, math.min(n, first + 6) do
		local cx = x0 + (i - first) * 129
		s.strip[#s.strip + 1] = { cx, y + 65, v.strip[i].grid }
		if i == here then
			fill({ -62, -59, 66, -59, 66, 42, 52, 55, -62, 55 }, "3a4a50e0", "2c4a5ae0", cx, y + 65)
			box(cx - 62, y + 120, 120, 6, GOLD, GOLD, 0, NONE)
		end
		if v.strip[i].class ~= 0 then put(f("I %d %.2f %.1f %.1f %d", i == here and 118 or 98, i == here and 1 or 0.55, cx, y + 65, v.strip[i].class))
		else icon("heart", 1.3, i == here and ICE or "70edff90", 3.4, cx, y + 65) end
	end
	s.keycap(x0 - 129, y + 59, "Q", 4)
	s.keycap(x0 + math.min(n, 7) * 129 - 16, y + 59, "E", 8)
end
-- What an update has to say, under the head of the page.
local function news(v)
	for i, t in v.news or {} do
		local w = math.min(width(t, 27, "bold") + 80, 1120)
		local y = 190 - s.oy + (i - 1) * 58
		box(1280 - w / 2, y, w, 50, "3a2c10f0", "2a1f0cf0", 2.5, GOLD)
		text("bold", 27, "c", WHITE, 1280, y + 26, t, w - 60)
	end
end
local function frame()
	local l, t, w, h = -s.ox, -s.oy, W + 2 * s.ox, H + 2 * s.oy
	local function rim(d, c, lw, col)
		line({ d + c, d, w - d - c, d, w - d, d + c, w - d, h - d - c, w - d - c, h - d, d + c, h - d, d, h - d - c, d, d + c }, lw, col, l, t, 1, true)
	end
	for _, q in { { 0, 0, 80, 0, 0, 80 }, { w, 0, w - 80, 0, w, 80 }, { 0, h, 80, h, 0, h - 80 }, { w, h, w - 80, h, w, h - 80 } } do fill(q, "0a1426ff", "0a1426ff", l, t) end
	rim(5, 70, 12, "0a1426ff"); rim(10, 68, 9, "4f86a8ff"); rim(9, 68, 2.5, "a7e9fbff"); rim(20, 64, 7, "1c4f74ff")
	rim(17, 65, 9, "70edff40"); rim(17, 65, 3.5, ICE)
	for _, k in { 1, -1 } do
		local y = k == 1 and t or t + h
		fill({ -235, 0, 235, 0, 190, 40 * k, -190, 40 * k }, "070d18ff", "070d18ff", 1280, y)
		line({ -235, 0, -190, 40 * k, 190, 40 * k, 235, 0 }, 3, "6fa9c6ff", 1280, y)
		fill({ -205, 8 * k, 205, 8 * k, 196, 17 * k, -196, 17 * k }, "33506eff", "33506eff", 1280, y)
		line({ -172, 31 * k, 172, 31 * k }, 12, "70edff40", 1280, y)
		line({ -172, 31 * k, 172, 31 * k }, 5, ICE, 1280, y)
	end
end
local function keycap(x, y, t, pad)
	if s.pad and pad then t = pad == 4 and "L1" or "R1" end
	local w = math.max(42, width(t, 23, "bold") + 28)
	box(x - w / 2, y - 20, w, 40, "142746ff", "142746ff", 2, "7f9cb8ff")
	text("bold", 23, "c", WHITE, x, y, t)
	return w
end
local function footer(v)
	local tree, k, h = v.kind == "ratchet", L.k, L.h
	local all = {
		{ k.arrows, h.choose, nil, k.stick }, { k.enter, tree and L.take or L.buy, "cross" },
	}
	if v.panel and v.panel.pair then all[#all + 1] = { k.space, h.pair, "triangle" } end
	all[#all + 1] = { k.back, h.back, "square" }
	if #v.strip > 1 then all[#all + 1] = { "Q / E", tree and h.weapons or h.weapon, nil, "L1 / R1" } end
	all[#all + 1] = { k.esc, h.leave, "circle" }
	local function wide(q)
		if not s.pad then return math.max(42, width(q[1], 23, "bold") + 28) end
		if q[3] then return 40 + (q[4] and width(q[4], 23, "bold") + 10 or 0) end
		return width(q[4], 23, "bold") + 28
	end
	local sum = 0
	for _, q in all do sum += wide(q) + 12 + width(q[2], 26) end
	local gap = math.min(52, (2380 + 2 * s.ox - sum) / (#all - 1))
	local x, y = 1280 - (sum + gap * (#all - 1)) / 2, 1351 + s.oy
	for _, q in all do
		local w = wide(q)
		if not s.pad then keycap(x + w / 2, y, q[1])
		elseif q[3] then
			if q[4] then text("bold", 23, "l", WHITE, x, y, q[4]) end
			put(f("K %s 38 %.1f %.1f", q[3], x + w - 20, y))
		else keycap(x + w / 2, y, q[4]) end
		text("plain", 26, "l", PALE, x + w + 12, y, q[2])
		x += w + 12 + width(q[2], 26) + gap
	end
end
local function boxes(p, x, y, w, h, what)
	local b = (w - 72) / 2
	local size = p.big and 42 or 31
	if p.big and h > 118 then size = 31 end
	if not p.with then b = p.big and b or w end
	box(x, y, b, h, "071c3acc", "071c3acc", 2, "3f7f9fff")
	text("plain", 23, "l", "9fc0d8ff", x + 20, y + 28, L.now, b - 30)
	wrap("bold", size, WHITE, x + 20, y + 68, 37, b - 34, p.now)
	if not p.with then return end
	box(x + w - b, y, b, h, "2c3038ee", "23292fee", 2, GOLD)
	line({ x + b + 14, y + h / 2, x + b + 50, y + h / 2 }, 5, GOLD)
	line({ x + b + 38, y + h / 2 - 13, x + b + 52, y + h / 2, x + b + 38, y + h / 2 + 13 }, 5, GOLD)
	text("plain", 23, "l", GOLD, x + w - b + 20, y + 28, what, b - 30)
	wrap("bold", size, WHITE, x + w - b + 20, y + 68, 37, b - 34, p.with)
end
local function middle(v, p, a, b, y)
	if width(p.title or "", 62, "head") > b * 1.2 then
		y = wrap("head", 46, WHITE, a, y - 14, 46, b, p.title) - 5
	else
		text("head", 62, "l", WHITE, a, y, p.title or "", b)
		y += 47
	end
	if p.text then
		line({ a, y, a + b, y }, 2, "3a9dbd99")
		y = wrap("plain", 35, WHITE, a, y + 44, 43, b, string.upper(string.sub(p.text, 1, 1)) .. string.sub(p.text, 2)) - 3
	end
	if p.now then
		if p.sum then
			text("plain", 27, "l", PALE, a, y + 10, p.sum, b)
			y += 38
		end
		local bh = p.big and 118 or 134
		local long = p.big and p.with and math.max(width(p.now, 42, "bold"), width(p.with, 42, "bold")) > (b - 72) / 2 - 34
		if not p.big or long then
			local room = p.with and (b - 72) / 2 - 34 or b - 34
			bh = 60 + 37 * tight * math.max(2, lines("bold", 31, room, p.now), p.with and lines("bold", 31, room, p.with) or 1)
		end
		boxes(p, a, y, b, bh, v.kind == "ratchet" and L.node or v.nodes[s.sel].layer and L.perk or L.node)
		y += bh + 38
	end
	if p.gives_up then
		text("bold", 30, "l", GOLD, a, y, L.gives)
		local t = p.gives_up
		if (v.lang or 0) == 0 and string.find(t, "^%u%l") then t = string.lower(string.sub(t, 1, 1)) .. string.sub(t, 2) end
		y = wrap("plain", 30, PALE, a, y, 39, b, t, width(L.gives .. " ", 30, "bold") + 4) + 6
	end
	if p.falls then y = wrap("plain", 27, GOLD, a, y, 36, b, p.falls) + 4 end
	if p.pair then
		text("plain", 26, "l", "9fc0d8ff", a, y + 4, L.one, b)
		y += 32
		for i, q in p.pair do
			local bx = a + (i - 1) * (b / 2 + 6)
			local on = q.id == s.sel
			box(bx, y, b / 2 - 6, 66, on and "2c3038ee" or "0a2444cc", on and "23292fee" or "0a2444cc", 2, on and GOLD or "3f7f9fff")
			gon(6, 25, 30, "1c668aff", "0a2a4cff", 2, ICE, bx + 42, y + 33)
			icon(sign_of(v, q.id), 0.75, "c9f8ffff", 2.6, bx + 42, y + 33)
			local room = b / 2 - 100
			if width(q.name, 30, "head") > room * 1.2 then wrap("head", 25, WHITE, bx + 82, y + 21, 26, room, q.name)
			else text("head", 30, "l", WHITE, bx + 82, y + 34, q.name, room) end
			s.buttons[#s.buttons + 1] = { bx, y, b / 2 - 6, 66, q.id }
		end
		y += 106
	end
	return y
end
local function panel(v)
	local p = v.panel
	if not p then return end
	local x, y, w = 1886 + s.ox * 0.5, v.kind == "ratchet" and 220 or 236, 592
	local h = 890
	local lean = v.kind == "ratchet" and -6 or 6
	for i = 1, 3 do glow(w * 0.62, h * 0.62, "02081650", x + w / 2, y + h / 2 + 20) end
	plate(x, y, w, h, 26, lean, "15517aed", "04152ef2", 2.5, "3a9dbdff")
	local l, r = math.max(lean, 0), math.max(-lean, 0)
	line({ 0, l + 82, 0, l + 26, 26, l, w * 0.46, l + (r - l) * 0.46 }, 4.5, ICE, x, y)
	line({ w, h - r - 66, w, h - r - 26, w - 26, h - r, w * 0.7, h - r }, 3, "46c8e8cc", x, y)
	local a, b = x + 42, w - 84
	y += 64
	if v.kind == "weapon" then
		local gold = v.nodes[s.sel].decision
		gon(6, 25, 30, "06182fcc", "06182fcc", 1.6, gold and "8a6428ff" or "2f9fc4ff", a + 22, y + 4)
		gon(6, 21, 30, gold and "ffe99aff" or "a8f4ffff", gold and "e59426ff" or "3fbfe2ff", 2, gold and "fff3c4ff" or "d6fbffff", a + 22, y + 4)
		text("bold", 28, "l", gold and GOLD or ICE, a + 60, y + 4, p.top or "", b - 60)
		y += 80
	else
		text("plain", 28, "l", ICE, a, y, p.top or "", b)
		y += 66
	end
	local foot = (v.kind == "ratchet" and 220 or 236) + h
	local warn, high = nil, 0
	if p.swap and s.sure == s.sel then
		warn = Lang.tr("This swap gives back " .. s.many .. (s.many == 1 and " node" or " nodes") .. ". Press again to swap.")
		high = 30 + 34 * lines("bold", 28, w - 108, warn)
	end
	local mark, had, buttons, top = #out, points, #s.buttons, y
	for _, k in { 1, 0.9, 0.8, 0.7 } do
		tight = k
		y = middle(v, p, a, b, top)
		if y <= foot - (p.price and p.can and 105 or warn and high + 30 or 0) or k == 0.7 then break end
		for n = #out, mark + 1, -1 do out[n] = nil end
		for n = #s.buttons, buttons + 1, -1 do s.buttons[n] = nil end
		points = had
	end
	tight = 1
	if not warn and p.around and #p.around > 0 and y < 1040 then
		text("plain", 26, "l", "9fc0d8ff", a, y, L.around, b)
		for i, q in p.around do
			if i <= 7 then dot(q.kind, 22, q.look, false, a + 25 + (i - 1) * 74, y + 53, true) end
		end
	end
	if p.sums then
		if not p.now then y += 16 end
		line({ a, y - 10, a + b, y - 10 }, 2, "3a9dbd99")
		text("plain", 27, "l", PALE, a, y + 24, L.all, b)
		y += 74
		local rows = table.clone(p.sums)
		local last = (v.kind == "ratchet" and 220 or 236) + 890 - (p.price and p.can and 150 or 40)
		local i = #rows
		while i > 0 and y + (#rows - 1) * 68 > last do
			if not rows[i].with_share then table.remove(rows, i) end
			i -= 1
		end
		for _, q in rows do
			local value = q.value
			if width(q.name, 27) + width(value, 27) > b - 78 then value = string.gsub(value, " %(.*%)$", "") end
			local small = math.clamp((b - 78) / (width(q.name, 27) + width(value, 27)), 0.7, 1) * 27
			dot(q.kind, 17, "own", false, a + 22, y)
			text("plain", small, "l", WHITE, a + 62, y - 8, q.name)
			text("plain", small, "r", WHITE, a + b, y - 8, value)
			bar(a + 62, y + 13, b - 62, 9, q.share, q.with_share)
			y += 68
		end
	end
	if p.price and p.can then
		if v.kind == "ratchet" then line({ a, foot - 122, a + b, foot - 122 }, 2, "3a9dbd99") end
		text("plain", 34, "l", GOLD, a, foot - 83, L.price)
		text("bold", 32, "r", GOLD, a + b, foot - 83, p.price)
	end
	if warn then
		box(x + 24, foot - high - 18, w - 48, high, "3a2c10f8", "2a1f0cf8", 2.5, GOLD)
		wrap("bold", 28, "ffeec2ff", x + 54, foot - high + 14, 34, w - 108, warn)
	end
	y = foot + 20
	if p.can or p.swap then
		glow(360, 90, "ffb23c30", x + w / 2, y + 50)
		fill({ 14, 0, w - 6, 5, w, 15, w, 100, 4, 100, 4, 15 }, "ffe08aff", "eba535ff", x, y)
		line({ 14, 0, w - 6, 5, w, 15, w, 100, 4, 100, 4, 15 }, 2, "fff0bcff", x, y, 1, true)
		text("bold", 45, "c", "1b1405ff", x + w / 2, y + 51, p.swap and L.swap or v.kind == "ratchet" and L.take or L.buy, w - 40)
		s.buttons[#s.buttons + 1] = { x, y, w, 100, "take" }
	elseif p.closed then
		plate(x + 14, y, w - 21, 100, 12, 0, "0f3157ee", "0a2444ee", 2.5, GOLD)
		local tx = x + 122
		if p.need then
			local q = 360 * math.min(1, (p.have or 0) / p.need)
			arc(29, 29, 0, 360, 8, "3f6584ff", x + 76, y + 50)
			if q > 0 then arc(29, 29, -90, -90 + q, 8, GOLD, x + 76, y + 50) end
			text("bold", 25, "c", WHITE, x + 76, y + 50, f("%d/%d", p.have or 0, p.need))
		else icon("lock", 1.35, GOLD, 3.4, x + 76, y + 50) end
		text("bold", 29, "l", "ffeec2ff", tx, y + (p.closed2 and 34 or 50), p.closed, w - 150)
		if p.closed2 then text("plain", 26, "l", PALE, tx, y + 69, p.closed2, w - 150) end
	end
end
local HERO, GUN = "M hero 507 275 896 896 0.45 0.402", "487 560 560 0.7 0.692"
local function still(v)
	if v.kind == "ratchet" then
		local x, y = 955, 700
		for i = 1, 3 do glow(150 + i * 110, 260 + i * 90, "3fa8ff38", x, y + 60) end
		ring(x, 1157, 318, 42, "03122cff")
		fill({ -286, 455, -150, 60, 150, 60, 286, 455 }, "58d8ff00", "58d8ff40", x, y)
		gon(6, 208, 30, "0a2a4cb0", "061a34d0", 3, "2f9fc4ff", x, y)
		gon(6, 176, 30, "1c668ae0", "0a2a4cf0", 8, ICE, x, y)
		icon("heart", 5.2, "c9f8ffff", 15, x, y)
	else
		local x = 411 - s.ox * 0.5
		glow(420, 420, "3fa8ff50", x, 770)
		ring(x, 1107, 345, 62, "020a1cff")
	end
end
local function left(v)
	local x = 106 - s.ox * 0.5
	if v.kind == "ratchet" then
		text("head", 74, "l", WHITE, x, 250, v.name)
		text("plain", 30, "l", PALE, x, 311, f("%d / %d %s", v.taken[1], v.taken[2], L.nodes))
		for _, d in { -1, 1 } do glow(250, 560, "4fb8ff48", 955 + d * 290, 760) end
		if Page.live then put(HERO) end
		return
	end
	text("head", 82, "l", WHITE, x, 277, v.name, 640)
	-- The same number as in the pause menu and the HUD, not the weapon's version.
	gon(6, 40, 30, "5a3a10ff", "3a2410ff", 3, "ffc64dff", x + 34, 365)
	text("bold", 17, "c", "ffc64dff", x + 34, 347, ({ "LV", "NIV", "STF", "NV", "LIV" })[(v.lang or 0) + 1] or "LV")
	text("bold", 29, "c", "ffe9a6ff", x + 34, 374, tostring(v.level))
	text("plain", 34, "l", PALE, x + 92, 368, f("%d / %d %s · %d / %d %s", v.perks[1], v.perks[2], L.perks, v.small[1], v.small[2], L.small), 640)
	bar(x - 2, 418, 420, 14, v.way or 0)
	if not Page.live then
		put(f("I 420 1.00 %.1f 800 %d", 411 - s.ox * 0.5, v.class))
		return
	end
	put(f("M %d %.0f %s", v.class, 131 - s.ox * 0.5, GUN))
end
local BEAT, STEP = 60, 3
function beat()
	local z = 0.5 - 0.5 * cos(2 * math.pi * s.time / BEAT)
	local rings = {}
	for i, q in s.ready do
		rings[i] = f("N %d %.1f %d %.2f %s %s %s%02x %.1f %.1f", q[1], q[2] * (1 + 0.14 * z), q[3], 2 + 1.6 * z, NONE, NONE, q[4], floor(70 + 185 * z), q[5], q[6])
	end
	rings[#rings + 1] = ""
	s.text = s.head .. table.concat(rings, "\n") .. s.tail
end
local function draw(sound)
	table.clear(out)
	points, longest = 0, 0
	s.strip, s.buttons, s.ready = {}, {}, {}
	local v = s.view
	L = WORDS[(v.lang or 0) + 1] or WORDS[1]
	if not Page.live then still(v) end
	if v.kind == "ratchet" then ratchet_tree(v) else weapon_grid(v, s.at) end
	nodes(v, s.at)
	left(v); header(v); news(v); panel(v); footer(v); frame()
	s.head = "\1page1\n" .. table.concat(out, "\n", 1, s.cut) .. "\n"
	s.tail = table.concat(out, "\n", s.cut + 1) .. "\n"
	beat()
	if sound then return s.text .. "S " .. sound .. "\n" end
	return s.text
end
local function ask()
	s.view = Lang.view(s.logic.view(s.grid, s.sel))
	s.view.grid = s.grid
	s.at = places(s.view)
	if not s.at[s.sel] or not s.view.nodes[s.sel] then
		local best, rank = nil, 9
		for id in s.at do
			local n = s.view.nodes[id]
			local r = n and (n.look == "buy" and 1 or n.look == "near" and 1.2 or n.look == "own" and 2 or 3) + (n.decision and 0.5 or 0) or 9
			if r < rank or (r == rank and best and id < best) then best, rank = id, r end
		end
		s.sel = best
		s.view = Lang.view(s.logic.view(s.grid, s.sel))
		s.view.grid = s.grid
	end
end
local function toward(dx, dy)
	local p = s.at[s.sel]
	local best, cost
	for id, q in s.at do
		local x, y = q[1] - p[1], q[2] - p[2]
		local ahead, side = x * dx + y * dy, math.abs(x * dy) + math.abs(y * dx)
		if id ~= s.sel and s.view.nodes[id] and ahead > 6 and side <= ahead * 1.75 then
			local c = ahead + side * 1.6
			if not cost or c < cost or (c == cost and id < best) then best, cost = id, c end
		end
	end
	return best
end
local function change(step)
	local list = s.view.strip
	local here = 1
	for i, e in list do if e.grid == s.grid then here = i end end
	s.kept[s.grid] = s.sel
	s.grid = list[(here - 1 + step) % #list + 1].grid
	s.sel = s.kept[s.grid]
end
local function press(key, id)
	s.sure = nil
	local ok = s.logic.press(key, s.grid, id or s.sel)
	return ok and (key == "back" and "back" or "select") or nil
end
-- A swap that takes nodes with it: the first press goes to the other perk and warns, the second one swaps.
local function swap(id)
	local n = s.logic.swap_falls and s.logic.swap_falls(s.grid, id) or 0
	local list = s.logic.swap_list and s.logic.swap_list(s.grid, id) or id
	if n > 0 and (s.sure ~= id or s.sure_list ~= list) then
		s.sel, s.sure, s.sure_list, s.many = id, id, list, n
		return "move"
	end
	return press("swap", id)
end
local function field(name)
	local ok, v = pcall(function() return omni.fields.rac3.pc[name] end)
	return ok and tonumber(v) or 0
end
local function size()
	local shape = (field("view_right") - field("view_left")) * field("px_aspect") / 448
	if not (shape > 0.5 and shape < 8) then shape = W / H end
	return floor(math.max(0, H * shape - W) / 2 + 0.5), floor(math.max(0, W / shape - H) / 2 + 0.5)
end
local function pointer()
	local x, y = omni.pointer()
	if not x then return end
	local l, r = field("view_left"), field("view_right")
	if r > l then x = (x * 512 - l) / (r - l) end
	return x * (W + 2 * s.ox) - s.ox, y * (H + 2 * s.oy) - s.oy
end
local KEYS = {
	{ "left", 0x8000, "ArrowLeft", "KeyA" }, { "right", 0x2000, "ArrowRight", "KeyD" }, { "up", 0x1000, "ArrowUp", "KeyW" }, { "down", 0x4000, "ArrowDown", "KeyS" },
	{ "take", 0x40, "Enter", "NumpadEnter" }, { "back", 0x80, "Backspace", "Delete" }, { "swap", 0x10, "Space" },
	{ "leave", 0x20, "Escape" },
}
local MOVE = { left = { -1, 0 }, right = { 1, 0 }, up = { 0, -1 }, down = { 0, 1 } }
local function tab_key(name)
	return omni.key(name) or (omni.pressed and omni.pressed(name)) or false
end
local function tabs()
	local q, e = tab_key("KeyQ"), tab_key("KeyE")
	local before = q or bit32.band(Page.pad or 0, 4) ~= 0
	local after = e or bit32.band(Page.pad or 0, 8) ~= 0
	return before, after, q or e
end
-- A tab tap can start and finish while a long page is still drawing.
-- Keep the latest one. Buy/refund action edges are never queued.
function Page.tabs()
	if not s then return false end
	local before, after, typed = tabs()
	local back, nextTab = before and not s.before, after and not s.after
	s.before, s.after, s.sampled = before, after, true
	if back ~= nextTab then
		s.route = { step = if back then -1 else 1, pad = not typed }
	end
	return before or after
end
function Page.jump(grid, pad)
	if s then s.route = { grid = grid, pad = pad } end
end
local function input()
	local pad = (Page.pad or 0)
	local hit, held = {}, {}
	local typed = omni.key("MouseLeft") or (s.route and not s.route.pad)
	for i, k in KEYS do
		for n = 3, #k do held[i] = held[i] or omni.key(k[n]) end
		typed = typed or held[i]
	end
	-- A key of the game's own layout may arrive as a button too (Space = Cross): one press is one press, and the key says what it means here.
	s.typed = typed and 3 or math.max(s.typed - 1, 0)
	if s.typed > 0 then s.mute = bit32.bor(s.mute, bit32.band(pad, bit32.bnot(s.was))) end
	s.was, s.mute = pad, bit32.band(s.mute, pad)
	pad = bit32.band(pad, bit32.bnot(s.mute))
	for i, k in KEYS do
		local on, by_pad = held[i], bit32.band(pad, k[2]) ~= 0
		local n = (on or by_pad) and (s.down[k[1]] or 0) + 1 or 0
		if n == 1 and by_pad ~= s.pad then s.pad = by_pad; s.fresh = true end
		if s.wait[k[1]] then
			if n == 0 then s.wait[k[1]] = nil end
			n = 0
		end
		if n == 1 or (MOVE[k[1]] and n > 18 and n % 5 == 0) then hit[k[1]] = true end
		s.down[k[1]] = n
	end
	return hit
end
function Page.open(logic, grid)
	s = { logic = logic, grid = grid, kept = {}, down = {}, wait = {}, strip = {}, buttons = {}, ready = {}, time = 0, typed = 0, mute = 0, was = Page.pad or 0, pad = (Page.pad or 0) ~= 0, fresh = true, click = true }
	s.keycap = keycap
	s.before, s.after = tabs()
	for _, k in KEYS do s.wait[k[1]] = true end
	s.ox, s.oy = size()
	ask()
end
function Page.choose(id)
	if s then s.sel = id; ask(); s.fresh = true end
end
function Page.close()
	if s and s.text and s.logic.told then s.logic.told() end
	s = nil
	omni.capture_mouse(false)
end
function Page.points() return points, longest, PAGE, OUTLINE end
function Page.is_open() return s ~= nil end
function Page.chosen() return s and s.grid, s and s.sel end
local function mouse()
	local x, y = pointer()
	local down = omni.key("MouseLeft")
	local click = down and not s.click
	s.click = down
	if not x then return end
	local moved = not s.mx or math.abs(x - s.mx) + math.abs(y - s.my) > 1.5
	s.mx, s.my = x, y
	if not moved and not click then return end
	for id, p in s.at do
		if s.view.nodes[id] and math.max(p[3], 22) > math.sqrt((p[1] - x) ^ 2 + (p[2] - y) ^ 2) then
			if click then return "node", id end
			return id ~= s.sel and "over" or nil, id
		end
	end
	if not click then return end
	for _, b in s.buttons do
		if x >= b[1] and x <= b[1] + b[3] and y >= b[2] and y <= b[2] + b[4] then return b[5] == "take" and "take" or "pair", b[5] end
	end
	for _, b in s.strip do
		if math.abs(x - b[1]) < (b[4] or 62) and math.abs(y - b[2]) < (b[5] or 60) then return "grid", b[3] end
	end
end
local function claim(text)
	omni.capture_mouse(true)
	local _ = field("mod_overlay")
	return text
end
function Page.tick()
	if not s then return end
	if not s.sampled then Page.tabs() end
	s.sampled = false
	local sound
	local ox, oy = size()
	if ox ~= s.ox or oy ~= s.oy then s.ox, s.oy, s.fresh = ox, oy, true end
	local hit = input()
	if hit.leave then
		Page.close()
		return nil
	end
	local was, grid = s.sel, s.grid
	local route = s.route
	s.route = nil
	if route and #s.view.strip > 1 then
		s.pad, s.click = route.pad, true
		s.sure = nil
		if route.grid then
			s.kept[s.grid] = s.sel
			s.grid, s.sel = route.grid, s.kept[route.grid]
		else
			change(route.step)
		end
		ask()
		s.fresh = false
		return claim(draw("move"))
	end
	for k, d in MOVE do
		if hit[k] then s.sel = toward(d[1], d[2]) or s.sel end
	end
	local what, id = mouse()
	if what == "over" or what == "node" then s.sel = id end
	if s.sel ~= was then sound = "move" end
	if what == "grid" then
		s.kept[s.grid] = s.sel
		s.grid = id
		s.sel = s.kept[id]
		sound = "move"
	end
	local acted
	local p = s.view.panel
	-- One press takes the one chosen node, however long the key is held.
	local function take() if p and p.swap then return swap(s.sel) end; return press("take") end
	if what == "pair" then s.sel = id; sound = "move" end
	-- One thing a tick, and only what the player saw when he pressed: not together with a step to another node or weapon.
	local still = s.sel == was and s.grid == grid
	if not still then
	elseif hit.take or what == "take" or (what == "node" and id == was) then sound = take() or sound; acted = true
	elseif hit.swap and p and p.swap then sound = swap(s.sel) or sound; acted = true
	elseif hit.swap and p and p.pair then
		for _, q in p.pair do
			if q.id ~= s.sel then s.sel = q.id; sound = swap(q.id) or "move"; acted = true; break end
		end
	end
	if hit.back and still and not acted then sound = press("back") or sound; acted = true end
	if s.sure and (s.sel ~= s.sure or what == "grid") then s.sure = nil end
	if sound or acted or s.sel ~= was then ask(); s.fresh = true end
	if s.fresh or not s.text then
		s.fresh = false
		return claim(draw(sound))
	end
	s.time += 1
	if #s.ready > 0 and s.time % STEP == 0 then beat() end
	return claim(s.text)
end
return Page
