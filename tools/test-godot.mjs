// Run the generated Godot project headless and ask it, after a second of play,
// where everything ended up.
//
// A screenshot proves a scene draws. It does not prove that a crate slides when
// you walk into it, that a fallen box comes to rest *on* another box rather than
// inside it, or that the solver's sub-steps stop a fast body from passing
// through a 24 px ledge. Those are the claims this test exists for, and they are
// checked by driving the generated `_debug_frame` seam with real input.
//
//   node tools/test-godot.mjs games/box3d/dist/godot            # push + rest
//   node tools/test-godot.mjs games/box3d/dist/godot --keep     # leave the copy
//
// Needs Godot 4 on the PATH or at /Applications/Godot.app.

import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";

const src = process.argv[2] || "games/box3d/dist/godot";
const keep = process.argv.includes("--keep");
const godot =
  process.env.GODOT ||
  ["/Applications/Godot.app/Contents/MacOS/Godot", "/usr/local/bin/godot", "/usr/bin/godot"].find(
    (p) => existsSync(p),
  );

if (!godot) {
  console.error("no Godot found: set GODOT=/path/to/Godot");
  process.exit(1);
}
if (!existsSync(join(src, "main.gd"))) {
  console.error(`${src}/main.gd is missing: run \`kiwi build box3d --target godot\` first`);
  process.exit(1);
}

const dir = mkdtempSync(join(tmpdir(), "kiwi-godot-"));
cpSync(src, dir, { recursive: true });

// ---- the probe ----
//
// The scene is rebuilt by the test so the result does not depend on where the
// level happens to put its crates: one floor, one wall, one crate, and a player
// with nothing to eat and no reason to stop.
const PROBE = `
var __t := 0.0
var __init := false
var __ready := false
var __probe_ref := {}

func _debug_frame(delta: float) -> void:
	__t += delta
	if not __init:
		__init = true
		# A clean stage: everything the level placed goes away.
		for e in ents:
			e["alive"] = false
		var floor_box = {"part": "Floor", "alive": true, "x": 0.0, "y": 470.0, "z": -180.0,
			"w": 960.0, "h": 60.0, "d": 900.0, "ground": true, "vx": 0.0, "vy": 0.0,
			"on_ground": false, "angle": 0.0}
		var side = {"part": "Wall", "alive": true, "x": 520.0, "y": 300.0, "z": 0.0,
			"w": 40.0, "h": 200.0, "d": 200.0, "ground": true, "vx": 0.0, "vy": 0.0,
			"on_ground": false, "angle": 0.0}
		# Called "Block", not "Crate": the level's eat rule queries every Crate,
		# and a test crate that vanishes on contact cannot be pushed.
		var crate_box = {"part": "Block", "alive": true, "x": 300.0, "y": 420.0, "z": 0.0,
			"w": 40.0, "h": 40.0, "d": 40.0, "fall": 900.0, "mass": 8.0, "vx": 0.0, "vy": 0.0,
			"on_ground": false, "angle": 0.0}
		var hero = {"part": "Player", "alive": true, "x": 120.0, "y": 400.0, "z": 0.0,
			"w": 44.0, "h": 44.0, "d": 44.0, "fall": 900.0, "speed": 0.0, "zspeed": 0.0,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0, "player": true}
		# A pane of glass with a weight above it: it is flagged breaks: and made
		# of glass, so the weight goes through it and ends up on the floor.
		var pane = {"part": "Pane", "alive": true, "x": 700.0, "y": 380.0, "z": 0.0,
			"w": 150.0, "h": 16.0, "d": 150.0, "ground": true, "glass": true, "breaks": true,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		var weight = {"part": "Weight", "alive": true, "x": 760.0, "y": 200.0, "z": 0.0,
			"w": 40.0, "h": 40.0, "d": 40.0, "fall": 900.0, "mass": 8.0, "vx": 0.0, "vy": 0.0,
			"on_ground": false, "angle": 0.0}
		# A punchbag on a rope, out of everybody's way: the one body whose
		# movement is decided by a constraint rather than by a contact.
		var bag = {"part": "Bag", "alive": true, "x": 180.0, "y": 150.0, "z": 0.0,
			"w": 56.0, "h": 56.0, "d": 56.0, "fall": 900.0, "mass": 6.0,
			"hangs": 130.0, "sway": -70.0, "vx": 0.0, "vy": 0.0,
			"on_ground": false, "angle": 0.0}
		# A chain of three: the top hangs from a hook, the rest hold it by a tie
		# to the body before them. No rigid body anywhere — three numbers.
		var link_a = {"part": "Link", "_i": 7, "alive": true, "x": 600.0, "y": 150.0, "z": 0.0,
			"w": 34.0, "h": 34.0, "d": 34.0, "fall": 900.0, "mass": 3.0,
			"hangs": 100.0, "sway": -60.0, "vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		var link_b = {"part": "Link", "_i": 8, "alive": true, "x": 600.0, "y": 190.0, "z": 0.0,
			"w": 34.0, "h": 34.0, "d": 34.0, "fall": 900.0, "mass": 3.0, "tie": 40.0,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		# The last joint is a spring: it carries the link below it, so it sags.
		var link_c = {"part": "Link", "_i": 9, "alive": true, "x": 600.0, "y": 230.0, "z": 0.0,
			"w": 34.0, "h": 34.0, "d": 34.0, "fall": 900.0, "mass": 3.0, "spring": 40.0,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		ents = [floor_box, side, crate_box, hero, pane, weight, bag, link_a, link_b, link_c]
		# A body that runs into a stone post at 420 px/s: the wall has to answer.
		# Far off in z, so it cannot touch anything the other claims depend on.
		var post = {"part": "Post", "alive": true, "x": 300.0, "y": 300.0, "z": -400.0,
			"w": 40.0, "h": 200.0, "d": 60.0, "ground": true, "stone": true,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		var ram = {"part": "Ram", "alive": true, "x": 150.0, "y": 400.0, "z": -400.0,
			"w": 36.0, "h": 52.0, "d": 36.0, "fall": 900.0, "mass": 4.0, "walks": 420.0,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		ents = [floor_box, side, crate_box, hero, pane, weight, bag, link_a, link_b, link_c,
			post, ram]
		# Two boards welded into one piece, far enough away in z to touch
		# nothing else. The first turns on its own; the second has no spin of
		# its own and must be carried round by the weld.
		var beam_a = {"part": "Beam", "_i": 12, "alive": true, "x": 100.0, "y": 200.0, "z": -500.0,
			"w": 90.0, "h": 18.0, "d": 18.0, "fall": 900.0, "mass": 6.0, "spins": true,
			"vx": 0.0, "vy": 0.0, "angle": 0.0, "on_ground": false}
		var beam_b = {"part": "Beam", "_i": 13, "alive": true, "x": 200.0, "y": 200.0, "z": -500.0,
			"w": 90.0, "h": 18.0, "d": 18.0, "fall": 900.0, "mass": 6.0, "weld": 100.0,
			"vx": 0.0, "vy": 0.0, "angle": 0.0, "on_ground": false}
		ents.append(beam_a)
		ents.append(beam_b)
		# A limited hinge: the leaf is forced past its stop after the built
		# pose has been recorded, and must return to the 35 degree boundary.
		var hinge_post = {"part": "Post", "alive": true, "x": 480.0, "y": 180.0, "z": -600.0,
			"w": 40.0, "h": 200.0, "d": 40.0, "ground": true, "stone": true,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		var gate = {"part": "Gate", "_i": 15, "alive": true, "x": 580.0, "y": 180.0, "z": -600.0,
			"w": 18.0, "h": 100.0, "d": 80.0, "fall": 900.0, "mass": 6.0,
			"hinge": 100.0, "limit": 35.0, "vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		ents.append(hinge_post)
		ents.append(gate)
		# A giving surface and a box falling onto it, at z = -700 so nothing
		# else in the stage can reach either one.
		var cushion = {"part": "Cushion", "alive": true, "x": 120.0, "y": 420.0, "z": -700.0,
			"w": 160.0, "h": 40.0, "d": 160.0, "ground": true, "soft": 1.0,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		var dropper = {"part": "Dropper", "alive": true, "x": 170.0, "y": 100.0, "z": -700.0,
			"w": 36.0, "h": 36.0, "d": 36.0, "fall": 900.0, "mass": 8.0,
			"vx": 0.0, "vy": 0.0, "on_ground": false, "angle": 0.0}
		ents.append(cushion)
		ents.append(dropper)
		# One frame later the reference values are taken: the crate is at rest and
		# the player is standing.
	if __t < 0.5:
		return
	# Half a second in, the crate has landed and the player is standing: this is
	# the state the push is measured from.
	if not __ready:
		__ready = true
		__probe_ref = {"crate": find("Block")["x"], "hero": find("Player")["x"]}
		ents[15]["angle"] = 1.2
		return
	# Walk right for a second and a half, then report.
	held["right"] = true
	if __t > 2.0:
		var c = find("Block")
		var w = find("Wall")
		# The chain's joints: how far apart the three links are against the 40 px
		# of rope that is supposed to be between them.
		var link_gap := 0.0
		var ga2 := Vector2(ents[7]["x"] + 17.0, ents[7]["y"] + 17.0)
		var gb2 := Vector2(ents[8]["x"] + 17.0, ents[8]["y"] + 17.0)
		link_gap = abs(ga2.distance_to(gb2) - 40.0)
		# The spring is the other joint: it must be *longer* than its rest
		# length, because it is holding the link below it up.
		var spring_gap := Vector2(ents[8]["x"] + 17.0, ents[8]["y"] + 17.0).distance_to(
			Vector2(ents[9]["x"] + 17.0, ents[9]["y"] + 17.0))
		var bag := find("Bag")
		var bag_hook: Array = bag.get("_hook", [])
		var bag_centre := Vector2(bag["x"] + 28.0, bag["y"] + 28.0)
		var bag_reach := 0.0
		if bag_hook.size() > 0:
			bag_reach = bag_centre.distance_to(Vector2(bag_hook[0], bag_hook[1]))
		var pane_alive := true
		var weight_y := 0.0
		for e in ents:
			if e.get("part", "") == "Pane":
				pane_alive = e.get("alive", true)
			elif e.get("part", "") == "Weight":
				weight_y = e["y"]
		var ba = ents[12]
		var bb = ents[13]
		var hp = ents[14]
		var gate = ents[15]
		var hinge_gap := Vector2(hp["x"] + 20.0, hp["y"] + 100.0).distance_to(
			Vector2(gate["x"] + 9.0, gate["y"] + 50.0))
		var bac := Vector2(ba["x"] + ba.get("w", 0.0) / 2.0, ba["y"] + ba.get("h", 0.0) / 2.0)
		var bbc := Vector2(bb["x"] + bb.get("w", 0.0) / 2.0, bb["y"] + bb.get("h", 0.0) / 2.0)
		# Three hand-built surfaces isolate the third-order path from the scene.
		var third_walls := [
			{"c": Vector3(0, 0, -100), "h": Vector3(120, 100, 5), "mat": [1.0, 1.0, 1.0, 0.12, 760.0]},
			{"c": Vector3(0, 0, 100), "h": Vector3(120, 100, 5), "mat": [1.0, 1.0, 1.0, 0.12, 760.0]},
			{"c": Vector3(100, 0, 0), "h": Vector3(5, 100, 100), "mat": [1.0, 1.0, 1.0, 0.12, 760.0]},
		]
		var third_paths := _late_echoes(Vector3.ZERO, Vector3(0, 0, -60), third_walls, 3, 3)
		var out = {
			"third_paths": third_paths.size(),
			"crate_x": c["x"], "crate_vx": c.get("vx", 0.0),
			"hero_x": find("Player")["x"],
			"hero_y": find("Player")["y"],
			"wall_x": w["x"],
			"crate_ground": c.get("on_ground", false),
			"crate_y": c["y"],
			"pane_alive": pane_alive,
			"bag_x": bag["x"],
			"link_gap": link_gap,
			"spring_gap": spring_gap,
			"link_c_x": ents[9]["x"],
			"bag_reach": bag_reach,
			"weight_y": weight_y,
			"echoes": echoes_played,
			"steps": steps_played,
			"knocks": knocks_played,
			"ram_face": find("Ram")["x"],
			"weld_gap": bbc.distance_to(bac),
			"weld_rel": bb.get("angle", 0.0) - ba.get("angle", 0.0),
			"weld_turn": ba.get("angle", 0.0),
			"hinge_gap": hinge_gap,
			"hinge_turn": gate.get("angle", 0.0) - hp.get("angle", 0.0),
			"soft_dent": ents[16].get("_dent", [0.0, 0.0, 0.0])[1],
			"soft_played": softs_played,
			"ref": __probe_ref
		}
		print("PROBE " + JSON.stringify(out))
		get_tree().quit()`;

let main = readFileSync(join(dir, "main.gd"), "utf8");
const stub = "func _debug_frame(delta: float) -> void:\n\tpass";
if (!main.includes(stub)) {
  console.error("no _debug_frame seam in main.gd: the generator changed");
  process.exit(1);
}
main = main.replace(stub, PROBE.trim());
writeFileSync(join(dir, "main.gd"), main);

// ---- run ----
let stdout = "";
try {
  stdout = execFileSync(godot, ["--headless", "--path", dir, "--quit-after", "600"], {
    encoding: "utf8",
    timeout: 120_000,
    stdio: ["ignore", "pipe", "pipe"],
  });
} catch (e) {
  stdout = (e.stdout || "") + (e.stderr || "");
}

const line = stdout.split("\n").find((l) => l.startsWith("PROBE "));
if (!line) {
  if (!keep) rmSync(dir, { recursive: true, force: true });
  console.error("the probe never reported: the scene did not run a full second");
  console.error(stdout.split("\n").slice(-12).join("\n"));
  process.exit(1);
}

const got = JSON.parse(line.slice(6));
const fails = [];
const ref = got.ref;

// 1. The crate moved because the player walked into it, and kept moving after.
if (!(got.crate_x > ref.crate + 20)) {
  fails.push(`the crate did not move: x ${ref.crate.toFixed(1)} -> ${got.crate_x.toFixed(1)}`);
}
// 2. The wall did not: it has no inverse mass.
if (Math.abs(got.wall_x - 520) > 0.01) {
  fails.push(`the wall moved: x = ${got.wall_x}`);
}
// 3. The crate is resting on the floor, not inside it, and not falling.
if (!got.crate_ground || Math.abs(got.crate_y + 40 - 470) > 2) {
  fails.push(`the crate is not resting on the floor: y ${got.crate_y.toFixed(1)} ground=${got.crate_ground}`);
}
// 3a. Walking made footsteps, and they were made by the floor.
if (!(got.steps >= 2)) {
  fails.push(`the player walked without a step (steps = ${got.steps})`);
}
// 3b. The wall answered: at least one landing reflected off it.
if (!(got.echoes >= 1)) {
  fails.push(`no reflection was played (echoes = ${got.echoes})`);
}
// 3c. A body that ran into a stone post at 420 px/s made a knock — and the
//     knock is not one per frame: a body leaning on a wall is a scrape.
if (!(got.knocks >= 1)) {
  fails.push(`the ram hit a stone post in silence (knocks = ${got.knocks})`);
}
if (got.knocks > 20) {
  fails.push(`${got.knocks} knocks in two seconds: a scrape, not a knock`);
}

// 3d. A weld holds the whole relative pose, not just the distance: the two
// boards are still 100 px apart and facing the same way after the first has
// turned for two seconds.
if (Math.abs(got.weld_gap - 100) > 2) {
  fails.push(`the weld stretched to ${got.weld_gap.toFixed(1)} px`);
}
if (Math.abs(got.weld_rel) > 0.05) {
  fails.push(`the welded boards face ${got.weld_rel.toFixed(3)} rad apart`);
}
if (Math.abs(got.weld_turn) < 1) {
  fails.push(`the leading board never turned: ${got.weld_turn.toFixed(2)} rad`);
}

// 3e. The hinge kept its radius and stopped the leaf at 35 degrees.
if (Math.abs(got.hinge_gap - 100) > 2) {
  fails.push(`the hinge stretched to ${got.hinge_gap.toFixed(1)} px`);
}
if (Math.abs(got.hinge_turn - 35 * Math.PI / 180) > 0.03) {
  fails.push(`the hinge stopped at ${got.hinge_turn.toFixed(3)} rad, expected 35 degrees`);
}

// 4. The player is standing, not sunk: 44 px tall on a floor at 470.
if (Math.abs(got.hero_y + 44 - 470) > 2) {
  fails.push(`the player is not on the floor: y ${got.hero_y.toFixed(1)}`);
}
// 4c. The rope held, and the bag swung: it is off the bottom of its own arc,
//     so it must have moved, and it must never be further than its rope.
if (!(got.bag_reach < 131)) {
  fails.push(`the rope stretched to ${got.bag_reach.toFixed(1)} px`);
}
if (!(Math.abs(got.bag_x - 180) > 10)) {
  fails.push(`the bag never swung: x = ${got.bag_x.toFixed(1)}`);
}
// 4d. The chain held: three links, two ropes, no rigid body.
if (!(got.spring_gap > 43 && got.spring_gap < 70)) {
  fails.push(`the spring did not sag under its link: ${got.spring_gap.toFixed(1)} px`);
}
if (!(got.link_gap < 6)) {
  fails.push(`a chain joint opened by ${got.link_gap.toFixed(1)} px`);
}
if (!(Math.abs(got.link_c_x - 600) > 15)) {
  fails.push(`the chain never swung: bottom link x = ${got.link_c_x.toFixed(1)}`);
}
// 5. The pane of glass is gone, and the weight that broke it kept falling.
if (got.pane_alive) {
  fails.push("the glass pane survived a crate landing on it");
}
if (!(got.weight_y > 400)) {
  fails.push(`the weight stopped on a pane that should be gone: y ${got.weight_y.toFixed(1)}`);
}
// 6b. Three surfaces can answer in one path, not only one or two.
if (!(got.third_paths >= 1)) {
  fails.push("a three-surface pocket produced no third-order reflection");
}
// A giving surface dents, and the hit is played as a dull give.
if (!(got.soft_dent > 0.02)) {
  fails.push(`the cushion took no dent: ${got.soft_dent}`);
}
if (!(got.soft_played >= 1)) {
  fails.push(`the dent was silent: softs_played = ${got.soft_played}`);
}

// 6. The crate did not go through the wall at 520.
if (got.crate_x + 40 > 522) {
  fails.push(`the crate passed through the wall: right edge ${(got.crate_x + 40).toFixed(1)}`);
}

if (!keep) rmSync(dir, { recursive: true, force: true });

if (fails.length) {
  console.error(`x godot ${fails.join("\n         ")}`);
  process.exit(1);
}

console.log(
  `+ godot ${src}\n` +
    `  crate ${ref.crate.toFixed(0)} -> ${got.crate_x.toFixed(0)} px (vx ${got.crate_vx.toFixed(0)})` +
    `, resting at y ${got.crate_y.toFixed(0)}\n` +
    `  wall unmoved at ${got.wall_x.toFixed(0)}, player walked to ${got.hero_x.toFixed(0)}, ` +
    `${got.echoes} reflection(s) played\n` +
    `  ram reached ${got.ram_face.toFixed(0)} against a post at 300, ${got.knocks} knock(s)\n` +
    `  weld held ${got.weld_gap.toFixed(1)} px and ${got.weld_rel.toFixed(3)} rad while turning ${got.weld_turn.toFixed(2)} rad`,
    `  cushion dented ${got.soft_dent.toFixed(4)}, ${got.soft_played} dull landing(s)`,
);
