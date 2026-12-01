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
local graphics = {
  clear = function() end,
  setColor = function() end,
  rectangle = function() end,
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

-- Hold right, then jump, then keep going.
love.keypressed("d")
for _ = 1, 30 do love.update(1 / 60) end
love.keypressed("space")
love.update(1 / 60)
love.keyreleased("space")
for _ = 1, math.floor(seconds * 60) do love.update(1 / 60) end

printed = {}
love.draw()

local score = tonumber(printed[1] or "0") or 0
print(string.format("ran %.1fs", seconds + 0.5))
print(string.format("score %d", score))
if score > 0 then
  print("+ the player walked into a coin and ate it")
  os.exit(0)
end
io.stderr:write("x no score change\n")
os.exit(1)
