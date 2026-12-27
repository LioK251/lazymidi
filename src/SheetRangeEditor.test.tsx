import {afterEach,expect,it,vi} from "vitest";
import {act,cleanup,fireEvent,render,screen} from "@testing-library/react";
import SheetRangeEditor,{TransposeInput} from "./SheetRangeEditor";
import {transposeRange} from "./converter-api";

afterEach(cleanup);

it("does not commit a pending edit against a newer sheet revision",()=>{
  const onCommit=vi.fn();
  const field=(revision:number,value:number)=><TransposeInput chord={5} busy={false} revision={revision} value={value} onCommit={onCommit} onError={vi.fn()}/>;
  const view=render(field(1,8));
  const input=screen.getByLabelText<HTMLInputElement>("Game transpose at chord 5");
  fireEvent.change(input,{target:{value:"-2"}});
  view.rerender(field(2,4));
  expect(input.value).toBe("4");
  fireEvent.blur(input);
  expect(onCommit).not.toHaveBeenCalled();
});

const props={
  text:"[we] - r\nt-y",
  chordSpans:[[{chord:0,start:0,end:4},{chord:1,start:7,end:8}],[{chord:2,start:0,end:1},{chord:3,start:2,end:3}]],
  scrollClass:"test-scroll",
  onError:vi.fn(),
};

it("selects whole chords with two clicks and preserves a failed selection for retry",async()=>{
  const onApply=vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  render(<SheetRangeEditor {...props} onApply={onApply}/>);
  const first=screen.getByRole("button",{name:"Chord 1: [we]"});
  expect(document.querySelector(".sheet-range-tools")).toBeNull();
  fireEvent.click(first);
  fireEvent.click(first);
  expect(document.activeElement).toBe(screen.getByLabelText("Game transpose"));
  expect(document.querySelector(".test-scroll form")?.textContent).toBe("ApplyCancel");
  fireEvent.change(screen.getByLabelText("Game transpose"),{target:{value:"-3"}});
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Apply"}));});
  expect(onApply).toHaveBeenCalledWith(0,0,-3);
  expect(first.getAttribute("aria-pressed")).toBe("true");
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Apply"}));});
  expect(first.getAttribute("aria-pressed")).toBe("false");
  expect(screen.getByLabelText("Piano sheet").textContent).toBe(props.text);
});

it("anchors the prompt above a lower-right endpoint and cancels with Escape",()=>{
  render(<SheetRangeEditor {...props} onApply={vi.fn()}/>);
  const panel=document.querySelector(".test-scroll")!;
  Object.defineProperties(panel,{clientWidth:{value:300},clientHeight:{value:200},scrollTop:{value:600}});
  const last=screen.getByRole("button",{name:"Chord 4: y"});
  vi.spyOn(last,"getBoundingClientRect").mockReturnValue({left:280,width:20,top:160,bottom:195} as DOMRect);
  const width=vi.spyOn(HTMLElement.prototype,"offsetWidth","get").mockReturnValue(200);
  const height=vi.spyOn(HTMLElement.prototype,"offsetHeight","get").mockReturnValue(44);
  fireEvent.click(last);
  fireEvent.click(last);
  const input=screen.getByLabelText("Game transpose");
  expect(input.closest("form")?.style.left).toBe("100px");
  expect(input.closest("form")?.style.top).toBe("711px");
  fireEvent.keyDown(input,{key:"Escape"});
  expect(screen.queryByRole("button",{name:"Apply"})).toBeNull();
  width.mockRestore();height.mockRestore();
});

function mouse(target:Element,type:string){
  const event=new MouseEvent(type,{bubbles:true,button:0});
  Object.defineProperties(event,{pointerType:{value:"mouse"},pointerId:{value:1}});
  fireEvent(target,event);
}

it.each([[0,3],[3,0]])("drags from chord %i to chord %i across rows",async(first,last)=>{
  const onApply=vi.fn().mockResolvedValue(true);
  render(<SheetRangeEditor {...props} onApply={onApply}/>);
  const notes=screen.getAllByRole("button",{name:/^Chord /});
  mouse(notes[first],"pointerdown");
  mouse(notes[last],"pointermove");
  expect(screen.getAllByRole("button",{pressed:true})).toHaveLength(4);
  expect(screen.queryByRole("button",{name:"Apply"})).toBeNull();
  mouse(notes[last],"pointerup");
  await act(async()=>{fireEvent.click(screen.getByRole("button",{name:"Apply"}));});
  expect(onApply).toHaveBeenCalledWith(0,3,0);
});

it("keeps separate ranges and restores the correct surrounding value after overlap",()=>{
  const points=[{chord:0,value:1},{chord:3,value:-2}];
  const one=transposeRange(points,1,1,4,6);
  const two=transposeRange(one,4,5,-4,6);
  expect(two).toEqual([
    {chord:0,value:1},{chord:1,value:4},{chord:2,value:1},
    {chord:3,value:-2},{chord:4,value:-4},{chord:6,value:-2},
  ]);
  expect(transposeRange(two,2,4,5,6)).toEqual([
    {chord:0,value:1},{chord:1,value:4},{chord:2,value:5},{chord:5,value:-4},{chord:6,value:-2},
  ]);
  expect(transposeRange(two,4,6,9,6)).toEqual([
    {chord:0,value:1},{chord:1,value:4},{chord:2,value:1},{chord:3,value:-2},{chord:4,value:9},
  ]);
});
