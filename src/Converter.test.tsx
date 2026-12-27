import {afterEach,beforeEach,expect,it,vi} from "vitest";
import {act,cleanup,fireEvent,render,screen,waitFor,within} from "@testing-library/react";
import {invoke} from "@tauri-apps/api/core";
import {WebviewWindow} from "@tauri-apps/api/webviewWindow";
import Converter from "./Converter";
import {thumbnailSrc} from "./ConverterPreviews";

it("applies a preview range to the displayed generated revision",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let revision=20;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command!=="generate_sheet")return original(command,args);
    const request=args as {midiFilename:string;settings:Record<string,unknown>};
    return {text:"a [sd] f",revision:++revision,source:{midi_filename:request.midiFilename,manual_token:"song-v"+revision,settings:request.settings,line_chord_map:[0]},
      line_chord_spans:[[{chord:0,start:0,end:1},{chord:1,start:2,end:6},{chord:2,start:7,end:8}]]};
  });
  const onError=vi.fn();
  await act(async()=>{render(<Converter active onError={onError}/>);});
  await waitForConverter();
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"test.mid"}});
  fireEvent.click(screen.getByRole("button",{name:"Manual"}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Generate"}));});
  const chord=screen.getByRole("button",{name:"Chord 2: [sd]"});
  fireEvent.click(chord);
  fireEvent.click(chord);
  fireEvent.change(screen.getByLabelText("Game transpose",{exact:true,selector:".sheet-range-tools input"}),{target:{value:"2"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Apply"}));});
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({
    midiFilename:"test.mid",expectedRevision:21,manualEdit:"song-v21",
    settings:expect.objectContaining({manual_transpose_points:[{chord:1,value:-2},{chord:2,value:0}]}),
  }));
  fireEvent.change(screen.getByLabelText("Game transpose at chord 1"),{target:{value:"-12"}});
  await waitFor(()=>expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({
    expectedRevision:22,manualEdit:"song-v22",settings:expect.objectContaining({manual_transpose_points:[{chord:1,value:12},{chord:2,value:0}]}),
  })));
  expect(onError).not.toHaveBeenCalled();
});

vi.mock("@tauri-apps/api/core",()=>({invoke:vi.fn(),convertFileSrc:(p:string)=>`http://converter.localhost/${p}`,isTauri:()=>true}));
vi.mock("./backend",async()=>({...await vi.importActual<typeof import("./backend")>("./backend"),whilePaused:async(action:()=>Promise<unknown>)=>action(),ask:async()=>true}));
vi.mock("@tauri-apps/api/event",()=>({listen:vi.fn(async()=>()=>{})}));
vi.mock("@tauri-apps/api/webviewWindow",()=>({WebviewWindow:{getByLabel:vi.fn()}}));
const file={filename:"test.mid",video_title:"Test piano",time_str:"Today",file_size:100,source_type:"midi"};
const nativeStatus=(devices:string[]=["cpu"],status:Record<string,unknown>={},downloader:{version:string;channel:string}|null={version:"2026.10.01",channel:"stable"})=>({
  status:{running:true,installing:false,phase:null,received:0,total:0,error:null,...status},
  components:{devices,downloader,javascript:null},variants:["cpu","cuda"],version:"2.0",platform:"windows-x86_64"
});
beforeEach(()=>{
  vi.mocked(WebviewWindow.getByLabel).mockResolvedValue(null);
  let revision=0;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status")return nativeStatus() as never;
    if(command==="manual_transposes")return {token:"file",settings:{}};
    if(command==="generate_sheet"){const a=args as {midiFilename:string;settings:Record<string,unknown>};return {text:"[etu]",sheets_filename:"test_sheets.txt",revision:++revision,source:{midi_filename:a.midiFilename,manual_token:a.settings.transpose_mode==="manual"?"file-v"+revision:undefined,settings:a.settings,line_chord_map:[0]}};}
    const path=(args as {path?:string})?.path;
    if(path==="/api/midi-files")return {midi_files:[file]} as never;
    if(path?.startsWith("/api/history"))return [] as never;
    if(path==="/api/settings")return {} as never;
    if(path==="/api/convert-to-sheets")return {sheet_text:"[etu]",sheets_filename:"test_sheets.txt",line_chord_map:[0]} as never;
    return {status:"ok"} as never;
  });
});
afterEach(()=>{cleanup();vi.clearAllMocks();});
const localFile=()=>fireEvent.click(screen.getByRole("button",{name:"Local file"}));
const waitForConverter=()=>{localFile();return waitFor(()=>expect((screen.getByRole("button",{name:"Choose audio or video"}) as HTMLButtonElement).disabled).toBe(false));};
it("opens Convert with Media link first and selected",async()=>{
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  const buttons=within(screen.getByRole("group",{name:"Conversion source"})).getAllByRole("button");
  expect(buttons.map(b=>b.textContent)).toEqual(["Media link","Local file"]);
  expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByLabelText("Media link")).toBeTruthy();
});
function advancedOptions(){
  const summary=screen.getByText("Advanced options");
  const details=summary.closest("details")!;
  if(!details.open)fireEvent.click(summary);
  return within(details);
}
it("keeps library actions as Sheet, Export and Delete regardless of the Piano setting",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_pick")return {task_id:"test-job"};
    if((args as {path?:string})?.path==="/api/status/test-job")return {status:"completed",midi_name:file.filename};
    return original(command,args);
  });
  const onError=vi.fn();const view=render(<Converter active onError={onError}/>);
  await waitForConverter();
  expect(screen.queryByText("Ready")).toBeNull();
  expect(screen.getAllByRole("button",{name:"Piano"})).toHaveLength(1);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Choose audio or video"}));});
  await screen.findByRole("heading",{name:"MIDI ready"});
  expect(screen.getAllByRole("button",{name:"Piano"})).toHaveLength(2);
  view.rerender(<Converter active showPiano={false} onError={onError}/>);
  expect(screen.queryByRole("button",{name:"Piano"})).toBeNull();
  expect(screen.getAllByRole("button",{name:"QWERTY"})).toHaveLength(2);
  expect(screen.getByRole("button",{name:"Preview piano"})).toBeTruthy();
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  expect(screen.queryByRole("button",{name:"Piano"})).toBeNull();
  expect(screen.getByRole("button",{name:"Sheet"})).toBeTruthy();
  expect(screen.queryByRole("button",{name:"QWERTY"})).toBeNull();
  const actions=screen.getByRole("article").querySelector(".song-card-actions")!;
  expect([...actions.querySelectorAll("button")].map(b=>b.textContent)).toEqual(["Sheet","Export","×"]);
  fireEvent.change(screen.getByRole("textbox",{name:"Search library"}),{target:{value:"Test"}});
  view.rerender(<Converter active onError={onError}/>);
  expect(screen.queryByRole("button",{name:"Piano"})).toBeNull();
  expect(screen.getByRole("button",{name:"Sheet"})).toBeTruthy();
  expect((screen.getByRole("textbox",{name:"Search library"}) as HTMLInputElement).value).toBe("Test");
  expect(onError).not.toHaveBeenCalled();
});
it("hides legacy conversion suffixes in song labels but keeps original IDs for actions",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if((args as {path?:string})?.path==="/api/midi-files")return {midi_files:[{...file,filename:"Song_transkun.mid",video_title:""}]};
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect(screen.queryByText("Song_transkun.mid")).toBeNull();
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  expect(screen.getByRole("heading",{name:"Song.mid"})).toBeTruthy();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Export"}));});
  expect(invoke).toHaveBeenCalledWith("converter_export",{id:"Song_transkun.mid"});
});
it("prepares the service for automatic browser access while the converter tab is inactive",async()=>{
  await act(async()=>{render(<Converter active={false} onError={vi.fn()}/>);});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/health"}));
  expect(screen.queryByRole("button",{name:"Pair browser extension"})).toBeNull();
});
it("saves the compute preference immediately, restores it, and keeps draft formatting unsaved",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let saved:Record<string,unknown>={quantize:35};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status")return nativeStatus(["cpu","cuda"]);
    const a=args as {path?:string;body?:Record<string,unknown>};
    if(a?.path==="/api/settings"){if(a.body)saved={...saved,...a.body};return saved;}
    return original(command,args);
  });
  const first=render(<Converter active onError={vi.fn()}/>);await waitForConverter();
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.change(screen.getByLabelText("Chord grouping (ms)"),{target:{value:"80"}});
  fireEvent.click(screen.getByRole("button",{name:"Convert"}));
  await act(async()=>{fireEvent.change(advancedOptions().getByLabelText("Preferred device"),{target:{value:"cuda"}});});
  expect(saved).toEqual({quantize:35,compute_device:"cuda"});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Choose audio or video"}));});
  expect(invoke).toHaveBeenCalledWith("converter_pick",{kind:"media",device:"cuda"});
  first.unmount();await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect((advancedOptions().getByLabelText("Preferred device") as HTMLSelectElement).value).toBe("cuda");
  await act(async()=>{fireEvent.change(advancedOptions().getByLabelText("Preferred device"),{target:{value:"cpu"}});});
  expect(saved.compute_device).toBe("cpu");
});
it("uses CPU when a saved CUDA preference is unavailable without overwriting it",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/settings"?{compute_device:"cuda"}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect((advancedOptions().getByLabelText("Preferred device") as HTMLSelectElement).value).toBe("cuda");
  localFile();
  expect(screen.getByText(/Currently using CPU/)).toBeTruthy();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Choose audio or video"}));});
  expect(invoke).toHaveBeenCalledWith("converter_pick",{kind:"media",device:"cpu"});
  expect(vi.mocked(invoke).mock.calls.some(([,a])=>(a as {path?:string;body?:unknown})?.path==="/api/settings"&&(a as {body?:unknown}).body)).toBe(false);
});
it("keeps the previous compute device when saving fails",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status")return nativeStatus(["cpu","cuda"]);
    const a=args as {path?:string;body?:unknown};if(a?.path==="/api/settings"&&a.body)throw new Error("Save failed");
    return original(command,args);
  });
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  await act(async()=>{fireEvent.change(advancedOptions().getByLabelText("Preferred device"),{target:{value:"cuda"}});});
  expect(error).toHaveBeenCalledWith("Save failed");
  expect((advancedOptions().getByLabelText("Preferred device") as HTMLSelectElement).value).toBe("cpu");
});
it.each(["cuda","mps"])("uses the checked %s capability and keeps an unavailable preference saved",async(gpu)=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let supported=true;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status")return {...nativeStatus(supported?["cpu",gpu]:["cpu"]),variants:["cpu",gpu],platform:gpu==="mps"?"macos-aarch64":"windows-x86_64"};
    if((args as {path?:string})?.path==="/api/settings")return {compute_device:gpu};
    return original(command,args);
  });
  const first=render(<Converter active onError={vi.fn()}/>);await waitForConverter();
  expect((advancedOptions().getByLabelText("Preferred device") as HTMLSelectElement).value).toBe(gpu);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Choose audio or video"}));});
  expect(invoke).toHaveBeenCalledWith("converter_pick",{kind:"media",device:gpu});
  first.unmount();supported=false;
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect((advancedOptions().getByLabelText("Preferred device") as HTMLSelectElement).value).toBe(gpu);
  localFile();
  expect(screen.getByText(/Currently using CPU/)).toBeTruthy();
  expect(vi.mocked(invoke).mock.calls.some(([,a])=>(a as {path?:string;body?:unknown})?.path==="/api/settings"&&(a as {body?:unknown}).body)).toBe(false);
});
it("installs CPU on demand, reports progress and permits retry after cancellation",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let installing=false,error:string|null=null;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_install"){installing=true;error=null;return;}
    if(command==="converter_stop"){installing=false;error="Installation cancelled.";return;}
    if(command==="converter_status")return nativeStatus([], {installing,phase:installing?"downloading":null,component:"model",received:12*1024**2,total:24*1024**2,error});
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect(screen.getByText("Advanced options").closest("details")!.open).toBe(false);
  localFile();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Set up audio conversion"}));});
  expect(invoke).toHaveBeenCalledWith("converter_install",{variant:"cpu"});
  expect((screen.getByRole("progressbar") as HTMLProgressElement).value).toBe(12*1024**2);
  expect((screen.getByRole("button",{name:"Import MIDI"}) as HTMLButtonElement).disabled).toBe(false);
  expect((screen.getByRole("button",{name:"Import MIDI folder"}) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button",{name:"Media link"}));
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:"s.musescore.com/scores/123"}});
  expect((screen.getByRole("button",{name:"Convert link"}) as HTMLButtonElement).disabled).toBe(true);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Cancel setup"}));});
  await screen.findByText("Installation cancelled.",{},{timeout:3000});
  fireEvent.click(screen.getByRole("button",{name:"Local file"}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Set up audio conversion"}));});
  expect(screen.getByText("Downloading the piano model…")).toBeTruthy();
});
it("sets up a fresh device from a custom exported model without downloading default weights",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>command==="converter_status"?nativeStatus([],{},null):original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  const options=advancedOptions();
  await act(async()=>{fireEvent.change(options.getByLabelText("Preferred device"),{target:{value:"cuda"}});});
  await act(async()=>{fireEvent.click(options.getByRole("button",{name:"Use custom model folder…"}));});
  expect(invoke).toHaveBeenCalledWith("converter_use_environment",{device:"cuda"});
  expect(invoke).not.toHaveBeenCalledWith("converter_install",expect.anything());
});
it("uses the library and can import a MuseScore MIDI without model or download tools",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status")return nativeStatus([],{},null);
    if((args as {path?:string})?.path==="/api/convert")return {task_id:"score-1"};
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect((screen.getByRole("button",{name:"Import MIDI"}) as HTMLButtonElement).disabled).toBe(false);
  localFile();
  expect(screen.getByRole("button",{name:"Set up audio conversion"})).toBeTruthy();
  fireEvent.click(screen.getByRole("button",{name:"Media link"}));
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:"https://www.youtube.com/watch?v=test"}});
  expect(screen.getByRole("button",{name:"Set up media links"})).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:"s.musescore.com/user/10/scores/42"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Convert link"}));});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/convert",body:expect.objectContaining({media_url:"s.musescore.com/user/10/scores/42"})}));
  expect(invoke).not.toHaveBeenCalledWith("converter_install",expect.anything());
});
it.each(["","cdn.discordapp.com/attachments/1/2/piano.mp3"])("sets up link tools in one action and keeps the entered URL (%s)",async(url)=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let installed=false;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_install"){installed=true;return;}
    if(command==="converter_status"){
      const status=installed?nativeStatus():nativeStatus([],{},null);
      return {...status,components:{...status.components,javascript:"node"}};
    }
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Media link"}));
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:url}});
  expect(screen.getByText("Advanced options").closest("details")!.open).toBe(false);
  expect(screen.queryByRole("button",{name:/Deno|stable downloader/i})).toBeNull();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Set up media links"}));});
  expect(vi.mocked(invoke).mock.calls.filter(([c])=>c==="converter_install")).toEqual([["converter_install",{variant:"media-links",device:"cpu"}]]);
  expect((screen.getByLabelText("Media link") as HTMLInputElement).value).toBe(url);
  expect((screen.getByRole("button",{name:"Convert link"}) as HTMLButtonElement).disabled).toBe(!url);
});
it("places Cancel beside Convert link and keeps file cancellation available",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/convert"?{task_id:"link-job"}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Media link"}));
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:"https://youtube.com/watch?v=test"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Convert link"}));});
  const cancel=screen.getByRole("button",{name:"Cancel"});
  expect(cancel.parentElement).toBe(screen.getByRole("button",{name:"Convert link"}).parentElement);
  await act(async()=>{fireEvent.click(cancel);});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/stop/link-job"}));
  fireEvent.click(screen.getByRole("button",{name:"Local file"}));
  expect(screen.getByRole("button",{name:"Cancel"})).toBeTruthy();
});
it("refreshes browser conversions when returning to the app without changing selection",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;let external=false;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/midi-files"&&external?{midi_files:[file,{...file,filename:"browser.mid",video_title:"Browser song"}]}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));external=true;
  await act(async()=>{fireEvent.focus(window);});
  expect(screen.getByRole("article",{name:"Browser song"})).toBeTruthy();
  expect(screen.getByRole("button",{name:"Library"}).getAttribute("aria-pressed")).toBe("true");
});
it("offers one update after a link fails and keeps the nightly release in Advanced options",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if((args as {path?:string})?.path==="/api/convert")throw new Error("Extractor failed");
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Media link"}));
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:"https://youtube.com/watch?v=test"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Convert link"}));});
  const failed=screen.getByText("Extractor failed").parentElement!;
  expect(within(failed).getAllByRole("button")).toHaveLength(1);
  await act(async()=>{fireEvent.click(within(failed).getByRole("button",{name:"Update link tools"}));});
  expect(invoke).toHaveBeenCalledWith("converter_install",{variant:"update-link-tools"});
  await act(async()=>{fireEvent.click(advancedOptions().getByRole("button",{name:"Use nightly downloader"}));});
  expect(invoke).toHaveBeenCalledWith("converter_install",{variant:"downloader-nightly"});
});
it("reports a failed component setup while retaining a working transcription device",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>command==="converter_status"?nativeStatus(["cpu"],{error:"Model validation failed"}):original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect(await screen.findByText("Model validation failed")).toBeTruthy();
  localFile();
  expect((screen.getByRole("button",{name:"Choose audio or video"}) as HTMLButtonElement).disabled).toBe(false);
});
it("opens the reusable visualizer from the preview without a duplicate Visualizer button",async()=>{
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect(within(screen.getByRole("navigation",{name:"Converter sections"})).queryByRole("button",{name:"Visualizer"})).toBeNull();
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  const card=await screen.findByRole("article",{name:"Test piano"});
  await act(async()=>{fireEvent.click(within(card).getByRole("button",{name:"Preview Test piano"}));});
  expect(within(card).queryByRole("button",{name:"Visualizer"})).toBeNull();
  expect(vi.mocked(invoke).mock.calls.filter(([command])=>command==="open_visualizer")).toEqual([["open_visualizer",{midiFilename:"test.mid"}]]);
  expect(screen.queryByTitle("Piano visualizer")).toBeNull();
});
it.each(["recent","library"])("automatically generates from the %s Sheet action",async(location)=>{
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  if(location==="library")fireEvent.click(screen.getByRole("button",{name:"Library"}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:location==="library"?"Sheet":"QWERTY"}));});
  expect(await screen.findByText("[etu]")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:"test.mid",expectedRevision:null}));
  expect(invoke).not.toHaveBeenCalledWith("app_command",expect.anything());expect(error).not.toHaveBeenCalled();
});
it.each(["recent","library"])("keeps the %s section selected when the floating sheet is visible",async(location)=>{
  vi.mocked(WebviewWindow.getByLabel).mockResolvedValue({isVisible:async()=>true} as WebviewWindow);
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  const section=location==="library"?"Library":"Convert";
  fireEvent.click(screen.getByRole("button",{name:section}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:location==="library"?"Sheet":"QWERTY"}));});
  expect(screen.getByRole("button",{name:section}).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button",{name:"Sheets"}).getAttribute("aria-pressed")).toBe("false");
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:"test.mid"}));
  expect(error).not.toHaveBeenCalled();
});
it("opens Sheets when the floating viewer exists but is hidden",async()=>{
  vi.mocked(WebviewWindow.getByLabel).mockResolvedValue({isVisible:async()=>false,isMinimized:async()=>false} as WebviewWindow);
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"QWERTY"}));});
  expect(screen.getByRole("button",{name:"Sheets"}).getAttribute("aria-pressed")).toBe("true");
  expect(await screen.findByText("[etu]")).toBeTruthy();
});
it.each([true,false])("restores a minimized sheet before generating without redirecting (visible: %s)",async(visible)=>{
  vi.mocked(WebviewWindow.getByLabel).mockResolvedValue({isVisible:async()=>visible,isMinimized:async()=>true} as WebviewWindow);
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"QWERTY"}));});
  expect(vi.mocked(invoke).mock.calls.filter(([command])=>["open_overlay","generate_sheet"].includes(command)).map(([command])=>command)).toEqual(["open_overlay","generate_sheet"]);
  expect(screen.getByRole("button",{name:"Convert"}).getAttribute("aria-pressed")).toBe("true");
  expect(error).not.toHaveBeenCalled();
});
it("saves Always open Float immediately without saving draft formatting, and restores it on reopening",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let saved:Record<string,unknown>={quantize:35,visualizer_style:"neon"};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const a=args as {path?:string;body?:Record<string,unknown>};
    if(a?.path==="/api/settings"){if(a.body)saved={...saved,...a.body};return saved;}
    return original(command,args);
  });
  const view=render(<Converter active onError={vi.fn()}/>);
  await waitForConverter();
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  expect((screen.getByLabelText("Always open Float") as HTMLInputElement).checked).toBe(false);
  fireEvent.change(screen.getByLabelText("Chord grouping (ms)"),{target:{value:"80"}});
  await act(async()=>{fireEvent.click(screen.getByLabelText("Always open Float"));});
  expect(saved).toEqual({quantize:35,visualizer_style:"neon",always_open_float:true});
  expect((screen.getByLabelText("Chord grouping (ms)") as HTMLInputElement).value).toBe("80");
  view.unmount();
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  expect((screen.getByLabelText("Always open Float") as HTMLInputElement).checked).toBe(true);
  await act(async()=>{fireEvent.click(screen.getByLabelText("Always open Float"));});
  expect(saved.always_open_float).toBe(false);
});
it.each(["recent","library"])("opens Float before generating from %s without redirecting when the preference is on",async(location)=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if((args as {path?:string})?.path==="/api/settings")return {always_open_float:true};
    const value=await original(command,args);
    if(command==="generate_sheet")(value as {source:{settings:Record<string,unknown>}}).source.settings={always_open_float:false};
    return value;
  });
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  const section=location==="library"?"Library":"Convert";
  fireEvent.click(screen.getByRole("button",{name:section}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:location==="library"?"Sheet":"QWERTY"}));});
  expect(invoke).toHaveBeenCalledWith("open_overlay",{kind:"sheet"});
  expect(vi.mocked(invoke).mock.calls.filter(([command])=>["open_overlay","generate_sheet"].includes(command)).map(([command])=>command)).toEqual(["open_overlay","generate_sheet"]);
  expect(screen.getByRole("button",{name:section}).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button",{name:"Sheets"}).getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  expect((screen.getByLabelText("Always open Float") as HTMLInputElement).checked).toBe(true);
  expect(error).not.toHaveBeenCalled();
});
it("retains the previous preference when saving fails",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const a=args as {path?:string;body?:unknown};
    if(a?.path==="/api/settings"&&a.body)throw new Error("Save failed");
    return original(command,args);
  });
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  await act(async()=>{fireEvent.click(screen.getByLabelText("Always open Float"));});
  expect(error).toHaveBeenCalledWith("Save failed");
  expect((screen.getByLabelText("Always open Float") as HTMLInputElement).checked).toBe(false);
});
it("does not redirect or generate if opening Float fails",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="open_overlay")throw new Error("Window unavailable");
    if((args as {path?:string})?.path==="/api/settings")return {always_open_float:true};
    return original(command,args);
  });
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"QWERTY"}));});
  expect(error).toHaveBeenCalledWith("Window unavailable");
  expect(invoke).not.toHaveBeenCalledWith("generate_sheet",expect.anything());
  expect(screen.getByRole("button",{name:"Convert"}).getAttribute("aria-pressed")).toBe("true");
});
it.each([false,true])("generates the completed conversion's MIDI from Make sheet (always Float: %s)",async(alwaysFloat)=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_pick")return {task_id:"job-test"};
    if((args as {path?:string})?.path==="/api/settings")return {always_open_float:alwaysFloat};
    if((args as {path?:string})?.path==="/api/status/job-test")return {status:"completed",midi_name:"test.mid"};
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  localFile();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Choose audio or video"}));});
  const result=await screen.findByRole("status");
  await act(async()=>{fireEvent.click(within(result).getByRole("button",{name:"QWERTY"}));});
  if(alwaysFloat){
    expect(invoke).toHaveBeenCalledWith("open_overlay",{kind:"sheet"});
    expect(screen.getByRole("button",{name:"Convert"}).getAttribute("aria-pressed")).toBe("true");
  }else expect(await screen.findByText("[etu]")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:"test.mid"}));
});
it("rejects malformed manual points before submitting a conversion",async()=>{
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  localFile();
  await screen.findByRole("button",{name:"Choose audio or video"});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"test.mid"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Manual"}));});
  fireEvent.change(screen.getByLabelText("Manual points (chord / value JSON)"),{target:{value:'[{"chord":0,"value":51}]'}});
  fireEvent.click(screen.getByRole("button",{name:"Generate"}));
  await waitFor(()=>expect(error).toHaveBeenCalledWith(expect.stringContaining("−50 to 50")));
  expect(vi.mocked(invoke).mock.calls.some(([command])=>command==="generate_sheet")).toBe(false);
});
it("switches transpose modes and independently refreshes BPM and timing markers",async()=>{
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"test.mid"}});
  const requests=()=>vi.mocked(invoke).mock.calls.filter(([command])=>command==="generate_sheet");
  for(const [label,mode] of [["Auto","auto"],["Multi","multi"],["Manual","manual"],["Original","none"]]){
    await act(async()=>{fireEvent.click(screen.getByRole("button",{name:label}));});
    if(!requests().length)await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Generate"}));});
    expect(requests().at(-1)?.[1]).toMatchObject({settings:{transpose_mode:mode}});
    expect(screen.getByRole("button",{name:label}).getAttribute("aria-pressed")).toBe("true");
  }
  await act(async()=>{fireEvent.click(screen.getByLabelText("Show BPM & tempo changes"));});
  expect(requests().at(-1)?.[1]).toMatchObject({settings:{show_bpm_changes_as_comments:false,show_tempo_timing_marks:true}});
  await act(async()=>{fireEvent.click(screen.getByLabelText("Show timing markers"));});
  expect(requests().at(-1)?.[1]).toMatchObject({settings:{show_bpm_changes_as_comments:false,show_tempo_timing_marks:false}});
  fireEvent.change(screen.getByLabelText("Line breaks"),{target:{value:"automatically"}});
  expect((screen.getByLabelText("Beats per line") as HTMLInputElement).disabled).toBe(true);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Save settings"}));});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/settings",body:expect.objectContaining({transpose_mode:"none",show_bpm_changes_as_comments:false,show_tempo_timing_marks:false,break_lines_how:"automatically"})}));
  expect(invoke).not.toHaveBeenCalledWith("app_command",expect.anything());
});
it("restores grouping and manual edits only for the selected MIDI, then resets that song",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  const saved={quantize:77,sequential_quantizes:true,manual_transpose_points:[{chord:5,value:-9}]};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const {midiFilename,path}=args as {midiFilename?:string;path?:string}??{};
    if(path==="/api/midi-files")return {midi_files:[file,{...file,filename:"other.mid"}]};
    if(command==="manual_transposes"&&midiFilename==="test.mid")return {token:"A",settings:saved};
    return original(command,args);
  });
  const error=vi.fn();
  await act(async()=>{render(<Converter active onError={error}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.click(screen.getByRole("button",{name:"Manual"}));
  const choose=(value:string)=>act(async()=>{fireEvent.change(screen.getByLabelText("MIDI"),{target:{value}});});
  const quantize=screen.getByLabelText<HTMLInputElement>("Chord grouping (ms)");
  const sequential=screen.getByLabelText<HTMLInputElement>("Sequential chord grouping");
  await choose("test.mid");
  expect(screen.getByLabelText<HTMLInputElement>("Game transpose at chord 5").value).toBe("9");
  expect(quantize.value).toBe("77");
  expect(sequential.checked).toBe(true);
  await choose("other.mid");
  expect(screen.queryByLabelText("Game transpose at chord 5")).toBeNull();
  expect(quantize.value).toBe("35");
  expect(sequential.checked).toBe(false);
  await choose("test.mid");
  fireEvent.click(screen.getByRole("button",{name:"Original"}));
  expect(quantize.value).toBe("35");
  expect(sequential.checked).toBe(false);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Manual"}));});
  expect(quantize.value).toBe("77");
  fireEvent.click(sequential);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Add transpose point"}));});
  expect(error).toHaveBeenCalledWith(expect.stringContaining("chord grouping"));
  fireEvent.click(sequential);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Reset manual transposes"}));});
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({
    midiFilename:"test.mid",manualEdit:"A",settings:expect.objectContaining({transpose_mode:"manual",manual_transpose_points:[]})
  }));
  expect(screen.queryByLabelText("Game transpose at chord 5")).toBeNull();
});

it("ignores stale manual point reads and commits advanced edits before the first preview",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let stale:(value:unknown)=>void=()=>{};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const {midiFilename,path}=args as {midiFilename?:string;path?:string}??{};
    if(path==="/api/midi-files")return {midi_files:[file,{...file,filename:"other.mid"}]};
    if(command==="manual_transposes"&&midiFilename==="test.mid")return new Promise(resolve=>{stale=resolve;});
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.click(screen.getByRole("button",{name:"Manual"}));
  fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"test.mid"}});
  await act(async()=>{fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"other.mid"}});});
  await act(async()=>{stale({token:"stale",settings:{manual_transpose_points:[{chord:4,value:9}]}});});
  expect(screen.queryByLabelText("Game transpose at chord 4")).toBeNull();
  const json=screen.getByLabelText("Manual points (chord / value JSON)");
  fireEvent.change(json,{target:{value:'[{"chord":4,"value":-8}]'}});
  await act(async()=>{fireEvent.blur(json);});
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({
    midiFilename:"other.mid",manualEdit:"file",settings:expect.objectContaining({manual_transpose_points:[{chord:4,value:8}]})
  }));
});

it("recovers legacy global points explicitly, saves edits per song and preserves pitch signs",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if((args as {path?:string;body?:unknown})?.path==="/api/settings"&&!(args as {body?:unknown})?.body)return {transpose_mode:"manual",manual_transpose_points:[{chord:0,value:-3},{chord:8,value:2}]};
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  await act(async()=>{fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"test.mid"}});});
  expect(screen.queryByLabelText("Game transpose at chord 0")).toBeNull();
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Import legacy points"}));});
  expect((screen.getByLabelText("Game transpose at chord 0") as HTMLInputElement).value).toBe("3");
  expect((screen.getByLabelText("Game transpose at chord 8") as HTMLInputElement).value).toBe("-2");
  fireEvent.change(screen.getByLabelText("Game transpose at chord 8"),{target:{value:"-5"}});
  await act(async()=>{fireEvent.blur(screen.getByLabelText("Game transpose at chord 8"));});
  const raw=[{chord:0,value:-3},{chord:8,value:5}];
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({manualEdit:"file-v1",settings:expect.objectContaining({manual_transpose_points:raw})}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Save settings"}));});
  expect(invoke).toHaveBeenCalledWith("converter_request",expect.objectContaining({path:"/api/settings",body:expect.not.objectContaining({manual_transpose_points:expect.anything()})}));
  expect((screen.getByLabelText("Game transpose at chord 0") as HTMLInputElement).value).toBe("3");
});
it.each([[{auto_transpose:false,multi_transpose:true},"Original"],[{multi_transpose:true},"Multi"],[{transpose_mode:"manual",auto_transpose:false},"Manual"]])("loads legacy transpose preferences %j",async(saved,label)=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/settings"?saved:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  expect(screen.getByRole("button",{name:label}).getAttribute("aria-pressed")).toBe("true");
});
it("can retry failed startup without remounting and keeps actions disabled until ready",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let failed=false;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if((args as {path?:string})?.path==="/api/health"&&!failed){failed=true;throw new Error("Runtime unavailable");}
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  expect(await screen.findByText("Could not start the converter.")).toBeTruthy();
  localFile();
  expect((screen.getByRole("button",{name:"Choose audio or video"}) as HTMLButtonElement).disabled).toBe(true);
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Retry startup"}));});
  await waitFor(()=>expect((screen.getByRole("button",{name:"Choose audio or video"}) as HTMLButtonElement).disabled).toBe(false));
});
it("never exports a stale sheet after switching MIDI while generation is pending",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let finish:(value:unknown)=>void=()=>{};
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const path=(args as {path?:string})?.path;
    if(path==="/api/midi-files")return {midi_files:[file,{...file,filename:"other.mid",video_title:"Other piano"}]} as never;
    if(command==="generate_sheet")return new Promise(resolve=>{finish=resolve;});
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Sheets"}));
  fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"test.mid"}});
  fireEvent.click(screen.getByRole("button",{name:"Generate"}));
  fireEvent.change(screen.getByLabelText("MIDI"),{target:{value:"other.mid"}});
  await act(async()=>{finish({text:"OLD SHEET",sheets_filename:"old.txt",revision:1,source:{midi_filename:"test.mid",settings:{},line_chord_map:[0]}});});
  expect(screen.queryByText("OLD SHEET")).toBeNull();
  expect((screen.getByRole("button",{name:"Export"}) as HTMLButtonElement).disabled).toBe(true);
 });
it("does not offer a Visualizer tab before setup",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>command==="converter_status"?nativeStatus([],{},null):original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  localFile();
  expect(screen.getByRole("button",{name:"Set up audio conversion"})).toBeTruthy();
  expect(screen.queryByRole("button",{name:"Choose audio or video"})).toBeNull();
  expect(screen.queryByRole("button",{name:"Visualizer"})).toBeNull();
});
it("allows only scoped artwork and trusted video thumbnails",()=>{
  expect(thumbnailSrc("/converted/thumb.jpg")).toBe("http://converter.localhost/converted/thumb.jpg");
  expect(thumbnailSrc("https://img.youtube.com/vi/abc/mqdefault.jpg")).toContain("img.youtube.com/vi/abc/");
  for(const value of ["/converted/../../settings.json","file:///private.png","javascript:alert(1)","https://evil.example/thumb.jpg","https://img.youtube.com.evil.example/vi/x/a.jpg"])
    expect(thumbnailSrc(value)).toBeUndefined();
});

it("imports history and converted MIDI from Library and refreshes the cards",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let imported=false;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_pick"&&(args as {kind:string}).kind==="import"){imported=true;return {copied:3,midis:1,history:1,skipped:0};}
    if((args as {path?:string})?.path==="/api/midi-files"&&imported)return {midi_files:[file,{...file,filename:"old.mid",video_title:"Imported song"}]};
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Import MIDI folder"}));});
  expect(await screen.findByRole("article",{name:"Imported song"})).toBeTruthy();
  expect(screen.getByRole("status").textContent).toContain("Imported 1 MIDI files and 1 history entries");
  expect(invoke).not.toHaveBeenCalledWith("app_command",expect.anything());
});

it("limits large libraries to 24 previews and searches across all pages",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/midi-files"?{midi_files:Array.from({length:26},(_,i)=>({...file,filename:`song-${i}.mid`,video_title:`Song ${i}`}))}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  expect(screen.getAllByRole("article")).toHaveLength(24);
  fireEvent.click(screen.getByRole("button",{name:"Next"}));
  expect(screen.getAllByRole("article")).toHaveLength(2);
  fireEvent.change(screen.getByRole("textbox",{name:"Search library"}),{target:{value:"Song 1"}});
  expect(screen.getAllByRole("article")).toHaveLength(11);
  expect(screen.queryByRole("button",{name:"Next"})).toBeNull();
});

it("returns to the browsing page after searching, clearing, switching sections and opening Sheet",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/midi-files"?{midi_files:Array.from({length:120},(_,i)=>({...file,filename:`song-${i}.mid`,video_title:`Song ${i}`}))}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  for(let i=0;i<4;i++)fireEvent.click(screen.getByRole("button",{name:"Next"}));
  expect(screen.getByText("97–120 of 120")).toBeTruthy();
  const search=screen.getByRole("textbox",{name:"Search library"});
  fireEvent.change(search,{target:{value:"Song 1"}});
  expect(screen.getByText("1–24 of 31")).toBeTruthy();
  fireEvent.click(screen.getByRole("button",{name:"Next"}));
  fireEvent.change(search,{target:{value:"Song"}});
  expect(screen.getByText("1–24 of 120")).toBeTruthy();
  fireEvent.change(search,{target:{value:""}});
  expect(screen.getByText("97–120 of 120")).toBeTruthy();
  await act(async()=>{fireEvent.click(within(screen.getByRole("article",{name:"Song 96"})).getByRole("button",{name:"Sheet"}));});
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:"song-96.mid"}));
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  fireEvent.click(screen.getByRole("button",{name:"Convert"}));fireEvent.click(screen.getByRole("button",{name:"Library"}));
  await act(async()=>{fireEvent.focus(window);});
  expect(screen.getByText("97–120 of 120")).toBeTruthy();
},15_000);

it("clamps the remembered browsing page when files disappear during a search",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;let count=60;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/midi-files"?{midi_files:Array.from({length:count},(_,i)=>({...file,filename:`song-${i}.mid`,video_title:`Song ${i}`}))}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  fireEvent.click(screen.getByRole("button",{name:"Next"}));fireEvent.click(screen.getByRole("button",{name:"Next"}));
  fireEvent.change(screen.getByRole("textbox",{name:"Search library"}),{target:{value:"missing"}});
  count=25;await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Refresh"}));});
  fireEvent.change(screen.getByRole("textbox",{name:"Search library"}),{target:{value:" "}});
  expect(screen.getByText("25–25 of 25")).toBeTruthy();
});

it.each([false,true])("keeps the library page after Sheet and returning focus (always Float: %s)",async(alwaysFloat)=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const path=(args as {path?:string})?.path;
    if(path==="/api/settings")return {always_open_float:alwaysFloat};
    if(path==="/api/midi-files")return {midi_files:Array.from({length:26},(_,i)=>({...file,filename:`song-${i}.mid`,video_title:`Song ${i}`}))};
    return original(command,args);
  });
  const error=vi.fn();await act(async()=>{render(<Converter active onError={error}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  fireEvent.click(screen.getByRole("button",{name:"Next"}));
  expect(screen.getByText("25–26 of 26")).toBeTruthy();
  await act(async()=>{fireEvent.click(within(screen.getByRole("article",{name:"Song 24"})).getByRole("button",{name:"Sheet"}));});
  expect(invoke).toHaveBeenCalledWith("generate_sheet",expect.objectContaining({midiFilename:"song-24.mid"}));
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  await act(async()=>{fireEvent(window,new Event("focus"));});
  expect(screen.getByText("25–26 of 26")).toBeTruthy();
  expect(screen.getByRole("article",{name:"Song 24"})).toBeTruthy();
  expect(error).not.toHaveBeenCalled();
});

it("clamps removed library pages on refresh and resets to the first page only for a new search",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let count=60;
  vi.mocked(invoke).mockImplementation(async(command,args)=>(args as {path?:string})?.path==="/api/midi-files"?{midi_files:Array.from({length:count},(_,i)=>({...file,filename:`song-${i}.mid`,video_title:`Song ${i}`}))}:original(command,args));
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  fireEvent.click(screen.getByRole("button",{name:"Next"}));
  fireEvent.click(screen.getByRole("button",{name:"Next"}));
  expect(screen.getByText("49–60 of 60")).toBeTruthy();
  count=25;
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Refresh"}));});
  expect(screen.getByText("25–25 of 25")).toBeTruthy();
  count=60;
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Refresh"}));});
  expect(screen.getByText("25–48 of 60")).toBeTruthy();
  fireEvent.change(screen.getByRole("textbox",{name:"Search library"}),{target:{value:"Song"}});
  expect(screen.getByText("1–24 of 60")).toBeTruthy();
});

it("imports, opens, and clears YouTube cookies.txt in Advanced options",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let hasCookies=false;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status"){
      const status=nativeStatus();
      return {...status,components:{...status.components,youtube_cookies:hasCookies}};
    }
    if(command==="converter_pick"&&(args as {kind?:string})?.kind==="cookies"){
      hasCookies=true;
      return {youtube_cookies:true};
    }
    if(command==="converter_open_cookies")return null;
    if((args as {path?:string})?.path==="/api/youtube-cookies/clear"){
      hasCookies=false;
      return {youtube_cookies:false};
    }
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  const options=advancedOptions();
  expect(options.getByText(/Optional\. Needed only if YouTube asks/)).toBeTruthy();
  expect(options.queryByRole("button",{name:"Open cookies.txt"})).toBeNull();
  expect(options.queryByRole("button",{name:"Clear cookies.txt"})).toBeNull();
  expect(options.queryByLabelText("Browser cookies (fallback)")).toBeNull();
  await act(async()=>{fireEvent.click(options.getByRole("button",{name:"Import cookies.txt…"}));});
  expect(invoke).toHaveBeenCalledWith("converter_pick",{kind:"cookies"});
  expect(options.getByText("Using saved cookies.txt for YouTube downloads.")).toBeTruthy();
  expect(options.queryByRole("button",{name:"Replace cookies.txt…"})).toBeNull();
  expect(options.queryByLabelText("Browser cookies (fallback)")).toBeNull();
  expect(options.getByRole("button",{name:"Open cookies.txt"})).toBeTruthy();
  expect(options.getByRole("button",{name:"Clear cookies.txt"})).toBeTruthy();
  expect(screen.getByRole("status").textContent).toContain("YouTube cookies.txt saved.");
  await act(async()=>{fireEvent.click(options.getByRole("button",{name:"Open cookies.txt"}));});
  expect(invoke).toHaveBeenCalledWith("converter_open_cookies");
  await act(async()=>{fireEvent.click(options.getByRole("button",{name:"Clear cookies.txt"}));});
  expect(invoke).toHaveBeenCalledWith("converter_request",{method:"POST",path:"/api/youtube-cookies/clear",body:{}});
  expect(options.getByRole("button",{name:"Import cookies.txt…"})).toBeTruthy();
  expect(options.queryByRole("button",{name:"Open cookies.txt"})).toBeNull();
  expect(options.queryByRole("button",{name:"Clear cookies.txt"})).toBeNull();
  expect(screen.getByRole("status").textContent).toContain("YouTube cookies.txt cleared.");
});

it("shows targeted YouTube sign-in recovery actions on bot-check failures",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let hasCookies=false;
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    if(command==="converter_status"){
      const status=nativeStatus();
      return {...status,components:{...status.components,youtube_cookies:hasCookies}};
    }
    if(command==="converter_pick"&&(args as {kind?:string})?.kind==="cookies"){
      hasCookies=true;
      return {youtube_cookies:true};
    }
    if(command==="converter_open_cookies")return null;
    if((args as {path?:string})?.path==="/api/convert")throw new Error("Sign in to confirm you're not a bot");
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Media link"}));
  fireEvent.change(screen.getByLabelText("Media link"),{target:{value:"https://youtube.com/watch?v=test"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Convert link"}));});
  const failed=screen.getByText("Sign in to confirm you're not a bot").parentElement!;
  expect(within(failed).getByText(/YouTube requested sign-in verification/)).toBeTruthy();
  expect(within(failed).getByRole("button",{name:"Update link tools"})).toBeTruthy();
  await act(async()=>{fireEvent.click(within(failed).getByRole("button",{name:"Import cookies.txt…"}));});
  expect(invoke).toHaveBeenCalledWith("converter_pick",{kind:"cookies"});
  expect(screen.getByText("YouTube cookies.txt saved.")).toBeTruthy();
  await act(async()=>{fireEvent.click(within(failed).getByRole("button",{name:"Open cookies.txt"}));});
  expect(invoke).toHaveBeenCalledWith("converter_open_cookies");
});

it("ignores older library responses and loads history rows in batches",async()=>{
  const original=vi.mocked(invoke).getMockImplementation()!;
  let reads=0,resolveOld:(value:unknown)=>void=()=>{};
  const history=Array.from({length:51},(_,i)=>({timestamp:4,type:"midi",midi_name:i+".mid"}));
  vi.mocked(invoke).mockImplementation(async(command,args)=>{
    const path=(args as {path?:string})?.path;
    if(path==="/api/midi-files"){
      reads++;
      if(reads===2)return new Promise(resolve=>{resolveOld=resolve;});
      return {midi_files:[{...file,video_title:"Load "+reads}]};
    }
    if(path?.startsWith("/api/history?"))return history;
    return original(command,args);
  });
  await act(async()=>{render(<Converter active onError={vi.fn()}/>);});
  fireEvent.click(screen.getByRole("button",{name:"Library"}));
  expect(reads).toBe(1);
  await act(async()=>{fireEvent.focus(window);fireEvent.focus(window);});
  await act(async()=>{resolveOld({midi_files:[file]});});
  expect(screen.getByRole("heading",{name:"Load 3"})).toBeTruthy();
  fireEvent.click(screen.getByText("Conversion history (51)"));
  expect(screen.queryByText("50.mid")).toBeNull();
  fireEvent.click(screen.getByText("Show more history"));
  const row=screen.getByText("50.mid").parentElement!;
  await act(async()=>{fireEvent.click(within(row).getByText("Delete"));});
  expect(invoke).toHaveBeenCalledWith("converter_request",{path:"/api/history/delete",method:"POST",body:{timestamp:4,type:"midi",midi_filename:"50.mid"}});
});
