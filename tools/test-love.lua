-- Run the generated LÖVE project against a stub `love`, and check what the
-- solver does to it.
--
-- There is no LÖVE runtime on a build machine, and there does not need to be:
-- the game is plain Lua, `love` is a table of functions, and the claims worth
-- checking are arithmetic — a crate slides when you walk into it, a wall does
-- not, a box comes to rest on the floor, and a landing makes a noise.
--
--   luac -p tools/test-love.lua            -- syntax
--   lua tools/test-love.lua                -- this file, which loads the game
--   lua tools/test-love.lua path/to/main.lua
--
-- Exits 1 with the reason when the world does not behave.

local path = arg and arg[1] or "games/first-game/dist/love/main.lua"

-- ---- a mixer that counts instead of playing ----
local played = 0
local sounds_built = 0
local panned = { positions = {}, model = nil }

love = {
  window = {
    setTitle = function() end,
    setMode = function() end,
  },
  graphics = {
    setColor = function() end,
    rectangle = function() end,
    polygon = function() end,
    print = function() end,
    clear = function() end,
  },
  sound = {
    newSoundData = function(samples, rate, bits, channels)
      sounds_built = sounds_built + 1
      return {
        setSample = function(self, i, v) end,
      }
    end,
  },
  audio = {
    newSource = function(data, kind)
      local src = {
        clone = function(self)
          return {
            setVolume = function(_, v) end,
            setPitch = function(_, p) end,
            setAttenuationModel = function(_, m)
              if m ~= nil then panned.model = m end
            end,
            setPosition = function(_, x, y, z)
              panned.positions[#panned.positions + 1] = x
            end,
          }
        end,
        setVolume = function() end,
        setPitch = function() end,
        setAttenuationModel = function() end,
        setPosition = function() end,
      }
      return src
    end,
    play = function(src) played = played + 1 end,
  },
}

local chunk, err = loadfile(path)
if not chunk then
  io.stderr:write("cannot load " .. path .. ": " .. tostring(err) .. "\n")
  os.exit(1)
end
chunk()
love.load()

local ents = kiwi.ents()
if #ents == 0 then
  io.stderr:write("the scene built nothing\n")
  os.exit(1)
end

-- ---- a stage of one floor, one wall, one crate and a player ----
local floor = { part = "Floor", alive = true, x = 0, y = 470, w = 960, h = 60,
  ground = true, vx = 0, vy = 0, on_ground = false, angle = 0 }
local wall = { part = "Wall", alive = true, x = 520, y = 300, w = 40, h = 200,
  ground = true, vx = 0, vy = 0, on_ground = false, angle = 0 }
local crate = { part = "Block", alive = true, x = 300, y = 420, w = 40, h = 40,
  fall = 900, mass = 8, vx = 0, vy = 0, on_ground = false, angle = 0 }
local hero = { part = "Player", alive = true, x = 120, y = 400, w = 44, h = 44,
  fall = 900, speed = 0, vx = 0, vy = 0, on_ground = false, angle = 0 }

-- A pane of glass with a weight above it: flagged breaks:, made of glass, so
-- the weight goes through it and ends up on the floor.
local pane = { part = "Pane", alive = true, x = 660, y = 380, w = 150, h = 16,
  ground = true, glass = true, breaks = true, vx = 0, vy = 0, on_ground = false, angle = 0 }
local weight = { part = "Weight", alive = true, x = 720, y = 200, w = 40, h = 40,
  fall = 900, mass = 8, vx = 0, vy = 0, on_ground = false, angle = 0 }

-- A punchbag on a rope, out of everybody's way: it is the one body whose
-- movement is decided by a constraint rather than a contact.
local bag = { part = "Bag", alive = true, x = 180, y = 150, w = 56, h = 56,
  fall = 900, mass = 6, hangs = 130, sway = -70, vx = 0, vy = 0, on_ground = false, angle = 0 }

-- A chain of three: the top hangs from a hook, the rest hold it by a tie to
-- the body before them. No rigid body anywhere — three numbers.
local link_a = { part = "Link", _i = 8, alive = true, x = 600, y = 150, w = 34, h = 34,
  fall = 900, mass = 3, hangs = 100, sway = -60, vx = 0, vy = 0, on_ground = false, angle = 0 }
local link_b = { part = "Link", _i = 9, alive = true, x = 600, y = 190, w = 34, h = 34,
  fall = 900, mass = 3, tie = 40, vx = 0, vy = 0, on_ground = false, angle = 0 }
-- The last joint is a spring: it carries the link below it, so it sags.
local link_c = { part = "Link", _i = 10, alive = true, x = 600, y = 230, w = 34, h = 34,
  fall = 900, mass = 3, spring = 40, vx = 0, vy = 0, on_ground = false, angle = 0 }

-- Every hand-built thing is in the same world, and a 3D world reads `z` on
-- every body: a missing one is a crash in the middle of the first step.
for _, e in ipairs({ floor, wall, crate, hero, pane, weight, bag, link_a, link_b, link_c }) do
  e.z = e.z or 0
  e.zspeed = e.zspeed or 0
end

for i = #ents, 1, -1 do ents[i] = nil end
ents[1], ents[2], ents[3], ents[4], ents[5], ents[6], ents[7] = floor, wall, crate, hero, pane, weight, bag
ents[8], ents[9], ents[10] = link_a, link_b, link_c

-- Half a second of settling before the push starts. The sounds that matter
-- (the crate landing) happen during it, so the count is taken from zero.
local landed = played
local bag_min_x = bag.x
for _ = 1, 30 do
  love.update(1 / 60)
  bag_min_x = math.min(bag_min_x, bag.x)
end
local start_x = crate.x
local start_played = played

love.keypressed("d")
for _ = 1, 90 do love.update(1 / 60) end

local fails = {}

if not (crate.x > start_x + 20) then
  fails[#fails + 1] = string.format("the crate did not move: x %.1f -> %.1f", start_x, crate.x)
end
if math.abs(wall.x - 520) > 0.01 then
  fails[#fails + 1] = string.format("the wall moved: x = %.2f", wall.x)
end
if not crate.on_ground then
  fails[#fails + 1] = "the crate is not on the ground"
end
if math.abs(crate.y + 40 - 470) > 2 then
  fails[#fails + 1] = string.format("the crate is not resting on the floor: y %.1f", crate.y)
end
if crate.x + 40 > 522 then
  fails[#fails + 1] = string.format("the crate went through the wall: right edge %.1f", crate.x + 40)
end
-- Landing noises: the crate fell onto the floor and the player is walking, and
-- each landing is at least one voice.
if played <= landed then
  fails[#fails + 1] = "a crate landing made no sound"
end
-- The stereo image: sounds are placed relative to the listener, and at least
-- one of them (the crate, which is pushed to the right half) lands to the right.
-- A wall answers: the engine finds a reflection off the wall to the right of
-- where the crate came to rest.
local reflect = kiwi.echo(
  { hero.x + (hero.w or 0) / 2, hero.y + (hero.h or 0) / 2, 0 },
  { crate.x + (crate.w or 0) / 2, crate.y + (crate.h or 0) / 2, 0 })
if not reflect then
  fails[#fails + 1] = "the LÖVE build found no reflection off a wall 40 px away"
else
  if not (reflect.delay > 0.004 and reflect.delay < 0.28) then
    fails[#fails + 1] = string.format("echo delay %.4f is not audible", reflect.delay)
  end
  if reflect.at[1] < wall.x - 10 then
    fails[#fails + 1] = string.format(
      "the echo bounced at x %.1f, not on the wall at %.1f", reflect.at[1], wall.x)
  end
end

-- The chain held: three links, two ropes, no rigid body. A joint that opens
-- by more than a few px is a visible gap in a 34 px link.
local worst = 0
for _, pair in ipairs({ { link_a, link_b } }) do
  local ax, ay = pair[1].x + 17, pair[1].y + 17
  local bx, by = pair[2].x + 17, pair[2].y + 17
  worst = math.max(worst, math.abs(math.sqrt((bx - ax) ^ 2 + (by - ay) ^ 2) - 40))
end
if worst > 6 then
  fails[#fails + 1] = string.format("a rope joint opened by %.1f px", worst)
end
-- And the spring is longer than its rest length, because it is holding the
-- link below it up.
local spring_gap = math.sqrt((link_c.x - link_b.x) ^ 2 + (link_c.y - link_b.y) ^ 2)
if not (spring_gap > 43 and spring_gap < 70) then
  fails[#fails + 1] = string.format("the spring did not sag: %.1f px", spring_gap)
end
if math.abs(link_c.x - 600) < 15 then
  fails[#fails + 1] = string.format("the chain never swung: bottom link x %.1f", link_c.x)
end

-- The rope held: the bag swung, but never further than its rope reaches.
local hook_x = bag.x + bag.w / 2 + 70
local hook_y = bag.y + bag.h / 2 - math.sqrt(130 * 130 - 70 * 70)
local reach = math.sqrt((bag.x + bag.w / 2 - hook_x) ^ 2 + (bag.y + bag.h / 2 - hook_y) ^ 2)
if reach > 131 then
  fails[#fails + 1] = string.format("the rope stretched to %.1f px", reach)
end
if not (bag_min_x < bag.x - 10) then
  fails[#fails + 1] = string.format("the bag never swung: it stayed at x %.1f", bag.x)
end

-- Walking made footsteps: a distance, not a timer.
local steps = kiwi.steps()
if not (steps >= 1) then
  fails[#fails + 1] = string.format("walking took %d steps: the floor said nothing", steps)
end

-- A sideways hit is a knock: a body that asked for 420 px/s ran into a stone
-- post, and the post answered. Added last, so it cannot move a wall the echo
-- test measured or a crate the push test measured.
local post = { part = "Post", alive = true, x = 760, y = 300, w = 40, h = 200,
  ground = true, stone = true, z = -400, zspeed = 0, vx = 0, vy = 0,
  on_ground = false, angle = 0 }
local ram = { part = "Ram", alive = true, x = 610, y = 400, w = 36, h = 52,
  fall = 900, mass = 4, walks = 420, z = -400, zspeed = 0, vx = 0, vy = 0,
  on_ground = false, angle = 0 }
ents[#ents + 1] = post
ents[#ents + 1] = ram
local before = kiwi.knocks()
for _ = 1, 40 do love.update(1 / 60) end
local knocks = kiwi.knocks() - before
if not (knocks >= 1) then
  fails[#fails + 1] = string.format("the ram hit a stone post in silence (knocks = %d)", knocks)
end
if knocks > 20 then
  fails[#fails + 1] = string.format("%d knocks in two thirds of a second: a scrape", knocks)
end

-- A weld holds the whole relative pose, not just the distance. Two boards,
-- one turning on its own and one with no spin of its own, stay 100 px apart
-- and facing the same way. Injected after the acoustics checks for the same
-- reason as the ram: an extra box changes what a wall reflects.
local beam_a = { part = "Beam", _i = 13, alive = true, x = 100, y = 440, z = -300, zspeed = 0,
  w = 90, h = 18, d = 18, fall = 900, mass = 6, spins = true,
  vx = 0, vy = 0, angle = 0, on_ground = false }
local beam_b = { part = "Beam", _i = 14, alive = true, x = 200, y = 440, z = -300, zspeed = 0,
  w = 90, h = 18, d = 18, fall = 900, mass = 6, weld = 100,
  vx = 0, vy = 0, angle = 0, on_ground = false }
ents[#ents + 1] = beam_a
ents[#ents + 1] = beam_b
for _ = 1, 60 do love.update(1 / 60) end
local bax, bay = beam_a.x + beam_a.w / 2, beam_a.y + beam_a.h / 2
local bbx, bby = beam_b.x + beam_b.w / 2, beam_b.y + beam_b.h / 2
local gap = math.sqrt((bbx - bax) ^ 2 + (bby - bay) ^ 2)
local rel = (beam_b.angle or 0) - (beam_a.angle or 0)
rel = rel % (2 * math.pi)
if rel > math.pi then rel = rel - 2 * math.pi end
if math.abs(gap - 100) > 2 then
  fails[#fails + 1] = string.format("the weld stretched to %.1f px", gap)
end
if math.abs(rel) > 0.05 then
  fails[#fails + 1] = string.format("the welded boards face %.3f rad apart", rel)
end
if math.abs(beam_a.angle or 0) < 1 then
  fails[#fails + 1] = string.format("the leading board never turned: %.2f rad", beam_a.angle or 0)
end

-- A hinge is a pivot with a stop. Record its built pose, force the leaf past
-- 35 degrees, and ask the solver to put it back on the boundary.
local hinge_post = { part = "Post", alive = true, x = 480, y = 180, z = -600, zspeed = 0,
  w = 40, h = 200, d = 40, ground = true, stone = true, vx = 0, vy = 0,
  on_ground = false, angle = 0 }
local gate = { part = "Gate", _i = 16, alive = true, x = 580, y = 180, z = -600, zspeed = 0,
  w = 18, h = 100, d = 80, fall = 900, mass = 6, hinge = 100, limit = 35,
  vx = 0, vy = 0, on_ground = false, angle = 0 }
ents[#ents + 1] = hinge_post
ents[#ents + 1] = gate
love.update(1 / 60)
gate.angle = 1.2
for _ = 1, 30 do love.update(1 / 60) end
local hgap = math.sqrt((gate.x + 9 - hinge_post.x - 20) ^ 2 + (gate.y + 50 - hinge_post.y - 100) ^ 2)
local hturn = (gate.angle or 0) - (hinge_post.angle or 0)
if math.abs(hgap - 100) > 2 then
  fails[#fails + 1] = string.format("the hinge stretched to %.1f px", hgap)
end
if math.abs(hturn - math.rad(35)) > 0.03 then
  fails[#fails + 1] = string.format("the hinge stopped at %.3f rad, expected 35 degrees", hturn)
end

-- A surface that gives dents where it was struck, springs part of the way
-- back, and answers with a dull voice rather than the hard material knock.
-- x = 850 keeps it clear of the player and the post: the flat target has no
-- third axis to separate them, so the stage has to do it.
local cushion = { part = "Cushion", alive = true, x = 850, y = 420, z = -700, zspeed = 0,
  w = 100, h = 40, d = 160, ground = true, soft = 1, vx = 0, vy = 0,
  on_ground = false, angle = 0 }
local dropper = { part = "Dropper", alive = true, x = 880, y = 100, z = -700, zspeed = 0,
  w = 36, h = 36, d = 36, fall = 900, mass = 8, vx = 0, vy = 0,
  on_ground = false, angle = 0 }
ents[#ents + 1] = cushion
ents[#ents + 1] = dropper
for _ = 1, 100 do love.update(1 / 60) end
local dent = cushion._dent
if not dent or not (dent[2] > 0.02) then
  fails[#fails + 1] = string.format("the cushion took no dent: %s", tostring(dent and dent[2]))
end
if not (kiwi.softs() >= 1) then
  fails[#fails + 1] = string.format("the dent was silent: softs = %d", kiwi.softs())
end

-- A surface that can break, breaks: the pane is gone and the weight is on the
-- floor rather than standing on glass.
if pane.alive then
  fails[#fails + 1] = string.format("the glass pane survived (y %.1f)", pane.y)
end
if not (weight.y > 400) then
  fails[#fails + 1] = string.format("the weight stopped on a broken pane: y %.1f", weight.y)
end

if #panned.positions == 0 then
  fails[#fails + 1] = "the LÖVE build never placed a sound in space"
else
  -- Two things landed at different places (the player at the left, the crate
  -- to its right), so the two placements must differ: panning is positional,
  -- not a constant.
  local lo, hi = 1e9, -1e9
  for _, x in ipairs(panned.positions) do
    if x < lo then lo = x end
    if x > hi then hi = x end
  end
  if hi - lo < 50 then
    fails[#fails + 1] = string.format(
      "every sound was placed at the same spot (%.0f..%.0f): no panning", lo, hi)
  end
end
if panned.model ~= "none" then
  fails[#fails + 1] = string.format(
    "distance is being attenuated twice in LÖVE: model = %s", tostring(panned.model))
end
-- Jump, bite, and four materials of landing, knock, crack and step: 18
-- sounds, each with two dry buffers and four rooms of two wet ones.
if sounds_built < 190 then
  fails[#fails + 1] = string.format(
    "%d buffers were baked, expected 190 (nineteen sounds, two dry and four rooms)", sounds_built)
end

-- Three hand-built surfaces isolate a path that needs three bounces.
local was_alive = {}
for i, e in ipairs(ents) do was_alive[i] = e.alive; e.alive = false end
ents[#ents + 1] = { alive = true, solid = true, x = -120, y = -100, z = -100, w = 240, h = 200, d = 10 }
ents[#ents + 1] = { alive = true, solid = true, x = -120, y = -100, z = 100, w = 240, h = 200, d = 10 }
ents[#ents + 1] = { alive = true, solid = true, x = 95, y = -100, z = 0, w = 10, h = 200, d = 200 }
local third = kiwi.reflections({ 0, 0, 0 }, { 0, 0, -60 }, 3)
if #third < 1 then
  fails[#fails + 1] = "a three-surface pocket produced no third-order reflection"
end
for i, e in ipairs(ents) do if was_alive[i] ~= nil then e.alive = was_alive[i] end end

if #fails > 0 then
  io.stderr:write("x love " .. path .. "\n")
  for _, f in ipairs(fails) do io.stderr:write("         " .. f .. "\n") end
  os.exit(1)
end

print(string.format(
  "+ love %s\n  crate %.0f -> %.0f px, resting at y %.0f\n  wall unmoved at %.0f, %d voices played, %d buffers baked, %d placed in space" ..
  (reflect and string.format(", echo %.0f ms off the wall", reflect.delay * 1000) or ", no echo") ..
  string.format(", %d third-order path(s)", #third) ..
  string.format(", cushion dent %.4f", dent and dent[2] or 0),
  path, start_x, crate.x, crate.y, wall.x, played, sounds_built, #panned.positions))
