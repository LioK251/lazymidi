import {useEffect,useEffectEvent,useLayoutEffect,useRef,useState} from "react";
import type {ComponentProps,PointerEvent,Ref} from "react";
import {SheetText} from "./SheetText";

type Selection={first:number;last:number|null};

export function TransposeInput({value,chord,busy,onCommit,onError,className,revision}:{
  value:number;chord:number;busy:boolean;onCommit:(value:number)=>Promise<unknown>;onError:(message:string)=>void;className?:string;revision?:number;
}){
  const [draft,setDraft]=useState<string>();
  const next=Number(draft);
  const valid=!!draft?.trim()&&Number.isInteger(next)&&Math.abs(next)<=50;
  const saving=useRef(false);
  // A newer sheet from the other window supersedes a pending keystroke.
  useLayoutEffect(()=>{if(!saving.current)setDraft(undefined);},[revision]);
  async function commit(){
    if(draft===undefined||saving.current||busy)return;
    if(!valid){setDraft(undefined);onError("Transpose must be an integer from −50 to 50.");return;}
    if(next===value){setDraft(undefined);return;}
    saving.current=true;
    try{await onCommit(next);}
    finally{
      saving.current=false;
      setDraft(current=>current===draft?undefined:current);
    }
  }
  const saveLatest=useEffectEvent(commit);
  useEffect(()=>{
    if(!valid||busy)return;
    const timer=setTimeout(()=>void saveLatest(),200);
    return ()=>clearTimeout(timer);
  },[draft,valid,busy]);
  return <input aria-label={`Game transpose at chord ${chord}`} className={className} type="number" min="-50" max="50" step="1"
    disabled={busy&&!saving.current} value={draft??String(value)} onChange={e=>setDraft(e.target.value)}
    onBlur={()=>void commit()} onKeyDown={e=>{if(e.key==="Enter")void commit();}}/>;
}

type Props=Omit<ComponentProps<typeof SheetText>,"selectChord"|"selected"> & {
  scrollClass:string;
  scrollRef?:Ref<HTMLDivElement>;
  revision?:number;
  onApply?:(first:number,last:number,value:number)=>Promise<boolean>;
  onError:(error:string)=>void;
};

export default function SheetRangeEditor({scrollClass,scrollRef,revision,onApply,onError,...sheet}:Props){
  const [selection,setSelection]=useState<Selection>();
  const [preview,setPreview]=useState<readonly [number,number]>();
  const [value,setValue]=useState("0");
  const [applying,setApplying]=useState(false);
  const prompt=useRef<HTMLFormElement>(null);
  const drag=useRef<{pointer:number;first:number;last:number;moved:boolean}|undefined>(undefined);
  const enabled=!!onApply&&!!sheet.chordSpans?.some(row=>row.length>0);
  useLayoutEffect(()=>{setSelection(undefined);setPreview(undefined);drag.current=undefined;},[revision,enabled]);
  const disabled=sheet.disabled||applying;
  const bounds=(a:number,b:number)=>[Math.min(a,b),Math.max(a,b)] as const;
  const selected=preview??(selection&&bounds(selection.first,selection.last??selection.first));
  const nextChord=(chord:number)=>setSelection(previous=>previous?.last===null?{first:previous.first,last:chord}:{first:chord,last:null});

  useLayoutEffect(()=>{
    const form=prompt.current;
    const panel=form?.parentElement;
    const note=panel?.querySelector<HTMLElement>(`[data-chord="${selection?.last}"]`);
    if(!form||!panel||!note)return;
    const position=()=>{
      const box=panel.getBoundingClientRect(),anchor=note.getBoundingClientRect();
      const left=anchor.left-box.left+(anchor.width-form.offsetWidth)/2;
      const below=anchor.bottom-box.top+5;
      const top=below+form.offsetHeight<=panel.clientHeight?below:anchor.top-box.top-form.offsetHeight-5;
      form.style.left=panel.scrollLeft+Math.max(0,Math.min(left,panel.clientWidth-form.offsetWidth))+"px";
      form.style.top=panel.scrollTop+Math.max(0,top)+"px";
    };
    position();
    const field=form.querySelector("input")!;
    field.focus({preventScroll:true});
    field.select();
    if(typeof ResizeObserver==="undefined")return;
    const observer=new ResizeObserver(position);
    observer.observe(panel);
    return ()=>observer.disconnect();
  },[selection,sheet.zoom,sheet.centered]);

  function hit(root:HTMLElement,target:EventTarget|null){
    const button=target instanceof Element?target.closest<HTMLButtonElement>("button[data-chord]"):null;
    return button&&!button.disabled&&root.contains(button)?Number(button.dataset.chord):null;
  }
  function start(event:PointerEvent<HTMLDivElement>){
    if(disabled||event.button!==0||event.pointerType!=="mouse")return;
    const chord=hit(event.currentTarget,event.target);
    if(chord===null)return;
    drag.current={pointer:event.pointerId,first:chord,last:chord,moved:false};
    event.currentTarget.setPointerCapture?.(event.pointerId);
  }
  function move(event:PointerEvent<HTMLDivElement>){
    const current=drag.current;
    if(!current||event.pointerId!==current.pointer)return;
    const chord=hit(event.currentTarget,document.elementFromPoint?.(event.clientX,event.clientY)??event.target);
    if(chord===null||chord===current.last)return;
    current.last=chord;
    current.moved=true;
    setPreview(bounds(current.first,chord));
  }
  function stop(event:PointerEvent<HTMLDivElement>,commit:boolean){
    const current=drag.current;
    if(!current||event.pointerId!==current.pointer)return;
    if(commit&&!disabled){
      const chord=hit(event.currentTarget,document.elementFromPoint?.(event.clientX,event.clientY)??event.target)??current.last;
      if(current.moved||current.first!==chord)setSelection({first:current.first,last:chord});
      else nextChord(current.first);
    }
    drag.current=undefined;
    setPreview(undefined);
  }
  async function apply(){
    if(!selection||selection.last===null||!onApply||disabled)return;
    const amount=Number(value);
    if(!value.trim()||!Number.isInteger(amount)||amount < -50||amount > 50){
      onError("Transpose must be an integer from −50 to 50.");
      return;
    }
    setApplying(true);
    try{if(await onApply(...bounds(selection.first,selection.last),amount))setSelection(undefined);}
    catch(error){onError(error instanceof Error?error.message:String(error));}
    finally{setApplying(false);}
  }

  return <div className={enabled?`${scrollClass} sheet-range-selectable`:scrollClass} ref={scrollRef}
      onPointerDown={enabled?start:undefined} onPointerMove={enabled?move:undefined}
      onPointerUp={enabled?e=>stop(e,true):undefined} onPointerCancel={enabled?e=>stop(e,false):undefined}
      onLostPointerCapture={enabled?e=>stop(e,false):undefined}
      onKeyDown={enabled?e=>{if(e.key==="Escape"&&!disabled){setSelection(undefined);setPreview(undefined);drag.current=undefined;}}:undefined}>
      <SheetText {...sheet} disabled={disabled} selectChord={enabled?nextChord:undefined} selected={selected}/>
      {enabled&&selection?.last!=null&&<form ref={prompt} className="sheet-range-tools" onSubmit={e=>{e.preventDefault();void apply();}}>
        <input aria-label="Game transpose" type="number" min="-50" max="50" step="1" required value={value} disabled={disabled} onChange={e=>setValue(e.target.value)}/>
        <button type="submit" disabled={disabled}>Apply</button>
        <button type="button" disabled={disabled} onClick={()=>setSelection(undefined)}>Cancel</button>
      </form>}
    </div>;
}
