/* Match the shared hand assignments to playback and route live MIDI. */
(function (root) {
  'use strict';
  // Pair a key on the source track, before grouping it by instrument for
  // display. A program change while the key is down must not lose its release.
  function readMidi(buffer) {
    if (root.parseMidi && root.writeMidi && root.Header) {
      try {
        const raw = root.parseMidi(new Uint8Array(buffer));
        raw.tracks.forEach(events => {
          let ticks = 0;
          for (const event of events) event.absoluteTime = ticks += event.deltaTime;
        });
        const header = new root.Header(raw);
        const tracks = [], routes = [];
        raw.tracks.forEach((events, sourceTrack) => {
          const programs = new Uint8Array(16), instruments = new Map(), held = new Map();
          events.forEach((event, index) => {
            const {type, channel, absoluteTime:ticks, noteNumber:pitch} = event;
            if (channel === undefined || event.meta) return;
            if (type === 'programChange') programs[channel] = event.programNumber;
            const program = programs[channel], part = channel * 128 + program;
            let track = instruments.get(part);
            if (!track) {
              track = {index:tracks.length, channel, notes:[], controlChanges:{}, pitchBends:[]};
              instruments.set(part, track);
              tracks.push(track);
            }
            const key = channel * 128 + pitch;
            if (type === 'noteOn') {
              const note = {id:sourceTrack + ':' + index, sourceTrack, on:index, track:track.index, channel, midi:pitch,
                ticks, start:header.ticksToSeconds(ticks), velocity:event.velocity / 127,
                program, piano:channel !== 9 && program < 8};
              event.note = note;
              track.notes.push(note);
              routes.push(note);
              let queue = held.get(key);
              if (!queue) held.set(key, queue = {index:0, notes:[]});
              queue.notes.push(note);
            } else if (type === 'noteOff') {
              const queue = held.get(key);
              const note = queue?.notes[queue.index];
              const end = header.ticksToSeconds(ticks);
              if (!note) {
                // A stray release still occupies a slot in FluidSynth's stream.
                routes.push({track:sourceTrack, channel, midi:pitch, end, off:index});
                return;
              }
              queue.index++;
              event.note = note;
              note.off = index;
              note.durationTicks = ticks - note.ticks;
              note.end = note.releaseEnd = end;
            } else if (type === 'controller') {
              (track.controlChanges[event.controllerType] ??= []).push({time:header.ticksToSeconds(ticks), value:event.value / 127});
            } else if (type === 'pitchBend') {
              track.pitchBends.push({time:header.ticksToSeconds(ticks), value:event.value / 8192});
            }
          });
        });
        for (const track of tracks) track.notes = track.notes.filter(note => note.durationTicks > 0);
        return {header, tracks, routes, raw, buffer};
      } catch (_) { /* Use the normal playback reader if source events are unavailable. */ }
    }
    return new root.Midi(new Uint8Array(buffer));
  }

  function matchHands(notes, assignments, filtered = false) {
    if (!Array.isArray(assignments)) return {hands:{}, sources:{}, incomplete:true};
    const indexed = notes[0]?.sourceTrack !== undefined;
    const exact = indexed && !filtered;
    const byEvent = new Map(), hands = {}, sources = {};
    const key = (track, channel, pitch, start, end) => [track, channel, pitch, start, end].join(':');
    for (const row of assignments) {
      if (!Array.isArray(row)) continue;
      const [source, channel, pitch, start, end, hand] = row;
      if (typeof source !== 'string' || !/^\d+:\d+$/.test(source) || (hand !== 'left' && hand !== 'right')) continue;
      const k = exact ? source : key(indexed ? source.split(':')[0] : '', channel, pitch, start, end);
      if (exact) byEvent.set(k, byEvent.has(k) ? null : row);
      else {
        if (!byEvent.has(k)) byEvent.set(k, {rows:[], notes:[]});
        byEvent.get(k).rows.push(row);
      }
    }
    let remaining = assignments.length, missing = false;
    const assign = (n, row) => {
      hands[n.id] = row[5];
      sources[n.id] = row[0];
      remaining--;
    };
    for (const n of notes) {
      if (n.piano === false || n.channel === 9) continue;
      const end = n.ticks + n.durationTicks;
      const match = byEvent.get(exact ? n.id : key(n.sourceTrack ?? '', n.channel, n.midi, n.ticks, end));
      if (!match) { missing = true; continue; }
      if (!exact) match.notes.push(n);
      else if (match[1] === n.channel && match[2] === n.midi && match[3] === n.ticks && match[4] === end) assign(n, match);
      else missing = true;
    }
    // Score filtering keeps source tracks but renumbers events. All attacks
    // from one track/channel survive in order, including identical unisons.
    if (!exact) for (const {rows, notes:group} of byEvent.values()) {
      if (rows.length !== group.length || (!indexed && rows.length !== 1)) { missing = true; continue; }
      if (rows.length > 1) {
        rows.sort((a,b) => Number(a[0].split(':')[1]) - Number(b[0].split(':')[1]));
        group.sort((a,b) => a.on - b.on);
        if (rows.some((row,i) => row[0] === rows[i-1]?.[0])) { missing = true; continue; }
      }
      group.forEach((n,i) => assign(n, rows[i]));
    }
    return {hands, sources, incomplete:missing || remaining > 0};
  }

  function describeNotes(midi) {
    if (midi.raw) return midi.tracks.flatMap(track => track.notes);
    return midi.tracks.flatMap((track, ti) => track.notes.map((n, ni) => ({
      id: ti + ':' + ni, start: n.time, end: n.time + n.duration, midi: n.midi,
      piano: !track.instrument.percussion && track.instrument.number < 8,
      velocity:n.velocity, program:track.instrument.number, releaseEnd:n.time + n.duration,
      ticks: n.ticks, durationTicks: n.durationTicks, channel: track.channel, track: ti
    })));
  }

  function fromJSON(midi, json) {
    const output = new midi.constructor();
    output.fromJSON(json);
    // Tone MIDI 2.0.x omits pitch bends in Track.fromJSON, despite exporting
    // them in toJSON. Restore them explicitly for a faithful musical copy.
    output.tracks.forEach((track, i) => {
      track.pitchBends = [];
      (json.tracks[i].pitchBends || []).forEach(bend => track.addPitchBend(bend));
    });
    return output;
  }

  async function storageKey(buffer) {
    let fingerprint;
    if (globalThis.crypto?.subtle) {
      const digest = await globalThis.crypto.subtle.digest('SHA-256', buffer);
      fingerprint = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, '0')).join('');
    } else {
      let a = 2166136261, b = 5381;
      for (const byte of new Uint8Array(buffer)) { a = Math.imul(a ^ byte, 16777619); b = Math.imul(b, 33) ^ byte; }
      fingerprint = `${buffer.byteLength}:${a >>> 0}:${b >>> 0}`;
    }
    return 'piano-hands-v1:' + fingerprint;
  }
  function readOverrides(key, midi, notes, sources) {
    try {
      const stored = JSON.parse(root.localStorage.getItem(key));
      if (!stored || !Object.keys(stored).length) return {};
      // v1 keys were Tone track and note indices. Read that old view only for
      // songs with pending edits. Never treat a coincidentally equal ID as proof.
      const legacy = midi.raw ? describeNotes(new root.Midi(new Uint8Array(midi.buffer))) : notes;
      const signature = n => [n.channel, n.midi, n.ticks, n.durationTicks, n.program, Math.round(n.velocity * 127)].join(':');
      const unique = new Map(), result = {};
      for (const n of notes) {
        if (!n.piano) continue;
        const sig = signature(n);
        unique.set(sig, unique.has(sig) ? null : sources[n.id]);
      }
      for (const n of legacy) {
        const hand = stored[n.id];
        if (!n.piano || (hand !== 'left' && hand !== 'right')) continue;
        const source = unique.get(signature(n));
        if (source) result[source] = hand;
      }
      return result;
    } catch (_) { return {}; }
  }

  // Keep playing the original SMF. Route only piano note events to two banks
  // of synth channels so live muting can stop held/pedalled voices in one hand.
  // On/off queues are independent to handle overlapping same-pitch notes.
  function createHandRouter(notes, handFor, isEnabled, fromTime = 0, presetFallback = null) {
    const ons = new Map(), offs = new Map();
    const channelBank = new Int16Array(16);
    const insert = (map, n) => {
      const key = n.channel + ':' + n.midi;
      if (!map.has(key)) map.set(key, { index: 0, notes: [] });
      map.get(key).notes.push(n);
    };
    for (const n of notes) {
      if (n.start >= fromTime - 0.00001) insert(ons, n);
      if (n.end >= fromTime - 0.00001) insert(offs, n);
    }
    const trackOrder = (a,b) => (a.sourceTrack ?? a.track) - (b.sourceTrack ?? b.track);
    for (const queue of ons.values()) queue.notes.sort((a, b) => a.start - b.start || trackOrder(a,b) || (a.on ?? 0) - (b.on ?? 0));
    for (const queue of offs.values()) queue.notes.sort((a, b) => a.end - b.end || trackOrder(a,b) || (a.off ?? 0) - (b.off ?? 0));
    return (synth, type, event) => {
      const ch = event.getChannel();
      if (ch < 0 || ch > 15) return false;
      if (type === 0x90 || type === 0x80) {
        const isOn = type === 0x90 && event.getVelocity() > 0;
        const queue = (isOn ? ons : offs).get(ch + ':' + event.getKey());
        const note = queue?.notes[queue.index++];
        if (!note || !note.piano) return false;
        const hand = handFor(note);
        if (!hand) return false;
        const target = ch + (hand === 'left' ? 16 : 32);
        if (isOn) {
          if (isEnabled(hand)) synth.midiNoteOn(target, event.getKey(), event.getVelocity());
        } else synth.midiNoteOff(target, event.getKey());
        return true;
      }
      // Guard against piano-only SoundFonts (e.g. Dore Mark's SF2) going silent
      // when a MIDI sends a Bank Select or Program Change not present in the SF2.
      if (presetFallback && type === 0xb0 && (event.getControl() === 0 || event.getControl() === 32)) {
        if (event.getControl() === 0) channelBank[ch] = event.getValue();
        if (!presetFallback.hasPreset(channelBank[ch], 0)) {
          for (const target of [ch, ch + 16, ch + 32]) {
            presetFallback.selectDefault(synth, target);
          }
          return true;
        }
      }
      if (presetFallback && type === 0xc0 && !presetFallback.hasPreset(channelBank[ch], event.getProgram())) {
        for (const target of [ch, ch + 16, ch + 32]) {
          presetFallback.selectDefault(synth, target);
        }
        return true;
      }
      // Continue sending controls even when a hand is silent, keeping its
      // pedal, bank, program, bend, and expression ready when re-enabled.
      for (const target of [ch + 16, ch + 32]) {
        if (type === 0xb0) synth.midiControl(target, event.getControl(), event.getValue());
        else if (type === 0xc0) synth.midiProgramChange(target, event.getProgram());
        else if (type === 0xe0) synth.midiPitchBend(target, event.getPitch());
        else if (type === 0xd0) synth.midiChannelPressure(target, event.getValue());
        else if (type === 0xa0) synth.midiKeyPressure(target, event.getKey(), event.getValue());
      }
      return false;
    };
  }
  function encodeMidi(midi) {
    const output = fromJSON(midi, JSON.parse(JSON.stringify(midi.toJSON())));
    // Tone 2.0.28's parser normalizes bends, but its encoder expects the raw
    // signed 14-bit value. Scale only the throwaway serialization copy.
    output.tracks.forEach(track => track.pitchBends.forEach(bend => { bend.value = Math.round(bend.value * 8192); }));
    return output.toArray();
  }

  // Resume from the actual stream so that future program changes and shared
  // pedal events keep their order. Only the seek copy is merged into one track.
  function sourceSegment(midi, cut, hands) {
    if (!cut) return {data:midi.buffer.slice(0), notes:midi.routes.map(n => ({...n, hand:hands[n.id]}))};
    const {raw, header} = midi;
    const events = midi.stream ??= raw.tracks.length === 1 ? raw.tracks[0] :
      raw.tracks.flat().sort((a,b) => a.absoluteTime - b.absoluteTime);
    const state = new Map(), pedal = new Map(), programs = new Uint8Array(16);
    let cursor = 0;
    for (; cursor < events.length && events[cursor].absoluteTime < cut; cursor++) {
      const e = events[cursor];
      if (e.type === 'controller' && e.controllerType === 64) {
        if (e.value < 64) pedal.delete(e.channel);
        else if (!pedal.has(e.channel)) pedal.set(e.channel, e.absoluteTime);
      }
      if (e.type === 'programChange') programs[e.channel] = e.programNumber;
      if (e.type === 'noteOn' || e.type === 'noteOff') continue;
      if (e.channel !== undefined || ['setTempo', 'timeSignature', 'keySignature'].includes(e.type)) {
        state.set([e.type, e.channel, e.controllerType, e.noteNumber].join(':'), e);
      }
    }
    // A pedal release on the seek boundary has already ended the old voices.
    for (let i = cursor; events[i]?.absoluteTime === cut; i++) {
      const e = events[i];
      if (e.type === 'controller' && e.controllerType === 64 && e.value < 64) pedal.delete(e.channel);
    }
    const now = header.ticksToSeconds(cut);
    const output = [], notes = [];
    let previous = 0;
    function emit(event, tick) {
      output.push({...event, deltaTime:tick - previous});
      previous = tick;
      if (event.type !== 'noteOn' && event.type !== 'noteOff') return;
      // Queue exactly one slot per encoded edge, including orphan releases.
      const side = event.type === 'noteOn' ? 'start' : 'end';
      const id = event.note?.id;
      notes.push({id, midi:event.noteNumber, channel:event.channel, track:0, hand:hands[id],
        piano:event.note?.piano, [side]:header.ticksToSeconds(cut + tick) - now});
    }
    for (const e of [...state.values()].sort((a,b) => a.absoluteTime - b.absoluteTime)) emit(e, 0);
    const held = [], ringing = new Map();
    const voice = e => [e.channel, e.noteNumber, hands[e.note.id]].join(':');
    for (let i = 0; i < cursor; i++) {
      const e = events[i], n = e.note;
      if (e.type !== 'noteOn' || !n?.durationTicks) continue;
      const end = n.ticks + n.durationTicks;
      if (end > cut) held.push(e);
      else if (end >= pedal.get(e.channel) && now - n.end <= 2) ringing.set(voice(e), e);
    }
    // Releasing a retriggered sustain voice would cut off a held key in the
    // same synth bank. Keep a simultaneous key in the other hand independent.
    for (const e of held) ringing.delete(voice(e));
    const active = programs.slice(), releases = [];
    for (const e of [...ringing.values(), ...held]) {
      const {channel, note} = e;
      if (active[channel] !== note.program) {
        active[channel] = note.program;
        emit({type:'programChange', channel, programNumber:note.program}, 0);
      }
      if (note.end > now) emit(e, 0);
      else {
        emit({...e, velocity:Math.max(6, Math.round(e.velocity * 0.4 * Math.exp((note.end - now) / 2)))}, 0);
        releases.push({...e, type:'noteOff', velocity:0});
      }
    }
    programs.forEach((programNumber, channel) => {
      if (programNumber !== active[channel]) emit({type:'programChange', channel, programNumber}, 0);
    });
    for (; cursor < events.length; cursor++) {
      const e = events[cursor], tick = e.absoluteTime - cut;
      if (e.type === 'endOfTrack' || (tick === 0 && e.type === 'noteOff' && e.note?.ticks < cut)) continue;
      if (tick > 0 && releases.length) {
        for (const release of releases) emit(release, 1);
        releases.length = 0;
      }
      emit(e, tick);
    }
    for (const release of releases) emit(release, 1);
    emit({type:'endOfTrack', meta:true}, Math.max(previous, events.at(-1).absoluteTime - cut));
    const data = root.writeMidi({header:{...raw.header, format:0}, tracks:[output]});
    return {data:Uint8Array.from(data), notes};
  }

  // FluidSynth's seekPlayer can leave the MIDI player at tick zero or silent
  // when invoked just after play. Build a short SMF that starts at the requested
  // position instead. Its controller state and held notes begin at tick zero.
  function segmentAt(midi, seconds, hands = {}) {
    const cut = Math.max(0, midi.header.secondsToTicks(seconds));
    if (midi.raw) return sourceSegment(midi, cut, hands);
    if (!cut) return { data: midi.toArray(), notes: describeNotes(midi).map(n => ({ ...n, hand: hands[n.id] })) };
    const output = fromJSON(midi, JSON.parse(JSON.stringify(midi.toJSON())));
    const header = output.header;
    const shiftMap = (items, fallback) => {
      const ordered = items.slice().sort((a, b) => a.ticks - b.ticks);
      const current = ordered.filter(e => e.ticks <= cut).at(-1) || fallback;
      return [{ ...current, ticks: 0 }, ...ordered.filter(e => e.ticks > cut).map(e => ({ ...e, ticks: e.ticks - cut }))];
    };
    header.tempos = shiftMap(header.tempos, { ticks: 0, bpm: 120 });
    if (header.timeSignatures.length) header.timeSignatures = shiftMap(header.timeSignatures, header.timeSignatures[0]);
    header.keySignatures = header.keySignatures.filter(e => e.ticks >= cut).map(e => ({ ...e, ticks: e.ticks - cut }));
    header.update();
    const routed = [];
    midi.tracks.forEach((source, ti) => {
      const dest = output.tracks[ti];
      const pedal = (source.controlChanges[64] || []).slice().sort((a, b) => a.ticks - b.ticks);
      let sustainStart = null;
      for (const event of pedal) {
        if (event.ticks > cut) break;
        if (event.value < 0.5) sustainStart = null;
        else if (sustainStart === null) sustainStart = event.ticks;
      }
      const pedalHolds = note => sustainStart !== null
        && note.ticks + note.durationTicks >= sustainStart
        && note.ticks + note.durationTicks <= cut;
      const recentPedalNotes = new Map();
      for (const note of source.notes) {
        const age = seconds - midi.header.ticksToSeconds(note.ticks + note.durationTicks);
        if (age >= 0 && age <= 2 && pedalHolds(note)) recentPedalNotes.set(note.midi, note);
      }
      dest.notes = [];
      source.notes.forEach((note, ni) => {
        const end = note.ticks + note.durationTicks;
        const held = note.ticks < cut && recentPedalNotes.get(note.midi) === note;
        if (end <= cut && !held) return;
        const start = Math.max(note.ticks, cut);
        const duration = held ? 1 : Math.max(1, end - start);
        const age = seconds - midi.header.ticksToSeconds(end);
        const velocity = held ? Math.max(0.05, note.velocity * 0.4 * Math.exp(-age / 2)) : note.velocity;
        dest.addNote({ ticks: start - cut, durationTicks: duration,
          midi: note.midi, velocity, noteOffVelocity: note.noteOffVelocity });
        routed.push({ id: ti + ':' + ni, track: ti, channel: source.channel,
          piano: !source.instrument.percussion && source.instrument.number < 8,
          midi: note.midi, start: header.ticksToSeconds(start - cut),
          end: header.ticksToSeconds(start - cut + duration), hand: hands[ti + ':' + ni] });
      });
      for (const [number, events] of Object.entries(source.controlChanges)) {
        const ordered = events.slice().sort((a, b) => a.ticks - b.ticks);
        const current = ordered.filter(e => e.ticks <= cut).at(-1);
        dest.controlChanges[number] = [];
        if (current) dest.addCC({ number: Number(number), ticks: 0, value: current.value });
        ordered.filter(e => e.ticks > cut).forEach(e => dest.addCC({ number: Number(number), ticks: e.ticks - cut, value: e.value }));
      }
      const lastBend = source.pitchBends.filter(e => e.ticks <= cut).at(-1);
      dest.pitchBends = [];
      if (lastBend) dest.addPitchBend({ ticks: 0, value: lastBend.value });
      source.pitchBends.filter(e => e.ticks > cut).forEach(e => dest.addPitchBend({ ticks: e.ticks - cut, value: e.value }));
    });
    return { data: encodeMidi(output), notes: routed };
  }
  const api = { readMidi, matchHands, describeNotes, storageKey, readOverrides, createHandRouter, encodeMidi, segmentAt };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  root.PianoEnhancements = api;
})(typeof window !== 'undefined' ? window : globalThis);
