# PDF report

The **Report** button (the PDF icon) in the top row opens the Report window. It makes a PDF file you can send to someone: what you set up, what the mesh is like, what the run found and whether the checks passed.

## Fill in the window

- **Title**, **Author** and **Company** go on the title page, with today's date. They are saved with the project, and you can undo a change.
- **Logo**: choose a PNG or JPEG picture of your company logo. SimpleSim remembers it for every project, so you choose it once. It is not saved in the project file.
- **Results to show as pictures**: tick the plots you want. Von Mises stress, displacement and factor of safety are ticked to start with. Each picture is drawn from the view you have in the 3D view now, so turn the part the way you want it first.
- **Notes**: anything you want printed at the end, such as assumptions or what you decided.

Click **Save as PDF** and pick a file. The report is made in the background, so you can keep working.

## What is in the report

1. A title page.
2. **Set-up**: the part, the material, the fixtures and loads (each with a picture), the study type and the units.
3. **Mesh**: the element type, the number of elements, how good they are, the estimated error if there is one, and a picture.
4. **Results**: the smallest and largest value of every ticked plot, the reaction forces and the pictures.
5. **Solve checks**: each check with Pass or Warning.
6. **Design study**: the table and a graph, if the project has a design study that has been run.
7. **Notes**: your text.

## Good to know

- Run the study first. A study that has not been run, or has changed since its last run, has no results in the report, and the window says so.
- The report does not change your project or its results.
- From a script: `simplesim-cli report file.ssim out.pdf`. The AI connection has a `write_report` tool.
