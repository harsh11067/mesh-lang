# A hot roof in Hyderabad

A top-floor room under a bare concrete roof is an oven in April. White paint is the cheap fix.
This page works out what it does, and it is just as much about how far to believe that. The short
answer: it helps, and [measurements at a school](#a-school-where-the-model-disagrees) say it helps more than
this model finds.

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
  close   Smaller cells. On cells half the size, the highest inside is 38.51 degC, just
          short: 0.274% of the way it had to go. white = 0.6955 would meet it there, and
          still does on cells a third of the size.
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

## Compared with real ones

### A school where the model disagrees

Two classrooms of a school near Hyderabad were measured from March to May 2014, one under a white
roof and one under a dark one. A reader of this page pointed us to the study: 150 mm of
uninsulated concrete, with 0.4 of the sunlight reflected before and 0.6 after. We gave the model those three
numbers and changed nothing else.

| Average cooling | Model | Measured | The model finds |
| --- | --- | --- | --- |
| air in the room | 0.9 °C | 2.1 °C | less than half |
| top of the roof | 2.4 °C | 12.3 °C | a fifth |

**The model falls far short, and we have not tuned it to hide that.** The arithmetic is not the reason: the same
numbers come out on finer cells and with shorter steps. So the gap lies in what the model assumes, in
what was measured, or in what is being compared.

We tried the explanations we could think of, one on top of the other:

| | Air in the room | Top of the roof |
| --- | --- | --- |
| the model, day and night | 0.9 °C | 2.4 °C |
| counting only nine to four, when a classroom is in use | 1.1 °C | 5.3 °C |
| and with hardly any wind over the roof (`wind = 5`) | 1.5 °C | 7.4 °C |
| and with the sun of a clear day (1000 instead of 910 W/m² at noon) | 1.7 °C | 8.0 °C |
| **measured** | **2.1 °C** | **12.3 °C** |

Even all of them together don't reach the measurement, and none of them is known to be true of that school. What
is left may be the coating (more than 0.6 when new), other differences between the two rooms, such as shade
or an open door, or something this model doesn't have. We don't know which.

**What this means for you:** believe the direction, that white is cooler and that the top of the slab gains most.
Don't believe the size. If the school is right, this page *understates* what paint does.

To see for yourself:

```text
mesh run examples/roof.mesh --no-ask --set white=0.4
mesh run examples/roof.mesh --no-ask --set white=0.6
```

**The study:** V. Garg, R. Kotharkar, J. Sathaye and others, "Assessment of the impact of cool roofs in rural
buildings in India", *Energy and Buildings* 114 (2016) 156-163
([publisher](https://www.sciencedirect.com/science/article/abs/pii/S0378778815300724),
[ResearchGate](https://www.researchgate.net/publication/282620876_Assessment_of_the_Impact_of_Cool_Roofs_in_Rural_Buildings_in_India),
[Academia](https://www.academia.edu/113798994/Assessment_of_the_impact_of_cool_roofs_in_rural_buildings_in_India)).
**What we could check:** the 2.1 °C stands in a [summary by Sustainable Energy for
All](https://www.seforall.org/data-stories/chilling-prospects-data-story-sustainable-cooling-in-schools),
which adds a peak of 5 °C. We could not open the paper itself. The 12.3 °C, the slab and the two reflectivities come
from the reader and from search results that quote it. If you have the paper and we have something wrong,
please [tell us](https://github.com/harsh11067/mesh-lang/issues).

### Homes where it happens to agree

A pilot on 25 low-income homes in Hyderabad found that
[cool roofs kept the indoor air 2 °C cooler on average](https://www.nrdc.org/bio/anjali-jaiswal/new-cool-roof-programs-india-hyderabad-part-1).
With paint going from 0.35 to 0.75, this model says 1.8 °C. **That is not a validation**, and after the school
it is weaker than it looks: those homes were covered with a white membrane rather than paint, they aren't this
room, and their slabs and weather are unknown to us.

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
