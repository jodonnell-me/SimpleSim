# Studies

The study manager at the bottom of the window shows every study as a column. Each column has the study name, a tag for its kind ("3D", "2D plane stress", "2D plane strain" or "2D axisym.") and six cells: **Geometry**, **Material**, **Mesh**, **Fixtures**, **Loads** and **Results**.

## The marks

Each cell has a one-line summary, such as "Steel AISI 1020" or "2 fixtures", and a mark:

- a tick: ready,
- a warning sign: needs attention,
- a circular arrow: needs re-run,
- two arrows: linked, which means shared with another study.

The active study has a green border. An amber mark means the study needs a re-run. A moving stripe means it is running. A red mark means the run failed.

## Work with studies

- Click a column to make that study active.
- Double-click a cell to open its editor. Click the **Results** cell to show the results of that study.
- Right-click a study name to **Rename**, **Duplicate study** or **Delete**. Delete asks first, and the results are lost. You cannot delete the only study.
- Make a new study with **New study** in the toolbar. See [New study](new-study).

## Link and copy

- **Drag a cell** onto the same cell of another study to **link** it. Both studies then share it. A change in one shows in the other.
- **Ctrl+drag** a cell to **copy** it. The studies then go their own way.
- Right-click a linked cell and choose **Unlink**.

While you drag, cells that cannot take the drop turn grey. Hover over one to read why. Only **Material** links between a 2D and a 3D study. A part is shared between studies, never copied.

## Many studies

Scroll the manager left and right. Zoom with `Ctrl` and the mouse wheel, or use the zoom slider. A small zoom shows each study as a compact block with its name and status.

## Re-run

Change something, and the studies that use it show "Needs re-run". Use the **Run** menu to run them all. See [Run](run).

Related: [Compare](compare).
