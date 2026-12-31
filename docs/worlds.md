# Worlds

All eighteen come with the Studio. **Open** runs one in your browser. **Program** shows its text.
The pictures are what the Studio draws; [what in them is computed and what is only
drawn](studio.md#what-is-physics-and-what-is-drawing) is worth knowing.

## Heat

| | |
| --- | --- |
| [![Room](images/room.png)](https://harsh11067.github.io/mesh-lang/#room) | [![Radiator in 3D](images/radiator.png)](https://harsh11067.github.io/mesh-lang/#radiator) |
| **Room.** A cold window, a heater, a wall in the way. How strong must the heater be?<br>Ask: `why desk`, `find heater so desk > 19 degC`<br>Physics: spreading, a source, losses<br>[Open](https://harsh11067.github.io/mesh-lang/#room), [Program](../examples/room.mesh) | **Radiator in 3D.** Warm air rises from a radiator and falls off a cold window. A draught runs along the floor.<br>Ask: `why sofa`<br>Physics: incompressible flow, buoyancy, three dimensions<br>[Open](https://harsh11067.github.io/mesh-lang/#radiator), [Program](../examples/radiator.mesh) |
| [![Thermostat](images/thermostat.png)](https://harsh11067.github.io/mesh-lang/#thermostat) | [![Hot roof in Hyderabad](images/roof.png)](https://harsh11067.github.io/mesh-lang/#roof) |
| **Thermostat.** The room reads its own desk and turns its own heater. What do two degrees less save?<br>Ask: `find power minimize used so desk > 19 degC`<br>Physics: feedback, scenarios, a tally<br>[Open](https://harsh11067.github.io/mesh-lang/#thermostat), [Program](../examples/thermostat.mesh) | **Hot roof in Hyderabad.** A concrete roof in April. What does white paint do for the room below? [Worked through on its own page.](roof.md)<br>Ask: `find white so highest inside < 38.5 degC`, `how sure highest inside`<br>Physics: conduction, sunlight, radiation to the sky<br>[Open](https://harsh11067.github.io/mesh-lang/#roof), [Program](../examples/roof.mesh) |
| [![Wall insulation](images/insulation.png)](https://harsh11067.github.io/mesh-lang/#insulation) | [![Frozen pipe](images/pipe.png)](https://harsh11067.github.io/mesh-lang/#pipe) |
| **Wall insulation.** Brick, wool and brick in winter. How thick should the wool be if heat costs more?<br>Ask: `find wool_width minimize cost`<br>Physics: layers of real materials, costs<br>[Open](https://harsh11067.github.io/mesh-lang/#insulation), [Program](../examples/insulation.mesh) | **Frozen pipe.** A water pipe under a garden. When does it freeze, and how deep is deep enough?<br>Ask: `find depth minimize depth so water > 1`<br>Physics: melting and freezing, latent heat<br>[Open](https://harsh11067.github.io/mesh-lang/#pipe), [Program](../examples/pipe.mesh) |
| [![Heat sink](images/heatsink.png)](https://harsh11067.github.io/mesh-lang/#heatsink) | [![Cooling coffee](images/coffee.png)](https://harsh11067.github.io/mesh-lang/#coffee) |
| **Heat sink.** A hot plate and a little copper. Nobody draws the answer: it grows.<br>Ask: `find where copper = 1 on 15% minimize typical`<br>Physics: conduction, topology optimisation<br>[Open](https://harsh11067.github.io/mesh-lang/#heatsink), [Program](../examples/heatsink.mesh) | **Cooling coffee.** Eight readings of a cooling cup. What is its cooling constant, and how sure is that?<br>Ask: `find k, room so cup fits data`<br>Physics: fitting to data<br>[Open](https://harsh11067.github.io/mesh-lang/#coffee), [Program](../examples/coffee.mesh) |

## Air and water

| | |
| --- | --- |
| [![Vortex street](images/vortices.png)](https://harsh11067.github.io/mesh-lang/#vortices) | [![Lava lamp](images/lamp.png)](https://harsh11067.github.io/mesh-lang/#lamp) |
| **Vortex street.** Air past a post. Past a certain speed the wake begins to swing.<br>Ask: `why drag`<br>Physics: incompressible flow at a Reynolds number of about 100<br>[Open](https://harsh11067.github.io/mesh-lang/#vortices), [Program](../examples/vortices.mesh) | **Lava lamp.** Warm wax is light and rises, cools at the top, and sinks.<br>Ask: `why risen`<br>Physics: two fluids, buoyancy<br>[Open](https://harsh11067.github.io/mesh-lang/#lamp), [Program](../examples/lamp.mesh) |
| [![Tsunami](images/tsunami.png)](https://harsh11067.github.io/mesh-lang/#tsunami) | [![Ripples](images/ripples.png)](https://harsh11067.github.io/mesh-lang/#ripples) |
| **Tsunami.** The sea floor drops, and the wave slows and grows as the water gets shallow.<br>Ask: `find quake so highest harbour < 0.5 m`<br>Physics: shallow water waves<br>[Open](https://harsh11067.github.io/mesh-lang/#tsunami), [Program](../examples/tsunami.mesh) | **Ripples.** A wave tank with two slits. Where does the water dance?<br>Ask: `why bright`<br>Physics: the wave equation, damping<br>[Open](https://harsh11067.github.io/mesh-lang/#ripples), [Program](../examples/ripples.mesh) |
| [![River pollution](images/river.png)](https://harsh11067.github.io/mesh-lang/#river) | |
| **River pollution.** Three factories, an island, one dirty beach.<br>Ask: `find north so beach < 0.02`<br>Physics: flow, carrying, decay<br>[Open](https://harsh11067.github.io/mesh-lang/#river), [Program](../examples/river.mesh) | |

## Life and light

| | |
| --- | --- |
| [![Outbreak](images/outbreak.png)](https://harsh11067.github.io/mesh-lang/#outbreak) | [![Wildfire](images/wildfire.png)](https://harsh11067.github.io/mesh-lang/#wildfire) |
| **Outbreak.** An illness crosses a town. Who should be vaccinated to protect the school?<br>Ask: `find where well = 0 on 15% so highest school < 0.10`<br>Physics: an epidemic on irregular cells<br>[Open](https://harsh11067.github.io/mesh-lang/#outbreak), [Program](../examples/outbreak.mesh) | **Wildfire.** A spark, a village, and wind in between. Where should the firebreak go?<br>Ask: `find where fuel = 0 in rect(0.25, 0, 0.75, 0.69) on 10% so village > 0.8`<br>Physics: reaction, spreading, wind<br>[Open](https://harsh11067.github.io/mesh-lang/#wildfire), [Program](../examples/wildfire.mesh) |
| [![Leopard spots](images/spots.png)](https://harsh11067.github.io/mesh-lang/#spots) | [![Two slits](images/slit.png)](https://harsh11067.github.io/mesh-lang/#slit) |
| **Leopard spots.** Two chemicals paint a coat. Turn `feed` and `kill` to change the animal.<br>Ask: `why coat`<br>Physics: reaction and diffusion (Gray-Scott)<br>[Open](https://harsh11067.github.io/mesh-lang/#spots), [Program](../examples/spots.mesh) | **Two slits.** One particle goes through both slits, and is never found where its two halves cancel.<br>Ask: `why through`<br>Physics: the Schrödinger equation<br>[Open](https://harsh11067.github.io/mesh-lang/#slit), [Program](../examples/slit.mesh) |
| [![Light in a lens](images/lens.png)](https://harsh11067.github.io/mesh-lang/#lens) | |
| **Light in a lens.** Light slows down in glass, so it bends. Which glass makes the brightest focus?<br>Ask: `find index maximize focus`<br>Physics: Maxwell's equations in a plane<br>[Open](https://harsh11067.github.io/mesh-lang/#lens), [Program](../examples/lens.mesh) | |

## Worlds with a known answer

The programs in [validation/](../validation) have an exact solution or a published benchmark to meet.
[Validation](validation.md) lists them with their tolerances.
