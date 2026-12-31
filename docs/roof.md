# A hot roof in Hyderabad

A top-floor room under a bare concrete roof is an oven in April. White paint is the cheap fix.
This page works out what it does, and it is just as much about how far to believe that.

![The roof slab over four days, before and after painting](images/roof.png)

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
