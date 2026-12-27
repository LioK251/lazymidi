import {expect,it,vi} from "vitest";
import {readFileSync} from "node:fs";
import {webcrypto} from "node:crypto";
import {resolve} from "node:path";
import {JSDOM} from "jsdom";
import {Midi} from "@tonejs/midi";

function handViewer(){
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const {window:w}=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});
  const midi=new Midi();
  for(const [channel,program,pitch] of [[0,0,48],[1,0,72],[2,40,69],[9,0,38]]){
    const track=midi.addTrack();
    track.channel=channel;track.instrument.number=program;
    track.addNote({midi:pitch,ticks:0,durationTicks:480,velocity:.7});
  }
  const bytes=midi.toArray().buffer;
  w.document.documentElement.classList.add("score-transport");
  w.document.querySelector(".pv-stage").getBoundingClientRect=()=>({width:640,height:360});
  w.requestAnimationFrame=vi.fn(()=>1);w.cancelAnimationFrame=vi.fn();w.matchMedia=()=>({matches:false});
  w.HTMLCanvasElement.prototype.getContext=()=>({setTransform(){}});
  Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle});
  w.Midi=Midi;w.MidiDownloads={ensureLibrary:async()=>{}};
  w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});w.loadSheetsSettings=async()=>({});
  w.fetch=async()=>({ok:true,json:async()=>({soundfonts:[]}),arrayBuffer:async()=>bytes});
  const live=[],offline=[];
  w.AudioContext=class {
    currentTime=0;sampleRate=48000;
    createGain(){return {connect(){},gain:{setValueAtTime(){},linearRampToValueAtTime(){},exponentialRampToValueAtTime(){},setTargetAtTime(){}}};}
    createOscillator(){
      const frequency={value:0};
      const notes=this instanceof w.OfflineAudioContext?offline:live;
      return {frequency,connect(){},stop(){},start(){notes.push(frequency.value);}};
    }
  };
  w.OfflineAudioContext=class extends w.AudioContext{async startRendering(){return {};}};
  const render=vi.fn(async()=>{});
  w.loadVideoExporter=async()=>({offlineVideoCodec:async()=>"avc",renderOfflineVideo:render});
  for(const file of ["piano-styles.js","piano-enhancements.js","piano-visualizer.js"])w.eval(source(file));
  const field=id=>w.document.getElementById("pv-"+id);
  const click=id=>field(id).click();
  const map=(revision=0,overrides={})=>({hash:"source",revision,overrides,notes:[
    ["8:2",1,72,0,480,overrides["8:2"]??"right"],
    ["7:11",0,48,0,480,overrides["7:11"]??"left"]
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

it("matches hand IDs by channel, pitch and exact note boundaries, skipping non-piano collisions",()=>{
  const {w}=handViewer();
  try{
    const note={channel:1,midi:60,ticks:240,durationTicks:480,piano:true};
    const notes=[{...note,id:"strings",piano:false},{...note,id:"short",durationTicks:240},
      {...note,id:"other",channel:0},{...note,id:"first"},{...note,id:"second"},{...note,id:"extra"}];
    const {hands,sources}=w.PianoEnhancements.matchHands(notes,[
      ["7:3",1,60,240,720,"left"],["9:1",1,60,240,720,"right"],["7:4",1,60,240,480,"right"]
    ]);
    expect(hands).toEqual({short:"right",first:"left",second:"right"});
    expect(sources).toEqual({short:"7:4",first:"7:3",second:"9:1"});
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
    expect(w.pianoHands).toHaveBeenCalledWith("song.mid",{hash,revision:0,overrides:{"7:11":"right"}});
    click("edit-hands");
    const select=field("note-select");
    expect(select.options.length).toBe(2);
    expect(select.options[0].text).toContain("48 · right");
    select.selectedIndex=1;select.dispatchEvent(new w.Event("change"));
    click("assign-left");
    await vi.waitFor(()=>expect(select.options[1].text).toContain("72 · left"));
    expect(w.pianoHands).toHaveBeenLastCalledWith("song.mid",{hash,revision:1,overrides:{"7:11":"right","8:2":"left"}});
    await w.openPianoVisualizer("renamed.mid");
    expect(select.options[1].text).toContain("72 · left");
    click("assign-auto");
    await vi.waitFor(()=>expect(select.options[0].text).toContain("48 · left"));
    expect(saved.overrides).toEqual({"8:2":"left"});
    click("reset-hands");
    await vi.waitFor(()=>expect(select.options[1].text).toContain("72 · right"));
    await w.openPianoVisualizer("song.mid");
    expect(saved.overrides).toEqual({});
    expect(select.options[0].text).toContain("48 · left");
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
    finish(map(3,{"7:11":"right"}));
    await vi.waitFor(()=>expect(field("assign-right").disabled).toBe(false));
    expect(field("note-select").options[0].text).toContain("48 · left");
    w.pianoHands.mockRejectedValueOnce(new Error("Disk full"));
    click("assign-right");
    await vi.waitFor(()=>expect(field("tools-status").textContent).toContain("Disk full"));
    expect(w.pianoHands).toHaveBeenLastCalledWith("song.mid",{hash:"source",revision:4,overrides:{"7:11":"right"}});
    expect(field("note-select").options[0].text).toContain("48 · left");
  }finally{w.close();}
});

it("keeps non-piano parts audible when both hands are muted in live playback and offline export",async()=>{
  const {w,click,map,live,offline,render}=handViewer();
  try{
    await w.openPianoVisualizer("song.mid",undefined,map());
    click("toggle-left");click("toggle-right");click("play");
    expect(live).toEqual([440]);
    click("stop");click("render-video");
    await vi.waitFor(()=>expect(render).toHaveBeenCalledOnce());
    expect(offline).toEqual([440]);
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
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-visualizer.js"])w.eval(source(file));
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
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-visualizer.js"])w.eval(readFileSync(resolve("public/converter",file),"utf8"));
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
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-visualizer.js"])w.eval(source(file));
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
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-visualizer.js"])w.eval(source(file));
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

it("ignores an old MIDI response after a newer song has loaded",async()=>{
  const source=name=>readFileSync(resolve("public/converter",name),"utf8");
  const dom=new JSDOM(source("visualizer.html"),{url:"http://localhost",runScripts:"outside-only"});const w=dom.window;
  w.requestAnimationFrame=vi.fn(()=>1);w.cancelAnimationFrame=vi.fn();w.matchMedia=()=>({matches:false});
  w.HTMLCanvasElement.prototype.getContext=()=>({setTransform:()=>{}});Object.defineProperty(w.crypto,"subtle",{value:webcrypto.subtle});w.Midi=Midi;
  w.loadSheetsSettingsSync=()=>({visualizer_style:"classic"});w.loadSheetsSettings=async()=>({});w.saveSheetsSettings=vi.fn();w.MidiDownloads={ensureLibrary:async()=>{}};
  w.AudioContext=class{constructor(){throw new Error("No audio device in this test");}};vi.spyOn(w.console,"error").mockImplementation(()=>{});
  const parsed=vi.spyOn(w.console,"log");let finishOld,startedOld;const started=new Promise(resolve=>{startedOld=resolve;});
  const midi=new Midi();midi.addTrack().addNote({midi:60,time:0,duration:1,velocity:0.7});
  w.fetch=async path=>{if(path==="/api/soundfonts")return {json:async()=>({soundfonts:[]})};if(path.includes("old.mid")){startedOld();return new Promise(resolve=>{finishOld=resolve;});}return {ok:true,arrayBuffer:async()=>midi.toArray().buffer};};
  try{
    for(const file of ["piano-styles.js","piano-enhancements.js","piano-visualizer.js"])w.eval(source(file));
    const old=w.openPianoVisualizer("old.mid");await started;await w.openPianoVisualizer("new.mid");
    finishOld({ok:true,arrayBuffer:async()=>midi.toArray().buffer});await old;
    expect(parsed).toHaveBeenCalledOnce();expect(w.document.getElementById("pv-render-video").disabled).toBe(false);
    expect(w.document.getElementById("pv-title")).toBeNull();
  }finally{w.close();}
});
