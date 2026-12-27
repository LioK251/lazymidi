import {expect,it,vi} from "vitest";
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";

function bridge(channels=new Set<any>()){
  let receive:(event:unknown)=>void=()=>{};
  const parent={postMessage:vi.fn()};
  const window={fetch:vi.fn(),addEventListener:vi.fn((type,fn)=>{if(type==='message')receive=fn;}),dispatchEvent:vi.fn(),openPianoVisualizer:vi.fn(async()=>{} ),refreshPianoSoundFonts:vi.fn(async()=>{}),seekPianoPlayback:vi.fn()};
  class BroadcastChannel {
    name:string;onmessage?: (event:{data:unknown})=>void;
    constructor(name:string){this.name=name;channels.add(this);}
    postMessage(data:unknown){for(const channel of channels)if(channel!==this&&channel.name===this.name)channel.onmessage?.({data});}
    close(){channels.delete(this);}
  }
  const context={window,parent,location:{origin:"http://localhost",search:""},URL,URLSearchParams,BroadcastChannel,CustomEvent,document:{getElementById:()=>({disabled:false})},Response,setTimeout,clearTimeout,alert:vi.fn()};
  runInNewContext(readFileSync("public/converter/bridge.js","utf8"),context);
  return {parent,window,context,send:(data:unknown,origin="http://localhost",source:unknown=parent)=>receive({data,origin,source})};
}
const path="/visualizer-backgrounds/"+"a".repeat(32)+".png";
it("delivers the score hand map intact and accepts revision updates only from the parent",()=>{
  const b=bridge();
  const refreshPianoHands=vi.fn();
  Object.assign(b.window,{refreshPianoHands});
  const hands={hash:"song",revision:4,notes:[["8:3",1,66,0,480,"right"]]};
  b.send({type:"converter-visualize",filename:"song.mid",midiBase64:"example",hands,settings:{},assetRoot:"/"});
  expect(b.window.openPianoVisualizer).toHaveBeenCalledWith("song.mid","example",hands);
  const update={type:"converter-hands-changed",hash:"song",revision:5};
  b.send(update,"https://foreign.example");
  b.send(update,"http://localhost",{});
  b.send(update);
  expect(refreshPianoHands).toHaveBeenCalledOnce();
  expect(refreshPianoHands).toHaveBeenCalledWith(update);
});
it("broadcasts the native revision only after the correction has been saved",async()=>{
  const b=bridge();
  const post=b.parent.postMessage;
  const write=()=>runInNewContext('window.pianoHands("song.mid",{hash:"song",revision:4,overrides:{"7:1":"left"}})',b.context);
  const rejected=write();
  expect(post).toHaveBeenLastCalledWith({type:"converter-fetch",id:1,path:"/api/piano-hands",
    body:{midi_filename:"song.mid",hash:"song",revision:4,overrides:{"7:1":"left"}}},"http://localhost");
  b.send({type:"converter-fetch-result",id:1,error:"Disk full"});
  await expect(rejected).rejects.toThrow("Disk full");
  expect(post).toHaveBeenCalledOnce();
  const saved=write();
  const map={hash:"song",revision:5,overrides:{"7:1":"left"},notes:[["7:1",0,52,0,480,"left"]]};
  b.send({type:"converter-fetch-result",id:2,value:map});
  await expect(saved).resolves.toEqual(map);
  expect(post).toHaveBeenLastCalledWith({type:"converter-hands-saved",hash:"song",revision:5},"http://localhost");
  const read=runInNewContext('window.pianoHands("song.mid")',b.context);
  b.send({type:"converter-fetch-result",id:3,value:map});
  await expect(read).resolves.toEqual(map);
  expect(post.mock.calls.filter(([message])=>message.type==="converter-hands-saved")).toHaveLength(1);
});
it('seeks only the current score and accepts finite playback times from its parent',()=>{
  const b=bridge();b.send({type:'converter-visualize',revision:7,settings:{},assetRoot:'/'});
  b.send({type:'converter-seek',revision:7,time:5});
  expect(b.window.seekPianoPlayback).toHaveBeenCalledWith(5);
  b.send({type:'converter-seek',revision:6,time:8});
  b.send({type:'converter-seek',revision:7,time:Infinity});
  b.send({type:'converter-seek',revision:7,time:8},'https://foreign.example');
  expect(b.window.seekPianoPlayback).toHaveBeenCalledOnce();
});
it('shares the selected SoundFont between open viewers without reopening their MIDI or echoing settings',async()=>{
  const channels=new Set(),visualizer=bridge(channels),sheet=bridge(channels);
  for(const b of [visualizer,sheet])b.send({type:'converter-visualize',filename:'song.mid',settings:{visualizer_soundfont:'builtin'},assetRoot:'http://converter.localhost/%2F'});
  await runInNewContext("window.saveSheetsSettings({...window.loadSheetsSettingsSync(),visualizer_soundfont:'http://converter.localhost/%2Fsoundfonts/piano.sf2'})",visualizer.context);
  expect(runInNewContext('window.loadSheetsSettingsSync().visualizer_soundfont',sheet.context)).toBe('/soundfonts/piano.sf2');
  expect(sheet.window.refreshPianoSoundFonts).toHaveBeenCalledWith('http://converter.localhost/%2Fsoundfonts/piano.sf2');
  expect(sheet.window.openPianoVisualizer).toHaveBeenCalledOnce();
  sheet.parent.postMessage.mockClear();visualizer.parent.postMessage.mockClear();
  await runInNewContext("window.saveSheetsSettings({...window.loadSheetsSettingsSync(),visualizer_soundfont:'http://converter.localhost/%2Fsoundfonts/piano.sf2'})",sheet.context);
  expect(sheet.parent.postMessage).not.toHaveBeenCalled();expect(visualizer.parent.postMessage).not.toHaveBeenCalled();
});
it('resolves saved SoundFonts consistently and rejects files outside the SoundFont folder',()=>{
  const b=bridge();b.send({type:'converter-visualize',settings:{},assetRoot:'http://converter.localhost/%2F'});
  for(const value of ['/soundfonts/piano.sf2','http://converter.localhost/%2Fsoundfonts/piano.sf2','converter://localhost/soundfonts/piano.sf2']){
    expect(runInNewContext(`window.resolvePianoSoundFont(${JSON.stringify(value)})`,b.context)).toBe('http://converter.localhost/%2Fsoundfonts/piano.sf2');
  }
  for(const value of ['https://other.example/soundfonts/piano.sf2','/soundfonts/../settings.sf2','/soundfonts/%2e%2e%2fsettings.sf2','/soundfonts/piano.sf2?x=1']){
    expect(runInNewContext(`window.resolvePianoSoundFont(${JSON.stringify(value)})`,b.context)).toBeNull();
  }
});
it("discards the removed hands setting from legacy input and appearance saves",async()=>{
  const b=bridge();
  b.send({type:"converter-visualize",settings:{visualizer_hands:true,visualizer_particles:false},assetRoot:"http://converter.localhost/"});
  expect(runInNewContext("window.loadSheetsSettingsSync().visualizer_hands",b.context)).toBeUndefined();
  b.send({type:"converter-appearance",settings:{visualizer_hands:true,visualizer_labels:true}});
  await runInNewContext("window.saveSheetsSettings({...window.loadSheetsSettingsSync(),visualizer_hands:true,visualizer_particles:true})",b.context);
  expect(b.parent.postMessage).toHaveBeenLastCalledWith({type:"converter-settings-save",settings:{visualizer_particles:true}},"http://localhost");
});
it("keeps imported background paths canonical and resolves only scoped media",()=>{
  const b=bridge();
  b.send({type:"converter-visualize",settings:{visualizer_scenes:{classic:{media_url:path}}},assetRoot:"http://converter.localhost/"});
  expect(runInNewContext("window.loadSheetsSettingsSync().visualizer_scenes.classic.media_url",b.context)).toBe(path);
  expect(runInNewContext(`window.resolveVisualizerBackground(${JSON.stringify(path)})`,b.context)).toBe("http://converter.localhost"+path);
  for(const invalid of ["https://evil.example"+path,"//evil.example"+path,path+"?x=1","/visualizer-backgrounds/../settings.json",path.replace(".png","%2epng")]){
    expect(runInNewContext(`window.resolveVisualizerBackground(${JSON.stringify(invalid)})`,b.context)).toBeNull();
  }
});
it("previews appearance without reopening MIDI and ignores foreign messages",()=>{
  const b=bridge();
  b.send({type:"converter-visualize",filename:"song.mid",settings:{visualizer_scenes:{}},assetRoot:"http://converter.localhost/"});
  b.window.openPianoVisualizer.mockClear();
  b.send({type:"converter-appearance",settings:{visualizer_particles:true,visualizer_scenes:{classic:{media_url:"http://converter.localhost"+path}}}});
  expect(runInNewContext("window.loadSheetsSettingsSync().visualizer_particles",b.context)).toBe(true);
  expect(runInNewContext("window.loadSheetsSettingsSync().visualizer_scenes.classic.media_url",b.context)).toBe(path);
  expect(b.window.openPianoVisualizer).not.toHaveBeenCalled();
  b.send({type:"converter-appearance",settings:{visualizer_particles:false}},"https://evil.example");
  b.send({type:"converter-appearance",settings:{visualizer_particles:false}},"http://localhost",{});
  expect(runInNewContext("window.loadSheetsSettingsSync().visualizer_particles",b.context)).toBe(true);
});
