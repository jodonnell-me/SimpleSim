# Supports

A support holds the part in place. Without a support, the part would float away. SimpleSim stops the run and tells you in plain words which way the part can move.

## Add a support

- Click **Fixture** in the toolbar and choose a kind.
- Click the faces to hold. Click a picked face again to remove it.
- Click **OK**.

You can also right-click a face and choose to add a fixture there. Each OK is one undo step.

## The kinds

- **Fixed**: the faces cannot move at all. Use it for a part that is welded or bolted solid.
- **Roller**: the faces slide along themselves but cannot move into or away from the part.
- **Hinge**: the faces can turn about their own axis. It works on round faces in 3D studies only.
- **Prescribed displacement**: you set how far the faces move. Tick a direction to give it a value. An unticked direction stays free.
- **Elastic support**: a spring. The faces push back in proportion to how far they move. Give the stiffness per area or in total.

Simple mode hides **Hinge**, **Prescribed displacement** and **Elastic support**. Switch to **Advanced** to see them. A support that is already in your project always shows, and you can edit it, in both modes.

## Symbols

Symbols on the faces show the supports. The **Symbols** button in the 3D view hides them. It does not change the project. To change or remove a support, double-click it in the work tree, or right-click it and choose **Edit**, **Suppress** or **Delete**.

## Parts without enough supports

If the part can still move freely, the run stops. The message says, for example, "The part can slide in X, add a fixture or roller."

You can choose another behaviour for the active study. Open the **Run** menu. Look under **Parts without enough fixtures**. The choices are stop (the default), soft springs, and inertia relief. After a run that used one of them, the status strip says so.

## Check the supports

After a run, read the **Reactions** table on the **Results** tab. The reaction forces must balance the loads. See [Results](results).

Next step: [Loads](loads).
