# How accurate SimpleSim is

SimpleSim gives approximate answers. How close they are depends on the mesh and on your model.

## Draft and high quality

- **Draft** uses simple elements. It is fast but approximate. In Simple mode, the **Results** tab says "Draft mesh – approximate" after a draft run.
- **High quality** uses better elements. It is slower. Use it for results you rely on.

To switch, open the **Mesh** editor and choose **Element**, then **High quality**. In Simple mode, the **Results** tab also has a **Re-run at high quality** button. See [Mesh](mesh). If the answer changes much with a finer mesh, the first mesh was too coarse.

## The benchmark scoreboard

SimpleSim is tested against textbook formulas and published benchmark problems. A nightly run writes the scoreboard. It is the file `docs/SCOREBOARD.md` in the SimpleSim project.

- On high quality elements, the answers must stay inside a pass band.
- On the finest mesh, the bands are 1 % for displacement and 3 % for stress.
- With the automatic mesh size, the band is 5 %.
- On the scoreboard of 2026-12-19 (version 0.7.0), all 42 of 42 gated quantities passed their bands.
- Draft elements are measured, but not held to a band. At the automatic size, the cantilever tip movement is 0.86 % off with high quality elements and 32.27 % off with draft elements. So check important results at high quality.
- Some quantities are only tracked, not gated. Some sources are marked "to be checked". Read them on the scoreboard.

These tests do not prove that your model is right. Your supports, loads and material still decide the answer.

## The solve checks

After a run, the strip at the bottom shows "Checks: all OK" or "Checks: 1 warning". Hover over it to see each check. The checks include:

- **Force balance**: the reactions at the supports must balance the applied loads. See **Reactions** on the **Results** tab.
- **Moment balance**: the same for turning (not in axisymmetric studies).
- **Solver accuracy**: how well the equations were solved.

A part that can move freely stops the run before it solves, with a plain message. See [Supports](supports).

## Good to know

- SimpleSim never hides or changes a result without telling you.
- Results are linear and static. A stress above the yield strength means the answer is no longer valid. See [Plots](plots).
