# Import part

**Import part** reads a CAD file into your project. SimpleSim reads STEP files (`.step`, `.stp`) and IGES files (`.iges`, `.igs`).

## How to import

- Click **Import part** in the toolbar.
- Pick the file in the dialog.
- Wait. The status line says "Importing…" while SimpleSim reads the file.

SimpleSim names the part after the file. It also makes a first study, called "Study 1", if the project has none. The part appears in the 3D view and in the work tree.

## What happens next

The project keeps its own copy of the CAD file. It does not need the original file later. Import is one undo step.

You can import more than one part. SimpleSim reads one file at a time. Wait for the first import to finish before you start the next.

## If the file will not open

SimpleSim shows a message that names the file and the reason. Check that the file is a real STEP or IGES file. Check that it holds a solid part and not only lines or surfaces.

## When the CAD file changes

Change the CAD file in your CAD program. Then right-click the **Part** row in the work tree and choose **Replace with a newer STEP file…**. SimpleSim finds the old faces on the new part. It then lists each fixture, load or face group that lost a face. Click **Replace** to accept it, or **Cancel**. Replace is one undo step.

## Tips

- Model in mm if you can. SimpleSim works in mm inside.
- Remove small details that do not carry load. Small holes and fillets make the mesh larger and the run slower.
- Look at the shape in the 3D view before you go on. See [Keys and mouse](keys-and-mouse) to turn the view.

Next step: [Material](material).
