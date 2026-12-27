import {useNotice} from "./notices";
import {useEffect,useRef,useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import * as api from "./backend";
import {SongPreview} from "./ConverterPreviews";
import {SheetTools} from "./SheetText";
import SheetRangeEditor,{TransposeInput} from "./SheetRangeEditor";

import {listen} from "@tauri-apps/api/event";
import {converterRequest,defaults,transposeModes,gamePoints,pitchPoints,visualizerSetting,displayName,transposeRange,generalSettings,grouping,withManualGrouping} from "./converter-api";
import type {Point,Values,SheetContent,ManualTransposes} from "./converter-api";
type RuntimeStatus={status:{running:boolean;installing:boolean;phase?:string|null;component?:string|null;received:number;total:number;error:string|null};components:{devices:string[];downloader:{version:string;channel:string}|null;javascript:string|null;youtube_cookies?:boolean};variants:string[];version:string;platform?:string};
const deviceNames:Record<string,string>={cpu:"CPU",cuda:"NVIDIA CUDA",mps:"Apple Core ML"};
const setupItems:Record<string,string>={model:"the piano model",downloader:"the link downloader",deno:"YouTube support"};
function isYoutubeAuthError(error?:string){
  const text=(error??"").toLowerCase();
  return text.includes("not a bot")||text.includes("cookies.txt")||text.includes("cookies-from-browser");
}
function linkType(url:string){
  try{
    const raw=url.trim();
    const host=new URL(/^[a-z][a-z\d+.-]*:/i.test(raw)?raw:`https://${raw}`).hostname;
    if(["musescore.com","www.musescore.com","s.musescore.com"].includes(host))return "midi";
    if(["youtube.com","www.youtube.com","m.youtube.com","music.youtube.com","youtu.be","www.youtube-nocookie.com",
      "tiktok.com","www.tiktok.com","m.tiktok.com","vt.tiktok.com","vm.tiktok.com",
      "cdn.discordapp.com","media.discordapp.com","cdn.discordapp.net","media.discordapp.net"].includes(host))return "download";
  }catch{/* The converter validates the full URL when submitted. */}
  return "media";
}
type MidiFile={filename:string;video_title:string;time_str:string;file_size:number;source_type:string;thumbnail_url?:string};
type History={midi_name:string;video_title:string;timestamp:number;type:string};
type Job={status:string;progress?:string;error?:string;midi_name?:string};
const transposeHelp={auto:"One transpose value for the whole song.",multi:"Automatic transpose changes between regions.",manual:"Set game transpose values at chord positions.",none:"Keep the MIDI’s original pitches."};
const size=(n:number)=>n<1024**2?`${Math.max(1,Math.round(n/1024))} KB`:n<1024**3?`${(n/1024**2).toFixed(1)} MB`:`${(n/1024**3).toFixed(2)} GB`;
const dialog=<T,>(command:string,args:Record<string,unknown>)=>api.whilePaused(()=>invoke<T>(command,args));

export default function Converter({active,showPiano=true,onError}:{active:boolean;showPiano?:boolean;onError:(message:string)=>void}) {
  const [section,setSection]=useState("Convert");const [runtime,setRuntime]=useState<RuntimeStatus|null>(null);
  const [files,setFiles]=useState<MidiFile[]>([]);const [history,setHistory]=useState<History[]>([]);
  const [selected,setSelected]=useState("");const [search,setSearch]=useState("");
  const [page,setPage]=useState(0);
  const [historyLimit,setHistoryLimit]=useState(50);
  const refreshSequence=useRef(0);
  const wasInactive=useRef(!active);
  const [searchPage,setSearchPage]=useState(0);
  const [url,setUrl]=useState("");
  const [jobId,setJobId]=useState<string|null>(null);const [job,setJob]=useState<Job|null>(null);
  const [settings,setSettings]=useState<Values>(defaults);
  const devices=runtime?.components.devices??[];
  const preferredDevice=settings.compute_device==="gpu"?"cuda":String(settings.compute_device);
  const device=devices.includes(preferredDevice)?preferredDevice:devices.includes("cpu")?"cpu":devices[0]??"";
  const [setupSubmitting,setSetupSubmitting]=useState(false);
  const [lastLinkUsedDownloader,setLastLinkUsedDownloader]=useState(false);
  const [previewSheet,setPreviewSheet]=useState<SheetContent>();
  const sheet=previewSheet?.text??"",sheetId=previewSheet?.sheets_filename??"";
  const lineMap=previewSheet?.source?.line_chord_map;
  const [sheetColors,setSheetColors]=useState(true);const [sheetZoom,setSheetZoom]=useState(1);
  const [source,setSource]=useState("link");
  const [points,setPoints]=useState("[]");const [transpose,setTranspose]=useState(0);
  const [legacyPoints,setLegacyPoints]=useState<Point[]>([]);
  const [manual,setManual]=useState<ManualTransposes>();
  const [pointChord,setPointChord]=useState(0);
  const [busy,setBusy]=useState(false);const [message,setMessage]=useNotice();
  const [ready,setReady]=useState(false);const [loadError,setLoadError]=useState("");
  const [retry,setRetry]=useState(0);const pending=useRef(0);
  const sheetRevision=useRef(0);const generation=useRef(0);
  const libraryScroll=useRef<HTMLDivElement>(null);
  async function run<T>(action:()=>Promise<T>):Promise<T|undefined>{pending.current++;setBusy(true);try{return await action();}catch(e){onError(api.errorText(e));}finally{setBusy(--pending.current>0);}}
  async function refresh(){const request=++refreshSequence.current;const [library,h]=await Promise.all([converterRequest<{midi_files:MidiFile[]}>("/api/midi-files"),converterRequest<History[]>("/api/history?limit=10000")]);if(request!==refreshSequence.current)return;setFiles(library.midi_files);setHistory(h);}
  const installing=!!runtime?.status.installing||setupSubmitting;
  useEffect(()=>{
    if(!api.desktop||(!active&&!installing))return;
    let disposed=false;let timer:ReturnType<typeof setTimeout>;
    async function update(){
      try{
        const s=await invoke<RuntimeStatus>("converter_status");
        if(!disposed){
          setRuntime(s);
          if(s.status.installing)timer=setTimeout(()=>void update(),1000);
        }
      }catch(e){
        if(!disposed){
          onError(api.errorText(e));
          if(installing)timer=setTimeout(()=>void update(),1000);
        }
      }
    }
    void update();
    return()=>{disposed=true;clearTimeout(timer);};
  },[active,installing]);
  useEffect(()=>{
    let disposed=false;
    setReady(false);setLoadError("");
    if(api.desktop)void run(async()=>{
      try {
        await converterRequest("/api/health");
        const [library,h,saved]=await Promise.all([converterRequest<{midi_files:MidiFile[]}>("/api/midi-files"),converterRequest<History[]>("/api/history?limit=10000"),converterRequest<Values>("/api/settings")]);
        if(disposed)return;
        const mode=Object.hasOwn(transposeModes,String(saved.transpose_mode))?saved.transpose_mode:saved.auto_transpose===false?"none":saved.multi_transpose?"multi":"auto";
        setFiles(library.midi_files);setHistory(h);setSettings({...defaults,...generalSettings(saved),transpose_mode:mode});
        setLegacyPoints(gamePoints(saved));setReady(true);
      }catch(e){if(!disposed)setLoadError(api.errorText(e));}
    });
    return()=>{disposed=true;};
  },[retry]);
  useEffect(()=>{
    if(!active)wasInactive.current=true;
    if(!ready||!active)return;
    const update=()=>void run(refresh);
    if(wasInactive.current)update();
    wasInactive.current=false;
    window.addEventListener("focus",update);
    return()=>window.removeEventListener("focus",update);
  },[ready,active]);
  const selectedRef=useRef(selected);selectedRef.current=selected;
  function chooseMidi(filename:string){
    selectedRef.current=filename;generation.current++;setSelected(filename);setPreviewSheet(undefined);
    setSettings(generalSettings);setPoints("[]");setManual(undefined);
  }
  useEffect(()=>{
    if(!selected||section!=="Sheets"||settings.transpose_mode!=="manual"||previewSheet||manual)return;
    let disposed=false;
    const request=generation.current;
    void invoke<ManualTransposes>("manual_transposes",{midiFilename:selected}).then(saved=>{
      if(disposed||request!==generation.current)return;
      setManual(saved);
      setSettings(s=>({...withManualGrouping(s),...saved.settings}));
      setPoints(JSON.stringify(gamePoints(saved.settings)));
    }).catch(e=>{if(!disposed&&request===generation.current)onError(api.errorText(e));});
    return()=>{disposed=true;};
  },[selected,section,settings.transpose_mode,previewSheet,manual]);
  useEffect(()=>{if(!jobId)return;const startedAt=generation.current;let disposed=false;let timer:ReturnType<typeof setTimeout>;async function poll(){try{const s=await converterRequest<Job>(`/api/status/${jobId}`);if(disposed)return;setJob(s);if(["completed","error","cancelled"].includes(s.status)){setJobId(null);await refresh();if(s.midi_name&&generation.current===startedAt)chooseMidi(s.midi_name);return;}}catch(e){if(!disposed)onError(api.errorText(e));}if(!disposed)timer=setTimeout(()=>void poll(),500);}void poll();return()=>{disposed=true;clearTimeout(timer);};},[jobId]);
  function acceptSheet(value:SheetContent){
    if(value.source?.midi_filename!==selectedRef.current||(value.revision??0)<=sheetRevision.current)return;
    sheetRevision.current=value.revision??0;setPreviewSheet(value);
    const {settings:next,manual_token}=value.source;
    setManual(manual_token?{token:manual_token,settings:next}:undefined);
    setSettings(s=>({...generalSettings(s),...next,always_open_float:s.always_open_float,compute_device:s.compute_device}));setPoints(JSON.stringify(gamePoints(next)));
  }
  useEffect(()=>{let disposed=false;let stop=()=>{};void listen<SheetContent>("sheet-content",e=>{if(!disposed)acceptSheet(e.payload);}).then(f=>{if(disposed)f();else stop=f;});return()=>{disposed=true;stop();};},[]);
  const openVisualizer=(filename:string)=>run(()=>invoke("open_visualizer",{midiFilename:filename}));
  async function upload(kind:string){const result=await dialog<{task_id?:string;midi_filename?:string;copied?:number;midis?:number;history?:number;skipped?:number}|null>("converter_pick",{kind,device:device||"cpu"});if(!result)return;if(result.task_id){setLastLinkUsedDownloader(false);setJobId(result.task_id);setJob({status:"queued"});}if(result.midi_filename){chooseMidi(result.midi_filename);setSection("Library");setMessage("MIDI imported.");}if(result.copied!==undefined){setSection("Library");setMessage(`Imported ${result.midis??0} MIDI files and ${result.history??0} history entries · ${result.copied} files copied${result.skipped?` · ${result.skipped} already present`:""}.`);}await refresh();}
  const importLibrary=()=>run(()=>upload("import"));
  function setting(key:string,value:unknown){setSettings(s=>({...s,[key]:value}));}
  async function savePreference(key:"always_open_float"|"compute_device",value:boolean|string){
    await converterRequest("/api/settings",{[key]:value});
    setting(key,value);
  }
  async function importYoutubeCookies(){
    const result=await dialog<{youtube_cookies?:boolean}|null>("converter_pick",{kind:"cookies"});
    if(!result)return;
    setRuntime(await invoke<RuntimeStatus>("converter_status"));
    setMessage("YouTube cookies.txt saved.");
  }
  async function openYoutubeCookies(){
    await invoke("converter_open_cookies");
  }
  async function clearYoutubeCookies(){
    await converterRequest("/api/youtube-cookies/clear",{});
    setRuntime(await invoke<RuntimeStatus>("converter_status"));
    setMessage("YouTube cookies.txt cleared.");
  }
  function manualPoints(){const value=JSON.parse(points) as {chord:number;value:number}[];if(!Array.isArray(value)||value.some(p=>!p||!Number.isInteger(p.chord)||p.chord<0||!Number.isInteger(p.value)||p.value < -50||p.value>50))throw new Error("Manual points need a chord index and value from −50 to 50.");return value;}
  async function saveSettings(){
    const saved=Object.fromEntries(Object.entries(generalSettings(settings)).filter(([key])=>!visualizerSetting(key)));
    await converterRequest("/api/settings",saved);setMessage("Converter settings saved.");
  }
  const groupingChanged=!!manual&&manual.settings.quantize!=null&&JSON.stringify(grouping(settings))!==JSON.stringify(grouping(manual.settings));
  async function generateSheet(overrides:Values={},filename=selected,expectedRevision:number|null=null,fresh=false){
    const mode=overrides.transpose_mode??settings.transpose_mode;
    const editing=Object.hasOwn(overrides,"manual_transpose_points");
    if(editing&&!manual?.token)throw new Error("Generate the current sheet before editing manual transposes.");
    const current=fresh||mode!=="manual"?generalSettings(settings):settings;
    const next={...mode==="manual"?withManualGrouping(current):current,...overrides};
    const request=++generation.current;
    try{const value=await invoke<SheetContent>("generate_sheet",{midiFilename:filename,settings:next,expectedRevision,...editing?{manualEdit:manual!.token}:{}});
      if(request===generation.current){acceptSheet(value);return true;}
    }catch(e){if(request===generation.current&&selectedRef.current===filename)throw e;}
  }
  async function generateCurrent(){
    if(settings.transpose_mode==="manual"){
      const updated=manualPoints();
      const saved=manual?gamePoints(manual.settings):[];
      if(groupingChanged&&saved.length&&!await api.ask("Apply the saved transpose points to the new chord grouping? The same indices may now refer to different chords."))return;
      if(selectedRef.current!==selected)return;
      if((groupingChanged&&saved.length)||JSON.stringify(updated)!==JSON.stringify(saved))
        return generateSheet({manual_transpose_points:pitchPoints(updated)},selected,previewSheet?.revision??null);
    }
    return generateSheet();
  }
  async function editPoints(edit:(points:Point[])=>Point[]){
    return !!await run(async()=>{
      const updated=edit(manualPoints());
      if(groupingChanged)
        throw new Error("Generate the sheet with the current chord grouping before selecting a range.");
      return generateSheet({manual_transpose_points:pitchPoints(updated)},selected,previewSheet?.revision??null);
    });
  }
  function applyRange(first:number,last:number,value:number){
    const finalChord=previewSheet?.line_chord_spans?.filter(row=>row.length).at(-1)?.at(-1)?.chord??last;
    return editPoints(points=>transposeRange(points,first,last,value,finalChord));
  }
  function addPoint(chord:number){
    void editPoints(points=>[...points.filter(p=>p.chord!==chord),{chord,value:transpose}].sort((a,b)=>a.chord-b.chord));
  }
  function replacePoints(replacement:Point[]){
    void run(async()=>{
      if(!await api.ask(replacement.length?"Replace this song’s manual transposes with the legacy points?":"Reset manual transposes for this song?"))return;
      if(selectedRef.current===selected)await generateSheet({manual_transpose_points:pitchPoints(replacement)},selected,previewSheet?.revision??null);
    });
  }
  function openSheet(filename:string){chooseMidi(filename);void run(async()=>{
    if(settings.always_open_float)await api.openOverlay("sheet");
    else{
      const viewer=api.desktop?await (await import("@tauri-apps/api/webviewWindow")).WebviewWindow.getByLabel("sheet"):null;
      if(selectedRef.current!==filename)return;
      if(viewer&&(await viewer.isVisible()||await viewer.isMinimized()))await api.openOverlay("sheet");
      else setSection("Sheets");
    }
    if(selectedRef.current!==filename)return;
    await generateSheet({},filename,null,true);
  });}
  function openPiano(filename:string){chooseMidi(filename);void run(async()=>{
    await api.openOverlay("sheet");
    if(selectedRef.current!==filename)return;
    await invoke("generate_sheet",{midiFilename:filename,settings:generalSettings(settings),pianoOptions:{},expectedRevision:null});
  });}
  function sheetOption(key:string,value:unknown){
    if(settings[key]===value)return;
    if(sheet&&ready&&!busy){void run(()=>generateSheet({[key]:value},selected,previewSheet?.revision??null));return;}
    if(key==="transpose_mode"){setSettings(s=>({...generalSettings(s),transpose_mode:value}));setManual(undefined);setPoints("[]");}
    else setting(key,value);
  }
  const hasAudio=devices.length>0;
  const setupDevice=runtime?.variants.includes(preferredDevice)?preferredDevice:runtime?.variants[0];
  const setupBusy=setupSubmitting||!!runtime?.status.installing;
  const downloader=runtime?.components.downloader;
  const linkKind=linkType(url);
  const needsLinkSetup=!!runtime&&(linkKind==="download"||!url.trim())&&
    (!hasAudio||!downloader||(!url.trim()&&!runtime.components.javascript));
  const setup=async(command:string,args:Record<string,unknown>,pick=false)=>{
    setSetupSubmitting(true);
    try{await (pick?dialog:invoke)(command,args);}catch(e){onError(api.errorText(e));}
    finally{try{setRuntime(await invoke<RuntimeStatus>("converter_status"));}catch(e){onError(api.errorText(e));}finally{setSetupSubmitting(false);}}
  };
  const install=(variant:string)=>setup("converter_install",{variant});
  const phase=runtime?.status.phase??"";
  const setupItem=setupItems[runtime?.status.component??""]??"conversion tools";
  const setupLabel=({preparing:`Preparing ${setupItem}…`,downloading:`Downloading ${setupItem}…`,extracting:`Unpacking ${setupItem}…`,checking:`Checking ${setupItem}…`,cancelling:"Cancelling setup…"} as Record<string,string>)[phase]??"Preparing setup…";
  const setupProgress=!!runtime?.status.total;
  const toolsDisabled=!ready||!runtime||busy||setupBusy||!!jobId;
  async function convertLink(){
    setLastLinkUsedDownloader(linkKind==="download");
    try{const result=await converterRequest<{task_id:string}>("/api/convert",{media_url:url,device:device||"cpu"});setJobId(result.task_id);setJob({status:"queued"});}
    catch(e){setJob({status:"error",error:api.errorText(e)});}
  }
  const query=search.trim().toLowerCase();
  const matchingFiles=files.filter(f=>`${displayName(f.filename)} ${f.video_title} ${f.source_type}`.toLowerCase().includes(query));
  const pages=Math.max(1,Math.ceil(matchingFiles.length/24)),browsePages=Math.max(1,Math.ceil(files.length/24));
  const currentPage=Math.min(query?searchPage:page,pages-1),setCurrentPage=query?setSearchPage:setPage;
  function goToPage(index:number){
    setCurrentPage(index);
    if(libraryScroll.current)libraryScroll.current.scrollTop=0;
  }
  const matchingHistory=section!=="Library"?[]:!query?history:history.filter(h=>[h.video_title,h.midi_name].join(" ").toLowerCase().includes(query));
  useEffect(()=>{setSearchPage(0);setHistoryLimit(50);},[query]);
  useEffect(()=>setPage(p=>Math.min(p,browsePages-1)),[browsePages]);
  useEffect(()=>setSearchPage(p=>Math.min(p,pages-1)),[pages]);
  let displayedPoints:{chord:number;value:number}[]=[];
  try{displayedPoints=manualPoints();}catch{/* Invalid JSON remains editable and is rejected on Generate/Save. */}
  const exportFile=(id:string)=>run(()=>dialog("converter_export",{id}));
  return <div className="converter-panel" data-midi-typing>
    <div className="section-heading"><h1>Converter</h1></div>
    <nav className="segmented" aria-label="Converter sections">{["Convert","Library","Sheets"].map(name=><button key={name} aria-pressed={section===name} onClick={()=>setSection(name)}>{name}</button>)}</nav>
    {!api.desktop&&<p className="notice">Conversion and file imports work in the desktop app.</p>}
    {api.desktop&&!runtime&&<p className="help" role="status">Checking setup…</p>}
    {loadError&&<div className="notice error" role="alert"><strong>Could not start the converter.</strong><p>{loadError}</p><button disabled={busy} onClick={()=>setRetry(n=>n+1)}>Retry startup</button></div>}
    {api.desktop&&!ready&&!loadError&&<p className="help" role="status">Opening MIDI library…</p>}
      {section==="Convert"&&<div className="split converter-workflow"><section className="primary-panel"><h2>Convert piano audio</h2>
        <div className="segmented converter-source" role="group" aria-label="Conversion source"><button aria-pressed={source==="link"} onClick={()=>setSource("link")}>Media link</button><button aria-pressed={source==="file"} onClick={()=>setSource("file")}>Local file</button></div>
        {source==="file"?<div className="converter-drop">
          {runtime&&!hasAudio?<><button className="primary" disabled={toolsDisabled||!setupDevice} onClick={()=>setupDevice&&void install(setupDevice)}>Set up audio conversion</button>
            <p className="help">{setupDevice?"Download once to turn piano recordings into MIDI on this computer.":"Audio conversion is unavailable on this platform."}</p></>:
            <><button className="primary" disabled={toolsDisabled} onClick={()=>void run(()=>upload("media"))}>Choose audio or video</button><p className="help">MP3, WAV, FLAC, MP4 and more</p></>}
        </div>:<div className="converter-link">
          <label className="field">Media link<input value={url} onChange={e=>setUrl(e.target.value)} placeholder="YouTube, TikTok, Discord or MuseScore URL"/></label>
          {needsLinkSetup&&<p className="help">One-time setup for converting YouTube, TikTok and Discord links. MuseScore MIDI links work immediately.</p>}
          <div className="button-row">
            {needsLinkSetup?<button className="primary" disabled={toolsDisabled||!setupDevice} onClick={()=>void setup("converter_install",{variant:"media-links",device:setupDevice})}>Set up media links</button>:
              <button className="primary" disabled={toolsDisabled||!url.trim()} onClick={()=>void run(convertLink)}>Convert link</button>}
            {jobId&&<button onClick={()=>void run(()=>converterRequest(`/api/stop/${jobId}`,{}))}>Cancel</button>}
          </div>
        </div>}
        {setupBusy&&<div className="runtime-progress" role="status"><p>{setupLabel}</p><progress aria-label="Setup progress" max={runtime?.status.total||1} value={setupProgress?runtime?.status.received:undefined}/>{setupProgress&&<small>{size(runtime?.status.received??0)} / {size(runtime?.status.total??0)}</small>}<button disabled={phase==="cancelling"} onClick={()=>void invoke("converter_stop").catch(e=>onError(api.errorText(e)))}>Cancel setup</button></div>}
        {runtime?.status.error&&<div className="notice error" role="alert">{runtime.status.error}</div>}
        {setupDevice&&<details className="advanced converter-advanced"><summary>Advanced options <span className="muted">{deviceNames[device]??deviceNames[setupDevice]??setupDevice}</span></summary>
          <label className="field">Preferred device<select value={setupDevice} disabled={toolsDisabled} onChange={e=>void run(()=>savePreference("compute_device",e.target.value))}>
            {runtime?.variants.map(d=><option key={d} value={d}>{deviceNames[d]??d}</option>)}
          </select></label>
          {device&&device!==preferredDevice&&<p className="help">Currently using {deviceNames[device]??device}. Your preferred device will be used once available.</p>}
          <div className="source-actions">
            {hasAudio&&<button disabled={toolsDisabled} onClick={()=>void install(setupDevice)}>{devices.includes(setupDevice)?"Restore standard model":`Set up ${deviceNames[setupDevice]??setupDevice}`}</button>}
            <button disabled={toolsDisabled} onClick={()=>void setup("converter_use_environment",{device:setupDevice},true)}>Use custom model folder…</button>
          </div>
          <p className="help">Choose a folder only if you have your own Transkun ONNX model.</p>
          {source==="link"&&<>
            <h3>Link downloader</h3>
            <p className="help">{downloader?`Using yt-dlp ${downloader.version} (${downloader.channel}). `:""}Nightly releases include the latest site fixes.</p>
            <div className="source-actions">
              {downloader&&<button disabled={toolsDisabled} onClick={()=>void install("update-link-tools")}>Update link tools</button>}
              <button disabled={toolsDisabled} onClick={()=>void install(downloader?.channel==="nightly"?"downloader-stable":"downloader-nightly")}>{downloader?.channel==="nightly"?"Switch to stable downloader":"Use nightly downloader"}</button>
            </div>
            <h3>YouTube cookies</h3>
            <p className="help">{runtime?.components.youtube_cookies?"Using saved cookies.txt for YouTube downloads.":"Optional. Needed only if YouTube asks you to sign in to confirm you're not a bot."}</p>
            <div className="source-actions">
              {runtime?.components.youtube_cookies?<>
                <button disabled={toolsDisabled} onClick={()=>void run(openYoutubeCookies)}>Open cookies.txt</button>
                <button disabled={toolsDisabled} onClick={()=>void run(clearYoutubeCookies)}>Clear cookies.txt</button>
              </>:
                <button disabled={toolsDisabled} onClick={()=>void run(importYoutubeCookies)}>Import cookies.txt…</button>}
            </div>
          </>}
        </details>}
        {job&&<div className="control-block" role="status"><h2>{job.status==="completed"?"MIDI ready":job.status==="error"?"Conversion failed":job.status==="cancelled"?"Conversion cancelled":"Converting…"}</h2><p>{job.error??job.progress??displayName(job.midi_name??"")}</p>{jobId&&source==="file"&&<button onClick={()=>void run(()=>converterRequest(`/api/stop/${jobId}`,{}))}>Cancel</button>}{job.status==="completed"&&<div className="button-row"><button className="primary" disabled={!ready||busy||!job.midi_name} onClick={()=>openSheet(job.midi_name!)}>QWERTY</button>{showPiano&&<button disabled={!ready||busy||!job.midi_name} onClick={()=>openPiano(job.midi_name!)}>Piano</button>}<button disabled={!ready||busy||!job.midi_name} onClick={()=>void openVisualizer(job.midi_name!)}>Preview piano</button><button onClick={()=>setSection("Library")}>Open in Library</button></div>}{job.status==="error"&&lastLinkUsedDownloader&&(isYoutubeAuthError(job.error)?<div><p>YouTube requested sign-in verification. Import a cookies.txt file in Advanced options or disconnect any VPN, then try again.</p><div className="button-row"><button className="primary" disabled={toolsDisabled} onClick={()=>void run(runtime?.components.youtube_cookies?openYoutubeCookies:importYoutubeCookies)}>{runtime?.components.youtube_cookies?"Open cookies.txt":"Import cookies.txt…"}</button><button disabled={toolsDisabled} onClick={()=>void install("update-link-tools")}>Update link tools</button></div></div>:<div><p>Update link tools, then try the link again.</p><button disabled={toolsDisabled} onClick={()=>void install("update-link-tools")}>Update link tools</button></div>)}{job.status==="error"&&device!=="cpu"&&devices.includes("cpu")&&<button onClick={()=>void run(async()=>{await savePreference("compute_device","cpu");setMessage("CPU selected. Submit the file or link again to retry.");})}>Use CPU for retry</button>}</div>}
        <p className="help">Best for solo piano. Mixed instruments may produce extra or missing notes.</p></section>
        <aside className="secondary-panel"><h2>MIDI library</h2><div className="button-row"><button disabled={!ready||busy} onClick={()=>void run(()=>upload("midi"))}>Import MIDI</button><button disabled={!ready} onClick={()=>setSection("Library")}>Open Library ({files.length})</button></div>
          <button disabled={!ready||busy||setupBusy||!!jobId} onClick={()=>void importLibrary()}>Import MIDI folder</button>
          {files.slice(0,3).map(f=><div className="details-row converter-recent" key={f.filename}><span title={displayName(f.video_title||f.filename)}>{displayName(f.video_title||f.filename)}</span><div className="song-sheet-actions"><button disabled={!ready||busy} onClick={()=>openSheet(f.filename)}>QWERTY</button>{showPiano&&<button disabled={!ready||busy} onClick={()=>openPiano(f.filename)}>Piano</button>}</div></div>)}
        </aside></div>}
      {section==="Library"&&<section className="converter-library-section"><div className="button-row converter-library-toolbar"><input aria-label="Search library" placeholder="Search library…" value={search} onChange={e=>setSearch(e.target.value)}/><div className="library-toolbar-actions"><button disabled={!ready||busy} onClick={()=>void run(refresh)}>Refresh</button><button disabled={!ready||busy} onClick={()=>void run(()=>upload("midi"))}>Import MIDI</button><button disabled={!ready||busy||setupBusy||!!jobId} onClick={()=>void importLibrary()}>Import MIDI folder</button></div></div>
        <div className="converter-library-content" ref={libraryScroll}><div className="converter-library">{matchingFiles.slice(currentPage*24,(currentPage+1)*24).map(f=><article className="song-card" key={f.filename} aria-label={displayName(f.video_title||f.filename)}>
          <SongPreview title={displayName(f.video_title||f.filename)} thumbnail={f.thumbnail_url} disabled={!ready||busy} onClick={()=>void openVisualizer(f.filename)}/>
          <div className="song-card-info"><h2 title={displayName(f.video_title||f.filename)}>{displayName(f.video_title||f.filename)}</h2><small>{f.time_str} · {size(f.file_size)} · {f.source_type||"MIDI"}</small></div>
          <div className="song-card-actions"><button disabled={!ready||busy} onClick={()=>openSheet(f.filename)}>Sheet</button><button disabled={!ready||busy} onClick={()=>void exportFile(f.filename)}>Export</button>
            <button className="song-card-delete" disabled={!ready||busy} aria-label={`Delete ${displayName(f.filename)}`} onClick={()=>void run(async()=>{if(await api.ask(`Delete ${displayName(f.filename)} and its sheets from lazymidi?`)){await converterRequest("/api/history/delete",{midi_filename:f.filename});if(selected===f.filename)chooseMidi("");await refresh();}})}>×</button>
          </div>
        </article>)}</div>
        {!matchingFiles.length&&<div className="converter-empty"><h2>{files.length?"No matching MIDI":"Your MIDI library is empty"}</h2><p>{files.length?"Try another search.":"Convert piano audio or import a MIDI to get started."}</p></div>}<details><summary>Conversion history ({history.length})</summary>{matchingHistory.slice(0,historyLimit).map((h,i)=><div className="details-row converter-history-row" key={i}><span>{displayName(h.video_title||h.midi_name)}</span><small>{h.type} · {h.timestamp==null?"Unknown date":new Date(h.timestamp*1000).toLocaleString()}</small><button onClick={()=>void run(async()=>{if(await api.ask("Delete this history entry and associated output?")){await converterRequest("/api/history/delete",{timestamp:h.timestamp??null,midi_filename:h.midi_name,type:h.type??null});if(selected===h.midi_name)chooseMidi("");await refresh();}})}>Delete</button></div>)}{matchingHistory.length>historyLimit&&<button onClick={()=>setHistoryLimit(n=>n+50)}>Show more history</button>}</details>
        </div>
        {message&&<p role="status" className="help converter-library-status">{message}</p>}
        {pages>1&&<nav className="button-row library-pages" aria-label="Library pagination"><span>{currentPage*24+1}–{Math.min((currentPage+1)*24,matchingFiles.length)} of {matchingFiles.length}</span><button disabled={currentPage===0} onClick={()=>goToPage(currentPage-1)}>Previous</button><button disabled={currentPage===pages-1} onClick={()=>goToPage(currentPage+1)}>Next</button></nav>}
      </section>}
      {section==="Sheets"&&<label className="field">MIDI<select value={selected} onChange={e=>{chooseMidi(e.target.value);}}><option value="">Select MIDI</option>{files.map(f=><option key={f.filename} value={f.filename}>{displayName(f.video_title||f.filename)}</option>)}</select></label>}
      {section==="Sheets"&&<div className="split converter-workflow"><section className="primary-panel"><div className="section-heading"><h2>QWERTY sheet</h2><label className="toggle"><input type="checkbox" disabled={!ready||busy} checked={!!settings.always_open_float} onChange={e=>void run(()=>savePreference("always_open_float",e.target.checked))}/>Always open Float</label></div>
        <div className="segmented sheet-modes" role="group" aria-label="Transpose mode">{Object.entries(transposeModes).map(([value,label])=><button key={value} disabled={busy} aria-pressed={settings.transpose_mode===value} onClick={()=>sheetOption("transpose_mode",value)}>{label}</button>)}</div>
        <p className="help">{transposeHelp[settings.transpose_mode as keyof typeof transposeHelp]}</p>
        <div className="button-row"><button className="primary" disabled={!ready||busy||!selected} onClick={()=>void run(generateCurrent)}>Generate</button><button disabled={!sheetId||busy} onClick={()=>void exportFile(sheetId)}>Export</button><button disabled={!sheet||busy} onClick={()=>void run(async()=>{await api.openOverlay("sheet");})}>Float sheet</button></div>
        <SheetTools text={sheet} colored={sheetColors} onColored={setSheetColors} centered={!!settings.center_sheet_text} onCentered={v=>setting("center_sheet_text",v)} zoom={sheetZoom} onZoom={setSheetZoom} onError={onError}/>
        {sheet?<SheetRangeEditor revision={previewSheet?.revision} scrollClass="sheet-output" text={sheet} colored={sheetColors} centered={!!settings.center_sheet_text} zoom={sheetZoom}
          disabled={busy} onError={onError} chordSpans={settings.transpose_mode==="manual"&&previewSheet?.source?.settings.transpose_mode==="manual"?previewSheet.line_chord_spans:undefined} onApply={applyRange}
          lineAction={settings.transpose_mode==="manual"&&lineMap?i=>lineMap[i]!=null&&lineMap[i]>=0&&<button className="sheet-point-action" disabled={busy||!Number.isInteger(transpose)||Math.abs(transpose)>50} aria-label={`Add transpose at chord ${lineMap[i]}`} onClick={()=>addPoint(lineMap[i])}>+</button>:undefined}/>:<p className="muted">Choose a MIDI above, then Generate.</p>}
      </section><aside className="secondary-panel"><h2>Sheet settings</h2>
        {settings.transpose_mode==="manual"&&<><div className="converter-options"><label className="field">Chord index (from 0)<input type="number" min="0" step="1" value={pointChord} onChange={e=>setPointChord(+e.target.value)}/></label><label className="field">Game transpose<input type="number" min="-50" max="50" step="1" value={transpose} onChange={e=>setTranspose(+e.target.value)}/></label></div><button disabled={!manual||busy||!Number.isInteger(pointChord)||pointChord<0||!Number.isInteger(transpose)||Math.abs(transpose)>50} onClick={()=>addPoint(pointChord)}>Add transpose point</button>
          <button disabled={!manual||busy||!displayedPoints.length} onClick={()=>replacePoints([])}>Reset manual transposes</button>
          {displayedPoints.map((point,i)=><div className="details-row transpose-point" key={`${selected}-${point.chord}-${i}`}><span>Chord {point.chord}</span>
            <TransposeInput value={point.value} chord={point.chord} revision={previewSheet?.revision} busy={busy} onError={onError}
              onCommit={value=>editPoints(points=>points.map((p,n)=>n===i?{...p,value}:p))}/>
            <button className="sheet-point-action" disabled={busy} aria-label={`Remove point ${i+1}`} onClick={()=>void editPoints(points=>points.filter((_,n)=>n!==i))}>×</button></div>)}
          <details className="converter-advanced"><summary>Advanced point import</summary>
            {!!legacyPoints.length&&<button disabled={!manual||busy} onClick={()=>replacePoints(legacyPoints)}>Import legacy points</button>}
            <label className="field">Manual points (chord / value JSON)<textarea disabled={!manual||busy} value={points} onChange={e=>setPoints(e.target.value)} onBlur={()=>{if(manual&&points!==JSON.stringify(gamePoints(manual.settings)))void run(generateCurrent);}}/></label>
          </details></>}
        <div className="sheet-timing"><h3>Tempo & timing</h3>
          <label className="toggle"><input type="checkbox" disabled={busy} checked={!!settings.show_bpm_changes_as_comments} onChange={e=>sheetOption("show_bpm_changes_as_comments",e.target.checked)}/>Show BPM & tempo changes</label>
          <label className="toggle"><input type="checkbox" disabled={busy} checked={!!settings.show_tempo_timing_marks} onChange={e=>sheetOption("show_tempo_timing_marks",e.target.checked)}/>Show timing markers</label>
          <label className="field">Chord grouping (ms)<input type="number" min="0" max="1000" value={Number(settings.quantize)} onChange={e=>setting("quantize",+e.target.value)}/></label>
          <label className="field">Line breaks<select value={String(settings.break_lines_how)} onChange={e=>setting("break_lines_how",e.target.value)}><option value="automatically">Automatic · 4 beats</option><option value="manually">Custom beats per line</option></select></label>
          <label className="field">{settings.transpose_mode==="multi"?"Beats per line / transpose region":"Beats per line"}<input type="number" min="1" max="1000" disabled={settings.break_lines_how==="automatically"&&settings.transpose_mode!=="multi"} value={Number(settings.break_lines_every)} onChange={e=>setting("break_lines_every",+e.target.value)}/></label>
        </div>
        <details className="converter-advanced"><summary>Advanced sheet formatting</summary><label className="field">Transpose resilience<input type="number" min="0" max="100" value={Number(settings.resilience)} onChange={e=>setting("resilience",+e.target.value)}/></label>{([['place_shifted_notes','Shift notes'],['place_out_of_range_notes','Extended notes']] as const).map(([key,label])=><label className="field" key={key}>{label}<select value={String(settings[key])} onChange={e=>setting(key,e.target.value)}>{Object.entries({start:"At start of chord",end:"At end of chord",inorder:"In pitch order"}).map(([v,text])=><option key={v} value={v}>{text}</option>)}</select></label>)}
          {Object.entries({classic_chord_order:"Classic chord order",sequential_quantizes:"Sequential chord grouping",curly_braces_for_quantized_chords:"Curly braces for grouped chords",include_out_of_range:"Include extended notes",show_out_of_range_text_marks:"Mark extended notes"}).map(([key,label])=><label className="toggle" key={key}><input type="checkbox" checked={!!settings[key]} onChange={e=>setting(key,e.target.checked)}/>{label}</label>)}<label className="field">Extended note separator<input value={String(settings.out_of_range_separator)} onChange={e=>setting("out_of_range_separator",e.target.value)}/></label>
        </details><button disabled={!ready||busy} onClick={()=>void run(saveSettings)}>Save settings</button>
      </aside></div>}
    {section!=="Library"&&message&&<p role="status" className="help">{message}</p>}
  </div>;
}
