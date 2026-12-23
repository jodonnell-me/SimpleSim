# Mesh

The mesh cuts the part into many small pieces, called elements. SimpleSim works out the answer on each piece. Small elements give a better answer and take longer.

## Make or change the mesh

Click **Mesh** in the toolbar. The mesh editor opens. SimpleSim also makes the mesh by itself when you click **Run**, so you only need the editor to change the settings.

- **Element**: choose **Draft (fast)** or **High quality**. Draft is the default. It is quick, and the results are approximate. High quality is slower and more accurate. See [How accurate SimpleSim is](accuracy).
- **Overall size**: drag the slider between **Coarse** and **Fine**. The editor shows the element size and a count estimate. Tick **Type a size instead** to type an exact size.
- Click **OK**. Or click **Cancel** to leave without a change.

OK is one undo step. Changing the mesh makes the results out of date, so SimpleSim shows "needs re-run".

## Local sizes

In Advanced mode, the editor also has **Local sizes**. Use **+ Add local size** to make the mesh finer in one place, for example around a hole.

A local size can sit on picked faces or edges. It can also sit in a ball (a circle in 2D) or in a box (a rectangle in 2D). Each one has a **size** and a **growth**. The growth says how fast the elements get larger away from the spot. The 3D view draws the places while the editor is open.

If you have local sizes in Simple mode, the editor says how many are set and that they show in Advanced mode.

## Re-run at high quality

In Advanced mode, open the Mesh editor. Choose **Element**, then **High quality**. Click **OK**, then click **Run**.

In Simple mode, after a draft run, click **Re-run at high quality** in the **Results** tab. It is one undo step.

## Improve the mesh automatically

See [Adaptive meshing](adaptive). For a much finer mesh in one small area only, see [Fine models](fine-models).

## Good to know

- Thin walls need small elements. If SimpleSim makes the mesh coarser than the thin walls need, the **Results** tab says so under **Notes about this run**.
- A finer mesh uses more memory and more time.
- In 2D studies, the elements are triangles. Draft uses 3-node triangles. High quality uses 6-node triangles.

Next step: [Run](run).
