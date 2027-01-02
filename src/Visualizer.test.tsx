import {afterEach,beforeEach,expect,it,vi} from "vitest";
import {act,cleanup,fireEvent,render,screen,within} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {invoke} from "@tauri-apps/api/core";
import {emit,listen} from "@tauri-apps/api/event";
import Visualizer from "./Visualizer";
let receive:(event:{payload:{revision:number;midi_filename:string;settings:Record<string,unknown>}})=>void=()=>{};
let visibility:(event:{payload:boolean})=>void=()=>{};
vi.mock("@tauri-apps/api/core",()=>({invoke:vi.fn(),convertFileSrc:(path:string)=>`http://converter.localhost/${path}`,isTauri:()=>false}));
vi.mock("@tauri-apps/api/event",()=>({emit:vi.fn(async()=>{}),listen:vi.fn(async(name,fn)=>{if(name==="visualizer-visibility")visibility=fn;else if(name==="visualizer-content")receive=fn;return()=>{};})}));
vi.mock("./backend",async()=>({...await vi.importActual<typeof import("./backend")>("./backend"),whilePaused:async(action:()=>Promise<unknown>)=>action()}));
beforeEach(()=>{vi.mocked(invoke).mockImplementation(async(command,args)=>{
  if(command==="get_visualizer")return {revision:1,midi_filename:"first.mid",settings:{visualizer_style:"classic"}};
  if(command==="converter_pick")return {filename:"piano.sf2"};
  if(command==="converter_request"&&(args as {body?:unknown}).body==null)return {transpose_mode:"manual",manual_transpose_points:[{chord:0,value:-4}]};
  return {};
});});
afterEach(()=>{cleanup();vi.clearAllMocks();});
function openAppearance(frame: HTMLIFrameElement) {
  const dialog=document.querySelector("dialog")!;
  dialog.show=()=>{dialog.open=true;};
  dialog.close=(value="")=>{dialog.returnValue=value;dialog.open=false;fireEvent(dialog,new Event("close"));};
  window.dispatchEvent(new MessageEvent("message",{source:frame.contentWindow,origin:location.origin,data:{type:"converter-open-appearance"}}));
  return dialog;
}
function showTab(name:string){fireEvent.click(screen.getByRole("tab",{name}));}
it("saves clothing per theme and performance mode across themes without changing export settings",async()=>{
  let saved={visualizer_style:"lumen",visualizer_scenes:{lumen:{camera_motion:false}},visualizer_video:{resolution:"4k",fps:60}};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_visualizer")return {revision:1,midi_filename:"song.mid",settings:saved};
    if(command==="converter_request")saved={...saved,...(args as {body:typeof saved}).body};
    return {};
  });
  const user=userEvent.setup();
  const view=render(<Visualizer/>);await act(async()=>{});
  const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
  const post=vi.spyOn(frame.contentWindow!,"postMessage");
  fireEvent.load(frame);
  const panel=openAppearance(frame);
  const check=(name:string)=>screen.getByRole("checkbox",{name}) as HTMLInputElement;
  expect(check("Show clothing").checked).toBe(true);
  check("Show clothing").focus();
  await user.keyboard(" ");
  expect(check("Animated hands").checked).toBe(true);
  expect(check("Show clothing").checked).toBe(false);
  showTab("Keys & notes");
  expect(check("Performance mode").checked).toBe(false);
  check("Performance mode").focus();
  await user.keyboard(" ");
  expect(post).toHaveBeenLastCalledWith(expect.objectContaining({type:"converter-appearance",settings:expect.objectContaining({
    visualizer_performance_mode:true,visualizer_scenes:{lumen:{show_clothing:false,camera_motion:false}}
  })}),location.origin);
  showTab("Themes");
  fireEvent.click(screen.getByRole("button",{name:"Classic style preview"}));
  expect(check("Show clothing").checked).toBe(true);
  showTab("Keys & notes");
  expect(check("Performance mode").checked).toBe(true);
  await act(async()=>{panel.close();});
  expect(saved.visualizer_video).toEqual({resolution:"4k",fps:60});
  view.unmount();
  await act(async()=>{render(<Visualizer/>);});
  openAppearance(screen.getByTitle("Piano visualizer") as HTMLIFrameElement);
  fireEvent.click(screen.getByRole("button",{name:"Lumen style preview"}));
  expect(check("Show clothing").checked).toBe(false);
  showTab("Keys & notes");
  expect(check("Performance mode").checked).toBe(true);
});
it("defaults to Lumen and remembers independent motion choices per theme when opening Render video",async()=>{
  let saved:Record<string,unknown>={visualizer_video:{framing:"portrait"}};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_visualizer")return {revision:1,midi_filename:"song.mid",settings:saved};
    if(command==="converter_request")saved={...saved,...(args as {body:Record<string,unknown>}).body};
    return {};
  });
  const view=render(<Visualizer/>);await act(async()=>{});
  const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
  const post=vi.spyOn(frame.contentWindow!,"postMessage");
  fireEvent.load(frame);
  const panel=openAppearance(frame);
  const theme=(name:string)=>screen.getByRole("button",{name:name+" style preview"});
  const hands=()=>screen.getByRole("checkbox",{name:"Animated hands"}) as HTMLInputElement;
  const camera=()=>screen.getByRole("checkbox",{name:"Camera movement"}) as HTMLInputElement;
  expect(theme("Lumen").getAttribute("aria-pressed")).toBe("true");
  expect([hands().checked,camera().checked]).toEqual([true,true]);
  fireEvent.click(camera());
  showTab("Background");
  fireEvent.change(screen.getByLabelText("Ambient effect"),{target:{value:"stars"}});
  expect(post).toHaveBeenLastCalledWith(expect.objectContaining({type:"converter-appearance",settings:expect.objectContaining({
    visualizer_scenes:{lumen:{camera_motion:false,effect:"stars",strength:25}}
  })}),location.origin);
  fireEvent.click(screen.getByRole("button",{name:"Reset background"}));
  showTab("Themes");
  for(const name of ["Sketchbook","Symphony","Supernova","Resonance","Classic"]){
    fireEvent.click(theme(name));
    expect([hands().checked,camera().checked]).toEqual([false,false]);
  }
  fireEvent.click(hands());
  fireEvent.click(theme("Lumen"));
  expect([hands().checked,camera().checked]).toEqual([true,false]);
  await act(async()=>{window.dispatchEvent(new MessageEvent("message",{source:frame.contentWindow,origin:location.origin,data:{type:"converter-open-render"}}));});
  expect(panel.open).toBe(false);
  expect(post).toHaveBeenCalledWith({type:"converter-appearance-closed",quiet:true},location.origin);
  expect(saved).toMatchObject({visualizer_video:{framing:"portrait"},visualizer_scenes:{lumen:{camera_motion:false},classic:{animated_hands:true}}});
  view.unmount();
  await act(async()=>{render(<Visualizer/>);});
  openAppearance(screen.getByTitle("Piano visualizer") as HTMLIFrameElement);
  expect([hands().checked,camera().checked]).toEqual([true,false]);
  fireEvent.click(theme("Classic"));
  expect([hands().checked,camera().checked]).toEqual([true,false]);
  fireEvent.keyDown(hands(),{key:"Escape"});
  expect(screen.queryByRole("dialog")).toBeNull();
});
it("keeps the player across songs and opens appearance from the toolbar",async()=>{
  await act(async()=>{render(<Visualizer/>);});
  const initial=screen.getByTitle("Piano visualizer");
  const post=vi.spyOn((initial as HTMLIFrameElement).contentWindow!,"postMessage");
  fireEvent.load(initial);
  const appearance=openAppearance(initial as HTMLIFrameElement);
  expect((screen.getByLabelText("Stay on top") as HTMLInputElement).checked).toBe(false);
  expect(screen.getByRole("tab",{name:"Themes"})).toBe(document.activeElement);
  fireEvent.keyDown(document.activeElement!,{key:"ArrowRight"});
  expect(screen.getByRole("tab",{name:"Keys & notes"})).toBe(document.activeElement);
  expect(screen.getByRole("tabpanel").contains(screen.getByLabelText("Note style"))).toBe(true);
  expect(screen.queryByRole("group",{name:"Piano style previews"})).toBeNull();
  fireEvent.keyDown(document.activeElement!,{key:"Home"});
  expect(screen.getByLabelText("Stay on top").closest("dialog")).toBe(appearance);
  expect(initial.compareDocumentPosition(screen.getByLabelText("Stay on top"))&Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await act(async()=>{fireEvent.click(screen.getByLabelText("Stay on top"));});
  expect(invoke).toHaveBeenCalledWith("overlay_options",{kind:"visualizer",top:true});
  const previews=within(screen.getByRole("group",{name:"Piano style previews"})).getAllByRole("button");
  expect(previews).toHaveLength(6);
  expect(previews.slice(-4).map(button=>button.getAttribute("aria-label"))).toEqual([
    "Symphony style preview","Resonance style preview","Supernova style preview","Lumen style preview"
  ]);
  await act(async()=>{receive({payload:{revision:2,midi_filename:"second.mid",settings:{}}});});
  expect(screen.getByTitle("Piano visualizer")).toBe(initial);
  expect(post).toHaveBeenCalledWith(expect.objectContaining({type:"converter-visualize",filename:"second.mid"}),location.origin);
  fireEvent.click(screen.getByRole("button",{name:"Reload visualizer"}));
  expect(screen.getByTitle("Piano visualizer")).toBe(initial);
  fireEvent.click(screen.getByRole("button",{name:"Done"}));
  expect(appearance.open).toBe(false);
  expect(post).toHaveBeenCalledWith({type:"converter-appearance-closed",quiet:false},location.origin);
  expect(within(screen.getByRole("banner")).getByText("Visualizer · second")).toBeTruthy();
  expect(screen.queryByRole("heading",{level:1})).toBeNull();
  await act(async()=>{receive({payload:{revision:1,midi_filename:"old.mid",settings:{}}});});
  expect(within(screen.getByRole("banner")).getByText("Visualizer · second")).toBeTruthy();
});
it("imports SF2 into the player and saves appearance without overwriting sheet preferences",async()=>{
  await act(async()=>{render(<Visualizer/>);});
  const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
  const post=vi.spyOn(frame.contentWindow!,"postMessage");
  await act(async()=>{window.dispatchEvent(new MessageEvent("message",{source:frame.contentWindow,origin:location.origin,data:{type:"converter-import-soundfont"}}));});
  expect(invoke).toHaveBeenCalledWith("converter_pick",{kind:"soundfont",device:null});
  expect(post).toHaveBeenCalledWith({type:"converter-import-complete",filename:"piano.sf2"},location.origin);
  openAppearance(frame);
  expect(screen.queryByRole("button",{name:"Neon style preview"})).toBeNull();
  fireEvent.click(screen.getByRole("button",{name:"Resonance style preview"}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Done"}));});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/settings",body:{visualizer_style:"resonance"}}));
  expect(invoke).not.toHaveBeenCalledWith("app_command",expect.anything());
});
it("saves both hands, backgrounds and style-specific sheets on Done and restores them on restart",async()=>{
  let saved:Record<string,unknown>={quantize:45,visualizer_style:"resonance",visualizer_video_format:"webm"};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_visualizer")return {revision:1,midi_filename:"song.mid",settings:{...saved}};
    if(command==="converter_request"){
      const changes=(args as {body:Record<string,unknown>}).body;
      expect(changes).not.toHaveProperty("quantize");
      saved={...saved,...changes};
    }
    return {};
  });
  const start=async()=>{
    const view=render(<Visualizer/>);await act(async()=>{});
    openAppearance(screen.getByTitle("Piano visualizer") as HTMLIFrameElement);
    return view;
  };
  const first=await start();
  const background=()=>screen.getByLabelText("Background type") as HTMLSelectElement;
  const sheet=()=>screen.getByLabelText("Sheet music in background") as HTMLInputElement;
  const sheetStyle=()=>screen.getByLabelText("Sheet music style") as HTMLSelectElement;
  const sheetHitColor=()=>screen.getByLabelText("Sheet music hit color") as HTMLInputElement;
  const change=(label:string,value:string)=>fireEvent.change(screen.getByLabelText(label),{target:{value}});
  expect(screen.getByRole("button",{name:"Resonance style preview"}).getAttribute("aria-pressed")).toBe("true");
  showTab("Sheet music");
  expect(sheet().checked).toBe(false);
  expect(sheetStyle().disabled).toBe(true);
  expect(sheetHitColor().disabled).toBe(true);
  showTab("Keys & notes");
  change("Left hand color","#aaff66");change("Right hand color","#5555ff");
  change("Falling speed","320");
  change("Note style","sketch");
  fireEvent.click(screen.getByLabelText("Particle effects"));
  showTab("Sheet music");
  fireEvent.click(sheet());
  expect(sheetStyle().disabled).toBe(false);
  expect(sheetHitColor().disabled).toBe(false);
  change("Sheet music style","sketch");
  change("Sheet music hit color","#38bdf8");
  await act(async()=>{fireEvent.click(screen.getByLabelText("Stay on top"));});
  showTab("Themes");
  fireEvent.click(screen.getByRole("button",{name:"Lumen style preview"}));
  showTab("Keys & notes");
  change("Note direction","rising");
  showTab("Background");
  change("Background type","supernova");
  showTab("Themes");
  fireEvent.click(screen.getByRole("button",{name:"Symphony style preview"}));
  showTab("Background");
  expect(background().value).toBe("theme");
  showTab("Sheet music");
  expect(sheet().checked).toBe(true);fireEvent.click(sheet());
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Done"}));});
  expect(saved).toMatchObject({quantize:45,visualizer_style:"symphony",visualizer_video_format:"webm",visualizer_speed:320,
    hand_left_color:"#aaff66",hand_right_color:"#5555ff",visualizer_on_top:true,visualizer_particles:false,
    visualizer_scenes:{lumen:{direction:"rising",mode:"supernova"},symphony:{sheet:false},resonance:{notes:"sketch",sheet:true,sheet_style:"sketch",sheet_hit_color:"#38bdf8"}}});
  first.unmount();vi.mocked(invoke).mockClear();await start();
  showTab("Sheet music");
  expect(sheet().checked).toBe(false);
  showTab("Keys & notes");
  expect((screen.getByLabelText("Left hand color") as HTMLInputElement).value).toBe("#aaff66");
  expect((screen.getByLabelText("Right hand color") as HTMLInputElement).value).toBe("#5555ff");
  expect(invoke).toHaveBeenCalledWith("overlay_options",{kind:"visualizer",top:true});
  showTab("Themes");
  fireEvent.click(screen.getByRole("button",{name:"Resonance style preview"}));
  showTab("Sheet music");
  expect(sheet().checked).toBe(true);
  expect(sheetStyle().value).toBe("sketch");
  expect(sheetHitColor().value).toBe("#38bdf8");
  showTab("Keys & notes");
  expect((screen.getByLabelText("Note style") as HTMLSelectElement).value).toBe("sketch");
  showTab("Themes");
  fireEvent.click(screen.getByRole("button",{name:"Lumen style preview"}));
  showTab("Background");
  expect(background().value).toBe("supernova");
  fireEvent.click(screen.getByRole("button",{name:"Reset background"}));
  expect(background().value).toBe("theme");
  showTab("Keys & notes");
  expect((screen.getByLabelText("Note direction") as HTMLSelectElement).value).toBe("rising");
  expect((screen.getByLabelText("Rising speed") as HTMLInputElement).value).toBe("320");
});
it("defaults Lumen to falling and previews its direction and colors separately from key and note overrides",async()=>{
  const preview=vi.spyOn(window.PianoStyles,"preview").mockImplementation(()=>{});
  vi.stubGlobal("CanvasRenderingContext2D",class {});
  try{
    await act(async()=>{render(<Visualizer/>);});
    const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
    openAppearance(frame);
    showTab("Keys & notes");
    const change=(label:string,value:string)=>fireEvent.change(screen.getByLabelText(label),{target:{value}});
    const value=(label:string)=>(screen.getByLabelText(label) as HTMLInputElement|HTMLSelectElement).value;
    change("Key style","lumen");change("Note style","lumen");
    expect(value("Falling speed")).toBe("200");
    expect(screen.queryByLabelText("Note direction")).toBeNull();
    showTab("Themes");
    await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Lumen style preview"}));});
    showTab("Keys & notes");
    expect(value("Key style")).toBe("theme");
    expect(value("Note style")).toBe("theme");
    expect(value("Note direction")).toBe("falling");
    expect(value("Falling speed")).toBe("200");
    expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/settings",body:{
      visualizer_style:"lumen",visualizer_scenes:{classic:{keyboard:"lumen",notes:"lumen"}}
    }}));
    preview.mockClear();
    change("Left hand color","#1256ab");change("Right hand color","#fe6543");change("Note coloring","tracks");
    expect(preview).toHaveBeenLastCalledWith(expect.any(HTMLCanvasElement),"lumen",{
      hand_color_mode:"tracks",hand_left_color:"#1256ab",hand_right_color:"#fe6543",direction:"falling"
    });
    change("Note direction","rising");
    expect(preview).toHaveBeenLastCalledWith(expect.any(HTMLCanvasElement),"lumen",expect.objectContaining({direction:"rising"}));
    expect(value("Rising speed")).toBe("200");
    change("Rising speed","350");
    showTab("Themes");
    await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Classic style preview"}));});
    showTab("Keys & notes");
    expect(value("Falling speed")).toBe("350");
    expect(value("Key style")).toBe("lumen");
    expect(value("Note style")).toBe("lumen");
    expect(screen.getByTitle("Piano visualizer")).toBe(frame);
  }finally{preview.mockRestore();vi.unstubAllGlobals();}
});
it("opens a saved Neon scene in Resonance without losing the keyboard override",async()=>{
  await act(async()=>{render(<Visualizer/>);});
  await act(async()=>{receive({payload:{revision:2,midi_filename:"first.mid",settings:{
    visualizer_style:"neon",visualizer_scenes:{neon:{keyboard:"ivory"}}
  }}});});
  openAppearance(screen.getByTitle("Piano visualizer") as HTMLIFrameElement);
  expect(screen.getByRole("button",{name:"Resonance style preview"}).getAttribute("aria-pressed")).toBe("true");
  showTab("Keys & notes");
  expect((screen.getByRole("combobox",{name:"Key style"}) as HTMLSelectElement).value).toBe("ivory");
  expect(Array.from((screen.getByRole("combobox",{name:"Key style"}) as HTMLSelectElement).options).map(o=>o.value)).toEqual([
    "theme","classic","ivory","sketch","symphony","supernova","neon","lumen"
  ]);
});
it("offers all piano backgrounds alongside custom modes and honors a legacy background until overridden",async()=>{
  await act(async()=>{render(<Visualizer/>);});
  await act(async()=>{receive({payload:{revision:2,midi_filename:"song.mid",settings:{visualizer_style:"classic",visualizer_background:"spotlight"}}});});
  const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
  const post=vi.spyOn(frame.contentWindow!,"postMessage");
  fireEvent.load(frame);openAppearance(frame);
  showTab("Background");
  const background=screen.getByLabelText("Background type") as HTMLSelectElement;
  expect(background.value).toBe("spotlight");
  const styles=Object.keys(window.PianoStyles.styles);
  expect(Array.from(background.options,o=>o.value)).toEqual(["theme",...styles,"solid","spotlight","image","video"]);
  for(const mode of styles){
    fireEvent.change(background,{target:{value:mode}});
    expect(post).toHaveBeenLastCalledWith(expect.objectContaining({type:"converter-appearance",settings:expect.objectContaining({
      visualizer_style:"classic",visualizer_scenes:{classic:{mode}}
    })}),location.origin);
  }
  fireEvent.change(background,{target:{value:"theme"}});
  expect(background.value).toBe("theme");
});
it("falls back to Resonance and matching keys, notes and background for removed Watercolor settings",async()=>{
  await act(async()=>{render(<Visualizer/>);});
  await act(async()=>{receive({payload:{revision:2,midi_filename:"song.mid",settings:{
    visualizer_style:"watercolor",visualizer_scenes:{resonance:{keyboard:"watercolor",notes:"watercolor",mode:"watercolor"}}
  }}});});
  openAppearance(screen.getByTitle("Piano visualizer") as HTMLIFrameElement);
  expect(screen.queryAllByText(/watercolor/i)).toHaveLength(0);
  expect(screen.getByRole("button",{name:"Resonance style preview"}).getAttribute("aria-pressed")).toBe("true");
  showTab("Keys & notes");
  expect((screen.getByLabelText("Key style") as HTMLSelectElement).value).toBe("theme");
  expect((screen.getByLabelText("Note style") as HTMLSelectElement).value).toBe("theme");
  showTab("Background");
  expect((screen.getByLabelText("Background type") as HTMLSelectElement).value).toBe("theme");
});
it("keeps the player when the native window hides and reopens, and stops it on app unload",async()=>{
  const view=render(<Visualizer/>);await act(async()=>{});
  const initial=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;const post=vi.spyOn(initial.contentWindow!,"postMessage");
  fireEvent.load(initial);post.mockClear();
  await act(async()=>{visibility({payload:false});});
  expect(post).toHaveBeenLastCalledWith({type:"converter-visibility",visible:false},location.origin);
  await act(async()=>{visibility({payload:true});receive({payload:{revision:2,midi_filename:"new.mid",settings:{}}});});
  expect(screen.getByTitle("Piano visualizer")).toBe(initial);
  expect(post).toHaveBeenCalledWith({type:"converter-visibility",visible:true},location.origin);
  expect(post).toHaveBeenCalledWith(expect.objectContaining({type:"converter-visualize",filename:"new.mid"}),location.origin);
  window.dispatchEvent(new Event("beforeunload"));expect(post).toHaveBeenLastCalledWith({type:"converter-visibility",visible:false},location.origin);view.unmount();
});

it("keeps appearance closed until requested and previews keys and backgrounds without reloading",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  const media="/visualizer-backgrounds/"+"a".repeat(32)+".png";
  vi.mocked(invoke).mockImplementation(async(command,args)=>command==="converter_pick"?{url:media,type:"image"}:original(command,args));
  await act(async()=>{render(<Visualizer/>);});
  const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
  const post=vi.spyOn(frame.contentWindow!,"postMessage");fireEvent.load(frame);post.mockClear();
  expect(document.querySelector("dialog")?.open).toBe(false);
  const appearance=openAppearance(frame);
  expect(screen.getByRole("button",{name:"Reload visualizer"}).closest("dialog")).toBe(appearance);
  expect(screen.queryByRole("button",{name:"Import .sf2"})).toBeNull();
  expect(screen.queryByLabelText("Show hands")).toBeNull();
  showTab("Keys & notes");
  expect(screen.getByLabelText("Key style").closest("dialog")).toBe(appearance);
  fireEvent.change(screen.getByLabelText("Key style"),{target:{value:"sketch"}});
  fireEvent.change(screen.getByLabelText("Note style"),{target:{value:"supernova"}});
  showTab("Background");
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Choose background…"}));});
  expect(post).toHaveBeenLastCalledWith(expect.objectContaining({type:"converter-appearance",settings:expect.objectContaining({visualizer_scenes:{classic:expect.objectContaining({keyboard:"sketch",notes:"supernova",media_url:media,mode:"image"})}})}),location.origin);
  expect(post.mock.calls.some(([value])=>value.type==="converter-visualize")).toBe(false);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Done"}));});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/settings",body:{visualizer_scenes:{classic:expect.objectContaining({media_url:media})}}}));
  vi.mocked(invoke).mockClear();
  await act(async()=>{window.dispatchEvent(new MessageEvent("message",{source:frame.contentWindow,origin:"https://evil.example",data:{type:"converter-import-soundfont"}}));});
  expect(invoke).not.toHaveBeenCalled();
});
it('resets only the current background and allows an immediate save',async()=>{
  await act(async()=>{render(<Visualizer/>);});
  const frame=screen.getByTitle('Piano visualizer') as HTMLIFrameElement;
  const post=vi.spyOn(frame.contentWindow!,'postMessage');fireEvent.load(frame);
  openAppearance(frame);
  await act(async()=>{receive({payload:{revision:2,midi_filename:'song.mid',settings:{visualizer_style:'lumen',visualizer_hands:true,
    visualizer_scenes:{lumen:{keyboard:'sketch',notes:'supernova',direction:'rising',sheet:true,sheet_style:'sketch',sheet_hit_color:'#ff66cc',mode:'image',media_type:'image',media_url:'/visualizer-backgrounds/'+'a'.repeat(32)+'.png',dim:50,effect:'stars'},classic:{mode:'solid'}}}}});});
  expect(screen.queryByLabelText('Show hands')).toBeNull();
  showTab("Background");
  vi.mocked(invoke).mockClear();post.mockClear();
  fireEvent.click(screen.getByRole('button',{name:'Reset background'}));
  expect(post).toHaveBeenLastCalledWith(expect.objectContaining({type:'converter-appearance',settings:expect.objectContaining({
    visualizer_scenes:{lumen:{keyboard:'sketch',notes:'supernova',direction:'rising',sheet:true,sheet_style:'sketch',sheet_hit_color:'#ff66cc',mode:'theme'},classic:{mode:'solid'}}})}),location.origin);
  expect((screen.getByRole('button',{name:'Reset background'}) as HTMLButtonElement).disabled).toBe(true);
  expect(invoke).not.toHaveBeenCalled();
  await act(async()=>{fireEvent.click(screen.getByRole('button',{name:'Done'}));});
  expect(invoke).toHaveBeenCalledWith('converter_request',expect.objectContaining({body:expect.objectContaining({visualizer_scenes:{lumen:{keyboard:'sketch',notes:'supernova',direction:'rising',sheet:true,sheet_style:'sketch',sheet_hit_color:'#ff66cc',mode:'theme'},classic:{mode:'solid'}}})}));
});

it("shares saved hand revisions and requests a split copy using the real filename",async()=>{
  await act(async()=>{render(<Visualizer/>);});
  const frame=screen.getByTitle("Piano visualizer") as HTMLIFrameElement;
  const player=frame.contentWindow!;
  const post=vi.spyOn(player,"postMessage");
  fireEvent.load(frame);
  const filename="A melody so beautiful it doesn't feel real_lazymidi.mid";
  await act(async()=>{receive({payload:{revision:2,midi_filename:filename,settings:{}}});});
  expect(document.querySelector(".window-label")?.textContent).toBe("Visualizer · A melody so beautiful it doesn't feel real");
  const update={hash:"abc",revision:3};
  const send=(data:unknown,origin=location.origin)=>window.dispatchEvent(new MessageEvent("message",{source:player,origin,data}));
  const split={type:"converter-export-hands",filename};
  await act(async()=>{
    send(split,"https://other.example");
    send({type:"converter-hands-saved",...update});
  });
  expect(emit).toHaveBeenCalledWith("piano-hands-changed",update);
  expect(invoke).not.toHaveBeenCalledWith("converter_export",expect.anything());
  await act(async()=>{send(split);});
  expect(invoke).toHaveBeenCalledWith("converter_export",{id:filename,splitHands:true});
  const notify=vi.mocked(listen).mock.calls.find(([event])=>event==="piano-split-changed")![1];
  notify({id:1,event:"piano-split-changed",payload:update});
  expect(post).toHaveBeenCalledWith({type:"converter-hands-changed",...update},location.origin);
});
