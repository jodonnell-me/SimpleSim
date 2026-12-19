# Material

The material tells SimpleSim how stiff and how strong the part is. Without a material the study cannot run.

## Choose a material

- Click **Material** in the toolbar. The **Materials** tab opens on the right.
- Search the list. It has three parts: **In this project**, **Starter materials** and **My materials**. Starter materials has the headings Metals, Plastics and 3D printing.
- Click a material to see its values and their sources.
- Click **Assign** to use it in the study.

Assigning a material is one undo step. The project keeps its own copy of the material.

## Make your own

- Use **New material** for a blank one.
- Use **Copy and edit** on any built-in material to start from its values.
- Your materials go in **My materials**. Every project can use them. Edits to your library save at once. They are not part of the undo history.

Type the values in the units of your project. SimpleSim checks them and says in plain words what is wrong, for example when a value is not positive.

## The values

- **Young's modulus** is the stiffness.
- **Poisson's ratio** says how much the part gets thinner when you stretch it.
- **Density** is needed for gravity and for mass.
- **Yield strength** is needed for the factor of safety. A material without it has no factor of safety. See [Plots](plots).

## Orthotropic materials

Wood and layered plastics are not equal in every direction. Choose **New** and then **Orthotropic** to enter the values for each direction. Then use **Set direction…** to say which way the layers run.

## Good to know

- Each study has its own material. Linked studies share it. See [Studies](studies).
- Material changes make results out of date. SimpleSim shows "needs re-run".
