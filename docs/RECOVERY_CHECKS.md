# Autosave and crash recovery: checks you can do

SimpleSim saves a spare copy of your work while you have unsaved changes. If SimpleSim
stops without warning, the next start offers to bring the work back. This page tells you how
to check that this works on your Windows PC. It takes about 15 minutes.

**What is automatic.** The tests that run on GitHub (Windows and Linux) start the program
code, make a change, stop the process with force, start it again and look at the result.
They cover every case in this list, except the real window. This page covers the real
window, on Windows.

## Facts you need

- The spare copy is a file in `%APPDATA%\SimpleSim\recovery`. To open the folder: press
  `Windows key + R`, type `%APPDATA%\SimpleSim\recovery` and press Enter. If the folder does
  not exist yet, no copy was ever written.
- SimpleSim writes the copy every 2 minutes while the project has unsaved changes, and after
  each run. The status bar shows "Autosaved just now" after it writes one.
- SimpleSim never writes the spare copy over your own `.ssim` file. Your file only changes
  when you press Save.
- The copy is removed when you close SimpleSim normally, when you save, and when you answer
  "Discard" to the restore question.

## How to stop SimpleSim by force (a crash)

1. Press `Ctrl + Shift + Esc`. Task Manager opens.
2. Find **SimpleSim** in the list (click "More details" if you see a short list).
3. Click it, then click **End task**.

The window closes at once, with no question. This is the same as a crash.

## Before you start

1. Close SimpleSim.
2. Open `%APPDATA%\SimpleSim\recovery` (see above). Delete all files in it. Leave the
   folder open.
3. Make a copy of one of your own project files, for example `Test bracket.ssim`. Use this
   copy for the checks. Do not use an important file.

## Check 1: a project that was never saved

1. Start SimpleSim. Click **Home**, then **Open** on the example "Plate with a hole (flat)".
   An example counts as unsaved. The title shows a `*`.
2. Wait 2 minutes. Watch the status bar: it shows "Autosaved just now".
3. Look in the recovery folder. **Expect:** one file, named like
   `Plate with a hole _flat_-….ssim`.
4. End SimpleSim with Task Manager (see above).
5. Start SimpleSim again. **Expect:** a question: "SimpleSim closed unexpectedly. Restore your
   work on "Plate with a hole (flat)" from a few minutes ago?" with the buttons
   **Restore**, **Discard** and **Later**.
6. Click **Restore**. **Expect:** the plate is open, the title shows `Untitled*`, and the
   status bar says "Restored … Save it to keep it".
7. Close SimpleSim with the normal close button. SimpleSim asks "Save changes?". Click
   **Don't save**.
8. Look in the recovery folder. **Expect:** it is empty.

## Check 2: a project that you saved

1. Start SimpleSim and open your test copy (`Test bracket.ssim`).
2. Write down the "Date modified" of the file in File Explorer.
3. Click **Material**, then click **Assign** on a different material. The title shows a `*`.
4. Wait 2 minutes, until the status bar shows "Autosaved just now".
5. Look in the recovery folder. **Expect:** one file, named like `Bracket-….ssim`.
6. Look at your test file in File Explorer. **Expect:** the "Date modified" did not change.
   Autosave never writes to your own file.
7. End SimpleSim with Task Manager.
8. Look at your test file again. **Expect:** the same "Date modified".
9. Start SimpleSim. **Expect:** the restore question for "Bracket".
10. Click **Restore**. **Expect:** the project has the different material. Your test file
    on disk still has the old material.
11. Choose **Save** and give it a new name, or close with **Don't save**.

## Check 3: "Discard" removes the copy

1. Do steps 1 to 5 of Check 1 again (or steps 3 to 7 of Check 2).
2. At the restore question, click **Discard**.
3. Look in the recovery folder. **Expect:** it is empty.
4. Close SimpleSim and start it again. **Expect:** no restore question.

## Check 4: "Later" keeps the copy

1. Do steps 1 to 5 of Check 1 again.
2. At the restore question, click **Later**.
3. Close SimpleSim (**Don't save** if it asks). **Expect:** the file is still in the
   recovery folder. Start SimpleSim again: **Expect:** the question comes back.
4. Click **Discard** to clean up.

## Check 5: a normal close removes the copy

1. Start SimpleSim. Open the example "Plate with a hole (flat)".
2. Wait for "Autosaved just now". The recovery folder has one file.
3. Click the normal close button (the X). SimpleSim asks "Save changes?". Click
   **Don't save**.
4. **Expect:** the window closes and the recovery folder is empty.
5. Do the same with your saved test project (Check 2, steps 1 to 5).
   **Expect:** the same result.

## Check 6: a project with no changes leaves no copy

1. Start SimpleSim. Open your test copy. Do not change anything. The title has no `*`.
2. Wait 3 minutes.
3. **Expect:** the recovery folder is empty, and the status bar does not say "Autosaved".
4. End SimpleSim with Task Manager. Start it again. **Expect:** no restore question.

## If something is different

Write down the check number, the step, what you saw and what the title and status bar said.
Send a picture if you can. Do not delete the recovery folder before you tell us: the files in
it help to find the cause.

## For developers: test-only settings

These two environment variables exist for the automatic tests. A normal start does not set
them, and then nothing changes.

| Variable | Effect |
| --- | --- |
| `SIMPLESIM_SETTINGS_DIR` | Use this folder instead of `%APPDATA%\SimpleSim` (Windows) or `~/.config/SimpleSim` (Linux). Recovery copies and "My materials" move with it. |
| `SIMPLESIM_AUTOSAVE_SECONDS` | Autosave interval in seconds, for example `0.5`. A value that is not a number above zero is ignored (2 minutes). |

The tests are in `crates/simplesim-app/tests/recovery_process.rs` (real processes, killed
with `Child::kill`: SIGKILL on Linux, TerminateProcess on Windows) and in
`crates/simplesim-app/src/recovery.rs` and `app.rs` (single-process tests).
