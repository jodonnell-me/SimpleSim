# Adaptive meshing

SimpleSim can improve the mesh by itself. It runs the study, finds where the estimated error is large, makes the mesh finer there and runs again.

## Turn it on

Click **Mesh** in the toolbar. Tick **Improve the mesh automatically** and click **OK**. The elements change to **High quality**, because draft elements often give a stress that is too low. Click **Run**. The status line shows the pass number.

Shells must be at **High quality**. With draft shells, SimpleSim refuses.

## What the target means

The target is the **estimated error of the whole model**, 5 % at the start. It is an estimate, not the true error. The error at the highest stress can be larger than the average, so SimpleSim shows it too and warns when it is above the target.

The run also stops at **5 passes** or **300 000 nodes**. In Advanced mode you can change the target and both limits. If a limit stops the run, SimpleSim says so.

## Sharp corners

At a perfectly sharp inside corner the true stress has no limit. The calculated stress rises each time the mesh gets finer and never settles. SimpleSim then warns that the maximum stress and the factor of safety are not reliable, marks the place on the model, stops refining there and leaves that small area out of the target.

## What to do

- Model the rounding (fillet) that the real part has, then import the file again.
- If the corner does not matter, read the stress away from it.
- Displacements are not affected much by a sharp corner.

## Good to know

- An adaptive study does not run again by itself after a change. Click **Run**.
- Every run starts from your own mesh settings.
- A design study has a switch, **Adaptive meshing in each run**.

See [Convergence graph](convergence).
