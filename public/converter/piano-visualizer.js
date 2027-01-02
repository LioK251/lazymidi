/**
 * Piano Visualizer — MIDI playback with SoundFont synthesis and Canvas visualization.
 *
 * Dependencies (CDN):
 *   - @tonejs/midi  — MIDI file parsing
 *   - js-synthesizer — FluidSynth WASM for SF2 playback
 *
 * Public API:
 *   window.openPianoVisualizer(midiFilename)
 */
(function () {
  'use strict';

  // ─── State ───────────────────────────────────────────────────────────
  let midi = null;
  let visualizerActive = true;
  let synth = null;
  let synthNode = null;
  let audioCtx = null;
  let gainNode = null;
  let isPlaying = false;
  let isPaused = false;
  let playbackStarting = false;
  let pauseOffset = 0;
  let isScrubbing = false;
  let seekWasPlaying = false;
  let totalDuration = 0;
  let animFrameId = null;
  let currentSfUrl = '';
  let currentSfId = -1;
  let synthReady = false;
  let currentFilename = '';
  let openRevision = 0;
  let soundFontLoad = null;
  let soundFontLoadingUrl = '';
  let midiArrayBuffer = null;
  let handEstimates = {};
  let handOverrides = {};
  let handMap = null, sourceNotes = {}, savingHands = false;
  let selectedNoteId = null;
  let noteHitboxes = [];
  let noteHistory = 0.1;
  let editingHands = false;
  const handEnabled = { left: true, right: true };
  let playbackToken = 0;
  let playerHooked = false;
  let recording = null;
  let offlineRender = null;
  const BUILTIN_PIANO = 'builtin';
  const IMPORT_SOUNDFONT = 'import-sf2';
  let selectedSoundFont = BUILTIN_PIANO;
  let importingSoundFont = false;
  let deferredSoundFont = null;
  let soundFontListRequest = 0;
  const scoreMode = document.documentElement.classList.contains('score-transport');
  let lastClock = '';
  let liteTimer = null;
  const liteVoices = new Set();
  const playbackChannel = typeof BroadcastChannel === 'function' ? new BroadcastChannel('lazymidi-playback') : null;
  if (playbackChannel) playbackChannel.onmessage = () => pausePlayback();

  // AudioContext-based master clock
  let audioStartCtxTime = 0;  // AudioContext time of the first audible sample
  let audioStartMidiTime = 0; // MIDI-file seconds at that moment (= fromTime)
  let startTimeFallback = 0;  // performance.now()/1000 fallback

  // Extracted MIDI data
  let maxNoteDuration = 0;    // longest single note, for windowed render lookup
  let allNotes = [];          // [{start, end, releaseEnd, midi, velocity, channel, track}] sorted by start
  let allCCEvents = [];       // [{time, ch, cc, value}]                         sorted by time
  let pitchBendEvents = [];   // [{time, ch, value}]                             sorted by time
  const PIANO_MIN_NOTE = 21;  // A0
  const PIANO_MAX_NOTE = 108; // C8
  let minNote = PIANO_MIN_NOTE;
  let maxNote = PIANO_MAX_NOTE;

  // Piano key layout
  let pianoKeyLayout = [];
  let whiteKeyCount  = 0;
  let layoutBlackRatio = 0.58;
  let canvasCssWidth = 0;
  let canvasCssHeight = 0;

  // ─── DOM refs ────────────────────────────────────────────────────────
  const modal         = document.getElementById('piano-visualizer-modal');
  const content       = document.getElementById('piano-visualizer-content');
  const canvas        = document.getElementById('pv-canvas');
  const ctx           = canvas ? canvas.getContext('2d') : null;
  const loadingEl     = document.getElementById('pv-loading');
  const loadingText   = document.getElementById('pv-loading-text');
  const loadingBar    = document.getElementById('pv-loading-bar');
  const btnPlay       = document.getElementById('pv-play');
  const btnStop       = document.getElementById('pv-stop');
  const timeDisplay   = document.getElementById('pv-time-display');
  const volumeSlider  = document.getElementById('pv-volume');
  const volumeIcon    = document.getElementById('pv-volume-icon');
  const seekBar       = document.getElementById('pv-seek');
  const sfSelect      = document.getElementById('pv-soundfont-select');

  if (!modal || !canvas) return;

  const enhancements = window.PianoEnhancements;
  const tool = id => document.getElementById('pv-' + id);
  let noticeTimer;
  const toolStatus = (message,persistent=false) => {
    clearTimeout(noticeTimer);tool('tools-status').textContent=message;
    if(message&&!persistent)noticeTimer=setTimeout(()=>{tool('tools-status').textContent='';},10000);
  };
  function handFor(note) { return handEstimates[note.id]; }
  function currentHands() { return handEstimates; }
  let sheetLayout, motion, motionPlanned;
  function applyHands(map) {
    handMap = map;
    tool('assign-auto').textContent = map.source_hands ? 'Use original' : 'Use estimate';
    const matched = enhancements.matchHands(allNotes, map.notes, midi?.filtered);
    handEstimates = matched.hands;
    sourceNotes = matched.sources;
    handOverrides = map.overrides || {};
    motionPlanned = false;
    sheetLayout = null;
  }
  async function persistHands(overrides, background = false) {
    if (!handMap || savingHands) return;
    const revision = openRevision;
    savingHands = true;
    setToolsBusy(true);
    if (isPlaying && !isPaused) pausePlayback();
    try {
      const map = await window.pianoHands(currentFilename, {hash:handMap.hash, revision:handMap.revision, overrides});
      if (revision !== openRevision || map.hash !== handMap.hash || !(map.revision > handMap.revision)) return;
      applyHands(map);
      if (editingHands) refreshNoteChoices();
      else requestFrame();
    } catch (error) {
      if (!background && revision === openRevision) toolStatus('Hand correction was not saved. ' + error.message);
    } finally {
      if (revision === openRevision) { savingHands = false; setToolsBusy(false); }
    }
  }
  // The export may already have rendered its audio with the current split.
  function deferHandRefresh(hash, revision) {
    const job = offlineRender || recording;
    if (!job) return false;
    if (!job.hands || job.hands.revision < revision) job.hands = {hash, revision};
    return true;
  }
  window.refreshPianoHands = async ({hash, revision}) => {
    if (!handMap || handMap.hash !== hash || handMap.revision >= revision || deferHandRefresh(hash, revision)) return;
    const song = openRevision;
    try {
      const updated = await window.pianoHands(currentFilename, {hash});
      if (openRevision !== song || handMap?.hash !== hash || updated.hash !== hash ||
          !(updated.revision >= revision && updated.revision > handMap.revision) ||
          deferHandRefresh(hash, updated.revision)) return;
      if (isPlaying && !isPaused) pausePlayback();
      applyHands(updated);
      setHandEditorBusy(savingHands);
      if (editingHands) refreshNoteChoices();
      else requestFrame();
    } catch (_) { /* Keep the current split if the background refresh fails. */ }
  };
  function selectNote(id) {
    selectedNoteId = id;
    const note = allNotes.find(n => n.id === id);
    if (!note || !sourceNotes[id]) return;
    const selector = tool('note-select');
    const caption = `${note.start.toFixed(2)}s · MIDI ${note.midi} · ${handFor(note)}`;
    const option = [...selector.options].find(o => o.value === id);
    if (option) option.textContent = caption;
    else selector.add(new Option(caption, id));
    selector.value = id;
    renderFrame();
  }
  function refreshNoteChoices() {
    const selector = tool('note-select');
    selector.replaceChildren();
    const earliestEnd = currentPlayTime() - noteHistory;
    const nearby = [];
    for (let i = lowerBoundByStart(earliestEnd - maxNoteDuration); i < allNotes.length && nearby.length < 150; i++) {
      const n = allNotes[i];
      if (sourceNotes[n.id] && n.end >= earliestEnd) nearby.push(n);
    }
    nearby.forEach(note => selector.add(new Option(`${note.start.toFixed(2)}s · MIDI ${note.midi} · ${handFor(note)}`, note.id)));
    if (nearby.length) selectNote(nearby.some(n => n.id === selectedNoteId) ? selectedNoteId : nearby[0].id);
    else selectedNoteId = null;
  }
  function setHandEditorBusy(busy) {
    const unavailable = !handMap || !Object.keys(sourceNotes).length;
    if (unavailable && editingHands) {
      editingHands = false;
      tool('edit-hands').setAttribute('aria-pressed', 'false');
      tool('hand-editor').hidden = true;
    }
    document.querySelectorAll('#pv-edit-hands, #pv-hand-editor button, #pv-hand-editor select')
      .forEach(control => { control.disabled = busy || unavailable; });
  }
  function setToolsBusy(busy) {
    document.querySelectorAll('.pv-hand-controls button').forEach(button => { button.disabled = busy; });
    setHandEditorBusy(busy);
  }
  function updateHandToggles() {
    const settings = loadSheetsSettingsSync();
    ['left', 'right'].forEach(hand => {
      const button = tool('toggle-' + hand);
      button.setAttribute('aria-pressed', String(handEnabled[hand]));
      button.title = `${handEnabled[hand] ? 'Mute and ghost' : 'Enable'} ${hand} hand`;
      button.style.setProperty('--hand-color', settings['hand_' + hand + '_color'] || (hand === 'left' ? '#38bdf8' : '#f472b6'));
    });
  }
  ['left', 'right'].forEach(hand => tool('toggle-' + hand).addEventListener('click', () => {
    handEnabled[hand] = !handEnabled[hand];
    // Dedicated synth channels isolate pedal-held voices without touching the
    // other hand, the running SMF player, or its clock.
    if (!handEnabled[hand] && synth) {
      for (let ch = 0; ch < 16; ch++) synth.midiAllSoundsOff(ch + (hand === 'left' ? 16 : 32));
    }
    if (!handEnabled[hand]) {
      for (const voice of liteVoices) {
        if (voice.hand === hand) {
          try { voice.oscillator.stop(); } catch (_) {}
          liteVoices.delete(voice);
        }
      }
    }
    particles.length = 0;
    updateHandToggles(); renderFrame();
  }));
  tool('edit-hands').addEventListener('click', () => {
    editingHands = !editingHands;
    if (editingHands && isPlaying && !isPaused) pausePlayback();
    tool('edit-hands').setAttribute('aria-pressed', String(editingHands));
    tool('hand-editor').hidden = !editingHands;
    if (editingHands) refreshNoteChoices();
    requestFrame();
  });
  tool('export-hands')?.addEventListener('click', () => {
    if (handMap && !savingHands) parent.postMessage({type:'converter-export-hands', filename:currentFilename}, location.origin);
  });
  tool('note-select').addEventListener('change', event => selectNote(event.target.value));
  ['left', 'right', 'auto'].forEach(hand => tool('assign-' + hand).addEventListener('click', () => {
    const source = sourceNotes[selectedNoteId];
    if (!source) return;
    const next = {...handOverrides};
    if (hand === 'auto') delete next[source];
    else next[source] = hand;
    void persistHands(next);
  }));
  tool('reset-hands').addEventListener('click', () => {
    void persistHands({});
  });
  canvas.addEventListener('click', event => {
    if (!editingHands) return;
    if (isPlaying && !isPaused) pausePlayback();
    const rect = canvas.getBoundingClientRect();
    const x = (event.clientX - rect.left) * canvasCssWidth / rect.width;
    const y = (event.clientY - rect.top) * canvasCssHeight / rect.height;
    const hit = noteHitboxes.slice().reverse().find(b => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h);
    if (hit) selectNote(hit.id);
  });
  seekBar?.addEventListener('change', () => { if (editingHands) refreshNoteChoices(); });
  // WebKit loses the iframe sender if postMessage is a tail call on a native click.
  tool('appearance')?.addEventListener('click', () => {
    parent.postMessage({type:'converter-open-appearance'}, location.origin);
  });

  const artwork = window.PianoStyles;
  let visualStyle = artwork.normalize(loadSheetsSettingsSync().visualizer_style);
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

  function setVisualStyle(value) {
    if (visualStyle !== artwork.normalize(value)) {
      crayonTime = 0;
    }
    visualStyle = artwork.normalize(value);
    content.style.setProperty('--pv-accent', artwork.styles[visualStyle].accent);
    particles.length = 0;
    if (!modal.classList.contains('hidden')) {
      const previousHistory = noteHistory;
      renderFrame();
      if (editingHands && previousHistory !== noteHistory) refreshNoteChoices();
    }
  }
  window.addEventListener('piano-style-change', event => { setVisualStyle(event.detail); updateHandToggles(); });

  // ─── Lazy loading of heavy CDN libraries ─────────────────────────────
  // @tonejs/midi + libfluidsynth WASM (~2 MB) are only needed when the
  // visualizer is actually opened, so they are injected on first use
  // instead of blocking the initial page load.
  const CDN_LIBS = [
    '/converter/Midi.js',
    '/converter/libfluidsynth-2.3.0.js',
    '/converter/js-synthesizer.js',
  ];
  let synthLibsPromise = null;

  function loadScript(src) {
    return new Promise((resolve, reject) => {
      const s = document.createElement('script');
      s.src = src;
      s.onload = resolve;
      s.onerror = () => reject(new Error('Failed to load ' + src));
      document.head.appendChild(s);
    });
  }

  function ensureLibsLoaded() {
    return window.MidiDownloads.ensureLibrary();
  }

  function ensureSynthLibsLoaded() {
    if (!synthLibsPromise) {
      // libfluidsynth must load before js-synthesizer.
      synthLibsPromise = CDN_LIBS.slice(1).reduce(
        (chain, src) => chain.then(() => loadScript(src)),
        Promise.resolve()
      ).catch(err => { synthLibsPromise = null; throw err; });
    }
    return synthLibsPromise;
  }

  // ─── Helpers ─────────────────────────────────────────────────────────
  function formatTime(s) {
    if (!isFinite(s) || s < 0) s = 0;
    const m = Math.floor(s / 60);
    const sec = Math.floor(s % 60);
    return m + ':' + (sec < 10 ? '0' : '') + sec;
  }

  function showLoading(text, pct) {
    if (loadingEl)   loadingEl.classList.remove('hidden');
    if (loadingText) loadingText.textContent = text || 'Loading...';
    if (loadingBar)  loadingBar.style.width = (pct || 0) + '%';
  }

  function hideLoading() {
    if (loadingEl) loadingEl.classList.add('hidden');
  }

  function updateTransportUI() {
    if (btnPlay) {
      const shouldPause = isPlaying && !isPaused;
      btnPlay.classList.toggle('active', shouldPause);
      btnPlay.innerHTML = shouldPause ? '&#10074;&#10074;' : '&#9654;';
      btnPlay.title = shouldPause ? 'Pause' : 'Play';
      btnPlay.setAttribute('aria-label', shouldPause ? 'Pause' : 'Play');
    }
  }

  function isBlackKey(n) {
    const m = n % 12;
    return m === 1 || m === 3 || m === 6 || m === 8 || m === 10;
  }

  function finiteNumber(value, fallback) {
    return Number.isFinite(value) ? value : fallback;
  }

  function clamp(value, min, max) {
    return Math.min(max, Math.max(min, value));
  }

  function clamp01(value) {
    return clamp(finiteNumber(value, 0), 0, 1);
  }

  function clampMidi7(value) {
    return Math.round(clamp(finiteNumber(value, 0), 0, 127));
  }

  function cloneMidiBuffer() {
    return midiArrayBuffer ? midiArrayBuffer.slice(0) : null;
  }

  function applySustainPedalToNotes(fallbackEnd) {
    const EPS = 0.0001;
    const rangesByChannel = new Map();
    const cc64ByChannel = new Map();

    allCCEvents.forEach(ev => {
      if (ev.cc !== 64) return;
      if (!cc64ByChannel.has(ev.ch)) cc64ByChannel.set(ev.ch, []);
      cc64ByChannel.get(ev.ch).push(ev);
    });

    cc64ByChannel.forEach((events, ch) => {
      const ranges = [];
      let isDown = false;
      let downStart = 0;

      events.forEach(ev => {
        const nextDown = ev.value >= 64;
        if (nextDown && !isDown) {
          downStart = ev.time;
          isDown = true;
        } else if (!nextDown && isDown) {
          if (ev.time > downStart + EPS) ranges.push({ start: downStart, end: ev.time });
          isDown = false;
        }
      });

      if (isDown && fallbackEnd > downStart + EPS) {
        ranges.push({ start: downStart, end: fallbackEnd });
      }
      rangesByChannel.set(ch, ranges);
    });

    const notesByChannel = new Map();
    allNotes.forEach(note => {
      note.releaseEnd = note.end;
      note.sustained = false;
      if (!notesByChannel.has(note.channel)) notesByChannel.set(note.channel, []);
      notesByChannel.get(note.channel).push(note);
    });

    notesByChannel.forEach((notes, ch) => {
      const ranges = rangesByChannel.get(ch);
      if (!ranges || ranges.length === 0) return;

      notes.sort((a, b) => a.end - b.end);
      let ri = 0;
      notes.forEach(note => {
        while (ri < ranges.length && ranges[ri].end <= note.end + EPS) ri++;
        const range = ranges[ri];
        if (range && range.start <= note.end + EPS && note.end < range.end - EPS) {
          note.releaseEnd = Math.max(note.releaseEnd, range.end);
          note.sustained = true;
        }
      });
    });
  }

  // ─── Volume ──────────────────────────────────────────────────────────
  function setVolume(v) {
    if (gainNode) gainNode.gain.value = v;
    if (volumeSlider) volumeSlider.style.setProperty('--volume-pct', (v * 100) + '%');
    if (volumeIcon) {
      volumeIcon.setAttribute('aria-label',v===0?'Unmute':'Mute');
      volumeIcon.innerHTML='<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M11 5 6 9H3v6h3l5 4z"/>'+(v===0?'<path d="m16 9 6 6m0-6-6 6"/>':v<0.4?'<path d="M15 8a6 6 0 0 1 0 8"/>':'<path d="M15 8a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14"/>')+'</svg>';
    }
  }

  let previousVolume = 0.8;
  function saveVolume() {
    const volume = Number(volumeSlider.value);
    if (volume > 0) previousVolume = volume;
    void saveSheetsSettings({...loadSheetsSettingsSync(), visualizer_volume: previousVolume, visualizer_muted: volume === 0});
  }
  if (volumeSlider) {
    volumeSlider.closest('.pv-volume-group')?.addEventListener('wheel', event => {
      if (!event.deltaY || event.ctrlKey || event.metaKey || volumeSlider.disabled) return;
      event.preventDefault();
      // A wheel notch changes volume by 5%. Scale small trackpad movements proportionally.
      const step = event.deltaMode === 0 ? clamp(event.deltaY, -100, 100) / 100 : Math.sign(event.deltaY);
      const next = clamp01(Number((volumeSlider.valueAsNumber - step * 0.05).toFixed(3)));
      if (next === volumeSlider.valueAsNumber) return;
      volumeSlider.valueAsNumber = next;
      setVolume(next);
      saveVolume();
    }, {passive:false});
    volumeSlider.addEventListener('change', saveVolume);
    volumeSlider.addEventListener('input', () => setVolume(parseFloat(volumeSlider.value)));
  }
  if (volumeIcon) {
    volumeIcon.addEventListener('click', () => {
      volumeSlider.value = volumeSlider.valueAsNumber > 0 ? '0' : String(previousVolume);
      setVolume(volumeSlider.valueAsNumber);
      saveVolume();
    });
  }

  // ─── SoundFont list ──────────────────────────────────────────────────
  function updateSoundFontControl() {
    sfSelect.disabled = !midi || importingSoundFont || !!recording || !!offlineRender;
    sfSelect.title = sfSelect.selectedOptions[0]?.textContent || 'SoundFont';
  }

  async function loadSoundFontList(selectedUrl = '') {
    const request = ++soundFontListRequest;
    try {
      const res = await fetch('/api/soundfonts');
      const data = await res.json();
      let preferred = selectedUrl;
      if(!preferred)try { preferred = (await loadSheetsSettings()).visualizer_soundfont || ''; } catch (_) {}
      if (!preferred) try { preferred = localStorage.getItem('pianoSoundFontUrl') || ''; } catch (_) {}
      preferred = window.resolvePianoSoundFont?.(preferred) || preferred;
      if (request !== soundFontListRequest) return false;
      const fonts = data.soundfonts.map(sf => new Option(
        (sf.display_name || sf.filename).replace(/\.sf2$/i, '') + (sf.size ? ` (${Math.round(sf.size / 1048576)} MB)` : ''), sf.url));
      fonts.sort((a, b) => a.text.localeCompare(b.text));
      if (selectedUrl && !fonts.some(option => option.value === preferred) && preferred !== BUILTIN_PIANO) return false;
      sfSelect.replaceChildren(...fonts, new Option('Basic synth (fast)', BUILTIN_PIANO), new Option('Import .sf2…', IMPORT_SOUNDFONT));
      sfSelect.value = fonts.find(option => option.value === preferred)?.value || BUILTIN_PIANO;
      return true;
    } catch (e) {
      console.error('Failed to load soundfont list:', e);
      if (request !== soundFontListRequest || selectedUrl) return false;
      sfSelect.replaceChildren(new Option('Basic synth (fast)', BUILTIN_PIANO), new Option('Import .sf2…', IMPORT_SOUNDFONT));
      return true;
    }
  }

  function rememberSoundFont(value) {
    try {
      localStorage.setItem('pianoSoundFontUrl', value);
      if (value === BUILTIN_PIANO) localStorage.setItem('pianoBuiltinExplicit', '1');
      else localStorage.removeItem('pianoBuiltinExplicit');
    } catch (_) {}
    Promise.resolve().then(async () => {
      const settings = await loadSheetsSettings();
      if (selectedSoundFont === value) await saveSheetsSettings({ ...settings, visualizer_soundfont: value });
    }).catch(error => console.warn('Could not remember SoundFont selection:', error));
  }

  async function applySoundFontSelection(imported = false) {
    const previous = selectedSoundFont;
    const selectedUrl = sfSelect.value;
    selectedSoundFont = selectedUrl;
    updateSoundFontControl();
    if (!imported) rememberSoundFont(selectedUrl);
    if (midi && selectedUrl !== currentSfUrl) {
      const revision = openRevision;
      const resumeAt = currentPlayTime();
      const shouldResume = isPlaying && !isPaused;
      const shouldStayPaused = isPaused;
      if (isPlaying) stopPlayback(false);

      await loadSoundFont(selectedUrl);
      if (revision !== openRevision || selectedUrl !== selectedSoundFont) return;
      if (imported && !synthReady) {
        selectedSoundFont = [...sfSelect.options].some(option => option.value === previous) ? previous : BUILTIN_PIANO;
        sfSelect.value = selectedSoundFont;
        updateSoundFontControl();
        await loadSoundFont(selectedSoundFont);
        if (revision !== openRevision) return;
        if (synthReady) toolStatus('Could not load the imported SoundFont. Previous selection restored.');
      }

      if (visualizerActive && shouldResume) {
        startPlayback(resumeAt);
      } else if (shouldStayPaused) {
        pauseOffset = resumeAt;
        isPlaying = true;
        isPaused = true;
        updateTransportUI();
        renderFrame();
      }
    }
    if (imported && selectedUrl === selectedSoundFont) rememberSoundFont(selectedUrl);
  }

  window.refreshPianoSoundFonts = async (selectedUrl = '') => {
    if (recording || offlineRender || importingSoundFont) { deferredSoundFont = selectedUrl; return; }
    if (!await loadSoundFontList(selectedUrl)) return;
    if (recording || offlineRender || importingSoundFont) {
      deferredSoundFont = selectedUrl;
      sfSelect.value = selectedSoundFont;
      return;
    }
    await applySoundFontSelection();
  };
  function applyDeferredSoundFont() {
    if (deferredSoundFont === null || importingSoundFont || recording || offlineRender) return;
    const selectedUrl = deferredSoundFont;
    deferredSoundFont = null;
    void window.refreshPianoSoundFonts(selectedUrl);
  }
  sfSelect.addEventListener('change', () => {
    if (sfSelect.value !== IMPORT_SOUNDFONT) { void applySoundFontSelection(); return; }
    sfSelect.value = selectedSoundFont;
    if (!midi || importingSoundFont || recording || offlineRender) return;
    importingSoundFont = true;
    updateSoundFontControl();
    parent.postMessage({type:'converter-import-soundfont'}, location.origin);
  });
  window.addEventListener('piano-import-complete', async event => {
    if (!importingSoundFont) return;
    try {
      if (!event.detail) return;
      if (await loadSoundFontList(event.detail)) await applySoundFontSelection(true);
      else toolStatus('SoundFont imported. Reopen the viewer to refresh the list.');
    } finally {
      importingSoundFont = false;
      updateSoundFontControl();
      applyDeferredSoundFont();
    }
  });
  // ─── Audio setup ─────────────────────────────────────────────────────
  async function initAudio() {
    if (audioCtx) return;
    audioCtx = new (window.AudioContext || window.webkitAudioContext)();
    gainNode = audioCtx.createGain();
    gainNode.connect(audioCtx.destination);
    setVolume(volumeSlider ? parseFloat(volumeSlider.value) : 0.8);
  }

  async function initSynth() {
    if (synth) return;
    showLoading('Init Audio Context...', 10);
    await initAudio();
    await ensureSynthLibsLoaded();

    if (typeof JSSynth === 'undefined') throw new Error('js-synthesizer not loaded');

    showLoading('Waiting for JSSynth WASM...', 11);
    const timeout = new Promise((_, rej) => setTimeout(() => rej(new Error('WASM init timeout')), 10000));
    await Promise.race([JSSynth.waitForReady(), timeout]);

    showLoading('Creating Synth...', 12);
    synth = new JSSynth.Synthesizer();
    synth.init(audioCtx.sampleRate, { midiChannelCount: 48 });
    for (let ch = 16; ch < 48; ch++) synth.setChannelType(ch, false);

    showLoading('Creating Audio Node...', 13);
    synthNode = synth.createAudioNode(audioCtx, 8192);
    synthNode.connect(gainNode);
  }

  function unloadCurrentSoundFont() {
    if (currentSfId >= 0 && synth) {
      try { synth.unloadSFont(currentSfId); } catch (error) { console.warn('Could not unload SoundFont:', error); }
      currentSfId = -1;
    }
  }

  async function loadSoundFont(url) {
    while (soundFontLoad) {
      if (soundFontLoadingUrl === url) return soundFontLoad;
      await soundFontLoad;
    }
    if (synthReady && currentSfUrl === url) { hideLoading(); return; }
    soundFontLoadingUrl = url;
    soundFontLoad = loadSoundFontData(url);
    try { await soundFontLoad; } finally { soundFontLoad = null; }
  }

  async function loadSoundFontData(url) {
    showLoading('Loading SoundFont...', 10);
    try {
      if (url === BUILTIN_PIANO) {
        await initAudio();
        unloadCurrentSoundFont();
        currentSfUrl = BUILTIN_PIANO;
        synthReady = true;
        hideLoading();
        return;
      }
      await initSynth();
      unloadCurrentSoundFont();
      const response = await fetch(url,{headers:{Range:'bytes=0-8388607'}});
      if (!response.ok) throw new Error('SoundFont fetch failed: ' + response.status);
      let sfBuffer;
      if(response.status===206){
        const match=/^bytes 0-(\d+)\/(\d+)$/.exec(response.headers.get('Content-Range')||'');
        if(!match)throw new Error('Invalid SoundFont byte range.');
        const total=Number(match[2]);const data=new Uint8Array(total);
        let part=await response.arrayBuffer();let offset=Number(match[1])+1;
        if(part.byteLength!==offset)throw new Error('Incomplete SoundFont byte range.');
        data.set(new Uint8Array(part));
        while(offset<total){
          const end=Math.min(offset+8388607,total-1);
          const next=await fetch(url,{headers:{Range:`bytes=${offset}-${end}`}});
          if(next.status!==206||next.headers.get('Content-Range')!==`bytes ${offset}-${end}/${total}`)throw new Error('Invalid SoundFont byte range.');
          part=await next.arrayBuffer();if(part.byteLength!==end-offset+1)throw new Error('Incomplete SoundFont byte range.');
          data.set(new Uint8Array(part),offset);offset=end+1;
          showLoading('Loading SoundFont... '+Math.round(offset/1048576)+' MB',10+Math.round(offset/total*80));
        }
        sfBuffer=data.buffer;
      }else{
        sfBuffer = await response.arrayBuffer();
      }

      showLoading('Initializing synthesizer...', 92);
      currentSfId = await synth.loadSFont(sfBuffer);
      currentSfUrl = url;
      synthReady = true;
      hideLoading();
    } catch (e) {
      console.error('SoundFont load error:', e);
      currentSfUrl = '';
      synthReady = false;
      showLoading('SoundFont could not load: ' + (e.message || e), 0);
      toolStatus('Choose Basic synth or another SoundFont, or reopen the visualizer to retry.');
    }
  }

  // ─── MIDI parsing ────────────────────────────────────────────────────
  async function loadMidi(filename, revision, midiBase64, assignments) {
    showLoading('Fetching MIDI...', 5);
    if (typeof Midi === 'undefined') throw new Error('@tonejs/midi not loaded');

    let buffer;
    if (typeof midiBase64 === 'string') {
      if (midiBase64.length > 12 * 1024 * 1024) throw new Error('Playback MIDI is too large.');
      buffer = Uint8Array.from(atob(midiBase64), c => c.charCodeAt(0)).buffer;
    } else {
      const res = await fetch('/api/midi/' + encodeURIComponent(filename));
      if (!res.ok) throw new Error('MIDI fetch failed: ' + res.status);
      buffer = await res.arrayBuffer();
    }
    if (revision !== openRevision) return;
    let storageKey;
    if (!assignments && window.pianoHands) {
      try {
        storageKey = await enhancements.storageKey(buffer);
        if (revision !== openRevision) return;
        const fingerprint = storageKey.split(':')[1];
        assignments = await window.pianoHands(filename, fingerprint.length === 64 ? {hash:fingerprint} : {});
      } catch (_) { /* Playback can continue without the optional hand map. */ }
    }
    if (revision !== openRevision) return;
    midiArrayBuffer = buffer;
    midi = enhancements.readMidi(buffer);
    midi.filtered = typeof midiBase64 === 'string';
    sheetLayout = null;
    totalDuration = finiteNumber(midi.duration, 0);
    showLoading('Extracting notes...', 9);

    allNotes        = enhancements.describeNotes(midi);
    allCCEvents     = [];
    pitchBendEvents = [];
    let eventEnd = totalDuration;
    for (const note of allNotes) eventEnd = Math.max(eventEnd, note.end);

    midi.tracks.forEach((track, ti) => {
      // Use the track's real MIDI channel (falls back to track index if unavailable)
      const ch = (track.channel !== undefined && track.channel !== null)
        ? track.channel : ti % 16;

      // All control changes (sustain CC64, mod CC1, vol CC7, pan CC10, expr CC11, …)
      if (track.controlChanges) {
        Object.entries(track.controlChanges).forEach(([ccStr, events]) => {
          const cc = parseInt(ccStr, 10);
          events.forEach(ev => {
            const time = finiteNumber(ev.time, 0);
            eventEnd = Math.max(eventEnd, time);
            allCCEvents.push({
              time,
              ch,
              cc,
              value: clampMidi7(clamp01(ev.value) * 127),
            });
          });
        });
      }

      // Pitch bend — @tonejs/midi normalizes by /8192
      if (track.pitchBends) {
        track.pitchBends.forEach(pb => {
          const time = finiteNumber(pb.time, 0);
          eventEnd = Math.max(eventEnd, time);
          pitchBendEvents.push({
            time,
            ch,
            value: Math.round(pb.value * 8192),
          });
        });
      }
    });

    totalDuration = Math.max(totalDuration, eventEnd);
    allCCEvents.sort((a, b) => a.time - b.time);
    pitchBendEvents.sort((a, b) => a.time - b.time);
    applySustainPedalToNotes(totalDuration);

    allNotes.sort((a, b) => a.start - b.start);
    if (assignments && midi.raw) {
      applyHands(assignments);
      if (storageKey && !assignments.revision) {
        const old = enhancements.readOverrides(storageKey, midi, allNotes, sourceNotes);
        if (Object.keys(old).length) {
          await persistHands({...old, ...handOverrides}, true);
          if (revision !== openRevision) return;
        }
      }
    }
    selectedNoteId = null;
    maxNoteDuration = 0;
    allNotes.forEach(note => {
      totalDuration = Math.max(totalDuration, note.releaseEnd);
      maxNoteDuration = Math.max(maxNoteDuration, note.releaseEnd - note.start);
    });

    // Always render a full 88-key piano, from A0 to C8.
    minNote = PIANO_MIN_NOTE;
    maxNote = PIANO_MAX_NOTE;
    if (seekBar) { seekBar.max = totalDuration; seekBar.value = 0; }
    if (editingHands) refreshNoteChoices();

    console.log(`[PianoViz] notes=${allNotes.length} CC=${allCCEvents.length} PB=${pitchBendEvents.length} dur=${totalDuration.toFixed(1)}s`);
  }

  // ─── Piano key layout ────────────────────────────────────────────────
  function computeKeyLayout(canvasW, blackRatio = layoutBlackRatio, offset = 0) {
    layoutBlackRatio = blackRatio;
    pianoKeyLayout = [];
    whiteKeyCount  = 0;
    for (let n = minNote; n <= maxNote; n++) {
      if (!isBlackKey(n)) whiteKeyCount++;
    }
    if (whiteKeyCount === 0) whiteKeyCount = 1;

    const wkw = canvasW / whiteKeyCount;
    const bkw = wkw * blackRatio;

    // First pass: white keys
    let wi = 0;
    for (let n = minNote; n <= maxNote; n++) {
      if (!isBlackKey(n)) {
        pianoKeyLayout[n] = { x: offset + wi * wkw, width: wkw, isBlack: false };
        wi++;
      }
    }

    // Second pass: black keys centered between neighboring whites
    for (let n = minNote; n <= maxNote; n++) {
      if (!isBlackKey(n)) continue;
      let lw = n - 1; while (lw >= minNote && isBlackKey(lw)) lw--;
      let rw = n + 1; while (rw <= maxNote && isBlackKey(rw)) rw++;

      if (pianoKeyLayout[lw] && pianoKeyLayout[rw]) {
        const cx = ((pianoKeyLayout[lw].x + pianoKeyLayout[lw].width / 2) +
                    (pianoKeyLayout[rw].x + pianoKeyLayout[rw].width / 2)) / 2;
        pianoKeyLayout[n] = { x: cx - bkw / 2, width: bkw, isBlack: true };
      } else if (pianoKeyLayout[lw]) {
        pianoKeyLayout[n] = { x: pianoKeyLayout[lw].x + pianoKeyLayout[lw].width - bkw / 2, width: bkw, isBlack: true };
      } else if (pianoKeyLayout[rw]) {
        pianoKeyLayout[n] = { x: pianoKeyLayout[rw].x - bkw / 2, width: bkw, isBlack: true };
      }
    }
  }

  // ─── Master clock ────────────────────────────────────────────────────
  function waitingForAudio() {
    return playbackStarting || audioCtx?.currentTime < audioStartCtxTime;
  }
  function currentPlayTime() {
    if (!isPlaying || isPaused || waitingForAudio()) return pauseOffset;
    const t = audioCtx
      ? audioCtx.currentTime - audioStartCtxTime + audioStartMidiTime
      : performance.now() / 1000 - startTimeFallback;
    return clamp(t, 0, totalDuration || t);
  }

  function stopLitePlayer() {
    if (liteTimer) clearInterval(liteTimer);
    liteTimer = null;
    for (const voice of liteVoices) {
      try { voice.oscillator.stop(); } catch (_) {}
    }
    liteVoices.clear();
  }

  function scheduleBasicVoice(context, destination, note, begins, ends) {
    const oscillator = context.createOscillator();
    const envelope = context.createGain();
    oscillator.type = 'triangle';
    oscillator.frequency.value = 440 * Math.pow(2, (note.midi - 69) / 12);
    oscillator.connect(envelope);
    envelope.connect(destination);
    const level = 0.12 * note.velocity;
    envelope.gain.setValueAtTime(0, begins);
    envelope.gain.linearRampToValueAtTime(level, begins + 0.012);
    envelope.gain.exponentialRampToValueAtTime(Math.max(level * 0.28, 0.0001), Math.min(ends, begins + 0.45));
    envelope.gain.setTargetAtTime(0.0001, ends, 0.08);
    oscillator.start(begins);
    oscillator.stop(ends + 0.35);
    return {oscillator, envelope};
  }

  function startLitePlayer(offset) {
    stopLitePlayer();
    let nextNote = lowerBoundByStart(offset - maxNoteDuration);
    const startedAt = audioCtx.currentTime;
    const schedule = () => {
      const horizon = offset + audioCtx.currentTime - startedAt + 0.18;
      while (nextNote < allNotes.length && allNotes[nextNote].start <= horizon) {
        const note = allNotes[nextNote++];
        const hand = note.hand || handFor(note);
        if (handEnabled[hand] === false || note.channel === 9 || note.releaseEnd <= offset || note.velocity <= 0) continue;
        const begins = Math.max(audioCtx.currentTime, startedAt + note.start - offset);
        const ends = Math.max(begins + 0.02, startedAt + note.releaseEnd - offset);
        const {oscillator, envelope} = scheduleBasicVoice(audioCtx, gainNode, note, begins, ends);
        const voice = { oscillator, hand };
        oscillator.onended = () => { liteVoices.delete(voice); oscillator.disconnect(); envelope.disconnect(); };
        liteVoices.add(voice);
      }
    };
    schedule();
    liteTimer = setInterval(schedule, 40);
  }

  // ─── Transport ───────────────────────────────────────────────────────
  function stopFluidPlayer() {
    playbackToken++;
    stopLitePlayer();
    if (!synth) return;
    try { synth.stopPlayer(); } catch(e) {}
    if (playerHooked) {
      // Release the WASM callback and its note queues before closing a file.
      try { synth.hookPlayerMIDIEvents(null); } catch(e) {}
      playerHooked = false;
    }
    // Remove the stopped player's sample timer as well. With an event hook,
    // leaving it attached can dispatch stale callbacks on later audio blocks.
    try { synth.closePlayer(); } catch(e) {}
    try { synth.midiAllSoundsOff(-1); } catch(e) {}
  }

  async function playFluidMidi(segment, token) {
    await synth.resetPlayer();
    if (token !== playbackToken) return false;
    await synth.addSMFDataToPlayer(segment.data);
    if (token !== playbackToken) return false;
    let presetFallback = null;
    if (currentSfId !== null && typeof synth.getSFontObject === 'function') {
      try {
        const sf = synth.getSFontObject(currentSfId);
        if (sf) {
          let fbBank = 0, fbProg = 0;
          if (!sf.getPreset(0, 0) && typeof sf.getPresetIterable === 'function') {
            for (const preset of sf.getPresetIterable()) {
              fbBank = preset.getBankNum();
              fbProg = preset.getNum();
              break;
            }
          }
          const selectDefault = (s, ch) => {
            try { s.midiProgramSelect(ch, currentSfId, fbBank, fbProg); }
            catch (_) { s.midiBankSelect(ch, fbBank); s.midiProgramChange(ch, fbProg); }
          };
          for (let ch = 0; ch < 48; ch++) selectDefault(synth, ch);
          presetFallback = {
            hasPreset: (bank, prog) => { try { return !!sf.getPreset(bank, prog); } catch (_) { return false; } },
            selectDefault,
          };
        }
      } catch (_) {}
    }
    synth.hookPlayerMIDIEvents(enhancements.createHandRouter(segment.notes,
      note => note.hand || handFor(note), hand => handEnabled[hand], 0, presetFallback));
    playerHooked = true;
    await synth.playPlayer();
    return token === playbackToken;
  }

  async function startPlayback(fromTime) {
    if (!synthReady || !midiArrayBuffer || (currentSfUrl !== BUILTIN_PIANO && !synth)) return false;
    playbackChannel?.postMessage('claim');

    isScrubbing = false;
    seekWasPlaying = false;
    stopFluidPlayer();
    const token = ++playbackToken;
    pauseOffset = clamp(finiteNumber(fromTime, 0), 0, totalDuration || 0);
    isPlaying = true;
    isPaused = false;
    playbackStarting = true;
    updateTransportUI();

    try {
      if (audioCtx && audioCtx.state === 'suspended') await audioCtx.resume();
      if (token !== playbackToken) return;

      if (currentSfUrl === BUILTIN_PIANO) {
        audioStartCtxTime = audioCtx.currentTime;
        audioStartMidiTime = pauseOffset;
        startTimeFallback = performance.now() / 1000 - pauseOffset;
        startLitePlayer(pauseOffset);
        playbackStarting = false;
        updateTransportUI();
        startRenderLoop();
        return true;
      }

      const segment = pauseOffset > 0
        ? enhancements.segmentAt(midi, pauseOffset, currentHands())
        : { data: cloneMidiBuffer(), notes: midi.routes || allNotes };
      if (!await playFluidMidi(segment, token)) return;
      audioStartMidiTime = pauseOffset;
      // FluidSynth renders ahead. The first output block can be several frames away.
      synthNode.addEventListener('audioprocess', event => {
        if (token !== playbackToken) return;
        audioStartCtxTime = finiteNumber(event.playbackTime, audioCtx.currentTime);
        playbackStarting = false;
      }, {once:true});

      if (typeof synth.waitForPlayerStopped === 'function') {
        synth.waitForPlayerStopped().then(() => {
          if (token === playbackToken && isPlaying && !isPaused && !recording) stopPlayback();
        });
      }

      updateTransportUI();
      startRenderLoop();
      return true;
    } catch (e) {
      if (token === playbackToken) {
        console.error('Piano visualizer playback error:', e);
        isPlaying = false;
        isPaused = false;
        playbackStarting = false;
        pauseOffset = 0;
        stopFluidPlayer();
        updateTransportUI();
        showLoading('Playback error: ' + (e.message || e), 0);
      }
      return false;
    }
  }

  function pausePlayback() {
    if (!isPlaying) return;
    pauseOffset = currentPlayTime();
    isPaused = true;
    stopFluidPlayer();
    updateTransportUI();
    renderFrame();
  }

  function resumePlayback() {
    if (!isPaused) return;
    startPlayback(pauseOffset);
  }

  function stopPlayback(resetOffset = true) {
    if (recording) finishVideoRender(currentPlayTime() < totalDuration - 0.15);
    isPlaying = false;
    isPaused = false;
    playbackStarting = false;
    if (resetOffset) {
      pauseOffset = 0;
      isScrubbing = false;
      seekWasPlaying = false;
    }
    stopFluidPlayer();
    updateTransportUI();
    renderFrame();
  }

  // ─── Transport buttons ───────────────────────────────────────────────
  if (btnPlay) {
    btnPlay.addEventListener('click', () => {
      if (isPlaying && !isPaused) pausePlayback();
      else if (isPaused) resumePlayback();
      else startPlayback(pauseOffset);
    });
  }
  if (btnStop)  btnStop.addEventListener('click', () => stopPlayback());

  const renderButton = tool('render-video');
  const videoPanel = tool('video');
  const videoField = name => tool('video-' + name);
  const videoPresets = {
    fast: {fps:30, bitrate:6e6}, high: {fps:60, bitrate:12e6}, ultra: {fps:60, bitrate:40e6},
  };
  function videoSettings() {
    const settings = loadSheetsSettingsSync();
    const value = settings.visualizer_video || {};
    const preset = ['fast','high','ultra','custom'].includes(value.preset) ? value.preset : 'high';
    const hardware = ['prefer-hardware','prefer-software'].includes(value.hardware) ? value.hardware : 'no-preference';
    const framing = ['landscape','portrait','square'].includes(value.framing) ? value.framing : 'window';
    const format = settings.visualizer_video_format === 'webm' ? 'webm' : 'mp4';
    const quality = videoPresets[preset] || {
      fps: Number.isInteger(value.fps) && value.fps >= 1 && value.fps <= 120 ? value.fps : 60,
      bitrate: Number.isInteger(value.bitrate) && value.bitrate % 1e5 === 0 && value.bitrate >= 1e6 && value.bitrate <= 150e6 ? value.bitrate : 12e6,
      longEdge: Number.isInteger(value.longEdge) && value.longEdge >= 2 && value.longEdge <= 3840 ? value.longEdge : 1920,
    };
    return {framing, preset, hardware, format, ...quality};
  }
  let video = videoSettings();
  function showAdvanced(open) {
    videoField('options').hidden = !open;
    videoField('advanced').setAttribute('aria-expanded', String(open));
  }
  let videoCheck = 0;
  async function probeVideo(frame, config, settings, style) {
    const scene = settings.visualizer_scenes?.[style] || {};
    const mode = artwork.normalizeBackground(scene.mode || settings.visualizer_background);
    if (!window.loadVideoExporter || mode === 'video' || (mode === 'image' && /\.gif$/i.test(scene.media_url || '')) ||
        (currentSfUrl === BUILTIN_PIANO && !window.OfflineAudioContext)) return {};
    const exporter = await window.loadVideoExporter();
    const check = options => exporter.offlineVideoCodec(frame.bitmapWidth, frame.bitmapHeight,
      totalDuration, audioCtx.sampleRate, config.format, options);
    let codec = await check(config);
    let fallback = false;
    if (!codec && config.hardware !== 'no-preference') {
      codec = await check({...config, hardware:'no-preference'});
      fallback = !!codec;
    }
    return {exporter, codec, fallback, image:mode === 'image' && scene.media_url};
  }
  function updateVideoPanel() {
    if (videoPanel.hidden) return;
    const frame = getVideoSize();
    if (!frame) return;
    for (const key of ['framing','preset','format','hardware','fps']) videoField(key).value = video[key];
    videoField('width').value = frame.bitmapWidth;
    videoField('height').value = frame.bitmapHeight;
    videoField('bitrate').value = video.bitrate / 1e6;
    const mb = Math.ceil((video.bitrate + 160000) * totalDuration / 8e6);
    const summary = `${frame.bitmapWidth} × ${frame.bitmapHeight} · ${video.fps} fps · ${video.bitrate/1e6} Mbps · About ${mb} MB`;
    const display = videoField('summary');
    display.textContent = summary;
    const revision = ++videoCheck;
    probeVideo(frame, {...video}, loadSheetsSettingsSync(), visualStyle).then(({codec, fallback}) => {
      if (revision !== videoCheck || videoPanel.hidden) return;
      const notes = [summary];
      if (fallback) notes.push('Selected encoder unavailable. Using Automatic.');
      if (codec && codec !== 'avc' && video.format === 'mp4') notes.push('MP4 unavailable. Using WebM.');
      if (!codec) notes.push(recordingTypes(video.format).length
        ? 'Real-time recording with automatic encoding. Frame rate may vary.'
        : 'No encoder available. Try Fast or another format.');
      display.textContent = notes.join(' · ');
    }).catch(() => {
      if (revision === videoCheck && !videoPanel.hidden) display.textContent = summary + ' · Could not check encoder support.';
    });
  }
  function showVideoPanel(open) {
    if (open && editingHands) tool('edit-hands').click();
    videoPanel.hidden = !open;
    renderButton.setAttribute('aria-expanded', String(open));
    if (open) {
      parent.postMessage({type:'converter-open-render'}, location.origin);
      showAdvanced(video.preset === 'custom');
      updateVideoPanel();
      videoField('framing').focus();
    }
  }
  tool('appearance')?.addEventListener('click', () => showVideoPanel(false));
  tool('edit-hands').addEventListener('click', () => showVideoPanel(false));
  videoField('close').addEventListener('click', () => { showVideoPanel(false); renderButton.focus(); });
  videoField('advanced').addEventListener('click', () => {
    if (videoPanel.reportValidity()) showAdvanced(videoField('options').hidden);
  });
  videoPanel.addEventListener('change', event => {
    const input = event.target;
    const key = input.id.slice('pv-video-'.length);
    if (!input.validity.valid) return;
    if (key === 'preset' && input.value !== 'custom') {
      video = {...video, preset:input.value, ...videoPresets[input.value]};
      delete video.longEdge;
    } else if (['format','framing','hardware'].includes(key)) {
      video[key] = input.value;
    } else {
      const frame = getVideoSize();
      if (!frame) return;
      const longest = Math.max(frame.bitmapWidth, frame.bitmapHeight);
      const original = key === 'width' ? frame.bitmapWidth : frame.bitmapHeight;
      video.longEdge = key === 'width' || key === 'height' ? Math.min(3840, Math.round(input.valueAsNumber * longest / original)) : longest;
      if (key === 'fps') video.fps = input.valueAsNumber;
      if (key === 'bitrate') video.bitrate = Math.round(input.valueAsNumber * 1e6);
      video.preset = 'custom';
      showAdvanced(true);
    }
    updateVideoPanel();
    const {format, ...config} = video;
    void saveSheetsSettings({...loadSheetsSettingsSync(), visualizer_video_format:format, visualizer_video:config});
    requestFrame();
  });
  function setRenderControlsBusy(busy) {
    [btnPlay, btnStop, seekBar, volumeSlider, volumeIcon, tool('appearance'),
      tool('toggle-left'), tool('toggle-right')].forEach(control => {
      if (control) control.disabled = busy;
    });
    setHandEditorBusy(busy);
    updateSoundFontControl();
  }
  function saveVideo(blob, job) {
    const {filename, format} = job;
    const extension = blob.type.startsWith('video/mp4') ? 'mp4' : 'webm';
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = (window.ConverterNames.download(filename).replace(/\.(mid|midi)$/i, '') || 'visualizer') + '-visualizer.' + extension;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    toolStatus(format !== extension ? 'MP4 encoding unavailable. Downloading WebM instead.' : 'Video download started.');
  }
  function finishVideoRender(cancelled = false) {
    const job = recording;
    if (!job) return;
    recording = null;
    job.cancelled = cancelled;
    renderButton.textContent = 'Render video';
    setRenderControlsBusy(false);
    if (job.recorder.state !== 'inactive') job.recorder.stop();
    requestFrame();
    if (job.hands) void window.refreshPianoHands(job.hands);
    applyDeferredSoundFont();
  }
  function recordingTypes(format) {
    if (!window.MediaRecorder || !canvas.captureStream) return [];
    const types = ['video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm'];
    if (format === 'mp4') types.unshift('video/mp4;codecs=avc1.64002a,mp4a.40.2', 'video/mp4');
    return types.filter(type => MediaRecorder.isTypeSupported(type));
  }
  async function renderRealtimeVideo({format, frameSize, config}) {
    const supported = recordingTypes(format);
    if (!supported.length) { toolStatus('Video recording is unavailable in this viewer.'); return; }
    resizeCanvas(frameSize);
    const videoStream = canvas.captureStream(config.fps);
    videoStream.getVideoTracks()[0].contentHint = 'detail';
    const audioDestination = audioCtx.createMediaStreamDestination();
    gainNode.connect(audioDestination);
    const stream = new MediaStream([...videoStream.getVideoTracks(), ...audioDestination.stream.getAudioTracks()]);
    const chunks = [];
    let recorder;
    for (const mimeType of supported) {
      try {
        recorder = new MediaRecorder(stream, {mimeType, videoBitsPerSecond: config.bitrate, audioBitsPerSecond: 160000});
        break;
      } catch (_) { /* Some webviews advertise encoders unavailable on this device. */ }
    }
    if (!recorder) {
      gainNode.disconnect(audioDestination);
      stream.getTracks().forEach(track => track.stop());
      toolStatus('No supported video encoder is available.');
      return;
    }
    const job = { recorder, frameSize, format, cancelled: false, filename: currentFilename };
    recorder.ondataavailable = event => { if (event.data.size) chunks.push(event.data); };
    recorder.onerror = () => {
      if (recording === job) {
        finishVideoRender(true);
        stopPlayback();
        toolStatus('Video recording failed.');
      }
    };
    recorder.onstop = () => {
      gainNode.disconnect(audioDestination);
      stream.getTracks().forEach(track => track.stop());
      if (job.cancelled || !chunks.length) return;
      saveVideo(new Blob(chunks, {type: recorder.mimeType}), job);
    };
    recording = job;
    setRenderControlsBusy(true);
    renderButton.textContent = 'Cancel render';
    const notice = format === 'mp4' && !recorder.mimeType.startsWith('video/mp4') ? 'MP4 unavailable. Using WebM. ' : '';
    toolStatus(notice + 'Recording in real time. Keep this tab visible. Frame rate depends on playback speed.', true);
    try {
      renderFrame();
      recorder.start(1000);
      // Leave the SoundFont buffer's startup silence out of the capture.
      if (currentSfUrl !== BUILTIN_PIANO) recorder.pause();
      const started = await startPlayback(0);
      if (!started && recording === job) {
        finishVideoRender(true);
        toolStatus('Playback could not start. Video render cancelled.');
      }
    } catch (error) {
      if (recorder.state === 'inactive') {
        gainNode.disconnect(audioDestination);
        stream.getTracks().forEach(track => track.stop());
      }
      if (recording === job) finishVideoRender(true);
      toolStatus('Could not start video recording: ' + error.message);
    }
  }

  async function renderOfflineAudio(duration, signal) {
    const sampleRate = audioCtx.sampleRate;
    const length = Math.ceil(duration * sampleRate);
    const volume = gainNode.gain.value;
    if (currentSfUrl === BUILTIN_PIANO) {
      const context = new OfflineAudioContext(2, length, sampleRate);
      const gain = context.createGain();
      gain.gain.value = volume;
      gain.connect(context.destination);
      for (const note of allNotes) {
        if (note.velocity <= 0 || note.channel === 9 || handEnabled[note.hand || handFor(note)] === false) continue;
        scheduleBasicVoice(context, gain, note, note.start, Math.max(note.start + 0.02, note.releaseEnd));
      }
      return await context.startRendering();
    }

    // Keep the loaded bank in WASM even when it is too large to load twice.
    if (audioCtx.state === 'running') await audioCtx.suspend();
    signal.throwIfAborted();
    const audio = audioCtx.createBuffer(2, length, sampleRate);
    const left = audio.getChannelData(0), right = audio.getChannelData(1);
    try {
      if (!await playFluidMidi({data: cloneMidiBuffer(), notes: midi.routes || allNotes}, playbackToken)) throw Error('Could not start offline MIDI synthesis.');
      for (let start = 0; start < length; start += 8192) {
        signal.throwIfAborted();
        const end = Math.min(start + 8192, length);
        synth.render([left.subarray(start, end), right.subarray(start, end)]);
        for (let index = start; index < end; index++) { left[index] *= volume; right[index] *= volume; }
        if (start % 65536 === 0) await new Promise(resolve => setTimeout(resolve, 0));
      }
      return audio;
    } finally {
      stopFluidPlayer();
    }
  }

  async function exportOfflineVideo(job) {
    const settings = loadSheetsSettingsSync();
    const style = visualStyle;
    const {frameSize, config} = job;
    const {exporter, codec, fallback, image} = await probeVideo(frameSize, config, settings, style);
    const signal = job.controller.signal;
    signal.throwIfAborted();
    if (!codec) { toolStatus('Offline encoding unavailable. Switching to real-time recording.', true); return; }
    if (fallback) config.hardware = 'no-preference';
    toolStatus('Preparing audio for offline export…', true);
    renderFrame();
    const notice = job.format === 'mp4' && codec !== 'avc' ? 'MP4 unavailable. Using WebM. ' : '';
    if (image) await sceneMedia?.decode();
    signal.throwIfAborted();
    job.drawing = true;
    if (animFrameId) { cancelAnimationFrame(animFrameId); animFrameId = null; }
    particles.length = 0;
    crayonTime = 0;
    const duration = totalDuration;
    const audio = await renderOfflineAudio(duration, signal);
    signal.throwIfAborted();
    resizeCanvas(frameSize);
    return await exporter.renderOfflineVideo({canvas, codec, audio, duration, signal, config,
      draw: time => renderFrame({time, settings, style}),
      progress: percent => { if (!signal.aborted) toolStatus(notice + `Rendering offline · ${percent}%`, true); },
    });
  }

  if (renderButton) renderButton.addEventListener('click', () => {
    if (offlineRender) {
      offlineRender.controller.abort();
      renderButton.disabled = true;
      toolStatus('Cancelling video render…', true);
      return;
    }
    if (recording) { finishVideoRender(true); stopPlayback(); toolStatus('Video render cancelled.'); return; }
    showVideoPanel(videoPanel.hidden);
  });
  videoPanel.addEventListener('submit', async event => {
    event.preventDefault();
    if (offlineRender || recording || videoPanel.hidden) return;
    if (!midi || !synthReady || !gainNode || soundFontLoad || importingSoundFont) {
      toolStatus('Wait for the MIDI and SoundFont to finish loading before rendering.'); return;
    }
    const frameSize = getVideoSize();
    if (!frameSize) return;
    stopPlayback();
    showVideoPanel(false);
    renderButton.focus();
    const job = {controller: new AbortController(), filename: currentFilename, format:video.format,
      frameSize, config:{...video}, drawing: false};
    offlineRender = job;
    setRenderControlsBusy(true);
    renderButton.textContent = 'Cancel render';
    toolStatus('Preparing video export…', true);
    job.finished = exportOfflineVideo(job).catch(error => {
      if (!job.controller.signal.aborted) console.warn('Offline export could not finish:', error);
    });
    const blob = await job.finished;
    offlineRender = null;
    if (job.hands) void window.refreshPianoHands(job.hands);
    renderButton.disabled = false;
    renderButton.textContent = 'Render video';
    setRenderControlsBusy(false);
    particles.length = 0;
    startRenderLoop();
    if (job.controller.signal.aborted) toolStatus('Video render cancelled.');
    else if (blob) saveVideo(blob, job);
    else {
      try { await renderRealtimeVideo(job); }
      catch (error) { toolStatus('Could not start video recording: ' + error.message); }
      finally { if (!recording) requestFrame(); }
    }
    applyDeferredSoundFont();
  });

  if (seekBar) {
    seekBar.addEventListener('input', () => {
      const t = parseFloat(seekBar.value);
      if (!isScrubbing) {
        isScrubbing = true;
        seekWasPlaying = isPlaying && !isPaused;
        if (seekWasPlaying) stopPlayback(false);
      }
      pauseOffset = clamp(finiteNumber(t, 0), 0, totalDuration || 0);
      seekBar.style.setProperty('--seek-pct', ((pauseOffset / (totalDuration || 1)) * 100) + '%');
      requestFrame();
    });
    seekBar.addEventListener('change', () => {
      if (!isScrubbing) return;
      isScrubbing = false;
      if (seekWasPlaying) {
        seekWasPlaying = false;
        startPlayback(pauseOffset);
      }
    });
  }

  window.seekPianoPlayback = time => {
    if (!midi || !seekBar || seekBar.disabled || !Number.isFinite(time)) return;
    seekBar.value = clamp(time, 0, totalDuration);
    seekBar.dispatchEvent(new Event('input'));
    seekBar.dispatchEvent(new Event('change'));
    updateTransportUI();
    renderFrame();
  };

  document.addEventListener('keydown', e => {
    if (modal.classList.contains('hidden')) return;
    if (e.key === 'Escape') {
      if (offlineRender || recording) renderButton.click();
      else if (!videoPanel.hidden) videoField('close').click();
      else if (editingHands) tool('edit-hands').click();
      return;
    }
    if (recording || offlineRender) return;
    if (e.target.closest('input, select, button, textarea, [contenteditable="true"]')) return;
    if (e.key === ' ') {
      e.preventDefault();
      if (isPlaying && !isPaused) pausePlayback();
      else if (isPaused) resumePlayback();
      else startPlayback(pauseOffset);
    }
  });

  // ─── Canvas resize ───────────────────────────────────────────────────
  const hostFrame = window.frameElement;
  const playerShell = hostFrame?.closest('.converter-player');
  function getStageSize() {
    const stage = canvas ? canvas.parentElement : null;
    if (!stage) return { width: 0, height: 0 };
    const rect = stage.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return {width:0, height:0};
    // Preserve the closed-window composition when a panel or status row takes up preview space.
    const panelHeight = playerShell
      ? playerShell.clientHeight - (hostFrame.offsetHeight - hostFrame.clientHeight) - window.innerHeight
      : 0;
    const width = Math.round(rect.width);
    const height = Math.round(rect.height + panelHeight
      + videoPanel.offsetHeight + tool('tools-status').offsetHeight + tool('hand-editor').offsetHeight);
    if (videoPanel.hidden && !offlineRender) return {width, height};
    const ratio = {landscape:16/9, portrait:9/16, square:1}[video.framing];
    if (!ratio) return {width, height};
    return {width:Math.min(width, height * ratio), height:Math.min(height, width / ratio)};
  }

  function getVideoSize() {
    const size = getStageSize();
    if (size.width <= 0 || size.height <= 0) return null;
    const long = Math.max(size.width, size.height), short = Math.min(size.width, size.height);
    const scale = video.preset === 'custom'
      ? Math.min(video.longEdge / long, 3840 / long, Math.sqrt(3840 * 2160 / (long * short)))
      : Math.min(1920 / long, 1080 / short) * (video.preset === 'ultra' ? 2 : 1);
    const even = px => Math.max(2, 2 * Math.round(px * scale / 2));
    const bitmapWidth = even(size.width), bitmapHeight = even(size.height);
    if (bitmapWidth * bitmapHeight > 3840 * 2160) {
      return {...size, bitmapWidth, bitmapHeight:bitmapHeight - 2};
    }
    return {...size, bitmapWidth, bitmapHeight};
  }

  function resizeCanvas(size = recording?.frameSize ?? getStageSize()) {
    if (!canvas || !ctx) return false;

    if (size.width <= 0 || size.height <= 0) return false;

    const previewScale = loadSheetsSettingsSync().visualizer_performance_mode === true ? 0.75 : 1;
    const dpr = Math.max(1, window.devicePixelRatio || 1) * previewScale;
    const bitmapW = size.bitmapWidth ?? Math.max(1, Math.round(size.width * dpr));
    const bitmapH = size.bitmapHeight ?? Math.max(1, Math.round(size.height * dpr));

    if (
      canvas.width === bitmapW &&
      canvas.height === bitmapH &&
      canvasCssWidth === size.width &&
      canvasCssHeight === size.height
    ) {
      return false;
    }

    canvasCssWidth = size.width;
    canvasCssHeight = size.height;
    canvas.width = bitmapW;
    canvas.height = bitmapH;
    canvas.style.aspectRatio = String(size.width / size.height);
    // Fit the stage regardless of the bitmap resolution or open tool panels.
    canvas.style.width = (100 * size.width / size.height) + 'cqh';
    ctx.setTransform(bitmapW / size.width, 0, 0, bitmapH / size.height, 0, 0);
    computeKeyLayout(size.width);
    return true;
  }

  window.addEventListener('resize', () => { requestFrame(); updateVideoPanel(); });
  reduceMotion.addEventListener?.('change', requestFrame);

  if (window.ResizeObserver && canvas.parentElement) {
    const stageResizeObserver = new ResizeObserver(requestFrame);
    stageResizeObserver.observe(canvas.parentElement);
  }

  // ─── Render loop ─────────────────────────────────────────────────────
  // Cached background gradient (rebuilt only when canvas size changes)
  let bgGradient = null;
  let bgGradientKey = '';
  let backdrop = null;
  let sceneMediaKey = '';
  let sceneMedia = null;
  let sceneMediaPlayPending = false;
  let sceneError = '';

  function drawSceneMedia(scene, width, height) {
    const url = window.resolveVisualizerBackground(scene.media_url);
    if (!url) {
      if(scene.media_url&&sceneError!=='Background unavailable. Import an image or video from Appearance.'){
        sceneError='Background unavailable. Import an image or video from Appearance.';toolStatus(sceneError);
      }
      return false;
    }
    const type = scene.media_type;
    if (type !== 'image' && type !== 'video') return false;
    const key = type + ':' + url;
    if (sceneMediaKey !== key) {
      if (sceneMedia?.tagName === 'VIDEO') { sceneMedia.pause(); sceneMedia.removeAttribute('src'); sceneMedia.load(); }
      sceneMediaKey = key;
      sceneMediaPlayPending = false;
      if(tool('tools-status').textContent===sceneError)toolStatus('');
      sceneError='';
      sceneMedia = type === 'image' ? new Image() : document.createElement('video');
      const media=sceneMedia;
      media.crossOrigin='anonymous';
      const loaded=()=>{if(media!==sceneMedia)return;if(tool('tools-status').textContent===sceneError)toolStatus('');sceneError='';if(visualizerActive)renderFrame();};
      media.onerror=()=>{if(media===sceneMedia){sceneError='Could not load background. Try another image or video.';toolStatus(sceneError);if(visualizerActive)renderFrame();}};
      if (type === 'image') sceneMedia.onload = loaded;
      else {
        sceneMedia.muted = true; sceneMedia.loop = true; sceneMedia.playsInline = true;
        sceneMedia.preload = 'auto';
        sceneMedia.onloadeddata=loaded;
      }
      sceneMedia.src = url;
    }
    if (type === 'video' && !sceneError && visualizerActive && !reduceMotion.matches && !modal.classList.contains('hidden') && sceneMedia.paused && !sceneMediaPlayPending) {
      sceneMediaPlayPending = true;
      const media=sceneMedia;
      media.play().catch(()=>{if(media===sceneMedia){sceneError='Could not play video background. Try another video or an image.';toolStatus(sceneError);}}).finally(()=>{if(media===sceneMedia)sceneMediaPlayPending=false;});
    }
    if (type === 'video' && reduceMotion.matches && !sceneMedia.paused) sceneMedia.pause();
    if(sceneError)return false;
    const mediaWidth = type === 'image' ? sceneMedia.naturalWidth : sceneMedia.videoWidth;
    const mediaHeight = type === 'image' ? sceneMedia.naturalHeight : sceneMedia.videoHeight;
    if (!mediaWidth || !mediaHeight) return false;
    const scale = Math.max(width / mediaWidth, height / mediaHeight);
    const drawWidth = mediaWidth * scale, drawHeight = mediaHeight * scale;
    ctx.drawImage(sceneMedia, (width - drawWidth) / 2, (height - drawHeight) / 2, drawWidth, drawHeight);
    return true;
  }

  // Spark particles rising from active keys
  const MAX_PARTICLES = 150;
  const particles = [];
  let lastFrameTs = 0;
  let crayonTime = 0;
  const keyDepth = {};

  function lowerBoundByStart(value) {
    let lo = 0, hi = allNotes.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (allNotes[mid].start < value) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  function keyTravel(seconds, duration) {
    const p = clamp01(seconds / duration);
    return p * p * (3 - 2 * p);
  }

  // Sample the song clock directly so seeking, pausing and video frames reproduce the same light.
  function expressionAt(t, colorFor, still, resonance, lumenKeys) {
    const keys = {}, strikes = [];
    let energy = 0, bass = 0, wave = null;
    let chordStart = -Infinity, chordPower = 0, chordX = 0;
    for (let i = lowerBoundByStart(t - maxNoteDuration - 2.5); i < allNotes.length; i++) {
      const note = allNotes[i];
      const age = t - note.start;
      if (age < 0) break;
      const kl = pianoKeyLayout[note.midi];
      const hand = handFor(note);
      if (!kl || handEnabled[hand] === false || note.velocity <= 0) continue;
      const release = Math.max(0, t - note.end);
      const pedal = Math.min(release, (note.releaseEnd ?? note.end) - note.end);
      const held = Math.exp(-2 * pedal - 7 * (release - pedal));
      const power = note.velocity ** 2;
      if (!still) {
        const swell = resonance
          ? power * (1 - Math.exp(-age * 9)) * (0.72 * Math.exp(-age * 1.9) + 0.28 * Math.exp(-release * 3))
          : (1 - Math.exp(-age * 12)) * power * (0.65 * Math.exp(-age * 2.8) + 0.35 * held);
        energy += swell;
        bass += swell * clamp01((65 - note.midi) / 25);
        if (note.start - chordStart > 0.055) {
          chordStart = note.start;
          chordPower = 0;
          chordX = 0;
        }
        chordPower += power;
        chordX += (kl.x + kl.width / 2) * power;
        const progress = (t - chordStart) / 1.3;
        if (progress < 1 && chordPower > 0.9) {
          const strength = Math.min(1, (chordPower - 0.9) * 0.65) * (1 - progress) ** 2;
          if (!wave || strength > wave.strength) wave = { progress, strength, x: chordX / chordPower };
        }
      }
      const alpha = still ? Number(t < note.end) : held;
      if (alpha < 0.01 && (still || age >= 1)) continue;
      const col = colorFor(note, hand);
      if (!still && age < 1) strikes.push({kl, col, age, note, seed: i});
      if (alpha < 0.01) continue;
      const prev = keys[note.midi];
      const down = t < note.end;
      if (prev && (prev.down && !down || prev.down === down && prev.velocity * prev.alpha > note.velocity * alpha)) continue;
      // A short tap starts its return from the depth reached at physical key-up.
      const depth = still ? 0 : lumenKeys
        ? keyTravel(Math.min(age, note.end - note.start), 0.042) * (1 - keyTravel(release, 0.09))
        : (1 - Math.exp(-age * 65)) * Math.max(0, 1 - release * 12) ** 2;
      keys[note.midi] = {col, velocity: note.velocity, alpha, depth, down, release, age: still ? Infinity : age};
    }
    return {keys, strikes, energy: 1 - Math.exp(-energy * 0.47), bass: 1 - Math.exp(-bass), wave};
  }

  function spawnParticles(kl, col, velocity, playheadY, dt) {
    if (particles.length >= MAX_PARTICLES) return;
    let count = (10 + velocity * 35) * dt;
    while (count > 0 && particles.length < MAX_PARTICLES) {
      if (count < 1 && Math.random() > count) break;
      particles.push({
        x: kl.x + Math.random() * kl.width,
        y: playheadY - Math.random() * 3,
        vx: (Math.random() - 0.5) * 20,
        vy: -(35 + Math.random() * 75) * (0.6 + velocity * 0.8),
        life: 1,
        decay: 1.1 + Math.random() * 1.5,
        size: 1 + Math.random() * 2,
        col,
      });
      count -= 1;
    }
  }

  function updateAndDrawParticles(dt) {
    if (particles.length === 0) return;
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    let w = 0;
    for (let i = 0; i < particles.length; i++) {
      const p = particles[i];
      p.life -= p.decay * dt;
      if (p.life <= 0) continue;
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      ctx.fillStyle = `rgba(${p.col[0]},${p.col[1]},${p.col[2]},${p.life * 0.85})`;
      ctx.fillRect(p.x, p.y, p.size, p.size);
      particles[w++] = p;
    }
    particles.length = w;
    ctx.restore();
  }

  // Web Audio advances in blocks. Follow the display between blocks and
  // nudge its phase toward the audio clock without delaying a seek.
  let frameToken = -1, frameStamp = 0, frameTime = 0;
  function playbackFrameTime(stamp) {
    const audio = currentPlayTime();
    if (!Number.isFinite(stamp) || audioCtx?.state !== 'running' ||
        !isPlaying || isPaused || waitingForAudio() || audio >= totalDuration) {
      frameToken = -1;
      return audio;
    }
    const step = (stamp - frameStamp) / 1000;
    const predicted = frameTime + step;
    const error = audio - predicted;
    const tracking = frameToken === playbackToken && step > 0 && step < 0.08 && Math.abs(error) < 0.025;
    frameToken = playbackToken;
    frameStamp = stamp;
    frameTime = tracking ? predicted + error * (1 - Math.exp(-step / 0.09)) : audio;
    return Math.min(frameTime, totalDuration);
  }

  function startRenderLoop() {
    if (!visualizerActive || animFrameId || offlineRender?.drawing) return;
    lastFrameTs = performance.now();
    renderFrame();
  }

  function requestFrame() {
    if (!visualizerActive || animFrameId || offlineRender?.drawing || modal.classList.contains('hidden')) return;
    animFrameId = requestAnimationFrame(stamp => {
      animFrameId = null;
      renderFrame(undefined, stamp);
    });
  }

  function renderFrame(exportFrame, stamp) {
    if (recording?.recorder.state === 'paused' && !waitingForAudio()) recording.recorder.resume();
    if (!exportFrame && (recording || (isPlaying && !isPaused))) requestFrame();
    if (scoreMode) { updatePlaybackControls(currentPlayTime()); return; }
    if (!ctx || !canvas) return;
    if (offlineRender?.drawing && !exportFrame) return;
    if (!exportFrame) resizeCanvas();
    const W = canvasCssWidth;
    const H = canvasCssHeight;
    if (W <= 0 || H <= 0) return;

    const now = performance.now();
    const dt = exportFrame ? Math.min(exportFrame.time, 1 / 30) : clamp((now - lastFrameTs) / 1000, 0, 0.05);
    lastFrameTs = now;

    const viewSettings = exportFrame?.settings ?? loadSheetsSettingsSync();
    const style        = exportFrame?.style ?? visualStyle;
    const PPS          = clamp(Number(viewSettings.visualizer_speed) || 200, 50, 800);
    const theme        = artwork.styles[style];
    const resonance = style === 'resonance';
    const lumen = style === 'lumen';
    const scene = viewSettings.visualizer_scenes?.[style] || {};
    const rising = lumen && scene.direction === 'rising';
    const keyboardStyle = artwork.effectiveKeyboard(scene.keyboard,style);
    const keyTheme = keyboardStyle === 'theme' ? style : keyboardStyle;
    const lumenKeys = keyTheme === 'lumen';
    const t = exportFrame?.time ?? playbackFrameTime(stamp);
    const hands = (scene.animated_hands ?? lumen) === true && !reduceMotion.matches;
    const camera = (scene.camera_motion ?? lumen) === true && !reduceMotion.matches;
    // A stopped preview precedes the first strike. A playing or exported frame at zero includes it.
    const noteTime = !exportFrame && (!isPlaying || waitingForAudio()) && t === 0 ? -1 : t;
    const performanceView = motion && (hands || camera) && allNotes.length > 0;
    if (performanceView && !motionPlanned) {
      window.PianoMotion.plan(motion, allNotes, handFor, allCCEvents);
      motionPlanned = true;
    }
    const frameSeconds = exportFrame ? 1 / (offlineRender?.config.fps || 60)
      : isPlaying && !isPaused && Number.isFinite(stamp) ? dt : 0;
    const frame = performanceView ? window.PianoMotion.view(motion, handEnabled, t, W/H, camera, hands, noteTime < 0, frameSeconds) : null;
    const unit = W/(frame?.span ?? 52);
    const PIANO_HEIGHT = frame ? frame.height * unit
      : lumenKeys ? Math.min(H * 0.46, 4.3 * W / 52) : Math.min(120,Math.max(60,H*0.18));
    const BK_RATIO     = lumenKeys ? 0.67 : 0.63;
    const frontY = frame?.hands.length ? H - frame.belowKeys * unit : H;
    const playheadY = frontY - PIANO_HEIGHT;
    const slope = frame?.slope ?? 0;
    const noteAreaH    = playheadY;

    const animating = !!exportFrame || isPlaying && !isPaused;
    const noteStyle = artwork.effectiveNoteStyle(scene.notes,style);
    const showSheet = scene.sheet ?? (style === 'symphony');
    const sheetStyle = artwork.effectiveSheetStyle(scene.sheet_style,style);
    const animateCrayon = (noteStyle === 'sketch' || keyboardStyle === 'sketch' || (showSheet && sheetStyle === 'sketch')) && !reduceMotion.matches;
    if (theme.reactive && animateCrayon) crayonTime = t;
    else if (animateCrayon && !isPaused && !document.hidden && !modal.classList.contains('hidden')) {
      crayonTime += dt;
      if (!exportFrame) requestFrame();
    }

    // ── Background (cached vertical gradient) ──
    const blackRatio = keyboardStyle === 'ivory' ? 0.46 : 0.58;
    const offset = frame ? W/2 - frame.center*unit : 0;
    if (layoutBlackRatio !== blackRatio || pianoKeyLayout[minNote]?.width !== unit || pianoKeyLayout[minNote]?.x !== offset) {
      computeKeyLayout(unit*52, blackRatio, offset);
    }
    const sceneMode = artwork.normalizeBackground(scene.mode || viewSettings.visualizer_background);
    const backgroundStyle = sceneMode === 'theme' ? style : sceneMode;
    const background = artwork.styles[backgroundStyle];
    const palette = background || theme;
    const requestedColor = scene.color || viewSettings.visualizer_background_color;
    const sceneColor = /^#[0-9a-f]{6}$/i.test(requestedColor) ? requestedColor : '#172033';
    const backdropH = frame ? H : playheadY;
    const gradKey = W + 'x' + H + ':' + backdropH + style + sceneMode + sceneColor;
    if (!bgGradient || bgGradientKey !== gradKey) {
      if (sceneMode === 'solid') bgGradient = sceneColor;
      else if (sceneMode === 'spotlight') {
        bgGradient = ctx.createRadialGradient(W * 0.5, H * 0.22, 0, W * 0.5, H * 0.3, Math.max(W, H) * 0.75);
        bgGradient.addColorStop(0, sceneColor);
        bgGradient.addColorStop(1, theme.background[2]);
      } else {
        bgGradient = ctx.createLinearGradient(0, 0, 0, H);
        bgGradient.addColorStop(0, palette.background[0]);
        bgGradient.addColorStop(0.55, palette.background[1]);
        bgGradient.addColorStop(1, palette.background[2]);
      }
      backdrop = background?.reactive && backdropH > 0 ? artwork.backdrop(backgroundStyle, W, backdropH, bgGradient) : null;
      bgGradientKey = gradKey;
    }
    if (backdrop) {
      ctx.drawImage(backdrop, 0, 0);
      // Clear the recess behind depressed keys, including fractional pixels after a resize.
      ctx.fillStyle = theme.black[2];
      ctx.fillRect(0, playheadY, W, PIANO_HEIGHT);
    } else {
      ctx.fillStyle = bgGradient;
      ctx.fillRect(0, 0, W, H);
    }
    const hasMedia = (sceneMode === 'image' || sceneMode === 'video') && drawSceneMedia(scene, W, H);
    if (hasMedia) {
      if (!exportFrame && !reduceMotion.matches && (sceneMode === 'video' || /\.gif$/i.test(scene.media_url))) requestFrame();
      ctx.fillStyle = `rgba(0,0,0,${clamp(Number(scene.dim ?? 25) || 0, 0, 80) / 100})`;
      ctx.fillRect(0, 0, W, H);
    }
    if (sceneMode !== 'image' && sceneMode !== 'video') {
      if(sceneMedia?.tagName==='VIDEO'){sceneMedia.pause();sceneMedia.removeAttribute('src');sceneMedia.load();}
      if(tool('tools-status').textContent===sceneError)toolStatus('');
      sceneMedia=null;sceneMediaKey='';sceneError='';
    }
    const colorByHands = viewSettings.hand_color_mode !== 'tracks';
    const handColors = Object.fromEntries(['left', 'right'].map(hand => [hand,
      (viewSettings['hand_' + hand + '_color'] || (hand === 'left' ? '#38bdf8' : '#f472b6')).slice(1).match(/../g).map(v => parseInt(v, 16))]));
    const colorFor = (note, hand) => colorByHands && hand ? handColors[hand] : theme.colors[note.track % theme.colors.length];
    const still = reduceMotion.matches;
    // Sample the MIDI once, even when only the background responds to the music.
    const reaction = theme.reactive || lumenKeys || backdrop
      ? expressionAt(noteTime, colorFor, still, backdrop ? backgroundStyle === 'resonance' : resonance, lumenKeys) : null;
    const keyExpression = theme.reactive || lumenKeys ? reaction : null;
    const expression = theme.reactive ? reaction : null;
    const solar = style === 'supernova';
    if (showSheet && playheadY > 0) {
      const base = sceneMode === 'solid' || sceneMode === 'spotlight' ? sceneColor : palette.background[1];
      const [r, g, b] = base.slice(1).match(/../g).map(v => parseInt(v, 16));
      const dark = hasMedia || (r * 0.299 + g * 0.587 + b * 0.114 < 140);
      if (!sheetLayout && allNotes.length && !still) sheetLayout = artwork.arrangeStaff(allNotes, handFor, midi?.header);
      ctx.save();
      ctx.beginPath(); ctx.rect(0, 0, W, playheadY); ctx.clip();
      const sheetHitColor = /^#[0-9a-f]{6}$/i.test(scene.sheet_hit_color) ? scene.sheet_hit_color : null;
      artwork.staff(ctx, W, playheadY, still ? 0 : t, still || !sheetLayout ? [[], []] : sheetLayout, midi?.header, handEnabled, dark, sheetStyle, still ? null : crayonTime, sheetHitColor);
      ctx.restore();
    }
    function lighting(height, reflected) {
      ctx.save();
      if (reflected) { ctx.translate(0,H); ctx.scale(1,-1); }
      ctx.beginPath(); ctx.rect(0, 0, W, height); ctx.clip();
      if (backgroundStyle === 'resonance') {
        const colors = colorByHands ? [handColors.left, handColors.right] : theme.colors;
        artwork.atmosphere(ctx, W, height, still ? 0 : t, reaction.energy, reaction.bass,
          viewSettings.visualizer_particles !== false, reaction.strikes, colors);
      } else if (backgroundStyle === 'supernova') {
        artwork.eclipse(ctx, W, height, still ? 0 : t, reaction.energy, reaction.bass, reaction.wave);
      } else if (backgroundStyle === 'lumen') {
        artwork.lumenSky(ctx, W, height, still ? 0 : t, reaction, viewSettings.visualizer_particles !== false && !still);
      } else if (backgroundStyle === 'symphony') {
        artwork.manuscript(ctx, W, height, reaction.energy, t, !still && viewSettings.visualizer_particles !== false);
      }
      ctx.restore();
    }
    const apron = H-frontY;
    if (backdrop) {
      lighting(playheadY,false);
      // The eclipse already fills the scene. Reflect only the ambient lights.
      if (apron && backgroundStyle !== 'supernova') lighting(apron,true);
    } else if (backgroundStyle === 'sketch') artwork.paper(ctx, W, H);

    const effect = scene.effect || viewSettings.visualizer_effect;
    const strength = clamp(Number(scene.strength ?? viewSettings.visualizer_effect_strength) || 0, 0, 100) / 100;
    const effectTime = reduceMotion.matches ? 0 : t;
    if (strength > 0 && effect !== 'none') {
      ctx.save();
      try {
      ctx.beginPath(); ctx.rect(0, 0, W, playheadY);
      if (apron) ctx.rect(0, frontY, W, apron);
      ctx.clip();
      if (effect === 'stars') {
        for (let i = 0; i < 65; i++) {
          const x = ((i * 7919 % 997) / 997 * W + effectTime * (3 + i % 7)) % W;
          const pos = (i * 383 % 991) / 991 * (playheadY+apron);
          const y = pos < playheadY ? pos : pos+PIANO_HEIGHT;
          const pulse = reduceMotion.matches ? 0.75 : 0.5 + 0.5 * Math.sin(effectTime * 1.7 + i);
          ctx.fillStyle = `rgba(255,255,255,${(0.08 + pulse * 0.5) * strength})`;
          ctx.beginPath(); ctx.arc(x, y, 0.5 + i % 3, 0, Math.PI * 2); ctx.fill();
        }
      } else if (effect === 'waves') {
        for (let line = 0; line < 5; line++) {
          ctx.strokeStyle = `rgba(160,210,255,${(0.08 + line * 0.025) * strength})`;
          ctx.lineWidth = 1.5 + line * 0.4;
          const wave = new Path2D();
          for (let x = 0; x <= W + 8; x += 8) {
            const y = playheadY * (0.18 + line * 0.15) + Math.sin(x / 65 + effectTime * 0.7 + line) * (9 + line * 4);
            if (x === 0) wave.moveTo(x, y); else wave.lineTo(x, y);
          }
          ctx.stroke(wave);
          if (apron) {
            ctx.save();
            ctx.translate(0,H); ctx.scale(1,-apron/playheadY);
            ctx.stroke(wave);ctx.restore();
          }
        }
      } else if (effect === 'grid') {
        ctx.strokeStyle = `rgba(175,210,255,${0.22 * strength})`;
        ctx.lineWidth = 1;
        const spacing = 42;
        const offset = (effectTime * 25) % spacing;
        for (let y = -spacing + offset; y < H; y += spacing) {
          ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke();
        }
        for (let x = 0; x < W; x += spacing) {
          ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, H); ctx.stroke();
        }
      }
      } finally { ctx.restore(); }
    }

    // ── Vertical octave grid lines ──
    if (apron) {
      const shade = ctx.createLinearGradient(0,frontY,0,frontY+Math.min(apron,unit*1.8));
      shade.addColorStop(0,'#08081491'); shade.addColorStop(1,'#08081400');
      ctx.fillStyle = shade; ctx.fillRect(0,frontY,W,apron);
    }
    ctx.strokeStyle = palette.grid;
    ctx.lineWidth = 0.5;
    for (let n = minNote; n <= maxNote; n++) {
      if (n % 12 === 0 && pianoKeyLayout[n]) {
        ctx.beginPath();
        ctx.moveTo(pianoKeyLayout[n].x, 0);
        ctx.lineTo(pianoKeyLayout[n].x, playheadY);
        ctx.stroke();
      }
    }

    // Rising notes show the past window, including released notes still above the keys.
    const span = noteAreaH / PPS;
    if (!exportFrame) noteHistory = rising ? span : 0.1;
    const viewStart = expression && !rising ? t : t - span;
    const viewEnd = rising ? noteTime : t + span + 0.2;
    const activeKeys = {};
    noteHitboxes = [];
    ctx.save();
    try {
    ctx.beginPath(); ctx.rect(0, 0, W, playheadY); ctx.clip();

    if (resonance && !still) {
      const width = clamp(W / 52, 10, 34);
      const {keys, energy, bass, wave} = expression;
      for (const n in keys) {
        const kl = pianoKeyLayout[n];
        artwork.resonance(ctx, kl.x + kl.width / 2, playheadY, width, playheadY, keys[n], energy, bass, viewSettings.visualizer_particles !== false);
      }
      if (wave) {
        const spread = width * (1 + 18 * (1 - (1 - wave.progress) ** 3));
        for (const side of [-1, 1]) {
          artwork.glow(ctx, wave.x + spread * side, playheadY, width * 5, width * 0.85, [255, 220, 171], wave.strength * 0.66);
        }
      }
    }
    // allNotes is sorted by start: begin at the first note that could still
    // overlap the window and stop as soon as starts pass the window end.
    const iFrom = lowerBoundByStart(viewStart - maxNoteDuration);
    for (let i = iFrom; i < allNotes.length; i++) {
      const note = allNotes[i];
      if (note.start > viewEnd) break;
      // Draw the physical MIDI note only. Sustain is shown on the keyboard
      // highlight below; stretching every note rectangle creates stacked tails.
      if (note.end < viewStart) continue;
      const kl = pianoKeyLayout[note.midi];
      if (!kl || kl.x < -unit*3 || kl.x > W+unit*3) continue;

      const hand = handFor(note);
      const ghosted = hand && !handEnabled[hand];
      const col = colorFor(note, hand);
      const isActive = noteTime >= note.start && noteTime < note.end;
      if (isActive) {
        const prev = activeKeys[note.midi];
        if (!prev || prev.ghosted&&!ghosted || !!prev.ghosted===!!ghosted&&note.velocity>prev.velocity) {
          activeKeys[note.midi] = { col, velocity: note.velocity, ghosted };
        }
      }

      const botY = playheadY - (rising ? Math.max(0, t - note.end) : note.start - t) * PPS;
      const topY = rising ? Math.min(botY - 3, playheadY - (t - note.start) * PPS) : playheadY - (note.end - t) * PPS;
      const nh   = Math.max(3, botY - topY);
      const nx   = kl.x + 1;
      const nw   = Math.max(2, kl.width - 2);
      let motion = null;
      if (expression && (botY < 0 || topY >= playheadY)) continue;
      if (noteStyle === 'lumen') motion = {time: still ? 0 : t, playheadY, rising, midi: note.midi};
      else if (noteStyle === 'resonance') motion = {playheadY};
      else if (noteStyle === 'sketch' && !reduceMotion.matches && botY >= 0 && topY <= playheadY) motion = { time: crayonTime, playheadY };
      ctx.save();if(ghosted)ctx.globalAlpha=0.2;
      artwork.note(ctx, noteStyle, nx, topY, nw, nh, artwork.keyColor(col,kl.isBlack), note.velocity, isActive, i, motion, background?.paper);
      ctx.restore();
      if (editingHands && sourceNotes[note.id] && botY >= 0 && topY <= playheadY) {
        noteHitboxes.push({ id: note.id, x: nx, y: Math.max(0, topY), w: nw, h: Math.min(botY, playheadY) - Math.max(0, topY) });
        if (note.id === selectedNoteId) {
          ctx.strokeStyle = '#ffffff'; ctx.lineWidth = 2; ctx.strokeRect(nx, topY, nw, nh);
        }
      }
      if (isActive && !ghosted && animating && theme.particles && viewSettings.visualizer_particles !== false && !reduceMotion.matches) {
        spawnParticles(kl, col, note.velocity, playheadY, dt);
      }
    }
    ctx.shadowColor = 'transparent'; ctx.shadowBlur = 0;
    if (expression && !lumen) {
      const width = clamp(W / 52, 10, 34);
      for (const n in expression.keys) {
        const kl = pianoKeyLayout[n], key = expression.keys[n];
        artwork.glow(ctx, kl.x + kl.width / 2, playheadY, width * 1.22, width * (1.1 + 1.8 * key.velocity),
          solar || resonance ? key.col : [255, 171, 56], key.alpha * (0.25 + key.velocity * 0.38));
      }
      const first = Math.max(0, expression.strikes.length - 32);
      for (let i = first; i < expression.strikes.length; i++) {
        const {kl, col, age, note, seed} = expression.strikes[i];
        artwork.strike(ctx, style, kl.x + kl.width / 2, playheadY, width, col, note.velocity, age, note.midi, seed,
          viewSettings.visualizer_particles !== false && i >= expression.strikes.length - 14);
      }
    } else if (!expression) {
      // A still frame has no later animation ticks to finish the key travel.
      const stepDt = animating ? dt : 1;
      for (const n in keyDepth) {
        if (!activeKeys[n]) {
          keyDepth[n] = Math.max(0, keyDepth[n] - stepDt * 11);
          if (keyDepth[n] <= 0.005) delete keyDepth[n];
        }
      }
      for (const n in activeKeys) {
        if (!activeKeys[n].ghosted) keyDepth[n] = Math.min(1, (keyDepth[n] || 0) + stepDt * 24);
      }
      updateAndDrawParticles(animating ? dt : 0);
    }
    } finally { ctx.restore(); }

    // ── Playhead glow band + line ──
    if (!theme.paper && (!expression || resonance)) {
      const glow = ctx.createLinearGradient(0, playheadY - 26, 0, playheadY);
      glow.addColorStop(0, theme.accent + '00');
      glow.addColorStop(1, resonance ? 'rgba(255,221,182,' + expression.energy * 0.24 + ')' : theme.accent + '38');
      ctx.fillStyle = glow;
      ctx.fillRect(0, playheadY - 26, W, 26);
    }
    if (!lumen) {
      ctx.strokeStyle = resonance ? theme.accent + '80' : theme.accent;
      ctx.lineWidth = expression ? 1 : 2;
      ctx.shadowColor = theme.accent; ctx.shadowBlur = theme.paper || solar ? 0 : 10;
      ctx.beginPath(); ctx.moveTo(0, playheadY); ctx.lineTo(W, playheadY); ctx.stroke();
      ctx.shadowColor = 'transparent'; ctx.shadowBlur = 0;
    }

    // ── Piano keyboard — white keys ──
    const keyboard = artwork.keyboard(keyboardStyle, theme);
    const lightKeys = theme.reactive && keyboardStyle === 'theme';
    const themedKeys = keyTheme === 'symphony' || keyTheme === 'supernova';
    const solarKeys = keyTheme === 'supernova';
    // Notes and edit hitboxes stay on the strike line as keys fan out below it.
    function projectKey(kl) {
      const x = kl.x + kl.width/2;
      const shear = (x-W/2)*slope/PIANO_HEIGHT;
      ctx.save();
      ctx.transform(1+slope, 0, shear, 1, -slope*x - shear*playheadY, 0);
    }
    const depthFor = n => keyboardStyle === 'sketch' ? 0 : keyExpression
      ? keyExpression.keys[n]?.depth ?? 0
      : keyDepth[n] || (activeKeys[n] ? 1 : 0);
    const lightFor = n => keyExpression?.keys[n] || activeKeys[n];
    function drawLumenKey(n, kl, height) {
      artwork.lumenKey(ctx, kl.x, playheadY, kl.width, height, kl.isBlack, depthFor(n),
        keyExpression.keys[n] ?? null, still ? 0 : t, n, Math.max(2, canvas.width/W),
        (kl.x+kl.width/2-W/2)*slope/(PIANO_HEIGHT*(1+slope)));
    }
    function drawKeyLabel(n, kl) {
      if (n % 12 !== 0 || viewSettings.visualizer_labels === false) return;
      const octave = Math.floor(n / 12) - 1;
      // Project the anchor, keeping the glyphs upright and the same pixel size through a zoom.
      const dy = lumenKeys ? PIANO_HEIGHT*(0.855+0.067*depthFor(n)) : PIANO_HEIGHT-(themedKeys?6:3);
      const x = W/2+(kl.x+kl.width/2-W/2)*(1+slope*dy/PIANO_HEIGHT);
      ctx.font = Math.max(9,Math.round(Math.min(W,H)/70))+'px sans-serif';
      ctx.textAlign = 'center'; ctx.textBaseline = 'bottom';
      ctx.fillStyle = activeKeys[n] && !lumenKeys ? keyboard.activeLabel : keyboard.label;
      ctx.fillText('C' + octave, x, playheadY + dy);
    }
    const whiteGrad = ctx.createLinearGradient(0, playheadY, 0, playheadY + PIANO_HEIGHT);
    whiteGrad.addColorStop(0, keyboard.white[0]);
    if (themedKeys) whiteGrad.addColorStop(0.46, solarKeys ? '#283446' : '#faf4e7');
    whiteGrad.addColorStop(0.85, keyboard.white[1]);
    whiteGrad.addColorStop(1, keyboard.white[2]);
    for (let n = minNote; n <= maxNote; n++) {
      const kl = pianoKeyLayout[n];
      if (!kl || kl.isBlack || kl.x < -unit*2 || kl.x > W+unit) continue;
      if (frame) projectKey(kl);
      if (lumenKeys) {
        drawLumenKey(n, kl, PIANO_HEIGHT);
        if (frame) ctx.restore();
        drawKeyLabel(n, kl);
        continue;
      }
      const depth = depthFor(n);
      const pressY = depth * 4;
      ctx.fillStyle = whiteGrad;
      ctx.fillRect(kl.x, playheadY + pressY, kl.width, PIANO_HEIGHT - pressY);
      if (keyboardStyle !== 'sketch' && !themedKeys) {
        // 3D ivory specular highlight & bottom key-lip shading
        ctx.fillStyle = 'rgba(255,255,255,0.48)';
        ctx.fillRect(kl.x + 1, playheadY + pressY + 3, Math.max(1, kl.width - 2), 2);
        ctx.fillStyle = `rgba(0,0,0,${0.09 + depth * 0.12})`;
        ctx.fillRect(kl.x, playheadY + PIANO_HEIGHT - 4, kl.width, 4);
        if (depth > 0.05) {
          // Recessed inner side shadows when physically depressed
          ctx.fillStyle = `rgba(0,0,0,${0.16 * depth})`;
          ctx.fillRect(kl.x + 1, playheadY + pressY, 2, PIANO_HEIGHT - pressY);
          ctx.fillRect(kl.x + kl.width - 3, playheadY + pressY, 2, PIANO_HEIGHT - pressY);
        }
      }
      ctx.strokeStyle = keyboard.border; ctx.lineWidth = 1;
      if(keyboardStyle!=='sketch')ctx.strokeRect(kl.x, playheadY + pressY, kl.width, PIANO_HEIGHT - pressY);
      if (lightKeys && lightFor(n)) {
        artwork.keyLight(ctx, style, kl.x, playheadY + pressY, kl.width, PIANO_HEIGHT - pressY, lightFor(n), false);
      } else if (activeKeys[n]) {
        const ak = activeKeys[n];
        ctx.fillStyle = `rgba(${ak.col[0]},${ak.col[1]},${ak.col[2]},${(0.45 + ak.velocity * 0.45)*(ak.ghosted?0.2:1)})`;
        ctx.fillRect(kl.x + 1, playheadY + pressY + 1, kl.width - 2, PIANO_HEIGHT - pressY - 2);
      }
      artwork.keyboardDetail(ctx, themedKeys ? keyTheme : keyboardStyle, kl.x, playheadY + pressY, kl.width, PIANO_HEIGHT - pressY, false, keyboardStyle==='sketch'&&!reduceMotion.matches?{time:crayonTime,held:!!activeKeys[n]}:null,n);
      if (frame) ctx.restore();
      drawKeyLabel(n, kl);
    }

    // ── Red felt strip + shadow under the keybed (classic piano look) ──
    if (!lumen && !lumenKeys) {
      ctx.fillStyle = themedKeys ? solarKeys ? '#070d16' : '#70432c' : keyboard.felt;
      ctx.fillRect(0, playheadY, W, 3);
      const bedShadow = ctx.createLinearGradient(0, playheadY + 3, 0, playheadY + 12);
      bedShadow.addColorStop(0, 'rgba(0,0,0,0.35)');
      bedShadow.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = bedShadow;
      ctx.fillRect(0, playheadY + 3, W, 9);
    }

    // ── Piano keyboard — black keys ──
    const bkh = PIANO_HEIGHT * BK_RATIO;
    const blackGrad = ctx.createLinearGradient(0, playheadY, 0, playheadY + bkh);
    blackGrad.addColorStop(0, keyboard.black[0]);
    blackGrad.addColorStop(0.15, keyboard.black[1]);
    blackGrad.addColorStop(1, keyboard.black[2]);
    for (let n = minNote; n <= maxNote; n++) {
      const kl = pianoKeyLayout[n];
      if (!kl || !kl.isBlack || kl.x < -unit*2 || kl.x > W+unit) continue;
      if (frame) projectKey(kl);
      if (lumenKeys) {
        drawLumenKey(n, kl, bkh);
        if (frame) ctx.restore();
        continue;
      }
      const bkDepth = depthFor(n);
      const bkPressY = bkDepth * 3 + (themedKeys ? 2 : 0);
      if (keyboardStyle !== 'sketch') {
        // Soft drop shadow onto adjacent white keys (tightens as key depresses)
        const sh = Math.max(0.5, 2.5 - bkDepth * 1.6);
        ctx.fillStyle = `rgba(0,0,0,${0.28 - bkDepth * 0.08})`;
        ctx.fillRect(kl.x + sh * 0.6, playheadY + 2, kl.width + sh * 0.5, bkh + sh);
      }
      ctx.fillStyle = blackGrad;
      ctx.fillRect(kl.x, playheadY + bkPressY, kl.width, bkh - bkPressY);
      if (keyboardStyle !== 'sketch' && !themedKeys) {
        ctx.fillStyle = 'rgba(255,255,255,0.18)';
        ctx.fillRect(kl.x + 1.5, playheadY + bkPressY + 2, Math.max(1, kl.width - 3), Math.max(2, bkh - bkPressY - 10));
        ctx.fillStyle = 'rgba(0,0,0,0.48)';
        ctx.fillRect(kl.x + 1, playheadY + bkh - 5, Math.max(1, kl.width - 2), 4);
      }
      ctx.strokeStyle = keyboard.black[2]; ctx.lineWidth = 1;
      ctx.strokeRect(kl.x, playheadY + bkPressY, kl.width, bkh - bkPressY);
      if (lightKeys && lightFor(n)) {
        artwork.keyLight(ctx, style, kl.x, playheadY + bkPressY, kl.width, bkh - bkPressY, lightFor(n), true);
      } else if (activeKeys[n]) {
        const ak = activeKeys[n];
        const color=artwork.keyColor(ak.col,true);
        ctx.fillStyle = `rgba(${color[0]},${color[1]},${color[2]},${(0.45 + ak.velocity * 0.45)*(ak.ghosted?0.2:1)})`;
        ctx.fillRect(kl.x + 1, playheadY + bkPressY + 1, kl.width - 2, bkh - bkPressY - 2);
      }
      artwork.keyboardDetail(ctx, themedKeys ? keyTheme : keyboardStyle, kl.x, playheadY + bkPressY, kl.width, bkh - bkPressY, true, keyboardStyle==='sketch'&&!reduceMotion.matches?{time:crayonTime,held:!!activeKeys[n]}:null,n);
      if (frame) ctx.restore();
    }

    if (resonance && !still) {
      for (const n in expression.keys) {
        const kl = pianoKeyLayout[n], key = expression.keys[n];
        const force = key.alpha * (0.45 + 0.55 * key.velocity);
        artwork.glow(ctx, kl.x + kl.width / 2, playheadY, kl.width * (1.4 + key.velocity), 6, key.col, force);
        ctx.fillStyle = 'rgba(255,255,255,' + force + ')';
        ctx.fillRect(kl.x, playheadY, kl.width, 1.5);
      }
    }
    if (!lumen && themedKeys) {
      ctx.fillStyle = solar ? '#76879b' : '#dfb66e';
      ctx.fillRect(0, playheadY, W, 1);
    }
    if (lumen) artwork.lumenLights(ctx, W, playheadY, t, expression, viewSettings.visualizer_particles !== false, still, pianoKeyLayout);
    if (frame && hands) window.PianoMotion.draw(ctx, frame, W, playheadY, keyExpression?.keys, handColors, scene.show_clothing !== false);
    if (!exportFrame) updatePlaybackControls(t);
  }

  function updatePlaybackControls(t) {
    if (timeDisplay) {
      const text = formatTime(t) + ' / ' + formatTime(totalDuration);
      if (timeDisplay.textContent !== text) timeDisplay.textContent = text;
    }
    if (seekBar) {
      if (+seekBar.max !== (totalDuration || 1)) seekBar.max = totalDuration || 1;
      if (!isScrubbing) seekBar.value = t;
      seekBar.style.setProperty('--seek-pct', ((t / (totalDuration || 1)) * 100) + '%');
    }
    if (scoreMode) {
      const clock = t + ':' + isPlaying + ':' + isPaused;
      if (clock !== lastClock) {
        lastClock = clock;
        window.onPianoPlayback?.({time:t,duration:totalDuration,playing:isPlaying&&!isPaused});
      }
    }
    if (isPlaying && !isPaused && t >= totalDuration) stopPlayback();
  }

  // ─── Public API ──────────────────────────────────────────────────────
  window.openPianoVisualizer = async function (midiFilename, midiBase64, assignments) {
    if (!modal || !canvas) { console.error('Piano visualizer DOM not found'); return; }
    playbackChannel?.postMessage('claim');
    const revision = ++openRevision;
    if (offlineRender) {
      offlineRender.controller.abort();
      await offlineRender.finished;
      if (revision !== openRevision) return;
    }
    if (recording) finishVideoRender(true);

    currentFilename = midiFilename;
    toolStatus('');
    savingHands = false;
    lastClock = '';
    if (!scoreMode || !assignments?.hash || assignments.hash !== handMap?.hash) {
      handEnabled.left = true;
      handEnabled.right = true;
    }
    updateHandToggles();
    setToolsBusy(true);
    crayonTime = 0;
    const saved = loadSheetsSettingsSync();
    video = videoSettings();
    showVideoPanel(false);
    if (volumeSlider && Number.isFinite(saved.visualizer_volume)) {
      previousVolume = clamp(saved.visualizer_volume, 0.001, 1);
      volumeSlider.value = saved.visualizer_muted ? '0' : String(previousVolume);
      setVolume(volumeSlider.valueAsNumber);
    }
    setVisualStyle(saved.visualizer_style);

    stopPlayback();
    if (animFrameId) { cancelAnimationFrame(animFrameId); animFrameId = null; }
    allNotes = []; allCCEvents = []; pitchBendEvents = []; midiArrayBuffer = null; midi = null;
    motionPlanned = false;
    handMap = null; handEstimates = {}; sourceNotes = {}; handOverrides = {};
    updateSoundFontControl();
    minNote = PIANO_MIN_NOTE;
    maxNote = PIANO_MAX_NOTE;

    modal.classList.remove('hidden');
    resizeCanvas();
    showLoading('Initializing...', 0);

    try {
      showLoading('Loading libraries...', 2);
      await ensureLibsLoaded();
      if (revision !== openRevision) return;

      if (!scoreMode && !motion) {
        try {
          const engine = await window.PianoMotion.load();
          if (revision !== openRevision) return;
          motion = engine;
        } catch (_) {
          if (revision !== openRevision) return;
        }
      }
      if (sfSelect) await loadSoundFontList();
      if (revision !== openRevision) return;

      await loadMidi(midiFilename, revision, midiBase64, assignments);
      if (revision !== openRevision) return;
      resizeCanvas();

      startRenderLoop();
      setToolsBusy(false);
      selectedSoundFont = sfSelect.value || BUILTIN_PIANO;
      updateSoundFontControl();

      const sf = selectedSoundFont;
      if (!synthReady || sf !== currentSfUrl) await loadSoundFont(sf);
      else hideLoading();
      if (revision !== openRevision) return;

      if (seekBar) { seekBar.max = totalDuration; seekBar.value = 0; }
      pauseOffset = 0;
      startRenderLoop(); // show notes before play is pressed
    } catch (e) {
      if (revision !== openRevision) return;
      console.error('Piano visualizer error:', e, e.stack);
      if (midi) {
        hideLoading(); toolStatus('MIDI loaded; audio unavailable: ' + (e.message || e));
        startRenderLoop();
      } else showLoading('Error: ' + (e.message || e), 0);
    } finally {
      if (revision === openRevision) { setToolsBusy(!midi); updateSoundFontControl(); }
    }
    return revision === openRevision && !!midi;
  };

  window.addEventListener('beforeunload',()=>{clearTimeout(noticeTimer);window.setVisualizerActive(false);});
  window.addEventListener('pagehide',event=>{window.setVisualizerActive(false);if(!event.persisted)playbackChannel?.close();});
  window.setVisualizerActive = visible => {
    visualizerActive = visible;
    if (!visible) {
      offlineRender?.controller.abort();
      if (recording) finishVideoRender(true);
      if (isPlaying && !isPaused) pausePlayback();
      if (sceneMedia?.tagName === 'VIDEO') sceneMedia.pause();
      if (animFrameId) {cancelAnimationFrame(animFrameId);animFrameId=null;}
    } else requestFrame();
  };
  window.pausePianoPlayback = async () => {
    window.setVisualizerActive(false);
    // Native dialogs and score engraving can block the next audio callback.
    if (audioCtx?.state === 'running') await audioCtx.suspend();
  };
})();
