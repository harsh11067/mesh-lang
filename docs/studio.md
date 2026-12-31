# The Studio

[harsh11067.github.io/mesh-lang](https://harsh11067.github.io/mesh-lang/) is the whole of MESH in a web
page: editor, compiler, simulation and questions. Nothing is installed, and your program is not sent
anywhere. It is compiled and run on your own computer.

![The Studio with the room: the program on the left, the model in the middle, questions on the right](images/studio.png)

- **Left: the program.** Mistakes are underlined as you type, with a way to fix them. Point at a word to
  see what it means and what unit it has. Ctrl+Space offers what fits.
- **Middle: the world.** Drag to turn it, scroll to come closer, click a place to read it there. "Watch
  this place" writes a `watch` line for it, and "Why is it like this here?" asks.
- **Below: time.** Every `watch` has a curve. Drag along it to move through the run. Space starts and stops.
- **Right: parameters and questions.** Each `param` has a slider. Press a question from the program, or
  type your own. After `why`, every cause is marked on its own line of the program.

**Share** makes a link that holds the whole program. It stands after the `#`, which browsers don't
send to the server. **What the compiler made** shows the kernels, their derivatives and the WebAssembly.

## Model, Landscape, Flat

The buttons above the world choose how it is drawn. **They never change what is computed.**

- **Model** builds what the program is about. `model room` gives a room with walls and a window, `model
  roof` a house cut open, `model lamp` a lava lamp.
- **Landscape** draws the values as ground: a hill is a hot place or a high wave.
- **Flat** is the plain picture, seen from above, without shadows.

In three dimensions, rays pass through nested shells of equal value, and "Cut" slices the world open.

### What is physics, and what is drawing

The colours, the shapes of your walls and regions, and the numbers come from the computation. All else is
there so that you can see what you are looking at:

| You see | What is computed |
| --- | --- |
| walls, floor and window of a [room](../examples/room.mesh) in 2D | a flat plan. The wall takes its colour from the floor at its foot; there is no air above it |
| copper standing out of the [heat sink](../examples/heatsink.mesh) | heat conduction in a flat plate. Where there is copper the plate conducts a hundred times better. The copper is raised so that you can see it. **No fins are simulated in 3D, and no air flows past them** |
| the [coffee](../examples/coffee.mesh) in a round cup | one temperature, falling by Newton's law. The cup's shape plays no part |
| the [lava lamp](../examples/lamp.mesh) and the [wind tunnel](../examples/vortices.mesh) | a flat slice of fluid |
| the [roof](../examples/roof.mesh) with a room under it | a line through the slab, and one number for the room |
| trees, houses, furniture, a fan, a cat | nothing. Trees in the [wildfire](../examples/wildfire.mesh) stand as tall as the fuel that is left, but no tree is simulated |
| hills in Landscape | the value, drawn as height. The height has no scale of its own |
| shells in 3D | places of equal value |

The Studio recognises things by the names you give your regions. In a `model room`, a shape called `heater`
becomes a radiator, `window` or `glass` a window, `desk` a desk. The full list is in the
[reference](reference.md#what-the-world-looks-like).

## If something doesn't work

- **"This is a flat picture..."** The 3D view needs WebGL 2. When a browser can't give it, because it is old,
  because hardware acceleration is off or because the graphics driver has stopped, the Studio draws a flat
  picture and says so. Everything else works, with the same numbers. To get 3D back, look for "hardware
  acceleration" in the browser's settings, or try another browser. You can also ask for the flat picture:
  [add `?flat` to the address](https://harsh11067.github.io/mesh-lang/?flat).
- **"The compiler could not be loaded..."** The page arrived but the compiler didn't. Check the connection and
  load the page again. If that doesn't help, the browser or a policy on it may be blocking WebAssembly.
- **A question takes long.** `find where` and worlds in 3D take many runs, and a browser gives each question
  one thread. The [command line](tools.md) uses all of your processor.
- **"MESH itself broke on this program."** That is a bug. Please [report it](https://github.com/harsh11067/mesh-lang/issues)
  with the program.

It is built to work on phones, with a keyboard alone, and with animations turned off in the system settings.
How it is made: [How it works](how-it-works.md#the-studio).
