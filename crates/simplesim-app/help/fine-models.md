# Fine models

A fine model is a small area of a part with a much finer mesh. It gives a better answer at a detail, for example a hole or a corner, without a fine mesh on the whole part. The cut faces of the area move as they moved in the full study.

Fine models work in 3D studies with one part and no connectors.

## Make one

- In the **Results** tab, open **Hot spots** and click **Look closer here**.
- Or select faces of the part, right-click and click **Look closer here**.
- Or right-click the study in the study manager and click **Add fine model**.

SimpleSim suggests a box round the place. Drag the square handles of the box to move its sides. Click **OK**. In Advanced mode you can also type the centre and size, the element size, the quality and the limit of the cut check.

## Run it

Click the Run button beside the fine model in the work tree. When the full study has no current results, it runs first, and SimpleSim says so. If the full study is set to draft quality, a run at high quality is made first, for the fine model only. Your mesh setting and the study's results do not change.

## Loads and fixtures

The part of each load and fixture that is in the area applies by itself, with the same force per area. You change them only in the full study.

## Read the results

Click the fine model in the work tree. The plots, the probe and the colour bar show the fine area. The **cut check** says how much the stress on the cut faces differs between the full study and the fine model. It is a check, not a proof. If it is above the limit, make the area larger.

A change to the full study marks its results and its fine models **Out of date**.

Next step: [Results](results).
