# A hot roof in Hyderabad

A top-floor room under a bare concrete roof is an oven in April. White paint is the cheap fix.
This page works out what it does, and it is just as much about how far to believe that.

![The roof slab in the Studio on the fourth afternoon, hot side up, with the temperature of the room below](images/roof.png)

```mesh
world Roof
space grid 30 size 15 cm

field slab [degC] = 36
field room [degC] = 34

param white   = 0.35 +- 0.05 from 0.1 to 0.9
param airing [W/m^2/K] = 7 +- 2 from 1 to 30
param wind   [W/m^2/K] = 13     from 5 to 30
param inner  [W/m^2/K] = 6.5    from 3 to 12

# April 2014, hour by hour, from NASA POWER.
let hour = mod(t / 1 h, 24)
let sun = 910 W/m^2 * max(0, sin(pi * (hour - 5) / 12.4))^1.5
let outdoors = 32 degC + 6.8 K * cos(2 * pi * (hour - 14) / 24)
let sky = 412 W/m^2 - 0.9 * 5.67e-8 W/m^2/K^4 * slab^4

let top     = rect(0 cm, 0.5 cm)
let ceiling = rect(14.5 cm, 15 cm)
let store   = 2300 kg/m^3 * 880 J/kg/K * 0.5 cm

slab' = lap(slab) * 0.78 mm^2/s
      + (1 - white) * sun / store * top
      + sky / store * top
      - wind * (slab - outdoors) / store * top
      - inner * (slab - room) / store * ceiling

# Air, walls and furniture, per square metre.
room' = inner * (under - room) / 60 kJ/m^2/K
      - airing * (room - outdoors) / 60 kJ/m^2/K

watch over   [degC] = average slab in rect(0 cm, 0.5 cm)
watch under  [degC] = average slab in rect(14.5 cm, 15 cm)
watch inside [degC] = average room
run 87 h

scenario painted: white = 0.75
compare painted
find white so highest inside < 38.5 degC
```

`white` is the share of sunlight that the roof throws back: about 0.35 for grey concrete that has
seen some weather, 0.75 for fresh white paint.

The slab is cut into 30 slices from the sun to the ceiling. Sunlight and the sky act on the top slice,
the room on the bottom one, and the room itself is one number. The weather is a smooth curve through
April 2014 at 17.1° N, 78.5° E from [NASA POWER](https://power.larc.nasa.gov): 262 W/m² of sun on
average over day and night, 32 °C of air, warmest at two in the afternoon. The run starts at
midnight and ends at three in the afternoon of the fourth day, when the start is forgotten.

## What white paint does

```text
> compare painted
  scenario  over        under       inside
  now       48.84 degC  45.47 degC  40.85 degC
  painted   39.48 degC  37.72 degC  37.47 degC
```

At three in the afternoon the top of the slab is 9 degrees cooler, the ceiling 8, the room 3. The hottest
the room gets falls from 41.5 to 38.0 °C. Over a whole day and night the room is **1.8 °C** cooler
on average.

```text
> why highest inside
The highest inside is 41.51 degC. What raises it most is "(1 - white) * sun / store * top":
without it, it would be 35.78.

> find white so highest inside < 38.5 degC
Set white to 0.6942 (now 0.35).
  held    Shorter steps. With steps half as long, the highest inside is 38.5 degC, so it
          still works.
  held    Smaller cells. On cells half the size, the highest inside is 38.51 degC, a hair
          short: 0.274% of the way it had to go. white = 0.6955 would meet it there too.
```

So paint has to stay whiter than about 0.7 to keep the room under 38.5 °C. Fresh white paint does that.
Paint that has collected two summers of dust may not: turn `white` down and see.

## How sure is that?

Nobody has measured this roof. `+-` in the program says how well each number is known, and MESH
carries that through:

```text
> how sure highest inside
The highest inside is 41.51 +- 0.56 K. Nine in ten plausible worlds give between 40.78 and
42.68 degC. Pinning down white would help most.

  parameter  known to        share of the doubt
  white      0.35 +- 0.05    53%
  airing     7 W/m^2/K +- 2  47%
```

That is useful before anybody climbs a ladder: measuring how much light the bare roof reflects is worth
more than anything else.

## Compared with a real one

The nearest published measurement we could read in full is a pilot on 25 low-income homes in Hyderabad, where
[cool roofs kept the indoor air 2 °C cooler on average](https://www.nrdc.org/bio/anjali-jaiswal/new-cool-roof-programs-india-hyderabad-part-1).
This model says 1.8 °C. Treat that as a sign that nothing is badly wrong, **not as a validation**: those
homes were covered with a white membrane rather than paint, they aren't this room, and their
slabs and weather are unknown to us. Nothing in the model was adjusted to meet that number.

## What it leaves out

- **Walls and windows.** Only the roof heats this room. Air changes with the outdoors at one steady
  rate, so nobody opens a window at night.
- **People.** A hot ceiling also radiates at whoever is under it, which can matter as much as the
  air. The model gives air temperature, not comfort.
- **Clouds, rain and humidity.** Every day is the same average April day.
- **Ageing.** Paint gets dirty; `white` stays as you set it.
- **Winter.** A white roof also keeps out sun you might want in January.

To make it yours, change the first lines: thickness, `white`, `airing`. The checks run again by
themselves. [Open it in the Studio](https://harsh11067.github.io/mesh-lang/#roof).
