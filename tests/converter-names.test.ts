import {expect,it,vi} from "vitest";
import {Blob as BinaryBlob} from "node:buffer";
import {readFileSync} from "node:fs";
import {JSDOM} from "jsdom";
import {displayName} from "../src/converter-api";

it.each([
  ["Song_transkun.mid","Song.mid","Song_lazymidi.mid"],
  ["A melody so beautiful it doesn't feel real_lazymidi","A melody so beautiful it doesn't feel real","A melody so beautiful it doesn't feel real_lazymidi"],
  ["Song_LazyMidi_lazymidi.mid","Song.mid","Song_LazyMidi_lazymidi.mid"],
  ["Song_lazymidi_2_hands.mid","Song_2_hands.mid","Song_lazymidi_2_hands.mid"],
  ["Song_lazymidi_import_0123456789ab.midi","Song_import_0123456789ab.midi","Song_lazymidi_import_0123456789ab.midi"],
  ["Song_lazymidi.mid","Song.mid","Song_lazymidi.mid"],
  ["Song_lazymidi_2.mid","Song_2.mid","Song_lazymidi_2.mid"],
  ["Song_lazymidi","Song","Song_lazymidi"],
  ["曲_TRANSKUN_2_sheets.txt","曲_2_sheets.txt","曲_lazymidi_2_sheets.txt"],
  ["Song_transkun","Song","Song_lazymidi"],
  ["Song_transkun_remix.mid","Song_transkun_remix.mid","Song_transkun_remix.mid"],
  ["Song_lazymidi_remix.mid","Song_lazymidi_remix.mid","Song_lazymidi_remix.mid"],
  ["Original.mid","Original.mid","Original.mid"],
])("formats %s without changing the source ID",(source,display,download)=>{
  expect(displayName(source)).toBe(display);
  expect(window.ConverterNames.download(source)).toBe(download);
});
it.each([false,true])("downloads exactly the original or native hand-split MIDI bytes (split=%s)",async split=>{
  const dom=new JSDOM('<a href="/converted/Song_transkun_2.mid">Download</a>',{url:"http://localhost",runScripts:"outside-only"});const w=dom.window as Window&typeof globalThis;
  const pianoHands=vi.fn(async()=>({midi_base64:"AQID"}));
  const source=vi.fn(async()=>({ok:true,arrayBuffer:async()=>new Uint8Array([4,5,6]).buffer}));
  Object.assign(w,{loadSheetsSettings:async()=>({download_hands:split}),pianoHands,fetch:source,Blob:BinaryBlob,alert:vi.fn()});
  w.URL.createObjectURL=vi.fn(()=>"blob:test");w.URL.revokeObjectURL=vi.fn();
  const click=vi.spyOn(w.HTMLAnchorElement.prototype,"click").mockImplementation(function(this:HTMLAnchorElement){
    expect(this.download).toBe(split?"Song_lazymidi_2_hands.mid":"Song_lazymidi_2.mid");
  });
  try{
    for(const file of ["file-names.js","midi-downloads.js"])w.eval(readFileSync("public/converter/"+file,"utf8"));
    w.document.querySelector("a")!.dispatchEvent(new w.MouseEvent("click",{bubbles:true,cancelable:true}));
    await vi.waitFor(()=>expect(click).toHaveBeenCalledOnce());
    const blob=vi.mocked(w.URL.createObjectURL).mock.calls[0][0] as Blob;
    expect([...new Uint8Array(await blob.arrayBuffer())]).toEqual(split?[1,2,3]:[4,5,6]);
    expect(source).toHaveBeenCalledTimes(split?0:1);
    expect(pianoHands).toHaveBeenCalledTimes(split?1:0);
    if(split)expect(pianoHands).toHaveBeenCalledWith("Song_transkun_2.mid",{split_midi:true});
  }finally{w.close();}
});
