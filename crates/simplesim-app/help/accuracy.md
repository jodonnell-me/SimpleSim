# How accurate SimpleSim is

SimpleSim gives approximate answers. How close they are depends on the mesh and on your model.

## Draft and high quality

- **Draft** uses simple elements. It is fast. The results are approximate. The **Results** tab says "Draft mesh, approximate" after a draft run.
- **High quality** uses better elements. It is slower. Use it for results you rely on.

Click **Re-run at high quality** on the **Results** tab to switch. See [Mesh](mesh). If the answer changes much with a finer mesh, the first mesh was too coarse.

## The benchmark scoreboard

SimpleSim is tested against known answers: textbook formulas and published benchmark problems. Each reference value has its source. A nightly test run writes the scoreboard to `docs/SCOREBOARD.md` in the SimpleSim project.

- On high quality elements, the answers must be inside a pass band. On the finest mesh the bands are 1 % for displacement and 3 % for stress. With the automatic mesh size, the band is 5 %.
- On the scoreboard of 2026-12-19 (version 0.7.0), all 42 of 42 gated quantities passed their bands.
- Draft elements are measured, but not held to a band. For example, the cantilever tip movement is 0.86 % off with high quality elements at the automatic size. With draft elements it is 32.27 % off. This is why you should check important results at high quality.
- Some quantities are only tracked, not gated. Some reference values are marked "to be checked" against a second source. Read the sources on the scoreboard.

These tests do not prove that your model is right. Your supports, loads and material still decide the answer.

## The solve checks

After a run, the strip at the bottom shows "Checks: all OK" or "Checks: 1 warning". Hover over it to see each check. The checks include:

- **Force balance**: the reactions at the supports must balance the applied loads. See **Reactions** on the **Results** tab.
- **Solver accuracy**: how well the equations were solved.

A part that can move freely stops the run before it solves, with a plain message. See [Supports](supports).

## Good to know

- SimpleSim never hides or changes a result without telling you.
- Results are linear and static. A stress above the yield strength means the answer is no longer valid. See [Plots](plots).
