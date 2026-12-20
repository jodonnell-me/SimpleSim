# Iso and clip

**Iso / clip** shows only the places where the result is above or below a level. It helps you find where the stress is high. It is a view only. It does not change the project.

## Turn it on

Run the study first. The button is grey until there are results. Then click **Iso / clip** in the row of buttons at the top of the 3D view. A panel opens at the top right.

## The choices

- **At or above the level (≥)**: shows the elements that have a node at or above the level.
- **At or below the level (≤)**: shows the elements that have a node at or below the level.
- **Iso surface at the level**: draws the surface where the value equals the level. It works in 3D studies only. The surface is drawn on the original shape, not the deformed one.
- **Lines at the level**: draws lines where the value equals the level. It works in 2D studies only. The lines are drawn over the flat 2D result, on the original shape, and the colours of the plot stay. If no place has the level, the panel says "No line at this level". The lines are not drawn on the spun view or on the thick view: turn **Spin** or **Show thickness** off to see them.

For **≥** and **≤**, the rest of the part stays as a light, see-through ghost.

## Set the level

- Drag the **Level** slider over the range of the colour bar.
- Or type the level in the box.

On a big result, the view updates when you let go of the slider.

## What stays the same

The colour bar and the probe still read the whole result. They do not follow the cut.

## Turn it off

Click **Turn off** in the panel. The whole part shows again.

## Good to know

- The panel says how many elements are shown, for example "120 of 4000 elements shown".
- The corner view cube hides while the Iso / clip panel is open.
- Use it with the **Hot spots** list on the **Results** tab. See [Results](results).
- To see inside a part, use [Section view](section-view).
