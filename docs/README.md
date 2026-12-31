# MESH documentation

**New here?** Open the [Studio](https://harsh11067.github.io/mesh-lang/), press a question, then
read the [guide](guide.md). It takes you from one line of physics to a room that designs its own heater.

## Find what you need

| I want to | Go to |
| --- | --- |
| try it without installing anything | [the Studio](https://harsh11067.github.io/mesh-lang/), and [how it is laid out](studio.md) |
| learn the language | [Guide](guide.md), seven small worlds that build on each other |
| see what it can do | [Worlds](worlds.md), all eighteen with pictures, each one click from running |
| look up a statement, question or unit | [Reference](reference.md) |
| use a law of physics somebody already wrote down | [Physics library](physics.md), each law with its source and its test |
| install it, or use it from an editor or an assistant | [Install and tools](tools.md) |
| understand an answer's verdict | [Reading the verdict](guide.md#reading-the-verdict) |
| know how far to trust a number | [Validation](validation.md), then [Limits](limits.md) |
| see one real question worked through, with the measurements that disagree | [A hot roof in Hyderabad](roof.md) |
| know how the compiler works | [How it works](how-it-works.md) |
| report something wrong | [Issues](https://github.com/harsh11067/mesh-lang/issues) |

## Links

- Studio: <https://harsh11067.github.io/mesh-lang/>
- Source: <https://github.com/harsh11067/mesh-lang>
- Downloads for Linux, macOS and Windows, and the VS Code extension:
  <https://github.com/harsh11067/mesh-lang/releases/latest>
- Example programs: [examples/](../examples). Programs with a known right answer: [validation/](../validation)
- Libraries written in MESH: [materials](../std/materials.mesh), [constants](../std/constants.mesh),
  [physics](../std/physics.mesh)

## The language on one page

```mesh
world Pond                              # a name
space grid 60 x 40 size 3 m x 2 m       # how finely space is cut, and how big it is

field warm [degC] = 12                  # a value in every cell
param sun [K/h]   = 0.5 from 0 to 2     # a number to turn, and how far
let shallow = rect(0, 0, 1 m, 2 m)      # a name for a shape or a formula

warm' = 1e-4 m^2/s * lap(warm)          # how fast it changes: one cause to a line
      + sun * shallow
      - 0.02 per h * (warm - 10 degC)

watch fish [degC] = average warm in circle(2.4 m, 1 m, 0.2 m)
show warm as warmth
run 12 h

why fish                                # and what you want to know
find sun so fish > 12 degC
```

`why`, `why not`, `find`, `find where`, `when`, `budget`, `how sure`, `compare` and `expect` are the
[questions](reference.md#questions).
