# How it works

```text
room.mesh
   |  lexer, parser           crates/mesh-core/src/{lexer,parser,ast}.rs
syntax tree
   |  names, types, units     check.rs, units.rs
checked program
   |  lowering                lower.rs
kernels (IR) + a list of steps
   |            \
   |             differentiation            kir.rs
   |                  \
code for each kernel   code for each kernel, backwards
   |                      |
   Cranelift | LLVM | WebAssembly | interpreter
   |
runs  ->  questions            model.rs, exec.rs, solve.rs, ask.rs
```

## Kernels

A rule becomes a *kernel*: a straight list of arithmetic that computes one cell from its
neighbours. `mesh emit ir` shows them. Here is part of the one for the
room; `pass` is 0 at a wall and 1 elsewhere, and `on[...]` is the switch explained below:

```text
kernel advance_warm {
  %0 = warm
  %4 = pass{d:0,lo:false,hi:false}
  %5 = warm[x-1]
  %6 = sub %5, %0
  %7 = mul %4, %6
  ...
  %27 = mul %25, on[+ air * lap(warm)]
  ...
  warm next = %54
}
```

There are no loops or branches in a kernel. The loop over cells belongs to the backend, so it can
be vectorised and shared between threads. Constants are folded and repeated work is done once.
Whatever doesn't change with time (which cells a shape covers, where walls are) is computed once
and kept.

Every term of a rule is multiplied by a hidden parameter that is normally 1. Setting it to 0
switches the term off. That is the whole mechanism behind `why`: no recompiling, and each result
belongs to an exact piece of source text.

## Backends

All backends fill in the same function: `kernel(buffers, neighbours, parameters, sums, start, count)`.

- **Cranelift** compiles in a few milliseconds and runs from memory.
- **LLVM** gets a text module, which `clang` optimises for your processor. Results are cached.
- **WebAssembly**: the compiler, itself WebAssembly, writes a second module with SIMD
  instructions. The page links the two so that they share one memory, and calls go through a
  table. Nothing is sent to a server.
- The **interpreter** walks the list. It exists so that the others have something to agree with.

## Space and time

Fields live at cell centres and vectors on cell faces, so that a flow's divergence is exact in each
cell and pressure doesn't checkerboard. Diffusion uses central differences, with the harmonic mean
of the conductivity on both sides of a face. Carrying uses a second-order upwind scheme with the
van Leer limiter, which makes no new peaks. Walls are masks on faces: they block diffusion,
carrying and flow alike.

A flow is stepped freely and then projected: conjugate gradients, preconditioned by a
multigrid cycle, find the pressure that removes all divergence.

The time step comes from the program. MESH derives a bound for the stable step from the kernels
themselves. If the fastest process is plain diffusion and it would need far more steps than the
result needs, diffusion is solved implicitly. Reactions that can speed themselves up are stepped
twice at different sizes, and the difference sets the step. It is judged against the range that the
field has covered so far. Second-order rules use a leapfrog step,
which doesn't gain or lose energy steadily.

## Answers

**Slopes propose, reruns decide.** Kernels are differentiated in reverse, so one pass backwards
through a run gives the slope of a reading with respect to every parameter, every term and every
cell at once. The backward pass needs the states of the forward run; it keeps some and recomputes
the rest, so memory grows with the logarithm of the number of steps.

Slopes are only true for small changes, so they guide the search and fill the "change per unit"
column, and nothing else. What an answer states has been run:

- `why` switches each term off and runs again. Turning a parameter up or down
  is also a run.
- `find` with one parameter samples its range and closes in on the edge between working and not
  working. With several, it takes sequential quadratic steps inside a trust region, guided by the
  slopes, from where things stand and from the most promising of a spread of other designs.
- `find where` lets several designs compete. One adds cells round by round where the backward pass says
  they would help most. One is grown with the density method of topology optimisation: every cell gets
  a density between 0 and 1, densities are blurred over about a cell, moved along the slopes, and
  pressed towards 0 and 1. It starts from the best plain shape and, on a coarser grid, from an even
  spread. The plain shapes race too. The best then trades its least useful cells for the most useful
  empty ones, or, if there was a goal to meet, hands back whatever it can do without. Every design is
  judged by a run with cells that are either changed or not.
- `fits data` is a least-squares fit from several starts. The error bars come from the curvature of
  the misfit.
- `how sure` runs 64 worlds spread evenly over what your `+-` values make plausible, and uses slopes
  only to say which parameter the doubt comes from.

"Show where it came from" in the Studio draws the slope of the reading with respect to every cell,
at every moment.

If something can't be reached, MESH says so and gives the closest it found.

## Verdicts

Then MESH tries to break the answer ([challenge.rs](../crates/mesh-core/src/challenge.rs)). It runs it
again with half the time step and on cells half the size, and asks whether what was *said* still
holds: the same causes lead, the goal is still met, the moment hasn't moved. A `find` that failed is
searched again more closely. A fit is started from elsewhere. A shape is carried over to the finer
grid, along with its best plain rival.

Every check has a price, counted in arithmetic operations rather than seconds so that the same
question gets the same checks on every computer. Together they may cost up to three times what the
answer did, or a fixed amount if that is more. When smaller cells are beyond that, larger ones are tried
instead. Larger cells can speak for an answer but not against it: a disagreement is reported as
`open`.

## The Studio

TypeScript without a framework: CodeMirror for text, and a WebGL 2 renderer written for this. Flat
worlds are drawn as landscapes: the last quantity in `show` sets the height as well as the colour,
the sun casts real shadows over it, and lines join equal values. In three dimensions, rays pass
through nested shells of equal value. Heights have no scale of their own; "Relief" flattens them. Each
question runs in its own worker, so the page never waits. Links made with Share contain the whole
program in compressed form after the `#`, which browsers don't send to the server.
