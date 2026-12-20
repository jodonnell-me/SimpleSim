# Formulas

This page covers loads that change with position, the spinning part, and the cylindrical fixture.

## A formula instead of a number

**Pressure** and **Force per area** take a formula, for example `0.1 + 0.02*z`. That is a pressure that grows with height. A plain number works as before.

Use `x`, `y` and `z` (in mm) and `r` (the distance from the Z axis, in mm). You can use `+ - * / ^`, brackets, `pi`, and the functions `sin`, `cos`, `tan` (angles in radians), `sqrt`, `abs`, `exp`, `ln`, `min` and `max`.

A formula always gives MPa (N/mm²), whatever units the project shows. A mistake shows at once under the box, for example "Unknown name 'q'. Use x, y, z or r." Under the box you also see the smallest and largest value on the picked faces. The faces are coloured by the formula while the editor is open. The colours are only a preview.

In Advanced mode a drop-down lets the formula use the axes of a coordinate system instead of the global axes.

## Force per area

Like a pressure, but you choose the way it pushes: into the face, or along a direction (X, Y and Z). Only the way the direction points matters, not its size.

## Centrifugal load

The whole part spins about an axis. Type the speed in **rpm**. The same speed in rad/s is shown beside it. A negative speed turns the other way.

For the axis, click a **round face** or a **round edge**, or press **X**, **Y** or **Z** for a global axis. The part's density gives the outward force, like gravity. In Advanced mode you can also type an **angular acceleration** (rad/s²) to speed up or slow down. In a 2D study there is no axis to click. An axisymmetric part spins about its symmetry axis at a steady speed. A plane study spins about an axis square to the shape, through a point you type.

## Cylindrical fixture

For a round face, a hole or a pin, in 3D studies. The axis is the axis of the face. For **radial**, **round the axis** and **along the axis**, choose **Free**, **Fixed**, or **Move by** a set amount (mm, or degrees round the axis). At least one direction must not be free. Advanced mode only.

Related: [Loads](loads), [Supports](supports).
