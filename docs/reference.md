# Reference

- [Form](#form)
- [Space](#space)
- [What the world contains](#what-the-world-contains)
- [Rules and formulas](#rules-and-formulas)
- [Sides and walls](#sides-and-walls)
- [Measuring](#measuring)
- [Running](#running)
- [What the world looks like](#what-the-world-looks-like)
- [Questions](#questions)
- [Units](#units)
- [Libraries](#libraries)
- [The command line](#the-command-line)

In the patterns below, `[brackets]` around a unit are part of the language. Everything else in
brackets is described as optional in the text.

## Form

One statement to a line. A line that begins with a space continues the statement above it, and so
does anything inside round brackets. `#` starts a comment. Names are letters, digits and `_`.

## Space

```text
space grid 200                        a line
space grid 96 x 72                    flat
space grid 32 x 24 x 20               three dimensions
space grid 64 x 48 size 4 m x 3 m     with a size (cells must come out square)
space grid 64 x 64 wrap               opposite sides joined; or "wrap x", "wrap x y"
space cells 4000                      irregular cells, flat, one unit wide
```

Without a size, the first direction is 1 long. `x` goes right. In a flat world `y` goes up; in
three dimensions `y` goes back and `z` goes up. Irregular cells allow fields only: no vectors,
no flows.

## What the world contains

```text
field heat [degC] = 15                a value in every cell; the start value may be a formula
vector push [m/s] = (0, 0)            a direction in every cell
flow air [m/s] = (0, 0)               a vector that never piles up: pressure is worked out
param leak [1/s] = 0.03 from 0 to 1   a number to turn
param leak = 0.03 +- 0.01             how well it is known, one standard deviation
let glass = rect(0.9, 0.2, 1, 0.5)    a name for a formula or shape
let warmed(u, k) = k * (u - 5)        a function
table supply = 0: 0, 6: 1, 24: 0      a curve, read with supply(x), straight between points
start heat = 90 in circle(0.5, 0.5, 0.1)
```

Materials give several properties at once. Each property becomes a name you can use in rules:

```mesh
world Wall
use materials
material cork: k = 0.04 W/m/K, rho = 120 kg/m^3, cp = 1800 J/kg/K
space grid 80 size 0.4 m
field heat [degC] = 10
fill brick
fill cork in rect(0.2, 0.3)
heat' = spread(heat, k) / (rho * cp)
hold heat = 20 at left
hold heat = 0 at right
watch flux [W/m^2] = average -k * grad(heat).x in rect(0.02, 0.15)
run until steady
```

The first `fill` covers the world. Later ones win where they overlap.

## Rules and formulas

`heat' = ...` says how fast `heat` changes; `height'' = ...` how fast its rate of change changes, as
in a wave. Each term, separated by `+` or `-`, is a cause that `why` can switch off. A field without
a rule stays as it is.

Formulas have `+ - * / ^`, comparisons (`> < >= <=`), `and`, `or`, and a choice:

```text
let fire = 2 * fuel when heat > 100
let push = 3 when t < 10 else 0
```

| Shapes | |
| --- | --- |
| `circle(x, y, radius)` | |
| `rect(left, bottom, right, top)` | in one dimension `rect(left, right)` |
| `line(x1, y1, x2, y2, width)` | |
| `box(x1, y1, z1, x2, y2, z2)`, `sphere(x, y, z, radius)` | three dimensions |
| `outside(shape)`, `a and b`, `a or b` | |

A shape that has a name can be used wherever a shape can: `let lens = circle(...) and circle(...)`, then
`watch inside = average light in lens`. Name it before you use it.

| Changes in space | |
| --- | --- |
| `lap(u)` | spreading, evenly |
| `spread(u, k)` | spreading through a conductivity `k` that varies |
| `carry(u, v)`, `carry(u, vx, vy)` | what a movement `v` carries along, sign included |
| `grad(u)`, `div(v)`, `curl(v)` | |
| `speed(v)`, `dot(v, w)`, `v.x` | |
| `pressure(v)` | of a flow, per unit of density |

Also: `sin cos tan exp log sqrt abs tanh floor step min max clamp mod`, and
`noise(detail, seed)`, a natural-looking texture from 0 to 1. `pi`, `t` (time), `x`, `y`, `z`, and the
directions `up down left right` are names.

## Sides and walls

```text
wall circle(0.5, 0.5, 0.1)            nothing passes; a flow sticks to it
hold heat = 5 at right                a value along a side
hold heat = 90 in circle(...)         a value in a shape
hold air = (1, 0) at left             an inflow
open right                            a flow may leave or enter
slip top, bottom                      a flow slides along without friction
```

Without any of these a side lets nothing through: no heat, no matter, and a flow stops at it.

## Measuring

```text
watch desk = average heat in circle(0.8, 0.3, 0.05)
watch peak = highest heat             also total, lowest; a shape is optional
watch tip  = heat at (0.5, 0.2)       one point
tally used = total power * heater     added up over time
data desk = 0: 12, 5: 14.1, 10: 15.8  time: value
```

`total` multiplies by area (by volume in three dimensions, by length in one). Rules may use a
watch by name, which is how a thermostat reads its room.

## Running

```text
run 40
run 90 min
run until steady                      until nothing changes any more
run until steady within 60 days
show heat as warmth, smoke as ink     what to draw; the first is solid, others are laid over it
solver precise tolerance 1e-5         the default, "auto", is nearly always right
solver euler step 0.01
```

## What the world looks like

`model NAME` tells the Studio what the world is a model of. **It changes the picture and nothing else**; no result
depends on it. ([What is computed and what is drawn](studio.md#what-is-physics-and-what-is-drawing).)

| `model` | Dimensions | What is built |
| --- | --- | --- |
| `room` | 2, 3 | a room, cut open, with walls and furniture |
| `wall` | 1 | a wall cut through, showing what it is made of |
| `roof` | 1 | a small building under a flat roof |
| `plate` | 2 | an upright plate on a cold foot. What `find where` placed stands out of it |
| `cup` | 2 | a cup |
| `lamp` | 2 | a tall glass vessel |
| `tunnel` | 2 | a wind tunnel, from the side |
| `sea` | 2 | open water. Walls are land |
| `tank` | 2 | a water tank. Walls are blocks in it |
| `river` | 2 | water between two banks. Walls are islands |
| `bench` | 2 | a laboratory table with a screen, or a lens |
| `town` | 2 | streets of houses |
| `forest` | 2 | trees, as tall as the first quantity shown |
| `ground` | 2 | a cut through the ground, with a house on top |
| `animal` | 2 | a cat that wears the world |

Regions become things by their names:

| A shape or watch called something like | becomes |
| --- | --- |
| `heater`, `radiator`, `stove` | a radiator |
| `window`, `glass`; `door` | an opening in the wall |
| `desk`, `table`; `sofa`, `bed` | furniture |
| `village`, `town`, `harbour`, `farm` | houses |
| `school`, `hospital`, `station` | a larger building |
| `pipe`, `cable`; `glass`, `lens` and `lamp` on a bench | what they say |

Without a `model`, or with one that doesn't fit, the world is drawn as a landscape.

Palettes: `thermal warmth fire leaf water wave rust town rose teal coat ink smoke viridis
spectrum`.

## Questions

Questions can stand in the program, be typed into the Studio, or be given to `mesh ask`. A reading
is a watch, at the end unless you say otherwise: `desk`, `desk at 10 min`, `highest desk`,
`lowest desk`, `average desk`.

```text
why desk
why not desk > 19
find heater so desk > 19
find heater, window minimize heater so desk > 19 and desk at 5 < 15
find where fuel = 0 in rect(0.2, 0, 0.8, 1) on 10% so village > 0.8
find k, room so cup fits data
when desk > 19
budget heat
how sure desk
compare insulation = 0.5, 1, 2
compare mild_night, hard_frost
compare heat_price = 0.3, 0.6, 1.2 find width minimize cost
expect desk = 9.45 +- 0.1
expect desk > 9
```

`minimize` and `maximize` take a formula of readings and parameters, or a `let` that is one.
`scenario winter: outside = -5, wind = 3` names a set of values for `compare` and `--scenario`.

After each answer come the checks that were made on it, each with its fate: `held`, `mended`,
`close`, `broke` or `open`. The [guide](guide.md#reading-the-verdict) says how to read them. Together they
cost about as much as a few of the answers did; what would cost more is left `open`. `compare` with fixed values and
`budget` get no checks. "Not decided" means that a search had nothing to go by.

## Units

Write units after a number (`5 cm`, `0.9 per min`, `9.8 m/s^2`) or in brackets after a name
(`[W/m^2]`, `[W per m^2]`). They are combined with `*`, `/`, `^` and `per`; inside brackets a space also
multiplies.

A formula has to make sense: both sides of `+` need the same units, and a rule needs those of its
field per second. A number without a unit fits anywhere, so programs without units work too, but
nothing is checked for them.

`degC` and `degF` are points on a scale; a difference is in `K`. `unit people` makes a unit of your
own.

## Libraries

`use materials`, `use constants` and `use physics` bring in the files in [std/](../std). `use "other.mesh"`
brings in your own, from the same folder (not in the browser).

- **materials**: air, water, ice, wood, brick, concrete, glass, plasterboard, mineral_wool, foam,
  soil, granite, steel, stainless, aluminium, copper, silicon, each with `k`, `rho`, `cp`
- **constants**: `gravity`, `stefan_boltzmann`, `gas_constant`, `light_speed`, `boltzmann`,
  `vacuum_permittivity`, `elementary_charge`
- **physics**: laws of heat, flow, waves, light, electricity, motion and life, [each with its source and
  test](physics.md)

## The command line

```text
mesh new NAME              write a first program
mesh run FILE              run it, show it, answer its questions
mesh ask FILE "QUESTION"   ask one more
mesh challenge FILE "Q"    ask it, and do everything to break the answer
mesh repl FILE             keep a world open and talk to it
mesh check FILE...         look for mistakes without running
mesh test FILE...          check every "expect" line; fails if one doesn't hold
mesh build FILE -o OUT     make one file that runs this world anywhere
mesh emit KIND FILE        ast, ir, adjoint, clif, llvm or wasm
mesh lsp                   language server
mesh mcp                   server for AI assistants (Model Context Protocol)

--set NAME=VALUE    --scenario NAME    --backend jit|llvm|interp
--save FILE.csv|.png|.vtk|.json    --frames N    --quiet    --no-ask    --trust
```

`--trust` answers without the checks. `mesh build` puts the program's text and `mesh` itself into one
file. It needs nothing installed, and compiles the world to machine code each time it starts.
