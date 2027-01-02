// All distances are in white key widths. Animation is evaluated from song time,
// so an offline frame and a seek never depend on the previous frame.
(function () {
  'use strict';

  async function load() {
    const response = await fetch('/converter/piano-motion.wasm');
    if (!response.ok) throw new Error('Motion module unavailable (' + response.status + ')');
    const {instance} = await WebAssembly.instantiate(await response.arrayBuffer());
    return instance.exports;
  }

  function plan(engine, notes, handFor, controls = []) {
    // A non-piano accompaniment must not take fingers away from the pianist.
    notes = notes.filter(n => n.piano !== false && n.channel !== 9);
    const ptr = engine.input(notes.length);
    const input = new Float64Array(engine.memory.buffer, ptr, 6*notes.length);
    const channels = Array.from({length:16}, () => ({volume:100, expression:127, soft:false, gain:1}));
    let i = 0, next = 0;
    for (const n of notes) {
      while (next < controls.length && controls[next].time <= n.start) {
        const {ch, cc, value} = controls[next++];
        const state = channels[ch];
        if (cc === 7) state.volume = value;
        else if (cc === 11) state.expression = value;
        else if (cc === 67) state.soft = value >= 64;
        else continue;
        state.gain = null;
      }
      const state = channels[n.channel ?? 0];
      // A fixed channel mix is not an accent. Follow changes from the opening level.
      state.initial ??= state.volume || 100;
      if (state.gain === null) {
        const volume = Math.min(1.25, Math.sqrt(state.volume / state.initial));
        state.gain = volume * Math.sqrt(state.expression / 127) * (state.soft ? 0.76 : 1);
      }
      const hand = handFor(n);
      input[i++] = n.start;
      input[i++] = n.end;
      input[i++] = n.midi;
      input[i++] = n.velocity;
      input[i++] = hand === 'left' ? -1 : hand === 'right' ? 1 : 0;
      input[i++] = n.velocity * state.gain;
    }
    engine.plan();
  }

  function view(engine, enabled, t, aspect, camera, hands, stopped, frameSeconds=0) {
    const ptr = engine.sample(t, aspect, camera, hands, stopped, frameSeconds);
    // Four joint centres and the hinge axis from anatomy::write.
    const header=7,stride=17,length=10+5*stride;
    const data=new Float64Array(engine.memory.buffer,ptr,header+2*length);
    const frame={center:data[0],span:data[1],height:data[2],slope:data[3],size:data[4],belowKeys:data[5],leftOver:!!data[6],hands:[]};
    for(let i=header;i<data.length;i+=length){
      if(!data[i])continue;
      const tips=[];
      for(let j=i+10;j<i+length;j+=stride){
        tips.push({weight:data[j],pitch:data[j+1],root:data[j+2],by:data[j+3],bz:data[j+4],
          px:data[j+5],py:data[j+6],pz:data[j+7],qx:data[j+8],qy:data[j+9],qz:data[j+10],
          x:data[j+11],y:data[j+12],z:data[j+13],ax:data[j+14],ay:data[j+15],az:data[j+16]});
      }
      const hand={side:data[i],ghosted:!enabled[data[i]<0?'left':'right'],center:data[i+1],y:data[i+2],
        turn:data[i+3],lift:data[i+4],rest:data[i+5],wx:data[i+6],wy:data[i+7],arm:data[i+8],forearm:data[i+9],tips};
      // Keep sampled frames independent when the preview seeks during an export.
      Object.defineProperty(hand,'model',{value:{engine,pose:data.slice(i,i+length)}});
      frame.hands.push(hand);
    }
    return frame;
  }

  const vertexShader=`#version 300 es
    layout(location=0) in vec3 point;
    layout(location=1) in vec3 normal;
    layout(location=2) in vec3 uv;
    uniform vec4 pass;
    uniform vec2 sight;
    out vec3 vNormal;
    out vec3 vPoint;
    out vec3 vUV;
    void main(){
      vNormal=normalize(normal);
      vPoint=point;
      vUV=uv;
      vec3 p=point+pass.x*vNormal;
      // Project raised joints toward the fallboard, keeping the pad on its key.
      if(pass.w<0.25)p.xy-=sight*(p.z-0.26);
      gl_Position=vec4((p.xy+pass.yz)*vec2(1.,-1.)/4.5,pass.w-p.z*0.1,1.);
    }`;
  const fragmentShader=`#version 300 es
    precision highp float;
    in vec3 vNormal;
    in vec3 vPoint;
    in vec3 vUV;
    uniform vec3 light;
    uniform vec3 pads[5];
    uniform vec3 colors[5];
    uniform vec4 pass;
    out vec4 color;
    float mask(float dist){
      float edge=max(fwidth(dist)*0.6,0.005);
      return 1.-smoothstep(-edge,edge,dist);
    }
    void main(){
      if(pass.w>0.25){color=vec4(0.024,0.016,0.040,0.22);return;}
      if(pass.x>0.){color=vec4(0.265,0.161,0.202,1.);return;}
      vec3 n=normalize(vNormal);
      float l=dot(n,light);
      float sun=smoothstep(0.08,0.34,l);
      vec3 lit=mix(vec3(0.977,0.815,0.708),vec3(1.,0.906,0.782),max(0.,l));
      vec3 shadow=vec3(0.765,0.547,0.567)+0.058*l;
      vec3 skin=mix(shadow,lit,0.82*sun+0.18*smoothstep(0.,0.82,l));
      skin*=1.-0.15*smoothstep(1.5,3.0,vPoint.y);
      skin+=0.035*pow(1.-abs(n.z),3.);
      // Curved skin folds and the nail are mapped to the moving dorsal surface.
      float u=vUV.x, v=abs(vUV.z);
      float thumb=1.-step(0.,vUV.z);
      float top=smoothstep(0.32,0.75,vUV.y);
      float crease=abs(v-1.0-0.15*thumb+u*u*0.10);
      float joint=mask(max(crease-0.016,abs(u)-(0.53-0.17*thumb)));
      float root=mask(max(abs(v-0.30+0.075*u*u)-0.016,abs(u)-0.40))*(1.-thumb);
      float dip=mask(max(abs(v-2.0+0.09*u*u)-0.013,abs(u)-0.42));
      skin=mix(skin,vec3(0.52,0.248,0.285),top*(0.48*joint+0.42*root+0.37*dip));
      vec2 nail=vec2(u/mix(0.69,0.62,thumb),(v-2.75)*mix(1.94,2.44,thumb));
      nail.x*=1.+0.08*nail.y;
      float edge=length(max(abs(nail)-vec2(0.28,0.39),0.))-0.65;
      float bed=smoothstep(0.22,0.55,vUV.y);
      skin=mix(skin,vec3(0.63,0.35,0.376),0.72*bed*mask(edge));
      vec3 polish=mix(vec3(0.85,0.59,0.57),vec3(1.,0.845,0.78),0.35+0.63*sun);
      polish+=0.088*smoothstep(0.67,0.92,nail.y);
      polish+=0.132*mask(length((nail-vec2(-0.28,0.30))*vec2(1.,1.55))-0.25);
      skin=mix(skin,polish,bed*mask(edge+0.088));
      for(int i=0;i<5;i++){
        vec2 d=pads[i].xy-vPoint.xy;
        float strength=pads[i].z*(1.-smoothstep(0.,0.87,dot(d,d)));
        skin=mix(skin,colors[i]*0.76+vec3(0.48),strength);
      }
      color=vec4(skin,1.);
    }`;

  // Render just the area occupied by the hand. The mesh and the index
  // buffer stay resident across frames, including during offline rendering.
  function createSurface(engine) {
    const canvas=document.createElement('canvas');
    const gl=canvas.getContext('webgl2',{antialias:true,alpha:true,depth:true});
    if(!gl)return null;
    const program=gl.createProgram();
    for(const [kind,source] of [[gl.VERTEX_SHADER,vertexShader],[gl.FRAGMENT_SHADER,fragmentShader]]){
      const shader=gl.createShader(kind);
      gl.shaderSource(shader,source);gl.compileShader(shader);
      gl.attachShader(program,shader);gl.deleteShader(shader);
    }
    gl.linkProgram(program);
    if(!gl.getProgramParameter(program,gl.LINK_STATUS)){
      console.warn('Piano hand shader unavailable',gl.getProgramInfoLog(program));
      gl.deleteProgram(program);
      return null;
    }
    gl.useProgram(program);
    gl.enable(gl.DEPTH_TEST);gl.enable(gl.CULL_FACE);gl.frontFace(gl.CW);
    const pass=gl.getUniformLocation(program,'pass');
    const light=gl.getUniformLocation(program,'light');
    const sight=gl.getUniformLocation(program,'sight');
    const padUniform=gl.getUniformLocation(program,'pads');
    const colorUniform=gl.getUniformLocation(program,'colors');
    const count=engine.skin_count(),size=engine.skin_size();
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,gl.createBuffer());
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,new Uint16Array(engine.memory.buffer,engine.skin_indices(),count),gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER,size*8,gl.STREAM_DRAW);
    for(let i=0;i<3;i++)gl.enableVertexAttribArray(i);
    const pads=new Float32Array(15),colors=new Float32Array(15);
    canvas.addEventListener('webglcontextlost',event=>event.preventDefault());
    canvas.addEventListener('webglcontextrestored',()=>{surface=undefined;});
    // Render both hands before sampling the texture from the 2D canvas.
    return (hands,pixels,keys,tilt)=>{
      if(gl.isContextLost())return null;
      // Supersample by 4/3. Use the same texture size after a seek or a 4K export.
      const res=Math.min(2048,Math.max(192,Math.ceil(12*pixels/64)*64));
      if(canvas.height!==res||canvas.width!==hands.length*res){
        canvas.width=hands.length*res;
        canvas.height=res;
      }
      gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
      for(let slot=0;slot<hands.length;slot++){
        const h=hands[slot],offset=slot*size*4;
        gl.viewport(slot*res,0,res,res);
        for(let i=0;i<3;i++)gl.vertexAttribPointer(i,3,gl.FLOAT,false,36,offset+i*12);
        const {engine,pose}=h.model;
        const input=engine.skin_input();
        new Float64Array(engine.memory.buffer,input,pose.length).set(pose);
        const ptr=engine.skin_vertices();
        gl.bufferSubData(gl.ARRAY_BUFFER,offset,new Float32Array(engine.memory.buffer,ptr,size));
        const angle=0.91*h.side-h.turn;
        gl.uniform2f(sight,Math.sin(h.turn)*tilt,Math.cos(h.turn)*tilt);
        gl.uniform3f(light,-0.77*Math.sin(angle),0.77*Math.cos(angle),0.638);
        for(let i=0;i<5;i++){
          const p=h.tips[i],key=h.ghosted?null:keys?.[p.pitch],j=i*3;
          pads[j]=p.x;pads[j+1]=p.y;
          pads[j+2]=key?p.weight*p.weight*key.alpha*(0.13+0.29*key.velocity):0;
          if(key)for(let k=0;k<3;k++)colors[j+k]=key.col[k]/255;
        }
        gl.uniform3fv(padUniform,pads);gl.uniform3fv(colorUniform,colors);
        const draw=(radius,x,y,z)=>{
          gl.uniform4f(pass,radius,x,y,z);
          gl.drawElements(gl.TRIANGLES,count,gl.UNSIGNED_SHORT,0);
        };
        gl.cullFace(gl.FRONT);
        draw(0.050,h.side*0.082,0.087+0.23*h.lift,0.75);
        // Keep the outline behind the palm as the thumb passes underneath.
        draw(0.040,0,0,0.115);
        gl.cullFace(gl.BACK);
        draw(0,0,0,0);
      }
      return canvas;
    };
  }

  // WebGL can be disabled by WebView settings. Draw the same projected bones
  // into a single opaque layer there, including while a context is recovering.
  function drawBones(ctx,h,keys,tilt){
    const sx=tilt*Math.sin(h.turn),sy=tilt*Math.cos(h.turn);
    const project=(x,y,z)=>[x-sx*(z-0.26),y-sy*(z-0.26)];
    const [wx,wy]=project(h.wx,h.wy,1.32+h.lift);
    const digits=h.tips.map(f=>[
      project(f.root,f.by,f.bz),project(f.px,f.py,f.pz),
      project(f.qx,f.qy,f.qz),project(f.x,f.y,f.z)
    ]);
    const radii=[0.37,0.32,0.33,0.31,0.275];
    const wrist=new Path2D(),twist=h.arm-h.turn,c=Math.cos(twist),s=Math.sin(twist);
    const [index,little]=[digits[1][0],digits[4][0]];
    wrist.moveTo(wx-0.94*c,wy-0.94*s);
    wrist.bezierCurveTo(-1.37,2.08,-1.62,1.59,...digits[0][1]);
    wrist.quadraticCurveTo(index[0]-0.04,0.64,...index);
    for(let i=2;i<5;i++){
      const [a,p]=digits[i-1],[b,q]=digits[i];
      wrist.quadraticCurveTo(0.30*(a[0]+b[0])+0.20*(p[0]+q[0]),
        0.30*(a[1]+b[1])+0.20*(p[1]+q[1]),...b);
    }
    wrist.bezierCurveTo(little[0]+0.54,0.55,1.45,1.80,wx+0.94*c,wy+0.94*s);
    wrist.closePath();
    const skin=ctx.createLinearGradient(0,-1,0,wy);
    skin.addColorStop(0,'#ffe6ca');skin.addColorStop(0.74,'#f8d8bd');skin.addColorStop(1,'#c48f8f');
    for(const [paint,pad] of [['#50303d',0.04],['#c58f92',0],[skin,-0.056]]){
      ctx.save();
      if(paint===skin)ctx.translate(-0.052*h.side,0.025);
      ctx.fillStyle=ctx.strokeStyle=paint;
      ctx.lineWidth=2*(0.23+pad);
      ctx.fill(wrist);ctx.stroke(wrist);
      for(let i=0;i<digits.length;i++){
        const [m,p,q,end]=digits[i],r=radii[i];
        ctx.lineWidth=2*(r+pad);
        ctx.beginPath();ctx.moveTo(...m);ctx.lineTo(...p);ctx.lineTo(...q);ctx.stroke();
        ctx.lineWidth=2*(r*0.90+pad);
        ctx.beginPath();ctx.moveTo(...q);ctx.lineTo(...end);ctx.stroke();
      }
      ctx.restore();
    }
    for(let i=0;i<digits.length;i++){
      const [m,p,q,[x,y]]=digits[i],f=h.tips[i];
      const dx=x-q[0],dy=y-q[1];
      ctx.save();
      ctx.translate(...p);ctx.rotate(Math.atan2(p[0]-m[0],m[1]-p[1]));
      ctx.beginPath();ctx.moveTo(-0.15,0);ctx.quadraticCurveTo(0,-0.075,0.15,0);
      ctx.lineWidth=0.022;ctx.strokeStyle='#9b535692';ctx.stroke();
      ctx.restore();
      // Project the last bone and its hinge onto the canvas. A nail facing
      // away from the camera is occluded by its own fingertip.
      const vx=f.x-f.qx,vy=f.y-f.qy,vz=f.z-f.qz,len=Math.hypot(vx,vy,vz);
      const ax=f.ax-sx*f.az,ay=f.ay-sy*f.az;
      const facing=(dx*ay-dy*ax)/len;
      if(facing>0){
        const r=radii[i],nz=vx*f.ay-vy*f.ax;
        const nx=(vy*f.az-vz*f.ay-sx*nz)/len,ny=(vz*f.ax-vx*f.az-sy*nz)/len;
        ctx.save();
        ctx.globalAlpha*=Math.min(1,5*facing);
        ctx.transform(ax,ay,-dx/len,-dy/len,x-0.25*dx+0.63*r*nx,y-0.25*dy+0.63*r*ny);
        ctx.beginPath();ctx.ellipse(0,0,r*(i===0?0.57:0.63),len*(i===0?0.39:0.49),0,0,2*Math.PI);
        ctx.fillStyle='#ffd7c6';ctx.fill();ctx.strokeStyle='#b57c74';ctx.lineWidth=0.019;ctx.stroke();
        ctx.restore();
      }
      const key=keys?.[f.pitch];
      if(!key||!key.alpha||f.weight<=0.1)continue;
      const glow=ctx.createRadialGradient(x,y,0,x,y,0.62);
      glow.addColorStop(0,'rgb('+key.col+')');glow.addColorStop(1,'rgba('+key.col+',0)');
      ctx.save();ctx.globalAlpha*=f.weight*key.alpha*0.28;ctx.fillStyle=glow;
      ctx.fillRect(x-0.65,y-0.65,1.3,1.3);ctx.restore();
    }
  }

  function wrist(ctx,h,drop,color) {
    ctx.translate(h.wx,h.wy);
    const flex=h.arm-h.turn;
    ctx.rotate(flex);
    if(!drop){
      // Feather toward the elbow, curving away from the thumb on a bent wrist.
      ctx.scale(1.6,1);
      const fade=ctx.createRadialGradient(0,1,1.2,0,1,1.8);
      fade.addColorStop(0,'#000');fade.addColorStop(0.25,'#000d');
      fade.addColorStop(0.75,'#0002');fade.addColorStop(1,'#0000');
      ctx.globalCompositeOperation='destination-out';
      ctx.fillStyle=fade;ctx.fillRect(-2,-1,4,3);
      return;
    }
    ctx.scale(0.94,0.94);
    drop/=0.94;
    const press=0.34*h.lift-0.42*flex;
    const edge=-0.43+0.055*press;
    // The shirt follows the wrist. A narrow rolled edge casts a shadow on the skin.
    ctx.beginPath();
    ctx.moveTo(-1.22,edge+0.06);
    ctx.bezierCurveTo(-0.6,edge-0.29,0.75,edge-0.27,1.21,edge+0.06);
    ctx.lineTo(1.21,0.28);ctx.lineTo(-1.22,0.28);ctx.closePath();
    ctx.fillStyle='#49192633';ctx.fill();
    const shirt=ctx.createLinearGradient(-1.36*h.side,0.09,1.36*h.side,-0.26);
    shirt.addColorStop(0,'#9499ad');shirt.addColorStop(0.14,'#ebeefa');
    shirt.addColorStop(0.32,'#fffef8');shirt.addColorStop(0.68,'#f2f3f6');
    shirt.addColorStop(0.86,'#d1d3e0');shirt.addColorStop(1,'#797e96');
    ctx.beginPath();
    ctx.moveTo(-1.39,0.38);
    ctx.lineTo(-1.32,edge+0.14);
    ctx.quadraticCurveTo(-1.31,edge+0.02,-1.19,edge-0.01);
    ctx.bezierCurveTo(-0.57,edge-0.17,0.57,edge-0.17,1.22,edge+0.02);
    ctx.quadraticCurveTo(1.32,edge+0.06,1.33,edge+0.17);
    ctx.lineTo(1.39,0.41);ctx.closePath();
    ctx.fillStyle=shirt;ctx.fill();ctx.lineWidth=0.043;ctx.strokeStyle='#282435';ctx.stroke();
    ctx.beginPath();ctx.moveTo(-1.29,edge+0.17);
    ctx.bezierCurveTo(-0.62,edge-0.04,0.64,edge-0.035,1.31,edge+0.18);
    ctx.moveTo(0.92,edge+0.06);ctx.lineTo(1.00,0.13);
    ctx.strokeStyle='#8284975c';ctx.lineWidth=0.018;ctx.stroke();

    // Only the lip of the sleeve turns with the cuff. Let the wool drape
    // straight down the forearm even when the wrist bends sharply.
    const twist=h.arm-h.forearm,c=Math.cos(twist)-1,s=Math.sin(twist);
    ctx.rotate(-twist);
    const cloth=(x,y)=>{
      const t=Math.min(1,Math.max(0,(y-0.5)/3.4));
      const w=1-t*t*(3-2*t);
      return [x+w*(c*x-s*Math.min(y,0.56)),y+w*(s*x+c*y)];
    };
    const crease=1.50+0.11*h.side-0.36*press;
    const wool=ctx.createLinearGradient(-2.13*h.side,0,2.18*h.side,0);
    wool.addColorStop(0,'#0b0c15');wool.addColorStop(0.10,'#282c40');
    wool.addColorStop(0.28,'#212436');wool.addColorStop(0.63,'#171927');
    wool.addColorStop(0.85,'#10121e');wool.addColorStop(1,'#070812');
    ctx.beginPath();
    ctx.moveTo(-2.20,drop);ctx.lineTo(-2.20,8.85);
    ctx.bezierCurveTo(-2.24,6.6,-2.20,5.25,-1.94,3.75);
    ctx.bezierCurveTo(...cloth(-1.89,3.47),...cloth(-1.97,3.32),...cloth(-1.89,3.15));
    ctx.bezierCurveTo(...cloth(-1.80,2.80),...cloth(-1.64,crease+0.41),...cloth(-1.66,crease+0.16));
    ctx.quadraticCurveTo(...cloth(-1.70,crease),...cloth(-1.60,crease-0.21));
    ctx.bezierCurveTo(...cloth(-1.52,0.98),...cloth(-1.56,0.17),...cloth(-1.45,0.10));
    ctx.bezierCurveTo(...cloth(-1.10,-0.13),...cloth(0.72,-0.21),...cloth(1.4,0.045));
    ctx.quadraticCurveTo(...cloth(1.52,0.08),...cloth(1.52,0.22));
    ctx.bezierCurveTo(...cloth(1.57,0.91),...cloth(1.57,1.62),...cloth(1.78,1.98));
    ctx.quadraticCurveTo(...cloth(1.86,2.15),...cloth(1.82,2.31));
    ctx.bezierCurveTo(...cloth(1.74,2.57),...cloth(2.00,3.17),2.08,3.81);
    ctx.bezierCurveTo(2.36,5.31,2.40,7.05,2.33,8.85);
    ctx.lineTo(2.33,drop);ctx.closePath();
    ctx.fillStyle=wool;ctx.fill();ctx.strokeStyle='#070913';ctx.lineWidth=0.046;ctx.stroke();
    ctx.save();ctx.clip();
    // Broad folds tighten on the inside of the bend and open as the hand lifts.
    ctx.beginPath();
    ctx.moveTo(...cloth(-1.74,crease-0.18));
    ctx.bezierCurveTo(...cloth(-1.23,crease+0.04),...cloth(-0.26,crease+0.41),...cloth(0.55,1.45));
    ctx.quadraticCurveTo(...cloth(-0.20,crease+0.74),...cloth(-1.9,crease+0.23));
    ctx.moveTo(...cloth(2,1.79));
    ctx.bezierCurveTo(...cloth(1.61,2.14),...cloth(0.32,2.62+press),...cloth(-1.32,2.38+press));
    ctx.bezierCurveTo(...cloth(-0.49,2.63+press),...cloth(0.56,2.9+press),...cloth(1.66,2.35));
    ctx.lineTo(2.12,4.76);
    ctx.moveTo(...cloth(-2.12,2.91));
    ctx.bezierCurveTo(-1.56,3.58,-1.27,4.0,-0.44,4.35);
    ctx.quadraticCurveTo(-1.55,4.15,-2.24,3.38);
    ctx.fillStyle='#04051255';ctx.fill();
    ctx.beginPath();ctx.moveTo(...cloth(0.76,0.03));
    ctx.bezierCurveTo(...cloth(0.83,1.41),...cloth(0.90,2.26),1.14,3.93);
    ctx.bezierCurveTo(1.42,5.44,1.54,7.63,1.54,drop);
    ctx.strokeStyle='#070815a1';ctx.lineWidth=0.06;ctx.stroke();
    ctx.strokeStyle='#7e88a94a';ctx.lineWidth=0.019;ctx.stroke();
    ctx.restore();
    ctx.rotate(twist);
    ctx.beginPath();ctx.moveTo(-1.46,0.21);
    ctx.bezierCurveTo(-0.95,0.018,0.76,-0.08,1.46,0.17);
    ctx.strokeStyle='#b4bede54';ctx.lineWidth=0.023;ctx.stroke();
    ctx.translate(0.36,0.34);
    ctx.beginPath();ctx.arc(0,0.034,0.222,0,Math.PI*2);ctx.fillStyle='#00000aaf';ctx.fill();
    const rim=ctx.createLinearGradient(-0.12*h.side,-0.19,0.12*h.side,0.19);
    rim.addColorStop(0,'#f4f6ff');rim.addColorStop(0.48,'#878ba3');rim.addColorStop(1,'#474a5d');
    ctx.beginPath();ctx.arc(0,0,0.201,0,Math.PI*2);ctx.fillStyle=rim;ctx.fill();
    ctx.beginPath();ctx.arc(0,0,0.146,0,Math.PI*2);
    ctx.fillStyle='rgb('+color+')';ctx.fill();ctx.strokeStyle='#181729';ctx.lineWidth=0.028;ctx.stroke();
    ctx.beginPath();ctx.ellipse(-0.044*h.side,-0.064,0.06,0.026,-0.51*h.side,0,Math.PI*2);
    ctx.fillStyle='#ffffffbf';ctx.fill();
  }

  let surface;
  function paint(ctx,hand,unit,x,y,keys,color,drop,atlas,slot,tilt) {
    ctx.save();
    ctx.translate(x,y);
    ctx.scale(hand.side*unit,unit);
    ctx.rotate(hand.turn);
    ctx.lineJoin=ctx.lineCap='round';
    if(atlas){
      const r=atlas.height;
      ctx.drawImage(atlas,slot*r,0,r,r,-4.5,-4.5,9,9);
    }else drawBones(ctx,hand,keys,tilt);
    const rise=(1.06+hand.lift)*tilt;
    ctx.translate(-Math.sin(hand.turn)*rise,-Math.cos(hand.turn)*rise);
    wrist(ctx,hand,drop,color);
    ctx.restore();
  }

  let ghost;
  function draw(ctx,frame,width,rail,keys,colors,showClothing=true) {
    if(!frame.hands.length)return;
    const unit=width/frame.span, size=unit*frame.size, scale=ctx.canvas.width/width;
    if(surface===undefined)surface=typeof WebGL2RenderingContext==='function'?createSurface(frame.hands[0].model.engine):null;
    const tilt=0.09+0.56*frame.slope;
    const atlas=surface?.(frame.hands,size*scale,keys,tilt);
    // Keep the mesh atlas in hand order, changing only the order we paint it.
    for(let index=0;index<frame.hands.length;index++){
      const slot=frame.leftOver ? frame.hands.length-1-index : index;
      const hand=frame.hands[slot];
      const x=width*0.5+(hand.center-frame.center)*unit,y=rail+hand.y*unit;
      const c=Math.cos(hand.turn),s=Math.sin(hand.turn);
      const visible=(ctx.canvas.height/scale-y)/size+(1.06+hand.lift)*tilt-s*hand.wx-c*hand.wy;
      const drop=showClothing?Math.max(9,(visible+2.5)/Math.cos(hand.forearm)):0;
      const color=colors?.[hand.side<0?'left':'right'] ?? [190,197,215];
      if(showClothing&&!hand.ghosted) {
        paint(ctx,hand,size,x,y,keys,color,drop,atlas,slot,tilt);
        continue;
      }
      // Isolate the wrist mask from the keys and the other hand. Apply muting once.
      ghost ??= document.createElement('canvas');
      // Use output pixels even when the stage is scaled for a 4K export.
      const reach=size*(showClothing?5.8:4.5);
      const end=showClothing?x+hand.side*size*(c*hand.wx-s*hand.wy-drop*Math.sin(hand.forearm)):x;
      const left=Math.max(0,Math.floor((Math.min(x,end)-reach)*scale));
      const top=Math.max(0,Math.floor((y-reach)*scale));
      const w=Math.min(ctx.canvas.width,Math.ceil((Math.max(x,end)+reach)*scale))-left;
      const h=(showClothing?ctx.canvas.height:Math.min(ctx.canvas.height,Math.ceil((y+reach)*scale)))-top;
      if(w<=0 || h<=0)continue;
      if(ghost.width<w)ghost.width=Math.ceil(w/128)*128;
      if(ghost.height<h)ghost.height=Math.ceil(h/128)*128;
      const layer=ghost.getContext('2d');
      layer.clearRect(0,0,w,h);
      paint(layer,hand,size*scale,x*scale-left,y*scale-top,hand.ghosted?undefined:keys,color,drop,atlas,slot,tilt);
      ctx.save();
      if(hand.ghosted)ctx.globalAlpha*=0.2;
      ctx.drawImage(ghost,0,0,w,h,left/scale,top/scale,w/scale,h/scale);
      ctx.restore();
    }
  }

  window.PianoMotion={load,plan,view,draw};
})();
