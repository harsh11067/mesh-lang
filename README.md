# MESH

A language for describing physical worlds, running them, and asking them questions.

**[Open the Studio](https://harsh11067.github.io/mesh-lang/)** (runs in your browser, nothing to install)

![The Studio showing a room, with each cause of the desk's temperature marked on its own source line](docs/images/studio.png)

A world is a short text file. This one is a room with a heater, a cold window and a wall in
the way:

```mesh
world Room
space grid 48 x 36

field warm [K] = 12

param heater [K/s]   = 6    from 0 to 60
param air    [m^2/s] = 0.02 from 0.005 to 0.04
param window [1/s]   = 1    from 0 to 6
param leak   [1/s]   = 0.03 from 0 to 0.2

let glass = rect(0.96, 0.20, 1.00, 0.55)
wall rect(0.50, 0.00, 0.53, 0.48)

warm' = air * lap(warm)
      + heater * rect(0.05, 0.25, 0.13, 0.50)
      - window * (warm - 4) * glass
      - leak * (warm - 10)

watch desk = average warm in circle(0.75, 0.25, 0.06)
show warm as warmth
run 40

why desk
find heater so desk > 19
```

`warm'` is how fast `warm` changes. The last two lines are questions, and MESH answers them:

```text
> why desk
Desk at the end is 9.447 K. What raises it most is "heater * rect(0.05, 0.25, 0.13, 0.50)":
without it, it would be 8.042. What lowers it most is "- window * (warm - 4) * glass":
without it, it would be 12.5.

> find heater so desk > 19
Set heater to 46.8 K/s (now 6 K/s).
```

No language model writes these answers. Every number comes from running the world again:
with a line switched off, with a parameter turned, or with the value that was found.

## What you can ask

| Question | What it tells you |
| --- | --- |
| `why desk` | what each line of the program contributes, and what each parameter would change |
| `why not desk > 19` | what stands in the way, and which parameters could fix it alone |
| `find heater, window so desk > 19` | parameter values that give what you want |
| `find where copper = 1 on 15% minimize hottest` | *where* to put something: a shape no one drew |
| `find k, room so cup fits data` | the values that match your measurements, with error bars |
| `when desk > 19` | the moments at which it becomes true |
| `budget warm` | where a quantity comes from and where it goes |
| `how sure desk` | how much the doubt in your parameters matters |
| `compare insulation = 1, 2, 4 find power minimize used so desk > 19` | how the best design moves |
| `expect desk = 9.45 +- 0.1` | a check that `mesh test` runs |

## What you can describe

Anything that lives on a grid and changes by a rule you can write down: heat, diffusion,
waves, incompressible flow with buoyancy, reactions, epidemics, fire, shallow water, a
quantum particle. Worlds have one, two or three dimensions. Units are checked: adding metres
to seconds is an error, and `5 cm` is `0.05 m`.

| | |
| --- | --- |
| ![Warm air in a 3D room](docs/images/radiator.png) | ![A vortex street behind a post](docs/images/vortices.png) |
| **[Radiator](examples/radiator.mesh)**: warm air rises, cold air falls off a window | **[Vortices](examples/vortices.mesh)**: the wake behind a post starts to swing |
| ![A copper heat sink that grew into columns](docs/images/heatsink.png) | ![A tsunami around an island](docs/images/tsunami.png) |
| **[Heat sink](examples/heatsink.mesh)**: MESH chose where the copper goes | **[Tsunami](examples/tsunami.mesh)**: a wave slows and grows near the coast |

All fifteen are in [examples/](examples).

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
mesh build examples/room.mesh -o room      # a program that runs on its own
```

`mesh` on its own lists everything else: `check`, `test`, `new`, `emit`, `lsp`, and saving to
CSV, PNG, VTK (for ParaView) and JSON.

For Visual Studio Code there is an [extension](editors/vscode) with colours, mistakes as you
type, hover help, renaming, and an "Ask" button above each question. Any other editor that
speaks the Language Server Protocol can run `mesh lsp`.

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

The eight programs in [validation/](validation) reproduce exact solutions or published
benchmarks as part of the test suite, among them the lid-driven cavity at Reynolds number 100,
to within 0.002. The slopes behind
the answers are tested against finite differences, and the browser, Cranelift, LLVM and the
interpreter are tested against each other. [Validation](docs/validation.md) has the table, and
[Limits](docs/limits.md) says where not to trust it.

## Documentation

- [Guide](docs/guide.md): learn the language by building a room
- [Reference](docs/reference.md): every statement, question, function and unit
- [How it works](docs/how-it-works.md): the compiler, the solvers, and how answers are made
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
| `crates/mesh-cli` | the `mesh` command, Cranelift and LLVM code, the language server |
| `crates/mesh-web` | the same compiler for the browser |
| `studio` | the Studio, in TypeScript without a framework |
| `std` | libraries written in MESH: materials, constants, common physics |

## Credits

Built by Kumar Harsh for Syntax Summit, with AI assistance (Claude). MIT licence.
