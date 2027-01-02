// @vitest-environment node
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";
import {expect,it} from "vitest";

function gradient(radial=false){
  const stops:[number,string][]=[];
  return {radial,stops,addColorStop(at:number,color:string){stops.push([at,color]);}};
}
const brush={
  createLinearGradient:()=>gradient(),createRadialGradient:()=>gradient(true),
  createImageData:(w:number,h:number)=>({data:new Uint8ClampedArray(w*h*4)}),
  putImageData(){},createPattern(){},save(){},restore(){},translate(){},scale(){},
  beginPath(){},roundRect(){},stroke(){},fill(){},fillRect(){},drawImage(){},clip(){},
};
const window:any={};
runInNewContext(readFileSync("public/converter/piano-styles.js","utf8"),{
  window,document:{createElement:()=>({getContext:()=>brush})},
});

// Record fills outside a three-pixel tap in canvas coordinates.
function trail(top:number,{rising=false,width=30,alpha=1,paper=false}={}){
  const fills:{left:number,width:number,from:number,to:number,radius:number,alpha:number,paint:ReturnType<typeof gradient>}[]=[];
  const stack:number[][]=[];
  let x=0,y=0,sx=1,sy=1;
  const ctx={
    ...brush,globalAlpha:alpha,fillStyle:gradient(),
    save(){stack.push([x,y,sx,sy,this.globalAlpha]);},
    restore(){[x,y,sx,sy,this.globalAlpha]=stack.pop()!;},
    translate(dx:number,dy:number){x+=sx*dx;y+=sy*dy;},
    scale(rx:number,ry:number){sx*=rx;sy*=ry;},
    fillRect(dx:number,dy:number,w:number,h:number){
      const a=y+sy*dy,b=a+sy*h,from=Math.min(a,b),to=Math.max(a,b);
      if(to<=top||from>=top+3)fills.push({left:x+dx*sx,width:w*sx,from,to,radius:sy,alpha:this.globalAlpha,paint:this.fillStyle});
    },
  };
  window.PianoStyles.note(ctx,"lumen",17,top,width,3,[56,189,248],1,top+3>=254,0,{time:1,playheadY:254,rising,midi:60},paper);
  expect([x,y,sx,sy,ctx.globalAlpha]).toEqual([0,0,1,1,alpha]);
  return fills;
}

it("feathers the sides and tip of a four-width falling Lumen trail without edge strips",()=>{
  const fills=trail(141);
  expect(fills).toHaveLength(1);
  expect(fills[0]).toMatchObject({left:expect.closeTo(8.9),width:expect.closeTo(46.2),from:21,to:141,paint:{radial:true}});
  expect(fills[0].paint.stops[0]).toEqual([0,"rgba(56,189,248,0.15)"]);
  expect(fills[0].paint.stops.at(-1)).toEqual([1,"rgba(56,189,248,0)"]);
});

it("clips a full-size glow at the viewport and at key-up without compressing it",()=>{
  expect(trail(-1)).toEqual([]);
  expect(trail(12)).toMatchObject([{from:0,to:12,radius:120}]);
  expect(trail(251,{rising:true})).toEqual([]);
  expect(trail(239,{rising:true})).toMatchObject([{from:242,to:254,radius:120}]);
});

it("scales a released trail to a narrow key and inherits the muted opacity on paper",()=>{
  const fills=trail(96,{rising:true,width:12,alpha:0.2,paper:true});
  expect(fills).toMatchObject([{from:99,to:147,radius:48,alpha:0.2,paint:{radial:true}}]);
  expect(fills[0].paint.stops).toEqual(trail(96,{rising:true,width:12})[0].paint.stops);
});

it.each([false,true])("fades the trail before the last visible pixel leaves (rising=%s)",rising=>{
  const at=(distance:number)=>trail(rising?distance-3:254-distance,{rising});
  const peak=(distance:number)=>{
    const [fill]=at(distance);
    expect(fill.to-fill.from).toBe(120);
    return fill.alpha*parseFloat(fill.paint.stops[0][1].split(",")[3]);
  };
  expect(peak(15)).toBeLessThan(peak(30));
  expect(peak(1)).toBeLessThan(0.01);
  expect(at(0)).toEqual([]);
});
