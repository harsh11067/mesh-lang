# Guide

This guide builds one small world, step by step. You can paste each program into the
[Studio](https://harsh11067.github.io/mesh-lang/) as you go. No knowledge of numerical methods
is needed, only the idea of a rate of change.

## 1. A rod that cools

```mesh
world Rod
space grid 60

field heat = 20

heat' = -0.1 * (heat - 5)

watch middle = heat at (0.5)
run 30
```

- `space grid 60` is a line of 60 cells. Unless you say otherwise it is 1 long.
- `field heat = 20` is a quantity with a value in every cell. It starts at 20 everywhere.
- `heat' = ...` is the rule. The mark after the name means "how fast it changes". Here every
  cell loses heat at a tenth of its difference from 5.
- `watch` follows one number while the world runs, and `run 30` lets it run for 30 time units.

The order of the lines doesn't matter, except where two lines overwrite each other (`fill`,
`start`). A line that begins with a space continues the one before it.

## 2. Heat that spreads

In that rod nothing moves from cell to cell. `lap` does that: `lap(heat)` is positive where a
cell is colder than its neighbours and negative where it is warmer, so adding it evens things
out.

```mesh
world Rod
space grid 60

field heat = 5
param burner = 40   from 0 to 100
param metal  = 0.03 from 0 to 0.1

heat' = metal * lap(heat)
      + burner * rect(0.1, 0.2)
      - 0.05 * (heat - 5)

watch end = average heat in rect(0.9, 1)
run 60

why end
```

A shape in a formula is 1 inside, 0 outside, and in between in a cell that it cuts. So
`burner * rect(0.1, 0.2)` heats only that part of the rod.

A `param` is a number you can turn. In the Studio each one gets a slider. Its range is also
where `find` is allowed to look.

`why end` switches off each line of the rule in turn, runs the world again, and shows what
`end` would have been. Then it turns every parameter a little up and down.

## 3. A room, with units

Two numbers after `grid` make a flat world, seen from above or in section. Units are optional,
but they pay for themselves: MESH converts them and refuses to add things that don't match.

```mesh
world Study
space grid 64 x 48 size 4 m x 3 m

field air [degC] = 12

param power   [K/min] = 5     from 0 to 30
param mixing  [m^2/s] = 0.004 from 0.001 to 0.02
param outside [degC]  = 0     from -15 to 15

let radiator = rect(0.2, 0.3, 0.45, 1.2)
let window   = rect(3.85, 1, 4, 2.2)

air' = mixing * lap(air)
     + power * radiator
     - 0.1 per min * window * (air - outside)
     - 0.004 per min * (air - outside)

wall rect(2, 0, 2.1, 1.6)

watch desk = average air in circle(3.1, 0.9, 0.25)
show air as warmth
run 3 h

why desk
when desk > 13 degC
find power so desk > 20 degC
```

- `[degC]` after a name is its unit. Numbers without a unit are taken to be in it.
- `space ... size 4 m x 3 m` sets the size. Positions are then in metres, or in any length you
  write, such as `20 cm`. Cells are square, so the two numbers have to fit each other.
- `let` names a shape or a formula. It costs nothing; it is there for you to read.
- Nothing passes through a `wall`.

Try `find power, mixing so desk > 20 degC`.

### Reading the verdict

Under each answer stands what MESH did to break it:

- **held**: tried, and the answer stands.
- **close**: nearly. The goal is missed by a little (up to a twentieth of the way it had to go), or a number moved
  more than it should. Leave some room. If the check names a better value, it says whether that one has been
  tried on finer cells as well.
- **mended**: the first answer didn't survive a closer look, so what you see is a better one.
- **broke**: the answer changes when the world is computed more finely. Don't use the number; use a
  finer grid.
- **open**: the check couldn't settle it, usually because it would cost far more than the answer did.

Not every question is challenged: `compare` with fixed values and `budget` only report what was computed.

`mesh challenge FILE "QUESTION"`, or "Try everything to break it" in the Studio, runs the expensive
checks too, and measures on three grids how fast the error shrinks. That is still not a proof. And a verdict is
about your program: that it was computed properly, not that it describes the real room.

### When there is no answer

Not every wish can be granted. This is the room from the front page, asked to reach 19 degC by
stopping its leak alone:

```text
> find leak so desk > 19 degC
I found no way to reach desk > 19 degC by changing leak within its allowed range, in 82
tries. The closest has leak = 0 per s.

What that does:
                  now         then
  desk > 19 degC  9.447 degC  10.43 degC  missed

leak is at the low end of its range, so a wider range might do better.

I looked again in 3 ways and still found no way. That is a search, not a proof.
  held    A wider search. Looking between the first tries, and closely around the best of
          them, found nothing that works either. That is a search, not a proof that nothing
          would.
  held    Shorter steps. With steps half as long the closest design still falls short.
  held    Smaller cells. On cells half the size the closest design still falls short.
```

Read it from the top. A perfectly tight room gets the desk to 10.43 degC, so the leak is worth one
degree and you need ten. The next question is which parameter is worth more:

```text
> why not desk > 19 degC
Desk at the end is 9.447 degC, which misses by 9.553. One parameter could fix that on its
own.

What each parameter could do alone:
  parameter  now         needed                 best it gives
  heater     6 K/s       46.8 K/s would do it   19 degC
  air        0.02 m^2/s  not enough on its own  10.06 degC
  window     1 per s     not enough on its own  12.5 degC
  leak       0.03 per s  not enough on its own  10.43 degC
```

Only the heater can do it alone. If 46.8 K/s is more heater than you have, let two things move:
`find heater, window so desk > 19 degC` gets there with 26.55 K/s and a window that lets
nothing through.

### When MESH can't tell

A search follows slopes: a little more heater, a little warmer desk. If nothing it tries makes any difference, there
is no slope, and a working value may sit in a gap between two tries. Then MESH doesn't say no:

```text
> find a, b so seen > 0.5
Not decided. None of 86 tries reached seen > 0.5, and seen at the end hardly moved between
them, so nothing showed me where to look. A value that works may be hidden in a narrow range
I stepped over.

This is not a no. I had nothing to go by, so I can't tell.
```

Narrow the ranges of your parameters, or watch something that changes sooner, and ask again.

### What it is a model of

Add a line, and the Studio builds the thing instead of a coloured map:

```text
model room
```

It draws walls around the plan, a radiator where a shape is called `radiator`, a window where one is called
`window`. It changes the picture and nothing else. There are fifteen kinds, listed in the
[reference](reference.md#what-the-world-looks-like).

## 4. A world that reacts

A watch can be read by the rules, so a world can respond to what is measured in it. This is a
thermostat, and a meter for what it uses:

```mesh
world Thermostat
space grid 64 x 48 size 4 m x 3 m

field air [degC] = 14
param power  [K/min] = 10 from 0 to 30
param target [degC]  = 20 from 15 to 25
param mixing [m^2/s] = 0.004

let radiator = rect(0.2, 0.3, 0.45, 1.2)
let need     = clamp((target - desk) / 2 K, 0, 1)

air' = mixing * lap(air)
     + power * need * radiator
     - 0.008 per min * (air - 0 degC)

watch desk = average air in circle(3.1, 0.9, 0.25)
tally used [K m^2] = total power * need * radiator
run 3 h

scenario thrifty: target = 18
compare thrifty
find power minimize used so desk > 18 degC
```

`tally` adds up over time. `scenario` names a set of values, and `compare` runs them side by
side.

## 5. Air that moves

A `flow` is a movement that never piles up, like air in a room or water in a pipe. MESH works
out the pressure that keeps it so. `carry(what, flow)` moves something along with it, including
the flow itself:

```mesh
world Chimney
space grid 48 x 72 size 1 x 1.5

flow  air  = (0, 0)
field warm = 0
param lift = 4 from 0 to 10

air'  = carry(air, air) + 0.002 * lap(air) + lift * warm * up
warm' = carry(warm, air) + 0.002 * lap(warm) + 2 * circle(0.5, 0.2, 0.08)

hold warm = 0 at top

watch rising = highest air.y
show warm as thermal
run 6
```

`(0, 0)` is a vector, `up` is the direction up, and `air.y` is one part of a vector. `hold` keeps a
field at a value, along a side or inside a shape. Every side is a solid wall unless you `open` it,
let the flow `slip` along it, or join it to the opposite one with `wrap`.

## 6. Letting MESH draw

`find where` looks for a *place* instead of a number. Here a chip is hot all over, and there is
enough copper for 15% of it:

```mesh
world HeatSink
space grid 48 x 48 size 4 cm x 4 cm

field warm [K] = 0
field copper   = 0

warm' = spread(warm, 1 mm^2/s + copper * 100 mm^2/s) + 3 K/s
hold warm = 0 at bottom

watch typical = average warm
show warm as thermal, copper as teal
run 120 s

find where copper = 1 on 15% minimize typical
```

`spread(warm, k)` is `lap` for something whose conductivity differs from place to place. MESH grows
a shape from the slopes and races it against bars, plates, blocks and rings with the same amount of
copper. It tells you how far ahead the winner is, or that a plain shape won.

## 7. Matching measurements

If you have readings, MESH can find the parameters that explain them and tell you how well they
are known:

```mesh
world Coffee
space grid 12 x 5

field temp = 88
param k    = 0.10 from 0 to 1
param room = 20   from 10 to 35

temp' = -k * (temp - room)

watch cup = average temp
data cup = 0: 88.1, 5: 72.4, 10: 60.2, 15: 51.6,
           20: 44.5, 30: 35.3, 40: 30.1, 50: 27.2
run 50

find k, room so cup fits data
```

## 8. Laws you don't have to write

`use physics` brings in [a library](physics.md) of them. This one knows that soil takes far more heat to freeze than to
cool:

```mesh
world Frost
use physics
space grid 50 size 1 m

field soil [degC] = 6
let store = 2.2e6 J/m^3/K

soil' = 1.5 W/m/K / store * lap(soil) / slush(soil, 0 degC, 1 K, 67e6 J/m^3, store)
hold soil = -10 at left

watch root [degC] = average soil in rect(0.28 m, 0.32 m)
show soil as warmth
run 30 day

when root < 0
```

## Where to go next

Look through the [worlds](worlds.md), then the [reference](reference.md) when you need the exact form
of something. If an answer surprises you, read its verdict, and look at [Limits](limits.md): an
answer that changes when the cells get smaller isn't an answer yet.
