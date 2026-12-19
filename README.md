# SimpleSim

A simple, fast engineering analysis (FEA) tool for Windows, written in Rust. It aims at the
everyday workflow of SolidWorks Simulation: open a part, pick a material, add fixtures and
loads, run, and see stress, displacement and factor of safety. An AI assistant can connect
through MCP to help set up studies and explain results.

> **Status: version 0.8.0 (milestone M8 of 9).** Usable for linear static studies in 3D and 2D.
> See [docs/STATUS.md](docs/STATUS.md) for where things stand and [docs/ROADMAP.md](docs/ROADMAP.md) for what comes when.

## Get the newest build (Windows)

Double-click **`Update SimpleSim.cmd`** in this folder. It updates the folder and downloads
the newest build into `app\`. Then run `app\SimpleSim\simplesim.exe`.

## Examples and help

The **Start page** opens when SimpleSim starts without a file. It lists your recent projects
and eight example projects: Bracket, Plate with a hole, Shaft in torsion, Pressure tube,
Steel or aluminium, NAFEMS LE10 thick plate, Plate with a hole (flat) and Pressure vessel
(spun). Each example opens
ready to run, as a new copy. Guided tours point at the buttons one at a time. Hover over a
button to see what it does, and press **F1** for its help page. The **help window** (the
question-mark button, or F1) holds offline help pages with a search box.

## AI assistant (optional)

You can connect an AI program, such as Claude Desktop or Claude Code, to the open SimpleSim
window. The AI can read your project and results, and it can ask for changes. It cannot
change anything on its own: every change it asks for waits in the **Agent** tab until you
click Apply or Reject. The connection uses a private local pipe; nothing uses the network.
The **Agent** tab shows the text to copy into the AI program's settings. See
[MCP](docs/MCP.md) for the full list of what the AI may do.

## Documents

| Document | What it covers |
|---|---|
| [VISION](docs/VISION.md) | What SimpleSim is, for whom, and its priorities |
| [ROADMAP](docs/ROADMAP.md) | Milestones M0–M9 to version 1.0 |
| [STATUS](docs/STATUS.md) | What is done, in progress and next |
| [DATA_MODEL](docs/DATA_MODEL.md) | Projects, studies, parts, materials, fixtures, loads, the `.ssim` file |
| [UI](docs/UI.md) | Window layout, toolbar, keys, panels |
| [BENCHMARKS](docs/BENCHMARKS.md) | How accuracy and speed are proven |
| [WORKFLOW](docs/WORKFLOW.md) | How the AI agents build, review and merge |
| [MCP](docs/MCP.md) | The AI assistant's tools |
| [OPEN_QUESTIONS](docs/OPEN_QUESTIONS.md) | Decisions still to make |

## Command line

`simplesim-cli` works on `.ssim` projects without the window (for scripts and tests):

```
simplesim-cli new <file.ssim> [--name <project name>]
simplesim-cli info <file.ssim>
simplesim-cli run <file.ssim> <script.json> [--out <other.ssim>]
simplesim-cli --version | help
```

- `new` creates an empty project. It will not overwrite an existing file.
- `info` prints the project's parts, materials, studies and any problems.
- `run` applies each step of a JSON script in order and saves the result (to `--out` if
  given). If a step fails, nothing is saved. See `crates/simplesim-cli/examples/` for an
  example script.

Exit codes: 0 success, 1 a command or file error, 2 a usage error.

## For developers

```sh
cargo build --workspace
cargo test --workspace
```

Needs Rust (stable, from <https://rustup.rs>). Gmsh is fetched by a script once meshing
lands (M1).

## Licence

GPL-2.0-or-later. See [LICENSE](LICENSE). SimpleSim uses [Gmsh](https://gmsh.info)
(GPL-2.0-or-later) for CAD import and meshing.
