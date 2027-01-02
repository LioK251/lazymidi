import {useEffect,useLayoutEffect,useMemo,useRef,useState} from "react";
import type {ReactNode} from "react";
import {GraphicalMeasure,OpenSheetMusicDisplay,PointF2D} from "opensheetmusicdisplay";
import {Midi} from "@tonejs/midi";
import {parseMidi,writeMidi} from "midi-file";
import {convertFileSrc,invoke} from "@tauri-apps/api/core";
import {emit,listen} from "@tauri-apps/api/event";
import * as api from "./backend";
import {converterRequest,defaults,displayName,visualizerSetting} from "./converter-api";
import type {PianoContent,PianoOptions,Values} from "./converter-api";
import {createScore,drawPages,pageAspect,pageWidth,scoreBeatAt,scoreCursor,scoreLayout,scorePosition} from "./piano-score";
import type {ScoreLayout} from "./piano-score";
import {printPiano} from "./piano-print";

const viewKey="lazymidi.piano-view.v1";
type View={pages:boolean;zoom:"width"|"page"|number};
function loadView():View {
  try{
    const value=JSON.parse(localStorage.getItem(viewKey)??"{}");
    const pages=value?.pages===true,zoom=value?.zoom;
    const valid=pages&&zoom==="page"||typeof zoom==="number"&&zoom>=.25&&zoom<=3;
    return {pages,zoom:valid?zoom:"width"};
  }catch{return {pages:false,zoom:"width"};}
}

export default function PianoSheet({content,revision,busy,active=true,onGenerate,onOpen,onError,viewOptions}:{
  content:PianoContent;revision:number;busy:boolean;active?:boolean;
  onGenerate:(options:PianoOptions)=>void;onOpen:()=>void;onError:(message:string)=>void;viewOptions:ReactNode;
}) {
  const container=useRef<HTMLDivElement>(null),paper=useRef<HTMLDivElement>(null),frame=useRef<HTMLIFrameElement>(null);
  const renderer=useRef<OpenSheetMusicDisplay|null>(null);
  const layout=useRef<ScoreLayout>({starts:[],measures:[],lines:[],notes:new WeakMap()});
  const geometry=useRef({pages:[] as HTMLElement[],pageTops:[] as number[],tops:[] as number[],bottoms:[] as number[],scale:1});
  const anchor=useRef<{beat:number;offset:number;left:number;paged:boolean}|null>(null);
  const ready=useRef<{revision:number;loaded:boolean}|null>(null);
  const clock=useRef(0);
  const restoreTime=useRef<number|null>(null);
  const previous=useRef<PianoContent|null>(null);
  const [follow,setFollow]=useState(true),[renderError,setRenderError]=useState(""),[loading,setLoading]=useState(true);
  const [playerHeight,setPlayerHeight]=useState(96);
  const [exporting,setExporting]=useState(false);
  const title=displayName(content.midi_filename.replace(/\.(mid|midi)$/i,"")).trim();
  const followRef=useRef(follow);followRef.current=follow;
  const [view,setView]=useState(loadView);
  const viewRef=useRef(view);viewRef.current=view;
  const [zoomPercent,setZoomPercent]=useState(100);
  const [position,setPosition]=useState({page:1,total:1,bar:1});
  const currentPosition=useRef(position);
  function changeView(next:View){
    setView(next);
    try{localStorage.setItem(viewKey,JSON.stringify(next));}catch{onError("Could not save piano view settings.");}
  }
  const requestRef=useRef({content,revision,active,busy});requestRef.current={content,revision,active,busy};
  const windowVisible=useRef(true);
  const settings=useRef<Values>({...defaults});
  const [tracks,setTracks]=useState(content.track_ids);
  const [split,setSplit]=useState(String(content.split));
  const [rhythm,setRhythm]=useState(content.rhythm);
  const midi=useMemo(()=>new Midi(Uint8Array.from(atob(content.midi_base64),c=>c.charCodeAt(0))),[content.midi_base64]);
  const timeline=useMemo(()=>({midi,timing:content.timing??[],times:content.timing?.map(point=>point.time)??[],beats:content.timing?.map(point=>point.beat)??[]}),[midi,content.timing]);
  const timelineRef=useRef(timeline);timelineRef.current=timeline;

  function showPosition(page:number,beat:number){
    const total=Math.max(1,geometry.current.pages.length);
    const bar=scorePosition(layout.current.measures,beat)+1;
    const last=currentPosition.current;
    if(last.page!==page+1||last.bar!==bar||last.total!==total){
      currentPosition.current={page:page+1,total,bar};
      setPosition(currentPosition.current);
    }
  }
  function rememberPosition(){
    const panel=container.current,{tops,bottoms,scale}=geometry.current;
    if(!panel||!layout.current.lines.length||!tops.length||followRef.current)return;
    const top=panel.scrollTop+1;
    const index=top<bottoms[0]?0:Math.min(scorePosition(bottoms,top)+1,tops.length-1);
    const line=layout.current.lines[index];
    let beat=line.beats[scorePosition(line.positions,(panel.scrollLeft+24)/scale)];
    // A reflow can put the previously visible measure in the middle of a longer system.
    if(anchor.current){
      const previous=scoreCursor(layout.current,anchor.current.beat);
      if(previous?.system===line.system&&previous.x*scale>=panel.scrollLeft&&previous.x*scale<=panel.scrollLeft+panel.clientWidth)
        beat=anchor.current.beat;
    }
    anchor.current={beat,offset:(tops[index]-panel.scrollTop)/scale,left:panel.scrollLeft/scale,paged:viewRef.current.pages};
    showPosition(line.page,beat);
  }
  function turn(direction:number,wholePage=false){
    const panel=container.current,{pageTops,tops,bottoms}=geometry.current;
    if(!panel||!tops.length||!layout.current.lines.length||requestRef.current.busy)return;
    followRef.current=false;setFollow(false);
    const top=panel.scrollTop,height=panel.clientHeight;
    const page=currentPosition.current.page-1;
    if(viewRef.current.pages&&(wholePage||viewRef.current.zoom==="page")){
      panel.scrollTop=Math.max(0,(pageTops[page+direction]??pageTops[page])-12);
      panel.scrollLeft=0;
    }else{
      // Advance to the first clipped system, or back up by as many whole systems as fit.
      const index=direction>0?bottoms.findIndex(bottom=>bottom>top+height-1)
        :tops.findIndex(y=>y>=top-height+24);
      const next=(tops[index]??top)-12;
      panel.scrollTop=direction*(next-top)>1?next:Math.max(0,top+height*direction);
    }
    rememberPosition();
  }
  useEffect(()=>{
    const panel=container.current;
    const manual=(event:Event)=>turn((event as CustomEvent<number>).detail);
    panel?.addEventListener("manual-scroll",manual);
    return ()=>panel?.removeEventListener("manual-scroll",manual);
  },[]);
  function updateCursor(time:number){
    clock.current=time;
    const osmd=renderer.current,scroller=container.current;
    if(!osmd?.IsReadyToRender()||!scroller)return;
    const {midi,timing,times}=timelineRef.current;
    let beat=midi.header.secondsToTicks(Math.max(0,time))/midi.header.ppq;
    if(timing.length>1){
      const index=Math.min(scorePosition(times,time),timing.length-2),a=timing[index],b=timing[index+1];
      beat=a.beat+(time-a.time)/(b.time-a.time)*(b.beat-a.beat);
    }
    const position=scoreCursor(layout.current,Math.max(0,beat));
    if(!position)return;
    const {system,x,page}=position,box=system.PositionAndShape;
    const bottom=system.StaffLines.at(-1)!.PositionAndShape.AbsolutePosition.y+4;
    const marker=osmd.cursor.cursorElement,{scale,pages}=geometry.current;
    if(pages[page]&&marker.parentElement!==pages[page])pages[page].append(marker);
    marker.width=12;
    marker.style.left="0px";marker.style.top="0px";
    marker.style.transform=`translate3d(${x*scale-marker.width/2}px, ${box.AbsolutePosition.y*scale}px, 0)`;
    marker.height=Math.round((bottom-box.AbsolutePosition.y)*scale);
    if(followRef.current){
      showPosition(page,beat);
      const bounds=marker.getBoundingClientRect(),viewport=scroller.getBoundingClientRect();
      const margin=24,top=bounds.top+box.BorderTop*scale;
      const height=Math.min((box.BorderBottom-box.BorderTop)*scale,viewport.height-margin*2);
      if(time<=0){scroller.scrollTop=0;scroller.scrollLeft=0;}
      else if(viewRef.current.zoom==="page")scroller.scrollTop=Math.max(0,geometry.current.pageTops[page]-12);
      else if(top+height>viewport.bottom-margin+1||top<viewport.top+margin-1)scroller.scrollTop+=top-viewport.top-margin;
      if(bounds.right>viewport.right-24)scroller.scrollLeft+=bounds.right-viewport.right+24;
      else if(bounds.left<viewport.left+24)scroller.scrollLeft+=bounds.left-viewport.left-24;
    }
  }

  function reportReady(loaded:boolean){
    const value={revision:requestRef.current.revision,loaded};
    if(ready.current?.revision===value.revision&&ready.current.loaded===loaded)return;
    ready.current=value;
    void emit("piano-sheet-ready",value).catch(e=>onError(api.errorText(e)));
  }

  function redraw(){
    const osmd=renderer.current,node=paper.current,scroller=container.current;
    if(!osmd?.IsReadyToRender()||!node||!scroller||!requestRef.current.active)return;
    try{
      const {pages:paged,zoom}=viewRef.current;
      const rebuild=!paged||!layout.current.lines.length;
      if(paged){
        node.style.minWidth="0";
        if(rebuild)drawPages(osmd,node);
        const available=Math.max(1,scroller.clientWidth-24);
        const width=typeof zoom==="number"?zoom*pageWidth
          :zoom==="width"?available:Math.min(available,Math.max(1,scroller.clientHeight-24)*pageAspect);
        node.style.width=Math.floor(width)+"px";
        setZoomPercent(Math.round(width/pageWidth*100));
      }else{
        node.style.width="";node.style.minWidth="280px";
        const scale=typeof zoom==="number"?zoom:1;
        setZoomPercent(Math.round(scale*100));
        osmd.Zoom=scale*.8;osmd.render();
        const measures=osmd.GraphicSheet.MeasureList.flat().filter(Boolean),rules=osmd.EngravingRules;
        const minimum=Math.max(0,...measures.map(m=>m.minimumStaffEntriesWidth+m.endInstructionsWidth))+Math.max(0,...measures.map(m=>m.beginInstructionsWidth));
        const width=Math.ceil((minimum+rules.PageLeftMargin+rules.PageRightMargin+rules.SystemLeftMargin+rules.SystemRightMargin)*10*osmd.Zoom);
        // Overcompressing a measure can reverse the engraver's note positions.
        if(width>node.clientWidth){node.style.minWidth=`${Math.max(280,width)}px`;osmd.render();}
      }
      if(rebuild){
        layout.current=scoreLayout(osmd.GraphicSheet);
        if(!layout.current.lines.length)throw new Error("No measures could be laid out.");
        osmd.cursor.show();
        osmd.cursor.cursorElement.classList.add("piano-score-cursor");osmd.cursor.cursorElement.alt="";
      }
      const pages=Array.from(node.querySelectorAll<HTMLElement>("div[id^=osmdCanvasPage]"));
      const scale=10*osmd.Zoom*(paged?parseFloat(node.style.width)/pageWidth:1);
      const origin=scroller.getBoundingClientRect().top-scroller.scrollTop;
      const pageTops=pages.map(page=>page.getBoundingClientRect().top-origin);
      const tops:number[]=[],bottoms:number[]=[];
      for(const {system,page} of layout.current.lines){
        const box=system.PositionAndShape,y=(pageTops[page]??0)+box.AbsolutePosition.y*scale;
        tops.push(y+box.BorderTop*scale);bottoms.push(y+box.BorderBottom*scale);
      }
      geometry.current={pages,pageTops,scale,tops,bottoms};
      if(!followRef.current&&anchor.current){
        const {beat,offset,left,paged:wasPaged}=anchor.current;
        const index=scorePosition(layout.current.starts,beat);
        const page=layout.current.lines[index].page;
        const firstOnPage=layout.current.lines[index-1]?.page!==page;
        const showPage=paged&&(zoom==="page"||firstOnPage&&(!wasPaged||offset>0));
        const distance=paged===wasPaged?offset*scale:12;
        scroller.scrollTop=Math.max(0,showPage?pageTops[page]-12:tops[index]-distance);
        scroller.scrollLeft=paged===wasPaged?left*scale:0;
        const x=scoreCursor(layout.current,beat)!.x*scale;
        if(x<scroller.scrollLeft||x>scroller.scrollLeft+scroller.clientWidth-24)scroller.scrollLeft=Math.max(0,x-24);
      }
      rememberPosition();
      updateCursor(clock.current);
      setRenderError("");reportReady(true);
    }catch(e){layout.current={starts:[],lines:[],measures:[],notes:new WeakMap()};setRenderError(api.errorText(e));reportReady(false);}
  }

  function seekScore(x:number,y:number,target:EventTarget){
    const osmd=renderer.current;
    if(!osmd?.IsReadyToRender()||busy||!active||renderError)return;
    let node=target instanceof Element?target:null,beat:number|undefined;
    while(node&&beat===undefined){beat=layout.current.notes.get(node);node=node.parentElement;}
    if(beat===undefined){
      const page=target instanceof Element?target.closest<HTMLElement>("div[id^=osmdCanvasPage]"):null;
      if(viewRef.current.pages){
        if(!page)return;
        const box=page.getBoundingClientRect(),{pages,scale}=geometry.current;
        beat=scoreBeatAt(layout.current,pages.indexOf(page),(x-box.left)/scale,(y-box.top)/scale);
        if(beat===undefined)return;
      }else{
        const score=osmd.GraphicSheet,point=score.svgToOsmd(score.domToSvg(new PointF2D(x,y)));
        const timestamp=score.GetNearestNote(point,new PointF2D(2,2))?.sourceNote.getAbsoluteTimestamp()
          ??score.tryGetTimeStampFromPosition(point)??score.GetNearestObject<GraphicalMeasure>(point,GraphicalMeasure.name)?.parentSourceMeasure.AbsoluteTimestamp;
        if(!timestamp)return;
        beat=timestamp.RealValue*4;
      }
    }
    const {midi,timing,beats}=timelineRef.current;
    let time=midi.header.ticksToSeconds(beat*midi.header.ppq);
    if(timing.length>1){
      const index=Math.min(scorePosition(beats,beat),timing.length-2),a=timing[index],b=timing[index+1];
      time=a.time+(beat-a.beat)/(b.beat-a.beat)*(b.time-a.time);
    }
    if(!Number.isFinite(time))return;
    time=Math.max(0,time);
    if(restoreTime.current!==null)restoreTime.current=time;
    else send({type:"converter-seek",revision:requestRef.current.revision,time});
    updateCursor(time);
  }

  useLayoutEffect(()=>{
    const scroller=container.current;
    const last=previous.current;
    if(last?.hands?.hash&&last.hands.hash===content.hands?.hash&&last.midi_base64===content.midi_base64
      &&last.midi_filename===content.midi_filename&&last.rhythm===content.rhythm){
      restoreTime.current=clock.current>0?clock.current:null;
    }else{
      anchor.current=null;clock.current=0;restoreTime.current=null;
      if(scroller){scroller.scrollTop=0;scroller.scrollLeft=0;}
    }
    previous.current=content;
  },[revision]);
  useEffect(()=>{
    let disposed=false,resizeFrame=0;
    setLoading(true);setRenderError("");ready.current=null;
    layout.current={starts:[],measures:[],lines:[],notes:new WeakMap()};
    geometry.current={pages:[],pageTops:[],tops:[],bottoms:[],scale:1};
    const node=paper.current!;
    node.replaceChildren();
    const osmd=createScore(node,view.pages?"pages":"continuous");
    void osmd.load(content.musicxml).then(()=>{
      if(disposed)return;
      renderer.current=osmd;
      redraw();
      setLoading(false);
    }).catch(e=>{if(!disposed){setLoading(false);setRenderError(api.errorText(e));reportReady(false);}});
    let width=0;
    const observer=new ResizeObserver(entries=>{
      const next=entries[0]?.contentRect.width??0;
      if(next<=0)return;
      cancelAnimationFrame(resizeFrame);resizeFrame=requestAnimationFrame(()=>{
        if(next!==width||viewRef.current.zoom==="page"){width=next;redraw();}else updateCursor(clock.current);
      });
    });
    observer.observe(container.current!);
    return()=>{disposed=true;observer.disconnect();cancelAnimationFrame(resizeFrame);osmd.clear();if(renderer.current===osmd)renderer.current=null;};
  },[content.musicxml,midi,revision,view.pages]);
  useEffect(redraw,[view.zoom,active]);
  useEffect(()=>{if(follow)updateCursor(clock.current);else rememberPosition();},[follow]);
  useEffect(()=>{setTracks(content.track_ids);setSplit(String(content.split));setRhythm(content.rhythm);},[content]);

  // WebKit tail calls can give postMessage the wrong sender; keep statement bodies.
  const send=(value:object)=>{frame.current?.contentWindow?.postMessage(value,location.origin);};
  const sendVisibility=()=>send({type:"converter-visibility",visible:requestRef.current.active&&!requestRef.current.busy&&windowVisible.current&&!document.hidden});
  function loadPlayer(){
    const current=requestRef.current;
    if(frame.current?.contentWindow)Object.assign(frame.current.contentWindow,{parseMidi,writeMidi});
    send({type:"converter-visualize",filename:current.content.midi_filename,revision:current.revision,
      midiBase64:current.content.midi_base64,hands:current.content.hands,settings:settings.current,assetRoot:convertFileSrc("/","converter")});
    sendVisibility();
  }
  useEffect(()=>{loadPlayer();},[revision]);
  useEffect(sendVisibility,[busy,active]);
  // Pause while the iframe's document is still attached.
  useLayoutEffect(()=>{
    let disposed=false,stopVisibility=()=>{};
    void converterRequest<Values>("/api/settings").then(value=>{if(!disposed){settings.current={...defaults,...value};send({type:"converter-appearance",settings:settings.current});}}).catch(e=>onError(api.errorText(e)));
    const handle=(event:MessageEvent)=>{
      if(event.source!==frame.current?.contentWindow||event.origin!==location.origin)return;
      const data=event.data;
      if(data?.type==="converter-visualizer-ready"&&data.revision===requestRef.current.revision&&restoreTime.current!==null){
        const time=restoreTime.current;restoreTime.current=null;
        if(data.loaded)send({type:"converter-seek",revision:data.revision,time});
      }
      if(data?.type==="converter-playback"&&data.revision===requestRef.current.revision&&Number.isFinite(data.time)&&restoreTime.current===null)updateCursor(data.time);
      if(data?.type==="converter-player-size"&&Number.isFinite(data.height))setPlayerHeight(Math.max(64,Math.min(220,data.height)));
      if(data?.type==="converter-fetch"){
        const target=event.source as Window;
        void converterRequest(data.path,data.body).then(value=>{target.postMessage({type:"converter-fetch-result",id:data.id,value},location.origin);})
          .catch(e=>{target.postMessage({type:"converter-fetch-result",id:data.id,error:api.errorText(e)},location.origin);});
      }
      if(data?.type==="converter-import-soundfont")void api.whilePaused(()=>invoke<{filename:string}|null>("converter_pick",{kind:"soundfont",device:null}))
        .catch(e=>{onError(api.errorText(e));return null;})
        .then(value=>send({type:"converter-import-complete",filename:value?.filename}));
      if(data?.type==="converter-settings-save"){
        const changed=Object.fromEntries(Object.entries(data.settings??{}).filter(([key])=>visualizerSetting(key)));
        settings.current={...settings.current,...changed};
        if(typeof changed.visualizer_soundfont==="string")void emit("visualizer-soundfont-changed",changed.visualizer_soundfont).catch(()=>{});
        void converterRequest("/api/settings",changed).catch(e=>onError(api.errorText(e)));
      }
    };
    const visibility=()=>sendVisibility();
    const playerWindow=frame.current?.contentWindow as (Window&{setVisualizerActive?:(visible:boolean)=>void})|null;
    const stop=()=>{playerWindow?.setVisualizerActive?.(false);playerWindow?.postMessage({type:"converter-visibility",visible:false},location.origin);};
    window.addEventListener("message",handle);document.addEventListener("visibilitychange",visibility);window.addEventListener("beforeunload",stop);
    let stopSoundFont=()=>{};
    void listen<string>("visualizer-soundfont-changed",e=>{
      if(disposed||typeof e.payload!=="string"||settings.current.visualizer_soundfont===e.payload)return;
      settings.current={...settings.current,visualizer_soundfont:e.payload};
      send({type:"converter-appearance",settings:settings.current});
    }).then(f=>{if(disposed)f();else stopSoundFont=f;}).catch(()=>{});
    void listen<boolean>("sheet-visibility",e=>{windowVisible.current=e.payload;sendVisibility();}).then(f=>{if(disposed)f();else stopVisibility=f;});
    return()=>{disposed=true;stop();stopVisibility();stopSoundFont();window.removeEventListener("message",handle);document.removeEventListener("visibilitychange",visibility);window.removeEventListener("beforeunload",stop);};
  },[]);

  async function exportScore(print:boolean){
    if(exporting||busy||loading||renderError)return;
    setExporting(true);
    try{
      const player=frame.current?.contentWindow as (Window&{pausePianoPlayback?:()=>Promise<void>})|null;
      await player?.pausePianoPlayback?.();
      await api.whilePaused(async()=>{
        if(print)await printPiano(content.musicxml,title);
        else await invoke("export_piano_sheet",{expectedRevision:revision});
      });
    }catch(error){onError(api.errorText(error));}
    finally{setExporting(false);sendVisibility();}
  }

  return <section className="piano-sheet" hidden={!active}>
    <div className="sheet-tools sheet-toolbar">
      <button disabled={busy} onClick={onOpen}>Open MIDI</button>
      <details name="piano-tools" className="piano-score-options"><summary>Tracks & rhythm</summary><div className="piano-score-panel">
        <fieldset><legend>MIDI source tracks</legend>{content.tracks.map(track=><label className="toggle" key={track.id}>
          <input type="checkbox" checked={tracks.includes(track.id)} onChange={e=>setTracks(v=>e.target.checked?[...v,track.id]:v.filter(t=>t!==track.id))}/>{displayName(track.name)}
        </label>)}</fieldset>
        <label>Staff split (C4 = 60)<input aria-label="Staff split" type="number" min="21" max="108" value={split} onChange={e=>setSplit(e.target.value)}/></label>
        <label>Rhythm<select value={rhythm} onChange={e=>setRhythm(e.target.value as PianoContent["rhythm"])}><option value="readable">Readable (adaptive)</option><option value="clean">Clean (eighths)</option><option value="normal">Standard (sixteenths)</option><option value="fine">Detailed (thirty-seconds)</option></select></label>
        {content.estimated_tempo&&<p className="help">Score rhythm estimated at {content.estimated_tempo} BPM. Playback keeps the original performance.</p>}
        <button disabled={busy||!tracks.length||!split.trim()||!Number.isInteger(+split)||+split<21||+split>108} onClick={e=>{onGenerate({track_ids:tracks,split:+split,rhythm});e.currentTarget.closest("details")!.open=false;}}>Apply to score</button>
      </div></details>
      <details name="piano-tools" className="piano-score-options"><summary>Export</summary><div className="piano-score-panel">
        <button disabled={exporting||busy||loading||!!renderError} onClick={()=>void exportScore(false)}>Export MusicXML</button>
        <button disabled={exporting||busy||loading||!!renderError} onClick={()=>void exportScore(true)}>Print / Save PDF</button>
        {exporting&&<p role="status">Preparing export…</p>}
      </div></details>
      <label><input type="checkbox" checked={follow} onChange={e=>setFollow(e.target.checked)}/>Follow</label>
      <div className="piano-position">
        {view.pages&&<>
          <button aria-label="Previous page" disabled={position.page<=1||loading||busy} onClick={()=>turn(-1,true)}>‹</button>
          <span>Page {position.page} / {position.total}</span>
          <button aria-label="Next page" disabled={position.page>=position.total||loading||busy} onClick={()=>turn(1,true)}>›</button>
        </>}
        <span>Measure {position.bar}</span>
      </div>
      <details name="piano-tools" className="sheet-view-options"><summary>View</summary><div className="sheet-view-panel">
        <label>Layout<select value={view.pages?"pages":"continuous"} onChange={e=>changeView({pages:e.target.value==="pages",zoom:"width"})}>
          <option value="pages">A4 pages</option><option value="continuous">Continuous</option>
        </select></label>
        {view.pages&&<div className="piano-fit">
          <button aria-pressed={view.zoom==="width"} onClick={()=>changeView({...view,zoom:"width"})}>Fit width</button>
          <button aria-pressed={view.zoom==="page"} onClick={()=>changeView({...view,zoom:"page"})}>Fit page</button>
        </div>}
        <label>Zoom {zoomPercent}%<input aria-label="Sheet zoom" type="range" min="0.25" max="3" step="0.05" value={zoomPercent/100} onChange={e=>changeView({...view,zoom:+e.target.value})}/></label>{viewOptions}
      </div></details>
    </div>
    {loading&&<p role="status">Drawing score…</p>}
    {renderError&&<p role="alert">Could not draw this score: {renderError}</p>}
    <div className={"piano-score-scroll"+(view.pages?" piano-pages":"")} ref={container} tabIndex={0} aria-label="Piano notation" onScroll={rememberPosition} onWheel={()=>setFollow(false)} onTouchMove={()=>setFollow(false)}
      onPointerDown={e=>{const bounds=e.currentTarget.getBoundingClientRect();if(e.clientX>=bounds.right-18||e.clientY>=bounds.bottom-18)setFollow(false);}}
      onKeyDown={e=>{
        if(e.defaultPrevented)return;
        if(["PageUp","PageDown"].includes(e.key)){e.preventDefault();turn(e.key==="PageDown"?1:-1);}
        else if(["ArrowUp","ArrowDown","ArrowLeft","ArrowRight","Home","End"].includes(e.key))setFollow(false);
      }}>
      <div className="piano-score-paper" ref={paper} onClick={e=>seekScore(e.clientX,e.clientY,e.target)}/>
    </div>
    <iframe title="Piano playback" className="piano-score-player" ref={frame} src="/converter/visualizer.html?score=1" style={{height:playerHeight}} onLoad={loadPlayer}/>
  </section>;
}
