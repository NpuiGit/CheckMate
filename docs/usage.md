# User guide

**English** | [Français](usage.fr.md)

This guide describes CheckMate as of the latest version. Changes in each version are in
[CHANGELOG.md](../CHANGELOG.md). Screenshots show the French interface.

![Main window: browser on the left, A / B split viewer in the center, tools on the right, review notes](images/compare-split.png)

From left to right: the project **browser**, the **viewer** (A / B, comparison mode, timeline and playback at
the bottom), the **tool** bar (annotations, color correction, color picker, zebras, info, export) and the
**review notes** of the displayed version. Screenshots in this guide are taken on a demo project.

**Side panels**: the browser and the review notes are separated from the viewer by a bar with a grip. Drag it to
resize the panel; **double-click** it to fold the panel (the bar stays at the window edge) and double-click again
to unfold it at the same width. Dragged past the panel's minimum width, the bar snaps the panel closed. The
**View** menu shows which panels are open; checking one reopens it at its last width.

**A and B face to face**: A's settings are on the left of the header, B's on the right, the comparison modes in the
middle. Click the current mode again (split, difference, overlay: small triangle), or right-click any of them, for its settings. The last button
of the row is the **alignment of B**, the same in every mode: **Align starts** (unchecked: A and B are aligned by frame
number; checked: B's first frame is on A's, which CheckMate does by itself with a video or a still image) and an offset
in frames, then shown in blue on the button. A click outside, or Escape, closes these windows.

**Full screen and channels** (RGB, R, G, B, A, checker): right of the picture, full screen above the annotation tools
and the channels above the color correction. With the tools hidden, they are in the **View** menu.

**?** next to a setting: hover or click it to read what the setting does.

**Language**: on first install, the interface follows the system language (French if Windows is in French,
English otherwise). Change it in **Settings > General > Language**; installs from before this choice keep French.

## Features

<img src="images/browser.png" width="320" align="right" alt="Browser: shots, departments, versions and status badges">

- Browser: menu of the **project** and menu of its **sub-folder** (shots, assets…), shot filter ("20" → 0020, 0120), department filter (funnel: click = on / off, right-click = choose), status badges (green OK, orange missing frames or range different from the previous version, red unreadable), folders outside the naming convention.
- Switching project or sub-folder keeps A and B displayed, to compare a shot and an asset for example. Each project comes back to its last sub-folder, expanded rows and filter. A project whose server doesn't answer stays in the list, greyed.
- **Free sub-folder** (deliveries: OUT, IN…): each folder, usually a date, shows its real sub-folders and all their media. The latest are at the top; a chain of folders that only hold one other folder is shown on one row. A date is only read when expanded: its number of media then appears, and the text filter also searches its folders and media. The funnel filters by format (EXR, other images, MOV, MP4, other videos). The version menus of A and B list the media of the same date.
- **Bookmarks**: the star shown when hovering a shot, an asset, a department or a version (or the right-click menu) adds it to the Bookmarks section, above the tree, shared by the whole project. Click: show it in the tree; double-click: play it in A. A department always plays its latest version (labo: the default plate). The section folds, and disappears when empty.
- **Bookmarks on dropped media**: a file or a folder of images dropped in the viewer, from outside the project, appears by itself under the bookmarks, marked "dropped", as long as it is in A or B; its star keeps it. Dropping a media on the browser bookmarks it directly, without changing A nor B. It is then marked "external", with its path on hover: double-click plays it in A, Ctrl+double-click in B. Only the path is kept, in the project shown: the file isn't copied, and a media moved or deleted is greyed. A media that is in one of the project's sub-folders gets a normal bookmark.
- Double-click: play in A. **Ctrl+double-click**: play in B. Right-click: play in A / B, open folder, copy path.
- **Open with CheckMate** (Explorer right-click, on a media file or a folder, or inside a folder): a media file or a folder of images opens in A, as if dropped on the window. Two media files selected together open as A and B. On a media file, **Open as A in CheckMate** replaces A and keeps B, **Open as B in CheckMate** compares it with A (as a drop on the A or B frame). If CheckMate is already open, the file opens in that window, brought to the front (another install or a dev build has its own window; launching CheckMate without a file still opens a new window). The same works from a command line: `CheckMate.exe [--a | --b] <path> [<second path>]` (two paths: A and B). On Windows 11 the entry is under **Show more options**. Turned on or off by the installer or in Settings > General > **Explorer**.
- **.mov / .mp4 with CheckMate** (Windows, off by default): Settings > General > **Explorer** > **Offer CheckMate to open .mov and .mp4 files** adds CheckMate to "Open with" and to Windows' default apps; **Open Windows' default apps…** then lets you choose it (Windows asks you to confirm, an app can't make itself the default). A double-click on a .mov / .mp4 then opens it in CheckMate. Unchecking it, or uninstalling, gives the files back to Windows' own choice.
- Roto loaded in A: the plate (lab) is put in B as an overlay; paint: plate in B as a split.
- A/B comparison: A, B, side by side, split (rotatable line: drag the line, the yellow handle rotates it, Shift = 15° steps), difference (gain), overlay (colored matte, + outline, outline only, cutout, alpha only, blend; choice of R G B A channels).
- **Right-click in the viewer**: fit to window, zoom 100 % / 200 %, then, for the media under the mouse, add it to the bookmarks or remove it, open its folder, copy its path. In difference and overlay, the menu lists A and B. Dragging with the right button still pans the image.

<br clear="right">

![Roto loaded in A, plate put in B automatically: colored matte + outline overlay](images/roto-overlay.png)

- Missing / empty frames: in red in the timeline and on screen; missing ranges listed in the banner. A movie that ends well before its announced length because it is damaged or incomplete is reported there too. An image whose file can't be read (server out of reach) is read again after 2 seconds, then less and less often (every 30 seconds at most), without holding up playback.
- AOVs of multi-layer EXRs (data AOVs switch to Raw automatically).
- ContactSheet (AOV menu): every AOV side by side at the image size; each thumbnail keeps the image ratio, the grid
  is centered and the unused space stays black.
- Header menus (version, AOV, input, view) with a single choice show it as plain text, without ▼: an EXR with only
  RGBA, a shot with one version. The menu comes back as soon as there is a second choice.
- **Settings > Slot A-B** chooses which header menus A and B show: click a menu in the list to show or
  hide it (sequence, AOV, Pxl, input, view; the version menu always stays); the A and B headers change at once.
  **Show all** brings everything back. Handy for reviewers who only check QuickTimes. A hidden menu stays on
  automatic: the detected value applies (colorspace from the metadata, the file's pixel ratio, default view) and a
  value set by hand is dropped.
- Cryptomatte: the layers found in the EXR (`CryptoObject`, `CryptoMaterial`, `CryptoAsset`…) appear in the AOV
  menu after RGBA, marked `◆ CryptoObject`, and show the IDs in false colors (one color per ID, mixed by coverage),
  without color conversion; the ContactSheet has a tile for each. The raw layers making them up (`CryptoObject00`…)
  are hidden, in the menu and the ContactSheet; Settings > Slot A-B > Cryptomatte lists them again.
  On these views the color picker (`P`) gives the names of the objects under the pointer and their coverage.
- Views: ACES 2.0 (default), **ACES 1.0 - SDR Video** (same look as Nuke with the ACES 1.3 config), **sRGB** (sRGB display: sRGB curve applied directly to linear values, like nuke-default's sRGB view), Un-tone-mapped, Video, Raw. To compare with Nuke, pick the same Input and the same view on both sides.
- Color picker (P): floating-point source value + displayed value. It shares its toolbar button with the scopes: right-click (or hold the click) to choose **Colour picker** or **Scopes**, which turns the chosen one on without turning the other off; a click then toggles the function shown. The button shows the color picker at each launch, and again when P turns it on.
- Scopes (same button as the color picker, right-click to choose them): window with RGB parade, waveform, vectorscope and histogram (1, 2 or 4 panels, type chosen in each panel's menu, remembered). Displayed values (after view and color correction), 0-1023 scale, image A (B in B mode), recomputed for each new image on the graphics card (playback isn't slowed down). On a PQ display the scale is in nits, on an HLG display the 75 % reference white is marked, and the vectorscope uses BT.2020 coefficients on Rec.2020 / Rec.2100 displays. The share of the image outside the display range (HDR without tone mapping, out-of-gamut colors), clipped in the plots, is shown above them.
- Cryptomatte outliner (button below the info button (i), active when A or B has Cryptomatte layers): window listing the
  object / material names of the file's manifest as a collapsible hierarchy (paths split on `/` and `|`), with the
  color of each in the false-color view, sorted by name. Click a group's arrow (or double-click it) to fold it,
  Shift + click on the arrow to fold or unfold all its sub-groups too; above 300 names, groups start folded. **F**
  with the pointer over the window unfolds the groups holding the selected objects and scrolls to the first one
  (elsewhere, F still fits the image to the viewer). Clicking a group selects everything under
  it. The filter keeps the names containing all the typed words (case-insensitive) and the groups leading to them.
  The window lists A (B in B mode) by default; with A and B loaded, its **A** and **B** buttons ( one at a time, as
  the export source; hidden with one image) pick the image listed, next to the layer menu. When the viewer shows a Cryptomatte view, the window's layer menu and the AOV
  menu are linked (changing one changes the other); otherwise the window's menu picks the layer whose selection
  shows on the displayed layer. Hovering a row highlights its objects in the viewer. With the color picker on, the
  rows under the pointer are outlined with their coverage. Names come from the first frame's manifest.
- Cryptomatte selection: with the color picker on, click an object to select it, Ctrl / Shift + click to add or
  remove one, click the background to deselect all. In the outliner, click a row to select it, Ctrl + click to add
  or remove it, Shift + click to select the range from the last clicked row (Ctrl + Shift: add the range). The
  outliner's bar shows the count and the display: **Highlight** (the rest dimmed), **Isolate** (the rest
  transparent black) or **Matte** (white, alpha = coverage). The selection shows on the Cryptomatte view, or, while
  the outliner is open, on the layer displayed (the beauty or another AOV of the same file); the color picker then
  names the objects there too. It is decoded into every frame (in the
  background, the previous image stays shown meanwhile), applies to A and B when they show the same layer, and in
  Isolate or Matte the view serves as the roto matte of the A / B overlay. **Copy the names** copies the selected names
  (comma-separated, like Nuke's matte list); **Deselect** clears the selection.
- Zebras (button below the color picker / scopes): show where the image has lost information relative to its input color space, i.e. components clipped at its bounds (file values, before conversion): 0 and 1 for a video space (sRGB, Rec.709…) and for any 8-bit or video file; black (the code of linear 0) to 1 for a camera log; 0.0729 to 1.468 for ACEScct; 0 to the half-float maximum (65504) for a linear EXR (ACEScg, ACES2065-1…). Highlights get white stripes, blacks cyan stripes slanted the other way. The color correction doesn't change them. Right-click the button: "Clipped highlights" and "Clipped blacks" boxes (both on by default), and solid fuchsia (highlights) and cyan (blacks) instead of stripes. No effect in difference mode.
- Crop mask (button below the zebras, M): previews the shot reframed to another format. The image outside the largest frame of the chosen ratio is covered by the mask, a thin line marks the frame and its ratio shows in its bottom-right corner, followed by the frame zoom in amber when it is above 100 % ("4:5 ×1.5"). Right-click the button: ratio (16:9, 9:16, 1:1, 4:5, 4:3, 2.39:1, 1.85:1 or a free ratio typed in), the mask color (swatches, the last one being a custom color whose picker opens on click; black by default) and opacity (50 % by default; 0 %: line only, 100 %: solid color), the frame zoom (100 % = largest frame of the ratio, up to 400 % for a tighter reframe) and "Recenter the frame". Shift+drag in the image moves the frame (sideways for a frame narrower than the image, up and down for a wider one, both ways once zoomed), Shift+wheel zooms it, Shift+double-click recenters it at 100 %. The position and zoom are kept per shot and per ratio, for every version and format of the shot (EXR, JPG, MP4, MOV…); outside a project the shot is the file name without version, frame number and extension. Works in A, B, split, difference and overlay, not in side by side (button greyed out). The clipboard copies include it. The video export offers three choices under "Crop mask": ignore it, burn the mask into the full frame (default), or crop to the ratio: the file then only contains the frame, with the viewer's offset and zoom, at its size in source pixels (Half and Custom follow it); cropping needs one medium, A or B alone: with A + B the burnt-in mask is used instead. The review PDF (box next to the page background in the preview, also in Settings > Annotation > Review export) includes it unless unticked.
- Color correction (button above the color picker, menu notch): a click, right-click or long press opens the menu **Correction…**, **Levels…**, **Curves…** — each opens its own floating window and turns its tool on — and **Reset everything** (the three tools at once). The button is lit only while a tool is on and changes the image; a green dot in the menu marks a tool that is on with non-neutral settings. Each window has its own ON / OFF switch (settings kept when off; off at each launch, values remembered), "Apply to" A / B when a B media is loaded (shared by the three tools; without B the tools apply to A), and "Reset all" for that tool. Followed by Ctrl+C, the scopes and the color picker; checkbox in the video export. The histograms of the Levels and Curves windows aren't recomputed during playback (the image itself is corrected on the graphics card).
  - Correction: saturation, contrast (pivot 0.18), gamma, gain, offset, green ↔ magenta tint, applied to the linear input values before the display transform. A button on each row resets that setting alone.
  - Levels (Photoshop-style): histogram of the displayed image (A, B in B mode), input black point, midtones (gamma) and white point, output black and white, for RGB or one channel (R, G, B: applied before RGB). The Levels and Curves windows can be resized (histogram and graph follow). **Auto** (bottom left) puts the black and white points at the ends of the histogram (0.1 % ignored at each end, infinite AOV backgrounds left out) and the midtones back to the center (gamma 1), once, on the current frame. Values are real displayed values, not 0–255: on an AOV shown in Raw (depth, position…) the histogram covers its range, so Auto turns a 0–5000 depth pass into a readable grey ramp.
  - Curves: smooth curve (no overshoot) over the histogram of the values after the levels, from 0 to 1, for RGB or one channel. Click to add a point, drag to move it, drag it out of the graph or press Delete to remove it; Input / Output fields for the selected point. On a depth pass, use Levels Auto first to bring it to 0–1.
  - Levels and curves work on the displayed values (after the view, before the clamp to the screen), in this order: correction, levels, curves. The same settings apply to every layer and AOV.

  ![Color correction: saturation, contrast, gamma, gain, offset, tint, applied to A and / or B](images/color-correction.png)

- Image formats: EXR, TIFF (8/16-bit, float), JPEG, PNG, WebP, HDR (Radiance, read as linear Rec.709).
- Annotations per frame (freehand; rectangle, ellipse, arrow and text grouped in one button: long click or right-click to choose; eraser (X) below them: drag over drawings to erase them whole, Undo brings them back; swatch: color and width of the stroke; **…** button: undo, hide the annotations, previous / next annotated frame, delete those of this frame or all those of the version (in Assemble, of the edit), after confirmation), each frame's drawings form a review note, general note per version, review export as a PDF (see below). In the timeline, each note is a yellow bar over its frames (overlapping notes stack); hover shows its text, click goes to the note and selects it in the panel. The notes panel has one card per note: first and last frames (click a field to type a frame, or drag it), comment field, delete button. Drawing a new note puts the keyboard in its comment field (Esc or a click elsewhere to leave it); **+ Note** adds a comment without drawing on the current frame. A note is deselected as soon as the current frame leaves its range; with the Notes panel shown, moving to a frame inside a note selects it. Reference images: the paperclip icon on the note's title line, left of the delete box (X) (or drop image files on its card); thumbnails on the card, click to enlarge, right-click to remove. They are copied into the user folder (shrunk to 2048 px). While drawing, the cursor is a white crosshair with a dark outline and a dot of the pen color, visible on dark as on light images. To make a note last several frames, drag the left or right edge of its bar in the timeline (the cursor becomes a double arrow); its drawings show on every frame of the range. A file opened outside the browser (drag and drop, File > Open) has its own annotations, even if it sits in the same folder as another one. Side by side, each half has its own annotations: what is drawn on B stays on B (and is shown only in side by side).

  ![Annotations on frame 1009 and version note; notes listed on the right](images/annotations.png)

- Playback bar, from left to right: frame rate, playback speed, In / Out range, scene detection, current frame, the five playback buttons in the middle, playback mode, then the sound (played on the output device chosen in Windows, even when it changes) and the cache on the right. The measured playback speed is at the bottom right of the picture (H hides it with the rest of the on-screen info).
- Movies: a jump in the timeline decodes the image at that place first, then the caching goes on from there. While dragging through images not in the cache yet, the nearest keyframe of the file is shown (the picture can change in steps when the file has few keyframes), replaced by the exact image as soon as the playhead rests. The color picker and the scopes only read the exact image.
- **Playback speed** (field right of the frame rate): any value from 1 to 1000 % of the frame rate, 33 % for example; click to type it, drag to change it, right-click to go back to 100 %. Right-clicking the frame rate puts back the one written in the media (movie, or EXR with a `framesPerSecond` attribute), which is also used when it is loaded; 25 if it has none. A sets the frame rate (B when A has none) and B plays frame by frame along with it: when theirs differ, the field turns orange and its tooltip gives both. The speed goes back to 100 % each time a media is loaded, in A or B. Sound is muted at any other speed. Above 100 %, with "wait for cache" checked, images already in the cache are skipped when the screen can't show them all, and playback still waits for the ones that aren't loaded.
- **Reverse playback**: right-click the play button, or `J`: its triangle turns around, and playback goes backward until the next change. This never starts playback, and doesn't stop it either. The cache then loads the images before the playhead first. Forward again each time a media is loaded. Sound is muted. In a movie longer than the cache, playback may pause while its images are decoded.
- **In / Out**: the `I` and `O` keys set the in and out points; their fields then appear right of the frame rate and go away with the range. Click a field to type a frame number, drag to change it, empty it to remove that point; ✕ clears both. A number outside the media is brought back to its first or last frame.
- Playback mode (icon button right of the playback buttons): shows the current mode, a click opens the three icons: no loop (stop at the end), loop, ping-pong (back and forth). Remembered.
- Scene detection (button right of In / Out, or of the frame rate without a range; movies only: greyed out for image sequences): analyses the edit in A (or in B when A isn't a movie; when A and B are both movies, right-click the button to choose A or B, A by default) in the background and puts a small notch on the timeline's cache bar at each shot change (a line under the button shows the progress; click it to cancel). The button then lights up. While scrubbing, the playhead snaps to a nearby notch (hold Alt to move freely). Drag a notch to move it, right-click it to delete it, double-click the timeline to add one. Click the button again to hide or show the notches; right-click it to analyse again or delete all notches. Notches are saved with the movie's notes.
- Video export (MP4 H.264, ProRes): source A, B or A + B in the chosen comparison mode, size (original, half, custom). Sound: source track copied without re-encoding when the format allows, otherwise AAC / MP3 / PCM; with A + B, choice of A's or B's soundtrack.
 ProRes is encoded in 10 bits from 16-bit images. A size smaller than the original averages all the pixels, like the viewer when it is zoomed out.
 The movie takes its final name once finished: a failed or cancelled export leaves a former file with that name as it was. Frames that couldn't be read (black in the movie) are listed at the end.

  ![Video export window: preview, range, size, frame rate, format, burn-ins, color, sound](images/export-video.png)

- Session: the last shot / version / mode / frame are reopened at launch.
- Cache > Speed diagnostic: measures network / decoding to find the bottleneck.
- Updates: see below.
- Color config: see below.

## Assemble

The menu at the top right switches between **Compare** (A / B) and **Assemble**, which plays shots one after the other.
Each keeps what it had open; CheckMate starts on the last one used. There is one edit per project, saved by itself.

**Adding shots.** Drag a shot or a version from the browser to the timeline (Ctrl + click or Shift + click picks
several shots): a line shows where it goes. Between two shots, the following ones shift; hold Ctrl to leave them in
place. The right-click menu of the browser does the same (after or before the current shot, at the end), and an empty
edit offers to assemble every shot of the list. A shot is added in its latest compositing version if it has one, else
lighting, else another department. Its format is the JPEG sequence, else MOV or MP4, else the others (PNG, EXR…).

**Cuts.** The bar above the picture shows the shot under the playhead: its version, its first and last frames, its
**cut in** and **cut out**. Without a cut, the whole media is used and the shot says **Cut to be set**. Type the
frames, or use **Handles** to give a number of frames to leave on each side, for this
shot or for all the shots of the timeline.

**Timeline.** The triangle on its left goes from one track to two: every other shot moves to the second one and the
handles appear at both ends. Ctrl + wheel, or the buttons on the right, zoom; the middle mouse button
moves the timeline, also past its ends. It always counts in frames: the **TC** button only changes the text on the
picture. The In / Out range is a grey band on its ruler. Three menus on each block choose its **department** (the latest version is taken), its **version** and its
**format**; the shot keeps its place. A file dropped from the explorer has none of them. A dot in place of "Cut to be set" means the same on a narrow block. Where
two shots overlap, the later one shows; a gap is black: right-click it to **delete and close** it. Tools:

| Tool | Action |
|---|---|
| Select | move the selected shots, drag their ends |
| Move with the following | move a shot and all those after it |
| Trim | change the cut in or cut out; click it again to choose whether the following shots shift |
| Roll | move the cut between two shots |
| Slip | show other frames of the media, at the same place and for the same length |
| Speed | stretch the shot: it keeps its start and changes length, the others don't move; a negative speed plays it in reverse |
| Position and scale | a frame shows around the picture in the viewer: drag inside to move it, drag a corner to scale it |

**Several shots** are selected by drawing a rectangle from an empty place (or anywhere, with Ctrl or Shift held), with
Ctrl + click one by one, with Shift + click up to a shot, or with Ctrl+A. They move together; removing them and playing them
in reverse apply to all of them.

The **magnet** (N) snaps to the cuts; Alt does the opposite for one move. Double-click a shot for its **settings**
(position, scale, slip, speed): they open just above it and can be moved. A shot plays **in reverse**, without sound, at a
negative speed (-100 %), typed there or set with **Play in reverse** in its right-click menu. Right-click it to open it in Compare, find it in the browser, change
its department, version or format, remove it (and close the gap) or open its folder.

**Notes**: the panel lists those of the whole edit, in its order and in frames of the timeline, with the shot each one is
on. On the timeline, each note is a yellow bar above the shots; clicking it goes to the note. A note on a single shot is a
note of its version, also shown in Compare. To make it cover **several shots**, pull an end of its bar or type its frames in
the panel: it then belongs to the edit, is shown with its drawings over all these shots, and its ends follow the images they
were put on when the edit changes. Back on a single shot, it is a note of its version again. The general remarks at the top
of the panel are those of the edit. The **PDF export** takes every note of the edit, in the order of the timeline: for each
one, its frames and timecode in the edit, its shots, and its first image with its drawings (the image of the shot, without
its position and scale).

**Export.** The export button makes **one movie of the whole edit**, exactly what the timeline plays: cuts, slip, speed and
reverse, position and scale, the later shot where two overlap, black in the gaps. The window is that of Compare, with:

- **Range**: the whole edit or its In / Out points, in frames of the timeline (its cuts are marked on the bar).
- **Size**: the most frequent size of the shots, half of it, 1080p, or custom. A shot of another size is fitted to the
  frame, never stretched; the framing is that of the viewer, with black around it if the output has another ratio.
- **Burn in**: **shot, department, version, extension** of the shot shown, at the top left (ticked by default), and the
  **timecode** of the edit with, under it, the frame of the shot and the position in the shot, at the top right. The
  drawings of the notes, the color correction and the crop mask are offered when there are some; the crop mask keeps
  the position and zoom set for each shot.

The movie has no sound for now. The edit can be changed during the export: the movie is that of the moment it started. A
shot whose media can't be read is announced in the window, and images that couldn't be read (black in the movie) are listed
at the end with their shot.

Not available yet: importing an edit (XML), sound in its export, comparison modes.

## Color config

**Settings > General > Color config** chooses where Inputs, Displays and Views come from:

- **Built-in** (default): ACES studio config (ACES 2.0) shipped with OpenColorIO (`ocio://studio-config-latest`),
  plus the "ACES 1.0 - SDR Video" view (from OCIO's ACES 1.3 config, like Nuke) and the direct "sRGB" view.
- **OCIO environment variable**: the file named by `OCIO` (value shown next to it).
- **.ocio file**: path of a `config.ocio` (Browse… button on Windows), or a config built into OpenColorIO such as
  `ocio://studio-config-latest` or `ocio://cg-config-latest`.

The choice applies **at the next launch**. The "In use" line shows the config in use; if the chosen config doesn't
load (missing file, error in the config, variable not set), CheckMate keeps the built-in config and shows the error
in red.

OpenColorIO reads the config at launch (about 0.3 s for the ACES config), then each conversion is sampled: OCIO
doesn't run during playback, which stays as smooth. "Matrix + curve" views (Un-tone-mapped, Video…) are computed
exactly; the others (ACES renders, LUTs) go through a 65×65×65 3D LUT, prepared in the background at launch (about
1 s). Inputs that don't reduce to "curve then matrix" (camera 3D LUTs, ADX, ACEScc, HLG…) have their own LUT,
computed when first shown (about 50 ms); for them, color correction works on the input's neutral response
(approximate value).

### Input color space of a file

In order: the file's metadata (EXR: `colorSpace`, `oiio:ColorSpace`…), the **config's file rules** (`file_rules`:
name pattern, extension), ACES container, EXR primaries, a video's transfer and primaries (PQ, HLG, sRGB, BT.709,
linear; Rec.2020 or P3 when the config has the variant), then the file type's default. A lone "Default" rule
doesn't count. The reason for the choice is shown next to the input.

## Updates

At launch, CheckMate checks GitHub for a new version (in the background; nothing is installed without asking).
If it finds one, a **CheckMate X.Y.Z available** button appears on the right of the menu bar.
**Help > Check for updates…** opens the same window: release notes, **Download**, then **Install and restart**
(CheckMate closes, the installer silently replaces the files and restarts it; session and settings are kept).
Only a copy set up by the installer can update itself this way.

No GitHub account or token is needed: the repository is public. Without a token, GitHub allows 60 requests per
hour per IP address; in a studio where every machine goes out through the same address, the check can be refused
for an hour ("GitHub is limiting requests…"): try again later. The token entered in versions 0.5.2 and 0.5.3 is
erased from the Windows Credential Manager at launch; it can also be revoked on GitHub.

Settings > General > Display: **Vertical sync (VSync)**, on by default (no tearing). Off, the interface and
freehand strokes respond faster but the image may tear during playback; applied at the next launch. With it on,
the interface already waits for one frame only outside playback (two while playing, for smooth playback).

Floating windows (Settings, Video export, Scopes, Cryptomatte, Keyboard shortcuts, Update, Dev builds, review
preview, reference image, messages such as About or the speed diagnostic, small dialogs) open as windows of their
own: they can be moved outside the CheckMate window (e.g. on a second screen) by their title bar, resized by their
edges (dialogs fit their content) and stay above the main window. During the session each one reopens where it was
left (dialogs: centered).

Settings > General > Updates: check at launch (on by default) and **Also offer pre-releases (beta)**
(`X.Y.Z-beta.N` versions, published before the final version).

### Dev builds

**Help > Dev builds…** lists the Windows build of **main** (the latest merged code, not released yet; always
first) and the open PRs that have one (`dev-build` label on GitHub): branch, PR number, commit, date. **Download and launch** runs that build **next to** the installed version, which is left
untouched; the copy stays on the machine (`%LOCALAPPDATA%\CheckMate\dev\`) for later launches. If the PR got a
newer build, **Update and launch** replaces it. The bin removes the copy. A dev build shows its branch and
commit in the window title and in About. It shares settings and annotations with the installed version: it can
change them.

## Projects and templates

Everything is managed in **Settings > Projects**; the browser only chooses. A project has a name, a root and
**sub-folders** (`shots` and `assets` to start with), each with its own tab and settings:

- **Path of a department** from the root, with `{shot}` and `{dept}`: `WORK/shots/{shot}/images/{dept}`, `WORK/assets/{asset}/images/{dept}`… `{shot}` is called `{asset}` in the `assets` sub-folder and `{name}` in those you add. A sub-folder can also be outside `WORK`.
- **Version name** with `{shot}` `{dept}` `{branch}` `{ver}`: `{shot}-{dept}-{branch}_v{ver}` (default), `{shot}_{dept}_v{ver}`… "_v" also accepts "-v" (flagged in orange). **Test a name**, just below, shows what CheckMate reads in a version name.
- **Levels read**: sub-folders read in a version (1 to read `v003/jpg/`).
- **Departments** (display order): displayed name, folder, code used in names, layout (Standard; Sub-folders flat/graded… and free names; Free like ia), role (Plate, Roto, Paint: the plate is put in B automatically), default color Input (e.g. Raw for roto), loose QuickTimes (motion), naming specific to the department.
- **Plates and formats** (folded, below the departments): default plate (order of the sub-folders: graded, (root), flat…), image / movie **extensions** and preferred format.

![Settings > Projects: project, template, sub-folder tabs, naming and departments](images/project-settings.png)

The **Layout** menu, at the right of the sub-folder's name, is set to **By departments**. Set to **Free**, the sub-folder is read without naming nor departments, like an `OUT` folder organized by dates:

- **Path** from the root (`OUT`): each folder in it becomes a row of the browser, with the media found at every level. A media directly in `OUT`, outside a folder, isn't shown.
- **Order**: latest dates first, from the folder names (`261205`, `2026-12-05`…; those that don't start with a digit come after), or A to Z.
- **Levels read**: sub-folders read in each folder (6 by default).
- Images named after shots (`sh_0010.jpg`, `sh_0020.jpg`…, always ten by ten) are single images, not a sequence.

- **New…** asks for the root, the name and a template to start from. **Duplicate…** copies a project's settings: only the name and the root are left to change. **Delete** removes the project from the list, never its files.
- **+**, at the right of the tabs, creates a sub-folder with the settings of an existing one, or a **Free** sub-folder; **✕** removes a sub-folder, after a confirmation (its bookmarks go with it, never its files). Dragging a tab changes the order in the browser menu.
- **Apply** saves the changes and reads the project again.
- A **template** keeps the settings of every sub-folder, without a name nor a root, to create other projects: **Save as template…**, and **Templates…**, the list of templates, to apply, export, rename or delete each one, or import one (former pipeline profiles are accepted). The button at the left of a template makes it the one offered first in **New…**. Changing a template doesn't change the projects already created.
- The built-in template, "CheckMate", is read-only: shots with animation, compositing, edit_cut (free), flame, fx, ia (free), labo, lighting, motion, paint, roto; assets without edit_cut, labo, paint and roto; OUT (free, latest dates first). A project without an `OUT` folder keeps the entry in the browser menu, with a message.
- The **?** next to **Templates…** suggests the quickest start: export a template, give it to an AI with your project's folder tree, then import the one it writes.

Projects belong to each user, are saved as soon as they change and come back at launch, even if the server doesn't
answer. CheckMate writes nothing in the project's folder: to share settings, export a template. A
`checkmate_pipeline.json` file left at the root by a former version is offered as a starting template when a project
is created on that root.

**Coming from a former version**, the path and the profile in use become the first project, and the other profiles
become templates. A modified "CheckMate" profile is kept as the "CheckMate (modified)" template.

## Shortcuts

| Key | Action |
|---|---|
| Space | play / pause |
| J, right-click on play | reverse the playback direction |
| ← → (Shift: ×10) | previous / next frame |
| Home / End | first / last frame |
| I / O, Alt+X | loop in / out point, clear (a movie longer than the cache is only cached between them) |
| Mouse wheel | zoom under the cursor (Settings > General > Display > **Re-center the image when zooming out**: zooming out brings the image back to the center gradually: it starts drifting gently as the zoom nears the window size and settles in the center, without a jolt, when it fits) |
| Middle click / Alt+click / drag | pan the image |
| Right-click | viewer menu: zoom, bookmark, folder and path of the media |
| F, double-click | fit to window |
| 1 / 2 | zoom 100 % / 200 % |
| Ctrl+1…6 | A, B, side by side, split, difference, overlay |
| ↑ / ↓ | next / previous B version |
| E R W D T | ellipse, rectangle, arrow, freehand, text (Esc: navigate) |
| A | channels: RGB → A → checkerboard to view A → RGB |
| M | crop mask: show / hide (Shift+drag: move the frame, Shift+wheel: zoom it, Shift+double-click: recenter) |
| Ctrl+Z | undo the last annotation |
| **Assemble**: ↑ / ↓ | previous / next shot |
| Alt+1…7 | tools: select, move with the following, trim, roll, slip, speed, position and scale |
| N | magnet |
| Ctrl+A | select all the shots |
| Delete | remove the selected shots |
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | undo (when no drawing tool is on), redo a change to the edit |
| Ctrl+C | copy the viewport as displayed, zoom and pan included, to the clipboard (not in a text field) |
| Ctrl+Shift+C | copy the displayed image at 100 %, whole, whatever the zoom (annotations, frame number, comparison mode) |
| [ / ] | previous / next annotated frame |
| P | color picker |
| H | on-screen info: without plate info → all hidden → all shown |
| Ctrl+F | full-screen viewer: only the image remains, shortcuts active; Ctrl+F, Esc or the top-right button to exit; the mouse cursor fades out after 1 s without moving and fades back in when the mouse moves |
| Ctrl+drag (full screen) | scrub through the shot left / right, stopping at the first and last frames (no loop); a mini timeline fades in at the bottom centre and fades out after 1 s without moving or when playback resumes |
| Ctrl+, | settings |

**Review export** (notes panel, **View / Export PDF**, or **PDF** in a narrow panel, next to + Note, shown when the version has notes: it shows the pages first, with, at the top of its window, the page count on the left, the zoom (−, percentage: click for 100 %, +) in the middle, the Light / Dark page background and Export on the right; a click on a row of the list of notes goes to that note; close and reopen it to see later changes; the pages and the export are prepared in the background, with the count of notes done, and CheckMate stays usable meanwhile): a folder `review_<version>` with `<version>_review.pdf` in A4 portrait, titled with the version name as in the browser (with shot and department): a summary page (path, date, sequence, missing frames, compared version, general note, list of the notes with a thumbnail and the start of their comment), then the notes, right after the list on the same page and two per page in general (each row of the list links to its note, in the PDF too): frames and timecode, capture of its first frame as displayed with its drawings, comment on its right (then under it if long) with author and date next to the "Comment" title, reference images shrunk to fit on one or two rows (a note starts a new page only when its capture no longer fits). A title without content (no comment, no reference image, empty general note) is left out. The PDF follows the interface language. Settings > Annotation > Review export: page background (light, or dark grey with light text), image format (JPEG by default with its quality, or PNG lossless) and "also export the images next to the PDF".

Copies are prepared in the background: the message tells when the image can be pasted. They are 8-bit PNG images of at most 5 MB by default, so they paste into chat apps such as Discord: a larger image is shrunk until it fits, and the message gives its size. Settings > Annotation > Clipboard copy: maximum weight (or no limit) and maximum size (longest side).

## Data stored on the machine

Everything is in `%APPDATA%\CheckMate\`, except the downloaded dev builds (nothing on the project server):

| Item | Location |
|---|---|
| Settings, layout, session | `settings.json` |
| Annotations, notes, shot-change notches and reference images | `annotations\` (images in `annotations\attachments\`) |
| Projects, their settings and bookmarks | `projects.json` |
| Edits of Assemble, one per project | `assemblies\` |
| Project templates | `pipelines\` |
| Error / crash log | `checkmate.log`, `crash.log` |
| Downloaded dev builds | `%LOCALAPPDATA%\CheckMate\dev\` |

Several CheckMate windows can be open at once: each one saves only what it changed, so the notes, projects and settings of the others stay. Projects and settings changed in another window show up at the next launch; its notes show up here at the next note saved on the same version. An Assemble edit can't be merged: the last window that changes it saves its own, and the other one is kept next to it (`….other.json.bak`). A damaged file is never written over: a message says so and it is kept as `….unreadable-<date>.json.bak`.

Settings > Cache > Annotations: **Open the annotation cache folder** opens it in Explorer; **Clear the annotation cache…** deletes the notes (comments, drawings, general note), the reference images and the shot detection cut marks of every media. A confirmation first lists what will be deleted (number of media, images, size) and offers to keep the notes of the version open in A (checked by default). The files don't go to the Recycle Bin: export the review as a PDF first to keep a record of it.
