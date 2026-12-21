import {invoke} from "@tauri-apps/api/core";
import {useRef, useState, type KeyboardEvent, type PointerEvent} from "react";
import type {Settings} from "./backend";

type Area = NonNullable<Settings["transpose_area"]>;
type Preview = {image:string; width:number; height:number; found:[Area,number]|null};
type Drag = {id:number; x:number; y:number; start:Area|null; mode:"draw"|"move"|"resize"};
const clamp = (n:number,max=1) => Math.max(0,Math.min(max,n));

function adjust([x,y,w,h]:Area, dx:number, dy:number, resize:boolean):Area {
  return resize ? [x,y,clamp(w+dx,1-x),clamp(h+dy,1-y)] : [clamp(x+dx,1-w),clamp(y+dy,1-h),w,h];
}

export default function DisplayArea({area,change}:{area:Area|null;change:(area:Area|null)=>void}) {
  const [waiting,setWaiting]=useState(false);
  const [preview,setPreview]=useState<Preview|null>(null);
  const [box,setBox]=useState<Area|null>(null);
  const dialog=useRef<HTMLDialogElement>(null);
  const drag=useRef<Drag|null>(null);
  const request=useRef(0);

  async function capture() {
    const id=++request.current;
    setWaiting(true);
    setPreview(null);
    if (!dialog.current?.open) dialog.current?.showModal();
    try {
      const next=await invoke<Preview>("transpose_preview");
      if(id!==request.current)return;
      setPreview(next);
      setBox(area??next.found?.[0]??null);
    } catch {
      if(id===request.current)setBox(null);
    } finally {
      if(id===request.current)setWaiting(false);
    }
  }
  function pointer(e:PointerEvent<HTMLDivElement>) {
    const rect=e.currentTarget.getBoundingClientRect();
    return {x:clamp((e.clientX-rect.left)/rect.width),y:clamp((e.clientY-rect.top)/rect.height)};
  }
  function draw(e:PointerEvent<HTMLDivElement>) {
    const d=drag.current;
    if(!d||d.id!==e.pointerId)return;
    const {x,y}=pointer(e);
    if(d.mode==="draw"||!d.start){
      setBox([Math.min(d.x,x),Math.min(d.y,y),Math.abs(d.x-x),Math.abs(d.y-y)]);
    } else setBox(adjust(d.start,x-d.x,y-d.y,d.mode==="resize"));
  }
  function nudge(e:KeyboardEvent) {
    if(!preview||!/^Arrow(Left|Right|Up|Down)$/.test(e.key))return;
    e.preventDefault();
    const dx=Number(e.key==="ArrowRight")-Number(e.key==="ArrowLeft");
    const dy=Number(e.key==="ArrowDown")-Number(e.key==="ArrowUp");
    setBox(adjust(box??[.4,.4,.2,.2],dx/preview.width,dy/preview.height,e.shiftKey));
  }

  const [x,y,w,h]=box??[0,0,0,0];
  const [width,height]=preview?[Math.round(w*preview.width),Math.round(h*preview.height)]:[0,0];
  const valid=width>=75&&height>=44;
  const zoom=Math.min(220/width,114/height);
  const found=preview?.found;
  const [left,top,pw,ph]=found?.[0]??[0,0,0,0];
  const inside=found&&x<=left+1e-6&&y<=top+1e-6&&x+w>=left+pw-1e-6&&y+h>=top+ph-1e-6;
  return <>
    <div className="button-row">
      <button onClick={()=>void capture()}>Select Display Area</button>
      <button disabled={!area} onClick={()=>change(null)}>Reset Area</button>
    </div>
    <dialog ref={dialog} className="area-picker" aria-label="Select Display Area" onClose={()=>{
      request.current++;drag.current=null;setPreview(null);setBox(null);setWaiting(false);
    }}>
      <div className="split">
        <section className="primary-panel">
          <div className="section-heading">
            <h1>Select Display Area</h1>
            <button disabled={waiting} onClick={()=>void capture()}>Refresh Preview</button>
          </div>
          <div className="area-stage">
            {waiting?<p className="area-message" role="status">Reading the Roblox window…</p>:
              preview&&<div className="area-preview" tabIndex={0} role="group" aria-label="Display selection" aria-describedby="area-keys"
                onKeyDown={nudge} onPointerDown={e=>{
                  if(e.button!==0||drag.current)return;
                  e.currentTarget.setPointerCapture(e.pointerId);
                  const mode=e.target instanceof HTMLElement?e.target.dataset.drag:undefined;
                  drag.current={id:e.pointerId,...pointer(e),start:box,mode:mode==="move"||mode==="resize"?mode:"draw"};
                }} onPointerMove={draw} onPointerUp={e=>{
                  const d=drag.current;
                  if(d?.id!==e.pointerId)return;
                  const end=pointer(e);
                  if(d.mode==="draw"&&(end.x===d.x||end.y===d.y))setBox(d.start);
                  else draw(e);
                  drag.current=null;
                }} onPointerCancel={()=>{if(drag.current)setBox(drag.current.start);drag.current=null;}}>
                <img src={preview.image} alt="Roblox window preview" draggable={false}/>
                {box&&<span data-drag="move" style={{left:x*100+"%",top:y*100+"%",width:w*100+"%",height:h*100+"%"}}>
                  <i data-drag="resize" title="Drag to resize"/>
                </span>}
              </div>}
          </div>
          <p className="help">Drag around the blue display. Move the box or drag its corner to resize.</p>
        </section>
        <aside className="secondary-panel">
          <h2>Selection</h2>
          {!waiting&&preview&&<>
            <div className="area-detail">
              {width>0&&height>0?<div className="area-zoom" style={{width:width*zoom,height:height*zoom}}>
                <img src={preview.image} alt="Selected area" draggable={false}
                  style={{width:100/w+"%",height:100/h+"%",left:-x/w*100+"%",top:-y/h*100+"%"}}/>
              </div>:<span className="muted">Draw a box to select the display</span>}
            </div>
            <div className="details-row">
              <span className="muted">Transposition</span>
              <span role="status" className={inside?"status connected":"status"}><i/>{inside?(found[1]>0?"+":"")+found[1]:"—"}</span>
            </div>
            <div className="details-row"><span className="muted">Area</span><span>{box?width+" × "+height+" px":"—"}</span></div>
            {found&&!inside&&<button className="text-button" onClick={()=>setBox(found[0])}>Use Detected Box</button>}
            <p id="area-keys" className="help">Arrow keys move the box one pixel. Hold Shift to resize.</p>
          </>}
          <div className="button-row">
            <button onClick={()=>dialog.current?.close()}>Cancel</button>
            <button className="primary" disabled={waiting||!preview||!valid} onClick={()=>{change(box);dialog.current?.close();}}>Use Area</button>
          </div>
        </aside>
      </div>
    </dialog>
  </>;
}
