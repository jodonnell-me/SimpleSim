# Results

The **Results** tab and the 3D view show what the run found. The part is coloured by the value of the plot you have chosen. The colour bar in the 3D view gives the values and the unit.

## Read a value

- Click the part to read the value at that point. This is called the probe. Press `Esc` to clear it.
- Click the **Deformed shape** tick box to show how the part bends. The part is drawn larger than real, so you can see it. The tab says how many times larger. Click **True scale** to see it at real size.
- Buttons above the 3D view show the highest and lowest values (**Max/min**), animate the bend (**Animate**) and cut the part (**Section**, **Iso / clip**).

## Change the plot

**Von Mises stress** shows first. Choose other plots with the tick boxes. The ticked plots form a cycle. Step through them with the **left and right arrow keys**, or with the arrow buttons at the top of the tab. See [Plots](plots).

## The colours

Choose **Viridis** or **Rainbow** under **Colours**. SimpleSim remembers your choice.

## The lists below the plots

- **Reactions**: the force that each support carries. The table adds up the reactions and the applied loads and shows the balance error. It should be near zero. Click a row and the faces of that support flash.
- **Hot spots**: the places with the highest values (or the lowest, for a factor of safety). For a plot that can be negative (a stress or strain component, a displacement) choose **Largest values** or **Most negative values** above the list. Click one to pin it and turn to it. **More** shows 5 more, up to 20.
- **Picked points**: click the part, then click **Keep this point**. The table follows the plot. **Copy** puts it on the clipboard for a spreadsheet. **Export CSV…** saves it. **Clear** empties it.
- **Notes about this run**: shows when SimpleSim kept the mesh coarser than thin walls need.

## Export

The **Export** button in the top row saves the results as a VTU file (for ParaView), a CSV file (for a spreadsheet) or a PNG picture of the 3D view. It is grey until there are results.

## Right-click

Right-click a plot, a warning or a hot spot and choose **Ask AI about this**. See [The AI assistant](ai-assistant).
