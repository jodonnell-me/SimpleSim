# Shells and beams

A **shell** is a thin part calculated as a surface with a thickness. A **beam** is a long part calculated as a line with a cross-section. Both are far quicker than a solid mesh, and both work in 3D studies only.

## A shell from a thin solid

1. Click **Shell** in the toolbar, or right-click a face in the view and choose **Make a shell from this face**.
2. Click the wide faces of the sheet, on **one side only**. SimpleSim measures the thickness below each face.
3. Type another thickness where you want one, then click OK. The view shows the sheet with its thickness.

The shell is made half the thickness below the faces you picked. Walls and ribs on the back that you did not pick are left out, and the editor says so.

## A file with surfaces or lines

**Import part** also reads STEP and IGES files with surfaces and lines. Surfaces become a shell: type its thickness. Lines become beams. The window says what was joined or left out.

In Advanced mode you can say that a surface is the top or the bottom of the sheet instead of its middle.

## Beams

1. Click **Beams** in the toolbar.
2. Make a cross-section with **New cross-section…** and type its sizes.
3. Click in the view to place points on the drawing plane, or type X, Y and Z. Each new point is joined to the one before.
4. Click OK.

Beams that share a point are joined stiffly. In Advanced mode a beam end can be a hinge, and a section can be turned about its line.

## Fixtures and loads

Use **Fixed** (or a prescribed displacement) and **Force** (or a torque) as on solids. Click faces or edges of a sheet, or beams and their points.

## Limits

- Below about 10 times (size against thickness, or length against section height) the run warns. Below about 3 times it stops: use a solid.
- Beams cannot touch a solid part. Beams and shells work together, and shells work with solids.
- See [How accurate SimpleSim is](accuracy).
