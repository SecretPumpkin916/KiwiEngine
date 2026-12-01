-- Run a generated LÖVE game without LÖVE, and report what happened.
--
-- Usage: lua tools/play-love.lua games/first-game/dist/love/main.lua [seconds]
--
-- Same idea as tools/play-html.mjs: compile is not the same as play. This stubs
-- the eleven LÖVE calls the generated code makes, drives the frame loop, and
-- reads the score back off the drawn text.

local path = arg[1] or "games/first-game/dist/love/main.lua"
local seconds = tonumber(arg[2] or "3")

local printed = {}
local ys = {} -- every y drawn, so "did the player leave the floor" is a number
local graphics = {
  clear = function() end,
  setColor = function() end,
  rectangle = function(_, _, y)
    ys[#ys + 1] = y
  end,
  print = function(text) printed[#printed + 1] = tostring(text) end,
}

_G.love = {
  graphics = graphics,
  window = {
    setTitle = function() end,
    setMode = function() end,
  },
  load = function() end,
  update = function() end,
  draw = function() end,
}

dofile(path)

if love.load then love.load() end

local function minY(from)
  local m = math.huge
  for i = from or 1, #ys do
    if ys[i] < m then m = ys[i] end
  end
  return m
end

-- Hold right until the fall ends, then jump. Pressing space at 0.5s does
-- nothing and should do nothing: the player is still in the air, `on_ground` is
-- false, and a test that presses too early passes for the wrong reason.
love.keypressed("d")
for _ = 1, 80 do
  love.update(1 / 60)
  love.draw()
end
local mark = #ys + 1
local rest = minY(math.max(1, mark - 4))
love.keypressed("space")
love.update(1 / 60)
love.keyreleased("space")
for _ = 1, math.floor(seconds * 60) do
  love.update(1 / 60)
  love.draw()
end

printed = {}
love.draw()

local score = tonumber(printed[1] or "0") or 0
local lift = rest - minY(mark)

print(string.format("ran %.1fs", seconds + 0.5))
print(string.format("score %d", score))
print(string.format("jump: %.0fpx up from the floor", lift))

local ok = true
if score > 0 then
  print("+ the player walked into a coin and ate it")
else
  io.stderr:write("x no score change\n")
  ok = false
end
if lift >= 40 then
  print("+ space lifted the player off the floor")
else
  io.stderr:write("x the player never left the floor: the graph, or the span that plays it, is dead\n")
  ok = false
end
os.exit(ok and 0 or 1)
