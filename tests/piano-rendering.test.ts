// @vitest-environment node
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";
import {JSDOM} from "jsdom";
import {expect,it,vi} from "vitest";

const motionModule = new WebAssembly.Module(new Uint8Array(readFileSync("public/converter/piano-motion.wasm")));

function player(score=false){
  const dom=new JSDOM(readFileSync("public/converter/visualizer.html","utf8"),{url:"http://localhost/converter/visualizer.html",pretendToBeVisual:true});
  const document=dom.window.document;
  if(score)document.documentElement.classList.add("score-transport");
  document.getElementById("piano-visualizer-modal")!.classList.remove("hidden");
  const stack:number[]=[];
  const ctx:any=new Proxy({globalAlpha:1,save(){stack.push(this.globalAlpha);},restore(){this.globalAlpha=stack.pop()??1;},createLinearGradient:()=>({addColorStop(){}}),createRadialGradient:()=>({addColorStop(){}})}, {get(target:any,key){return key in target?target[key]:(target[key]=vi.fn());}});
  ctx.createImageData=vi.fn((w:number,h:number)=>({data:new Uint8ClampedArray(w*h*4)}));
  ctx.createPattern=vi.fn(()=>({}));
  ctx.canvas=document.getElementById("pv-canvas");
  dom.window.HTMLCanvasElement.prototype.getContext=()=>ctx;
  document.querySelector(".pv-stage")!.getBoundingClientRect=()=>({width:1040,height:500} as DOMRect);
  let clock=1000;
  const settings:any={visualizer_style:"sketch",visualizer_particles:false,visualizer_scenes:{lumen:{animated_hands:false,camera_motion:false}}};
  const reduced={matches:false};
  const images:any[]=[];
  class Image {tagName="IMG";naturalWidth=100;naturalHeight=100;src="";crossOrigin="";onerror=()=>{};onload=()=>{};constructor(){images.push(this);}}
  const window:any={devicePixelRatio:1,matchMedia:()=>reduced,addEventListener:dom.window.addEventListener.bind(dom.window),resolveVisualizerBackground:(path:string)=>path?.startsWith("/visualizer-backgrounds/")?"http://converter.localhost"+path:null};
  const context={window,document,Image,Path2D:class {moveTo(){} lineTo(){} addPath(){} bezierCurveTo(){} quadraticCurveTo(){} closePath(){}},Option:dom.window.Option,console,parent:{postMessage:vi.fn()},location:{origin:"http://localhost"},performance:{now:()=>clock},requestAnimationFrame:vi.fn((_:FrameRequestCallback)=>1),cancelAnimationFrame:vi.fn(),loadSheetsSettingsSync:()=>settings,loadSheetsSettings:async()=>settings,saveSheetsSettings:vi.fn(),setTimeout,clearTimeout,setInterval,clearInterval};
  for(const file of ["piano-enhancements.js","piano-styles.js","piano-motion.js"])runInNewContext(readFileSync("public/converter/"+file,"utf8"),context);
  window.testMotion=new WebAssembly.Instance(motionModule).exports;
  const artwork=window.PianoStyles;artwork.paper=vi.fn();
  const note=vi.spyOn(artwork,"note");const key=vi.spyOn(artwork,"keyboardDetail");
  // Exercise the actual render loop with a controlled clock and MIDI window, without starting audio.
  const source=readFileSync("public/converter/piano-visualizer.js","utf8").replace(/\}\)\(\);\s*$/,`window.testPlayer={applyHands,resizeCanvas,frameClock(stamp,audio){audioCtx={currentTime:audio,state:"running"};return playbackFrameTime(stamp);},status:toolStatus,render:renderFrame,stop:stopPlayback,setup(notes,time,paused=false){motion=window.testMotion;motionPlanned=false;allNotes=notes;sourceNotes=Object.fromEntries(notes.map(n=>[n.id,n.id]));maxNoteDuration=10;totalDuration=30;handEstimates=Object.fromEntries(notes.map(n=>[n.id,n.hand]));pauseOffset=time;isPlaying=true;isPaused=paused;startTimeFallback=performance.now()/1000-time;},layout:()=>pianoKeyLayout};})();`);
  runInNewContext(source,context);
  function tick(){
    const raf=context.requestAnimationFrame;
    const [next]=raf.mock.lastCall!;
    raf.mockClear();
    clock+=150;
    next(clock);
  }
  return {raf:context.requestAnimationFrame,tick,dom,document,ctx,settings,artwork,note,window,status:window.testPlayer.status,key,reduced,images,render:window.testPlayer.render,setup:window.testPlayer.setup,stop:window.testPlayer.stop,layout:window.testPlayer.layout,advance:()=>{clock+=150;},close:()=>{window.testPlayer.status('');dom.window.close();}};
}
const notes=[{id:"l",midi:48,start:0,end:2,releaseEnd:5,velocity:0.8,track:0,piano:true,hand:"left"},{id:"r",midi:61,start:0,end:2,releaseEnd:5,velocity:0.8,track:1,piano:true,hand:"right"}];

it.each([1,2])("scales only the preview bitmap and keeps note coordinates fixed at DPR %i",dpr=>{
  const p=player();try{
    p.window.devicePixelRatio=dpr;
    const canvas=p.ctx.canvas;
    const bitmap=()=>[canvas.width,canvas.height];
    p.setup(notes,1,true);p.render();
    expect(bitmap()).toEqual([1040*dpr,500*dpr]);
    const layout=p.layout(),first=p.note.mock.calls[0].slice(2,6);
    p.settings.visualizer_performance_mode=true;
    p.note.mockClear();p.render();
    expect(bitmap()).toEqual([780*dpr,375*dpr]);
    expect(p.ctx.setTransform).toHaveBeenLastCalledWith(.75*dpr,0,0,.75*dpr,0,0);
    expect(p.layout()).toEqual(layout);
    expect(p.note.mock.calls[0].slice(2,6)).toEqual(first);
    p.window.testPlayer.resizeCanvas({width:900,height:1600,bitmapWidth:2160,bitmapHeight:3840});
    p.render({style:"lumen",settings:p.settings,time:1});
    expect(bitmap()).toEqual([2160,3840]);
    p.render();expect(bitmap()).toEqual([780*dpr,375*dpr]);
    p.settings.visualizer_performance_mode=false;p.render();
    expect(bitmap()).toEqual([1040*dpr,500*dpr]);
  }finally{p.close();}
});

it("sleeps on a still preview and wakes for scrubbing, appearance and playback",()=>{
  const p=player();try{
    const change=(detail:string)=>p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail}));
    p.setup(notes,1,true);change("lumen");
    p.window.setVisualizerActive(true);
    p.tick();expect(p.raf).not.toHaveBeenCalled();
    p.note.mockClear();
    const slider=p.document.getElementById("pv-seek") as HTMLInputElement;
    for(const time of [1.1,1.2,1.3]){
      slider.value=String(time);slider.dispatchEvent(new p.dom.window.Event("input"));
    }
    expect(p.raf).toHaveBeenCalledOnce();p.tick();
    expect(p.note).toHaveBeenCalled();expect(p.raf).not.toHaveBeenCalled();
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    Object.assign(p.settings.visualizer_scenes.lumen,{animated_hands:true});
    change("lumen");expect(draw.mock.lastCall?.[6]).toBe(true);
    p.settings.visualizer_scenes.lumen.show_clothing=false;
    change("lumen");expect(draw.mock.lastCall?.[6]).toBe(false);
    expect(p.raf).not.toHaveBeenCalled();
    p.setup(notes,1,false);p.render();p.tick();expect(p.raf).toHaveBeenCalledOnce();
    p.setup(notes,1,true);p.tick();expect(p.raf).not.toHaveBeenCalled();
    p.stop();change("sketch");expect(p.raf).toHaveBeenCalledOnce();
    p.reduced.matches=true;p.tick();expect(p.raf).not.toHaveBeenCalled();
  }finally{p.close();}
});

it("refreshes a moving background while paused and stops for reduced motion or a still image",()=>{
  const p=player();try{
    p.setup(notes,1,true);
    const scene=p.settings.visualizer_scenes.lumen;
    const change=()=>p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    const url="/visualizer-backgrounds/"+"d".repeat(32);
    Object.assign(scene,{mode:"image",media_type:"image",media_url:url+".gif"});
    change();expect(p.raf).toHaveBeenCalledOnce();
    p.reduced.matches=true;p.tick();expect(p.raf).not.toHaveBeenCalled();
    p.reduced.matches=false;scene.media_url=url+".png";change();
    expect(p.raf).not.toHaveBeenCalled();
    const video=p.dom.window.HTMLVideoElement.prototype;
    Object.defineProperties(video,{videoWidth:{value:1280},videoHeight:{value:720}});
    video.play=vi.fn(async()=>{});video.pause=vi.fn();video.load=vi.fn();
    Object.assign(scene,{mode:"video",media_type:"video",media_url:url+".mp4"});
    change();expect(p.raf).toHaveBeenCalledOnce();
    scene.mode="theme";p.tick();expect(p.raf).not.toHaveBeenCalled();
  }finally{p.close();}
});

it("runs the score transport clock without drawing the falling-note canvas",()=>{
  const p=player(true);try{
    p.window.onPianoPlayback=vi.fn();p.setup(notes,1.25);p.render();
    expect(p.window.onPianoPlayback).toHaveBeenLastCalledWith({time:1.25,duration:30,playing:true});
    expect(p.note).not.toHaveBeenCalled();expect(p.ctx.fillRect).not.toHaveBeenCalled();
    p.stop();expect(p.window.onPianoPlayback).toHaveBeenLastCalledWith({time:0,duration:30,playing:false});
  }finally{p.close();}
});

it("keeps live motion even across audio blocks and resets on a seek or pause",()=>{
  const p=player();try{
    p.setup(notes,1);
    const clock=p.window.testPlayer.frameClock;
    let previous=clock(0,1);
    for(let frame=1;frame<=60;frame++){
      const audio=1+Math.round(frame*100/60)/100;
      const time=clock(frame*1000/60,audio);
      expect(Math.abs(time-previous-1/60)).toBeLessThan(0.001);
      expect(Math.abs(time-audio)).toBeLessThan(0.006);
      previous=time;
    }
    expect(clock(1016,8.5)).toBe(8.5);
    p.setup(notes,3.5,true);
    expect(clock(1033,8.51)).toBe(3.5);
  }finally{p.close();}
});

it("keeps the playback slider precise between tenths of a second",()=>{
  const p=player();try{
    p.setup(notes,1.0123);p.render();
    const slider=p.document.getElementById("pv-seek") as HTMLInputElement;
    expect(slider.validity.stepMismatch).toBe(false);
    expect(Number(slider.value)).toBeCloseTo(1.0123,4);
  }finally{p.close();}
});
it.each([false,true])("coalesces scrub redraws and keeps the latest thumb position (paused=%s)",paused=>{
  const p=player();try{
    p.setup(notes,1,paused);p.render();p.note.mockClear();
    const slider=p.document.getElementById("pv-seek") as HTMLInputElement;
    for(let n=0;n<20;n++){
      slider.value=String(2+n*.0234);slider.dispatchEvent(new p.dom.window.Event("input"));
    }
    expect(p.note.mock.calls.length).toBeLessThanOrEqual(notes.length);
    const target=Number(slider.value);p.render();
    expect(Number(slider.value)).toBe(target);
    expect(parseFloat(slider.style.getPropertyValue("--seek-pct"))).toBeCloseTo(target/30*100,5);
    if(paused){slider.dispatchEvent(new p.dom.window.Event("change"));p.advance();p.render();expect(Number(slider.value)).toBe(target);}
  }finally{p.close();}
});

it.each(["hands","tracks"])("darkens black falling notes without altering the selected %s color",mode=>{
  const p=player();try{
    p.settings.hand_color_mode=mode;
    p.settings.hand_left_color="#38bdf8";
    p.setup([{...notes[0],midi:60},{...notes[0],id:"black",midi:61}],1);p.render();
    const white=p.note.mock.calls[0][6],black=p.note.mock.calls[1][6];
    expect(black).toEqual(white.map((v:number)=>Math.round(v*0.8)));
    expect(mode==="hands"?p.settings.hand_left_color:p.artwork.styles.sketch.colors[0]).toEqual(mode==="hands"?"#38bdf8":[51,81,117]);
  }finally{p.close();}
});

it("animates held drawn keys on the note clock, freezes on pause, and respects reduced motion",()=>{
  const p=player();try{
    p.setup(notes,1);p.render();
    const held=()=>p.key.mock.calls.find(c=>c[8]===48)!;
    const before=held()[7].time;p.key.mockClear();p.advance();p.render();
    expect(held()[7].time).toBeGreaterThan(before);
    p.setup(notes,1,true);p.key.mockClear();p.render();const paused=held()[7].time;
    p.key.mockClear();p.advance();p.render();expect(held()[7].time).toBe(paused);
    p.reduced.matches=true;p.key.mockClear();p.render();expect(held()[7]).toBeNull();
    expect(p.artwork.effectiveKeyboard("theme","sketch")).toBe("sketch");
    expect(p.artwork.keyColor([100,150,200],true)).toEqual([80,120,160]);
    p.reduced.matches=false;p.settings.visualizer_style='classic';p.settings.visualizer_scenes.classic={keyboard:'sketch'};
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent('piano-style-change',{detail:'classic'}));
    p.setup(notes,1);p.key.mockClear();p.advance();p.render();expect(held()[7].time).toBeGreaterThan(0);
  }finally{p.close();}
});
it("ghosts muted notes while retaining enabled-hand key ownership",()=>{
  const p=player();try{
    const alpha:number[]=[];const original=p.artwork.note;
    p.artwork.note=(...args:unknown[])=>{alpha.push(p.ctx.globalAlpha);return original(...args);};
    p.setup(notes,1);p.render();
    p.document.getElementById("pv-toggle-left")!.click();
    alpha.length=0;p.render();
    expect(alpha).toEqual([0.2,1]);
    const colors:string[]=[];const fill=p.ctx.fillRect;
    p.ctx.fillRect=(...args:unknown[])=>{colors.push(p.ctx.fillStyle);return fill(...args);};
    p.setup([{...notes[0],velocity:1},{...notes[1],midi:48,velocity:0.4}],1);p.render();
    expect(colors).toContain('rgba(244,114,182,0.63)');
  }finally{p.close();}
});

it("keeps video backgrounds still with reduced motion and reports rejected playback once",async()=>{
  const p=player();try{
    const play=vi.fn(async()=>{throw new Error('Playback denied');});
    p.dom.window.HTMLMediaElement.prototype.play=play;
    p.dom.window.HTMLMediaElement.prototype.pause=vi.fn();
    p.settings.visualizer_scenes.sketch={mode:'video',media_type:'video',media_url:'/visualizer-backgrounds/'+'a'.repeat(32)+'.mp4'};
    p.reduced.matches=true;p.render();expect(play).not.toHaveBeenCalled();
    p.reduced.matches=false;p.render();await Promise.resolve();await Promise.resolve();
    expect(p.document.getElementById('pv-tools-status')!.textContent).toContain('Could not play video background');
    p.render();expect(play).toHaveBeenCalledOnce();
  }finally{p.close();}
});
it("loads backgrounds through scoped native URLs and reports failures without hiding the piano",()=>{
  const p=player();try{
    p.settings.visualizer_scenes.sketch={mode:"image",media_type:"image",media_url:"/visualizer-backgrounds/"+"a".repeat(32)+".png"};
    p.render();expect(p.images[0].src).toContain("http://converter.localhost/visualizer-backgrounds/");expect(p.images[0].crossOrigin).toBe("anonymous");
    expect(p.ctx.drawImage).toHaveBeenCalled();
    p.images[0].naturalWidth=0;p.images[0].onerror();expect(p.document.getElementById("pv-tools-status")!.textContent).toContain("Could not load background");
    expect(p.key).toHaveBeenCalled();
  }finally{p.close();}
});
it('expires player notices without clearing a replacement or re-emitting failed media each frame',()=>{
  vi.useFakeTimers();const p=player();try{
    p.settings.visualizer_scenes.sketch={mode:'image',media_type:'image',media_url:'/visualizer-backgrounds/'+'a'.repeat(32)+'.png'};
    p.render();p.images[0].naturalWidth=0;p.images[0].onerror();
    vi.advanceTimersByTime(9000);p.render();expect(p.document.getElementById('pv-tools-status')!.textContent).toContain('Could not load background');
    vi.advanceTimersByTime(1000);p.render();expect(p.document.getElementById('pv-tools-status')!.textContent).toBe('');
    p.status('first');vi.advanceTimersByTime(9000);p.status('new');vi.advanceTimersByTime(1000);
    expect(p.document.getElementById('pv-tools-status')!.textContent).toBe('new');
    p.settings.visualizer_scenes.sketch={mode:'theme'};p.render();
    expect(p.document.getElementById('pv-tools-status')!.textContent).toBe('new');
    p.status('Rendering in real time.',true);vi.advanceTimersByTime(20000);
    expect(p.document.getElementById('pv-tools-status')!.textContent).toBe('Rendering in real time.');
  }finally{p.close();vi.useRealTimers();}
});
it.each(["symphony","supernova","resonance"])("samples %s strikes, key depth and pedal light from song time",style=>{
  const p=player();try{
    const light=vi.spyOn(p.artwork,"keyLight"),strike=vi.spyOn(p.artwork,"strike");
    p.settings.visualizer_style=style;
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:style}));
    p.settings.visualizer_particles=true;
    p.setup(notes,0.125,true);
    p.render();
    const key=light.mock.calls[0].slice(1),hit=strike.mock.calls[0].slice(1);
    expect(hit[6]).toBe(0.125);
    expect(hit.at(-1)).toBe(true);
    p.advance();p.render();
    expect(light.mock.calls[2].slice(1)).toEqual(key);
    p.note.mockClear();light.mockClear();strike.mockClear();
    p.render({time:2.5,settings:p.settings,style});
    expect(p.note).not.toHaveBeenCalled();
    expect(light.mock.calls[0][6].alpha).toBeGreaterThan(0);
    expect(light.mock.calls[0][6].depth).toBe(0);
    expect(strike).not.toHaveBeenCalled();
    p.render({time:0.125,settings:p.settings,style});
    expect(light.mock.calls[2].slice(1)).toEqual(key);
    expect(strike.mock.calls[0].slice(1)).toEqual(hit);
    p.settings.visualizer_particles=false;
    p.render();
    expect(strike.mock.calls.at(-1)?.at(-1)).toBe(false);
    p.reduced.matches=true;strike.mockClear();light.mockClear();p.render();
    expect(strike).not.toHaveBeenCalled();
    expect(light.mock.calls[0][6].depth).toBe(0);
    expect(light.mock.calls[0][6].alpha).toBe(1);
  }finally{p.close();}
});

it("keeps Classic geometry in Resonance and scales sparks with velocity",()=>{
  const p=player();try{
    const {classic,resonance}=p.artwork.styles;
    expect(p.artwork.normalize("neon")).toBe("resonance");
    expect(p.artwork.styles.neon).toBeUndefined();
    expect(resonance.white).toEqual(classic.white);
    expect(resonance.black).toEqual(classic.black);
    p.setup(notes,0.12);p.render();
    p.ctx.roundRect.mockClear();
    p.render({time:0.12,settings:p.settings,style:"classic"});
    const bars=p.ctx.roundRect.mock.calls.slice();
    p.ctx.roundRect.mockClear();
    p.render({time:0.12,settings:p.settings,style:"resonance"});
    expect(p.ctx.roundRect.mock.calls).toEqual(bars);
    const sparks=(velocity:number,enabled=true)=>{
      p.ctx.ellipse.mockClear();
      p.artwork.strike(p.ctx,"resonance",40,310,20,[25,140,210],velocity,0.16,72,1,enabled);
      return p.ctx.ellipse.mock.calls.length;
    };
    expect(sparks(1)).toBeGreaterThan(sparks(0.2));
    expect(sparks(1,false)).toBe(0);
  }finally{p.close();}
});

it("uses the selected hand tint for the glass body and its lower edge",()=>{
  const p=player();try{
    p.settings.hand_left_color="#fa6012";
    p.setup(notes,0.2);p.render();p.note.mockClear();
    p.render({time:0.2,settings:p.settings,style:"resonance"});
    const color=p.note.mock.calls[0][6];
    expect(color).toEqual([250,96,18]);
    const stops=vi.fn();
    p.ctx.createLinearGradient=vi.fn(()=>({addColorStop:stops}));
    p.artwork.note(p.ctx,"resonance",10,40,15,12,color,0.7,false);
    expect(stops).toHaveBeenCalledWith(0.63,"rgba(250,96,18,0.32)");
    expect(stops).toHaveBeenLastCalledWith(1,"rgba(250,96,18,0.8)");
  }finally{p.close();}
});

it("groups chords once, draws the score behind any style, and lets Symphony opt out",()=>{
  const p=player();try{
    const staff=vi.spyOn(p.artwork,"staff"),layout=vi.spyOn(p.artwork,"arrangeStaff");
    p.setup([...notes,{...notes[0],id:"third",midi:52}],0.2);p.render();
    const frame={time:0.2,settings:p.settings,style:"classic"};
    p.render(frame);expect(staff).not.toHaveBeenCalled();
    p.settings.visualizer_scenes.classic={sheet:true,mode:"solid",color:"#010203"};
    p.render(frame);p.render({...frame,time:0.4});
    expect(layout).toHaveBeenCalledTimes(1);
    expect(staff.mock.lastCall![4][1][0].heads).toHaveLength(2);
    expect(staff.mock.lastCall![7]).toBe(true);
    expect(staff.mock.lastCall![8]).toBe("classic");
    p.settings.visualizer_scenes.classic={sheet:true,sheet_style:"sketch",sheet_hit_color:"#38bdf8",mode:"solid",color:"#010203"};
    p.ctx.fillText.mockClear();
    p.render(frame);
    expect(staff.mock.lastCall![8]).toBe("sketch");
    expect(staff.mock.lastCall![10]).toBe("#38bdf8");
    expect(p.ctx.fillText.mock.calls.some(([text])=>["𝄞","𝄢","𝄽","♯"].includes(String(text)))).toBe(false);
    staff.mockClear();p.render({...frame,style:"symphony"});
    expect(staff.mock.lastCall![7]).toBe(false);
    p.settings.visualizer_scenes.symphony={sheet:false};
    staff.mockClear();p.render({...frame,style:"symphony"});expect(staff).not.toHaveBeenCalled();
  }finally{p.close();}
});

it("switches cached backgrounds and score contrast without changing Sketchbook keys or notes",()=>{
  const p=player();try{
    const backdrop=vi.spyOn(p.artwork,"backdrop"),staff=vi.spyOn(p.artwork,"staff");
    const eclipse=vi.spyOn(p.artwork,"eclipse"),manuscript=vi.spyOn(p.artwork,"manuscript");
    const scene=p.settings.visualizer_scenes.sketch={mode:"supernova",sheet:true};
    p.setup(notes,0.2);p.render();p.advance();p.render();
    expect(backdrop).toHaveBeenCalledOnce();
    expect(eclipse).toHaveBeenCalledTimes(2);
    expect(eclipse.mock.lastCall![4]).toBeGreaterThan(0);
    expect(staff.mock.lastCall![7]).toBe(true);
    scene.mode="symphony";p.render();
    expect(backdrop.mock.calls.map(c=>c[0])).toEqual(["supernova","symphony"]);
    expect(eclipse).toHaveBeenCalledTimes(2);
    expect(manuscript).toHaveBeenCalledOnce();
    expect(staff.mock.lastCall![7]).toBe(false);
    expect(p.note.mock.lastCall![1]).toBe("sketch");
    expect(p.key.mock.lastCall![1]).toBe("sketch");
  }finally{p.close();}
});

it("exports rising Lumen over Sketchbook and falls back to Lumen for unknown backgrounds",()=>{
  const p=player();try{
    p.setup(notes,0.25);p.render();p.artwork.paper.mockClear();
    const sky=vi.spyOn(p.artwork,"lumenSky"),key=vi.spyOn(p.artwork,"lumenKey");
    const scene=p.settings.visualizer_scenes.lumen={...p.settings.visualizer_scenes.lumen,mode:"sketch",direction:"rising"};
    const frame={style:"lumen",settings:p.settings,time:0.25};
    p.render(frame);
    expect(p.artwork.paper).toHaveBeenCalledOnce();
    expect(sky).not.toHaveBeenCalled();
    expect(key).toHaveBeenCalledTimes(88);
    expect(p.note.mock.lastCall![1]).toBe("lumen");
    expect(p.note.mock.lastCall![10].rising).toBe(true);
    expect(p.note.mock.lastCall![11]).toBe(true);
    scene.mode="constructor";p.render(frame);
    expect(sky).toHaveBeenCalledOnce();
    expect(p.note.mock.lastCall![11]).toBeFalsy();
    expect(p.artwork.paper).toHaveBeenCalledOnce();
  }finally{p.close();}
});

it("raises the Resonance ribbons over the struck key even with particles disabled",()=>{
  const p=player();try{
    const ribbon=(velocity:number)=>{
      p.ctx.lineTo.mockClear();
      const strike={kl:{x:490,width:20},age:0.18,note:{velocity}};
      p.artwork.atmosphere(p.ctx,1000,400,1,0.3,0.1,false,[strike],p.artwork.styles.resonance.colors);
      const yAt=(x:number)=>p.ctx.lineTo.mock.calls.find(([u]:number[])=>u===x)[1];
      return {center:yAt(500),edge:yAt(0)};
    };
    const soft=ribbon(0.2),loud=ribbon(0.95);
    expect(soft.center-loud.center).toBeGreaterThan(50);
    expect(soft.edge-loud.edge).toBeLessThan(soft.center-loud.center);
  }finally{p.close();}
});

it("blends the selected hand colors across Resonance ribbons above a warm backdrop",()=>{
  const p=player();try{
    p.settings.hand_left_color="#75db85";
    p.settings.hand_right_color="#ffc45a";
    p.setup(notes,0.2);p.render();
    const tint=vi.fn(),warmth=vi.fn();
    p.ctx.createLinearGradient=()=>({addColorStop:tint});
    p.ctx.createRadialGradient=()=>({addColorStop:warmth});
    p.render({time:0.2,settings:p.settings,style:"resonance"});
    expect(tint).toHaveBeenCalledWith(0,"rgba(117,219,133,1)");
    expect(tint).toHaveBeenCalledWith(1,"rgba(255,196,90,1)");
    expect(warmth).toHaveBeenCalledWith(0,expect.stringMatching(/^rgba\(255,152,91,0\./));
  }finally{p.close();}
});

it("smooths Resonance light by velocity and honors reduced motion and custom scenes",()=>{
  const p=player();try{
    const atmosphere=vi.spyOn(p.artwork,"atmosphere");
    const frame={time:0.21,settings:p.settings,style:"resonance"};
    p.setup(notes,frame.time);p.render();
    const energyAt=(time:number)=>{
      p.render({...frame,time});
      return atmosphere.mock.lastCall![4] as number;
    };
    const peak=energyAt(frame.time);
    expect(atmosphere.mock.lastCall!.slice(3,7)).toEqual([frame.time,peak,expect.any(Number),false]);
    expect(energyAt(0)).toBe(0);
    expect(energyAt(0.03)).toBeLessThan(peak);
    expect(energyAt(2.2)).toBeLessThan(peak);
    expect(energyAt(2.2)).toBeGreaterThan(energyAt(3));
    p.advance();expect(energyAt(frame.time)).toBe(peak);
    p.setup(notes.map(note=>({...note,velocity:0.2})),frame.time);
    expect(energyAt(frame.time)).toBeLessThan(peak/4);
    p.reduced.matches=true;p.render(frame);
    expect(atmosphere.mock.lastCall!.slice(3,6)).toEqual([0,0,0]);
    p.settings.visualizer_scenes.resonance={mode:"solid"};
    atmosphere.mockClear();p.render(frame);
    expect(atmosphere).not.toHaveBeenCalled();
  }finally{p.close();}
});

it("lets audible chords swell the corona, excludes muted bass, and respects a custom background",()=>{
  const p=player();try{
    const eclipse=vi.spyOn(p.artwork,"eclipse").mockImplementation(()=>{});
    const frame={time:0.18,settings:p.settings,style:"supernova"};
    p.setup(notes,frame.time);p.render();p.render(frame);
    const chord=eclipse.mock.lastCall!;
    expect(chord[5]).toBeGreaterThan(0);
    expect(chord[6].strength).toBeGreaterThan(0);
    p.document.getElementById("pv-toggle-left")!.click();
    p.render(frame);
    expect(eclipse.mock.lastCall![4]).toBeLessThan(chord[4]);
    expect(eclipse.mock.lastCall![6]).toBeNull();
    p.document.getElementById("pv-toggle-right")!.click();
    p.render(frame);
    expect(eclipse.mock.lastCall!.slice(4)).toEqual([0,0,null]);
    p.settings.visualizer_scenes.supernova={mode:"solid",keyboard:"ivory"};
    eclipse.mockClear();p.key.mockClear();p.render(frame);
    expect(eclipse).not.toHaveBeenCalled();
    expect(p.key.mock.calls[0][1]).toBe("ivory");
  }finally{p.close();}
});

it("grows Lumen bars from the strike, then detaches them at key-up while pedal light fades",()=>{
  const p=player();try{
    p.settings.visualizer_scenes.lumen.direction="rising";
    const key=vi.spyOn(p.artwork,"lumenKey"),lights=vi.spyOn(p.artwork,"lumenLights");
    const strike=vi.spyOn(p.artwork,"strike"),manuscript=vi.spyOn(p.artwork,"manuscript");
    const phrase=notes.map(n=>({...n,start:1,end:1.5}));
    const sample=(time:number)=>{
      p.note.mockClear();key.mockClear();
      p.render({style:"lumen",settings:p.settings,time});
      return key.mock.calls.find(c=>c[9]===48)!;
    };
    p.setup(phrase,1.25,true);
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    const paused=lights.mock.lastCall![4];
    p.advance();p.render();
    expect(lights.mock.lastCall![4]).toEqual(paused);
    sample(0.99);expect(p.note).not.toHaveBeenCalled();
    sample(1);expect(p.note.mock.calls[0][5]).toBe(3);
    const held=sample(1.25);
    expect(lights.mock.lastCall![4]).toEqual(paused);
    expect(held.slice(2,6)).toEqual([414,20,86,false]);
    expect(held[6]).toBeGreaterThan(0.95);
    expect(held[7]).toMatchObject({down:true,alpha:1,velocity:0.8,release:0});
    const black=key.mock.calls.find(c=>c[9]===61)!;
    expect(black[4]).toBeCloseTo(86*0.67);
    expect(black[5]).toBe(true);
    const bar=p.note.mock.calls[1];
    expect(bar[2]+bar[4]/2).toBeCloseTo(black[1]+black[3]/2);
    expect(bar[3]+bar[5]).toBe(414);
    expect(bar[5]).toBe(50);
    expect(bar[10]).toEqual({time:1.25,playheadY:414,rising:true,midi:61});
    const lifted=sample(1.75);
    expect(lifted[6]).toBe(0);
    expect(lifted[7]).toMatchObject({down:false,release:0.25});
    expect(lifted[7].alpha).toBeCloseTo(Math.exp(-0.5));
    expect(p.note.mock.calls[0][3]).toBe(264);
    expect(p.note.mock.calls[0][5]).toBe(100);
    sample(3.6);expect(p.note).not.toHaveBeenCalled();
    expect(strike).not.toHaveBeenCalled();expect(manuscript).not.toHaveBeenCalled();
    expect(p.ctx.createPattern).toHaveBeenCalledTimes(1);
    p.settings.hand_left_color="#1256ab";
    expect(sample(1.25)[7].col).toEqual([18,86,171]);
    expect(p.note.mock.calls[0][6]).toEqual([18,86,171]);
    p.settings.hand_color_mode="tracks";
    expect(sample(1.25)[7].col).toEqual(p.artwork.styles.classic.colors[0]);
    expect(p.note.mock.calls[0][6]).toEqual(p.artwork.styles.classic.colors[0]);
  }finally{p.close();}
});

it("shows upcoming Lumen bars falling by default without lighting stopped or muted keys",()=>{
  const p=player();try{
    const key=vi.spyOn(p.artwork,"lumenKey"),lights=vi.spyOn(p.artwork,"lumenLights");
    p.setup([...notes,{...notes[0],id:"future",midi:55,start:1,end:1.5}],0);p.stop();p.note.mockClear();
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    expect(p.note).toHaveBeenCalledTimes(3);
    expect(p.note.mock.calls.every(c=>!c[8])).toBe(true);
    expect(p.note.mock.lastCall![10]).toMatchObject({midi:55,rising:false});
    expect(p.note.mock.lastCall![3]).toBe(114);
    expect(key.mock.calls.every(c=>c[6]===0&&c[7]===null)).toBe(true);
    expect(lights.mock.lastCall![4].keys).toEqual({});
    p.render({style:"lumen",settings:p.settings,time:0.5});
    expect(p.note.mock.lastCall![3]).toBe(214);
    p.render({style:"lumen",settings:p.settings,time:0});
    expect(lights.mock.lastCall![4].strikes).toHaveLength(2);
    expect(lights.mock.lastCall![5]).toBe(false);
    p.setup(notes,0.25,true);key.mockClear();p.settings.visualizer_particles=true;
    p.document.getElementById("pv-toggle-left")!.click();
    expect(key.mock.calls.find(c=>c[9]===48)![7]).toBeNull();
    expect(Object.keys(lights.mock.lastCall![4].keys)).toEqual(["61"]);
    expect(lights.mock.lastCall!.slice(5,7)).toEqual([true,false]);
    p.reduced.matches=true;key.mockClear();p.render();
    const still=key.mock.calls.find(c=>c[9]===61)!;
    expect(still[6]).toBe(0);expect(still[8]).toBe(0);
    expect(still[7].down).toBe(true);
    expect(lights.mock.lastCall![4].strikes).toHaveLength(0);
    expect(lights.mock.lastCall![6]).toBe(true);
    expect(p.note.mock.lastCall![10].time).toBe(0);
  }finally{p.close();}
});

it("eases Lumen keys down in 42 ms and back from the attained depth in 90 ms even with sustain",()=>{
  const p=player();try{
    const key=vi.spyOn(p.artwork,"lumenKey");
    p.setup([{...notes[0],end:0.5},{...notes[1],end:0.021}],0);p.render();
    const depth=(time:number,midi:number)=>{
      key.mockClear();p.render({style:"lumen",settings:p.settings,time});
      return key.mock.calls.find(c=>c[9]===midi)![6];
    };
    expect(depth(0,48)).toBe(0);
    expect(depth(0.021,48)).toBeCloseTo(0.5);
    expect(depth(0.042,48)).toBe(1);
    expect(depth(0.545,48)).toBeCloseTo(0.5);
    expect(depth(0.591,48)).toBe(0);
    expect(depth(0.021,61)).toBeCloseTo(0.5);
    expect(depth(0.066,61)).toBeCloseTo(0.25);
    expect(depth(0.112,61)).toBe(0);
    expect(key.mock.calls.find(c=>c[9]===61)![7].alpha).toBeGreaterThan(0);
  }finally{p.close();}
});

it("runs Lumen's sky only on the theme backdrop and freezes it with reduced motion",()=>{
  const p=player();try{
    const sky=vi.spyOn(p.artwork,"lumenSky"),lights=vi.spyOn(p.artwork,"lumenLights");
    p.setup(notes,0.25,true);
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    expect(sky.mock.lastCall!.slice(1)).toEqual([1040,414,0.25,lights.mock.lastCall![4],false]);
    p.settings.visualizer_particles=true;p.render();
    expect(sky.mock.lastCall![5]).toBe(true);
    p.reduced.matches=true;p.render();
    expect(sky.mock.lastCall![3]).toBe(0);
    expect(sky.mock.lastCall![5]).toBe(false);
    p.settings.visualizer_scenes.lumen={mode:"solid"};
    sky.mockClear();lights.mockClear();p.render();
    expect(sky).not.toHaveBeenCalled();
    expect(lights).toHaveBeenCalledOnce();
  }finally{p.close();}
});

it("uses the theme for scroll direction independently of Lumen key and note overrides",()=>{
  const p=player();try{
    const key=vi.spyOn(p.artwork,"lumenKey"),lights=vi.spyOn(p.artwork,"lumenLights");
    p.settings.visualizer_scenes={classic:{keyboard:"lumen",notes:"lumen",direction:"rising"},lumen:{keyboard:"ivory",notes:"classic",direction:"rising",animated_hands:false,camera_motion:false}};
    p.settings.visualizer_speed=300;
    p.setup([{...notes[0],start:1,end:1.5}],0.5);p.render();p.note.mockClear();
    p.render({style:"classic",settings:p.settings,time:0.5});
    expect(p.note.mock.lastCall![10]).toMatchObject({rising:false,playheadY:414});
    expect(p.note.mock.lastCall![3]).toBe(114);
    expect(key).toHaveBeenCalledTimes(88);
    expect(lights).not.toHaveBeenCalled();
    key.mockClear();p.render({style:"lumen",settings:p.settings,time:1.25});
    expect(key).not.toHaveBeenCalled();
    expect(p.note.mock.lastCall![1]).toBe("classic");
    expect(p.note.mock.lastCall![3]).toBe(335);
    expect(p.note.mock.lastCall![5]).toBe(75);
    expect(lights.mock.lastCall![2]).toBe(410);
  }finally{p.close();}
});

it("lets the hand editor pick a detached Lumen bar only inside its visible area",()=>{
  const p=player();try{
    p.settings.visualizer_scenes.lumen.direction="rising";
    p.setup([...notes,{...notes[0],id:"future",start:5,end:6}],2.75,true);
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    p.document.getElementById("pv-edit-hands")!.click();
    const selector=p.document.getElementById("pv-note-select") as HTMLSelectElement;
    expect(Array.from(selector.options,o=>o.value)).toEqual(["l","r","future"]);
    const canvas=p.document.getElementById("pv-canvas")!;
    canvas.getBoundingClientRect=()=>({left:0,top:0,width:1040,height:500} as DOMRect);
    const black=p.layout()[61];
    const click=(clientY:number)=>canvas.dispatchEvent(new p.dom.window.MouseEvent("click",{clientX:black.x+black.width/2,clientY}));
    click(300);expect(selector.value).toBe("l");
    click(100);expect(selector.value).toBe("r");
    p.settings.visualizer_scenes.lumen.direction="falling";
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    expect(Array.from(selector.options,o=>o.value)).toEqual(["future"]);
    p.settings.visualizer_scenes.lumen.direction="rising";
    p.dom.window.dispatchEvent(new p.dom.window.CustomEvent("piano-style-change",{detail:"lumen"}));
    expect(Array.from(selector.options,o=>o.value)).toEqual(["l","r","future"]);
    const seek=p.document.getElementById("pv-seek") as HTMLInputElement;
    seek.value="4.5";seek.dispatchEvent(new p.dom.window.Event("input"));seek.dispatchEvent(new p.dom.window.Event("change"));
    expect(selector.value).toBe("future");
  }finally{p.close();}
});

it.each(['classic','sketch','symphony','resonance','supernova','lumen'])('renders %s keys with particles enabled',style=>{
  const p=player();
  try{
    const key=style==="lumen"?vi.spyOn(p.artwork,"lumenKey"):p.key;
    p.settings.visualizer_style=style;
    p.settings.visualizer_particles=true;
    p.setup(notes,0.5);
    p.render();
    key.mockClear();
    p.render({time:0.5,settings:p.settings,style});
    p.advance();
    p.render({time:0.65,settings:p.settings,style});
    if (style==="supernova") expect(p.ctx.createImageData).toHaveBeenCalledOnce();
    expect(key).toHaveBeenCalled();
  }finally{p.close();}
});

it("retains saved themes and uses Lumen only when the theme is absent",()=>{
  const p=player();try{
    for(const value of [undefined,null,""])expect(p.artwork.normalize(value)).toBe("lumen");
    for(const name of Object.keys(p.artwork.styles))expect(p.artwork.normalize(name)).toBe(name);
    expect(p.artwork.normalize("watercolor")).toBe("resonance");
  }finally{p.close();}
});

it.each(["classic","sketch","symphony","resonance","supernova","lumen"])("separates %s hand, camera and motion preferences",style=>{
  const p=player();try{
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    const scene=p.settings.visualizer_scenes[style]={};
    const render=()=>{draw.mockClear();p.render({style,settings:p.settings,time:0.25});};
    p.setup(notes,0.25,true);p.render();
    render();
    expect(draw.mock.calls.length).toBe(style==="lumen"?1:0);
    expect(p.layout()[60].width>20).toBe(style==="lumen");
    Object.assign(scene,{animated_hands:true,camera_motion:false});render();
    expect(draw).toHaveBeenCalledOnce();expect(p.layout()[60].width).toBe(20);
    Object.assign(scene,{animated_hands:false,camera_motion:true});render();
    expect(draw).not.toHaveBeenCalled();expect(p.layout()[60].width).toBeGreaterThan(20);
    Object.assign(scene,{animated_hands:true});render();
    expect(draw.mock.lastCall![1].hands.map((h:any)=>h.side)).toEqual([-1,1]);
    const original=draw.mock.lastCall![1];
    p.document.getElementById("pv-toggle-left")!.click();render();
    const [left,right]=original.hands;
    expect(draw.mock.lastCall![1]).toEqual({...original,hands:[{...left,ghosted:true},right]});
    p.document.getElementById("pv-toggle-right")!.click();render();
    expect(draw.mock.lastCall![1].hands).toEqual([{...left,ghosted:true},{...right,ghosted:true}]);
    expect(p.ctx.globalAlpha).toBe(1);
    p.reduced.matches=true;render();
    expect(draw).not.toHaveBeenCalled();expect(p.layout()[60].width).toBe(20);
  }finally{p.close();}
});

it("waits above the opening notes in a stopped non-Lumen scene and lands on frame zero",()=>{
  const p=player();try{
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    const presses=()=>draw.mock.lastCall![1].hands.flatMap((h:any)=>h.tips.filter((f:any)=>f.weight===1).map((f:any)=>f.pitch));
    p.settings.visualizer_scenes.sketch={animated_hands:true};
    p.setup(notes,0);p.stop();
    expect(presses()).toEqual([]);
    expect(p.note.mock.calls.every(c=>!c[8])).toBe(true);
    p.setup(notes,0);p.render();
    expect(presses()).toEqual([48,61]);
    p.stop();p.render({style:"sketch",settings:p.settings,time:0});
    expect(presses()).toEqual([48,61]);
  }finally{p.close();}
});

it("keeps octave labels upright and projects ambient light below the keys",()=>{
  const p=player();try{
    const sky=vi.spyOn(p.artwork,"lumenSky");
    const key=vi.spyOn(p.artwork,"lumenKey");
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    const scene=p.settings.visualizer_scenes.lumen={animated_hands:true,camera_motion:true};
    Object.assign(p.settings,{hand_left_color:"#113355",hand_right_color:"#ff9955"});
    p.setup(notes,0.4,true);p.render();
    const fonts:string[]=[];
    p.ctx.fillText.mockImplementation((label:string)=>{if(label==="C4")fonts.push(p.ctx.font);});
    for (const camera of [true,false]){
      sky.mockClear();key.mockClear();p.ctx.fillText.mockClear();
      scene.camera_motion=camera;
      p.render({style:"lumen",settings:p.settings,time:0.4});
      const frame=draw.mock.lastCall![1];
      const k=p.layout()[60], x=k.x+k.width/2;
      const label=p.ctx.fillText.mock.calls.find(([s]:string[])=>s==="C4");
      expect(label[1]).toBeCloseTo(x+(x-520)*frame.slope*0.855);
      expect(key.mock.calls.some(args=>Math.abs(args[11])>0)).toBe(camera);
      expect(sky).toHaveBeenCalledTimes(2);
      expect(draw.mock.lastCall![5]).toEqual({left:[17,51,85],right:[255,153,85]});
    }
    expect(fonts).toHaveLength(2);
    expect(fonts[0]).toBe(fonts[1]);
    scene.animated_hands=false;sky.mockClear();
    p.render({style:"lumen",settings:p.settings,time:0.4});
    expect(sky).toHaveBeenCalledOnce();
  }finally{p.close();}
});

it("crops below the cuffs and aims both sleeves toward one seated player in portrait",()=>{
  const p=player();try{
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    p.document.querySelector(".pv-stage")!.getBoundingClientRect=()=>({width:720,height:1280} as DOMRect);
    p.settings.visualizer_scenes.lumen={animated_hands:true,camera_motion:true};
    p.setup([{...notes[0],midi:36},{...notes[1],midi:88}],0.4,true);
    p.render();
    p.render({style:"lumen",settings:p.settings,time:0.4});
    const [,f,width,rail]=draw.mock.lastCall!;
    expect(f.hands).toHaveLength(2);
    expect(rail+(f.height+f.belowKeys)*width/f.span).toBeCloseTo(1280);
    expect(f.belowKeys/f.size).toBeLessThanOrEqual(4);
    expect(f.belowKeys/f.size).toBeGreaterThan(3);
    const [left,right]=f.hands.map((h:any)=>{
      const c=Math.cos(h.turn),s=Math.sin(h.turn);
      const wrist=h.center+h.side*f.size*(c*h.wx-s*h.wy);
      const depth=f.height+f.belowKeys-h.y-f.size*(s*h.wx+c*h.wy);
      return {wrist,end:wrist-h.side*depth*Math.tan(h.forearm)};
    });
    expect(left.end).toBeGreaterThan(left.wrist);
    expect(right.end).toBeLessThan(right.wrist);
    expect(right.end-left.end).toBeGreaterThan(4*f.size);
  }finally{p.close();}
});

it("batches both hand meshes and restores the original texture size after a 4K export",()=>{
  const p=player();try{
    const uploads:number[][]=[];
    const gl:any=new Proxy({
      getProgramParameter:()=>true,isContextLost:()=>false,
      bufferSubData(_target:number,offset:number,vertices:Float32Array){
        expect(vertices.every(Number.isFinite)).toBe(true);
        uploads.push([offset,vertices.byteLength,vertices[0]]);
      }
    },{get(obj:any,key){return obj[key]??(()=>{});}});
    p.dom.window.HTMLCanvasElement.prototype.getContext=()=>gl;
    const {window,document}=p;
    runInNewContext(readFileSync("public/converter/piano-motion.js","utf8"),
      {window,document,WebGL2RenderingContext:class {}});
    const motion=window.PianoMotion,engine=window.testMotion;
    motion.plan(engine,notes,(n:any)=>n.hand);
    const pose=motion.view(engine,{left:true,right:true},0.1,16/9,true,true,false);
    const draw=(w:number)=>{
      p.ctx.canvas.width=w;
      motion.draw(p.ctx,pose,960,280,{});
      return p.ctx.drawImage.mock.lastCall[3];
    };
    const first=draw(960);
    const bytes=engine.skin_size()*4;
    expect(uploads.map(([offset,size])=>[offset,size])).toEqual([[0,bytes],[bytes,bytes]]);
    expect(draw(3840)).toBeGreaterThan(first);
    motion.view(engine,{left:true,right:true},2.5,16/9,true,true,false);
    expect(draw(960)).toBe(first);
    expect(uploads.slice(-2)).toEqual(uploads.slice(0,2));
  }finally{p.close();}
});

it.each(["left","right"])("leaves skin around the %s thumbnail and hides the underside of a curled pad",side=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    motion.plan(engine,[{...notes[1],start:2,end:3}],()=>side);
    const frame=motion.view(engine,{left:true,right:true},0.8,16/9,true,true,false);
    const nails=()=>{
      p.ctx.ellipse.mockClear();
      motion.draw(p.ctx,frame,1040,220,{});
      // The cuff button also has a small elliptical reflection.
      return p.ctx.ellipse.mock.calls.filter((args:number[])=>args[2]>0.1).map((args:number[])=>args.slice(2,4));
    };
    const [thumb,...fingers]=nails();
    expect(thumb[0]).toBeGreaterThan(fingers[0][0]);
    expect(thumb[0]).toBeLessThan(0.22);
    expect(thumb[1]).toBeGreaterThan(fingers[0][1]);
    expect(thumb[1]).toBeLessThan(0.34);
    expect(fingers).toEqual([[0.2016,0.2793],[0.2079,0.2989],[0.1953,0.2842],[0.17325,0.2352]]
      .map(pair=>pair.map(radius=>expect.closeTo(radius,3))));
    const fingertip=frame.hands[0].tips[2];
    for(const axis of ['ax','ay','az'])fingertip[axis]*=-1;
    expect(nails()).toHaveLength(4);
  }finally{p.close();}
});

it("fades each bare wrist in isolation as a muted left hand crosses the right",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    const phrase=[[30,50],[57,50]].flatMap((pitches,start)=>
      pitches.map((midi,i)=>({...notes[i],midi,start,end:start+0.64})));
    motion.plan(engine,phrase,(n:any)=>n.hand);
    const frame=motion.view(engine,{left:false,right:true},1.12,16/9,false,true,false);
    const layer=Object.create(p.ctx),fades:number[]=[],opacity:number[]=[];
    p.dom.window.HTMLCanvasElement.prototype.getContext=()=>layer;
    layer.fillRect=()=>{
      expect(layer.globalCompositeOperation).toBe("destination-out");
      expect(layer.fillStyle.addColorStop).toBeTypeOf("function");
      expect(layer.globalAlpha).toBe(1);
      fades.push(layer.rotate.mock.lastCall[0]);
    };
    p.ctx.canvas.width=3840;p.ctx.canvas.height=2160;
    p.ctx.drawImage.mockImplementation(()=>opacity.push(p.ctx.globalAlpha));
    motion.draw(p.ctx,frame,960,280,{},undefined,false);
    expect(p.ctx.arc).not.toHaveBeenCalled();
    expect(p.ctx.fillRect).not.toHaveBeenCalled();
    expect(fades).toEqual(frame.hands.slice().reverse().map((h:any)=>h.arm-h.turn));
    expect(opacity).toEqual([1,0.2]);
    for(const [,,,w,h,,,dw,dh] of p.ctx.drawImage.mock.calls){
      expect(w).toBe(dw*4);expect(h).toBe(dh*4);
      expect(w).toBeLessThan(1200);expect(h).toBeLessThan(1200);
    }
    motion.draw(p.ctx,frame,960,280,{});
    expect(p.ctx.arc).toHaveBeenCalled();
  }finally{p.close();}
});

it.each([true,false])("reflects the active key color and composites a muted hand at output resolution (clothing=%s)",showClothing=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    motion.plan(engine,[notes[1]],()=>"right");
    const pose=motion.view(engine,{left:true,right:true},0.1,16/9,false,true,false);
    const stops=vi.fn();
    p.ctx.createRadialGradient=()=>({addColorStop:stops});
    p.ctx.canvas.width=3840;p.ctx.canvas.height=2160;
    const draw=()=>motion.draw(p.ctx,pose,960,280,{61:{col:[30,90,210],alpha:1,velocity:0.8}},undefined,showClothing);
    draw();
    expect(stops).toHaveBeenCalledWith(expect.any(Number),"rgb(30,90,210)");
    stops.mockClear();pose.hands[0].ghosted=true;draw();
    expect(stops).not.toHaveBeenCalledWith(expect.any(Number),"rgb(30,90,210)");
    const [, , ,w,h, , ,dw,dh]=p.ctx.drawImage.mock.lastCall;
    expect(w).toBe(dw*4);expect(h).toBe(dh*4);
    expect(w).toBeLessThan(p.ctx.canvas.width);
    expect(p.ctx.globalAlpha).toBe(1);
  }finally{p.close();}
});

it.each([60,64])("keeps a held bass lit through a move to %i and maintains contact when reachable",pitch=>{
  const p=player();try{
    const phrase=[notes[0],{...notes[0],id:"next",start:1,midi:pitch},
      {...notes[0],id:"inner",start:1.25,end:1.5,releaseEnd:1.5,midi:pitch-5}];
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    const lights=vi.spyOn(p.artwork,"lumenLights");
    p.settings.visualizer_scenes.lumen={};
    p.setup(phrase,0,true);p.render();
    const contacts=(time:number)=>{
      p.render({style:"lumen",settings:p.settings,time});
      return draw.mock.lastCall![1].hands[0].tips.filter((tip:any)=>tip.weight>0.99).map((tip:any)=>tip.pitch).sort();
    };
    const held=pitch===60?[48]:[];
    expect(contacts(0.1)).toEqual([48]);
    expect(contacts(0.95)).toEqual(held);
    expect(contacts(1.04)).toEqual([...held,pitch]);
    expect(Object.keys(lights.mock.lastCall![4].keys)).toEqual(["48",String(pitch)]);
    expect(contacts(1.3)).toEqual([...held,pitch-5,pitch]);
    expect(contacts(1.9)).toEqual([...held,pitch]);
  }finally{p.close();}
});

it("shows a short leap contact once when it falls between export frames",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    const voice=[48,72].map((midi,i)=>({...notes[1],midi,start:0.007+0.08*i,end:1}));
    motion.plan(engine,voice,()=>"right");
    const pressed=(t:number,fps:number)=>motion.view(engine,{left:true,right:true},t,16/9,false,true,false,1/fps)
      .hands[0].tips.some((tip:any)=>tip.pitch===48 && tip.weight===1);
    expect(pressed(1/30,30)).toBe(true);
    expect(pressed(2/30,30)).toBe(false);
    expect(pressed(1/60,60)).toBe(true);
    expect(pressed(2/60,60)).toBe(false);
  }finally{p.close();}
});

it("shares a frame between nearby fingers and separates incompatible taps at low fps",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    const play=(pitches:number[],gap:number)=>motion.plan(engine,pitches.map((midi,i)=>
      ({...notes[1],midi,start:1.004+i*gap,end:1.4})),()=>"left");
    const contact=(t:number,fps:number)=>motion.view(engine,{left:true,right:true},t,16/9,false,true,false,1/fps)
      .hands[0].tips.filter((p:any)=>p.weight===1).map((p:any)=>p.pitch).sort();
    play([70,67],0.028);
    expect(contact(1+1/30,30)).toEqual([67,70]);
    play([66,82],0.030);
    expect(contact(1,24)).toEqual([66]);
    expect(contact(1+1/24,24)).toEqual([82]);
    expect(contact(1,60)).toEqual([]);
  }finally{p.close();}
});

it("keeps the shared hand assignment through rapid leaps and ignores non-piano parts",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion, engine=p.window.testMotion;
    const voice=[60,84,60].map((midi,i)=>({...notes[1],start:0.15*i,end:0.15*i+0.08,midi}));
    const other=[48,51,55,57].map(midi=>({...notes[1],midi,piano:false,start:0.15}));
    const at=(t:number)=>motion.view(engine,{left:true,right:true},t,16/9,true,true,false).hands
      .flatMap((h:any)=>h.tips.filter((tip:any)=>tip.weight===1).map((tip:any)=>[h.side,tip.pitch]));
    motion.plan(engine,[voice[0],...other,voice[1],voice[2]],()=>"right");
    expect(at(0)).toEqual([[1,60]]);
    expect(at(0.15)).toEqual([[1,84]]);
    expect(at(0.30)).toEqual([[1,60]]);
    motion.plan(engine,voice,(n:any)=>n.midi===60?"left":"right");
    expect(at(0)).toEqual([[-1,60]]);
    expect(at(0.15)).toEqual([[1,84]]);
    expect(at(0.30)).toEqual([[-1,60]]);
    motion.plan(engine,other,()=>"right");
    expect(at(0.15)).toEqual([]);
  }finally{p.close();}
});

it("keeps unmatched keys lit without assigning them to a hand, then restores a corrected split everywhere",()=>{
  const p=player();try{
    const voice=[60,64].map((midi,i)=>({...notes[i],midi,channel:0,ticks:0,durationTicks:480}));
    const frame={style:"lumen",settings:p.settings,time:0.1};
    p.settings.visualizer_scenes.lumen={animated_hands:true,camera_motion:true,sheet:true};
    const draw=vi.spyOn(p.window.PianoMotion,"draw"),staff=vi.spyOn(p.artwork,"staff");
    const render=(assignments:unknown[])=>{
      p.window.testPlayer.applyHands({notes:assignments});p.render(frame);
      const [,view,,,keys]=draw.mock.lastCall!;
      return {sides:view.hands.map((h:any)=>h.side),keys:Object.keys(keys),span:view.span,
        lanes:staff.mock.lastCall![4].map((lane:any[])=>lane.map(chord=>chord.hand))};
    };
    p.setup(voice,0.1,true);p.render();
    const right=["1:1",0,60,0,480,"right"],left=["2:5",0,64,0,480,"left"];
    const partial=render([right]);
    expect(partial).toMatchObject({sides:[1],keys:["60","64"],lanes:[["right",undefined],[]]});
    p.document.getElementById("pv-toggle-right")!.click();
    expect(render([])).toMatchObject({sides:[],keys:["60","64"],span:partial.span});
    const [,empty,width,rail]=draw.mock.lastCall!;
    expect(rail+empty.height*width/empty.span).toBeCloseTo(500);
    expect(render([right,left])).toMatchObject({sides:[-1,1],keys:["64"],lanes:[["right"],["left"]]});
    expect(draw.mock.lastCall![4][64].col).toEqual([56,189,248]);
    const [low,high]=draw.mock.lastCall![1].hands;
    expect(low.tips.some((f:any)=>f.pitch===64&&f.weight===1)).toBe(true);
    expect(high.ghosted).toBe(true);
  }finally{p.close();}
});

it("expresses channel dynamics independently while keeping camera, velocity and key times intact",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    const phrase=[0,1].flatMap(start=>notes.map((n,channel)=>Object.freeze({...n,channel,start,end:start+0.45})));
    const sample=(controls:object[])=>{
      motion.plan(engine,phrase,(n:any)=>n.hand,controls);
      const at=(t:number)=>motion.view(engine,{left:true,right:true},t,16/9,true,true,false);
      const {center,span,hands}=at(0.91);
      const strikes=at(1).hands.flatMap((h:any)=>h.tips.filter((f:any)=>f.weight===1).map((f:any)=>f.pitch));
      return {center,span,strikes,lift:hands.map((h:any)=>h.lift)};
    };
    const normal=sample([]);
    expect(normal.strikes).toEqual([48,61]);
    expect(sample([{time:0,ch:1,cc:7,value:46}])).toEqual(normal);
    expect(sample([{time:0.7,ch:1,cc:67,value:127},{time:1,ch:1,cc:67,value:0}])).toEqual(normal);
    for(const [cc,value] of [[7,32],[11,0],[67,127]]){
      const soft=sample([{time:1,ch:1,cc,value}]);
      expect(soft.lift[1]).toBeLessThan(normal.lift[1]);
      expect({...soft,lift:[soft.lift[0],normal.lift[1]]}).toEqual(normal);
    }
  }finally{p.close();}
});

it("lands consecutive wide octave jumps with the assigned hand on the first visible frame",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    const chords=[36,84,36,84].map((root,i)=>({start:0.007+i*0.1065,pitches:[root,root+12]}));
    const voice=chords.flatMap(({start,pitches})=>pitches.map(midi=>({...notes[1],midi,start,end:start+0.08})));
    for(const hand of ["left","right"]){
      motion.plan(engine,voice,()=>hand);
      for(const {start} of chords.slice(0,-1)){
        const flight=motion.view(engine,{left:true,right:true},start+0.061,16/9,true,true,false);
        expect(flight.hands[0].tips.every((tip:any)=>tip.z>0.51)).toBe(true);
      }
      for(const fps of [30,60,120])for(const {start,pitches} of chords){
        const time=Math.ceil(start*fps)/fps;
        const frame=motion.view(engine,{left:true,right:true},time,16/9,true,true,false,1/fps);
        expect(frame.hands).toHaveLength(1);
        const h=frame.hands[0];
        expect(h.side).toBe(hand==="left"?-1:1);
        expect(h.tips.filter((p:any)=>p.weight>0.5).map((p:any)=>p.pitch).sort()).toEqual(pitches);
      }
    }
  }finally{p.close();}
});

it("paints the crossing arm last in either direction, including after a backward seek",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion,engine=p.window.testMotion;
    const phrase=[[30,50],[57,50],[60,57],[62,89],[62,52]].flatMap((pitches,start)=>
      pitches.map((midi,i)=>({...notes[i],midi,start,end:start+0.64})));
    motion.plan(engine,phrase,(n:any)=>n.hand);
    const order=(t:number)=>{
      const frame=motion.view(engine,{left:true,right:true},t,16/9,true,true,false);
      expect(frame.hands.map((h:any)=>h.side)).toEqual([-1,1]);
      p.ctx.scale.mockClear();
      motion.draw(p.ctx,frame,1040,240,{});
      return p.ctx.scale.mock.calls.filter(([x,y]:number[])=>Math.abs(x)>1&&Math.abs(x)===y)
        .map(([x]:number[])=>Math.sign(x));
    };
    expect(order(1.12)).toEqual([1,-1]);
    expect(order(4.12)).toEqual([-1,1]);
    expect(order(1.12)).toEqual([1,-1]);
  }finally{p.close();}
});

it("restores imported parts and keeps the same hand through preview and export",()=>{
  const p=player();try{
    const voice=[60,84,60].map((midi,i)=>({...notes[1],id:String(i),midi,
      start:0.15*i,end:0.15*i+0.08,channel:0,ticks:i*120,durationTicks:64}));
    const assignments=voice.map(n=>["1:"+n.id,n.channel,n.midi,n.ticks,n.ticks+n.durationTicks,"right"]);
    p.settings.visualizer_scenes.sketch={animated_hands:true};
    p.settings.visualizer_scenes.lumen={};
    const draw=vi.spyOn(p.window.PianoMotion,"draw");
    p.setup(voice,0.01,true);
    const assign=(source_hands:boolean)=>p.window.testPlayer.applyHands({notes:assignments,source_hands});
    const label=()=>p.document.getElementById("pv-assign-auto")!.textContent;
    const side=()=>draw.mock.lastCall![1].hands.find((h:any)=>h.tips.some((p:any)=>p.weight===1))?.side;
    assign(true);
    expect(label()).toBe("Use original");
    p.render();expect(side()).toBe(1);
    p.render({style:"lumen",settings:p.settings,time:0.30});expect(side()).toBe(1);
    assign(false);
    expect(label()).toBe("Use estimate");
    p.render({style:"lumen",settings:p.settings,time:0.30});expect(side()).toBe(1);
  }finally{p.close();}
});

it("plans playable fingerings, keeps key-up independent of sustain and reproduces crossings after seeking",()=>{
  const p=player();try{
    const motion=p.window.PianoMotion;
    const phrase=[...notes,...notes.map((n,i)=>({...n,id:"jump"+i,midi:i?52:68,start:2,end:2.3}))];
    const engine=p.window.testMotion;
    motion.plan(engine,phrase,(n:any)=>n.hand);
    const sample=(t:number)=>motion.view(engine,{left:true,right:true},t,9/16,true,true,false);
    const crossing=sample(2.15);
    expect(crossing.hands[1].center).toBeLessThan(crossing.hands[0].center);
    expect(sample(1.89).hands[1].lift).toBeGreaterThan(0);
    expect(sample(3.1).hands[0].rest).toBe(1);
    expect(sample(2.15)).toEqual(crossing);
    const chord=[48,50,52,53,55,57,83].map((midi,i)=>({...notes[0],id:String(i),midi}));
    motion.plan(engine,chord,()=>"left");
    const pressed=sample(0.15).hands[0].tips.filter((tip:any)=>tip.weight===1);
    expect(pressed.length).toBeGreaterThanOrEqual(3);
    expect(pressed.length).toBeLessThanOrEqual(5);
    p.setup(chord,0.15,true);p.render();
    const lights=vi.spyOn(p.artwork,"lumenLights");
    p.settings.visualizer_scenes.lumen={};
    p.render({style:"lumen",settings:p.settings,time:0.15});
    expect(Object.keys(lights.mock.lastCall![4].keys)).toHaveLength(chord.length);
    for(const n of chord){
      const kl=p.layout()[n.midi];
      expect(kl.x).toBeGreaterThanOrEqual(0);
      expect(kl.x+kl.width).toBeLessThanOrEqual(1040);
    }
  }finally{p.close();}
});

it.each(["symphony","supernova"])("renders %s notes at output resolution when zoomed or exporting",style=>{
  const p=player();try{
    const draw=(width:number,height:number)=>p.artwork.note(p.ctx,style,0,0,width,height,[50,120,240],0.8,false);
    p.ctx.getTransform.mockReturnValue({a:1,d:1});
    draw(16,48);draw(16,48);
    expect(p.ctx.drawImage.mock.calls[0][0]).toBe(p.ctx.drawImage.mock.calls[1][0]);
    p.ctx.drawImage.mockClear();p.ctx.fill.mockClear();
    draw(74,128);
    draw(16,900);
    p.ctx.getTransform.mockReturnValue({a:3,d:3});
    draw(16,48);
    expect(p.ctx.drawImage).not.toHaveBeenCalled();
    expect(p.ctx.fill.mock.calls.length).toBeGreaterThanOrEqual(3);
  }finally{p.close();}
});
