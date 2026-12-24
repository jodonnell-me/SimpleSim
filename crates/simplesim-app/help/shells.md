# Shells

A shell is a thin part calculated as a surface with a thickness.

## From a thin solid

1. Click **Shell** in the toolbar, or right-click a face in the view and choose **Make a shell from this face**.
2. Click the wide faces of the sheet, on **one side only**. SimpleSim measures the thickness below each face.
3. Type another thickness where you want one. Then click OK.

The shell lies half the thickness below the faces you picked, in the middle of the sheet. Walls and ribs on faces you did not pick are left out, and the editor says so.

## From a file with surfaces

**Import part** also reads STEP and IGES files with surfaces. Type their thickness. At the start the surface is the middle of the sheet. In Advanced mode you can say it is the top or the bottom.

## Joints

Where sheets touch or meet at an edge in the drawing, SimpleSim joins them by itself. Each joint is listed in the **Joints** folder of the work tree, where you can switch it off.

## Stress on two sides

Bending pulls one side of a sheet and pushes the other. The plot shows at each place the **higher of both sides**. In Advanced mode, **Side of the sheets** in the Results tab shows the top, the middle or the bottom. The top is the side you picked. For a file with surfaces, it is the side the surface faces.

## Holding and loading

Use **Fixed** and **Force** as on solids, on faces or edges. Bolts and pins go through holes in shells. The stress near such a hole is marked "not reliable".

## Pressure on a curved sheet

The total force is the pressure times the area of the face you picked. A shell lies in the middle of the wall, so for a tube or dome the force is taken on the drawn area. With pressure inside a tube drawn as the middle of its wall, the highest stress shown is too high: about 8 % when the diameter is 10 times the wall, 4 % at 20. Pick the inside face for an exact load.

## Mesh

Shells start at **High quality**. Where a curved sheet is held, the automatic mesh is made finer, so a run takes longer.
