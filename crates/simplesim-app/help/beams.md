# Beams

A beam is a long part calculated as a line with a cross-section.

## Draw beams

1. Click **Beams** in the toolbar.
2. Make a cross-section with **New cross-section…** and type its sizes. The kinds are round bar, round tube, rectangle (also for square bars), square and rectangular tube, I, channel, angle and T.
3. Click in the view to place points on the drawing plane, or type X, Y and Z. Each new point is joined to the one before.
4. Click OK.

A STEP or IGES file with lines can also be imported: each line becomes a beam.

## Leave and delete

If you leave a drawing half done, for example to open another file, SimpleSim asks **Keep the beams you are drawing?** To delete beams, choose **Delete** in their menu in the work tree. SimpleSim refuses, and says why, while a load or a fixture is on them.

## Joints

Beams that share a point are joined stiffly. In Advanced mode a beam end can be a **hinge**, which passes no bending moment. You can also turn a section about its line.

## Holding and loading

- **Fixed** or a prescribed displacement: click beams or their points. A fixed point cannot move or turn. To let it turn, give a displacement of 0 in X, Y and Z.
- **Force**: on beams it is spread evenly along their length (a line load). On points it acts at the point.
- **Torque**: on points.
- **Gravity** works too.

## Results

Beams are drawn with their real cross-section and coloured by stress, movement or factor of safety. In Advanced mode, **Graphs along a beam** shows the forces inside. See [Forces along a beam](beam-graphs).
