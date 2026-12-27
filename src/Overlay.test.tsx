import {afterEach,beforeEach,expect,it,vi} from "vitest";
import {act,cleanup,fireEvent,render,screen,waitFor} from "@testing-library/react";
import {invoke} from "@tauri-apps/api/core";
import type {SheetContent} from "./converter-api";
import Overlay from "./Overlay";
import * as api from "./backend";

let scrollEvent:(event:{payload:number})=>void=()=>{};
let handsEvent:(event:{payload:{hash:string;revision:number}})=>void=()=>{};
let sheetEvent:(event:{payload:SheetContent})=>void=()=>{};
let loadingEvent:(event:{payload:{revision:number;working:boolean;error?:string}})=>void=()=>{};
vi.mock("@tauri-apps/api/core",()=>({invoke:vi.fn(),isTauri:()=>false}));
vi.mock("./PianoSheet",()=>({default:({content,active=true}:{content:{midi_filename:string};active?:boolean})=><div hidden={!active}>Piano score {content.midi_filename}</div>}));
vi.mock("@tauri-apps/api/event",()=>({listen:vi.fn(async(name,listener)=>{if(name==="piano-hands-changed")handsEvent=listener;if(name==="sheet-scroll")scrollEvent=listener;if(name==="sheet-content")sheetEvent=listener;if(name==="sheet-loading")loadingEvent=listener;return()=>{};})}));
beforeEach(()=>localStorage.clear());
afterEach(()=>{cleanup();vi.restoreAllMocks();vi.clearAllMocks();});

it("leaves page turns off for old views, moves a full page and releases both keys when disabled",async()=>{
  localStorage.setItem("lazymidi.sheet-view.v1",JSON.stringify({zoom:1.5}));
  const initial=api.initialState();
  vi.spyOn(api,"getState").mockResolvedValue(initial);
  let publish:(state:api.Snapshot)=>void=()=>{};
  vi.spyOn(api,"subscribe").mockImplementation(async listener=>{publish=listener;return()=>{};});
  const apply=async(enabled:boolean)=>act(async()=>{initial.state_sequence++;initial.settings.page_scroll={enabled,next:"PageDown",previous:"PageUp"};publish(api.clone(initial));});
  vi.mocked(invoke).mockImplementation(async cmd=>cmd==="get_sheet"?{text:Array(23).fill("abc").join("\n")}:undefined);
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  fireEvent.click(screen.getByText("View"));
  expect(screen.queryByText(/Page (Scroll|turn) shortcuts/i)).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("sheet_shortcuts",expect.anything());
  await apply(true);
  expect(invoke).toHaveBeenLastCalledWith("sheet_shortcuts",{keys:["PageDown","PageUp"]});
  const panel=document.querySelector<HTMLElement>(".sheet-scroll")!;
  Object.defineProperty(panel,"clientHeight",{value:400,configurable:true});
  panel.querySelectorAll(".sheet-line").forEach((line,i)=>{
    vi.spyOn(line,"getBoundingClientRect").mockImplementation(()=>new DOMRect(0,i*40-panel.scrollTop,100,40));
  });
  scrollEvent({payload:1});
  expect(panel.scrollTop).toBe(400);
  scrollEvent({payload:1});
  expect(panel.scrollTop).toBe(800);
  scrollEvent({payload:1});
  expect(panel.scrollTop).toBe(800);
  scrollEvent({payload:-1});
  expect(panel.scrollTop).toBe(400);
  scrollEvent({payload:-1});
  expect(panel.scrollTop).toBe(0);
  Object.defineProperty(panel,"clientHeight",{value:419});
  scrollEvent({payload:1});
  expect(panel.scrollTop).toBe(400);
  scrollEvent({payload:-1});
  expect(panel.scrollTop).toBe(0);
  await apply(false);
  expect(invoke).toHaveBeenLastCalledWith("sheet_shortcuts",{keys:[null,null]});
  scrollEvent({payload:1});
  expect(panel.scrollTop).toBe(0);
});
it("returns to the same notes with fractional row heights and pixel-rounded scrolling",async()=>{
  localStorage.setItem("lazymidi.sheet-view.v1",JSON.stringify({scrollEnabled:true,scrollDown:"PageDown",scrollUp:"PageUp"}));
  vi.mocked(invoke).mockImplementation(async cmd=>cmd==="get_sheet"?{text:Array(173).fill("a b c").join("\n")}:undefined);
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const panel=document.querySelector<HTMLElement>(".sheet-scroll")!;
  let y=0;
  Object.defineProperties(panel,{clientHeight:{value:699},scrollTop:{get:()=>y,set:(value:number)=>{y=Math.round(value);}}});
  const stride=33.296875;
  panel.querySelectorAll(".sheet-line").forEach((line,i)=>{
    vi.spyOn(line,"getBoundingClientRect").mockImplementation(()=>new DOMRect(0,12+i*stride-y,500,stride));
  });
  const pages=[0];
  for(let i=0;i<8;i++){
    scrollEvent({payload:1});
    expect(y).toBeGreaterThan(pages[i]+699-stride-1);
    expect(y).toBeLessThanOrEqual(pages[i]+700);
    pages.push(y);
  }
  for(const previous of pages.slice(0,-1).reverse()){
    scrollEvent({payload:-1});
    expect(y).toBe(previous);
  }
});

it("honors the Piano preference on open and during live settings updates without discarding the score",async()=>{
  const state=api.initialState();state.settings.show_converter=true;state.settings.show_piano_button=false;
  vi.spyOn(api,"getState").mockResolvedValue(state);
  let update:(state:api.Snapshot)=>void=()=>{};
  vi.spyOn(api,"subscribe").mockImplementation(async listener=>{update=listener;return()=>{};});
  vi.mocked(invoke).mockImplementation(async command=>command==="get_sheet"?{mode:"piano",revision:1,piano:{midi_filename:"Song.mid"}}:{});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect(await screen.findByText("Piano score Song.mid")).toBeTruthy();
  expect(document.querySelector('.window-label')?.textContent).toBe('Piano · Song');
  expect(screen.queryByRole("button",{name:"Piano"})).toBeNull();
  await act(async()=>{state.settings.show_piano_button=true;state.state_sequence++;update(api.clone(state));});
  expect(screen.getByRole("button",{name:"Piano"})).toBeTruthy();
  await act(async()=>{state.settings.show_piano_button=false;state.state_sequence++;update(api.clone(state));});
  expect(screen.queryByRole("button",{name:"Piano"})).toBeNull();
  expect(screen.getByText("Piano score Song.mid")).toBeTruthy();
});

it("switches formats in the same viewer and rejects an older QWERTY reply",async()=>{
  const state=api.initialState();state.settings.show_converter=true;
  vi.spyOn(api,"getState").mockResolvedValue(state);
  const source={midi_filename:"Song_transkun.mid",settings:{transpose_mode:"manual"},line_chord_map:[0]};
  const qwerty={text:"[etu]",source,revision:10};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_sheet")return qwerty;
    if(command==="generate_sheet")return (args as {pianoOptions?:object}).pianoOptions?
      {mode:"piano",revision:11,piano:{midi_filename:source.midi_filename,qwerty_settings:source.settings}}:{...qwerty,revision:12};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect(document.querySelector('.window-label')?.textContent).toBe('QWERTY · Song');
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Piano"}));});
  const pianoNode=await screen.findByText("Piano score Song_transkun.mid");
  expect(document.querySelector('.window-label')?.textContent).toBe('Piano · Song');
  await act(async()=>{sheetEvent({payload:qwerty});});
  expect(screen.getByText("Piano score Song_transkun.mid")).toBeTruthy();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"QWERTY"}));});
  expect(invoke).toHaveBeenLastCalledWith("generate_sheet",{midiFilename:source.midi_filename,settings:{...source.settings,regular_grouping:{quantize:35,sequential_quantizes:false}},expectedRevision:11});
  expect(document.querySelector('.window-label')?.textContent).toBe('QWERTY · Song');
  expect(screen.getByLabelText("Piano sheet").textContent).toContain("[etu]");
  expect(pianoNode.isConnected).toBe(true);
  expect(pianoNode.hidden).toBe(true);
  expect(invoke).not.toHaveBeenCalledWith("open_overlay",expect.anything());
  await act(async()=>{sheetEvent({payload:{text:'Imported sheet',revision:13}});});
  expect(document.querySelector('.window-label')?.textContent).toBe('QWERTY');
});

it("restores sheet appearance and native Stay on top after closing and reopening",async()=>{
  vi.mocked(invoke).mockImplementation(async command=>command==="get_sheet"?{text:"[etu]"}:{});
  const first=render(<Overlay kind="sheet"/>);
  await screen.findByLabelText("Piano sheet");
  fireEvent.click(screen.getByText("View",{exact:true}));
  fireEvent.change(screen.getByLabelText("Sheet opacity"),{target:{value:"0.6"}});
  fireEvent.change(screen.getByLabelText("Sheet zoom"),{target:{value:"1.5"}});
  fireEvent.click(screen.getByLabelText("Colors"));
  fireEvent.click(screen.getByLabelText("Center"));
  await act(async()=>{fireEvent.click(screen.getByLabelText("Stay on top"));});
  first.unmount();vi.mocked(invoke).mockClear();
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect((screen.getByLabelText("Sheet opacity") as HTMLInputElement).value).toBe("0.6");
  expect((screen.getByLabelText("Sheet zoom") as HTMLInputElement).value).toBe("1.5");
  expect((screen.getByLabelText("Colors") as HTMLInputElement).checked).toBe(false);
  expect((screen.getByLabelText("Center") as HTMLInputElement).checked).toBe(true);
  expect((screen.getByLabelText("Stay on top") as HTMLInputElement).checked).toBe(false);
  expect(invoke).toHaveBeenCalledWith("overlay_options",{kind:"sheet",top:false});
});

it("unlocks a replacement sheet and ignores superseded loading events",async()=>{
  vi.mocked(invoke).mockImplementation(async command=>command==="get_sheet"?{text:"First",revision:1}:{});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const format=screen.getByRole("button",{name:"QWERTY"}) as HTMLButtonElement;
  await act(async()=>{loadingEvent({payload:{revision:2,working:true}});});
  expect(format.disabled).toBe(true);
  expect(screen.getByRole("status").parentElement).toBe(screen.getByRole("group",{name:"Sheet format"}));
  await act(async()=>{sheetEvent({payload:{text:"Replacement",revision:3}});});
  expect(format.disabled).toBe(false);
  await act(async()=>{
    loadingEvent({payload:{revision:2,working:false,error:"Superseded"}});
    loadingEvent({payload:{revision:3,working:true}});
  });
  expect(format.disabled).toBe(false);
  expect(screen.queryByRole("alert")).toBeNull();
  await act(async()=>{loadingEvent({payload:{revision:4,working:true}});});
  expect(format.disabled).toBe(true);
  await act(async()=>{loadingEvent({payload:{revision:4,working:false,error:"Cannot generate"}});});
  expect(format.disabled).toBe(false);
  expect(screen.getByRole("alert").textContent).toBe("Cannot generate");
});

it("validates saved view settings without discarding valid fields",async()=>{
  localStorage.setItem("lazymidi.sheet-view.v1",JSON.stringify({opacity:0,zoom:"2",top:false,colored:"false",centered:true}));
  vi.mocked(invoke).mockResolvedValue({text:""});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect((screen.getByLabelText("Sheet opacity") as HTMLInputElement).value).toBe("1");
  expect((screen.getByLabelText("Sheet zoom") as HTMLInputElement).value).toBe("1");
  expect((screen.getByLabelText("Colors") as HTMLInputElement).checked).toBe(true);
  expect((screen.getByLabelText("Center") as HTMLInputElement).checked).toBe(true);
  expect(invoke).toHaveBeenCalledWith("overlay_options",{kind:"sheet",top:false});
});

it("keeps sheet controls working and reports unavailable preference storage",async()=>{
  vi.spyOn(Storage.prototype,"getItem").mockImplementation(()=>{throw new Error("Blocked");});
  vi.spyOn(Storage.prototype,"setItem").mockImplementation(()=>{throw new Error("Blocked");});
  vi.mocked(invoke).mockResolvedValue({text:""});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  fireEvent.change(screen.getByLabelText("Sheet zoom"),{target:{value:"1.5"}});
  expect((screen.getByLabelText("Sheet zoom") as HTMLInputElement).value).toBe("1.5");
  expect(screen.getByRole("alert").textContent).toBe("Could not save sheet view settings.");
});

it("shows the signed target during detection without fetching the sheet",async()=>{
  const state=api.initialState();
  state.settings.detect_transposition=true;
  const profile=state.settings.profiles.find(p=>p.id===state.settings.selected_profile)!;
  profile.transpose.sequence=[9,-3];
  Object.assign(state.transpose,{armed:true,busy:true,detecting:true,selected:1,current:null,target:-3});
  vi.spyOn(api,"getState").mockResolvedValue(state);
  await act(async()=>{render(<Overlay kind="monitor"/>);});
  expect(screen.getByTitle("Target transposition").textContent).toBe("-3");
  const command=vi.spyOn(api,"command").mockResolvedValue(state);
  await act(async()=>{
    for(const name of ["Next","Next","Previous"])fireEvent.click(screen.getByRole("button",{name}));
  });
  expect(command.mock.calls.map(([cmd])=>cmd.action)).toEqual(["next","next","previous"]);
  expect(vi.mocked(invoke).mock.calls.some(([name])=>name==="get_sheet")).toBe(false);
});

it("keeps the monitor quiet when automatic detection is paused",async()=>{
  vi.mocked(invoke).mockResolvedValue({text:""});
  const state=api.initialState();
  state.settings.detect_transposition=true;
  state.transpose.error="Unreadable";
  vi.spyOn(api,"getState").mockResolvedValue(state);
  await act(async()=>{render(<Overlay kind="monitor"/>);});
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button",{name:"Resume"})).toBeNull();
});

it("shows only the centered performance controls below monitor values and clears old errors",async()=>{
  vi.mocked(invoke).mockResolvedValue({text:""});
  const state=api.initialState();state.settings.profiles.find(p=>p.id===state.settings.selected_profile)!.transpose={...api.defaultTranspose(),sequence:[4,-3],up:82,down:81};
  vi.spyOn(api,"getState").mockResolvedValue(state);
  state.transpose.current=0;state.transpose.armed=true;
  let fail=true;const command=vi.spyOn(api,"command").mockImplementation(async ()=>{
    if(fail)throw new Error("Old setup error");
    state.state_sequence++;return api.clone(state);
  });
  await act(async()=>{render(<Overlay kind="monitor"/>);});
  expect([...document.querySelectorAll(".monitor-controls button")].map(b=>b.textContent)).toEqual(["Previous","Next"]);
  expect(screen.queryByRole("status")).toBeNull();expect(screen.queryByText("Ready")).toBeNull();
  expect(screen.queryByRole("button",{name:"Confirm & Resume"})).toBeNull();expect(screen.queryByLabelText("Current game value")).toBeNull();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Next"}));});expect(screen.getByRole("alert").textContent).toContain("Old setup error");
  fail=false;await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Previous"}));});
  expect(command).toHaveBeenCalledWith({type:"transpose",action:"previous"});
  expect(screen.queryByRole("button",{name:"Pause"})).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps a newly sent sheet when the initial get_sheet reply arrives late",async()=>{
  let finish:(value:unknown)=>void=()=>{};
  vi.mocked(invoke).mockImplementation(command=>command==="get_sheet"?new Promise(resolve=>{finish=resolve;}):Promise.resolve());
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  await act(async()=>{sheetEvent({payload:{text:"New sheet"}});finish({text:"Old sheet"});});
  expect(screen.getByLabelText("Piano sheet").textContent).toBe("New sheet");
  expect(screen.getByLabelText("Piano sheet").textContent).not.toContain("Old sheet");
});

it("loads the latest startup sheet even when an older event arrives first",async()=>{
  let finish:(value:SheetContent)=>void=()=>{};
  vi.mocked(invoke).mockImplementation(command=>command==="get_sheet"?new Promise(resolve=>{finish=resolve;}):Promise.resolve());
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  await act(async()=>{
    sheetEvent({payload:{text:"Previous song",revision:8}});
    finish({text:"Requested song",revision:9});
  });
  expect(screen.getByLabelText("Piano sheet").textContent).toBe("Requested song");
  await act(async()=>{sheetEvent({payload:{text:"Delayed previous song",revision:7}});});
  expect(screen.getByLabelText("Piano sheet").textContent).toBe("Requested song");
});

it("colors floating sheets and applies the native stay-on-top control",async()=>{
  vi.mocked(invoke).mockImplementation(async command=>command==="get_sheet"?{text:"Transpose by: -2\n[etu] - :1"}:{});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect(screen.getByLabelText("Piano sheet").querySelector(".sheet-extended")?.textContent).toBe(":1");
  const view=screen.getByText("View",{exact:true}).closest("details")!;
  expect(view.open).toBe(false);
  for(const name of ["Stay on top","Colors","Center","Sheet zoom","Sheet opacity"])expect(screen.getByLabelText(name).closest("details")).toBe(view);
  for(const name of ["Open","Copy","Transposer"])expect(screen.getByRole("button",{name})).toBeTruthy();
  expect(screen.getByRole("combobox",{name:"Transpose mode"})).toBeTruthy();
  fireEvent.click(screen.getByText("View",{exact:true}));
  expect(view.open).toBe(true);
  expect((screen.getByLabelText("Stay on top") as HTMLInputElement).checked).toBe(true);
  fireEvent.click(screen.getByLabelText("Stay on top"));
  await waitFor(()=>expect(invoke).toHaveBeenCalledWith("overlay_options",{kind:"sheet",top:false}));
  fireEvent.click(screen.getByLabelText("Colors"));
  expect(screen.getByLabelText("Piano sheet").querySelector(".sheet-chord")).toBeNull();
  fireEvent.click(screen.getByLabelText("Center"));
  expect(screen.getByLabelText("Piano sheet").classList.contains("sheet-centered")).toBe(true);
  fireEvent.change(screen.getByLabelText("Sheet zoom"),{target:{value:"1.5"}});
  expect(screen.getByLabelText("Piano sheet").style.fontSize).toBe("27px");
  fireEvent.keyDown(screen.getByText("View",{exact:true}),{key:"Escape"});
  expect(view.open).toBe(false);
  expect(document.activeElement).toBe(screen.getByText("View",{exact:true}));
  expect(screen.queryByLabelText("Click through")).toBeNull();
  expect((screen.getByLabelText("Transpose mode") as HTMLSelectElement).disabled).toBe(true);
  expect(screen.queryByText("Tempo colors")).toBeNull();
  expect(screen.queryByRole("button",{name:"Copy Transposes"})).toBeNull();
  const send=vi.spyOn(api,"sendTransposeSequence").mockResolvedValue(api.initialState());
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Transposer"}));});
  expect(send).toHaveBeenCalledWith([-2]);
});

it("disables both step controls until Up and Down are configured",async()=>{
  vi.mocked(invoke).mockResolvedValue({text:""});vi.spyOn(api,"getState").mockResolvedValue(api.initialState());
  await act(async()=>{render(<Overlay kind="monitor"/>);});
  for(const name of ["Previous","Next"])
    expect(screen.getByRole<HTMLButtonElement>("button",{name}).disabled).toBe(true);
});

it.each([
  ["multi","Transpose by: 4\na\nTranspose by: -3 (-7)\nb\nTranspose by: -3 (+0)\nc\nTranspose by: 2 (+5)\nd"],
  ["manual","Transpose by: 4\na\nTranspose by: -3\nb\nTranspose by: -3\nc\nTranspose by: 2\nd"],
])("copies and sends %s headings as absolute targets in order",async(transpose_mode,text)=>{
  vi.mocked(invoke).mockResolvedValue({text,source:{midi_filename:"test.mid",settings:{transpose_mode},line_chord_map:[]}});
  const send=vi.spyOn(api,"sendTransposeSequence").mockResolvedValue(api.initialState());
  const writeText=vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator,"clipboard",{configurable:true,value:{writeText}});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const copy=screen.getByRole("button",{name:"Copy Transposes"});
  expect(copy.previousElementSibling).toBe(screen.getByRole("combobox",{name:"Transpose mode"}));
  fireEvent.click(copy);
  expect(writeText).toHaveBeenCalledWith("4 -3 -3 2");
  expect(send).not.toHaveBeenCalled();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Transposer"}));});
  expect(screen.queryByRole("alert")).toBeNull();
  expect(send).toHaveBeenCalledWith([4,-3,-3,2]);
});

it("regenerates floating modes and commits inline game values with opposite pitch signs",async()=>{
  let sheet:SheetContent={text:"Transpose by: 3\n[etu]\nr",revision:1,source:{midi_filename:"test.mid",settings:{transpose_mode:"auto",manual_transpose_points:[{chord:0,value:-3}]},line_chord_map:[0,0,2]}};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_sheet")return sheet;
    if(command==="generate_sheet"){const a=args as {settings:Record<string,unknown>};sheet={...sheet,revision:(sheet.revision??0)+1,source:{...sheet.source!,manual_token:"current",settings:a.settings}};return sheet;}
    return {};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const scroller=document.querySelector<HTMLDivElement>(".sheet-scroll")!;
  scroller.scrollTop=420;
  await act(async()=>{fireEvent.change(screen.getByLabelText("Transpose mode"),{target:{value:"manual"}});});
  expect(scroller.scrollTop).toBe(420);
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:"test.mid",expectedRevision:1,settings:expect.objectContaining({transpose_mode:"manual"})}));
  const field=screen.getByLabelText("Game transpose at chord 0");
  field.focus();
  fireEvent.change(field,{target:{value:"-1"}});
  fireEvent.change(field,{target:{value:"-5"}});
  await waitFor(()=>expect(invoke).toHaveBeenLastCalledWith("generate_sheet",expect.objectContaining({settings:expect.objectContaining({manual_transpose_points:[{chord:0,value:5}]})})));
  expect(document.activeElement).toBe(field);
  expect(vi.mocked(invoke).mock.calls.filter(([cmd])=>cmd==="generate_sheet")).toHaveLength(2);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Add transpose at chord 2"}));});
  expect(invoke).toHaveBeenLastCalledWith("generate_sheet",expect.objectContaining({manualEdit:"current",settings:expect.objectContaining({manual_transpose_points:[{chord:0,value:5},{chord:2,value:5}]})}));
});
it("keeps the last valid floating sheet and mode on failed regeneration",async()=>{
  vi.mocked(invoke).mockImplementation(async command=>{
    if(command==="get_sheet")return {text:"Valid sheet",revision:1,source:{midi_filename:"test.mid",settings:{transpose_mode:"auto"},line_chord_map:[0]}};
    if(command==="generate_sheet")throw new Error("MIDI missing");
    return {};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  await act(async()=>{fireEvent.change(screen.getByLabelText("Transpose mode"),{target:{value:"multi"}});});
  expect(screen.getByLabelText("Piano sheet").textContent).toBe("Valid sheet");
  expect((screen.getByLabelText("Transpose mode") as HTMLSelectElement).value).toBe("auto");
  expect(screen.getByRole("alert").textContent).toContain("MIDI missing");
});
it("removes an explicit manual transpose and lets opacity reach both endpoints",async()=>{
  let sheet:SheetContent={text:"Transpose by: 0\na\nTranspose by: -3\nb",revision:1,source:{midi_filename:"test.mid",manual_token:"current",settings:{transpose_mode:"manual",manual_transpose_points:[{chord:2,value:3}]},line_chord_map:[0,0,2,2]}};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_sheet")return sheet;
    if(command==="generate_sheet"){const a=args as {settings:Record<string,unknown>};sheet={...sheet,text:"Transpose by: 0\na\nb",revision:2,source:{...sheet.source!,settings:a.settings},};return sheet;}
    return {};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const remove=screen.getByRole("button",{name:"Remove transpose at chord 2"});
  expect(remove.className).toBe("sheet-point-action");
  await act(async()=>{fireEvent.click(remove);});
  expect(invoke).toHaveBeenLastCalledWith("generate_sheet",expect.objectContaining({settings:expect.objectContaining({manual_transpose_points:[]})}));
  expect(screen.queryByRole("button",{name:"Remove transpose at chord 2"})).toBeNull();
  fireEvent.click(screen.getByText("View",{exact:true}));
  const opacity=screen.getByLabelText("Sheet opacity") as HTMLInputElement;
  fireEvent.change(opacity,{target:{value:"0.2"}});expect(opacity.closest(".overlay")?.getAttribute("style")).toContain("opacity: 0.2");
  fireEvent.change(opacity,{target:{value:"1"}});expect(opacity.closest(".overlay")?.getAttribute("style")).toContain("opacity: 1");
});

it("keeps image-sheet zoom and native window options in View",async()=>{
  vi.mocked(invoke).mockResolvedValue({image:"data:image/png;base64,iVBORw0KGgo="});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect((screen.getByRole("button",{name:"Copy"}) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("button",{name:"Transposer"}) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByLabelText("Sheet zoom").closest("details")?.open).toBe(false);
  fireEvent.click(screen.getByText("View",{exact:true}));
  expect((screen.getByRole("checkbox",{name:"Colors"}) as HTMLInputElement).disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Sheet zoom"),{target:{value:"2"}});
  expect(screen.getByAltText("Piano sheet").style.width).toBe("200%");
});

it("applies ranges to an imported text sheet and reports octave changes",async()=>{
  const sheet:SheetContent={text:"1 [2@]",revision:6,sheets_filename:"song.txt",line_chord_spans:[[{chord:0,start:0,end:1},{chord:1,start:2,end:6}]]};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_sheet")return sheet;
    if(command==="transpose_imported_sheet"&&(args as {action?:string})?.action==="manual")return {sheet:{...sheet,original_text:sheet.text,revision:7},folded:0};
    if(command==="transpose_imported_sheet")return {sheet:{...sheet,original_text:sheet.text,text:"Transpose by: 4\n:1 [1!]",revision:8,line_chord_spans:[[],[{chord:0,start:0,end:2},{chord:1,start:3,end:7}]]},folded:1};
    return {};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  await act(async()=>{fireEvent.change(screen.getByLabelText("Transpose mode"),{target:{value:"manual"}});});
  fireEvent.click(screen.getByRole("button",{name:"Chord 1: 1"}));
  fireEvent.click(screen.getByRole("button",{name:"Chord 2: [2@]"}));
  fireEvent.change(screen.getByLabelText("Game transpose"),{target:{value:"4"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Apply"}));});
  expect(invoke).toHaveBeenCalledWith("transpose_imported_sheet",{first:0,last:1,value:4,expectedRevision:7});
  expect(screen.getByText("Moved 1 note by octaves to fit the playable range.")).toBeTruthy();
  expect(screen.getByLabelText("Piano sheet").textContent).toBe("Transpose by: 4\n:1 [1!]");
});

it("applies a bounded MIDI range and clears selection when the displayed revision changes",async()=>{
  const sheet:SheetContent={text:"[12] - 3 4",revision:14,line_chord_spans:[[{chord:0,start:0,end:4},{chord:1,start:7,end:8},{chord:2,start:9,end:10}]],source:{
    midi_filename:"original.mid",manual_token:"current",settings:{transpose_mode:"manual",manual_transpose_points:[{chord:0,value:-2}]},line_chord_map:[0],
  }};
  vi.mocked(invoke).mockImplementation(async command=>{
    if(command==="get_sheet")return sheet;
    if(command==="generate_sheet")throw new Error("Sheet changed");
    return {};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const pick=screen.getByRole("button",{name:"Chord 2: 3"});
  fireEvent.click(pick);
  fireEvent.click(pick);
  fireEvent.change(screen.getByLabelText("Game transpose"),{target:{value:"4"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Apply"}));});
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({
    midiFilename:"original.mid",expectedRevision:14,
    settings:expect.objectContaining({manual_transpose_points:[{chord:0,value:-2},{chord:1,value:-4},{chord:2,value:-2}]}),
  }));
  expect(screen.getByRole("button",{name:"Apply"})).toBeTruthy();
  await act(async()=>sheetEvent({payload:{text:"Other",revision:15}}));
  expect(screen.queryByRole("button",{name:"Apply"})).toBeNull();
});

it("switches between original and saved VP text and asks before resetting the manual version",async()=>{
  const ask=vi.spyOn(api,"ask").mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  const initial={text:"1",revision:1,line_chord_spans:[[{chord:0,start:0,end:1}]]};
  let revision=1;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="get_sheet")return initial;
    if(command==="transpose_imported_sheet"){
      const {action,expectedRevision}=args as {action:string;expectedRevision:number};
      expect(expectedRevision).toBe(revision);
      return {sheet:{...initial,revision:++revision,original_text:action==="original"?null:"1",text:action==="manual"?"2":"1"},folded:0};
    }
    return {};
  });
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  const switchMode=(value:string)=>act(async()=>{fireEvent.change(screen.getByLabelText("Transpose mode"),{target:{value}});});
  const text=()=>screen.getByLabelText("Piano sheet").textContent;
  expect(text()).toBe("1");
  await switchMode("manual");
  expect(text()).toBe("2");
  await switchMode("none");
  expect(text()).toBe("1");
  await switchMode("manual");
  const reset=screen.getByRole("button",{name:"Reset manual transposes"});
  await act(async()=>{fireEvent.click(reset);});
  expect(text()).toBe("2");
  await act(async()=>{fireEvent.click(reset);});
  expect(text()).toBe("1");
  expect(ask).toHaveBeenCalledTimes(2);
  expect(screen.getByLabelText<HTMLSelectElement>("Transpose mode").value).toBe("manual");
  expect(invoke).toHaveBeenCalledWith("transpose_imported_sheet",{action:"reset",expectedRevision:4});
});

it("keeps transpose key pulses from scrolling a clicked sheet while following",async()=>{
  const state=api.initialState();
  const config=state.settings.profiles.find(p=>p.id===state.settings.selected_profile)!.transpose;
  Object.assign(config,{up:82,down:81,sequence:[0,4]});
  state.transpose.armed=true;
  let update:(state:api.Snapshot)=>void=()=>{};
  vi.spyOn(api,"getState").mockImplementation(async()=>api.clone(state));
  vi.spyOn(api,"subscribe").mockImplementation(async listener=>{update=listener;return()=>{};});
  vi.mocked(invoke).mockImplementation(async command=>command==="get_sheet"?{text:"Transpose by: 0\na\nTranspose by: 4\nb",revision:1}:{});
  const view=render(<Overlay kind="sheet"/>);
  const sheet=await screen.findByLabelText("Piano sheet");
  fireEvent.click(sheet);
  const key=(code:string,target:HTMLElement=document.body)=>fireEvent.keyDown(target,{code,key:code});
  expect(key("ArrowUp")).toBe(false);
  expect(key("ArrowDown",sheet)).toBe(false);
  expect(key("PageDown")).toBe(true);
  expect(key("Tab")).toBe(true);
  expect(fireEvent.wheel(sheet,{deltaY:100})).toBe(true);
  const publish=async()=>{state.state_sequence++;await act(async()=>update(api.clone(state)));};
  config.up=75;config.down=78;
  await publish();
  expect(key("ArrowUp")).toBe(true);
  expect(key("PageDown")).toBe(false);
  state.transpose.armed=false;
  await publish();
  expect(key("PageDown")).toBe(true);
  state.transpose.armed=true;
  await publish();
  fireEvent.click(screen.getByLabelText("Follow Transposer"));
  expect(key("PageDown")).toBe(true);
  fireEvent.click(screen.getByLabelText("Follow Transposer"));
  view.unmount();
  expect(key("PageDown")).toBe(true);
});

it("follows matching transpose steps by index and remembers when follow is off",async()=>{
  const state=api.initialState();
  state.settings.show_transposer=true;
  const config=state.settings.profiles.find(p=>p.id===state.settings.selected_profile)!.transpose;
  config.sequence=[0,3,3];
  let update:(state:api.Snapshot)=>void=()=>{};
  vi.spyOn(api,"getState").mockImplementation(async()=>api.clone(state));
  vi.spyOn(api,"subscribe").mockImplementation(async listener=>{update=listener;return()=>{};});
  vi.mocked(invoke).mockImplementation(async command=>command==="get_sheet"?{text:"Transpose by: 0\na\nTranspose by: 3\nb\nTranspose by: 3\nc",revision:9}:{});
  vi.spyOn(HTMLElement.prototype,"getBoundingClientRect").mockImplementation(function(this:HTMLElement){
    return {top:Number(this.dataset.sheetLine??0)*100-(this.closest(".sheet-scroll")===this?0:this.closest(".sheet-scroll")?.scrollTop??0)} as DOMRect;
  });
  const first=render(<Overlay kind="sheet"/>);
  await screen.findByLabelText("Piano sheet");
  const scroll=document.querySelector<HTMLElement>(".sheet-scroll")!;
  const step=async(selected:number,target:number|null=null)=>{
    Object.assign(state.transpose,{selected,target,busy:target!=null,current:target==null?config.sequence[selected]:1});
    state.state_sequence++;await act(async()=>update(api.clone(state)));
  };
  scroll.scrollTop=65;
  await step(1);
  expect(scroll.scrollTop).toBe(65);
  expect(scroll.querySelector("[aria-current=step]")).toBeNull();
  state.transpose.armed=true;
  await step(1,3);
  expect(scroll.scrollTop).toBe(200);
  scroll.scrollTop=260;
  await step(1);
  expect(scroll.scrollTop).toBe(260);
  await step(2);
  expect(scroll.scrollTop).toBe(400);
  expect(scroll.querySelector("[aria-current=step]")?.getAttribute("data-sheet-line")).toBe("4");
  await step(1);
  expect(scroll.scrollTop).toBe(200);
  // Reading ahead, even to the bottom, must not suppress the next step.
  Object.defineProperties(scroll,{scrollHeight:{value:1200},clientHeight:{value:300}});
  scroll.scrollTop=scroll.scrollHeight-scroll.clientHeight;
  await step(1);
  expect(scroll.scrollTop).toBe(900);
  await step(2);
  expect(scroll.scrollTop).toBe(400);
  expect(scroll.querySelector("[aria-current=step]")?.getAttribute("data-sheet-line")).toBe("4");
  scroll.scrollTop=900;
  fireEvent(window,new Event("resize"));
  expect(scroll.scrollTop).toBe(400);
  scroll.scrollTop=900;
  fireEvent.change(screen.getByLabelText("Sheet zoom"),{target:{value:"1.5"}});
  expect(scroll.scrollTop).toBe(400);
  await step(0);
  expect(scroll.scrollTop).toBe(0);
  scroll.scrollTop=900;
  await step(1,3);
  expect(scroll.scrollTop).toBe(200);
  await step(0);
  config.sequence=[0,3,4];
  await step(1);
  expect(scroll.scrollTop).toBe(0);
  expect(scroll.querySelector("[aria-current=step]")).toBeNull();
  config.sequence=[0,3,3];
  fireEvent.click(screen.getByText("View",{exact:true}));
  const checkbox=screen.getByLabelText<HTMLInputElement>("Follow Transposer");
  expect(checkbox.checked).toBe(true);
  fireEvent.click(checkbox);
  await step(2);
  fireEvent(window,new Event("resize"));
  expect(scroll.scrollTop).toBe(0);
  first.unmount();
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect(screen.getByLabelText<HTMLInputElement>("Follow Transposer").checked).toBe(false);
});

it("updates only the corrected score, preserving tracks, rhythm and the real file ID",async()=>{
  vi.spyOn(api,"getState").mockResolvedValue(api.initialState());
  vi.spyOn(api,"subscribe").mockResolvedValue(()=>{});
  const name="A melody so beautiful it doesn't feel real_lazymidi.mid";
  const piano={midi_filename:name,hands:{hash:"song",revision:3},track_ids:["1:2"],rhythm:"fine"};
  vi.mocked(invoke).mockImplementation(async cmd=>cmd==="get_sheet"?{mode:"piano",revision:7,piano}:
    {mode:"piano",revision:8,piano:{...piano,hands:{hash:"song",revision:4}}});
  await act(async()=>{render(<Overlay kind="sheet"/>);});
  expect(document.querySelector(".window-label")?.textContent).toBe("Piano · A melody so beautiful it doesn't feel real");
  const notify=(hash:string,revision:number)=>act(async()=>handsEvent({payload:{hash,revision}}));
  await notify("other",4);
  await notify("song",3);
  expect(invoke).not.toHaveBeenCalledWith("generate_sheet",expect.anything());
  await notify("song",4);
  await notify("song",4);
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:name,expectedRevision:7,pianoOptions:{track_ids:["1:2"],rhythm:"fine"}}));
  expect(vi.mocked(invoke).mock.calls.filter(([cmd])=>cmd==="generate_sheet")).toHaveLength(1);
});
