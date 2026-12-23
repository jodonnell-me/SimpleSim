# Fine models

A fine model is a small area of a part with a much finer mesh, for a better answer at a hole or corner. Its cut faces move as they moved in the full study. It works in 3D studies with one part and no connectors.

## Make and run one

Click **Look closer here** under **Hot spots** or in the right-click menu of a face, or **Add fine model** in a study's menu. Drag the sides of the suggested box and click **OK**. Then click Run beside the fine model in the work tree. The full study runs first when needed. A draft full study is run at high quality for the fine model only. Loads and fixtures in the area apply by themselves.

## Read the results

The fine area shows in colour and the rest of the part in see-through grey. **Full part** shows the run of the full study that moved the cut faces. For a draft study this is not the study's result. Click **Results** in the work tree to go back to the study.

The **table** compares highest stress, lowest factor of safety and largest displacement in the area. Its full-run stress can be a little above the colours, as it is read at the fine mesh's points. **Side by side** shows both with one colour scale. Press **Esc** to leave.

## The cut check

It compares the stress on the cut faces of both runs. If it fails, those faces turn magenta: the cut is too close to a detail, or the full study's mesh is too coarse there. **Make the area larger** moves each failing side out by half the box's length, not past the part. Click **OK** and run again.

A failed check **tells you** not to trust the fine model yet. A passed check is **no proof**: if the full study's mesh is too coarse, both can agree and be wrong. In 452 test runs it missed 3 of 128 bad results and flagged 93 of 324 good ones.

A change to the full study marks its fine models **Out of date** and hides their results.

Next step: [Results](results).
