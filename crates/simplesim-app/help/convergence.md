# Convergence graph

After a run with [adaptive meshing](adaptive), the graph shows how the answer changed from pass to pass. It helps you judge whether you can trust the answer.

## Where it is

In Advanced mode, open the **Results** tab and open the group **Convergence**. **Open in a larger window** gives more room. The PDF report includes the graphs and the table without any setting.

## Read the graph

Pick one value from the list:

- **Max von Mises**
- **Max displacement**
- **Estimated error (%)**, with the target as a dashed line

The horizontal axis is the pass number. You can switch it to the number of elements.

A line that becomes flat means that a finer mesh changes the answer very little. A line that keeps rising at the same rate is a warning: look for a sharp corner or a very small rounding.

## The table

The table lists each pass with its nodes, elements, largest stress, largest movement and estimated errors. A star marks a maximum at a sharp corner, which is not reliable.

## Good to know

Only the result of the last pass is kept. The earlier passes keep their numbers. After you change the model, the graph is hidden until you run again.

See [How accurate SimpleSim is](accuracy).
