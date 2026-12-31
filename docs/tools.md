# Install and tools

## The command line

Download `mesh` from the [latest release](https://github.com/harsh11067/mesh-lang/releases/latest) and
unpack it:

| System | File |
| --- | --- |
| Linux, x86-64 | `mesh-linux-x64.tar.gz` |
| macOS, Apple silicon | `mesh-macos-arm64.tar.gz` |
| Windows, x86-64 | `mesh-windows-x64.zip` |
| Visual Studio Code | `mesh-lang-<version>.vsix` |

To check a download, put `SHA256SUMS` next to it and run `sha256sum -c SHA256SUMS --ignore-missing`.

Or build it, with [Rust](https://rustup.rs) 1.93 or newer:

```text
git clone https://github.com/harsh11067/mesh-lang
cd mesh-lang
cargo install --path crates/mesh-cli
```

Then:

```text
mesh new pond                                       write a first program, pond.mesh
mesh run examples/room.mesh                         run it and answer its questions
mesh ask examples/room.mesh "why desk"              ask something else
mesh ask examples/room.mesh "why desk" --set heater=20
mesh challenge examples/room.mesh "why desk"        do everything to break the answer
mesh repl examples/room.mesh                        keep it open and talk to it
mesh run examples/room.mesh --save room.csv         also .png, .vtk (for ParaView) and .json
mesh test validation/*.mesh                         check every "expect" line
mesh build examples/room.mesh -o room               one file that runs this world anywhere
```

All commands and options: [reference](reference.md#the-command-line).

## Visual Studio Code

Install the `.vsix` from the release (Extensions, "...", *Install from VSIX*). It gives colours, mistakes as
you type, help when you point at a word, completion, renaming, and an "Ask" button above each question.
[Its page](../editors/vscode/README.md) has the settings.

## Other editors

`mesh lsp` speaks the [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) over
standard input and output. Point your editor's client at it for files that end in `.mesh`.

## AI assistants

`mesh mcp` speaks the [Model Context Protocol](https://modelcontextprotocol.io). The assistant writes the
world, MESH does the arithmetic and challenges the result. The server offers three tools (write a world,
run it, ask it), and has no access to your files. For Claude Code:

```text
claude mcp add mesh -- mesh mcp
```

## Exact numbers, everywhere

The same program gives the same final readings, to the last bit, on Linux, Windows and macOS and in the
browser: MESH brings its own `sin`, `exp` and the rest. **One exception:** `--backend llvm` calls the maths
library of your system, and may differ in the last digits. See
[Validation](validation.md#one-result-everywhere).
