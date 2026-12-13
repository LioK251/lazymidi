import {expect,it,vi} from "vitest";
import {readFileSync} from "node:fs";
import {webcrypto} from "node:crypto";
import {resolve} from "node:path";
import {JSDOM} from "jsdom";
import {Midi} from "@tonejs/midi";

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
