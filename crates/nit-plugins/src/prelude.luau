-- nit's side of a plugin's VM: the `nit` table, the context a command gets, and how its outcome
-- goes back. `raw` holds the Rust functions behind them (worker.rs).
local raw = ...

local ERR = { __tostring = function(e) return `{e.kind}: {e.message}` end }
local KINDS = {
	forbidden = true, not_found = true, rate_limited = true, offline = true,
	unavailable = true, invalid = true, cancelled = true, failed = true,
}

local function fail(kind: string, message: string)
	error(setmetatable({ kind = kind, message = message }, ERR), 3)
end

nit = {
	plugin = function(spec) return spec end,
	-- `error(nit.error("offline", "Linear didn't answer"))`: a fault nit shows by its kind.
	error = function(kind: string, message: string?, extra: { retry_after: number? }?)
		if not KINDS[kind] then
			fail("invalid", `nit.error: there's no kind "{kind}"`)
		end
		return setmetatable({
			kind = kind,
			message = message or kind,
			retry_after = extra and extra.retry_after,
		}, ERR)
	end,
}

print = function(...)
	local parts = table.pack(...)
	for i = 1, parts.n do parts[i] = tostring(parts[i]) end
	raw.log(nil, "info", table.concat(parts, "\t", 1, parts.n))
end

local LEVELS = { debug = true, info = true, warn = true, error = true }

-- Options are the spec's defaults until Settings saves yours. A secret never reads as its value.
local function options(spec)
	local out = {}
	for _, o in spec.options or {} do
		if type(o) == "table" and o.key and o.type ~= "secret" then out[o.key] = o.default end
	end
	return table.freeze(out)
end

local function context(spec, command: string, run: string)
	return {
		plugin = raw.plugin,
		options = options(spec),
		log = function(_, level: string, text: string)
			raw.log(run, if LEVELS[level] then level else "info", tostring(text))
		end,
		open_url = function(_, url: string)
			local why = raw.open_url(run, url)
			if why then fail("invalid", why) end
		end,
		sleep = function(_, seconds: number) raw.sleep(seconds) end,
		-- Shown in the status bar while it runs; a command that shows progress has no 30 s limit.
		progress = function(_, fraction: number?, text: string?) raw.progress(run, fraction, text) end,
	}
end

local api = {}

-- Runs one command and says how it went: `{ ok = true }`, or what it threw. A NitError keeps its
-- kind; anything else has none, and is the plugin's bug.
function api.run(spec, id: string, run: string)
	local command
	for _, c in spec.commands or {} do
		if c.id == id then command = c end
	end
	if not command then
		return { ok = false, kind = "invalid", message = `{raw.plugin} has no command {id}` }
	end
	local ok, e = pcall(command.run, context(spec, id, run), nil)
	if ok then return { ok = true } end
	if getmetatable(e) == ERR then
		return { ok = false, kind = e.kind, message = e.message, retry_after = e.retry_after }
	end
	return { ok = false, message = tostring(e) }
end

return api
