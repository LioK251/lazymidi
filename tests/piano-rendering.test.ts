// @vitest-environment node
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";
import {JSDOM} from "jsdom";
import {expect,it,vi} from "vitest";

function player(score=false){
  const dom=new JSDOM(readFileSync("public/converter/visualizer.html","utf8"),{url:"http://localhost/converter/visualizer.html",pretendToBeVisual:true});
  const document=dom.window.document;
  if(score)document.documentElement.classList.add("score-transport");
  document.getElementById("piano-visualizer-modal")!.classList.remove("hidden");
  const stack:number[]=[];
  const ctx:any=new Proxy({globalAlpha:1,save(){stack.push(this.globalAlpha);},restore(){this.globalAlpha=stack.pop()??1;},createLinearGradient:()=>({addColorStop(){}}),createRadialGradient:()=>({addColorStop(){}})}, {get(target:any,key){return key in target?target[key]:(target[key]=vi.fn());}});
  ctx.createImageData=vi.fn((w:number,h:number)=>({data:new Uint8ClampedArray(w*h*4)}));
  dom.window.HTMLCanvasElement.prototype.getContext=()=>ctx;
  document.querySelector(".pv-stage")!.getBoundingClientRect=()=>({width:1040,height:500} as DOMRect);
  let clock=1000;
  const settings:any={visualizer_style:"sketch",visualizer_particles:false,visualizer_scenes:{}};
  const reduced={matches:false};
  const images:any[]=[];
  class Image {tagName="IMG";naturalWidth=100;naturalHeight=100;src="";crossOrigin="";onerror=()=>{};onload=()=>{};constructor(){images.push(this);}}
  const window:any={devicePixelRatio:1,matchMedia:()=>reduced,addEventListener:dom.window.addEventListener.bind(dom.window),resolveVisualizerBackground:(path:string)=>path?.startsWith("/visualizer-backgrounds/")?"http://converter.localhost"+path:null};
  const context={window,document,Image,console,parent:{postMessage:vi.fn()},location:{origin:"http://localhost"},performance:{now:()=>clock},requestAnimationFrame:vi.fn(()=>1),cancelAnimationFrame:vi.fn(),loadSheetsSettingsSync:()=>settings,loadSheetsSettings:async()=>settings,saveSheetsSettings:vi.fn(),setTimeout,clearTimeout,setInterval,clearInterval};
  for(const file of ["piano-enhancements.js","piano-styles.js"])runInNewContext(readFileSync("public/converter/"+file,"utf8"),context);
  const artwork=window.PianoStyles;artwork.paper=vi.fn();
  const note=vi.spyOn(artwork,"note");const key=vi.spyOn(artwork,"keyboardDetail");
  // Exercise the actual render loop with a controlled clock and MIDI window, without starting audio.
  const source=readFileSync("public/converter/piano-visualizer.js","utf8").replace(/\}\)\(\);\s*$/,`window.testPlayer={status:toolStatus,render:renderFrame,stop:stopPlayback,setup(notes,time,paused=false){allNotes=notes;maxNoteDuration=10;totalDuration=30;handEstimates=Object.fromEntries(notes.map(n=>[n.id,n.hand]));pauseOffset=time;isPlaying=true;isPaused=paused;startTimeFallback=performance.now()/1000-time;},layout:()=>pianoKeyLayout};})();`);
  runInNewContext(source,context);
  return {dom,document,ctx,settings,artwork,note,window,status:window.testPlayer.status,key,reduced,images,render:window.testPlayer.render,setup:window.testPlayer.setup,stop:window.testPlayer.stop,layout:window.testPlayer.layout,advance:()=>{clock+=150;},close:()=>{window.testPlayer.status('');dom.window.close();}};
}
const notes=[{id:"l",midi:48,start:0,end:2,releaseEnd:5,velocity:0.8,track:0,piano:true,hand:"left"},{id:"r",midi:61,start:0,end:2,releaseEnd:5,velocity:0.8,track:1,piano:true,hand:"right"}];

it("runs the score transport clock without drawing the falling-note canvas",()=>{
  const p=player(true);try{
    p.window.onPianoPlayback=vi.fn();p.setup(notes,1.25);p.render();
    expect(p.window.onPianoPlayback).toHaveBeenLastCalledWith({time:1.25,duration:30,playing:true});
    expect(p.note).not.toHaveBeenCalled();expect(p.ctx.fillRect).not.toHaveBeenCalled();
    p.stop();expect(p.window.onPianoPlayback).toHaveBeenLastCalledWith({time:0,duration:30,playing:false});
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

it('renders every piano style including symphony and supernova with particles enabled without throwing and draws keyboard keys',()=>{
  for(const style of ['classic','sketch','watercolor','symphony','resonance','supernova']){
    const p=player();
    try{
      p.settings.visualizer_style=style;
      p.settings.visualizer_particles=true;
      p.setup(notes,0.5);
      p.render();
      p.key.mockClear();
      p.render({time:0.5,settings:p.settings,style});
      p.advance();
      p.render({time:0.65,settings:p.settings,style});
      if (style==="supernova") expect(p.ctx.createImageData).toHaveBeenCalledOnce();
      expect(p.key, `style=${style} fillRect=${p.ctx.fillRect.mock.calls.length}`).toHaveBeenCalled();
    }finally{p.close();}
  }
});
