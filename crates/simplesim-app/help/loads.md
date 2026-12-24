# Loads

A load pushes or pulls on the part. Click **Load** in the toolbar and choose a kind.

## Add a load

- Choose the kind.
- Click the faces in the 3D view.
- Type the value. Click **OK**.

Each OK is one undo step. Red arrows in the 3D view show the loads.

## The kinds

- **Force**: a push or pull. Give it **Normal to face**, or give X, Y and Z parts. You can share the value over the faces (**Total**) or give each face the full value (**Per face**).
- **Pressure**: a force spread over the faces. A positive pressure pushes into the face. It can be a formula, see [Formulas](formulas). Shells: see [Shells](shells).
- **Force per area** and **Centrifugal load**: see [Formulas](formulas).
- **Gravity**: the weight of the part. It acts on the whole part. Choose down, up, along X or Y, or opposite to a picked face. The size is a multiple of g. The material needs a density.
- **Torque**: a twist about an axis. The axis comes from a round face, or from X, Y or Z through a point you type. A tick box reverses it.
- **Bearing**: the push of a pin in a hole. You give a force. SimpleSim spreads it over the half of the hole that faces the force.
- **Remote load**: a force and a moment at a point away from the part. The point joins to the faces with a **Rigid** link (the default) or a **Flexible** link. You can add a mass at the point.

Torque, Bearing and Remote load work in 3D studies only. Simple mode hides **Torque**, **Bearing** and **Remote load**. Switch to Advanced mode to see them. A load already in the project always shows, and you can edit it.

## Units

You type values in the units of your project. The label next to each field names the unit. See [Units](units).

## Change or delete a load

Double-click the load in the work tree to edit it. Right-click it to choose **Edit**, **Suppress** or **Delete**. A suppressed load does not act until you choose **Restore**. To use a load in another study, copy the Loads cell in the study manager. See [Studies](studies).

## Check your loads

After a run, the **Reactions** table lists the applied loads next to the support reactions. See [Results](results).

Next step: [Mesh](mesh).
