# Parts

A study can have several parts. They are calculated together.

## Add parts

- **Import part** on a CAD file with several solid bodies shows a list. Tick the bodies you want. Each one becomes a part.
- **Import part** again adds the new part beside the parts already in the study.
- The work tree has a **Parts** folder. It ticks which parts the study uses.

## Place a part

A part stands where its CAD file has it. To move or turn it, right-click the part and choose **Move part…**. Type the values, or pick a face of this part and then a face of another part to put them together.

## Look at parts

Right-click a part: **Hide**, **See-through**, **Show only this**, **Show all**. The eye in the work tree also hides. A hidden part is still calculated. The **Exploded view** slider moves parts apart on screen only.

## Materials

The study's material applies to all parts. To give one part its own, right-click it, or drop a material on it. A material direction turns with its part.

## Replace the CAD file

Right-click a part and choose **Replace with a newer STEP file…**. SimpleSim matches old and new bodies and shows the list first. One undo step restores everything.

## Results

**Show results for** limits the colours, the scale and the highest and lowest values to one part. The **Results** tab lists the values of each part. The PDF report does the same. Exported CSV and VTU files say which part each node is on, and keep the parts where they stand.

## What is refused

With several parts or a connector, SimpleSim refuses a **2D study** and **split lines**, with a message. Both work with one part. A **design study** works with any 3D study.

A part that nothing holds stops the run. Add a [joint](joints), a [connector](connectors) or a fixture.
