--!strict
local S = {}
local till: number? = nil
function S.step()
	if till and os.clock() >= till then coroutine.yield() end
end
function S.job(f): any return coroutine.create(f) end
function S.run(job, seconds): (boolean, boolean, any)
	till = os.clock() + seconds
	local ok, r = coroutine.resume(job)
	till = nil
	if not ok then return true, false, r end
	return coroutine.status(job) == "dead", true, r
end
return S
