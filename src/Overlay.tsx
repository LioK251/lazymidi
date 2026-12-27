import {useNotice,useNoticeText} from "./notices";
import {lazy,Suspense,useEffect,useLayoutEffect,useMemo,useRef,useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import {listen} from "@tauri-apps/api/event";
import {open} from "@tauri-apps/plugin-dialog";
import * as api from "./backend";
import {SheetTools,transposeHeadings} from "./SheetText";
import SheetRangeEditor,{TransposeInput} from "./SheetRangeEditor";
import {codeToHid} from "./Piano88";
import TitleBar from "./TitleBar";
import {defaults,displayName,gamePoints,pitchPoints,transposeModes,transposeRange,generalSettings,withManualGrouping} from "./converter-api";
import type {PianoContent,PianoOptions,Point,SheetContent,Values} from "./converter-api";

const PianoSheet=lazy(()=>import("./PianoSheet"));

const viewKey="lazymidi.sheet-view.v1";
const defaultView={zoom:1,opacity:1,top:true,colored:true,centered:false,followTransposer:true};
type SheetView=typeof defaultView;
function savedView():SheetView{
  try{
    const v=JSON.parse(localStorage.getItem(viewKey)??"{}");
    return {
      zoom:typeof v?.zoom==="number"&&Number.isFinite(v.zoom)&&v.zoom>=0.5&&v.zoom<=3?v.zoom:1,
      opacity:typeof v?.opacity==="number"&&Number.isFinite(v.opacity)&&v.opacity>=0.2&&v.opacity<=1?v.opacity:1,
      top:typeof v?.top==="boolean"?v.top:true,
      colored:typeof v?.colored==="boolean"?v.colored:true,
      centered:typeof v?.centered==="boolean"?v.centered:false,
      followTransposer:typeof v?.followTransposer==="boolean"?v.followTransposer:true,
    };
  }catch{return defaultView;}
}

function turnPage(panel:HTMLElement,direction:number){
  const height=panel.clientHeight;
  const target=panel.scrollTop+direction*height;
  const lines=panel.querySelector(".sheet-text")?.children;
  if(!lines?.length||target<=0){
    if(lines?.length)panel.style.removeProperty("--follow-offset");
    panel.scrollTop=Math.max(0,target);
    return;
  }
  const origin=panel.getBoundingClientRect().top-panel.scrollTop;
  // Only measure the rows at page boundaries, including wrapped chord lines.
  const rowEdge=(y:number,up=false)=>{
    let lo=0,hi=lines.length;
    while(lo<hi){
      const mid=(lo+hi)>>>1;
      if(lines[mid].getBoundingClientRect().bottom-origin<=y+0.5)lo=mid+1;
      else hi=mid;
    }
    if(lo===lines.length)return null;
    const row=lines[lo].getBoundingClientRect();
    const start=row.top-origin;
    const lineHeight=parseFloat(getComputedStyle(lines[lo]).lineHeight)||row.height;
    const stride=row.height/Math.max(1,Math.round(row.height/lineHeight));
    const edge=up?Math.ceil((y-start-0.5)/stride):Math.floor((y-start+0.5)/stride);
    return start+Math.max(0,edge)*stride;
  };
  // scrollTop can round fractional line heights. Start from the exact row
  // so going back a page returns to the same notes.
  const current=rowEdge(panel.scrollTop);
  const offset=current===null?0:current-panel.scrollTop;
  const next=rowEdge(target+(Math.abs(offset)<=0.5?offset:0),direction<0);
  if(next===null)return;
  const top=(next-panel.scrollTop)*direction>0.5?next:target;
  // Give a short final page room to start at the top, as for transpose headings.
  panel.style.setProperty("--follow-offset",top+"px");
  panel.scrollTop=top;
}

export default function Overlay({kind}:{kind:string}) {
  const [state,setState]=useState(api.initialState());
  const [sheet,setSheet]=useState<SheetContent>({text:""});const sheetRef=useRef(sheet);sheetRef.current=sheet;
  const retainedPiano=useRef<{content:PianoContent;revision:number}|null>(null);
  const scroll=useRef<HTMLDivElement>(null);const restoreScroll=useRef<number|null>(null);const [working,setBusy]=useState(false);
  const [externalBusy,setExternalBusy]=useState(false);const busy=working||externalBusy;const loadingRevision=useRef(0);
  const [view,setView]=useState(()=>kind==="sheet"?savedView():defaultView);
  const viewRef=useRef(view);viewRef.current=view;
  const {zoom,opacity,top,colored,centered,followTransposer}=view;
  const topQueue=useRef(Promise.resolve());
  const [error,setError]=useNotice();
  const [editNotice,setEditNotice]=useNotice();
  const [exporting,setExporting]=useState(false);
  const statusError=useNoticeText(state.settings.detect_transposition?null:state.transpose.error);
  function changeView(changes:Partial<SheetView>){
    const next={...viewRef.current,...changes};viewRef.current=next;setView(next);
    // Keep old page keys available until the user saves them in Settings.
    const legacy=state.settings.page_scroll?null:api.legacyPageScroll();
    try{localStorage.setItem(viewKey,JSON.stringify({...next,...(legacy?{scrollEnabled:legacy.enabled,scrollDown:legacy.next,scrollUp:legacy.previous}:{})}));}catch{setError("Could not save sheet view settings.");}
  }
  function applyTop(newTop:boolean){topQueue.current=topQueue.current.then(()=>invoke<void>("overlay_options",{kind,top:newTop})).catch(e=>setError(api.errorText(e)));}
  useEffect(()=>{if(kind==="sheet")applyTop(viewRef.current.top);},[kind]);
  useEffect(()=>{if(kind==="sheet")document.documentElement.classList.add("sheet-window");return()=>document.documentElement.classList.remove("sheet-window");},[kind]);
  useEffect(()=>{let stop=()=>{};let sheetStop=()=>{};let disposed=false;
    const accept=(s:api.Snapshot)=>setState(p=>s.state_sequence>=p.state_sequence?s:p);
    const failed=(e:unknown)=>{if(!disposed)setError(api.errorText(e));};
    void api.getState().then(accept).catch(failed);void api.subscribe(accept).then(f=>{if(disposed)f();else stop=f;}).catch(failed);
    let receivedSheet=false;
    if(kind==="sheet")void listen<typeof sheet>("sheet-content",e=>{receivedSheet=true;if(!disposed)setSheet(p=>(e.payload.revision??0)>=(p.revision??0)?e.payload:p);}).then(async f=>{
      if(disposed){f();return;}sheetStop=f;
      const initial=await invoke<typeof sheet>("get_sheet");
      if(!disposed)setSheet(p=>!receivedSheet||(initial.revision??0)>(p.revision??0)?initial:p);
    }).catch(failed);
    return ()=>{disposed=true;stop();sheetStop();};},[kind]);
  const config=state.settings.profiles.find(p=>p.id===state.settings.selected_profile)!.transpose;const sequence=config.sequence;
  const status=state.transpose;
  const bindingsReady=config.up!==null&&config.down!==null;
  useEffect(()=>{if(kind==="monitor"&&bindingsReady&&status.current!==null)setError("");},[kind,bindingsReady,status.current,status.armed]);
  const accept=(s:api.Snapshot)=>setState(p=>s.state_sequence>=p.state_sequence?s:p);
  async function command(action:string){setError("");
    try{accept(await api.command({type:"transpose",action}));}
    catch(e){setError(api.errorText(e));}
  }
  async function sendTransposes(values:number[]){setBusy(true);setError("");try{accept(await api.sendTransposeSequence(values));}catch(e){setError(api.errorText(e));}finally{setBusy(false);}}
  const options=(newTop:boolean)=>{changeView({top:newTop});applyTop(newTop);};
  useEffect(()=>{
    const revision=sheet.revision??0;
    if(revision>=loadingRevision.current){loadingRevision.current=revision;setExternalBusy(false);}
  },[sheet.revision]);
  useEffect(()=>{
    if(kind!=="sheet")return;
    let disposed=false,stop=()=>{};
    void listen<{revision:number;working:boolean;error?:string}>("sheet-loading",e=>{
      if(disposed||e.payload.revision<loadingRevision.current)return;
      if(e.payload.working&&e.payload.revision<=(sheetRef.current.revision??0))return;
      loadingRevision.current=e.payload.revision;setExternalBusy(e.payload.working);
      if(e.payload.error)setError(e.payload.error);else if(e.payload.working)setError("");
    }).then(f=>{if(disposed)f();else stop=f;}).catch(e=>setError(api.errorText(e)));
    return()=>{disposed=true;stop();};
  },[kind]);
  const piano=sheet.mode==="piano"?sheet.piano:undefined;
  if(piano)retainedPiano.current={content:piano,revision:sheet.revision??0};
  const [savedHands,setSavedHands]=useState<{hash:string;revision:number}>();
  useEffect(()=>{
    if(kind!=="sheet")return;
    const stop=listen<{hash:string;revision:number}>("piano-hands-changed",e=>setSavedHands(e.payload));
    return()=>{void stop.then(f=>f());};
  },[kind]);
  useEffect(()=>{
    if(!savedHands||busy)return;
    setSavedHands(undefined);
    if(piano?.hands?.hash===savedHands.hash&&piano.hands.revision<savedHands.revision){
      void changeMode("piano",{track_ids:piano.track_ids,rhythm:piano.rhythm});
    }
  },[savedHands,busy,piano]);
  const [legacyScroll]=useState(api.legacyPageScroll);
  const {enabled:scrollEnabled,next:scrollDown,previous:scrollUp}=state.settings.page_scroll??legacyScroll;
  const scrollActive=kind==="sheet"&&scrollEnabled&&!busy&&!state.transpose.editing;
  const localKeys=useRef(new Set<string>());
  const page=useRef<(direction:number)=>void>(()=>{});
  page.current=(direction)=>{
    if(!scrollActive||!(direction>0?scrollDown:scrollUp)||document.hasFocus()&&document.activeElement?.matches("input:not([type=checkbox]),textarea,select,[contenteditable=true]"))return;
    const panel=piano?document.querySelector<HTMLElement>(".piano-score-scroll"):scroll.current;
    if(panel){
      if(piano)panel.dispatchEvent(new CustomEvent("manual-scroll",{detail:direction}));
      else turnPage(panel,direction);
    }
  };
  useEffect(()=>{
    if(kind!=="sheet")return;
    const subscriptions=[
      listen<number>("sheet-scroll",e=>page.current(e.payload)),
      listen<string>("sheet-shortcut-error",e=>setError(e.payload)),
      listen("sheet-shortcut-reset",()=>localKeys.current.clear()),
      listen<string>("sheet-shortcut-local",e=>{
        localKeys.current.add(e.payload);
        setError(e.payload+" is unavailable globally. Focus the sheet to turn pages.");
      })
    ];
    return ()=>{for(const stop of subscriptions)void stop.then(f=>f());};
  },[kind]);
  const registered=useRef(false);
  useEffect(()=>{
    const keys=scrollActive?[scrollDown||null,scrollUp||null]:[null,null];
    if(!keys.some(Boolean)&&!registered.current)return;
    registered.current=keys.some(Boolean);
    localKeys.current.clear();
    void invoke("sheet_shortcuts",{keys}).catch(e=>setError(api.errorText(e)));
  },[scrollActive,scrollDown,scrollUp]);
  useEffect(()=>{
    if(!scrollActive)return;
    const keydown=(event:KeyboardEvent)=>{
      const key=api.shortcutName(event);
      if(!localKeys.current.has(key)||event.target instanceof Element&&event.target.closest("input,textarea,select,[contenteditable=true]"))return;
      event.preventDefault();
      if(!event.repeat)page.current(key===scrollDown?1:-1);
    };
    window.addEventListener("keydown",keydown,true);
    return ()=>window.removeEventListener("keydown",keydown,true);
  },[scrollActive,scrollDown]);
  const midiFilename=sheet.source?.midi_filename??piano?.midi_filename;
  const sheetName=midiFilename??sheet.sheets_filename;
  const title=[piano?"Piano":"QWERTY",sheetName&&displayName(sheetName.replace(/\.(mid|midi|txt)$/i,"")).trim()].filter(Boolean).join(" · ");
  async function changeMode(mode:"piano"|"qwerty",pianoOptions:PianoOptions={},filename=midiFilename){
    if(busy)return;
    if(!filename){if(mode==="piano")await openMidi();return;}
    const current=sheetRef.current;setBusy(true);setError("");
    try{
      const previous=current.source?.settings??current.piano?.qwerty_settings??defaults;
      const settings=filename===midiFilename?previous:generalSettings(previous);
      const value=await invoke<SheetContent>("generate_sheet",{midiFilename:filename,
        settings:mode==="qwerty"&&settings.transpose_mode==="manual"?withManualGrouping(settings):settings,
        expectedRevision:filename===midiFilename?current.revision??null:null,
        ...(mode==="piano"?{pianoOptions}:{})});
      setSheet(p=>(value.revision??0)>=(p.revision??0)?value:p);
    }catch(e){setError(api.errorText(e));}finally{setBusy(false);}
  }
  async function openMidi(){
    try{const result=await api.whilePaused(()=>invoke<{midi_filename?:string}|null>("converter_pick",{kind:"midi",device:null}));
      if(result?.midi_filename)await changeMode("piano",{},result.midi_filename);
    }catch(e){setError(api.errorText(e));}
  }
  const sheetIdentity=sheet.source?.midi_filename??sheet.sheets_filename??sheet.revision;
  const previousSheet=useRef(sheetIdentity);
  useLayoutEffect(()=>{
    const scroller=scroll.current;
    if(previousSheet.current!==sheetIdentity){
      previousSheet.current=sheetIdentity;
      if(scroller){scroller.style.removeProperty("--follow-offset");scroller.scrollTop=0;scroller.scrollLeft=0;}
      restoreScroll.current=null;
    }else if(scroller&&restoreScroll.current!==null){
      scroller.scrollTop=restoreScroll.current;
      restoreScroll.current=null;
    }
  },[sheet,sheetIdentity]);
  async function regenerate(changes:Values){const current=sheetRef.current;if(!current.source||busy||current.revision!==sheet.revision)return false;setBusy(true);setError("");restoreScroll.current=scroll.current?.scrollTop??0;
    const settings={...current.source.settings,...changes};
    const editing=Object.hasOwn(changes,"manual_transpose_points");
    try{
      if(editing&&!current.source.manual_token)throw new Error("Reopen the current MIDI before editing manual transposes.");
      const value=await invoke<SheetContent>("generate_sheet",{midiFilename:current.source.midi_filename,
        settings:settings.transpose_mode==="manual"?withManualGrouping(settings):generalSettings(settings),
        expectedRevision:current.revision??null,...editing?{manualEdit:current.source.manual_token}:{}});
      setSheet(p=>(value.revision??0)>=(p.revision??0)?value:p);return true;}
    catch(e){restoreScroll.current=null;setError(api.errorText(e));return false;}finally{setBusy(false);}
  }
  const sheetLines=useMemo(()=>sheet.text?sheet.text.split("\n"):[],[sheet.text]);
  const headings=useMemo(()=>{
    try{return transposeHeadings(sheet.text??"");}catch{return [];}
  },[sheet.text]);
  const currentLine=kind==="sheet"&&followTransposer&&state.settings.show_transposer&&status.armed
    &&sequence[status.selected]===(status.target??status.current)&&headings.length===sequence.length
    &&headings.every((heading,i)=>heading.value===sequence[i])?headings[status.selected]?.line:undefined;
  const following=currentLine!=null;
  useLayoutEffect(()=>{
    if(!following)return;
    // After a sheet click, the WebView can scroll on game key pulses even when body has focus.
    const preventPulseScroll=(event:KeyboardEvent)=>{
      if(!["ArrowUp","ArrowDown","ArrowLeft","ArrowRight","Home","End","PageUp","PageDown"," "].includes(event.key))return;
      const hid=codeToHid(event.code||event.key);
      if(hid!==null&&(hid===config.up||hid===config.down))event.preventDefault();
    };
    window.addEventListener("keydown",preventPulseScroll,true);
    return ()=>window.removeEventListener("keydown",preventPulseScroll,true);
  },[following,config.up,config.down]);
  useLayoutEffect(()=>{
    if(currentLine==null)return;
    const panel=scroll.current;
    const heading=panel?.querySelector('[aria-current="step"]');
    if(!panel||!heading)return;
    const align=()=>{
      restoreScroll.current=null;
      const offset=heading.getBoundingClientRect().top-panel.getBoundingClientRect().top;
      const top=Math.max(0,panel.scrollTop+offset);
      // Leave room to align even the last heading above its notes.
      panel.style.setProperty("--follow-offset",top+"px");
      panel.scrollTop=top;
    };
    align();
    window.addEventListener("resize",align);
    return ()=>window.removeEventListener("resize",align);
  },[currentLine,sheetIdentity,sheet.text,zoom]);
  const points=sheet.source?gamePoints(sheet.source.settings):[];
  function changePoint(chord:number,value:number){const updated:Point[]=[...points.filter(p=>p.chord!==chord),{chord,value}].sort((a,b)=>a.chord-b.chord);return regenerate({manual_transpose_points:pitchPoints(updated)});}
  function removePoint(chord:number){void regenerate({manual_transpose_points:pitchPoints(points.filter(p=>p.chord!==chord))});}
  function inheritedValue(chord:number){return [...points].sort((a,b)=>a.chord-b.chord).filter(p=>p.chord<=chord).at(-1)?.value??0;}
  const canEditImport=!sheet.source&&!!sheet.line_chord_spans?.some(row=>row.length);
  const transposeMode=String(sheet.source?.settings.transpose_mode??(canEditImport&&sheet.original_text!=null?"manual":"none"));
  const manual=transposeMode==="manual";
  async function applyRange(first:number,last:number,value:number){
    if(sheet.source){
      const finalChord=sheet.line_chord_spans?.filter(row=>row.length).at(-1)?.at(-1)?.chord??last;
      const updated=transposeRange(points,first,last,value,finalChord);
      return regenerate({manual_transpose_points:pitchPoints(updated)});
    }
    return editImported({first,last,value});
  }
  async function editImported(changes:Values){
    if(busy||sheet.revision==null||sheet.revision!==sheetRef.current.revision)return false;
    setBusy(true);setError("");setEditNotice("");restoreScroll.current=scroll.current?.scrollTop??0;
    try{
      const result=await invoke<{sheet:SheetContent;folded:number}>("transpose_imported_sheet",{...changes,expectedRevision:sheet.revision});
      setSheet(p=>(result.sheet.revision??0)>=(p.revision??0)?result.sheet:p);
      if(result.folded)setEditNotice(`Moved ${result.folded} ${result.folded===1?"note":"notes"} by octaves to fit the playable range.`);
      return true;
    }catch(e){restoreScroll.current=null;setError(api.errorText(e));return false;}
    finally{setBusy(false);}
  }
  async function resetManual(){
    try{
      if(!await api.ask("Reset manual transposes for this song?"))return;
      if(sheet.source)await regenerate({manual_transpose_points:[]});
      else await editImported({action:"reset"});
    }catch(e){setError(api.errorText(e));}
  }
  const modeControl=<select aria-label="Transpose mode" title={!sheet.source&&!canEditImport?"Requires a VP text sheet or source MIDI":undefined} disabled={(!sheet.source&&!canEditImport)||busy} value={transposeMode}
    onChange={e=>sheet.source?void regenerate({transpose_mode:e.target.value}):void editImported({action:e.target.value==="manual"?"manual":"original"})}>
    {Object.entries(transposeModes).filter(([value])=>sheet.source||value==="none"||value==="manual").map(([value,label])=><option key={value} value={value}>{label}</option>)}
  </select>;
  const viewOptions=<>
    <label>Opacity<input aria-label="Sheet opacity" type="range" min="0.2" max="1" step="0.05" value={opacity} onChange={e=>changeView({opacity:+e.target.value})}/></label>
    <label><input type="checkbox" checked={top} onChange={e=>options(e.target.checked)}/> Stay on top</label>
  </>;
  async function exportImage(){
    if(exporting||busy||!sheet.text?.trim()||sheet.image||sheet.revision==null)return;
    setExporting(true);
    try{
      const {sheetPng}=await import("./sheet-png");
      const blob=await sheetPng(sheet.text,colored,centered);
      const data=await new Promise<string>((resolve,reject)=>{
        const reader=new FileReader();
        reader.onload=()=>resolve(String(reader.result).split(",",2)[1]);
        reader.onerror=()=>reject(reader.error);
        reader.readAsDataURL(blob);
      });
      await api.whilePaused(()=>invoke("export_qwerty_image",{expectedRevision:sheet.revision,png:data}));
    }catch(e){setError(api.errorText(e));}finally{setExporting(false);}
  }
  return <div className={`aux-window ${kind==="monitor"?"monitor-window":""}`}><TitleBar label={kind==="monitor"?"Monitor":title} onError={setError}/><div className="overlay" style={{opacity}}>{kind==="monitor"?<>
    <div className="monitor-values"><span>{sequence[(status.selected+sequence.length-1)%sequence.length]}</span><strong title={status.busy?"Target transposition":status.armed?undefined:"Selected step"} aria-busy={status.busy}>{status.target??(status.armed?status.current:sequence[status.selected])??"—"}</strong><span>{sequence[(status.selected+1)%sequence.length]}</span></div>
    <div className="button-row monitor-controls" title={!bindingsReady?"Assign Up/Down in Transposer.":undefined}><button disabled={!status.armed||status.editing} onClick={()=>void command("previous")}>Previous</button><button disabled={!status.armed||status.editing} onClick={()=>void command("next")}>Next</button></div>
  </>:<>
    <div className="sheet-mode-switch" role="group" aria-label="Sheet format"><button aria-pressed={!piano} disabled={busy} onClick={()=>{if(piano)void changeMode("qwerty");}}>QWERTY</button>{state.settings.show_piano_button&&<button aria-pressed={!!piano} disabled={busy||!state.settings.show_converter} onClick={()=>{if(!piano)void changeMode("piano");}}>Piano</button>}{busy&&<span role="status">Working…</span>}</div>
    {retainedPiano.current&&<Suspense fallback={piano?<p role="status">Loading piano viewer…</p>:null}><PianoSheet content={retainedPiano.current.content} revision={retainedPiano.current.revision} active={!!piano} busy={busy} onOpen={()=>void openMidi()} onGenerate={options=>void changeMode("piano",options)} onError={setError} viewOptions={viewOptions}/></Suspense>}
    {!piano&&<>
    <SheetTools text={sheet.image?"":sheet.text??""} image={!!sheet.image} colored={colored} onColored={colored=>changeView({colored})} centered={centered} onCentered={centered=>changeView({centered})} zoom={zoom} onZoom={zoom=>changeView({zoom})} onError={setError} hideLegend onSendTransposes={sendTransposes} busy={busy}
      onOpen={()=>void api.whilePaused(()=>open({multiple:false,filters:[{name:"Sheet",extensions:["txt","png","jpg","jpeg","webp"]}]}).then(path=>path&&invoke("overlay_sheet",{path,text:null}))).catch(e=>setError(api.errorText(e)))}
      onExport={()=>void exportImage()} exporting={exporting} showCopyTransposes={manual||transposeMode==="multi"}
      viewOptions={<>{viewOptions}<label><input type="checkbox" checked={followTransposer} onChange={e=>changeView({followTransposer:e.target.checked})}/> Follow Transposer</label></>}>
      {manual&&<button aria-label="Reset manual transposes" title="Reset manual transposes" disabled={busy||(sheet.source?!points.length:sheet.text===sheet.original_text)} onClick={()=>void resetManual()}>Reset</button>}
      {modeControl}
    </SheetTools>
    {editNotice&&<p role="status">{editNotice}</p>}
    {!sheet.image&&sheet.text?<SheetRangeEditor revision={sheet.revision} text={sheet.text} colored={colored} centered={centered} zoom={zoom}
      scrollClass="sheet-scroll" scrollRef={scroll} currentLine={currentLine} disabled={busy} onError={setError}
      chordSpans={manual?sheet.line_chord_spans:undefined} onApply={manual?applyRange:undefined}
      lineContent={manual?(line,i)=>{
        const match=/^Transpose by:\s*([+-]?\d+)/i.exec(line);
        const chord=sheet.source?.line_chord_map[i];
        if(!match||chord==null||chord<0)return null;
        return <strong className="sheet-transpose">Transpose by: <TransposeInput key={`${midiFilename}-${chord}`} className="sheet-transpose-input"
          value={Number(match[1])} chord={chord} revision={sheet.revision} busy={busy} onCommit={value=>changePoint(chord,value)} onError={setError}/></strong>;
      }:undefined}
      lineAction={manual?i=>{const chord=sheet.source?.line_chord_map[i];const line=sheetLines[i]??"";if(chord==null||chord<0||!line.trim()||/^<!--/.test(line))return null;const exists=points.some(p=>p.chord===chord);if(/^Transpose by:/i.test(line))return exists?<button className="sheet-point-action" disabled={busy} aria-label={`Remove transpose at chord ${chord}`} onClick={()=>removePoint(chord)}>−</button>:null;return !exists?<button className="sheet-point-action" disabled={busy} aria-label={`Add transpose at chord ${chord}`} onClick={()=>changePoint(chord,inheritedValue(chord))}>+</button>:null;}:undefined}
    />:<div className="sheet-scroll" ref={scroll}>{sheet.image?<img alt="Piano sheet" src={sheet.image} style={{width:`${zoom*100}%`}}/>:<p className="muted">Open a sheet, or send one from Convert → Sheets.</p>}</div>}</>}
  </>}{(error||statusError)&&<p role="alert" title={error||statusError||undefined}>{error||statusError}</p>}</div></div>;
}
