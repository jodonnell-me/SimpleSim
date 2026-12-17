# SimpleSim

A simple, fast engineering analysis (FEA) tool for Windows, written in Rust. It aims at the
everyday workflow of SolidWorks Simulation: open a part, pick a material, add fixtures and
loads, run, and see stress, displacement and factor of safety. An AI assistant can connect
through MCP to help set up studies and explain results.

> **Status: planning (M0 starting).** Nothing usable yet. See [docs/STATUS.md](docs/STATUS.md)
> for where things stand and [docs/ROADMAP.md](docs/ROADMAP.md) for what comes when.

## Get the newest build (Windows)

Double-click **`Update SimpleSim.cmd`** in this folder. It updates the folder and downloads
the newest build into `app\`. Then run `app\SimpleSim\simplesim.exe`.

## Documents

| Document | What it covers |
|---|---|
| [VISION](docs/VISION.md) | What SimpleSim is, for whom, and its priorities |
| [ROADMAP](docs/ROADMAP.md) | Milestones M0–M8 to version 1.0 |
| [STATUS](docs/STATUS.md) | What is done, in progress and next |
| [DATA_MODEL](docs/DATA_MODEL.md) | Projects, studies, parts, materials, fixtures, loads, the `.ssim` file |
| [UI](docs/UI.md) | Window layout, toolbar, keys, panels |
| [BENCHMARKS](docs/BENCHMARKS.md) | How accuracy and speed are proven |
| [WORKFLOW](docs/WORKFLOW.md) | How the AI agents build, review and merge |
| [MCP](docs/MCP.md) | The AI assistant's tools |
| [OPEN_QUESTIONS](docs/OPEN_QUESTIONS.md) | Decisions still to make |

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
