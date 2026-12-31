# MESH

**Describe a physical world. Ask why it behaves that way. Discover how to change it.**

A programming language where simulation, explanation and inverse design are part of the same
program. One language. A real compiler. Questions answered through computation, and every supported
numerical answer is challenged before you rely on it.

**[Open the Studio](https://harsh11067.github.io/mesh-lang/)** (runs in your browser, nothing to install)

![The Studio showing a room, with each cause of the desk's temperature marked on its own source line](docs/images/studio.png)

A world is a short text file. This one is a room with a heater, a cold window and a wall in
the way:

```mesh
world Room
space grid 48 x 36

field warm [degC] = 12

param heater [K/s]   = 6    from 0 to 60
param air    [m^2/s] = 0.02 from 0.005 to 0.04
param window [1/s]   = 1    from 0 to 6
param leak   [1/s]   = 0.03 from 0 to 0.2

let glass = rect(0.96, 0.20, 1.00, 0.55)
wall rect(0.50, 0.00, 0.53, 0.48)

warm' = air * lap(warm)
      + heater * rect(0.05, 0.25, 0.13, 0.50)
      - window * (warm - 4 degC) * glass
      - leak * (warm - 10 degC)

watch desk [degC] = average warm in circle(0.75, 0.25, 0.06)
show warm as warmth
model room
run 40

why desk
find heater so desk > 19 degC
```

`warm'` is how fast `warm` changes. The last two lines are questions, and MESH answers them:

```text
> why desk
Desk at the end is 9.447 degC. What raises it most is "heater * rect(0.05, 0.25, 0.13,
0.50)": without it, it would be 8.042. What lowers it most is "- window * (warm - 4 degC) *
glass": without it, it would be 12.5.

> find heater so desk > 19 degC
Set heater to 46.8 K/s (now 6 K/s).

I tried to break this answer in 2 ways. One came close, so leave some room.
  held    Shorter steps. With steps half as long, desk at the end is 19 degC, so it still
          works, to within a thousandth of the way it had to go.
  close   Smaller cells. On cells half the size, desk at the end is 18.93 degC, just short:
          0.7642% of the way it had to go. heater = 47.15 K/s would meet it there, and still
          does on cells a third of the size.
```

Read that last line again. The answer was 46.8, and the closer look says: nearly. It says by how much, what
would do instead, and that this advice has been tried too.

No language model writes these answers. Every number comes from running the world again:
with a line switched off, with a parameter turned, or with the value that was found.

## It tries to break its own answers

A simulation always gives you a number. Whether the number means anything is usually left to
you. MESH runs the obvious checks itself and shows you what came back:

| Check | What it does |
| --- | --- |
| numerical consistency | computes it again with half the time step |
| spatial refinement | computes it again on cells half the size, or twice the size where that would cost too much |
| sensitivity and other designs | do the same causes still lead? does a design close by, or a plain shape a person would draw, do as well? |
| robustness of the search | looks again between the first tries, or starts from somewhere else |

Which of these apply depends on the question. `compare` and `budget` are plain computations and get no
challenge. Each check ends as `held`, `close`, `mended`, `broke` or `open`. If a search found nothing *and* had nothing
to go by, MESH says "not decided" instead of "no".

This is not a new kind of mathematics. People who simulate for a living do these checks by hand,
when there is time. Here everybody gets them, without asking.

**What it is not:** a proof. Even the full challenge, with its three grids, only shows that the numbers have
settled. No check of this kind can tell whether the physics you wrote down matches reality. For that you need a
measurement, and [it may disagree](docs/roof.md#a-school-where-the-model-disagrees).

It caught us too. Version 0.6 shipped a tsunami example that said a 2.4 m quake is as much as the
harbour can take. The first time MESH checked that answer, it broke it:

```text
> find quake so highest harbour < 1 m
Set quake to 2.416 m (now 3 m).

I tried to break this answer, and it broke.
  held    Shorter steps. With steps half as long, the highest harbour is 0.9881 m, so it
          still works.
  broke   Smaller cells. On cells half the size, the highest harbour is 1.286 m, which
          misses by 118.1% of the way it had to go. quake = 1.878 m would meet it there too.
```

The sea in that example began with a cliff-edged step of water, which no grid can carry, and a
shelf too shallow for its cells. The [example](examples/tsunami.mesh) is repaired now, and its
answers hold or come close. Later a reader found that the [wildfire](examples/wildfire.mesh) broke as well, *and* that
the value MESH suggested instead failed one level finer. The fire burned in jumps from cell to cell. It
burns smoothly now, and MESH checks its own suggestions. `mesh challenge` goes further than the everyday checks, `--trust` skips them.

## What you can ask

| Question | What it tells you |
| --- | --- |
| `why desk` | what each line of the program contributes, and what each parameter would change |
| `why not desk > 19 degC` | what stands in the way, and which parameters could fix it alone |
| `find heater, window so desk > 19 degC` | parameter values that give what you want |
| `find where copper = 1 on 15% minimize hottest` | *where* to put something: a shape no one drew |
| `find k, room so cup fits data` | the values that match your measurements, with error bars |
| `when desk > 19 degC` | the moments at which it becomes true |
| `budget warm` | where a quantity comes from and where it goes |
| `how sure desk` | how much the doubt in your parameters matters |
| `compare insulation = 1, 2, 4 find power minimize used so desk > 19 degC` | how the best design moves |
| `expect desk = 9.45 degC +- 0.1 K` | a check that `mesh test` runs |

## What you can describe

Anything that lives on a grid and changes by a rule you can write down: heat, diffusion,
waves, incompressible flow with buoyancy, reactions, epidemics, fire, shallow water, freezing ground,
light, a quantum particle. A [library of laws](docs/physics.md) saves you from writing the common ones,
each with its source and a test. Worlds have one, two or three dimensions. Units are checked: adding metres
to seconds is an error, and `5 cm` is `0.05 m`.

| | |
| --- | --- |
| ![Warm air in a 3D room](docs/images/radiator.png) | ![A vortex street behind a post](docs/images/vortices.png) |
| **[Radiator](examples/radiator.mesh)**: warm air rises, cold air falls off a window | **[Vortices](examples/vortices.mesh)**: the wake behind a post starts to swing |
| ![A plate on a cold pipe, with the copper that MESH laid out on it](docs/images/heatsink.png) | ![A tsunami around an island](docs/images/tsunami.png) |
| **[Heat sink](examples/heatsink.mesh)**: MESH chose where the copper goes | **[Tsunami](examples/tsunami.mesh)**: a wave slows and grows near the coast |
| ![Wax rising in a lava lamp](docs/images/lamp.png) | ![A front of fire crossing a field towards a village](docs/images/wildfire.png) |
| **[Lava lamp](examples/lamp.mesh)**: warm wax is light, rises, cools and sinks | **[Wildfire](examples/wildfire.mesh)**: where should the firebreak go? |
| ![A cut through a garden in winter, with a water pipe](docs/images/pipe.png) | ![Light waves passing through a glass lens](docs/images/lens.png) |
| **[Frozen pipe](examples/pipe.mesh)**: how deep is deep enough? | **[Lens](examples/lens.mesh)**: light slows down in glass, so it bends |

[All eighteen](docs/worlds.md), with a link that opens each one.

`model room` or `model lamp` in a program tells the Studio what to build around the numbers. **That is a way of
showing them, not part of the physics.** The heat sink, for example, is heat conduction in a flat plate, where copper
makes the plate conduct better. The copper stands out of the plate so that you can see it; no fins are simulated in 3D,
and no air flows past them. [What is computed and what is drawn](docs/studio.md#what-is-physics-and-what-is-drawing)

One of them has a page of its own: [a hot roof in Hyderabad](docs/roof.md). What does a coat of
white paint do for the room below, how sure is that, and what does the model leave out?

## Use it on your computer

Download `mesh` for Linux, macOS or Windows from the
[releases](https://github.com/harsh11067/mesh-lang/releases), or build it. That needs
[Rust](https://rustup.rs) 1.93 or newer.

```text
git clone https://github.com/harsh11067/mesh-lang
cd mesh-lang
cargo install --path crates/mesh-cli

mesh run examples/room.mesh
mesh ask examples/room.mesh "why desk"
mesh repl examples/room.mesh
mesh build examples/room.mesh -o room      # one file that runs this world anywhere
```

`mesh build` copies `mesh` itself and puts your program's text, and the libraries it uses, inside.
The result needs nothing installed. It is compiled to machine code when it starts, by the same
Cranelift backend, which takes a few milliseconds. It is not a small ahead-of-time binary.

Each release lists SHA-256 checksums in `SHA256SUMS`. To check a download, run
`sha256sum -c SHA256SUMS --ignore-missing` next to it. Windows downloads also come as a ZIP.

`mesh` on its own lists everything else: `check`, `test`, `new`, `emit`, `lsp`, and saving to
CSV, PNG, VTK (for ParaView) and JSON.

For Visual Studio Code there is an [extension](editors/vscode) with colours, mistakes as you
type, hover help, renaming, and an "Ask" button above each question. Any other editor that
speaks the Language Server Protocol can run `mesh lsp`.

AI assistants can use MESH as a tool: `mesh mcp` speaks the Model Context Protocol. The assistant
writes the world, MESH does the arithmetic and tries to break the result. The server has no access
to your files. For Claude Code: `claude mcp add mesh -- mesh mcp`.

## Is it a real compiler?

Yes. A program is parsed, checked for meaning and units, and lowered to a small language of
kernels. Those are optimised, differentiated, and compiled to machine code by one of these:

- **Cranelift**, in memory, by default
- **LLVM**, with `--backend llvm` (needs `clang`)
- **WebAssembly**, which is what the Studio runs
- an interpreter, slow and simple, to check the others against

`mesh emit ir room.mesh` prints the kernels. `adjoint`, `clif`, `llvm` and `wasm` print the
later stages. [How it works](docs/how-it-works.md) goes through all of it.

## Can I trust the numbers?

The nineteen programs in [validation/](validation) reproduce exact solutions or published
benchmarks as part of the test suite, among them the lid-driven cavity at Reynolds number 100,
to within 0.002. The slopes behind
the answers are tested against finite differences. Cranelift, LLVM and the interpreter are tested
against each other, and the browser's final watched values against the command line's, to the last bit. The one
exception is LLVM, which calls the maths library of your system. [Validation](docs/validation.md) has the table, and
[Limits](docs/limits.md) says where not to trust it.

## Documentation

**[Start here](docs/README.md)** if you are looking for something in particular.

- [Guide](docs/guide.md): learn the language by building a room
- [Worlds](docs/worlds.md): all the examples, with pictures
- [The Studio](docs/studio.md): what is where, what is physics and what is drawing, and what to do if it stays blank
- [Physics library](docs/physics.md): the laws you can use, with sources and tests
- [Install and tools](docs/tools.md): command line, VS Code, other editors, AI assistants
- [Reference](docs/reference.md): every statement, question, function and unit
- [How it works](docs/how-it-works.md): the compiler, the solvers, and how answers are made
- [A hot roof in Hyderabad](docs/roof.md): one question, worked through to the end
- [Validation](docs/validation.md): what has been checked, and how closely it agrees
- [Limits](docs/limits.md): what it can't do, and what other tools do better

## Working on MESH

```text
cargo build --profile quick -p mesh-cli          # fast to build, nearly as fast to run
cargo test --profile quick -p mesh-cli

rustup target add wasm32-unknown-unknown
cargo build --profile web -p mesh-web --target wasm32-unknown-unknown
cd studio && npm ci && npm run dev               # the Studio at http://localhost:5173
```

| Folder | What is in it |
| --- | --- |
| `crates/mesh-core` | the language: parser, checker, kernels, differentiation, solvers, questions |
| `crates/mesh-cli` | the `mesh` command, Cranelift and LLVM code, the editor and assistant servers |
| `crates/mesh-web` | the same compiler for the browser |
| `studio` | the Studio, in TypeScript without a framework |
| `std` | libraries written in MESH: materials, constants, physics |
| `examples`, `validation` | worlds to play with, and worlds with a known answer |

## Credits

Built by Kumar Harsh for Syntax Summit, with AI assistance (Claude). MIT licence.
