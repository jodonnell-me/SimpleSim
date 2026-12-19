# Plots

A plot colours the part by one value. Open **Plot** in the toolbar to show one. Or tick it on the **Results** tab. Step through the ticked plots with the left and right arrow keys.

## Stress

- **Von Mises stress**: one number that sums up the stress at a point. Compare it with the yield strength of the material. It is the default plot.
- **Principal stress P1, P2 and P3**: the largest, middle and smallest stress. P1 is the largest pull. P3 is the largest push.
- **Tresca stress (max shear)**: twice the largest shear stress.
- **Stress in X, Y, Z and shear stress XY, YZ, ZX**: the stress along each axis, 3D only. Positive is a pull, negative a push.

## Displacement

**Displacement** shows how far each point moves, in total. **Displacement in X, Y and Z (UX, UY, UZ)** shows the move along one axis. A point that moves down has a negative UZ.

## Factor of safety

**Factor of safety** is the strength of the material divided by the stress. A value above 1 means the stress is below the limit. A value below 1 means the stress is above the limit. Choose the **Safety criterion** on the tab: max von Mises stress, max shear stress (Tresca), Mohr-Coulomb (brittle) or max normal stress (brittle). The material needs the strength the criterion uses.

## Strain

The **Strain plots** group has equivalent strain, strain in X, Y and Z, shear strains and principal strains. Strain has no unit.

## 2D plots

Round (axisymmetric) studies add hoop, radial and axial stress and strain. Plane stress and plane strain studies add stress and strain in the u and v directions of the 2D shape. See [2D studies](two-d).

## Mesh quality

**Mesh quality** shows the aspect ratio of each element. It uses flat colours. The **Results** tab counts the elements that are worse than 10 to 1. Use it to check the mesh. See [Mesh](mesh).

## Simple mode

Simple mode hides the principal stress plots, the Tresca plot, the stress components, the strain plots and the mesh quality plot. Switch to **Advanced** to see them.

## Good to know

- The unit of each plot is on the colour bar. See [Units](units).
- Click the part to read the exact value at a point.
- [Compare](compare) shows one plot of two studies on one colour scale.
