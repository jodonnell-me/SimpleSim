# Split lines

A split line divides a face into pieces, so that a load or a fixture can act on a part of a face. The shape of the part does not change.

## Add a split

Right-click **Part** in the work tree and choose **Split a face…**. You can also pick a face in a load or fixture editor and click **Split this face…**. The load or fixture comes back, with what you typed, when you finish or cancel the split. If you start another command before that, it closes and is not saved.

Choose how to split:

- **Plane cut**: a plane square to X, Y or Z, or parallel to a flat face. Works on flat and round faces.
- **Circle on a flat face**: centre and diameter.
- **Line between two points** on a flat face. The line runs on to the edges of the face.
- **Offset from an edge** of a flat face.

The 3D view shows the new lines while you type. Click **OK**.

## 2D studies

Split an **edge** of the 2D shape at a point, given as a distance from one end or as a percentage of its length.

## Loads and fixtures

A load or fixture on a face that you split stays on all its pieces, so nothing changes until you pick one piece. If you change or delete a split, a load that was on only some of the pieces is kept and marked **needs faces**. SimpleSim names it before you confirm.

## Good to know

- Splits are listed in the **Split lines** folder below the part. Right-click one to edit, rename or delete it.
- Importing a changed CAD file removes all splits of that part. The import window lists them first.
- Each change is one undo step.
