--!strict
local R = { OWNED = 0x142ca0, AMMO = 0x1427f0, CURRENT = 0x1425c0, XP = 0x142de0, RUNS = 0x142692, LEVEL = 0x1d545c, NANOTECH = 0x142668, BOLTS = 0x142660, RECORD = 0xf0, NONE = 0xffffffff }
local read, write = omni.read, omni.write
function R.u8(a): number return read("u8", a) end
function R.u16(a): number return read("u16", a) end
function R.i16(a): number return read("i16", a) end
function R.u32(a): number return read("u32", a) end
function R.f32(a): number return read("f32", a) end
function R.w8(a, v) write("u8", a, v) end
function R.w16(a, v) write("u16", a, v) end
function R.w32(a, v) write("u32", a, v) end
function R.wf(a, v) write("f32", a, v) end
return R
