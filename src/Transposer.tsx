import {useNoticeText} from "./notices";
import { useState,useRef,useEffect,type KeyboardEvent } from "react";
import * as api from "./backend";
import { codeToHid,keyLabel } from "./Piano88";

type Binding="up"|"down"|"next_shortcut"|"previous_shortcut"|"pause_shortcut";

export default function Transposer({state,profile,save,send,busy}: {
  state:api.Snapshot; profile:api.Profile; save:(f:(p:api.Profile)=>void)=>void;
  send:(type:string,fields?:Record<string,unknown>)=>unknown; busy:boolean;
}) {
  const captureReason=useRef(Symbol("transpose-binding"));
  useEffect(()=>()=>{void api.pauseOutput(captureReason.current,false);},[]);
  const [sequence,setSequence]=useState<string|null>(null);
  const [newStep,setNewStep]=useState("0");
  const [editingIndex,setEditingIndex]=useState<number|null>(null);
  const [editingValue,setEditingValue]=useState("");
  const [capture,setCapture]=useState<Binding|null>(null);
  const [error,setError]=useState("");
  const config=profile.transpose;
  const status=state.transpose;
  const statusError=useNoticeText(state.settings.detect_transposition?null:status.error);
  useEffect(()=>{setSequence(null);setEditingIndex(null);setError("");},[profile.id]);
  function commitSequence(values:number[]){
    setSequence(null);
    setError("");
    save(p=>{p.transpose.sequence=values;});
  }
  function addStep(){
    const trimmed=newStep.trim();
    const val=Number(trimmed);
    if(!trimmed||!/^[+-]?\d+$/.test(trimmed)||val < -50||val > 50){
      setError("Enter a whole number from −50 to 50.");
      return;
    }
    if(config.sequence.length>=512){
      setError("Sequence can have up to 512 values.");
      return;
    }
    commitSequence([...config.sequence,val]);
  }
  function removeStep(index:number){
    if(config.sequence.length<=1)return;
    if(editingIndex===index)setEditingIndex(null);
    commitSequence(config.sequence.filter((_,i)=>i!==index));
  }
  function startEditStep(index:number){
    setEditingIndex(index);
    setEditingValue(String(config.sequence[index]));
    setError("");
    if(!status.busy)transpose("select",{index});
  }
  function commitEditStep(index:number){
    const trimmed=editingValue.trim();
    const val=Number(trimmed);
    if(!trimmed||!/^[+-]?\d+$/.test(trimmed)||val < -50||val > 50){
      setError("Enter a whole number from −50 to 50.");
      setEditingIndex(null);
      return;
    }
    setEditingIndex(null);
    if(val!==config.sequence[index]){
      const next=[...config.sequence];
      next[index]=val;
      commitSequence(next);
    }
  }
  function stopCapture(){setCapture(null);void api.pauseOutput(captureReason.current,false);}
  function captureKey(event:KeyboardEvent<HTMLButtonElement>,binding:Binding){
    if(capture!==binding)return;
    event.preventDefault();event.stopPropagation();
    if(event.code==="Escape"){stopCapture();return;}
    const hid=codeToHid(event.code);
    if(hid===null){setError("That key is not supported. Choose another key or press Escape.");return;}
    if(hid>=224&&hid<=231)return;
    if(binding==="up"||binding==="down"){
      if(hid>=104){setError("Use a supported key such as an arrow or F1–F12.");return;}
      save(p=>{p.transpose[binding]=hid;});
    }else{
      const shortcut=[event.ctrlKey?"Ctrl":null,event.altKey?"Alt":null,event.shiftKey?"Shift":null,event.metaKey?"Super":null,event.code].filter(Boolean).join("+");
      save(p=>{p.transpose[binding]=shortcut;});
    }
    setError("");stopCapture();
  }
  const transpose=(action:string,extra={})=>send("transpose",{action,...extra});
  return <div className="split transposer">
    <section className="primary-panel">
      <div className="section-heading"><h1>Transposer</h1></div>
      <label className="field">Sequence<input value={sequence??config.sequence.join(" ")} placeholder="e.g. 0 +2 -3 +5" onChange={e=>{
        const text=e.target.value;setSequence(text);
        const trimmed=text.trim();
        if(!trimmed){setError("Enter at least one whole number from −50 to 50.");return;}
        if(!/^[+-]?\d+(?:[\s,]+[+-]?\d+)*$/.test(trimmed)) {setError("Enter whole numbers separated by spaces or commas (e.g. 0 +2 -3).");return;}
        const values=trimmed.split(/[\s,]+/).map(Number);
        if(values.length>512||values.some(v=>!Number.isInteger(v)||v < -50 || v > 50)) {setError("Use values from −50 to 50 (up to 512).");return;}
        setError("");save(p=>{p.transpose.sequence=values;});
      }} onBlur={()=>{if(!error)setSequence(null);}}/></label>
      <div className="button-row">
        <input aria-label="Add transpose step" type="number" min="-50" max="50" step="1" style={{width:"5.5rem"}} value={newStep} onChange={e=>setNewStep(e.target.value)} onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();addStep();}}}/>
        <button type="button" disabled={busy} onClick={addStep}>+ Add step</button>
        <button type="button" disabled={busy||(config.sequence.length===1&&config.sequence[0]===0)} onClick={()=>commitSequence([0])}>Reset</button>
      </div>
      <div className="transpose-sequence">{config.sequence.map((n,i)=><span key={i} className="transpose-chip" style={{display:"inline-flex",alignItems:"center",gap:"2px"}}>
        {editingIndex===i
          ? <input aria-label={`Edit step ${i+1}`} type="number" min="-50" max="50" step="1" autoFocus style={{width:"4.2rem"}} value={editingValue} onChange={e=>setEditingValue(e.target.value)} onBlur={()=>commitEditStep(i)} onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();commitEditStep(i);}else if(e.key==="Escape"){setEditingIndex(null);setError("");}}}/>
          : <button className={status.selected===i?"active":""} title="Click to edit or select step" onClick={()=>startEditStep(i)}>{n>0?"+":""}{n}</button>}
        {config.sequence.length>1&&<button type="button" aria-label={`Remove step ${i+1}`} title="Remove step" onClick={()=>removeStep(i)} style={{padding:"2px 5px",minWidth:"auto"}}>×</button>}
      </span>)}</div>
      <div className="control-block"><h2>Game bindings</h2><div className="button-row">{(["down","up"] as const).map(key=><button key={key} onClick={()=>{setCapture(key);void api.pauseOutput(captureReason.current,true);}} onBlur={stopCapture} onKeyDown={e=>captureKey(e,key)}>{capture===key?"Press a key…":`${key==="up"?"Up":"Down"}: ${config[key]===null?"Unassigned":keyLabel(config[key]!)}`}</button>)}</div></div>
      <div className="control-block"><h2>Performance shortcuts</h2>{([['next_shortcut','Next'],['previous_shortcut','Previous'],['pause_shortcut','Pause / Resume']] as const).map(([key,label])=><div className="shortcut-binding" key={key}><label className="field">{label}<input placeholder="Unassigned" value={config[key]??""} onChange={e=>save(p=>{p.transpose[key]=e.target.value||null;})}/></label><button aria-label={`Record ${label} shortcut`} onClick={()=>{setCapture(key);void api.pauseOutput(captureReason.current,true);}} onBlur={stopCapture} onKeyDown={e=>captureKey(e,key)}>{capture===key?"Press shortcut…":"Record"}</button><button aria-label={`Clear ${label} shortcut`} disabled={!config[key]} onClick={()=>save(p=>{p.transpose[key]=null;})}>×</button></div>)}</div>
      {error&&<p role="alert" className="notice error">{error}</p>}
    </section>
    <aside className="secondary-panel"><h2>Game state</h2><div className="transpose-current">{status.target??status.current??"—"}</div><p role="status">{status.detecting?"Reading Roblox…":status.busy?`Changing… ${status.completed} / ${status.total}` : status.armed?"Armed":"Paused"}</p>
      <p className="help">{state.settings.detect_transposition?"Automatically focuses Roblox and reads the blue display.":"Tracks from 0."} Opening or restoring Float monitor starts Transposer. Closing or minimizing it pauses transposition.</p>
      {statusError&&<p className="notice error" role="alert">{statusError}</p>}
      <div className="button-row"><button onClick={()=>void api.openOverlay("monitor").catch(e=>setError(api.errorText(e)))}>Float monitor</button><button onClick={()=>void api.openOverlay("sheet").catch(e=>setError(api.errorText(e)))}>Float sheet</button></div>
    </aside>
  </div>;
}
