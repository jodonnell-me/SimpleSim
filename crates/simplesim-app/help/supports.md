# Supports

A support holds the part in place. Without one, the part would float away. SimpleSim stops the run and says which way it can move.

## Add a support

- Click **Fixture** in the toolbar and choose a kind.
- Click the faces to hold. Click a picked face again to remove it.
- **Fixed** and **Prescribed displacement** can also hold the edges of a 3D part. Click edges instead of faces. This holds a part along a line, as in the NAFEMS LE10 example. The other kinds need faces.
- Click **OK**.

One support holds faces or edges, not both. Make a second support for the other. You can also right-click a face and choose to add a fixture there. 

## The kinds

- **Fixed**: the faces cannot move at all. Use it for a part that is welded or bolted solid.
- **Roller**: the faces slide along themselves but cannot move into or away from the part.
- **Hinge**: the faces can turn about their own axis. It works on round faces in 3D studies only.
- **Prescribed displacement**: you set how far the faces move. Tick a direction to give it a value. An unticked direction stays free.
- **Elastic support**: a spring. The faces push back in proportion to how far they move. Give the stiffness per area or in total.
- **Cylindrical fixture**: holds a round face radially, round its axis and along it. See [Formulas](formulas).

Simple mode hides **Hinge**, **Prescribed displacement**, **Elastic support** and **Cylindrical fixture**. Switch to **Advanced** to see them. A support that is already in your project always shows, and you can edit it, in both modes.

## Symbols

Symbols show the supports. The **Symbols** button in the 3D view hides them. To change or remove a support, double-click it in the work tree, or right-click it and choose **Edit**, **Suppress** or **Delete**.

## Parts without enough supports

If the part can still move freely, the run stops. The message says, for example, "The part can slide in X, add a fixture or roller."

You can choose another behaviour for the active study. Open the **Run** menu. Look under **Parts without enough fixtures**. The choices are stop (the default), soft springs, and inertia relief.

## Check the supports

After a run, the **Reactions** table on the **Results** tab must balance the loads. See [Results](results).

Next step: [Loads](loads).
