# Physics library

`use physics` brings in laws that turn up again and again. Each is an ordinary function written in MESH, one
line long, in [std/physics.mesh](../std/physics.mesh). There is nothing in it you couldn't write yourself,
and you can read exactly what it does.

What the language itself provides is in the [reference](reference.md#rules-and-formulas): spreading
(`lap`, `spread`), being carried along (`carry`), incompressible flow (`flow`), `grad`, `div`, `curl`.

Every law is held against a value worked out by other means, in the program named in the last column. They
run with every change to MESH.

## Heat

| Law | Gives | Source | Tested in |
| --- | --- | --- | --- |
| `leaking(temp, outside, rate)` | `-rate * (temp - outside)`: a loss to the surroundings | [Newton's law of cooling](https://en.wikipedia.org/wiki/Newton%27s_law_of_cooling) | [coffee](../examples/coffee.mesh) |
| `convecting(temp, outside, film)` | heat gained from the air, per area | the same | [laws](../validation/laws.mesh) |
| `radiating(temp, outside, emissivity)` | heat gained by radiation, per area. Temperatures are absolute; `degC` is converted | [Stefan-Boltzmann law](https://en.wikipedia.org/wiki/Stefan%E2%80%93Boltzmann_law) | [radiation](../validation/radiation.mesh) |
| `fading(depth, absorption)` | the share of light left at a depth | [Beer-Lambert law](https://en.wikipedia.org/wiki/Beer%E2%80%93Lambert_law) | [laws](../validation/laws.mesh) |
| `slush(temp, melting, range, latent, cp)` | how much more heat a degree takes while something melts. Divide the rule by it | [Stefan problem](https://en.wikipedia.org/wiki/Stefan_problem), by the apparent heat capacity | [melting](../validation/melting.mesh) |
| `melted(temp, melting, range)` | the share that has melted, 0 to 1 | the same | [melting](../validation/melting.mesh) |
| `saturation(temp)` | pressure of water vapour in saturated air | [Alduchov and Eskridge, 1996](https://www.osti.gov/biblio/548871) | [laws](../validation/laws.mesh) |

## Flow

| Law | Gives | Source | Tested in |
| --- | --- | --- | --- |
| `buoyancy(temp, still, expansion, g)` | the push upwards on warm fluid | [Boussinesq approximation](https://en.wikipedia.org/wiki/Boussinesq_approximation_(buoyancy)) | [convection](../validation/convection.mesh), written out |
| `coriolis(flow, turn)` | the turning of the Earth | [Coriolis force](https://en.wikipedia.org/wiki/Coriolis_force) | [inertia](../validation/inertia.mesh) |
| `dragging(flow, rate)` | drag that grows with the square of the speed | [Drag equation](https://en.wikipedia.org/wiki/Drag_equation) | [laws](../validation/laws.mesh) |
| `darcy(press, permeability, viscosity)` | seeping through sand or soil | [Darcy's law](https://en.wikipedia.org/wiki/Darcy%27s_law) | [seepage](../validation/seepage.mesh) |
| `settling(radius, heavier, viscosity, g)` | how fast a small ball sinks | [Stokes' law](https://en.wikipedia.org/wiki/Stokes%27_law) | [laws](../validation/laws.mesh) |

## Waves, light and electricity

| Law | Gives | Source | Tested in |
| --- | --- | --- | --- |
| `waves(u, c)` | the wave equation, for `u'' = waves(u, c)` | [Wave equation](https://en.wikipedia.org/wiki/Wave_equation) | [drum](../validation/drum.mesh) |
| `induction(electric)` | how the magnetic field of light in a plane changes. The electric one follows `curl(magnetic) / index^2` | [Maxwell's equations](https://en.wikipedia.org/wiki/Maxwell%27s_equations) | [light](../validation/light.mesh) |
| `ohm(potential, conductivity)` | the current | [Ohm's law](https://en.wikipedia.org/wiki/Ohm%27s_law) | [wire](../validation/wire.mesh) |
| `joule(potential, conductivity)` | the heat that the current leaves behind | [Joule heating](https://en.wikipedia.org/wiki/Joule_heating) | [wire](../validation/wire.mesh) |

## Motion

| Law | Gives | Source | Tested in |
| --- | --- | --- | --- |
| `swinging(angle, length, g)` | a pendulum, for `angle'' = ...`, at any angle | [Pendulum](https://en.wikipedia.org/wiki/Pendulum_(mechanics)) | [pendulum](../validation/pendulum.mesh) |
| `springing(place, pace, stiffness, friction)` | a spring with friction, for `place'' = springing(place, place', ...)` | [Harmonic oscillator](https://en.wikipedia.org/wiki/Harmonic_oscillator) | [laws](../validation/laws.mesh) |

## Life and chemistry

| Law | Gives | Source | Tested in |
| --- | --- | --- | --- |
| `logistic(u, rate, ceiling)` | growth that levels off | [Logistic function](https://en.wikipedia.org/wiki/Logistic_function) | [front](../validation/front.mesh) |
| `threshold_growth(u, rate, threshold, ceiling)` | growth that fails when there are too few | [Allee effect](https://en.wikipedia.org/wiki/Allee_effect) | [laws](../validation/laws.mesh) |
| `predation(prey, hunters, rate, handling)` | what hunters eat, when each catch takes time | [Functional response](https://en.wikipedia.org/wiki/Functional_response), type II | [laws](../validation/laws.mesh) |
| `arrhenius(rate, activation, temp)` | how fast something reacts at a temperature | [Arrhenius equation](https://en.wikipedia.org/wiki/Arrhenius_equation) | [laws](../validation/laws.mesh) |
| `saturating(u, half)` | uptake that saturates | [Michaelis-Menten kinetics](https://en.wikipedia.org/wiki/Michaelis%E2%80%93Menten_kinetics) | [laws](../validation/laws.mesh) |
| `switching(u, half, n)` | a switch that several must turn together | [Hill equation](https://en.wikipedia.org/wiki/Hill_equation_(biochemistry)) | [laws](../validation/laws.mesh) |
| `exciting(u, rest)`, `resting(u, rest, pace, a, b)` | a nerve, or a heart: it fires, then has to rest | [FitzHugh-Nagumo model](https://en.wikipedia.org/wiki/FitzHugh%E2%80%93Nagumo_model) | [laws](../validation/laws.mesh) |
| `parting(u, width)` | two materials that separate | [Allen-Cahn equation](https://en.wikipedia.org/wiki/Allen%E2%80%93Cahn_equation) | [laws](../validation/laws.mesh) |

`cycle(period)` goes from 0 to 1 and back, smoothly.

## Using them

Laws carry units, so putting a speed where a temperature belongs is an error. Here a steel plate glows and
cools, by radiation and by the air:

```mesh
world Plate
use physics
use materials
space grid 40 x 40 size 20 cm x 20 cm

field heat [degC] = 700
fill steel

param polish = 0.8 from 0.05 to 0.95       # the emissivity
let thick = 5 mm

heat' = spread(heat, k) / (rho * cp)
      + 2 * radiating(heat, 20 degC, polish) / (rho * cp * thick)
      + 2 * convecting(heat, 20 degC, 10 W/m^2/K) / (rho * cp * thick)

watch middle [degC] = average heat
show heat as fire
run 10 min

why middle
```

And a ripple on a drum, in one line of physics:

```mesh
world Drum
use physics
space grid 80 x 80
field skin = 0.2 * exp(-((x - 0.3)^2 + (y - 0.6)^2) / 0.005)
skin'' = waves(skin, 1)
hold skin = 0 at left, right, top, bottom
watch loudest = highest skin
show skin as wave
run 1
```

Two of the [examples](worlds.md) are built on the library: the [frozen pipe](../examples/pipe.mesh) on
melting, and the [lens](../examples/lens.mesh) on light.

## What isn't here

Laws that a grid of square cells can't carry well, or that MESH has no solver for: shocks in gases,
elasticity, turbulence models, radiation between surfaces that see each other, surface tension. See
[Limits](limits.md).

## Making your own

Put functions in a file and bring it in by name. This is all a library is:

```text
let evaporating(temp, dryness, rate) = -rate * dryness * saturation(temp)
```

`use "mine.mesh"` finds it in the same folder (on your computer, not in the browser).
