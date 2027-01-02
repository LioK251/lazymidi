import {expect,it,vi} from "vitest";
import {readFileSync} from "node:fs";
import {webcrypto} from "node:crypto";
import {resolve} from "node:path";
import {JSDOM} from "jsdom";
import {Header,Midi} from "@tonejs/midi";
import {parseMidi,writeMidi} from "midi-file";

function sourceMidi(...tracks){
  return new Uint8Array([77,84,104,100,0,0,0,6,0,tracks.length===1?0:1,0,tracks.length,1,224,
    ...tracks.flatMap(events=>[77,84,114,107,0,0,0,events.length+4,...events,0,0xff,47,0])]);
}

function handViewer(rendering=false){
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const {window:w}=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});
  const midi=new Midi();
  for(const [channel,program,pitch] of [[0,0,48],[1,0,72],[2,40,69],[9,0,38]]){
    const track=midi.addTrack();
    track.channel=channel;track.instrument.number=program;
    track.addNote({midi:pitch,ticks:0,durationTicks:480,velocity:.7});
  }
  const bytes=midi.toArray().buffer;
  if(!rendering)w.document.documentElement.classList.add("score-transport");
  w.document.querySelector(".pv-stage").getBoundingClientRect=()=>({width:640,height:360});
  w.requestAnimationFrame=vi.fn(()=>1);w.cancelAnimationFrame=vi.fn();w.matchMedia=()=>({matches:false});
  w.HTMLCanvasElement.prototype.getContext=()=>new Proxy({
    createLinearGradient:()=>({addColorStop(){}}),createRadialGradient:()=>({addColorStop(){}})
  },{get:(obj,key)=>obj[key]??(()=>{})});
  w.resolveVisualizerBackground=()=>null;
  Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle,configurable:true});
  Object.assign(w,{Header,Midi,parseMidi,writeMidi});w.MidiDownloads={ensureLibrary:async()=>{}};
  w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});w.loadSheetsSettings=async()=>({});
  w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[]}),arrayBuffer:async()=>bytes});
  const live=[],offline=[];
  w.AudioContext=class {
    currentTime=0;sampleRate=48000;
    createGain(){return {connect(){},disconnect(){},gain:{setValueAtTime(){},linearRampToValueAtTime(){},exponentialRampToValueAtTime(){},setTargetAtTime(){}}};}
    createOscillator(){
      const frequency={value:0};
      const notes=this instanceof w.OfflineAudioContext?offline:live;
      return {frequency,connect(){},stop(){},start(){notes.push(frequency.value);}};
    }
  };
  w.OfflineAudioContext=class extends w.AudioContext{async startRendering(){return {};}};
  const render=vi.fn(async()=>{});
  w.loadVideoExporter=async()=>({offlineVideoCodec:async()=>"avc",renderOfflineVideo:render});
  for(const file of ["piano-styles.js","piano-enhancements.js","piano-motion.js","piano-visualizer.js"])w.eval(source(file));
  const field=id=>w.document.getElementById("pv-"+id);
  const click=id=>field(id).click();
  const map=(revision=0,overrides={})=>({hash:"source",revision,overrides,notes:[
    ["2:2",1,72,0,480,overrides["2:2"]??"right"],
    ["1:2",0,48,0,480,overrides["1:2"]??"left"]
  ]});
  return {w,field,click,map,bytes,live,offline,render};
}

it("changes and saves volume over the speaker and slider without taking over score scrolling",()=>{
  const {w,field,click}=handViewer();
  try{
    w.saveSheetsSettings=vi.fn();
    const slider=field("volume"),icon=field("volume-icon");
    const wheel=(el,deltaY,options={})=>el.dispatchEvent(new w.WheelEvent("wheel",{bubbles:true,cancelable:true,deltaY,...options}));
    expect(wheel(slider,-100)).toBe(false);
    expect(slider.valueAsNumber).toBe(.85);
    expect(w.saveSheetsSettings).toHaveBeenLastCalledWith(expect.objectContaining({visualizer_volume:.85,visualizer_muted:false}));
    expect(wheel(icon,3,{deltaMode:1})).toBe(false);
    expect(slider.valueAsNumber).toBe(.8);
    wheel(slider,-20);
    expect(slider.valueAsNumber).toBe(.81);
    slider.value="0.99";wheel(slider,-120);
    expect(slider.valueAsNumber).toBe(1);
    slider.value="0.03";wheel(icon,120);
    expect(slider.valueAsNumber).toBe(0);
    expect(icon.getAttribute("aria-label")).toBe("Unmute");
    click("volume-icon");
    expect(slider.valueAsNumber).toBe(1);
    expect(wheel(icon,100,{ctrlKey:true})).toBe(true);
    expect(wheel(field("seek"),100)).toBe(true);
    slider.disabled=true;
    expect(wheel(slider,100)).toBe(true);
    expect(slider.valueAsNumber).toBe(1);
  }finally{w.close();}
});

it("keeps muted hands through a score refresh and resets them for another song",async()=>{
  const {w,click,field,map}=handViewer();
  try{
    await w.openPianoVisualizer("a.mid",undefined,map());
    click("toggle-left");
    await w.openPianoVisualizer("a.mid",undefined,map(1));
    expect(field("toggle-left").getAttribute("aria-pressed")).toBe("false");
    await w.openPianoVisualizer("b.mid",undefined,{...map(),hash:"next"});
    expect(field("toggle-left").getAttribute("aria-pressed")).toBe("true");
  }finally{w.close();}
});

it("keeps the embedded player open on Escape and exports the actual split source",async()=>{
  const {w,click,field,map}=handViewer();
  try{
    w.pianoHands=vi.fn(async()=>map());
    await w.openPianoVisualizer("example_lazymidi.MID");
    const send=vi.spyOn(w,"postMessage").mockImplementation(()=>{});
    click("edit-hands");
    click("export-hands");
    expect(send).toHaveBeenCalledWith({type:"converter-export-hands",filename:"example_lazymidi.MID"},w.location.origin);
    w.document.dispatchEvent(new w.KeyboardEvent("keydown",{key:"Escape"}));
    expect(field("hand-editor").hidden).toBe(true);
    expect(w.document.getElementById("piano-visualizer-modal").classList.contains("hidden")).toBe(false);
  }finally{w.close();}
});

it("matches unique note boundaries and refuses ambiguous edits when source events are unavailable",()=>{
  const {w}=handViewer();
  try{
    const note={channel:1,midi:60,ticks:240,durationTicks:480,piano:true};
    const notes=[{...note,id:"strings",piano:false},{...note,id:"short",durationTicks:240},
      {...note,id:"other",channel:0},{...note,id:"first"},{...note,id:"second"},{...note,id:"extra"}];
    const {hands,sources}=w.PianoEnhancements.matchHands(notes,[
      ["7:3",1,60,240,720,"left"],["9:1",1,60,240,720,"right"],["7:4",1,60,240,480,"right"]
    ]);
    expect(hands).toEqual({short:"right"});
    expect(sources).toEqual({short:"7:4"});
  }finally{w.close();}
});

it("matches duplicate events by source track and attack even when playback groups programs in reverse",()=>{
  const {w}=handViewer();
  try{
    const data=sourceMidi([0,0xc0,0,0,0xc0,1,0,0x90,60,90,0,0xc0,0,0,0x90,60,72,
      48,0x80,60,0,0,0x80,60,0],[0,0x90,60,55,48,0x80,60,0]);
    const {readMidi,describeNotes,matchHands}=w.PianoEnhancements;
    const notes=describeNotes(readMidi(data.buffer));
    const rows=[["1:0",0,60,0,48,"right"],["0:4",0,60,0,48,"right"],["0:2",0,60,0,48,"left"]];
    const {hands,sources}=matchHands(notes,rows);
    expect(notes.map(n=>[n.program,Math.round(n.velocity*127),hands[n.id],sources[n.id]])).toEqual([
      [0,72,"right","0:4"],[1,90,"left","0:2"],[0,55,"right","1:0"]
    ]);
    expect(matchHands(notes,rows.slice(0,2)).sources).toEqual({"0:4":"0:4","1:0":"1:0"});
  }finally{w.close();}
});

it("preserves an attack through a program change and routes a later same-key repeat independently",()=>{
  const {w}=handViewer();
  try{
    const data=sourceMidi([0,0x90,60,83,24,0xc0,40,36,0x80,60,19,
      0,0x90,60,65,24,0x80,60,0,0,0xc0,0,12,0x90,60,97,48,0x90,60,0]);
    const {readMidi,describeNotes,matchHands,createHandRouter,segmentAt}=w.PianoEnhancements;
    const midi=readMidi(data.buffer);
    const notes=describeNotes(midi).sort((a,b)=>a.start-b.start);
    expect(notes.map(n=>[n.ticks,n.durationTicks,n.piano,Math.round(n.velocity*127)])).toEqual([
      [0,60,true,83],[60,24,false,65],[96,48,true,97]
    ]);
    const {hands,sources}=matchHands(notes,[["0:0",0,60,0,60,"left"],["0:6",0,60,96,144,"right"]]);
    expect(notes.map(n=>sources[n.id])).toEqual(["0:0",undefined,"0:6"]);
    for(const cut of [0,12,36]){
      const segment=segmentAt(midi,midi.header.ticksToSeconds(cut),hands);
      const route=createHandRouter(segment.notes,n=>hands[n.id],hand=>hand==="right");
      const synth={midiNoteOn:vi.fn(),midiNoteOff:vi.fn()};
      const events=parseMidi(new Uint8Array(segment.data)).tracks.flat().filter(e=>["noteOn","noteOff","programChange"].includes(e.type));
      expect(events.filter(e=>e.type==="programChange").map(e=>e.programNumber)).toEqual(cut===36?[40,0,40,0]:[40,0]);
      const handled=events.filter(e=>e.type!=="programChange").map(e=>route(synth,e.type==="noteOn"?0x90:0x80,
        {getChannel:()=>e.channel,getKey:()=>e.noteNumber,getVelocity:()=>e.velocity}));
      expect(handled).toEqual([true,true,false,false,true,true]);
      expect(synth.midiNoteOn.mock.calls).toEqual([[32,60,97]]);
      expect(synth.midiNoteOff.mock.calls).toEqual([[16,60],[32,60]]);
    }
  }finally{w.close();}
});

it("uses retained full-file IDs after score filtering and keeps a held piano note audible over a program change",async()=>{
  const {w,click,live,field}=handViewer();
  try{
    const bytes=sourceMidi([0,0x90,48,87,24,0xc0,40,48,0x80,48,0,0,0x90,67,90,24,0x80,67,0]);
    const score={hash:"song",revision:2,notes:[["0:11",0,48,0,72,"left"]]};
    w.pianoHands=vi.fn(async()=>({...score,revision:3,notes:[["0:11",0,48,0,72,"right"],["1:1",0,48,0,72,"left"]]}));
    expect(await w.openPianoVisualizer("score.mid",w.btoa(String.fromCharCode(...bytes)),score)).toBe(true);
    click("play");
    expect(live).toEqual([48,67].map(key=>440*Math.pow(2,(key-69)/12)));
    click("stop");click("edit-hands");
    expect(field("note-select").options).toHaveLength(1);
    click("assign-right");
    await vi.waitFor(()=>expect(field("note-select").options[0].text).toContain("48 · right"));
    expect(w.pianoHands).toHaveBeenCalledWith("score.mid",{hash:"song",revision:2,overrides:{"0:11":"right"}});
    click("toggle-right");click("play");
    expect(live.slice(2)).toEqual([440*Math.pow(2,(67-69)/12)]);
  }finally{w.close();}
});

it("reserves queue slots for stray releases, zero-length events and unmatched attacks before a repeated pitch",()=>{
  const {w}=handViewer();
  try{
    const bytes=sourceMidi([0,0x90,60,69,0,0x80,60,0,12,0x80,60,0,12,0x90,60,80],
      [36,0x90,60,94,48,0x80,60,0]);
    const {readMidi,describeNotes,segmentAt,createHandRouter}=w.PianoEnhancements;
    const midi=readMidi(bytes.buffer);
    expect(describeNotes(midi).map(n=>n.id)).toEqual(["1:0"]);
    for(const cut of [0,6]){
      const segment=segmentAt(midi,midi.header.ticksToSeconds(cut),{"1:0":"right"});
      const route=createHandRouter(segment.notes,n=>n.id==="1:0"?"right":null,()=>true);
      const synth={midiNoteOn:vi.fn(),midiNoteOff:vi.fn()};
      const result=parseMidi(new Uint8Array(segment.data)).tracks.flat()
        .filter(e=>e.type==="noteOn"||e.type==="noteOff")
        .map(e=>route(synth,e.type==="noteOn"?0x90:0x80,{getChannel:()=>0,getKey:()=>60,getVelocity:()=>e.velocity}));
      expect(result).toEqual(cut?[false,false,true,true]:[false,false,false,false,true,true]);
      expect(synth.midiNoteOn.mock.calls).toEqual([[32,60,94]]);
      expect(synth.midiNoteOff.mock.calls).toEqual([[32,60]]);
    }
  }finally{w.close();}
});

it("preserves shared pedal, tempo and pitch bend on seek without resurrecting a released note at pedal-up",()=>{
  const {w}=handViewer();
  try{
    const bytes=sourceMidi(
      [0,0xff,0x51,3,7,161,32,6,0xb2,64,127,20,0xe2,0,80,70,0xb2,64,0,48,0xe2,0,64],
      [0,0x92,60,110,24,0x82,60,0,12,0x92,60,85,72,0x82,60,0]);
    const {readMidi,segmentAt,createHandRouter}=w.PianoEnhancements;
    const midi=readMidi(bytes.buffer);
    for(const cut of [48,96]){
      const segment=segmentAt(midi,midi.header.ticksToSeconds(cut),{"1:0":"left","1:2":"right"});
      const events=parseMidi(segment.data).tracks[0];
      expect(events.find(e=>e.type==="setTempo").microsecondsPerBeat).toBe(500000);
      expect(events.filter(e=>e.type==="pitchBend").map(e=>e.value)).toEqual([2048,0]);
      expect(events.filter(e=>e.type==="controller").at(-1).value).toBe(0);
      const route=createHandRouter(segment.notes,n=>n.hand,()=>true);
      const synth={midiNoteOn:vi.fn(),midiNoteOff:vi.fn()};
      for(const event of events.filter(e=>e.type==="noteOn"||e.type==="noteOff")){
        expect(route(synth,event.type==="noteOn"?0x90:0x80,
          {getChannel:()=>2,getKey:()=>60,getVelocity:()=>event.velocity})).toBe(true);
      }
      const channels=cut===48?[18,34]:[34];
      expect(synth.midiNoteOn.mock.calls.map(([ch])=>ch)).toEqual(channels);
      expect(synth.midiNoteOff.mock.calls.map(([ch])=>ch)).toEqual(channels);
      expect(synth.midiNoteOn.mock.calls.at(-1)[2]).toBe(85);
    }
  }finally{w.close();}
});

it("uses the same verified SoundFont routes live, after seeking, during export and after correcting a note",async()=>{
  const {w,field,click,render}=handViewer();
  try{
    const bytes=sourceMidi([0,0x90,60,50,0,0x80,60,0,8,0x90,60,79,24,0xc0,40,
      36,0x80,60,0,0,0xc0,0,0,0x90,60,94,48,0x80,60,0]).buffer;
    const font="/soundfonts/test.sf2";
    w.loadSheetsSettings=async()=>({visualizer_soundfont:font});
    w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[{filename:"test.sf2",url:font}]}),arrayBuffer:async()=>bytes});
    w.AudioContext.prototype.createBuffer=(_channels,length)=>({getChannelData:()=>new Float32Array(length)});
    vi.spyOn(w.document.head,"appendChild").mockImplementation(node=>{queueMicrotask(()=>node.onload?.());return node;});
    const plays=[];
    let audio;
    const processor=new w.EventTarget();
    processor.connect=vi.fn();
    w.JSSynth={waitForReady:async()=>{},Synthesizer:class{
      init(){} setChannelType(){} createAudioNode(context){audio=context;return processor;} loadSFont(){return 1;}
      stopPlayer(){} closePlayer(){} resetPlayer(){} midiAllSoundsOff(){} render(){} midiNoteOff(){}
      hookPlayerMIDIEvents(handler){this.route=handler;}
      addSMFDataToPlayer(data){this.events=parseMidi(new Uint8Array(data)).tracks.flat();}
      midiNoteOn(channel,key,velocity){plays.at(-1).push([channel,key,velocity]);}
      playPlayer(){
        plays.push([]);
        for(const e of this.events)if(e.type==="noteOn"||e.type==="noteOff"){
          this.route(this,e.type==="noteOn"?0x90:0x80,{getChannel:()=>e.channel,getKey:()=>e.noteNumber,getVelocity:()=>e.velocity});
        }
      }
    }};
    const map=(revision,overrides={})=>({hash:"song",revision,overrides,notes:[
      ["0:2",0,60,8,68,overrides["0:2"]??"left"],["0:6",0,60,68,116,"right"]
    ]});
    w.pianoHands=vi.fn(async(_file,{revision,overrides})=>map(revision+1,overrides));
    await w.openPianoVisualizer("song.mid",undefined,map(1));
    click("toggle-left");click("play");
    await vi.waitFor(()=>expect(plays).toHaveLength(1));
    const position=()=>{w.requestAnimationFrame.mock.lastCall[0]();return +field("seek").value;};
    audio.currentTime=.08;
    expect(position()).toBe(0);
    processor.dispatchEvent(Object.assign(new w.Event("audioprocess"),{playbackTime:.25}));
    expect(position()).toBe(0);
    audio.currentTime=.29;
    expect(position()).toBeCloseTo(.04);
    click("stop");w.seekPianoPlayback(12/960);click("play");
    await vi.waitFor(()=>expect(plays).toHaveLength(2));
    audio.currentTime=.34;
    processor.dispatchEvent(Object.assign(new w.Event("audioprocess"),{playbackTime:.50}));
    expect(position()).toBeCloseTo(12/960,5);
    audio.currentTime=.52;
    expect(position()).toBeCloseTo(12/960+.02,5);
    click("stop");click("render-video");click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(plays).toEqual(Array(3).fill([[32,60,94]]));
    click("edit-hands");click("assign-right");
    await vi.waitFor(()=>expect(field("note-select").options[0].text).toContain("60 · right"));
    click("play");
    await vi.waitFor(()=>expect(plays[3]).toEqual([[32,60,79],[32,60,94]]));
    click("stop");click("assign-auto");
    await vi.waitFor(()=>expect(field("note-select").options[0].text).toContain("60 · left"));
    click("play");
    await vi.waitFor(()=>expect(plays[4]).toEqual([[32,60,94]]));
    click("stop");
    delete w.loadVideoExporter;
    const stream={getVideoTracks:()=>[{}],getAudioTracks:()=>[{}],getTracks:()=>[]};
    field("canvas").captureStream=()=>stream;
    audio.createMediaStreamDestination=()=>({stream});
    w.MediaStream=class{constructor(){return stream;}};
    let recorder;
    w.MediaRecorder=class{
      static isTypeSupported(){return true;}
      constructor(_stream,options){this.mimeType=options.mimeType;recorder=this;}
      start(){this.state="recording";}
      pause(){this.state="paused";}
      resume(){this.state="recording";}
      stop(){this.state="inactive";this.onstop();}
    };
    click("render-video");click("video-start");
    await vi.waitFor(()=>expect(plays).toHaveLength(6));
    processor.dispatchEvent(Object.assign(new w.Event("audioprocess"),{playbackTime:.7}));
    expect(position()).toBe(0);
    expect(recorder.state).toBe("paused");
    audio.currentTime=.71;
    expect(position()).toBeCloseTo(.01);
    expect(recorder.state).toBe("recording");
    click("render-video");
    expect(recorder.state).toBe("inactive");
  }finally{w.close();}
});

it("keeps playable notes when the source reader fails without offering unverifiable hand edits",async()=>{
  const {w,map,field,click,live}=handViewer();
  try{
    Object.assign(w,{Header,parseMidi:()=>{throw Error("No index");},writeMidi});
    expect(await w.openPianoVisualizer("song.mid",undefined,map())).toBe(true);
    expect(field("tools-status").textContent).toBe("");
    expect(field("edit-hands").disabled).toBe(true);
    click("toggle-left");click("toggle-right");click("play");
    expect(live).toHaveLength(3);
  }finally{w.close();}
});

it("routes overlapping repeats by their source IDs after a seek across a program change",()=>{
  const {w}=handViewer();
  try{
    // Violin and percussion first, then two overlapping piano Cs on channel 0.
    const events=[0,0xc0,40,0,0x90,60,70,0,0x99,60,80,60,0x89,60,0,60,0x80,60,0,
      0,0xc0,0,0,0x90,60,100,24,0x90,60,68,24,0xb0,64,127,
      72,0x80,60,0,120,0x80,60,0,120,0xb0,64,0,0,0xff,47,0];
    const midi=new Midi(new Uint8Array([77,84,104,100,0,0,0,6,0,0,0,1,1,224,
      77,84,114,107,0,0,0,events.length,...events]));
    const {describeNotes,matchHands,segmentAt,createHandRouter}=w.PianoEnhancements;
    const notes=describeNotes(midi);
    const {hands,sources,incomplete}=matchHands(notes,[["0:7",0,60,144,360,"right"],["0:6",0,60,120,240,"left"]]);
    expect(incomplete).toBe(false);
    expect(notes.map(n=>sources[n.id])).toEqual([undefined,undefined,"0:6","0:7"]);
    const seek=segmentAt(midi,midi.header.ticksToSeconds(180),hands);
    expect(seek.notes.map(n=>sources[n.id])).toEqual(["0:6","0:7"]);
    const route=createHandRouter(seek.notes,n=>hands[n.id],hand=>hand==="right");
    const synth={midiNoteOn:vi.fn(),midiNoteOff:vi.fn(),midiControl:vi.fn()};
    const event={getChannel:()=>0,getKey:()=>60,getVelocity:()=>68,getControl:()=>64,getValue:()=>127};
    expect(route(synth,0xb0,event)).toBe(false);
    expect(synth.midiControl.mock.calls).toEqual([[16,64,127],[32,64,127]]);
    for(const type of [0x90,0x90,0x80,0x80])expect(route(synth,type,event)).toBe(true);
    expect(synth.midiNoteOn.mock.calls).toEqual([[32,60,68]]);
    expect(synth.midiNoteOff.mock.calls).toEqual([[16,60],[32,60]]);
  }finally{w.close();}
});

it("keeps unmatched piano notes audible through live and offline playback without a warning",async()=>{
  const {w,field,click,map,live,offline,render}=handViewer();
  try{
    const partial=map();
    partial.notes.pop();
    await w.openPianoVisualizer("song.mid",undefined,partial);
    expect(field("tools-status").textContent).toBe("");
    click("toggle-left");click("toggle-right");click("play");
    expect(live).toEqual([440*Math.pow(2,(48-69)/12),440]);
    click("stop");click("render-video");click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(offline).toEqual(live);
  }finally{w.close();}
});

it("plays the source when hand analysis cannot read the file identity",async()=>{
  const {w,field,click,live}=handViewer();
  try{
    w.pianoHands=vi.fn();
    Object.defineProperty(w.crypto,"subtle",{value:{digest:async()=>{throw Error("File identity unavailable.");}}});
    expect(await w.openPianoVisualizer("song.mid")).toBe(true);
    expect(field("tools-status").textContent).toBe("");
    expect(field("edit-hands").disabled).toBe(true);
    expect(field("export-hands").disabled).toBe(true);
    click("toggle-left");click("toggle-right");click("play");
    expect(live).toHaveLength(3);
    expect(w.pianoHands).not.toHaveBeenCalled();
  }finally{w.close();}
});

it("plays complete notes without a notice when an unreleased key prevents analysis and motion is unavailable",async()=>{
  const {w,field,click,live}=handViewer(true);
  try{
    const bytes=sourceMidi([0,0x90,48,80,0,0x90,72,99,96,0x80,72,0]).buffer;
    w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[]}),arrayBuffer:async()=>bytes});
    w.pianoHands=vi.fn().mockRejectedValue(new Error("MIDI contains notes without releases."));
    w.PianoMotion.load=vi.fn().mockRejectedValue(new Error("Unavailable"));
    expect(await w.openPianoVisualizer("unfinished.mid")).toBe(true);
    expect(w.pianoHands).toHaveBeenCalledOnce();
    expect(w.PianoMotion.load).toHaveBeenCalledOnce();
    expect(field("tools-status").textContent).toBe("");
    expect(field("edit-hands").disabled).toBe(true);
    click("play");
    expect(live).toEqual([440*Math.pow(2,(72-69)/12)]);
  }finally{w.close();}
});

it("retains the current split and unrelated status when a background refresh fails",async()=>{
  const {w,field,click,map}=handViewer();
  try{
    await w.openPianoVisualizer("song.mid",undefined,map(2));
    click("edit-hands");
    field("tools-status").textContent="Video download started.";
    w.pianoHands=vi.fn().mockRejectedValueOnce(new Error("Unavailable")).mockResolvedValueOnce(map(3));
    await w.refreshPianoHands({hash:"source",revision:3});
    expect(field("tools-status").textContent).toBe("Video download started.");
    expect(field("note-select").options[0].text).toContain("48 · left");
    await w.refreshPianoHands({hash:"source",revision:3});
    expect(w.pianoHands).toHaveBeenCalledTimes(2);
  }finally{w.close();}
});

it("persists corrections by original event ID, restores them on reload and migrates legacy edits only once",async()=>{
  const {w,field,click,map,bytes}=handViewer();
  try{
    const key=await w.PianoEnhancements.storageKey(bytes);
    const hash=key.split(":")[1];
    w.localStorage.setItem(key,JSON.stringify({"0:0":"right","2:0":"left","1:0":"invalid"}));
    let saved={...map(),hash};
    w.pianoHands=vi.fn(async(_name,changes)=>{
      if(changes.overrides)saved={...map(saved.revision+1,changes.overrides),hash};
      return saved;
    });
    await w.openPianoVisualizer("song.mid");
    expect(w.pianoHands).toHaveBeenCalledWith("song.mid",{hash});
    expect(w.pianoHands).toHaveBeenCalledWith("song.mid",{hash,revision:0,overrides:{"1:2":"right"}});
    click("edit-hands");
    const select=field("note-select");
    expect(select.options.length).toBe(2);
    expect(select.options[0].text).toContain("48 · right");
    select.selectedIndex=1;select.dispatchEvent(new w.Event("change"));
    click("assign-left");
    await vi.waitFor(()=>expect(select.options[1].text).toContain("72 · left"));
    expect(w.pianoHands).toHaveBeenLastCalledWith("song.mid",{hash,revision:1,overrides:{"1:2":"right","2:2":"left"}});
    await w.openPianoVisualizer("renamed.mid");
    expect(select.options[1].text).toContain("72 · left");
    click("assign-auto");
    await vi.waitFor(()=>expect(select.options[0].text).toContain("48 · left"));
    expect(saved.overrides).toEqual({"2:2":"left"});
    click("reset-hands");
    await vi.waitFor(()=>expect(select.options[1].text).toContain("72 · right"));
    await w.openPianoVisualizer("song.mid");
    expect(saved.overrides).toEqual({});
    expect(select.options[0].text).toContain("48 · left");
  }finally{w.close();}
});

it("migrates only unambiguous legacy playback indices to verified attack IDs",async()=>{
  const {w,field}=handViewer();
  try{
    const bytes=sourceMidi([0,0x90,60,80,24,0x80,60,0],
      [0,0x90,60,80,24,0x80,60,0,0,0x90,71,89,24,0x80,71,0]).buffer;
    w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[]}),arrayBuffer:async()=>bytes});
    const key=await w.PianoEnhancements.storageKey(bytes),hash=key.split(":")[1];
    const legacy={"0:0":"left","1:1":"right"};
    w.localStorage.setItem(key,JSON.stringify(legacy));
    const notes=[["0:0",0,60,0,24,"right"],["1:0",0,60,0,24,"left"],["1:2",0,71,24,48,"left"]];
    w.pianoHands=vi.fn().mockResolvedValueOnce({hash,revision:0,notes}).mockRejectedValueOnce(new Error("Disk full"));
    expect(await w.openPianoVisualizer("legacy.mid")).toBe(true);
    expect(w.pianoHands).toHaveBeenLastCalledWith("legacy.mid",{hash,revision:0,overrides:{"1:2":"right"}});
    expect(JSON.parse(w.localStorage.getItem(key))).toEqual(legacy);
    expect(field("tools-status").textContent).toBe("");
  }finally{w.close();}
});

it("preserves newer hand revisions when a save finishes late and keeps rejected edits out of playback",async()=>{
  const {w,field,click,map}=handViewer();
  try{
    await w.openPianoVisualizer("song.mid",undefined,map(2));
    click("edit-hands");
    let finish;
    w.pianoHands=vi.fn().mockImplementationOnce(()=>new Promise(resolve=>{finish=resolve;})).mockResolvedValueOnce(map(4));
    click("assign-right");
    await w.refreshPianoHands({hash:"different",revision:8});
    await w.refreshPianoHands({hash:"source",revision:2});
    expect(w.pianoHands).toHaveBeenCalledOnce();
    await w.refreshPianoHands({hash:"source",revision:4});
    finish(map(3,{"1:2":"right"}));
    await vi.waitFor(()=>expect(field("assign-right").disabled).toBe(false));
    expect(field("note-select").options[0].text).toContain("48 · left");
    w.pianoHands.mockRejectedValueOnce(new Error("Disk full"));
    click("assign-right");
    await vi.waitFor(()=>expect(field("tools-status").textContent).toContain("Disk full"));
    expect(w.pianoHands).toHaveBeenLastCalledWith("song.mid",{hash:"source",revision:4,overrides:{"1:2":"right"}});
    expect(field("note-select").options[0].text).toContain("48 · left");
  }finally{w.close();}
});

it("ignores hand responses for a different file or older than the announced split",async()=>{
  const {w,field,click,map}=handViewer();
  try{
    await w.openPianoVisualizer("song.mid",undefined,map(2));
    click("edit-hands");
    const label=()=>field("note-select").options[0].text;
    w.pianoHands=vi.fn()
      .mockResolvedValueOnce(map(3,{"1:2":"right"}))
      .mockResolvedValueOnce({...map(4,{"1:2":"right"}),hash:"different"})
      .mockResolvedValueOnce(map(4,{"1:2":"right"}));
    for(const expected of ["left","left","right"]){
      await w.refreshPianoHands({hash:"source",revision:4});
      expect(label()).toContain("48 · "+expected);
    }
  }finally{w.close();}
});

it("keeps one split for the entire video and refreshes the latest score change after export",async()=>{
  const {w,field,click,map,render}=handViewer();
  try{
    let finish;
    render.mockImplementationOnce(()=>new Promise(resolve=>{finish=resolve;}));
    w.pianoHands=vi.fn(async()=>map(4,{"1:2":"right"}));
    await w.openPianoVisualizer("song.mid",undefined,map(2));
    click("render-video");click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    await w.refreshPianoHands({hash:"source",revision:4});
    await w.refreshPianoHands({hash:"source",revision:3});
    expect(w.pianoHands).not.toHaveBeenCalled();
    finish();
    await vi.waitFor(()=>expect(w.pianoHands).toHaveBeenCalledOnce());
    click("edit-hands");
    expect(field("note-select").options[0].text).toContain("48 · right");
  }finally{w.close();}
});

it("keeps non-piano parts audible when both hands are muted in live playback and offline export",async()=>{
  const {w,click,map,live,offline,render}=handViewer();
  try{
    await w.openPianoVisualizer("song.mid",undefined,map());
    click("toggle-left");click("toggle-right");click("play");
    expect(live).toEqual([440]);
    click("stop");click("render-video");click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(offline).toEqual([440]);
  }finally{w.close();}
});

it.each([
  ["window","high",1920,1080,60,12],
  ["portrait","fast",1080,1920,30,6],
  ["landscape","ultra",3840,2160,60,40],
  ["square","ultra",2160,2160,60,40],
])("previews and renders %s framing at %s quality",async(framing,preset,width,height,fps,mbps)=>{
  const {w,click,field,map,render}=handViewer(true);
  try{
    let saved={...w.loadSheetsSettingsSync(),visualizer_performance_mode:true};
    let finish;
    render.mockImplementationOnce(({draw})=>{draw(0);return new Promise(resolve=>{finish=resolve;});});
    w.loadSheetsSettingsSync=()=>saved;
    w.saveSheetsSettings=next=>{saved=next;};
    await w.openPianoVisualizer("song.mid",undefined,map());
    click("render-video");
    expect(field("video-framing").value).toBe("window");
    expect(field("video-preset").value).toBe("high");
    expect(render).not.toHaveBeenCalled();
    const select=(key,value)=>{
      const input=field("video-"+key);input.value=value;input.dispatchEvent(new w.Event("change",{bubbles:true}));
    };
    select("framing",framing);
    select("preset",preset);
    expect(saved.visualizer_video).toMatchObject({framing,preset});
    expect(field("video-summary").textContent).toContain(`${width} × ${height} · ${fps} fps`);
    const previewRatio=()=>{
      w.dispatchEvent(new w.Event("resize"));
      w.requestAnimationFrame.mock.lastCall[0]();
      return Number(field("canvas").style.aspectRatio);
    };
    expect(previewRatio()).toBeCloseTo(width/height);
    w.document.dispatchEvent(new w.KeyboardEvent("keydown",{key:"Escape"}));
    expect(field("video").hidden).toBe(true);
    expect(previewRatio()).toBeCloseTo(640/360);
    await w.openPianoVisualizer("again.mid",undefined,map());
    expect(Number(field("canvas").style.aspectRatio)).toBeCloseTo(640/360);
    click("render-video");
    expect(field("video-framing").value).toBe(framing);
    click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(render.mock.calls[0][0].config).toMatchObject({fps,bitrate:mbps*1e6,hardware:"no-preference"});
    expect(field("canvas").width).toBe(width);
    expect(field("canvas").height).toBe(height);
    click("render-video");finish();
    await vi.waitFor(()=>expect(field("render-video").disabled).toBe(false));
    expect(previewRatio()).toBeCloseTo(640/360);
    expect([field("canvas").width,field("canvas").height]).toEqual([480,270]);
    click("render-video");
    expect(previewRatio()).toBeCloseTo(width/height);
  }finally{w.close();}
});

it("keeps custom resolution linked to framing and rejects invalid advanced settings",async()=>{
  const {w,click,field,map,render}=handViewer();
  try{
    w.saveSheetsSettings=vi.fn();
    await w.openPianoVisualizer("song.mid",undefined,map());
    click("render-video");click("video-advanced");
    const change=(key,value)=>{
      const input=field("video-"+key);input.value=value;input.dispatchEvent(new w.Event("change",{bubbles:true}));
    };
    change("width",1280);
    expect(field("video-preset").value).toBe("custom");
    expect(field("video-height").value).toBe("720");
    change("hardware","prefer-software");
    change("format","webm");
    change("bitrate",5.5);
    change("fps",144);
    click("video-start");
    expect(render).not.toHaveBeenCalled();
    change("fps",24);
    click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(render.mock.calls[0][0].config).toMatchObject({fps:24,bitrate:5500000,format:"webm",hardware:"prefer-software"});
    expect(field("canvas").width).toBe(1280);
    expect(field("canvas").height).toBe(720);
  }finally{w.close();}
});

it("checks hardware and format availability before rendering and uses the displayed fallback",async()=>{
  const {w,click,field,map,render}=handViewer();
  try{
    w.loadSheetsSettingsSync=()=>({visualizer_style:"classic",visualizer_video:{hardware:"prefer-hardware"}});
    w.loadVideoExporter=async()=>({
      offlineVideoCodec:async(_w,_h,_time,_sample,_format,config)=>config.hardware==="no-preference"?"vp9":null,
      renderOfflineVideo:render,
    });
    await w.openPianoVisualizer("song.mid",undefined,map());
    click("render-video");
    await vi.waitFor(()=>expect(field("video-summary").textContent).toContain("Using Automatic"));
    expect(field("video-summary").textContent).toContain("Using WebM");
    click("video-start");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(render.mock.calls[0][0]).toMatchObject({codec:"vp9",config:{hardware:"no-preference"}});
  }finally{w.close();}
});

it("keeps the Appearance click handler on the stack while messaging the parent in WebKit",()=>{
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const {window:w}=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});
  try{
    w.matchMedia=()=>({matches:false});
    w.HTMLCanvasElement.prototype.getContext=()=>({});
    w.loadSheetsSettingsSync=()=>({});
    const button=w.document.getElementById("pv-appearance");
    const listeners=vi.spyOn(button,"addEventListener");
    // A sentinel detects returning postMessage directly, which loses the iframe sender on Mac.
    const post=vi.spyOn(w,"postMessage").mockReturnValue(Symbol());
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-motion.js","piano-visualizer.js"])w.eval(source(file));
    const click=listeners.mock.calls.find(([type])=>type==="click")[1];
    expect(click.call(button,new w.MouseEvent("click"))).toBeUndefined();
    expect(post).toHaveBeenCalledWith({type:"converter-open-appearance"},w.location.origin);
  }finally{w.close();}
});

it("updates the score, waits for export silence, resumes and releases audio on pagehide",async()=>{
  const channels=new Set(),windows=[];
  const midi=new Midi();midi.addTrack().addNote({midi:60,time:0,duration:2,velocity:0.7});
  function viewer(){
    const dom=new JSDOM(readFileSync(resolve("public/converter/visualizer.html"),"utf8"),{url:"http://localhost",runScripts:"outside-only"});
    windows.push(dom.window);const w=dom.window;
    w.document.documentElement.classList.add("score-transport");
    w.requestAnimationFrame=vi.fn(()=>1);w.cancelAnimationFrame=vi.fn();w.matchMedia=()=>({matches:false});
    w.onPianoPlayback=vi.fn();
    w.HTMLCanvasElement.prototype.getContext=()=>({setTransform(){}});
    Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle});w.Midi=Midi;
    w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});w.loadSheetsSettings=async()=>({});
    w.saveSheetsSettings=vi.fn();w.MidiDownloads={ensureLibrary:async()=>{}};
    w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[]}),arrayBuffer:async()=>midi.toArray().buffer});
    w.BroadcastChannel=class {
      constructor(name){this.name=name;channels.add(this);}
      postMessage(data){for(const peer of channels)if(peer!==this&&peer.name===this.name)peer.onmessage?.({data});}
      close(){channels.delete(this);}
    };
    const stops=[];let audioTime=0,finishSuspend;
    const suspend=vi.fn(function(){return new Promise(resolve=>{finishSuspend=()=>{this.state="suspended";resolve();};});});
    const resume=vi.fn(async function(){this.state="running";});
    w.AudioContext=class {
      get currentTime(){return audioTime;}state="running";
      suspend=suspend;resume=resume;
      createGain(){return {connect(){},disconnect(){},gain:{value:1,setValueAtTime(){},linearRampToValueAtTime(){},exponentialRampToValueAtTime(){},setTargetAtTime(){}}};}
      createOscillator(){const stop=vi.fn();stops.push(stop);return {frequency:{value:0},connect(){},disconnect(){},start(){},stop};}
    };
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-motion.js","piano-visualizer.js"])w.eval(readFileSync(resolve("public/converter",file),"utf8"));
    return {w,stops,suspend,resume,silence:()=>finishSuspend(),play:()=>w.document.getElementById("pv-play"),tick:time=>{audioTime=time;w.requestAnimationFrame.mock.lastCall[0]();}};
  }
  try{
    const first=viewer();await first.w.openPianoVisualizer("first.mid");first.play().click();await Promise.resolve();
    expect(first.play().getAttribute("aria-label")).toBe("Pause");
    first.tick(0);first.w.onPianoPlayback.mockClear();
    first.tick(1/60);first.tick(2/60);
    expect(first.w.onPianoPlayback.mock.calls.map(([state])=>state.time)).toEqual([1/60,2/60]);
    first.w.seekPianoPlayback(1.25);await Promise.resolve();
    expect(first.play().getAttribute("aria-label")).toBe("Pause");
    first.tick(.1);
    expect(first.w.onPianoPlayback.mock.lastCall[0].time).toBeCloseTo(1.25+.1-2/60);
    first.play().click();
    first.w.seekPianoPlayback(.5);first.tick(.2);
    expect(first.play().getAttribute("aria-label")).toBe("Play");
    expect(first.w.onPianoPlayback.mock.lastCall[0].time).toBeCloseTo(.5);
    first.w.seekPianoPlayback(Infinity);
    expect(first.w.onPianoPlayback.mock.lastCall[0].time).toBeCloseTo(.5);
    first.w.seekPianoPlayback(-1);
    expect(first.w.onPianoPlayback.mock.lastCall[0].time).toBe(0);
    first.play().click();await Promise.resolve();
    const second=viewer();await second.w.openPianoVisualizer("second.mid");
    expect(first.play().getAttribute("aria-label")).toBe("Play");
    expect(first.stops[0]).toHaveBeenLastCalledWith();
    second.play().click();await Promise.resolve();first.play().click();await Promise.resolve();
    expect(second.play().getAttribute("aria-label")).toBe("Play");
    first.tick(.5);
    const position=first.w.onPianoPlayback.mock.lastCall[0].time;
    let silent=false;
    const paused=first.w.pausePianoPlayback().then(()=>{silent=true;});
    expect(first.play().getAttribute("aria-label")).toBe("Play");
    expect(first.stops.at(-1)).toHaveBeenLastCalledWith();
    expect(first.suspend).toHaveBeenCalledOnce();
    await Promise.resolve();expect(silent).toBe(false);
    first.silence();await paused;expect(silent).toBe(true);
    first.w.setVisualizerActive(true);
    expect(first.play().getAttribute("aria-label")).toBe("Play");
    first.play().click();await new Promise(resolve=>setTimeout(resolve,0));
    expect(first.resume).toHaveBeenCalledOnce();
    expect(first.play().getAttribute("aria-label")).toBe("Pause");
    first.tick(.6);expect(first.w.onPianoPlayback.mock.lastCall[0].time).toBeCloseTo(position+.1);
    first.w.dispatchEvent(new first.w.Event("pagehide"));
    expect(first.play().getAttribute("aria-label")).toBe("Play");
    expect(first.stops.at(-1)).toHaveBeenLastCalledWith();
  }finally{for(const w of windows)w.close();}
});

it("sends only player settings that changed so other-window drafts stay intact",async()=>{
  const dom=new JSDOM("",{url:"http://localhost",runScripts:"outside-only"});const w=dom.window;
  w.fetch=vi.fn();const nativeFetch=w.fetch;const post=vi.spyOn(w,"postMessage");
  try{
    w.eval(readFileSync(resolve("public/converter/bridge.js"),"utf8"));
    w.dispatchEvent(new w.MessageEvent("message",{source:w,origin:w.location.origin,data:{type:"converter-visualize",settings:{visualizer_speed:280,visualizer_soundfont:""},assetRoot:"/"}}));
    await w.saveSheetsSettings({visualizer_speed:280,visualizer_soundfont:"/soundfonts/piano.sf2"});
    expect(post).toHaveBeenCalledWith({type:"converter-settings-save",settings:{visualizer_soundfont:"/soundfonts/piano.sf2"}},w.location.origin);
    await w.fetch('/soundfonts/piano.sf2',{headers:{Range:'bytes=0-1023'}});
    expect(nativeFetch).toHaveBeenCalledWith('/soundfonts/piano.sf2',{headers:{Range:'bytes=0-1023'}});
  }finally{w.close();}
});

it("does not restart hidden animation when an asynchronous MIDI load finishes",async()=>{
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const dom=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});
  const w=dom.window;
  const raf=vi.fn(()=>1);
  w.requestAnimationFrame=raf;w.cancelAnimationFrame=vi.fn();
  w.matchMedia=()=>({matches:false});
  w.HTMLCanvasElement.prototype.getContext=()=>({setTransform:()=>{}});
  Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle});
  w.Midi=Midi;
  w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});
  w.loadSheetsSettings=async()=>({});
  w.saveSheetsSettings=vi.fn(async()=>{});
  w.AudioContext=class{constructor(){throw new Error("No audio device in this test");}};
  const audioError=vi.spyOn(w.console,"error").mockImplementation(()=>{});
  const midi=new Midi();midi.addTrack().addNote({midi:60,time:0,duration:1,velocity:0.7});
  w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[]}),arrayBuffer:async()=>midi.toArray().buffer});
  let finishLibrary;
  w.MidiDownloads={ensureLibrary:()=>new Promise(resolve=>{finishLibrary=resolve;})};
  try{
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-motion.js","piano-visualizer.js"])w.eval(source(file));
    const loading=w.openPianoVisualizer("test.mid");
    w.setVisualizerActive(false);
    finishLibrary();await loading;
    expect(w.document.getElementById("pv-render-video").disabled).toBe(false);
    expect(raf).not.toHaveBeenCalled();
    w.setVisualizerActive(true);
    expect(raf).toHaveBeenCalledOnce();
    expect(audioError).toHaveBeenCalledWith("SoundFont load error:",expect.any(Error));
    w.fetch=async path=>{if(path==="/api/soundfonts")return {json:async()=>({soundfonts:[{filename:"piano.sf2",url:"/soundfonts/piano.sf2",size:1024}]})};throw new Error("Unavailable test asset");};
    await w.refreshPianoSoundFonts();
    expect(w.document.getElementById("pv-soundfont-select").value).toBe("builtin");
    await w.refreshPianoSoundFonts("/soundfonts/piano.sf2");
    await Promise.resolve();await Promise.resolve();
    expect(w.document.getElementById("pv-soundfont-select").value).toBe("/soundfonts/piano.sf2");
    expect(w.saveSheetsSettings).toHaveBeenCalledWith(expect.objectContaining({visualizer_soundfont:"/soundfonts/piano.sf2"}));
    w.fetch=async()=>{throw new Error("SoundFont list unavailable");};
    await w.refreshPianoSoundFonts();
    expect(w.document.getElementById("pv-soundfont-select").selectedOptions[0].textContent).toBe("Basic synth (fast)");
  }finally{dom.window.close();}
});

it("loads a selected SoundFont with bounded ranges and detects incomplete delivery",async()=>{
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const dom=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});const w=dom.window;
  w.requestAnimationFrame=vi.fn(()=>1);w.cancelAnimationFrame=vi.fn();w.matchMedia=()=>({matches:false});
  w.HTMLCanvasElement.prototype.getContext=()=>({setTransform:()=>{}});Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle});w.Midi=Midi;
  w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});w.loadSheetsSettings=async()=>({visualizer_soundfont:"/soundfonts/test.sf2"});w.saveSheetsSettings=vi.fn();w.MidiDownloads={ensureLibrary:async()=>{}};
  w.AudioContext=class {sampleRate=48000;createGain(){return {connect(){},gain:{value:1}};}};
  const load=vi.fn(async()=>1),unload=vi.fn();w.JSSynth={waitForReady:async()=>{},Synthesizer:class{init(){}setChannelType(){}createAudioNode(){return {connect(){}};}loadSFont=load;unloadSFont=unload;}};
  vi.spyOn(w.document.head,"appendChild").mockImplementation(node=>{queueMicrotask(()=>node.onload?.());return node;});
  const errors=vi.spyOn(w.console,"error").mockImplementation(()=>{});const total=8388640;let incomplete=false;
  const midi=new Midi();midi.addTrack().addNote({midi:60,time:0,duration:1,velocity:0.7});
  w.fetch=vi.fn(async(path,options)=>{
    if(path==="/api/soundfonts")return {json:async()=>({soundfonts:[{filename:"test.sf2",url:"/soundfonts/test.sf2",size:total}]})};
    if(path.startsWith("/api/midi/"))return {ok:true,arrayBuffer:async()=>midi.toArray().buffer};
    const range=options.headers.Range.match(/^bytes=(\d+)-(\d+)$/);const start=Number(range[1]),end=Math.min(Number(range[2]),total-1);
    return {ok:true,status:206,headers:{get:()=>`bytes ${start}-${end}/${total}`},arrayBuffer:async()=>new Uint8Array(end-start+1-(incomplete?1:0)).buffer};
  });
  try{
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-motion.js","piano-visualizer.js"])w.eval(source(file));
    await w.openPianoVisualizer("test.mid");
    expect(w.fetch).toHaveBeenCalledWith("/soundfonts/test.sf2",{headers:{Range:"bytes=0-8388607"}});
    expect(w.fetch).toHaveBeenCalledWith("/soundfonts/test.sf2",{headers:{Range:"bytes=8388608-8388639"}});
    expect(load.mock.calls[0][0].byteLength).toBe(total);expect(errors).not.toHaveBeenCalled();
    incomplete=true;w.setVisualizerActive(false);w.setVisualizerActive(true);await w.openPianoVisualizer("second.mid");
    expect(load).toHaveBeenCalledOnce();
    expect(unload).not.toHaveBeenCalled();
    expect(w.fetch.mock.calls.filter(([path])=>path==="/soundfonts/test.sf2")).toHaveLength(2);
    await w.refreshPianoSoundFonts("/soundfonts/test.sf2");
    await new Promise(resolve=>setTimeout(resolve,0));
    // Force a different selection so the already-loaded font is fetched again.
    w.document.getElementById("pv-soundfont-select").value="builtin";w.document.getElementById("pv-soundfont-select").dispatchEvent(new w.Event("change"));
    await new Promise(resolve=>setTimeout(resolve,0));
    await w.refreshPianoSoundFonts("/soundfonts/test.sf2");await new Promise(resolve=>setTimeout(resolve,0));
    expect(errors).toHaveBeenCalledWith("SoundFont load error:",expect.objectContaining({message:"Incomplete SoundFont byte range."}));
    expect(w.document.getElementById("pv-render-video").disabled).toBe(false);
  }finally{w.close();}
});

it.each(["MIDI","motion"])("ignores an old %s response after a newer song has loaded",async delayed=>{
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const dom=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});const w=dom.window;
  w.requestAnimationFrame=vi.fn(()=>1);w.cancelAnimationFrame=vi.fn();w.matchMedia=()=>({matches:false});
  w.HTMLCanvasElement.prototype.getContext=()=>({setTransform:()=>{}});Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle});w.Midi=Midi;
  w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});w.loadSheetsSettings=async()=>({});w.saveSheetsSettings=vi.fn();w.MidiDownloads={ensureLibrary:async()=>{}};
  w.AudioContext=class{constructor(){throw new Error("No audio device in this test");}};vi.spyOn(w.console,"error").mockImplementation(()=>{});
  const parsed=vi.spyOn(w.console,"log");let finishOld,startedOld;const started=new Promise(resolve=>{startedOld=resolve;});
  const midi=new Midi();midi.addTrack().addNote({midi:60,time:0,duration:1,velocity:0.7});
  const wasm=readFileSync("public/converter/piano-motion.wasm");
  w.fetch=async path=>{
    if(path==="/api/soundfonts")return {json:async()=>({soundfonts:[]})};
    const module=path.endsWith(".wasm");
    if(!finishOld&&(delayed==="motion"?module:path.includes("old.mid"))){
      startedOld();await new Promise(resolve=>{finishOld=resolve;});
    }
    return {ok:true,arrayBuffer:async()=>module?wasm:midi.toArray().buffer};
  };
  try{
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-motion.js"])w.eval(source(file));
    w.eval(source("piano-visualizer.js").replace(/\}\)\(\);\s*$/, "window.engine=()=>motion;})();"));
    const old=w.openPianoVisualizer("old.mid");await started;await w.openPianoVisualizer("new.mid");
    const current=w.engine();
    expect(current.sample).toBeTypeOf("function");
    finishOld();await old;
    expect(w.engine()).toBe(current);
    expect(parsed).toHaveBeenCalledOnce();expect(w.document.getElementById("pv-render-video").disabled).toBe(false);
    expect(w.document.getElementById("pv-title")).toBeNull();
  }finally{w.close();}
});
