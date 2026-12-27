# Vision

## What SimpleSim is
A simple, fast, AI-assisted engineering analysis tool for Windows. It feels like
SolidWorks Simulation, so a new user can open a part and get trustworthy stress results in
minutes. It ships with example projects that teach how to use it.

## Who it is for
Engineers and makers with CAD parts (from SolidWorks, SolidCraft or any tool that exports
STEP) who want quick, accurate answers: will it break, how far will it bend, how could the
design be better. The owner first, others later.

## Priorities
1. **Accurate.** Proven against published benchmarks (NAFEMS, textbook answers) on every
   change. See [BENCHMARKS.md](BENCHMARKS.md).
2. **Fast.** At least as fast as FieldCraft at the same accuracy (faster is a plus);
   draft results in seconds.
3. **Simple.** SolidWorks-like layout, plain English, uncluttered. Simple mode by default;
   Advanced mode shows everything.
4. **Usable early.** Each milestone ends in a build the owner can use.

When these conflict, accuracy wins. Accuracy trade-offs always go to the owner.

## Scope of version 1.0
- **Static stress** only, made excellent. Solid elements (Tet4 draft, Tet10 high quality),
  plus **2D**: plane stress, plane strain and axisymmetric (Tri3 draft, Tri6 high quality).
- **Shells and beams** for thin parts and frames, also together with solids (3D).
- Several parts in one 3D study, with joints and connectors (bolts, pins, springs, rigid links);
  one part in a 2D study. Several parts and studies per project.
- Local coordinate systems, adaptive meshing, fine models (submodelling), design studies and a
  PDF report.
- STEP/IGES import; meshing by Gmsh.
- AI assistant (via MCP) that reads the model and **suggests** changes the user applies.
- Windows, portable zip.

Releases 0.9.1 to 0.9.6 added shells and beams, several parts in one study, and the tools in the
point after those (see [ROADMAP](ROADMAP.md)). Later: frequency, buckling, thermal, nonlinear, CFD. No built-in AI chat (owner decision 2026-12-20).

## Technology
- Rust for all our code. Dependencies may be any language.
- Gmsh (C API, loaded at run time) for CAD import and meshing.
- Own egui + wgpu 3D viewer; results export to ParaView (VTU).
- GPL-2.0-or-later.

## Principles
- **Plain English first:** "Displacement in X (UX)", never just "UX".
- **Say what happened and what to do:** "The part can move freely — add a fixture".
- **Never hide or alter results.** Draft results are labelled as approximate.
- **Every change can be undone**, including the AI's.
- **Nothing leaves the PC:** no telemetry, no update checks, no network use.

## Not goals
- No CAD modelling (SimpleSim analyses parts; it doesn't create them).
- No cloud or web version.
- No huge models (target up to ~1M degrees of freedom on a laptop).
