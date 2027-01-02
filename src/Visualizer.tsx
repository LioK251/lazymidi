import {useNotice} from "./notices";
import {useEffect,useLayoutEffect,useRef,useState} from "react";
import {invoke,convertFileSrc} from "@tauri-apps/api/core";
import {emit,listen} from "@tauri-apps/api/event";
import {parseMidi,writeMidi} from "midi-file";
import * as api from "./backend";
import {StylePreviews} from "./ConverterPreviews";
import TitleBar from "./TitleBar";
import {converterRequest,defaults,visualizerSetting,displayName} from "./converter-api";
import type {Values} from "./converter-api";
type Content={midi_filename?:string;settings?:Values;revision:number};
type PlayerWindow=Window&{setVisualizerActive?:(visible:boolean)=>void;loadVideoExporter?:()=>Promise<typeof import("./visualizer-export")>};
const dialog=<T,>(command:string,args:Record<string,unknown>)=>api.whilePaused(()=>invoke<T>(command,args));
const appearanceTabs=["Themes","Keys & notes","Background","Sheet music"];
export default function Visualizer(){
  const [content,setContent]=useState<Content>({revision:0});const selected=content.midi_filename??"";
  const [settings,setSettings]=useState<Values>(defaults);const settingsRef=useRef(settings);settingsRef.current=settings;
  const frame=useRef<HTMLIFrameElement>(null);const player=useRef<PlayerWindow|null>(null);
  const appearance=useRef<HTMLDialogElement>(null);
  const [tab,setTab]=useState(0);
  const [busy,setBusy]=useState(false);const [error,setError]=useNotice();
  const dirty=useRef<Values>({});
  const timer=useRef<ReturnType<typeof setTimeout>|undefined>(undefined);
  const writes=useRef(Promise.resolve());
  function saveAppearance(){
    clearTimeout(timer.current);
    const write=async()=>{
      const changes={...dirty.current};
      if(!Object.keys(changes).length)return;
      await converterRequest("/api/settings",changes);
      // An input can change again while the native write is in progress.
      for(const key in changes)if(dirty.current[key]===changes[key])delete dirty.current[key];
    };
    writes.current=writes.current.then(write,write);
    return writes.current;
  }
  function flush(){void saveAppearance().catch(e=>setError(api.errorText(e)));}
  function edit(changes:Values){
    settingsRef.current={...settingsRef.current,...changes};
    setSettings(settingsRef.current);
    Object.assign(dirty.current,changes);
    clearTimeout(timer.current);
    timer.current=setTimeout(flush,180);
  }

  async function run<T>(action:()=>Promise<T>){setBusy(true);setError("");try{return await action();}catch(e){setError(api.errorText(e));}finally{setBusy(false);}}
  useEffect(()=>{let disposed=false,stop=()=>{},stopVisibility=()=>{},stopRevealError=()=>{};let revision=-1;
    function accept(value:Content){
      if(disposed||value.revision<=revision)return;
      revision=value.revision;setContent(value);
      const next={...defaults,...value.settings,...dirty.current};
      next.visualizer_style=window.PianoStyles.normalize(next.visualizer_style);
      const scenes=next.visualizer_scenes as Record<string,Values>;
      if(scenes?.neon&&!scenes.resonance)next.visualizer_scenes={...scenes,resonance:scenes.neon};
      settingsRef.current=next;
      setSettings(next);
      if(next.visualizer_on_top===true)void invoke("overlay_options",{kind:"visualizer",top:true}).catch(e=>setError(api.errorText(e)));
    }
    void listen<Content>("visualizer-content",e=>accept(e.payload)).then(async f=>{if(disposed){f();return;}stop=f;accept(await invoke<Content>("get_visualizer"));}).catch(e=>setError(api.errorText(e)));
    void listen<boolean>("visualizer-visibility",e=>{
      if(!e.payload&&appearance.current?.open)appearance.current.close("quiet");
      frame.current?.contentWindow?.postMessage({type:"converter-visibility",visible:e.payload},location.origin);
    }).then(f=>{if(disposed)f();else stopVisibility=f;}).catch(e=>setError(api.errorText(e)));
    void listen("visualizer-video-reveal-error",()=>setError("The video was saved, but its folder could not be opened.")).then(f=>{if(disposed)f();else stopRevealError=f;}).catch(e=>setError(api.errorText(e)));
    let stopHands=()=>{};
    void listen<{hash:string;revision:number}>("piano-split-changed",e=>{
      frame.current?.contentWindow?.postMessage({type:"converter-hands-changed",...e.payload},location.origin);
    }).then(f=>{if(disposed)f();else stopHands=f;}).catch(e=>setError(api.errorText(e)));
    let stopSoundFont=()=>{};
    void listen<string>("visualizer-soundfont-changed",e=>{if(!disposed&&typeof e.payload==="string")setSettings(s=>s.visualizer_soundfont===e.payload?s:{...s,visualizer_soundfont:e.payload});}).then(f=>{if(disposed)f();else stopSoundFont=f;}).catch(()=>{});
    return()=>{disposed=true;stop();stopVisibility();stopRevealError();stopSoundFont();stopHands();};
  },[]);
  useLayoutEffect(()=>{const handler=(event:MessageEvent)=>{
    if(event.source!==frame.current?.contentWindow||event.origin!==location.origin)return;
    if(event.data?.type==="converter-visualizer-ready")void emit("visualizer-ready",{filename:event.data.filename,loaded:event.data.loaded});
    if(event.data?.type==="converter-hands-saved")void emit("piano-hands-changed",{hash:event.data.hash,revision:event.data.revision}).catch(e=>setError(api.errorText(e)));
    if(event.data?.type==="converter-export-hands")void run(()=>dialog("converter_export",{id:event.data.filename,splitHands:true}));
    const panel=appearance.current;
    if(event.data?.type==="converter-open-appearance"&&panel){
      if(panel.open)panel.close();
      else{
        panel.returnValue="";
        panel.show();
        panel.querySelector<HTMLButtonElement>('[aria-selected="true"]')?.focus();
        frame.current?.contentWindow?.postMessage({type:"converter-appearance-opened"},location.origin);
      }
    }
    if(event.data?.type==="converter-open-render"&&panel?.open)panel.close("quiet");
    if(event.data?.type==="converter-close-appearance"&&panel?.open)panel.close();
    if(event.data?.type==="converter-import-soundfont")void importSoundFont().then(value=>{frame.current?.contentWindow?.postMessage({type:"converter-import-complete",filename:value?.filename},location.origin);});
    if(event.data?.type==="converter-settings-save"){const changed=Object.fromEntries(Object.entries(event.data.settings??{}).filter(([key])=>visualizerSetting(key)));edit(changed);if(typeof changed.visualizer_soundfont==="string")void emit("visualizer-soundfont-changed",changed.visualizer_soundfont).catch(()=>{});flush();}
    // WebKit tail calls can give postMessage the wrong sender; keep statement bodies.
    if(event.data?.type==="converter-fetch"){const {id,path,body}=event.data;const target=event.source as Window;void converterRequest(path,body).then(value=>{target.postMessage({type:"converter-fetch-result",id,value},location.origin);}).catch(e=>{target.postMessage({type:"converter-fetch-result",id,error:api.errorText(e)},location.origin);});}
  };window.addEventListener("message",handler);
    const visibility=()=>{frame.current?.contentWindow?.postMessage({type:"converter-visibility",visible:!document.hidden},location.origin);};
    const stop=()=>{flush();player.current?.setVisualizerActive?.(false);player.current?.postMessage({type:"converter-visibility",visible:false},location.origin);};
    document.addEventListener("visibilitychange",visibility);window.addEventListener("beforeunload",stop);
    return()=>{stop();window.removeEventListener("message",handler);document.removeEventListener("visibilitychange",visibility);window.removeEventListener("beforeunload",stop);};
  },[]);
  const sendVisualizer=()=>{frame.current?.contentWindow?.postMessage({type:"converter-visualize",filename:selected,settings:settingsRef.current,assetRoot:convertFileSrc("/","converter")},location.origin);};
  useEffect(()=>{if(player.current)sendVisualizer();},[content.revision]);
  useEffect(()=>{if(player.current)frame.current?.contentWindow?.postMessage({type:"converter-appearance",settings:Object.fromEntries(Object.entries(settings).filter(([key])=>visualizerSetting(key)))},location.origin);},[settings]);
  function setting(key:string,value:unknown){edit({[key]:value});}
  const style=window.PianoStyles.normalize(settings.visualizer_style);const scene=(settings.visualizer_scenes as Record<string,Values>??{})[style]??{};
  const rising=style==="lumen"&&scene.direction==="rising";
  const sheet=(scene.sheet??(style==="symphony"))===true;
  const background=window.PianoStyles.normalizeBackground(scene.mode||settings.visualizer_background);
  const effect=String(scene.effect??settings.visualizer_effect??"none");
  const strength=Number(scene.strength??settings.visualizer_effect_strength??25);
  function updateScene(changes:Values,reset=false){
    const scenes=settingsRef.current.visualizer_scenes as Record<string,Values>??{};
    setting("visualizer_scenes",{...scenes,[style]:reset?changes:{...scenes[style],...changes}});
  }
  function sceneSetting(key:string,value:unknown){updateScene({[key]:value});}
  function resetBackground(){
    const {media_url,media_type,color,dim,effect,strength,...kept}=scene;
    updateScene({keyboard:"theme",...kept,mode:"theme"},true);
  }
  function chooseStyle(value:string){setting("visualizer_style",value);flush();}
  const importSoundFont=()=>run(()=>dialog<{filename:string}|null>("converter_pick",{kind:"soundfont",device:null}));
  const title=displayName(selected.replace(/\.(mid|midi)$/i,"")).trim();
  return <div className="aux-window"><TitleBar label={title?`Visualizer · ${title}`:"Visualizer"} onError={setError}/><div className="visualizer-window">
      <section className="converter-player">
        {selected&&<iframe title="Piano visualizer" className="converter-visualizer" ref={frame} src="/converter/visualizer.html" onLoad={()=>{
          player.current=(frame.current?.contentWindow as PlayerWindow|null)??null;
          if(player.current)Object.assign(player.current,{parseMidi,writeMidi,loadVideoExporter:()=>import("./visualizer-export")});
          sendVisualizer();player.current?.postMessage({type:"converter-visibility",visible:!document.hidden},location.origin);
        }}/>}
        <dialog className="visualizer-appearance" aria-labelledby="visualizer-appearance-title" ref={appearance}
          onKeyDown={e=>{if(e.key==="Escape")e.currentTarget.close();}}
          onClose={e=>{
            flush();
            frame.current?.contentWindow?.postMessage({type:"converter-appearance-closed",quiet:e.currentTarget.returnValue==="quiet"},location.origin);
          }}>
          <div className="appearance-header">
            <h2 id="visualizer-appearance-title">Appearance</h2>
            <div className="navigation">
              <div role="tablist" aria-label="Appearance settings" onKeyDown={e=>{
                if(!["ArrowLeft","ArrowRight","Home","End"].includes(e.key))return;
                e.preventDefault();
                const n=appearanceTabs.length;
                const i=e.key==="Home"?0:e.key==="End"?n-1:(tab+(e.key==="ArrowRight"?1:n-1))%n;
                setTab(i);
                document.getElementById(`appearance-tab-${i}`)?.focus();
              }}>
                {appearanceTabs.map((name,i)=><button key={name} role="tab" id={`appearance-tab-${i}`}
                  tabIndex={tab===i?0:-1} aria-selected={tab===i} aria-controls={`appearance-panel-${i}`} onClick={()=>setTab(i)}>{name}</button>)}
              </div>
            </div>
            <label className="toggle"><input type="checkbox" checked={settings.visualizer_on_top===true} onChange={e=>{const value=e.target.checked;void invoke("overlay_options",{kind:"visualizer",top:value}).then(()=>setting("visualizer_on_top",value)).catch(e=>setError(api.errorText(e)));}}/>Stay on top</label>
            <button className="primary" onClick={()=>appearance.current?.close()}>Done</button>
          </div>
          <div role="tabpanel" id="appearance-panel-0" aria-labelledby="appearance-tab-0" hidden={tab!==0}>
            <StylePreviews value={style} settings={settings} onChange={chooseStyle}/>
            <div className="appearance-motion">
              <label className="toggle"><input type="checkbox" checked={(scene.animated_hands??(style==="lumen"))===true} onChange={e=>sceneSetting("animated_hands",e.target.checked)}/>Animated hands</label>
              <label className="toggle"><input type="checkbox" checked={scene.show_clothing!==false} onChange={e=>sceneSetting("show_clothing",e.target.checked)}/>Show clothing</label>
              <label className="toggle"><input type="checkbox" checked={(scene.camera_motion??(style==="lumen"))===true} onChange={e=>sceneSetting("camera_motion",e.target.checked)}/>Camera movement</label>
              <span className="help">Saved for {window.PianoStyles.styles[style].name}</span>
              <button className="text-button" disabled={!selected||busy} onClick={sendVisualizer}>Reload visualizer</button>
            </div>
          </div>
          <div role="tabpanel" id="appearance-panel-1" aria-labelledby="appearance-tab-1" hidden={tab!==1}>
            <div className="appearance-row">
              <label className="field">Key style<select value={window.PianoStyles.normalizeKeyboard(scene.keyboard)} onChange={e=>sceneSetting("keyboard",e.target.value)}>{Object.entries(window.PianoStyles.keyboardStyles).map(([id,label])=><option key={id} value={id}>{label}</option>)}</select></label>
              <label className="field">Note style<select value={window.PianoStyles.normalizeNoteStyle(scene.notes)} onChange={e=>sceneSetting("notes",e.target.value)}>{Object.entries(window.PianoStyles.noteStyles).map(([id,label])=><option key={id} value={id}>{label}</option>)}</select></label>
              {style==="lumen"&&<label className="field">Note direction<select value={rising?"rising":"falling"} onChange={e=>sceneSetting("direction",e.target.value)}><option value="falling">Falling</option><option value="rising">Rising</option></select></label>}
              <label className="field">{rising?"Rising speed":"Falling speed"}<input type="number" min="50" max="800" value={String(settings.visualizer_speed)} onChange={e=>{const speed=e.target.valueAsNumber;if(e.target.validity.valid)setting("visualizer_speed",speed);else setSettings(s=>({...s,visualizer_speed:e.target.value}));}} onBlur={e=>{if(!e.target.validity.valid)setting("visualizer_speed",Math.min(800,Math.max(50,+e.target.value)));}} required/></label>
            </div>
            <div className="appearance-row">
              <label className="field">Note coloring<select value={String(settings.hand_color_mode)} onChange={e=>setting("hand_color_mode",e.target.value)}><option value="hands">Left / right hand</option><option value="tracks">By track</option></select></label>
              <label className="field">Left hand color<input type="color" disabled={settings.hand_color_mode==="tracks"} value={String(settings.hand_left_color)} onChange={e=>setting("hand_left_color",e.target.value)}/></label>
              <label className="field">Right hand color<input type="color" disabled={settings.hand_color_mode==="tracks"} value={String(settings.hand_right_color)} onChange={e=>setting("hand_right_color",e.target.value)}/></label>
              <div className="appearance-toggles">
                <label className="toggle"><input type="checkbox" checked={!!settings.visualizer_labels} onChange={e=>setting("visualizer_labels",e.target.checked)}/>Show key labels</label>
                <label className="toggle"><input type="checkbox" checked={!!settings.visualizer_particles} onChange={e=>setting("visualizer_particles",e.target.checked)}/>Particle effects</label>
                <label className="toggle" title="Lower preview resolution for smoother playback. Video exports keep their selected quality."><input type="checkbox" checked={settings.visualizer_performance_mode===true} onChange={e=>setting("visualizer_performance_mode",e.target.checked)}/>Performance mode</label>
              </div>
            </div>
          </div>
          <div role="tabpanel" id="appearance-panel-2" aria-labelledby="appearance-tab-2" hidden={tab!==2}>
            <div className="appearance-row">
              <label className="field">Background type<select value={background} onChange={e=>sceneSetting("mode",e.target.value)}>
                <option value="theme">Match theme</option>
                <optgroup label="Piano styles">{Object.entries(window.PianoStyles.styles).map(([id,theme])=><option key={id} value={id}>{theme.name}</option>)}</optgroup>
                <option value="solid">Solid color</option><option value="spotlight">Spotlight</option><option value="image">Image</option><option value="video">Video</option>
              </select></label>
              <label className="field">Background color<input type="color" disabled={background!=="solid"&&background!=="spotlight"} value={String(scene.color??settings.visualizer_background_color??"#172033")} onChange={e=>sceneSetting("color",e.target.value)}/></label>
              <label className="field">Background dim<input type="range" min="0" max="80" disabled={background!=="image"&&background!=="video"} value={Number(scene.dim??25)} onChange={e=>sceneSetting("dim",+e.target.value)}/></label>
              <button disabled={busy} onClick={()=>void run(async()=>{const value=await dialog<{url?:string;type?:string}|null>("converter_pick",{kind:"background",device:null});if(value?.url)updateScene({mode:value.type??"image",media_type:value.type??"image",media_url:value.url});})}>Choose background…</button>
            </div>
            <div className="appearance-row">
              <label className="field">Ambient effect<select value={effect} onChange={e=>updateScene({effect:e.target.value,strength})}>
                <option value="none">None</option><option value="stars">Floating stars</option><option value="waves">Sound waves</option><option value="grid">Moving grid</option>
              </select></label>
              <label className="field">Effect strength<input type="range" min="0" max="100" disabled={effect==="none"} value={strength} onChange={e=>sceneSetting("strength",+e.target.value)}/></label>
              <button disabled={busy||(background==="theme"&&!scene.media_url&&effect==="none"&&scene.color==null&&scene.dim==null&&scene.strength==null)} onClick={resetBackground}>Reset background</button>
            </div>
          </div>
          <div role="tabpanel" id="appearance-panel-3" aria-labelledby="appearance-tab-3" hidden={tab!==3}>
            <label className="toggle"><input type="checkbox" checked={sheet} onChange={e=>sceneSetting("sheet",e.target.checked)}/>Sheet music in background</label>
            <div className="appearance-row">
              <label className="field">Sheet music style<select disabled={!sheet} value={window.PianoStyles.normalizeSheetStyle(scene.sheet_style)} onChange={e=>sceneSetting("sheet_style",e.target.value)}>{Object.entries(window.PianoStyles.sheetStyles).map(([id,label])=><option key={id} value={id}>{label}</option>)}</select></label>
              <label className="field">Sheet music hit color<input type="color" disabled={!sheet} value={String(scene.sheet_hit_color??"#f7ab3e")} onChange={e=>sceneSetting("sheet_hit_color",e.target.value)}/></label>
            </div>
          </div>
        </dialog>
      </section>
      {error&&<p role="alert">{error}</p>}
    </div></div>;
}
