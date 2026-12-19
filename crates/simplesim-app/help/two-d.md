# 2D studies

A 2D study works on a flat shape cut from the part. It is quick and gives a clear picture. Use it for a part that is thin, long or round.

## The three kinds

- **Plane stress (thin plate)**: a thin plate. Loads act in its own plane. It has a **Thickness**. The thickness starts as tall as the part.
- **Plane strain (long body)**: a long body with the same shape all along. Forces are per 1 mm of thickness.
- **Axisymmetric (round body)**: a round body that is loaded the same way all around. You pick the axis. Forces are totals around the full circle.

## Make one

- Import the part first.
- Click **New study** and choose a 2D kind. The **2D shape** panel opens in place of the right tabs.
- Under **Take the shape from**, choose **A plane through the part** (X, Y or Z, with a position and **Flip side**) or **A flat face (click it)**.
- For an axisymmetric study, pick the **Axis** yourself: X, Y or Z through the origin, or click a round face or a straight edge.
- A check line says "The 2D shape is ready." or says what is wrong. Click **OK** when it is ready.

The 3D view previews the cut while the panel is open. OK is one undo step. To change the shape later, double-click **2D shape** in the work tree.

## Work in 2D

- The view turns face-on to the shape. You cannot rotate it.
- You pick **edges** instead of faces. Use **Edge group** in place of **Face group**. Alt-click picks the next edge under the pointer.
- **Fixed** and **Roller** go on edges. A force is typed along the two directions in the plane of the shape, or along the edge normal. A pressure is positive into the edge.
- Hinge, Torque, Bearing and Remote load are grey. They say "3D studies only".

## Results

The results are drawn flat, with the same plots, probe and colour bar as in 3D. Extra plots are offered where they apply: hoop, radial and axial stress for round parts, and stress in the u and v directions for plane studies. See [Plots](plots).

- **Spin into 3D** (round parts only) spins the result into 3D.
- **Show thickness** (plane stress only) draws the plate as a slab.

Related: [Studies](studies).
