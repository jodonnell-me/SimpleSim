# Section view

**Section** cuts the part with a flat plane, so you can see inside. It is a view only. It does not change the project.

## Turn it on

Click **Section** in the row of buttons at the top of the 3D view. A small panel opens at the top right of the view. You can also press `S`, type "Section view" and press Enter.

## The panel

- **Cut across**: choose **X**, **Y** or **Z**. The plane starts in the middle of the part and faces the camera.
- **Position along**: drag the slider, or click the number and type an exact position in mm. The slider covers the extent of the part along the axis.
- **Flip**: keeps the other side of the part.
- **Turn off**: closes the cut and the panel.

## Without results

A part without results is cut by the display. The cut face has a flat blue-grey colour. In the **Wireframe** style the part stays see-through, and the cut face is still drawn.

## With results

The finite element mesh is cut. The cut face shows the colours of the plot. Click the cut face to read the value at the exact point you clicked. Moving the slider only redraws the cut face, so it stays smooth on big models.

In the **Mesh** style, the cut face also shows the mesh lines, where the plane cuts the elements.

A **Max/min** pin or a **Hot spots** pin is hidden while the section cuts away its point. It comes back when you turn the section off. The Results tab still lists the value.

## Picking while the cut is on

You cannot pick the far wall of the part through the cut face. You cannot pick faces that you see from behind.

## Good to know

- Only one plane is on at a time.
- The settings last until you close SimpleSim. They are not saved in the project.
- The corner view cube hides while the Section panel is open.

Related: [Iso and clip](iso-clip).
