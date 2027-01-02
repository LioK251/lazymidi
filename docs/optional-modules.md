# Optional modules

Discord presence, Transposer and Converter can be enabled independently in
Settings. Musical input runs independently of these modules.

## Discord

Settings → Discord Rich Presence and Show Get Button default on. The application
ID is `1558322430781563022`; Get points to https://github.com/LioK251/lazymidi.
Enable activity sharing in Discord. Presence reports Ready or connected active
sources, never song names, media links, history or paths. Discord absence is a
status, not a musical-input error. The worker retries at five-second intervals.
The application picture is managed in Discord's Developer Portal; use
`src-tauri/icons/icon.png` (512 × 512). No Discord account credentials are stored.

## Transposer

The tab defaults visible, while transpose output starts Paused each launch.
Configure a sequence of whole numbers from −50 to +50 and assign the game's
transpose Up/Down keys. Those keys must differ from generated notes, pedals,
velocity commands and global shortcut keys. Global Next, Previous and
Pause/Resume bindings use Tauri shortcut syntax, for example `Ctrl+Shift+F9`.
Bindings are initially unassigned; registration conflicts appear as errors.
Shortcuts are registered only while Float monitor is visible and not minimized.
Closing, minimizing or disabling the monitor pauses Transposer and cancels
pending transpose output. Opening or restoring the monitor starts Transposer
automatically when both game keys are assigned. The Pause/Resume shortcut
remains available. The monitor starts at 260 × 130 and remembers its size,
down to 224 × 110. It shows the values and Previous and Next buttons.

With detection off, start the game at transpose 0. Opening the monitor applies
the selected sequence entry before Next/Previous advance. Selecting a
sequence button only selects an editor position. Perform changes using global
shortcuts or Float monitor while the game is foreground. Next/Previous wrap,
and send only the difference from the tracked current value. This controls
the game; it does not transpose internal notes or change analog Shift Amount.

**Settings → Transposer Tab → Detect In-Game Transposition** is off by default.
Enable it and choose **Apply Settings**. LazyMIDI reads the blue Visual Pianos
display when you open or resume the monitor, use Next or Previous, or switch
sheets while the monitor is active. LazyMIDI requests keyboard focus for
the running game. On Windows it puts Roblox back behind the windows covering
it. Leave the blue display visible to avoid the Windows capture border.
When another window covers the display, Windows may show a colored outline
while LazyMIDI reads the game behind that window. Your keystrokes then go
to Roblox, even if another app is visible on top. Click that app before typing.
If multiple games are open, select one first.

Each tap advances the selection immediately. If several taps arrive while
a change is in progress, the next keys take you straight to the latest step.
A fresh reading that matches the last confirmed display can start a step
immediately. Changed values and checks after output require two fresh
matching reads. For example, −4 in the game and +2 in the
sheet sends six Up presses. LazyMIDI sends the full difference without stopping
at zero or between keyboard batches. It then reads the game again and
corrects any missed presses. It stops
when the game reaches the target, stops responding, or moves in an unexpected
direction. A piano can have a narrower range than the sheet editor.
LazyMIDI automatically checks again if a frame is
missing or the value changes. If it still cannot confirm a value, or if focus
changes, it pauses silently without sending transpose keys.

The first read searches the game window. Later reads check the cached area first.
**Select Display Area** previews the running game without switching away from Settings.
When the reader finds a panel, it highlights it and shows its value. Otherwise,
drag around the entire blue display, including Transposition and Volume.
Check the enlarged crop, drag the box to move it or drag its corner to resize.
With the preview selected, arrow keys move one pixel and Shift + arrows resize.
**Refresh Preview** takes a new snapshot. Choose **Use Area**, then **Apply Settings**.
The reader checks the value again before correcting missed presses.
**Reset Area** restores automatic search. Only the manual coordinates are saved.
Captures stay in memory on your computer. macOS requires Screen Recording access.
Linux needs an X11 or XWayland game window with detectable foreground status.

The keyboard worker delivers ordered down/up pairs without fixed waits, in batches
of up to eight pulses, servicing music and cancellation between batches. Windows
uses native batching. The requested target appears while delivery is pending;
confirmed progress is tracked separately. Cancelling, Panic or partial output failure pauses
transposition and marks tracking unknown. With detection off, reset the game
transpose to 0 before resuming. Restart lazymidi at game value 0 after changing
it manually. With detection on, Resume reads the game again. OS delivery alone
cannot confirm whether a game accepted a command.
Profile sequence/bindings survive duplication and import/export; armed state
and tracked current value do not.

Windows mock-output comparison (10 jobs of 20 pulses, debug build): fixed waits
took 602.601 ms median / 610.639 ms p95 to finish; bounded immediate pairs took
0.007 ms median / 0.154 ms p95. First-send median was 0.017 ms before and 0.002 ms
after. This isolates worker scheduling, not native delivery or Roblox reception.
The monitor's pending target and toolbar transfer were checked in a browser fixture;
live game timing and focus behavior still need a hardware check.

Editing fields, mapping and dialogs suspend performance shortcuts. Hiding the
tab unregisters them, disarms output and closes both overlays. Feature-only
settings changes preserve Analog and MIDI → QWERTY switches; musical mapping
Apply still intentionally disarms QWERTY output.

Float monitor is non-focusable. Float sheet accepts UTF-8 text, PNG, JPEG and
WebP, including generated converter sheets. In **QWERTY**, choose **Export**
next to **Copy** to save the entire text sheet as a PNG. **Colors** and **Center**
apply to the image. Zoom and scrolling control the on-screen view. Opacity and
stay-on-top apply to the viewer window. The app saves window geometry on close
and restores it onto an available monitor. Windows non-activating behavior still
needs a live game check; macOS fullscreen and Linux compositor behavior vary.
Global shortcuts use the Windows/macOS/X11 backend; native Wayland is unsupported.

## Converter

Enable **Convert Tab** in **Settings → Modules** and choose **Apply Settings**.
Your library, MIDI imports, QWERTY sheets, Piano notation and the visualizer
are available as soon as the tab opens. Previous library files, history,
settings, SoundFonts and backgrounds use the same storage locations.

### Upgrading from 0.2.3

The update leaves the old Python/PyTorch environment on disk. To transcribe audio
in 0.2.4, choose **Set up audio conversion** or **Set up media links** once to
download the new ONNX model and runtime. The library and sheet tools work before setup.

If you used **Install Converter** in 0.2.3 and want the disk space back, first
check a conversion in 0.2.4 and save any custom model weights and configuration
you placed in the old environment. With 0.2.3 closed, you can remove its packs
from `converter/runtimes/` in the app’s local data folder. On Windows, paste
`%LOCALAPPDATA%\app.lazymidi.desktop\converter\runtimes` into File Explorer.
Keep `converter/data/` for your library and `converter/native/` for 0.2.4.
If you chose **Use existing converter environment**, that Python installation
stays in the location you selected and may also serve other applications.

### Local audio or video

Open **Convert → Local file** and choose **Set up audio conversion**. On a
fresh installation this prepares the recommended CPU device. LazyMIDI downloads
TuesdayCrowd’s ONNX export of Yujia Yan’s Transkun model from a fixed Hugging Face
revision. Setup checks the size and SHA-256 of all seven files, including the MIT
license. It also downloads Microsoft’s ONNX Runtime and runs a short transcription
on your device. Once setup finishes, choose your audio or video file. Local
conversion works offline and keeps your recording on your computer. You can
cancel setup or retry it in Convert. [Exact model revision](https://huggingface.co/TuesdayCrowd/transkun-onnx/blob/b44598166715a50d863973a8ecbbdbbb392f08d6/README.md)

### Media links

Open **Convert → Media link → Set up media links** for YouTube, TikTok or
Discord attachments. You can run setup before pasting a URL. It reuses
the transcription model already set up on your CPU or GPU, including a custom
model, and any yt-dlp downloader already set up in lazymidi. On a fresh
installation it prepares CPU transcription and installs the stable downloader.
For sites that need JavaScript, setup uses an available runtime or installs a
private copy of Deno. Once setup finishes, paste the media link and submit it.

For MuseScore, paste a score link with a downloadable MIDI to import it
immediately. If the download is available through the browser, use the
extension’s **Download MIDI to lazymidi** button. You can also download the
MIDI yourself and choose **Import MIDI**. [Extension setup](../extension/README.md)

If a site changes and downloading fails, choose **Update link tools** on
the failed job and submit the link again. You can also update from
**Convert → Media link → Advanced options**. This refreshes the current yt-dlp release channel and
the JavaScript helper managed by lazymidi. System installations of Deno,
Node.js, QuickJS or Bun can also supply JavaScript. [yt-dlp](https://github.com/yt-dlp/yt-dlp)

If YouTube asks you to sign in to confirm you’re not a bot, open
**Convert → Media link → Advanced options** under **YouTube cookies**. Choose
**Import cookies.txt…** to import a Netscape `cookies.txt` file, **Open
cookies.txt** to open the saved file directly in your default text editor, or
**Clear cookies.txt** to remove it. Failed jobs that hit a YouTube bot check
also show recovery guidance and a direct cookies action.

### Advanced options

Expand **Advanced options** in **Convert** to choose a **Preferred device**,
set up a device or restore its standard model. Under **Media link**, the same
section lets you switch between stable and nightly downloader releases and
manage YouTube cookies. The device preference saves immediately and applies to
local and browser jobs.

| Platform | Supported devices |
| --- | --- |
| Windows x64 and Linux x64 | CPU, NVIDIA CUDA |
| Apple Silicon | CPU, Apple Core ML |
| Intel Mac | CPU |

CUDA needs a compatible NVIDIA GPU and driver. If the first GPU check fails,
setup can download the matching CUDA and cuDNN libraries into the app’s
component directory. The Linux AppImage uses system `xz` for NVIDIA setup and
`unzip` for the managed JavaScript helper. The Debian package declares both
dependencies. [ONNX Runtime execution providers](https://onnxruntime.ai/docs/execution-providers/)

#### Use a custom ONNX model

In **Advanced options**, select the device you want to configure and choose
**Use custom model folder…**. Select a compatible export containing
`transkun.onnx`, `transkun-heads.onnx`, `params.json`, `symbols.i32`,
`freq2mels.f32` and `windows.f32`. You can use this folder on the first setup.
The app installs the device runtime if needed, copies the assets and selects
the custom model for that device after a successful check. To switch back,
restore the standard model for that device in **Advanced options**.

### Conversion and library

Convert opens with **Media link** selected. Use **Local file** for audio/video or **Media link** for supported YouTube,
TikTok, Discord attachment and MuseScore score links. The browser extension can
queue up to eight outstanding jobs and show each job in its popup. One job
runs at a time. Cancel removes a waiting job immediately or stops the active
job. Completed files remain in the library.

When the saved device is unavailable, the app prefers an installed CPU model,
then another available device. If a GPU job fails, **Use CPU for retry** selects
an installed CPU model. Submit the file or link again to retry.

**Import MIDI** opens an existing MIDI file. **Import MIDI folder**
copies an old converter library or a folder of MIDI files. Originals remain
untouched; name collisions keep both versions, and repeated imports skip
identical copies. Linked files and browser cookies are excluded.

Library pages contain up to 24 songs. Search has its own page position;
clearing it restores the browsing page. Deleting files clamps that page to the
remaining results. Stored filenames stay unchanged; displayed names hide the
legacy `_transkun` suffix, while exports use `_lazymidi`.

### Piano notation

Choose **Sheet** on a Library card, then **Float** if it opens inside Convert.
The floating viewer's **QWERTY** and **Piano** buttons switch formats in the same
window. Piano opens in the classic Continuous layout. Choose **View → Layout →
A4 pages** for numbered portrait pages with Fit width and Fit page. The
viewer remembers your choice. The title bar shows the song name in both
formats. The Piano score itself shows the title and credit only on export. Scroll over the speaker or volume slider to adjust playback
volume in Piano and Visualizer. Scroll over the score to move through it.
The page arrows move between pages. The measure number helps you keep your place. Click a note, rest or
bar to jump there while playing or paused. Follow keeps both staves visible
when they fit in the window.
Manual scrolling turns Follow off. Closing, minimizing, replacing the
score or opening another player pauses the previous playback.

Piano and Visualizer share the selected SoundFont. Closing either window keeps
its font loaded until the app exits, as does switching sheets or songs. Each
viewer initializes its own audio engine on first use.

**Settings → Modules → Show Piano Button** defaults on. Turn it off and apply
settings to hide Piano in Convert and the floating viewer. Library cards keep
the same compact Sheet, Export and × row either way. An already loaded score stays open.

Use **Tracks & rhythm** to select tracks, change the staff split or choose finer
rhythm detail. **Readable (adaptive)** is the default. It chooses a rhythmic
grid for the passage, groups nearby chord attacks and simplifies releases.
For a fixed level of detail choose Clean, Standard or Detailed. One source
track can contain notes for both staves. LazyMIDI keeps named left and right
parts. At the default C4 split it also checks whether unnamed tracks or
channels form two playable parts. It compares their ranges and how they move
while playing together. When the parts are clear, each stays on its original
staff through crossings. This also works for locally imported MuseScore MIDI.

For parts without a hand assignment, including single-track audio conversions,
LazyMIDI follows each melodic line and considers the tempo, held keys and
chord spans. A free hand can take a fast leap. Two hands can follow parallel
octaves or trade phrases in different registers. The score, note colors, mute
controls, animation and split MIDI all use the same assignments.
A custom split applies to unnamed tracks and is saved for this MIDI. Manual
corrections take priority. Each staff keeps its own straight or triplet rhythm.
Sustained register changes choose a suitable clef. Eighth-note triplets in 4/4
use six-note beams across each half-bar when the passage is continuous.
Notation groups chords, simplifies short releases into staccato
notes and estimates a key when none was stored. For regular transcriptions with
a placeholder MIDI clock, it estimates the written rhythm and tempo as well.
Playback retains the selected tracks' original timing,
velocities and pedals. QWERTY retains Auto, Multi, Manual and Original transpose
modes and editable transpose headings. In **Manual**, click two notes or drag
between them to select a range in the Convert preview or Sheet Viewer. Each chord
counts as one endpoint. Type a value beside the last note you selected and
press **Enter** or **Apply**. **Escape** cancels the selection. Repeat to
transpose other passages independently. Editing a generated sheet's transpose
heading or an existing point in the Convert preview updates the notes as you
type.

Applied Manual edits are saved locally for MIDI sheets and imported VP text.
Reopen the same file and choose **Manual** to restore them. **Original** leaves
the edits saved. **Reset manual transposes** clears this song's edits after
confirmation. Older shared points can be brought into a MIDI sheet with
**Import legacy points**. The original text file stays intact. The viewer
reports notes moved by octaves after applying an edit.

Saved edits follow the file contents across renames. Identical copies share
edits and a replacement with different contents starts fresh. The local
records live in `converter/data/manual-transposes`. MIDI records include the
chord grouping used when the points were saved.

**Copy Transposes** copies the sequence as space-separated values. Float monitor
automatically loads the latest VP sheet's transpose headings when visible,
including edits from Convert and Sheet Viewer. A changed sequence replaces the
active profile's sequence and starts at its first step. A paused monitor shows
the selected step until resumed by shortcut or reopened. An armed monitor stays armed.
Use **Transposer** to open the monitor or explicitly restart the sequence.
While Transposer is armed, the Sheet Viewer follows the active
step of a matching sequence. You can scroll ahead with the mouse wheel.
The next step brings its heading to the top even if you've scrolled past it.
The game's transpose keys won't scroll the sheet while it's following.
After clicking the viewer, return focus to the game before playing.
Pausing leaves your reading position in place.
Use **View → Follow Transposer** to turn automatic scrolling off.

In **Settings → Modules**, find **Page Scroll Shortcuts** under **Convert Tab**.
This option starts off. Turn it on, record **Next Page** and optionally
**Previous Page**, then choose **Apply Settings**. The shortcuts work with
the Sheet Viewer open, even when the game has keyboard focus. Each press moves
one visible page in text, images or Piano. Text pages start on the first
unfinished line. Turning shortcuts off keeps the saved keys. Choose keys
separate from generated notes, pedals, velocity, transpose controls and shortcuts.
Minimizing or closing the viewer releases the shortcuts. If the OS cannot
register a global shortcut, use it while the sheet has focus. Manual scrolling
stops Piano playback following. In QWERTY mode the next active transpose heading
still aligns when Follow Transposer is on.

Notation is automatic; freely timed performances and dense arrangements may
need editing in a notation program. MIDI does not preserve the published score's
layout, fingerings or phrasing marks. Supported inputs are beat-based MIDI types
0 and 1, up to 8 MiB, 20,000 selected notes, 8,000 beats and 2,000 measures.
Source MIDI files remain unchanged.

In Piano, **Export → Export MusicXML** saves the currently displayed score,
including track, split and rhythm choices. Open it in MuseScore or another
notation editor for further editing. **Export → Print / Save PDF** prepares
an A4 score with the title and opens the system print dialog. Choose
a PDF destination there.
The song title is centered, long titles wrap, and **lazymidi** appears beneath.
MusicXML records lazymidi as the arranger. Printing pauses playback and leaves
the live viewer's zoom and layout unchanged. MusicXML import is not supported.

### Visualizer and browser extension

Song previews open a reusable visualizer window with Basic synth, imported SF2
fonts, appearance controls, hand assignment and video export. Closing the
window stops playback and keeps its loaded font cached until the app exits.
Use **Edit hands** to select a note near the playhead and assign it left or
right. Choose **Use original** or **Use estimate** to undo a correction.
These edits stay in `converter/data/piano-hands`
and update the open score, both players and video exports. **Left** and **Right**
mute individual hands. Muted notes and animated hands stay visible at 20%
opacity, and the camera keeps both hands in frame. Other instruments keep
playing. Use **Edit hands → Export split-hand MIDI** to save a copy with
separate hand tracks. The Library **Export** button still exports the
original MIDI. The app hides `_lazymidi` in song titles and keeps it in
filenames.

Open **Appearance → Themes** to choose a theme and toggle **Animated hands**
and **Camera movement** separately. Both start on in **Lumen**, the default
when no theme is saved. Turn off **Show clothing** for a hands-only view
that fades at the wrists. Each theme remembers these choices. The player
respects the system preference for reduced motion. WebGL 2 draws the 3D hands.
On devices without WebGL 2, the player draws a simpler version with the same
joint positions and timing. The hands wait over the opening keys until playback
starts. During rests, each hand relaxes and prepares for its next notes.
Fingers stay close to the keys during quiet runs, and the wrist lifts
and rebounds on accents. When velocities are nearly uniform, the player uses
rhythm, note lengths and pauses to shape each hand's movement.
Fingers can release independently to prepare a leap or roll a wide chord.
These gestures preserve audio, key lighting and MIDI timing. An unplayable
passage can still have more keys lit than fingers touching them.
The camera follows a passage and widens ahead of large jumps. Seeking and
video export use the same camera path and finger positions as playback.

Use **Keys & notes** to set key style, note style and colors. Lumen notes
fall by default and their trails fade softly. With **Rising**, notes grow
from the keys and drift away on release. The **Sheet music** tab controls
the score behind the notes.

The preview starts at full quality. If playback stutters, turn on
**Appearance → Keys & notes → Performance mode**. It draws the preview at
75% of its usual width and height across all themes. Video exports keep
the resolution and quality selected in **Render video**.

In **Background → Background type**, choose **Classic**,
**Sketchbook**, **Symphony**, **Resonance**, **Supernova** or **Lumen**.
The background is saved separately for each theme. Switching it keeps your
keys, notes, direction and sheet settings. **Match theme** restores the
theme's own background. **Reset background** also clears the current theme's
ambient effect and media selection. Imported files stay on disk.

![Lumen's glass notes and pearl keys over the Supernova eclipse during MIDI playback](screenshots/lumen-supernova.webp)

Appearance changes preview and save automatically. Choose **Done** to close
the panel. **Render video** starts with **Match window** and remembers the
last framing you used. Landscape, portrait and square preview the chosen crop
while the panel is open. Closing the panel, finishing a render or cancelling
restores the full window for playback.

Choose **Fast** for 1080p at 30 fps, **High** for 1080p at 60 fps or **Ultra**
for up to 4K at 60 fps. **Advanced** lets you change the dimensions while
keeping the aspect ratio, set frame rate and bitrate, and choose an encoder
preference. Check the displayed size and encoder before **Start render**.
Video backgrounds, animated GIFs, songs that exceed the audio memory limit
and unsupported offline encoders use real-time recording. Keep the window
visible during recording. Frame rate and audio sync can vary in this mode.

Load `extension/` as an unpacked Chromium extension and keep Converter enabled.
It connects automatically. Page buttons appear only when the local service is
ready and return after reconnection. Reload the extension and refresh supported
pages after an update. See [extension setup](../extension/README.md).
Media-site changes or verification requirements can prevent downloads.

Data lives under `converter/data` in the platform’s application data directory.
Optional models and tools live under `converter/native`. Desktop commands
access the library through Tauri. The browser extension pairs with a loopback
listener and receives a token scoped to submissions, MIDI imports and the
status of its own jobs.

## Build and qualification

For macOS builds, select Xcode 26.3 to compile ScreenCaptureKit's Metal
dependency. The packaged app still targets macOS 14 and later.

Run the **Runtime tools** workflow to prepare FFmpeg and ffprobe
for each platform. It builds FFmpeg 8.1.3, OpenSSL 3.5.9 and LAME 3.100 from
pinned source archives with GPL and nonfree components disabled. The tools and
licenses go in `converter/runtime-tools/`; generated binaries stay out of Git.
The [matching source archives](https://lazymidi.vercel.app/third-party/) and
bundled build recipe allow rebuilding the tools.

The desktop application uses Rust for MIDI processing, notation, feature
extraction and note decoding. It loads the two Transkun ONNX graphs in a
separate native worker process. The standard model revision and runtime
archives are pinned by SHA-256 in `src-tauri/src/converter/assets.rs`.
Intel Mac uses ONNX Runtime 1.23.2. The other supported platforms use 1.27.0.
Optional media downloads use official standalone yt-dlp executables. Users can
run the desktop converter without installing Python, .NET or a compiler.

To qualify a package locally, pass its executable to the verification script.
The default check opens the production frontend and floating windows against an
isolated MIDI library. Add a device to install it and transcribe audio with the
packaged app. Supply `--engine` again to check another device. On Apple
Silicon, the command-line value for Core ML is `mps`.

```sh
python scripts/verify-native-modules.py path/to/lazymidi --midi path/to/song.mid --engine cpu
```

The check verifies the source MIDI hash and leaves generated musical output
disabled. [Testing and hardware qualification](testing.md)

To export custom weights, use a Transkun 2.0.1 development environment with
CPU PyTorch 2.9.1. Install the developer-only ONNX packages and choose an
output directory that does not exist yet. The exporter checks the 2.0.1
Transformer architecture and weight shapes and compares both exported graphs
against PyTorch before writing the six model assets.

```sh
python -m pip install onnx==1.19.1 onnxruntime==1.23.2
python crates/lazymidi-transkun/tools/export_model.py --checkpoint model.pt --config model.conf --output exported-model
```
