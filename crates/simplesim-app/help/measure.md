# Measure

**Measure** reads sizes off the part: distances, angles, radii, areas, volume and mass. It works on the CAD shape, so it needs no run.

## How to measure

- Click **Measure** in the toolbar. A panel takes the place of the work tree.
- Click faces, edges or corners in the 3D view. Click one again to remove it. You can also click the small **×** next to a pick in the **Picked** list.
- The panel lists every value that fits what you picked, in the units of your project.
- Click **Done** to close the tool. Click **Clear** to un-pick everything.

With nothing picked, the panel shows the whole part: volume, mass (from the material of the part), surface area and centre of mass.

## Studies with several parts

Measure reads one part at a time, where the part stands. The panel names it. With nothing picked, click a face of another part to measure that part. With something picked, click **Clear** first; a message reminds you. You cannot measure from one part to another. The exploded view closes while you measure.

## Copy a value

Click a value to copy it. Or click **Copy all values** to copy the whole list. Then paste it into a spreadsheet or a message.

## What it measures

- **Distance** between two picks, with its X, Y and Z parts.
- **Angle** between two picks.
- **Radius and diameter** of a round face or edge.
- **Area and perimeter** of a face.
- **Volume and mass** of the part.

## How angles are given

- Two flat faces: the angle inside the material, from 0 to 180 degrees. A box has 90 degrees between neighbouring faces. Parallel faces give 0.
- Two straight edges or two axes: the sharper angle, from 0 to 90 degrees.
- A flat face and a straight edge: the angle between the line and the plane, from 0 to 90 degrees. A line along the face gives 0. A line square to the face gives 90.

## Good to know

- Measure also opens from the right-click menu on a face. Choose **Measure**.
- The shortcut box also finds it. Press `S` and type its name. See [Keys and mouse](keys-and-mouse).
- Mass needs a material with a density. See [Material](material).
- The command line gives the same numbers. See `simplesim-cli measure`.

Related: [Section view](section-view).
