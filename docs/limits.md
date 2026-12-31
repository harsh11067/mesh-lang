# Limits

MESH is young. It is good for understanding, teaching, first designs and exploring ideas. **Don't
use it as the only basis for a decision about safety.**

## What it can't do

- **Shapes that need a fitted mesh.** Space is a grid of square cells, or irregular ones for plain
  fields. A curved wall is a staircase for a flow, so drag and wall friction on curved bodies are
  rough.
- **Compressible flow, shocks, free surfaces.** A `flow` can't be squeezed. Two fluids can be
  mixed, as in the lava lamp, but there is no surface tension and no sharp interface.
- **Turbulence models.** What the grid doesn't resolve isn't there.
- **Solid mechanics, radiation between surfaces, particles.** You can write some wave and field equations yourself, and
  the [library](physics.md) has light in a plane; nothing more is built in.
- **Flows and vectors on irregular cells.**
- **Big problems.** Everything runs on one computer, on the processor. Hundreds of thousands of cells
  are comfortable; tens of millions are not. In the browser each run uses a single thread. There is
  no GPU backend: an early prototype had one, for simple rules only, and it was not carried over.

## What to keep in mind

- **A verdict is about the arithmetic.** MESH checks answers on shorter steps and on smaller cells,
  or larger ones where smaller would cost too much. That finds numbers that aren't settled. It can't
  find a cause you left out, a wrong conductivity, or a room that isn't like yours. Our own roof model holds every
  check, and [measurements at a school](roof.md#a-school-where-the-model-disagrees) found five times its effect on the
  top of the slab.
- **Not every answer is challenged.** `compare` with fixed values and `budget` report what was computed, without a
  second look.
- **The full challenge is no proof either.** `mesh challenge` adds a third grid and measures how fast the error
  shrinks. Three points on a curve are good evidence, not certainty.
- **The picture is not the physics.** Rooms, fins, trees and hills in the Studio are [ways of
  showing](studio.md#what-is-physics-and-what-is-drawing) a grid of numbers.
- **One step finer is not infinitely fine.** "Held" means the answer moved little when the cells were
  halved once. Errors shrink about four times per halving in smooth places, less near walls and
  corners.
- **`why` is about your program, not about nature.** It tells you what each line does in the world you
  described. If a cause is missing from the program, it is missing from the answer.
- **Causes don't add up.** Without the heater the desk would be 8, without the window 12.5; those two
  effects don't sum to anything, because the terms act on each other.
- **"Not decided" is an answer.** A search that finds no slope to follow says so. A goal met only in a sliver of a
  parameter's range can still be stepped over. If there is a slope, but it leads away from such a sliver, MESH may
  say that it found no way; it never says that there is none.
- **`find` can miss the best.** With one parameter the whole range is sampled. With several, or with
  `find where`, it searches from a few starting points and may stop at a good answer that isn't the
  best one. What it reports has always been run and checked. A shape is reported next to the best
  plain one of the same amount, so you can see whether the design earns its complexity.
- **`find where` is slow in the browser.** It takes hundreds of runs, on one thread there: a minute or
  two for the heat sink. The command line uses all of your processor.
- **LLVM is outside the exactness guarantee.** `--backend llvm` calls your system's maths library, so its last digits can
  differ. Everything else, the browser included, uses MESH's own.
- **Edges act in steps.** A wall or a held shape covers a cell or it doesn't, so a parameter that
  moves one changes the result in small jumps.
- **Chaos.** In a world that amplifies tiny differences, slopes over a long time mean little. The
  reruns are still right.

## Other tools

These are better than MESH at what they are for:

- **[FEniCS](https://fenicsproject.org), [FreeFEM](https://freefem.org), [Firedrake](https://www.firedrakeproject.org)**:
  finite elements, real geometry, wide choice of equations. dolfin-adjoint also derives adjoints.
- **[OpenFOAM](https://www.openfoam.com)**: serious fluid dynamics.
- **[Modelica](https://modelica.org)**: systems made of connected components.
- **[Dedalus](https://dedalus-project.org)**, **[FiPy](https://www.ctcms.nist.gov/fipy/)**,
  **[Devito](https://www.devitoproject.org)**: equations written as Python, solved by spectral
  methods, finite volumes and finite differences.
- **[PhiFlow](https://github.com/tum-pbs/PhiFlow)**, **[Taichi](https://www.taichi-lang.org)**:
  differentiable simulation, on GPUs.

What MESH adds is that questions are part of the language. A program says what the world is *and* what
you want to know, and an answer points at the line that caused it.
