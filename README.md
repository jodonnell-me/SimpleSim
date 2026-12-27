# SimpleSim

SimpleSim checks how a part, or several parts together, behaves under load. Open a part from a CAD file. Choose a
material. Hold the part with fixtures, and add loads. Press Run. Then read the stress, the
movement and the factor of safety. SimpleSim runs on Windows, on your own computer. SimpleSim
itself does not use the internet. Only the update file does, and only when you run it. Thin
parts can be calculated as shells, and frames as beams, which is much quicker than a solid.

> **Version 0.9.6 (test release).** Please try it and tell us what goes wrong. See
> [RELEASE-NOTES.md](RELEASE-NOTES.md) for what is new and what is not in it yet.

![The Start page with ready-to-run examples](https://github.com/jodonnell-me/SimpleSim/raw/main/docs/screenshots/0.9.6-start-page.png)

![A stress result on a thick plate, with a colour bar](https://github.com/jodonnell-me/SimpleSim/raw/main/docs/screenshots/m8-stress-y-le10.png)

## Download

1. Open the [Releases page](https://github.com/jodonnell-me/SimpleSim/releases).
2. Under **Latest build**, download `SimpleSim-windows-x64.zip`. There is no other release
   before version 1.0.
3. Unzip it to a place you can write to, for example `C:\Users\Sam\Documents`. This makes
   a folder named `SimpleSim`. Do not run SimpleSim from inside the zip file.
4. Open the `SimpleSim` folder. Double-click `simplesim.exe`.

If Windows asks about an unknown program, choose **More info**, then **Run anyway**.

## First steps

1. Start SimpleSim. The **Start page** opens. It lists your recent projects and the examples.
2. Click **Open** under an example, for example **Bracket**. The example opens as a new copy.
   Your example file does not change.
3. Press **Run** (or press F5). A bar shows the progress. Press **Cancel** to stop.
4. Read the result. The colours show the stress, and the colour bar gives the values. The
   status line says **Checks: all OK** when the checks pass. The **Results** tab on the right
   has the values and the factor of safety.

Hover over any button to see what it does. Press **F1** to open the help page for that
button. The **?** button opens the help window, with a search box.

## How accurate

SimpleSim is checked against known answers. The answers come from textbooks and published
benchmark tests. Each check names its source. The [accuracy scoreboard](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/SCOREBOARD.md)
shows every check. On the nightly run of 2026-12-27, 61 of 61 checks that must pass do pass. Some
sources are still marked "to be checked". See [BENCHMARKS](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/BENCHMARKS.md) for how the checks work.

## The AI assistant (optional)

You can connect an AI program to the open SimpleSim window. Examples are Claude Desktop and
Claude Code.

- The AI can read your project and your results.
- The AI can suggest changes. Each suggestion waits in the **Agent** tab.
- Click **Apply** to use a suggestion, or **Reject** to drop it.
- The AI cannot change anything on its own.
- The Agent tab shows the text to copy into your AI program's settings.

The connection uses a private pipe on your own computer. Nothing uses the network. See
[MCP](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/MCP.md) for the full list of what the AI may do.

## Updating

Use the update file that is in the unzipped folder:

1. Close SimpleSim.
2. Double-click **Update SimpleSim.cmd**.
3. Type **2** for the latest build. Option **1**, the newest release, does not work before
   version 1.0, because there is no release yet. The script asks each time.
4. Type **y** to replace the program files.
5. Start `simplesim.exe` again.

The update replaces the program files, the **examples** folder and the **gmsh** folder.
Keep your own projects somewhere else, for example in your Documents folder.

Only the update file connects to the internet, and only when you double-click it.
SimpleSim itself never checks for updates.

## Where settings live

Your settings, your own materials and the recovery copies are in your user folder:
`%APPDATA%\SimpleSim`. To open it, type `%APPDATA%\SimpleSim` in the address bar of File
Explorer.

Your projects are the `.ssim` files you save. They are where you choose to save them.

While a project has unsaved changes, SimpleSim saves a recovery copy every 2 minutes. If
SimpleSim stops by accident, it offers to restore that copy the next time you start it.

Because your settings are not in the program folder, you can delete the program folder and
keep your settings.

## Licence

SimpleSim is free software under the GNU General Public License, version 2 or later
(GPL-2.0-or-later). See [LICENSE](LICENSE). Its source code is on
[GitHub](https://github.com/jodonnell-me/SimpleSim).

SimpleSim uses [Gmsh](https://gmsh.info) (GPL-2.0-or-later) to read CAD files and to make
meshes. The zip holds the Gmsh library, its licence and its source code.

The zip also holds `THIRD-PARTY-LICENSES.txt`, the licences of the other libraries that
SimpleSim uses.

## For developers

```sh
cargo build --workspace
cargo test --workspace
```

Needs Rust (stable, from <https://rustup.rs>). Once, run `scripts/fetch-gmsh.ps1` (Windows)
or `sh scripts/fetch-gmsh.sh` (Linux or macOS). The script puts the Gmsh library in
`third_party/gmsh`.

### Documents

| Document | What it covers |
|---|---|
| [VISION](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/VISION.md) | What SimpleSim is, for whom, and its priorities |
| [ROADMAP](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/ROADMAP.md) | Milestones M0–M9 to version 1.0, and the plan after 0.9.6 |
| [STATUS](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/STATUS.md) | What is done, in progress and next |
| [DATA_MODEL](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/DATA_MODEL.md) | Projects, studies, parts, materials, fixtures, loads, the `.ssim` file |
| [UI](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/UI.md) | Window layout, toolbar, keys, panels |
| [BENCHMARKS](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/BENCHMARKS.md) | How accuracy and speed are proven |
| [SCOREBOARD](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/SCOREBOARD.md) | The latest accuracy and speed results |
| [WORKFLOW](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/WORKFLOW.md) | How the AI agents build, review and merge |
| [MCP](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/MCP.md) | The AI assistant's tools |
| [OPEN_QUESTIONS](https://github.com/jodonnell-me/SimpleSim/blob/main/docs/OPEN_QUESTIONS.md) | Decisions still to make |
| [CHANGELOG](CHANGELOG.md) | Every change, version by version |

### Command line

`simplesim-cli` works on `.ssim` projects without the window (for scripts and tests):

```
simplesim-cli new <file.ssim> [--name <project name>]
simplesim-cli info <file.ssim> [--json yes]
simplesim-cli run <file.ssim> <script.json> [--out <other.ssim>]
simplesim-cli solve <file.ssim> [--study <study name>]
simplesim-cli report <file.ssim> <out.pdf> [--study <study name>]
simplesim-cli --version | help
```

- `new` creates an empty project. It will not overwrite an existing file.
- `info` prints the project's parts, materials, studies and any problems.
- `run` applies each step of a JSON script in order and saves the result (to `--out` if
  given). If a step fails, nothing is saved. See `crates/simplesim-cli/examples/` for an
  example script.
- `solve` runs a study and prints the results. `report` runs it and writes a PDF report.

There are more commands: `bodies`, `import`, `reimport`, `design`, `fine`, `results`,
`section`, `export`, `measure`, `examples`, `gmsh` and `mcp`. `simplesim-cli help` shows all of
them with their options.

Exit codes: 0 success, 1 a command or file error, 2 a usage error.
