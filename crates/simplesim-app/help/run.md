# Run

**Run** solves the active study. It makes the mesh, builds the equations and solves them.

## Start and stop

- Click **Run**, or press `F5`.
- The strip at the bottom shows the stage, a progress bar, the time left, the number of equations and **Cancel**.
- Click **Stop** in the toolbar, or **Cancel** in the strip, to end a run. The old results stay.

A study needs a part and a material. It also needs enough supports, and a load, to give a useful answer. If something is missing, SimpleSim says what in plain words.

## When the part can move freely

If the part is not held, the run stops before it solves. The message names the direction, for example "The part can slide in X, add a fixture or roller." Add the support that is missing. You can also pick another behaviour for the active study in the **Run** menu, under **Parts without enough fixtures**: **Stop and say what is missing** (the default), **Add soft springs**, or **Balance with inertia (inertia relief)**. After a run that used one of them, the status strip says so.

## The Run menu

The small arrow next to **Run** opens a menu with these items:

- **Run active study** (`F5`).
- **Re-run automatically (runs of 10 s or less)**. When it is on, the active study runs again by itself after you change something, if its last run took 10 seconds or less. It waits 1 second after your last change. You can keep editing. A study that never ran does not start by itself. This is a personal setting. It is not saved in the project.
- **Run all studies that need a re-run**: runs them one after another.
- **Parts without enough fixtures**: see above.

## After the run

- The **Results** tab shows the plots. See [Results](results).
- The strip shows one line of solve checks. It reads "Checks: all OK" or "Checks: 1 warning". Hover over it to see each check. See [How accurate SimpleSim is](accuracy).

## Good to know

- Results are not saved in the project file. Run again after you open a project.
- Only one run goes at a time. Wait for it to finish, or click **Stop**, before you start another.
- The first run uses the draft mesh. Check important results at high quality. See [Mesh](mesh).
