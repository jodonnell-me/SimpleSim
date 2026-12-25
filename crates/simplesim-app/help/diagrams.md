# Diagrams

A diagram is a graph made from the results. Open **Diagram** in the toolbar and choose a kind. A window opens. You need results first, so run the study. If the results are out of date, the window says so.

## Shear and moment between two points

For drawn beams, do not use this: use **Graphs along a beam** in the **Results** tab (Advanced mode). See [Forces along a beam](beam-graphs). This diagram does not work in a study with shells or beams.

Use this for beams and bars. Give a point **A** and a point **B**. SimpleSim cuts the part square to the line from A to B at many places. At each cut, it adds up the forces on the cut face. The graphs show:

- the shear force,
- the bending moment,
- the axial force,
- the torque,

all along the line from A to B.

## Graph along a path

Use this to see one result along a line. Pick the **Result**, for example von Mises stress or displacement. Then choose the path:

- **Straight line A to B**: SimpleSim reads the result at points along the line.
- **Chain of edges**: type the edge numbers in the **Edge numbers** box. The window lists the numbers of the edges of the shape. Choose edges that join end to end.

## Set points A and B

- Type the X, Y and Z of each point. The values use the units of your project.
- Or click **Pick on part**, and then click the part in the 3D view.

Click **Draw graph** to see the graph.

## 2D studies

In a 2D study, A and B are given in 3D view coordinates. SimpleSim takes them onto the plane of the 2D shape. In a plane strain study, forces are per mm of thickness.

## Save the data

Click **Export CSV…** to save the numbers in a file for a spreadsheet. The button is grey until you have drawn a graph.

## Good to know

- A diagram is a view of the results. It does not change the project.
- A diagram reads the latest results. Run again after a change, and draw the graph again.

Related: [Results](results), [Measure](measure).
