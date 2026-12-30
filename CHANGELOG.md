# Changelog

All visible changes to CheckMate, newest first.
Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); `0.MINOR.PATCH` numbering
(see [docs/releasing.md](docs/releasing.md)).

Every PR that changes something visible adds its lines under **[Unreleased]**. On release, the maintainer
renames that section to `## [X.Y.Z]`: it becomes the GitHub Release notes.

Entries up to 0.5.3 were written in French and translated; the notes of those GitHub Releases stay in French.

## [Unreleased]

## [0.11.1]

### Fixed

- Assemble: the in / out range is a grey band on the ruler, as in Compare. It was a yellow line, easy to take for a note.

## [0.11.0]

### Added

- Assemble: the export button makes one movie of the whole edit, as the timeline plays it. Burn-ins: shot, department,
  version and extension (on by default), timecode of the edit with the frame of each shot. Size: most frequent one of the
  shots, half, 1080p or custom. No sound for now.

### Changed

- Video export is faster (about 1.5 times for H.264, 1.3 times for ProRes from HD EXRs) and takes less memory: images are
  read, rendered and encoded at the same time.
- ProRes exports keep the precision of 16-bit and EXR images: dark gradients no longer show the steps of 8-bit colors.
- Exports and captures smaller than the images (half size, custom size, B larger than A) average all the pixels, like the
  viewer when it is zoomed out: no more jagged edges nor flickering details.
- CheckMate opens faster: the color configuration is analysed while the window is being created.
- The review preview, the review export and the copy of an image (Ctrl+C, whole image) no longer freeze the window: they
  are prepared in the background, with their progress. The review PDF itself is ready about twice as fast.
- 16-bit TIFF and PNG images are read faster and take less memory in the cache.

### Fixed

- Levels: **Auto** brings the midtones (middle triangle) back to the center of the new black and white points, instead of
  keeping the former setting.
- Overlay: exports and captures use the matte as it is in the file, like the viewer. It went through the color conversion,
  which changed its soft edges.
- The hint of the ProRes 4444 export said 12 bits: the file is written in 10 bits.
- Two CheckMate windows open at the same time (or a dev build next to the installed version) no longer erase each
  other's notes, projects and settings: each one only writes what it changed. An Assemble edit changed in both is kept
  twice, with a message.
- A damaged notes or settings file is no longer replaced without a word: a message says so, and the file is kept next to
  the new one (`….unreadable-<date>.json.bak`). Notes that can't be saved are reported too, and saved again later.
- Video export: a failed or cancelled export no longer deletes the file of a former export. Frames that can't be read
  (black in the movie) are listed at the end instead of being passed over.
- A movie that is cut short or can't be decoded says so, in the banner or in the viewer, instead of just stopping.
- A folder with images whose numbers are very far apart (1 and 60,000,000) no longer slows CheckMate down nor fills the
  memory.
- An image added to a note shows up as soon as it is imported.
- An image whose file couldn't be read (server out of reach for a while) is read again by itself after a few seconds,
  then less and less often. It stayed missing until the media was loaded again. Playback doesn't wait for it.
- The sound follows the output device chosen in Windows, and goes on when headphones are unplugged or plugged in. It
  stayed on the first device, or silent, until the next launch.
- Drop-frame timecodes (29.97 and 59.94 images/s, written `01:00:10;05`) are counted as such: the display drifted by 2
  frames a minute.
- File sizes in the info window are in GB / MB / KB in English, and counted the same way everywhere (1 MB = 1,000,000
  bytes). The errors of a copy to Explorer are translated too.

## [0.10.1]

### Changed

- CheckMate's icon looks as large as the others in the Windows taskbar: the green and blue frame now goes to the edges,
  the check mark is larger, and the split line is there at every size.
- Assemble: the settings of a shot come out from under the top of its block, upwards, and stop just over it. They stay
  inside the main window.
- The names in the Compare / Assemble menu are centered.

### Fixed

- Assemble: **Delete all annotations** deletes the notes of the whole edit. It only counted those of the shot shown, and
  its button was greyed out when that shot had none.

## [0.10.0]

### Added

- **Assemble**, a second workspace next to Compare (#168, first version): plays the shots of a project one after the
  other, with their cut in, cut out and handles. The menu at the top right switches between the two; CheckMate reopens
  on the last one used.
  - Shots come from the browser (drag, right-click, or all at once), between two shots too. A shot takes its JPEG
    sequence by default, then its MOV or MP4, then the other formats; menus on its block change the
    department, the version and the format.
  - Timeline on one or two tracks (the second one shows the handles), zoom, magnet, and tools: move, move with the
    following, trim, roll, slip, speed, position and scale. Right-click a gap to close it.
  - Several shots selected at once: rectangle, Ctrl + click, Shift + click, Ctrl+A.
  - Double-click a shot for its settings (position, scale, slip, speed). With the checkerboard on, it shows around a shot
    moved or scaled.
  - A negative speed plays a shot in reverse, also from its right-click menu. The position and scale tool shows a frame
    around the picture: drag it to move the picture, drag a corner to scale it.
  - Notes: a yellow bar above the shots for each one, and a panel that lists those of the whole edit. A note can cover
    several shots: pull the end of its bar, or type its frames. On a single shot, it is also shown in Compare.
    The review PDF takes the notes of the whole edit.
  - The edit is saved by itself, one per project. Not there yet: importing an XML, exporting the edit.

### Changed

- Shorter annotation bar, so that the tools fit in one column on a Full HD screen with a two-track timeline: the width of
  the stroke is now with its color, in a palette of 35 colors, and a **…** menu holds the rest (undo, hide, previous /
  next annotated frame, delete).
- New CheckMate icon, flat and drawn in lines like the interface: a screen split between A (green) and B (blue), with a
  check mark. The icon in the title bar and the taskbar has a light and a dark version and follows the Windows theme
  chosen when CheckMate starts.

### Fixed

- Typing the first or last frame of a note in the panel: the frame is read once typed, its first digit no longer moves
  the other end.

## [0.9.3]

### Changed

- The row under the comparison modes is gone, the picture takes its height (#167). Its settings now open in a small
  window under the buttons:
  - **alignment of B**: a button at the end of the comparison modes, the same in every mode (**Align starts** and the
    offset); it shows the offset, in blue, when there is one;
  - **settings of the mode** (split, difference, overlay): click the current mode again, or right-click any mode.
- **Full screen** and the **channels** (RGB, R, G, B, A, checker) are now with the tools, right of the picture: full
  screen in its own block above the annotation tools, the channels first in the second block, before the color
  correction. With the tools hidden, both are in the View menu.

## [0.9.2]

### Added

- **Playback speed**, from 1 to 1000 % of the frame rate, typed or dragged in a field next to it (33 %, 50 %, 200 %…).
  It goes back to 100 % each time a media is loaded, or with a right-click; a right-click on the frame rate puts the
  media's own back (#166).
- **Reverse playback**: right-click the play button or press `J`, its triangle turns around. The cache then loads the
  images before the playhead first (#166).

### Changed

- An EXR sequence sets the frame rate written in its files (`framesPerSecond`), as movies already did. When A has
  none, B's is used; when A and B differ, the frame rate field turns orange.

### Fixed

- Playback below 12 fps no longer lets the cache fall behind the playhead before loading further.

## [0.9.1]

### Changed

- **Fast moves in movies** (mov, mp4), very long ones included (#170): a jump shows its image right away instead of
  waiting for the caching to get there, and dragging along the timeline (or the full-screen scrub, or a held arrow
  key) shows images on the way: the nearest keyframe of the file, then the exact image as soon as the playhead rests.
  The color picker, scopes, copies and exports only ever use the exact image.

### Fixed

- Copying the image or exporting the review of a long movie no longer decodes it from its first image when the wanted
  one isn't in the cache.
- **Same media in A and B** (A copied to B to compare a color correction, for example): its images are read, decoded and
  kept in memory once instead of twice, so twice as many fit in the cache. This also holds with B shifted, except for a
  movie longer than the cache with A and B far apart (#171).
- Header: the hint of an empty A or B slot is shortened instead of being cut when the window is narrow.
- Video export: typing a file name with its extension no longer doubles it (`.mp4.mp4`), and a dot in the name is
  kept (`shot.v002` gives `shot.v002.mp4`).

## [0.9.0]

### Changed

- **New look** for the whole application, floating windows included: neutral greys that don't bias how the picture is
  perceived, and one icon set, [Phosphor](https://phosphoricons.com) (#153). Color only carries a meaning: green for A,
  blue for B, amber for notes and bookmarks, orange and red for warnings.
- **A and B face to face**: A on the left of the header, B on the right, comparison modes in the middle. The settings of
  the mode and the alignment of B are on a row below, shown only when both are loaded.
- **Playback bar**: the five playback buttons are centered on the viewer, like the comparison modes, with the current
  frame on their left and the playback mode on their right; sound and cache stay on the right. Scene detection follows
  In / Out.
- **In / Out fields** only show when a range is set (`I` and `O` keys).
- The measured playback speed is shown at the bottom right of the viewer; `H` hides it with the on-screen info.
- Side by side: the crop mask button is greyed out, as the mask doesn't apply there.
- Tools are in two blocks right of the picture, side by side when the window isn't tall enough.
- Correction: each changed setting shows an arrow that resets it. "Apply to" is a pair of A / B squares, lit or not.
- Settings: the explanations are in the tooltip of a **?** next to the setting, on hover or click; each sub-folder tab
  has its own ✕.
- Settings > Projects: the "With sub-folders" department layout is now named "Sub-folders".

### Fixed

- Video export: the preview follows the split line, the overlay and difference settings and the colors changed in the
  viewer while the window is open.

### Removed

- Video export: "Remove black bars at top and bottom". The exported size already fits the picture; bars that are part
  of a medium can be cropped with the crop mask ("Crop to the ratio", A or B alone).

## [0.8.1]

### Added

- **Bookmarks on dropped media** (#158): a file or image folder dropped in the viewer appears under the browser's
  bookmarks while it is loaded, its star keeps it. Dropping it on the browser bookmarks it without changing A and B.
  The path is kept in the project, the file isn't copied.
- **Right-click menu in the viewer** (#158): fit to window, zoom 100 % / 200 %, then bookmark, open the folder or copy
  the path of the media under the mouse. Dragging with the right button still pans.
- **In / Out fields in the playback bar** (#158): always shown right of the frame number, to type or drag the in and
  out points. Emptying a field removes that point, ✕ clears both.
- **Default template** (#158): choose which template is offered first when creating a project.

### Changed

- New projects made from the built-in "CheckMate" template also get an `OUT` sub-folder (free, latest first) (#158).
  Existing projects are unchanged.
- **Templates…** shows a plain list with every action visible (apply, export, rename, delete) instead of nested menus
  (#158).
- Playback bar (#158): the frame rate comes before the frame number, the sound controls stay last.

## [0.8.0]

### Added

- **Projects** (#155): the browser's path field is replaced by two menus, the project and its sub-folder (shots,
  assets…). Projects are managed in **Settings > Projects** (formerly Pipeline): name, root and a free list of
  sub-folders, each with its own tab: path, version naming and departments. The list, the project shown, and each one's
  sub-folder, expanded rows, filter and bookmarks come back at launch. Switching keeps A and B loaded.
- **Free sub-folders** (#155), for deliveries (OUT, IN…): folders without any naming, typically dates, with media at any
  level. Settings > Projects > "+" > Free, or Layout > Free. The browser shows the real folders below each date (latest
  first, read when expanded), filters by format, and folders can be bookmarked too.
- **Bookmarks** (#155): a star on shots, assets, departments and versions adds them to a section at the top of the
  browser, shared by the whole project. A bookmarked department always plays its latest version.

### Changed

- **Pipeline profiles become project templates** (#155): a template keeps every sub-folder of a project, to create
  others. The current path and profile become the first project, the other profiles become templates. The built-in
  "CheckMate" template is read-only; a modified one is kept as "CheckMate (modified)".
- CheckMate no longer writes anything in the project's folder (#155): "Save into the project" is gone, export a
  template to share settings. An existing `checkmate_pipeline.json` is offered when creating a project on that root.
- Dropping a project folder on the window no longer changes the browser (#155); media and image folders open as before.
- The Tip box of the Pipeline tab is now a "?" next to the templates (#155).
- **One toolbar button for the color picker and the scopes** (#148): right-click (or hold the click) to choose which
  one it shows, a click toggles it. It shows the color picker at each launch.
- **Export cropped to the crop mask: one medium only** (#149): "Crop to the ratio" is offered when exporting A or B
  alone; with A + B (split, difference, overlay) the mask is burnt into the full frame instead.

### Fixed

- "Open folder" and "Copy path" on an image sequence of a free-tree department use its folder, not the sequence's name.
- Settings > Slot A-B: the menus to show or hide go to the next line when the window is narrow, instead of being cut.

## [0.7.12]

### Added

- **Export cropped to the crop mask** (#149): under "Crop mask", the video export now offers Ignore, Burn the mask
  in (full frame, as before) or Crop to the ratio: the file only contains the frame (e.g. a real 9:16 movie from
  a 16:9 shot), with the viewer's offset and zoom, at its native size; annotations and the frame number are
  drawn inside it. The previous "Crop mask" box is migrated (ticked = burn in).

### Changed

- Export window: the Crop mask, Color, Annotations and Sound settings only show when they apply (mask shown,
  a color correction set, drawings on the version, a sound track in the source); the crop mask choice and the
  H.264 chroma (4:2:0 / 4:4:4) are drop-down menus.
- Crop mask label (#147): the frame zoom ("×1.5") is drawn in amber next to the white ratio, so it no longer
  reads as part of it.

## [0.7.11]

### Added

- **Full screen hides the cursor**: in the full-screen viewer (Ctrl+F) the mouse cursor fades out after 1 s
  without moving and fades back in as soon as the mouse moves.

### Fixed

- Movies longer than the cache (#141): looped playback now loops (the in point, or the first frame, is decoded
  before the playhead reaches the end, so playback no longer waits there), and with in / out points (I / O) the
  cache stays within them instead of decoding the rest of the movie.

## [0.7.10]

### Added

- **Crop mask** (#136): a new toolbar button (shortcut M) covers the image outside a delivery ratio to preview
  the shot reframed: 16:9, 9:16, 1:1, 4:5, 4:3, 2.39:1, 1.85:1 or a free ratio, opacity (50 % by default) and mask
  color (black by default), chosen with a right-click, and a frame zoom up to 400 % for a tighter reframe.
  Shift+drag moves the frame, Shift+wheel zooms it, Shift+double-click recenters it; position and zoom are kept per
  shot and per ratio (every version and format of the shot). Shown in A, B, split, difference and overlay, not side by side;
  included in clipboard copies, and in the video export and review PDF unless their new box is unticked.

### Fixed

- ContactSheet (#135): thumbnails are no longer stretched when the grid is not square (2, 5–6, 10–12… AOVs);
  each one keeps the image ratio and the grid is centered on the mosaic, with black bands around it.

## [0.7.9]

### Added

- CheckMate is now licensed under the GNU GPL, version 3 or later (`LICENSE`, also installed as `LICENSE.txt`).
- **Levels and Curves** (#130): right-click the color correction button (it now has a menu notch) to open
  Correction, Levels or Curves, each in its own floating window with its own ON / OFF switch and "Reset all";
  "Reset everything" at the bottom of the menu resets the three. The Levels and Curves windows are resizable. "Apply to A / B" only shows when a B media is
  loaded. Levels: Photoshop-style histogram of the displayed
  image, input black / midtones / white and output levels per channel (RGB, R, G, B), "Auto" button computed once
  on click. Curves: smooth curve per channel over the histogram, points added by click, removed by dragging them
  out or with Delete. Both work on the displayed values, after the view: an AOV shown in Raw keeps its real range,
  so a depth pass at 0–5000 is levelled in one click with Auto. Applied to A, B or both like the correction, in
  the viewer, scopes, color picker, copy and video export; settings remembered.

### Changed

- The color correction panel next to its button is now a floating window, opened from the button's menu (left or
  right click); each tool is turned on or off in its window.
- View menu: "Annotation tools" is renamed "Tools" (the bar also holds color, info and preview tools).
- Color picker: the "displayed" line now includes the color correction, levels and curves, like the viewer.

## [0.7.8]

### Added

- **Foldable side panels**: the browser and the review notes have a 6 px bar with a grip instead of a 1 px line.
  Double-click it to fold the panel to the window edge and again to unfold it at the same width; dragged past the
  panel's minimum width, it snaps the panel closed. The View menu follows the panels' state (#125).

## [0.7.7]

### Added

- **Settings > Slot A-B** (new tab between Pipeline and Annotation): choose which menus the A and B headers show
  (sequence, AOV, Pxl, input, view), by clicking them on a copy of the header. A
  hidden menu stays on automatic (detected colorspace, file's pixel ratio, default view; values set by hand are
  dropped). For reviewers who only check QuickTimes (#118).

### Changed

- The **Cryptomatte** setting (raw layers in the AOV menu) moved from Settings > General to Settings > Slot A-B
  (#118).
- **Re-center the image when zooming out** is smoother: the image starts drifting toward the center gently as the
  zoom nears the window size and settles there without a jolt, instead of stopping on an edge and snapping back
  at the end of the zoom out.
- All floating windows (Settings, Video export, Scopes, Cryptomatte, Keyboard shortcuts, Update, Dev builds, review
  preview, reference image, messages, dialogs) open in windows of their own, with the same CheckMate title bar: they
  can be moved outside the main window (e.g. on a second screen) and follow the mouse with no delay (#120).
- Cryptomatte window: the **Layer** menu sits next to **Image**, which is now two buttons A / B (one at a time, like
  the export source) shown only with A and B loaded; the A + B choice is gone (#120).

### Fixed

- Floating windows lagged behind the mouse when dragged, and stopped at the edges of the main window with the
  mouse sliding off their title bar (#120). Outside playback the interface now waits for one frame instead of two
  before display (vertical sync stays on; two frames are kept while playing).
- Panning the image (hand tool, middle button, Alt + drag): the image now stays under the grabbed point; it lagged
  a few points behind the mouse for the whole drag (#120).

## [0.7.6]

### Added

- Explorer, on a media file: **Open as A in CheckMate** (replaces A, keeps B) and **Open as B in CheckMate**
  (compares it with A), with the right-click menu turned on (installer or Settings > General). A menu turned on by
  an older version gets them at the next launch (#52).

### Changed

- "Open with CheckMate" and a double-click on a .mov / .mp4 open in the CheckMate window already open, brought to
  the front, instead of a new window; two media files selected together open as A and B (#52). Launching CheckMate
  without a file still opens a new window; another install or a dev build keeps its own window.
- Playback bar: the "No loop / Loop / Ping-pong" drop-down is now an icon button showing the current mode; a click
  opens the three icons (arrow, loop, back-and-forth arrows) to pick another.

### Fixed

- The border between the viewer and the annotation toolbar no longer shows a resize cursor or reacts to a drag
  (#115).

## [0.7.5]

### Added

- Settings > General > Display: **Re-center the image when zooming out** (off by default). Zooming out (wheel,
  1 / 2 keys) brings the image back toward the center, never sliding faster than it shrinks, and reaches it
  when the image fits in the window; zooming in still follows the mouse. Same in the comparison modes.
- WebP images (`.webp`), as single images and sequences; existing pipeline profiles get the extension once.
- Windows: Settings > General > Explorer > **Offer CheckMate to open .mov and .mp4 files** (off by default)
  registers CheckMate in "Open with" and in Windows' default apps, with a button to open that page and choose it.
  Unchecking it or uninstalling removes the registration.

### Changed

- Header: a menu with a single choice (AOV of an EXR with only RGBA, version of a shot with one version, input or
  view of an OCIO config with only one) shows its value as plain text, without ▼ or popup, in the same place.
  The menu comes back as soon as there is a second choice.

### Fixed

- Pipeline: the built-in "CheckMate" profile is now written to `%APPDATA%\CheckMate\pipelines\CheckMate.json` at
  first launch, so a fresh install has it as a file too. A new version refreshes it only while it is unchanged;
  a changed default profile and every other profile are never overwritten.

## [0.7.4]

### Fixed

- Jumping during playback to a part of a movie not cached yet stopped playback (the decode kept filling the old
  place until playback was paused): it now decodes from the new place and playback resumes.
- Dropping a new movie while a long one was still loading could crash CheckMate: the sound track of the replaced
  movie kept decoding in the background and its memory was never freed. Its decode now stops at once, a track
  needs half the memory it did while decoding, and late images of a replaced media no longer
  enter the cache.
- Movies with sound: the sound could skip or briefly repeat during long playback. A slow interface frame left the
  image one frame further behind the sound each time, until the sound jumped back to it. While the sound plays,
  the image now catches up (skipping the frames it missed, if they are cached), and the sound is compared to the
  image with sub-frame precision.
- Long movies: playback slowed down to a few images per second once the cache was full. Each new image sorted
  every cached frame (tens of thousands) to pick the ones to drop, blocking playback meanwhile: the cache now
  frees a little more room at once. The timeline also no longer sorts every cached frame on each interface frame.
- Long movies: the cache no longer pushes Windows out of memory (freezes of several seconds, crash). It leaves room
  for the decoded sound tracks within its size, and stops growing when the machine has less than 1/16 of its RAM
  free (2 to 6 GB). The status bar says when the cache is held below its size.
- Long movies: freezes of several seconds once the cache was full, even when paused (Windows). Each movie image
  now takes one block of memory instead of three of different sizes, which fragmented memory over tens of
  thousands of images; dropped images are freed without blocking the interface; and a full cache drops the
  images farthest ahead of the playhead first, not the nearest.
- ffmpeg filling the cache, decoding the sound or detecting shot changes now runs below normal priority: a fast
  decode using every core no longer makes playback stutter.
- Jumping back into an already cached part of a long movie left the previous decode running to the end of the
  movie, filling images dropped right away (a short cached segment moving along the timeline, stutters).
- Memory is now managed by mimalloc instead of the Windows heap, which slowed down and serialized the allocation
  and release of tens of thousands of images while the cache follows the playhead.

## [0.7.3]

### Fixed

- Browser: the project path row sat halfway down the panel and the shot / department / version tree was gone
  (0.7.2 regression).

## [0.7.2]

### Added

- **Open with CheckMate** in Explorer's right-click menu, on media files (EXR, HDR, JPG, PNG, TIF, MOV, MP4…) and
  folders: opens them as if dropped on the window (media or folder of images in A, project folder in the
  browser), in a new window. Optional installer component, ticked by default (`/NOCONTEXTMENU` to skip it in a
  silent install), and can be turned on or off any time in Settings > General > **Explorer**. On Windows 11 it is
  under **Show more options**.
- Command line: `CheckMate.exe <path> [<second path>]` opens a media file, a sequence frame or a folder like a
  drop (two paths: A and B). A project folder still opens in the browser.
- **Scene detection** (#95): a new button right of the loop menu analyses a movie (edit) loaded in A or B (right-click to
  choose when both are movies, A by default) in the background and marks each shot change with a small notch on the timeline's cache bar; the button turns blue when
  done. The playhead snaps to nearby notches while scrubbing (Alt: free). Drag a notch to move it, right-click to
  delete it, double-click the timeline to add one. Click the button again to hide / show the notches; right-click
  it to analyse again or delete them all. Greyed out for image sequences. Notches are saved with the movie's notes.

### Fixed

- **Windows 10** (#99): the interface stays dark with a light Windows theme (it followed the system theme), and
  the browser panel no longer grows by itself when the mouse moves.

## [0.7.1]

### Added

- **Annotation cache in Settings > Cache**: "Open the annotation cache folder" opens `%APPDATA%\CheckMate\annotations\`
  in Explorer; "Clear the annotation cache…" deletes the notes, reference images and shot cut marks of every media,
  after a confirmation that lists what goes and offers to keep the notes of the version open in A.

## [0.7.0]

- **Settings > Pipeline**: a Tip at the top of the tab explains how to have an AI write a profile for your pipeline
  (export a profile, give it your folder tree, import the result).
- **Review notes, Frame.io style** (#73): drawings now belong to notes, each with a comment, a frame range,
  reference images, author and dates. Existing annotation files are converted when opened (one note per annotated
  frame; the old file is kept next to it as `.v1.json.bak`). The **status** (OK / Retake / Pending) is removed;
  the general note per version stays.
  - Timeline: each note is a thin yellow bar over its frames (overlapping notes stack); hover shows it, click goes
    to it and selects it. Drag a bar's left or right edge to make the note last several frames; its drawings show
    on every frame of the range. A note is deselected when the current frame leaves its range; with the Notes panel shown, going to a frame of a note selects it.
  - Notes panel: one card per note (first / last frames, typed or dragged; comment, delete). Drawing a new note puts the keyboard in its
    comment; **+ Note** adds a comment without drawing.
  - Reference images: paperclip icon on the note's title line, or drop on the note's card; thumbnails on the card, click
    to enlarge. Copied into the user folder, shrunk to 2048 px.
  - **PDF review export** (A4 portrait, titled with the version name as in the browser): a summary page with the
    list of notes and their thumbnails, then the notes, two per page in general, with the capture of its first frame and its
    drawings, frames, timecode, comment and reference images. Settings > Annotation > Review export: light or
    dark pages, JPEG (default, with quality) or PNG, and the images next to the PDF if wanted. `notes.txt` is no
    longer written. The notes follow the list on the first page; a click on a row of the list goes to its note,
    in the PDF too. **Preview/Export PDF** (next to + Note) shows the pages before the export, with a zoom
    (−, percentage, +) at the top.
  - **Eraser** (X), below the shape button: drag over drawings (or click one) to erase each touched stroke
    whole, as in the Windows Snipping Tool; Undo brings back what one drag erased.
  - Drawing cursor: a white crosshair with a dark outline, visible on dark images. On Windows it is a system
    cursor, so it follows the mouse without lag. The freehand stroke takes every mouse move between two frames and
    is smoothed when the mouse is released (a curve through its points instead of straight segments).
  - New **Annotation** tab in Settings (after Pipeline): Clipboard copy and Review export move there from General.
- **Vertical sync setting**: Settings > General > Display > Vertical sync (on by default). Off, the interface and
  freehand strokes respond faster, but the image may tear during playback; applied at the next launch. It sits
  under the Display choice; Playback (Wait for cache) moves to the Cache tab.

## [0.6.2]

- **Cryptomatte**: multipart EXRs that store each Cryptomatte layer in its own part (V-Ray: parts
  `cryptomatte_node00`, `cryptomatte_node01`… with bare `R`, `G`, `B`, `A` channels) now show their Cryptomatte
  views; their layers were not detected before.

## [0.6.1]

- **Dev builds**: the latest `main` is always available in **Help > Dev builds…**, first in the list: every merge
  that changes the code publishes its Windows build (`main` row, no PR number), to try what's merged before the
  next release.
- **Cryptomatte view**: EXRs holding Cryptomatte layers (`CryptoObject`, `CryptoMaterial`, `CryptoAsset`…) list
  them in the **AOV** menu, right after RGBA. Choosing one shows the IDs in false colors (one stable color per
  object or material, mixed by coverage on edges) instead of the raw data; the view bypasses the color
  conversion, works in A / B compare and is decoded in the background like any frame. These views are marked
  `◆ CryptoObject` (tinted in the menu) and get their own tiles in the ContactSheet; the layers making them up
  (`CryptoObject00`, `CryptoObject01`…) are hidden from the menu and the ContactSheet, Settings > General >
  Cryptomatte shows them again. On a Cryptomatte view, the **color picker** names the objects under the pointer
  with their coverage, from the file's manifest.
- **Cryptomatte outliner**: a new toolbar button (below the info button) opens a window listing the object / material
  names of the file's Cryptomatte manifest as a collapsible hierarchy (paths split on `/` and `|`), with their
  false-color swatch and a filter. A click on a group selects everything under it; Shift + click on a group's arrow
  folds or unfolds all its sub-groups; groups start folded above 300 names; **F** with the pointer over the window
  unfolds the groups holding the selection and scrolls to it. It lists A, B or both (A + B: the two
  manifests, one selection for both images). Its layer menu is linked with the viewer's when the viewer shows a Cryptomatte view. Hovering a row
  highlights its objects in the viewer; with the color picker on, the rows under the pointer are outlined.
- **Cryptomatte selection**: with the color picker on, a click selects the object under the pointer, Ctrl / Shift
  + click adds or removes one, a click on the background deselects all. In the outliner, a click selects a row,
  Ctrl + click adds or removes it, Shift + click selects the range from the last clicked row. The selection is shown
  **highlighted** (the rest dimmed), **isolated** (the rest transparent black) or as a **matte** (white, alpha =
  coverage), on every frame and in A and B alike (same objects). It applies to the Cryptomatte view shown, or,
  while the outliner is open, to the layer shown (the beauty…); the matte and isolated views work as the roto matte
  of the A / B overlay. **Copy** puts the selected names on the clipboard,
  comma-separated like Nuke's matte list.
- **Interface language on first install**: CheckMate now starts in the system language, French if Windows is in
  French and English otherwise (it used to always start in French). The choice is saved and can still be changed
  in Settings. Existing installs keep their language.

## [0.6.0]

- **External OCIO color config**: Settings > General > **Color config** offers, next to the built-in config
  (OpenColorIO's ACES studio config, ACES 2.0, still the default), the config named by the **OCIO environment
  variable** or a chosen **.ocio file** (OpenColorIO's built-in configs work too, e.g. `ocio://cg-config-latest`).
  Inputs, displays and views then come from that config. The choice applies at the next launch; if the config
  can't be read, CheckMate keeps the built-in one and shows the error in Settings.
- OpenColorIO 2.6 is built into the exe (no DLL to install) and also reads the built-in config, which is no longer
  pre-baked: same inputs, displays and views as before (including ACES 1.0 - SDR Video and sRGB), plus ADX10 /
  ADX16 and the display-encoded inputs (Rec.2100-PQ, Rec.2100-HLG, ST2084-P3-D65, sRGB - Display…). Launch takes
  about 0.2 s longer. Licenses of OpenColorIO and its dependencies are in `third-party-licenses.txt`, next to
  `CheckMate.exe`.
- **OCIO file rules** (`file_rules`): a file's input color space comes first from its metadata (EXR), then from
  the config's rules (file name or extension), then from CheckMate's usual rules (ACES container, primaries,
  video, default per type). The reason is still shown next to the input.
- **HDR and wide gamut videos**: a video's input follows its transfer and primaries (ffprobe): PQ → Rec.2100-PQ
  (or ST2084-P3-D65 for P3), HLG → Rec.2100-HLG, sRGB P3 → sRGB Encoded P3-D65, linear Rec.2020 / P3… ffprobe's
  transfer names ("bt2020-10", lower case) weren't recognized. Primaries the config has no match for (Rec.2020
  SDR) are reported in the reason. Videos are still decoded in 8 bits: a 10-bit PQ file may show banding.
- **Scopes in HDR / wide gamut**: on a PQ display the level scale is in nits (100, 203, 1000… nits), on an HLG
  display the 75 % reference white is marked; the vectorscope uses BT.2020 coefficients on Rec.2020 / Rec.2100
  displays; the share of the image outside the display range (HDR without tone mapping, out-of-gamut colors),
  clipped in the plots, is shown above the scopes.
- **Keyboard shortcuts** window: every shortcut is listed on its own line, grouped (Playback, View, Comparison,
  Annotations, General, Mouse). Shortcuts themselves are unchanged. In French, Shift is now written "Maj" in
  tooltips (e.g. Ctrl+Maj+C).
- **Scopes** are computed on the graphics card: with the scopes window open, playback no longer stutters, even
  on 4K EXR. Same sampling as before (512 × 720 points, about one pixel in 22 in 4K) and same look. The
  processor version stays as a fallback for graphics cards without compute shaders.

## [0.5.7]

- **Zebras**: touching the color correction no longer puts zebras on most of the image. The correction
  overwrote the highlight threshold of the zebras; they now look only at the file's values, whatever the
  correction.
- **Color correction**: infinite or NaN values (often the background of depth or position AOVs) are left
  untouched, and very large values no longer turn into NaN: such backgrounds no longer change colour as soon
  as a slider moves. Offset still lifts a black background, as in Nuke.
- **Copy** (Ctrl+C, Ctrl+Shift+C): the clipboard image is an opaque 8-bit PNG of at most 5 MB, so it can be
  pasted into Discord. A larger one (noisy 4K EXR...) is shrunk until it fits; the message gives the size.
  Settings > General > Clipboard copy: maximum weight (0.5 to 100 MB, or no limit) and maximum size (longest
  side: original, 3840, 2560, 1920, 1280 or 1024 px).
- **Annotations side by side**: shapes drawn on the B half land where they are drawn, and each half keeps its
  own annotations (no mirroring), in the viewer, the copy and the exports. A stroke stays in the half where it
  started. The B-half annotations are shown only in side by side; the other modes show the A ones.
- **Full-screen scrubbing**: in full screen, hold Ctrl and drag left or right to move through the shot. It
  stops at the first and last frames (no loop) and stops playback. A mini timeline with a vertical line at the
  current frame fades in at the bottom centre; it fades out after 1 s without moving or when playback resumes
  (Space). Dragging across the mini timeline's width goes through the whole shot.
- Drag and drop: a single image whose name doesn't end with a frame number (`canary_wharf_2k.exr`) now
  opens, as it does from the browser, instead of "Nothing readable in".

## [0.5.6]

- **Copy**: Ctrl+C now copies the viewport as it is on screen, zoom and pan included. Ctrl+Shift+C copies the
  displayed image at 100 %, whole, whatever the zoom (what Ctrl+C did before). The Copy button does either one:
  hold it (or right-click) to choose; the "1:1" icon is the image at 100 %.
- **Zebras** follow the input color space instead of linear 1.0: they mark the components clipped at its bounds
  (0 and 1 for sRGB / Rec.709 and 8-bit or video files, black to 1 for camera logs, up to 1.468 for ACEScct,
  0 to 65504 for linear EXRs), i.e. where information is lost. Clipped blacks now get their own cyan zebras,
  shown together with the highlight ones; two boxes in the button's right-click menu turn each kind on or off.
  Solid mode: fuchsia highlights, cyan blacks. The color correction no longer changes what the zebras mark.
- Toolbar: the previous / next annotated frame half-buttons are centered like the other buttons.
- New colour-picker and color-correction icons in the right toolbar (drawn by the maintainer).
- File > Open: the file dialog now lists Radiance `.hdr` images (they could already be opened from the browser
  and by drag and drop).

## [0.5.5]

- Installer: the `examples\` folder now holds a single example pipeline profile (`example_other_studio.json`);
  `example_pipeline_profile.json`, an exact copy of it, is removed.

- **Updates without a GitHub token**: the repository is public, so checking for and downloading updates and dev
  builds works without an account. The "GitHub token" field is gone from Settings, and an already-saved token is
  erased from the Windows Credential Manager at launch (it can also be revoked on GitHub).
- **Dev builds**: now published in the "dev-builds" GitHub pre-release instead of Actions artifacts, and available
  as long as the PR is open (no more 14-day limit). Copies already downloaded still launch; "Update and launch"
  replaces them with the published build.
- **Pipeline**: the default profile is now called **CheckMate** (instead of MTC). An already-saved MTC profile is
  picked up automatically under that name, with its changes, and stays the active profile.
- Placeholder text of the browser's root field replaced by a generic path.
- Installer: the example pipeline profiles are now installed in `examples\` (was `exemples\`), and the user guide
  ships in English and French (`docs\usage.md`, `docs\usage.fr.md`).

## [0.5.3]

- **Scopes**: new button below the color picker. It opens a DaVinci Resolve-style window with RGB parade, waveform, vectorscope (75 % targets, skin tone line) and histogram, on 1, 2 or 4 panels (each panel's menu picks the scope). They read the displayed image (B in B mode, otherwise A), after color conversion and correction, in 0-1023 levels.
- The show / hide annotations button moved above the Undo button.
- **Annotation toolbar**: the Text tool joins the Rectangle / Ellipse / Arrow button (long click or right-click to choose; T is still the shortcut). Previous / next annotated frame on a single row, as two half-buttons. Right-click (or long click) on the trash: "Delete all annotations" of the version, with its own icon and a confirmation (note and status are kept). Annotation color is chosen from a 30-color palette.
- **Color correction**: a small button on each row resets that setting alone to its default; the bottom button is called "Reset all".
- **ACES 1.0 and sRGB views**: the "ACES 1.0 - SDR Video" view (Nuke's with the ACES 1.3 config) is available on SDR displays (sRGB, Display P3, Rec.1886, Gamma 2.2 / 2.6), next to ACES 2.0. Measured difference from OCIO: under one level out of 255 for 99 % of pixels. New "sRGB" view on the sRGB display: sRGB curve applied directly to linear values, no tone mapping or primaries change (the nuke-default config's sRGB view). The chosen view is remembered.
- English interface: the copy window after a drag to Explorer ("Media to copy", drop folder) and two messages were still in French.

## [0.5.2]

- **In-app updates**: at launch CheckMate checks GitHub for a newer version; if there is one, a "⬆ CheckMate X.Y.Z available" button appears on the right of the menu bar. The Update window shows the release notes, downloads the installer (checksum verified) and, on "Install and restart", closes CheckMate, installs and restarts it. Also via **Help > Check for updates…**.
- Since the repository is private, everyone enters their **GitHub token** in Settings > General > Updates ("fine-grained" token, read-only on the repository); it is stored in the Windows Credential Manager. In the same section: check at launch (on by default) and **"Also offer pre-releases (beta)"**.
- **Dev builds**: **Help > Dev builds…** lists the PRs that have a Windows build (`dev-build` label on GitHub), with branch, commit and date. **Download and launch** runs that build next to the installed version, which is left untouched; the copy stays on the machine for later. A dev build shows its branch and commit in its title. The GitHub token also needs the "Actions: read" permission.
- Installer: `/RELAUNCH` option (restarts CheckMate after installing); in silent mode, it waits up to 30 s for CheckMate to close.

## [0.5.1]

- **Full-screen viewer**: button on the right of the bar above the viewer, or **Ctrl+F**. The window goes full screen and only the image remains (menus, browser, notes, bars hidden); keyboard shortcuts stay active. To exit: Ctrl+F, Esc, or the button that appears when the mouse nears the top of the screen.
- **Zebras**: new button below the color picker. It marks areas where a value is above 1 (linear image value, after color correction) with animated stripes. Right-click the button: animated zebras or solid fuchsia.
- **Color correction**: new button above the color picker. Its window sets saturation, contrast, gamma, gain, offset and tint (green ↔ magenta), on A, B or both (checkboxes), with a Reset button. Button off: settings are kept but no longer applied; back on, they return. Image copy (Ctrl+C) follows the display, and video export offers an "Apply colour correction" checkbox.
- **.hdr images** (Radiance) read like the other images, as float; default color input Linear Rec.709 (sRGB).
- **Pipeline**: new "edit_cut" department (free layout: all its sub-folders are read), also added to the already-saved MTC profile. At first launch, all departments are ticked in the filter (flame is no longer unticked by default), and a department added to the profile arrives ticked. The sample shot in "Test the naming" is "shot_0120".
- **Annotations**: a media file dropped in place of A still showed the previous media's annotations when both came from the same folder. Each dropped file now has its own annotations and note.
- **Ctrl+C** copies the displayed image to the clipboard (like the Copy button), except when typing in a text field.

## [0.5.0]

- **Installer**: CheckMate now ships as an installer, `CheckMate_vX.Y.Z_Setup.exe`, instead of a zip. It installs for the current user only, without admin rights (`%LOCALAPPDATA%\Programs\CheckMate`), offers Start menu and Desktop shortcuts, updates over an existing install and uninstalls from "Installed apps". Settings, annotations and profiles (`%APPDATA%\CheckMate`) are kept. Silent install available (`/S`, see the README).
- `CheckMate.bat` and the `source\` folder are no longer shipped (sources remain attached to each GitHub Release). An old unzipped install can be deleted after installing: its settings are picked up, they live in `%APPDATA%\CheckMate`.
- **Video export, black bars**: "Remove black bars at top and bottom" checkbox. CheckMate looks for fully black rows at the top and bottom (start, middle and end of the range; A and B in side by side) and reduces the exported height. Half and Custom sizes follow the new resolution. If the image has no bars, a message says so: the black around the preview is not exported (the preview now has a border showing the image edge).
- **Video export, sound without re-encoding**: "Same as source" copies the sound track as is. If the format doesn't accept it (e.g. PCM in an MP4), the option is greyed out and the sound is re-encoded.
- **Video export, soundtrack choice**: with A + B, if both media have sound, choose A's or B's.

## [0.4.11]

- **Comparison mode kept**: loading a media file in B (Ctrl + double-click, B menu, ↑ ↓ arrows, drop on the B frame, B button) keeps the current mode, e.g. Difference. If B had been removed or failed to load, the previous comparison mode comes back instead of switching to Split.
- **Status line**: cache and memory stay whole on the far right even when the window is narrow; the loading info is what gets shortened.

## [0.4.10]

- **Metadata**: the window takes about 80 % of the window height, with a scroll bar (it was shrunk to 2 or 3 lines when there was a lot of metadata).
- **A key**: cycles RGB → A → checkerboard to view A → RGB.

## [0.4.9]

- **New logo** (SVG v9), also in the CheckMate.exe file icon.
- The R G B A buttons are replaced by a **drop-down menu**: RGB, R, G, B, A and **Checkerboard to view A** (the RGB image over a checkerboard, as in Photoshop, to see transparency).
- The menu goes back to **RGB at each launch**. The A key still toggles between RGB and A.

## [0.4.8]

- **Shortcuts window** movable and resizable (with scrolling). It also explains the long click on notched icons and drag and drop.
- **A key**: toggles between the image (RGB) and the alpha alone. The annotation arrow moves to the **W** key.
- **New application icon** (supplied SVG logo, transparency kept, .ico from 16 to 256 px) and **new video export icon**.
- **Drag and drop on A**: a media file dropped on the header's A frame replaces A and keeps B (same logic as the B frame). Dropped elsewhere, it replaces everything as before.

## [0.4.7]

- The **R G B A** buttons are grouped in a bar of joined buttons (a single frame), separated from the comparison buttons by a gap.

## [0.4.6]

- **Drag and drop on B**: a media file dropped on the header's B frame (even empty, "(none)") opens in B and A stays. While hovering, the B area is highlighted. With no A loaded, the media opens in A as before.
- **R, G, B, A buttons** at the start of the comparison bar: show only the enabled channels, on A and B. A single channel is shown in greyscale; none enabled = normal image.
- **Shift + double-click** in the browser: replaces A and keeps B (a plain double-click still loads in A and clears B). Also in the right-click menu.
- **Hand icon** redrawn: white outline, in the style of the square and circle buttons.
- **Arrow** grouped with the square and circle in the same button (long press to choose; W key).
- **Dragging a multi-media version to Explorer**: the media is now chosen after the drop, in a CheckMate window, then the copy goes to the Explorer folder where it was dropped (or the desktop), with Windows' progress window. If the folder isn't recognized, CheckMate asks where to copy. A single-media version drags as before.

## [0.4.5]

- **Floating window titles** (Settings, Video export, Shortcuts…) more readable: darker title bar, lighter bold text.
- **Video export**:
  - the source is chosen with two A and B buttons, like those of the slot row: A only, B only, or both on for an A + B comparison (the comparison mode choice only appears with both);
  - the "Start here" and "End here" buttons become [ and ];
  - the size is chosen from a menu (Original, Half, Custom); the resolution field only appears with Custom;
  - the output file name follows the chosen source until it's edited by hand.

## [0.4.4]

- **The interface no longer freezes during server access**: the project scan, opening a version (image list, EXR header, ffprobe) and the Metadata panel run in the background. During playback, metadata is no longer re-read. Only restoring the session at startup is still done in one block.
- **Movies**: a single ffprobe call per movie instead of two (154 → 72 ms), and YUV → RGB conversion runs on the GPU instead of the CPU (18 ms per 4K image freed). If the GPU can't, CheckMate falls back to the old path.
- **EXRs without alpha** kept as RGB in the cache: 25 % less memory and faster loading (48 4K images: 3.1 s / 3.0 GB → 1.2 s / 2.3 GB).

## [0.4.3]

- **EXR loading 2× faster**: 48 4K images cached in 1.6 s instead of 3.2 to 3.5 s (4 cores). Pixel reordering and the alpha test were rewritten (bit-identical result).
- **Instant color picker** on half-float EXRs and 8-bit images: values are read from the cache, without re-reading the file from the server. For 32-bit EXRs, one re-read at a time, and at most 2 images kept (instead of 4 of 133 MB in 4K, plus one re-read per image during playback).
- **Better memory control**: the working memory of the cache readers (file read, decoded planes) is limited to a quarter of the cache budget. Before, it added up without limit (up to 2.5 GB on a 16-core machine in 4K).

## [0.4.2]

- **Long QuickTimes**: a movie larger than the cache is no longer re-decoded from the start in a loop. Only the images around the playhead are decoded, and ffmpeg seeks directly to the right place (20 s of playback of a too-large 1080p movie: 600 images decoded instead of 4,325).
- **Damaged files**: an image or video with absurd dimensions (over 32,768 px per side or a 16K × 8K area) is rejected with a message, instead of crashing CheckMate.
- **Pipeline profile**: the sub-folder depth read in a version is now actually applied (before, the scan always read 2 levels).
- **8-bit TIFF**: direct decoding, about 4× faster.
- The `source` folder now also contains `assets` (color table, icons): the source builds on its own.

## [0.4.1]

- **Resizable export window** (bottom-right corner): the preview and the mini-timeline grow with it.
- **Export frame rate**: same input as the player, a free field + the 23.976 / 24 / 25 / 30 / 50 / 60 drop-down (23.976 is written exactly as 24000/1001 in the file).
- End of export: the "Open folder" button is no longer cut off (the exported file name shows next to it, full path on hover).
- **Clear in / out**: small ✕ button just right of "in … · out …" in the bottom bar (visible when an in or out is set). Shortcut: Alt+X.

## [0.4.0]

- **New button section** below TC (after a separator line): Copy and Export.
- **Copy**: puts the displayed image on the clipboard, as on screen: comparison mode (A, B, split, side by side, difference, overlay), annotations (if shown) and frame number label (e.g. 33 and 34 / 89, or the timecode if TC is on). Then paste straight into an email, Teams, Slack, Photoshop…
- **Export**: opens the video export window, with a preview of the chosen frame.
  - Source: A, B, or A + B with the wanted comparison mode (split, side by side, difference, overlay), with the player's settings.
  - Size: original, half or custom (aspect locked or not).
  - Frame rate: the player's by default, editable.
  - Format: MP4 H.264 (CRF quality, speed preset, 4:2:0 or 4:4:4), ProRes 422 HQ or ProRes 4444. Colors in Rec.709.
  - Range: the whole shot, or trim the start and end by dragging the mini-timeline's yellow handles ("Start here", "End here", "Player In / Out" buttons).
  - Burn-ins: annotations, frame number / timecode.
  - Sound: yes / no, with the codec (MP4: AAC or MP3 and bitrate; MOV: 24-bit PCM, 16-bit PCM or AAC). Sound is taken from the source movie, aligned to the chosen range.
  - Export runs in the background with a progress bar and a Cancel button; at the end, "Open folder".
- Bundled ffmpeg replaced by a build that includes the H.264 encoder (x264); its license (GPL) is in the ffmpeg folder.

## [0.3.13]

- **Filter menu**: "Select all" becomes "All"; separator lines below the title and before the All / None buttons.
- **"flame" department** added to the MTC profile, unticked by default in the filter (it can be ticked; the choice is then kept).
- **MTC profile editable** in Settings > Pipeline (only its name stays fixed). "Restore default configuration" button to go back to the original profile after a mistake (then Apply).
- **More readable settings**: each label is aligned with the top of its setting, on its first line, and settings are more spaced out.

## [0.3.12]

- **Filter button**: same height as the A button (the filter field too), with the small triangle that signals the right-click. The departments menu stays open while ticking / unticking; it closes when clicking outside.
- **Dragging a version to Explorer**: dragging a browser version out of the window and dropping it in an Explorer folder copies the media.
  - If the version contains several media (EXR, JPG sequence, MOV, MP4…), a small list appears next to the row during the drag: hover the wanted media, then leave the window.
  - An image sequence is copied into a folder named after the version (_exr, _jpg… suffix if the version has several sequences), with all its images. A movie is copied as is.
  - The copy is done by Explorer, with its progress window.

## [0.3.11]

- **Timecode**: right-click "TC" to choose "Media timecode (metadata)" or "From 00:00:00:00 (shot start)". The choice is remembered.
- **Copy A to B**: drag the green A button onto the B button. B gets the same version, sequence, AOV, Input, View and pixel ratio as A (switches to wipe mode if A alone was shown).
- **Rectangle / ellipse**: a single button in the right-hand bar, rectangle by default. Holding the click (or right-click) opens the choice; the small triangle at the top right signals that menu. R and E on the keyboard still work.
- **i button**: hold the click (or right-click) to choose "General info" or "Metadata". Metadata shows in a window of the same style: all EXR attributes of the displayed image (all parts), or everything ffprobe gives for a QuickTime (container, tracks, tags).

## [0.3.10]

- **Settings**: explanation texts are brighter, so readable.
- **H key in three steps**: 1st press, plate info (top right) is hidden but the frame number stays; 2nd press, everything is hidden; 3rd press, everything comes back.
- **Right-hand toolbar**: separator lines between the annotation tools, the undo / delete / annotated frames block, and the bottom tools.
- **"TC" button** (at the bottom of the bar): replaces the large frame number at the top left with an HH:MM:SS:FF timecode. It's the media's if it has one (EXR timeCode attribute, QuickTime timecode), otherwise it starts at 00:00:00:00 on the shot's first frame. The small counter (e.g. 25 / 43) doesn't change. The choice is remembered.

## [0.3.9]

- **"ContactSheet" AOV**: for EXRs, the first entry of the AOV menu shows a mosaic of all the image's layers (like Nuke's LayerContactSheet), with each AOV's name at the top left of its thumbnail. The mosaic keeps the image size; layers are laid out left to right then top to bottom, in menu order. Data AOVs (depth, normals…) are shown as is, with the main layer's color conversion.

## [0.3.8]

- **Still image versus a video**: when a slot holds a single image (a PNG, a JPG…) and the other a video or a sequence, the still is shown on every frame (before: only on the first, otherwise "OUT OF RANGE"). If the still is in A, the timeline takes B's duration.
- **"Wait for cache"** moves to Settings > General > Playback, ticked by default, with an explanation: ticked, every frame is seen (playback waits for frames not yet loaded); unticked, playback stays real-time and skips frames not yet loaded. The choice is remembered.
- **Sound button**: speaker icon; a click mutes and the icon becomes a crossed-out speaker.

## [0.3.7]

- **Sound**: QuickTimes with a sound track play with sound (Windows' default sound output). In the bottom bar: "♪ Sound" button to mute / unmute, choice of A's or B's track when both have one, volume. Sound is synced to the image; it stops on pause, while waiting for the cache, in reverse playback (ping-pong) and when the chosen frame rate isn't the movie's.
- **Playback mode**: the "Loop" checkbox becomes a No loop / Loop (default) / Ping-pong menu. The choice is remembered.
- **Info button** (below the color picker, right-hand bar): transparent black window attached to the button with, for A and B: name, folder, resolution (and pixel ratio), codec, pixel format, frame rate, frame count, duration in seconds, bitrate, size, sound track (codec, sample rate, channels, bitrate, duration).
- **Slot bar**: the Input and View menus show their full text as long as A and B fit on one line; they only shrink as much as needed to keep B from wrapping.
- **Right-click in the browser**: "Open folder" opens Windows Explorer (with the file selected for a single media) instead of opening the media; "Copy path" copies the folder path, without the file name.

## [0.3.6]

- **QuickTime: 2 to 2.7× less memory.** Video frames are kept in the cache as they come out of the file (8-bit YUV, with the original chroma subsampling: 4:2:0 for H.264, 4:2:2 for ProRes 422) instead of being converted to RGBA. Conversion to RGB happens at display time (about 4 ms per HD image). At 1920×1080: 8.3 MB per frame before, 4.1 MB in ProRes 422, 3.1 MB in H.264. Videos with alpha (ProRes 4444 with alpha…) stay RGBA.
- **Never deeper than the source**: video → 8-bit; JPG, 8-bit PNG and now 8-bit TIFF → 8-bit (8-bit TIFFs were loaded as half float, 2× too much); half EXR → half; 16-bit PNG / TIFF and 32-bit float EXR → half (16-bit). The "8-bit cache" setting can bring EXRs down further to 8-bit.

## [0.3.5]

- **Drag and drop** into the window: a media file (sequence image, QuickTime) or an image folder opens in A; dropping two items at once opens the second in B (side by side); a project folder (with no images directly inside) becomes the project browser root. A blue frame shows what will happen while hovering.
- **Color picker (P)**: a circular loupe follows the pointer (17 file pixels magnified, target pixel framed) and values show below the circle: coordinates, source value, displayed value. It works on both halves in side by side and split; in overlay and difference, A's and B's values are given together.
- The "Browser" panel is called "Project browser" (View menu).

## [0.3.4]

- The **layout is kept** between launches: window size and position (or full screen), Browser / Notes panels shown or hidden and their width, annotation tools, on-screen info, expanded shots and collapsed departments in the browser. It's saved continuously, so it's kept even if the app is closed abruptly.

## [0.3.3]

- More compact A / B bars: the **View** and **Input** menus are narrower (text truncated, full name when hovering the list), so A and B fit on one line.
- The pixel ratio menu is called **Pxl** ("pixel ratio" at the top of the list); the HUD shows "Pxl 2".

## [0.3.2]

- **Anamorphic media**: the pixel aspect ratio is read from metadata (EXR `pixelAspectRatio`, QuickTime `sample_aspect_ratio`) and the image is desqueezed on display. Each slot's compact **PAR** menu (A and B separately) can force it: Auto, 1, 1.25, 1.33, 1.5, 1.8, 2 or a free value. A forced value shows in orange and is remembered for that media. The HUD shows "PAR 2". Comparisons, the color picker (file coordinates), annotations and export follow the same space. If B doesn't have A's proportions, it's centered without distortion.
- **Validating an orange version**: right-click > "✓ Validate (ignore the warning)" turns it green (range different from the previous version, missing frames…). "Cancel validation" turns it orange again. The choice is kept after closing the app.
- **AOV matte overlay**: when A is RGBA and B is on an AOV (embedded matte), the matte is taken from B automatically and laid over A. The **A / B** buttons next to "Matte:" choose which slot carries the matte.

## [0.3.1]

- The **Display** choice (monitor type) moved to **Settings > General**: it no longer takes room in the A/B bar.
- The default pipeline profile is now called **MTC**.
- The **Settings** window is floating: movable, resizable, fixed size when opened, it no longer changes size when switching tabs. Ctrl+, opens the General tab.
- New **Language** setting (French by default, English): the whole interface is translated immediately.

## [0.3.0]

- **Settings** (File > Settings…, Ctrl+,) with two tabs: Cache and Pipeline.
- **8-bit cache** (Settings > Cache, or Cache menu): EXRs are kept already converted for the display, about half the memory per image. In return, changing Input / View / Display reloads the images and loading needs more computation. Float mode stays the default.
- **Pipeline** (Settings > Pipeline): the folder tree, departments and version naming are described by a *profile*, editable without touching the program (see "Pipeline profiles" in the user guide). The built-in "CheckMate (default)" profile reproduces the current behavior.

## [0.2.4]

- On-screen info: the A / B lines no longer show color spaces (resolution and name only).
- A and B version menus: only departments ticked in the browser filter are listed (A's department is always listed).
- When idle, the interface no longer redraws continuously (CPU and GPU freed).

## [0.2.3]

- Header: the A, B and Display frames have exactly the same height and are aligned; the A / B buttons have the same height as the frames.

## [0.2.2]

- The comparison buttons are aligned with the viewer's left edge.
- Header: green frame around the A block, blue around the B block, grey around the display (like the A / B buttons). If the window is too narrow, blocks wrap instead of being cut.

## [0.2.1]

- TIFF: reads 32-bit float sequences (and 16-bit, grey, RGBA, CMYK, separate planes). Float TIFFs are read as ACEScg by default, like EXRs.
- The department filter also hides "ia".
- On a crash: a message is shown and the details are written to `%APPDATA%\CheckMate\crash.log`; the `%APPDATA%\CheckMate\checkmate.log` log keeps errors (unreadable images, GPU…). Send them if a problem recurs.

## [0.2.0]

Complete rewrite in **Rust**: a single `CheckMate.exe` program, no Python, no installation.

- **GPU display**: color conversion (OCIO / ACES 2.0), split, difference, roto overlay, side by side and zoom are computed on the GPU. Changing Input / View / Display no longer reloads the cache.
- **Half-float cache**: images are kept as read (EXR as 16-bit float), color is applied at display time.
- **Faster EXR reading** (one reader per CPU core, low priority to keep the interface smooth).
- **Color**: the ACES studio OCIO config (ACES 2.0) is pre-baked and embedded in the exe (no .ocio file to install). Loading an external OCIO config no longer exists in this version.
- **Annotations, notes and statuses** from 0.1 are picked up as is (same `%APPDATA%\CheckMate` folder).
- If you unzip over 0.1 (Python), the old files (`.venv`, `checkmate\`, `run_checkmate.py`, `requirements.txt`, `build_exe.bat`) are no longer used: you can delete them.
