# Implemented architecture

```mermaid
flowchart LR
  MIDI[MIDI discovery and callbacks] -->|4096 bounded events| ENGINE[Single owner engine thread]
  SDK[Optional SDK worker] -->|4096 shared input queue| ENGINE
  UI[Tauri / React] -->|64 bounded commands| ENGINE
  ENGINE -->|4096 events / output| KEY[Native keyboard worker]
  ENGINE -->|4096 events / output| OUT[MIDI destination workers]
  ENGINE --> SEQ[Four tracks / absolute transport deadlines]
  SEQ --> ENGINE
  ENGINE -->|coalesced snapshots ~29 Hz| UI
  FILE[Tauri blocking I/O workers] --> CONFIG[Validated profiles / atomic files]
```

The core has no Tauri dependency. `midi.rs` validates MIDI 1.0 channel-voice messages and normalizes Note On velocity zero. `engine.rs` routes and owns aggregate note/key/pedal state. Ownership includes source, route, original channel and pitch. Note/channel transposition is latched by the analog processor; shared physical output stays held until its last owner releases.

`runtime.rs` owns the engine, sequencer and analog processor on one thread. MIDI callbacks only parse, timestamp and try-enqueue. Overload uses an independent atomic fault flag, flushes generated-state generations, stops playback and disarms both modules. Controls reach output workers through a separate channel, so queue saturation cannot swallow cleanup. Already queued events from before route/toggle changes are rejected by a monotonic input barrier. Connection generations reject old-device callbacks.

Output workers own native handles and delivered-state ledgers. Generation changes cancel stale events and release ledgers. A Visual Pianos activation includes its Alt velocity pulse, Ctrl/Shift prefix, key-down and immediate modifier releases. Windows drains up to eight already-queued actions into one ordered SendInput batch, reusing equal velocity only inside that batch; it never waits to collect notes. Potential key-downs are tracked before insertion so partial sends can release every possibly held key. Non-Windows adapters send individual events. Keyboard failure disarms QWERTY while preserving analog input and ordinary MIDI routes; a disappeared MIDI destination triggers full fault cleanup, and available destinations reconnect on reappearance or route Apply.

The frontend serializes pause requests from tabs, editing fields and dialogs. A pause releases only generated keyboard ownership; analog tracking, MIDI routes and recording continue. Resume does not replay already-held notes. Transient snapshot sequence numbers prevent delayed command replies from replacing newer state; saved settings retain their existing schema.

The sequencer schedules absolute `Instant` deadlines rather than chaining sleep durations. Long suspension skips missed steps and releases old gates instead of bursting old notes. Pending Note Offs keep their original channel and source. Stop, track/project edits and routing changes flush affected output. Changing a project while playing preserves the running absolute transport phase; new gates use the edited tempo.

The SDK is never loaded by startup discovery. Known absolute install locations are checked with `is_file`; initialization happens only on explicit Analog enable. `libloading` resolves v0.9 symbols, checks major ABI and reported 0.9.x semver, sets HID mode, and uses fixed 256-entry sample arrays. Architecture mismatch is reported by the loader. A worker retains old libraries until exit when changing SDK paths. Disabling, read failure, or ambiguous/no devices uninitializes active SDK state. Failed or missing SDK leaves MIDI and project functionality available. The adapter is compiled out by `--no-default-features`.

On Windows, the enabled analog worker owns a high-resolution waitable timer, falling back to channel timeouts if unavailable. New settings poll at 1000 Hz; existing 100/250/500 Hz preferences remain valid. Optional timing capture uses bounded atomic sample windows and performs collection/sorting outside the engine and output threads.

Disk I/O and JSON imports/exports are outside the engine thread. UI renders snapshots, never sends event-by-event MIDI through IPC. Settings edits use a revision token and validate before writing; disk failure leaves runtime state untouched. Revision changes caused by concurrent recording can reject an edit; the user discards/reloads the draft. Project dirty state compares the saved content with the current engine content.

Known ceilings: small fixed route/track counts make linear route scans practical. This is a bounded low-latency desktop design, not hard realtime: allocations for event actions, OS MIDI calls, native event injection, and desktop scheduling remain measurable. More complicated routing graphs, plugin hosts and external clock are deliberately absent. Performance targets require native hardware tests.

## Optional modules in 0.1.4

Discord uses its own reconnecting IPC worker and coalesced source labels. Transposer state lives in the engine, while bounded pulse jobs share the native keyboard worker, with completed-pulse acknowledgements and cancellation between batches. Global shortcuts dispatch commands; the non-focusable monitor displays snapshots. Neither module initializes the Wooting SDK.

The Convert tab invokes the Rust library service through Tauri. Browsing, MIDI import, QWERTY generation and grand-staff engraving work independently of transcription. Both sheet generators use the same Rust Standard MIDI File parser. The floating viewer renders MusicXML with OpenSheetMusicDisplay and plays the original timing of the selected tracks. Library data stays in the existing application data directory.

Audio jobs run one at a time outside the musical engine. FFmpeg decodes the first audio stream to 44.1 kHz floating-point PCM. A child process of the desktop executable runs the Rust Transkun front end, two ONNX graphs and the Rust note decoder. The worker keeps its model loaded for one minute between jobs on the same device. Setup runs a short transcription and verifies the requested execution provider before selecting it.

On a fresh installation, local-file setup prepares the CPU model. Media-link setup also installs yt-dlp and prepares a JavaScript runtime for sites that need it. Both actions reuse configured components, including custom models. MuseScore links import downloadable MIDI directly. The browser extension pairs with a restricted loopback listener for submissions, MIDI imports and its own job status. Canonical storage checks and bounded byte-range reads constrain media delivery. [Module setup](optional-modules.md#converter) · [Qualification](testing.md)

The Rust piano analyzer assigns hands before filtering the selected tracks. Each correction identifies an original track and note-on event. The browser matches the selected notes by channel, pitch, start and release ticks because Tone can split tracks by program. The score, players and native split export use the same assignments. Split export moves note pairs to named tracks and keeps shared controllers and metadata once at their source ticks.

Manual QWERTY edits and piano assignments use separate local stores keyed by SHA-256 of the original file contents. A sheet generation check protects the shared viewer and exported text from stale writes. MIDI grouping and transpose points have a content token, and piano edits use a revision counter.

Sheets share source/settings and generation revisions between windows. The visualizer retains its iframe/player when hidden, pauses playback/rendering, and caches the selected SoundFont until the app exits. New songs use that player without autoplay; switching fonts replaces its cache. See [optional modules](optional-modules.md) for setup and qualification limits.
