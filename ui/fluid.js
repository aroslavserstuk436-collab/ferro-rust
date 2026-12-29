/* FERRO • Magnetically deformed surface and procedural studio lighting.
   All lengths are measured in units of the reference frame's height. */
(() => {
'use strict';
const VERTEX = `#version 300 es
precision highp float;
layout(location=0) in vec3 base;
layout(location=1) in vec3 grad;
layout(location=2) in vec3 cap;
layout(location=3) in vec4 axis;
layout(location=4) in vec2 focus;
out vec3 P, N;
out vec2 shade;
uniform vec4 field; // time, agitation, drag, hover
uniform vec4 motion; // impulse time, amount, polarity, type
uniform vec3 mouse; // x, y, proximity
uniform vec3 live; // progress, processing, rotation
vec3 wave(vec2 p,vec2 w,float t) {
 float a=dot(w,p)+t;
 return vec3(sin(a),w*cos(a));
}
void main(){
 float t=field.x, e=field.y, a=field.z, h=field.w;
 float delay=motion.x, force=motion.y;
 float jitter=motion.w==6.?1.:0.;
 float turn=live.z;
 float phase=axis.w;
 float f0=sin(t*.72+phase),f1=cos(t*1.17+phase*2.7);
 float bend=sin(t*1.33+phase*3.+turn*1.9);
 float swing=sin(t*2.85+phase*1.7);
 vec2 p=base.xz;
 float r=length(p);
 float front=smoothstep(-.49,.02,p.y);
 vec2 radial=p/max(r,.0001);
 vec2 diff=mouse.xy-focus;
 float pull=mouse.z*exp(-20.*dot(diff,diff));
 float hit=force*sin(delay*13.5);
 float strain=force*motion.z;
 float over=1.-smoothstep(.05,.33,grad.z);
 float pace=sin(phase+1.2+t*3.+4.*live.x);
 // Every magnetic pole has its own orientation, seed and angular momentum.
 vec3 d=axis.xyz;
 d.y*=1.+.028*f0+ .17*a + .07*h +e*(.11+.16*pace)+.09*pull
           +.085*sin(phase*2.+turn)*(1.-over)+.16*hit+.15*strain;
 d.xz*=1.+.08*f1+.07*pull+.04*strain-.10*live.y+.04*a;
 d.xz+=axis.y*vec2(.019*f1+.025*bend,.025*f0);
 d.xz+=vec2(swing,pace)*(.008*e+.014*jitter*force)+pull*diff*.115;
 d.xz+=.012*vec2(sin(turn+phase),cos(turn+phase))*(1.-over);
 d.y=min(d.y,.245+.006*a);
 float press=1.+.014*sin(t*.55)+.057*a+.019*h+.025*e+.030*strain;
 float radialScale=1.+.015*sin(t*.65)+.034*a-.022*h-.048*live.y-.059*hit;
 float fac=1.-smoothstep(.215,.39,r);
 float jac=(radialScale-1.)*fac;
 vec3 pos=vec3(p.x*(1.+jac),base.y*press,p.y*(1.+jac));
 // Composite long water swells, capillary waves and activity-driven packets.
 vec2 q=p+.032*vec2(cos(p.y*7.+.22*t),sin(p.x*11.-.11*t));
 vec3 s= wave(q, vec2(9.3,8.8),.31*t +.6)*.016
        +wave(q, vec2(-11.1,15.4),-.49*t+.3)*.011
        +wave(q, vec2(19.1,-10.6),.53*t+1.8)*.008
        +wave(q, vec2(4.1,22.3),.45*t+2.9)*.007
        +wave(q, vec2(26.8,20.8),-.69*t+.4)*.004;
 s.yz+=s.zy*vec2(.352*cos(p.x*11.-.11*t),-.224*sin(p.y*7.+.22*t));
 float u=clamp((r-.18)/.21,0.,1.);
 // Lateral ripples and cross currents break up the long waves in the foreground.
 vec2 crossflow=q+vec2(.029*sin(q.y*22.-t*.4),.016*sin(q.x*30.+t*.45));
 vec3 rip=wave(crossflow,vec2(24.,38.),.48*t+1.3)*.0038+
          wave(q,vec2(36.,-26.),-.74*t+2.)*.0046+
          wave(q,vec2(13.,47.),t*.62)*.0027+
          wave(p,vec2(48.,61.),-.60*t)*.0016;
 s+=rip*(1.1-.7*smoothstep(.45,.93,r));
 float amp=.09+.91*u*u*(3.-2.*u);
 s.yz=s.yz*amp+s.x*radial*(.91*6.*u*(1.-u)/.21);
 s.x*=amp;
 float k=dot(p,vec2(5.3,12.6));
 float phi=56.*r-1.3*t+1.2*sin(k-.45*t)+.62*sin(39.*p.x+.52*t);
 float w=.012*exp(-18.*(r-.31)*(r-.31))*(.85+e*.48);
 s+=vec3(sin(phi),cos(phi)*(radial*56.+1.2*cos(k-.45*t)*vec2(5.3,12.6)
          +vec2(24.18*cos(p.x*39.+.52*t),0.))-36.*(r-.31)*radial*sin(phi))*w;
 s+=wave(p,vec2(27.,-35.),.38*t)*.005*fac;
 float radius=r-delay*.69;
 float amp2=.041*force*exp(-27.*radius*radius);
 float crest=radius*33.;
 s+=amp2*vec3(sin(crest),radial*(33.*cos(crest)-54.*radius*sin(crest)));
 s+=wave(p,vec2(33.,28.),t*1.8)*.0018*fac;
 pos.y+=s.x;
 float zone=clamp((r-.215)/.175,0.,1.);
 vec2 dj=-6.*zone*(1.-zone)*(radialScale-1.)*radial/.175;
 vec2 slope=grad.xy*press+s.yz;
 vec3 dx=vec3(1.+jac+p.x*dj.x,slope.x,p.y*dj.x);
 vec3 dz=vec3(p.x*dj.y,slope.y,1.+jac+p.y*dj.y);
 float sweep=(1.-over)*.43+over*.19;
 pos+=vec3(d.x,0.,d.z)*cap.x*(1.-sweep*(1.-cap.x))+vec3(0.,d.y,0.)*cap.x;
 d.xz*=1.+sweep*(2.*cap.x-1.);
 dx+=d*cap.y;
 dz+=d*cap.z;
 P=pos; N=normalize(cross(dz,dx));
 shade=vec2(cap.x,front);
 float z=1.-.28*pos.z;
 gl_Position=vec4(pos.x*1.25,-.12*z+2.*(pos.y-.184*pos.z),-.31*pos.z,z);
}
`;
const FRAGMENT=`#version 300 es
precision highp float;
in vec3 P,N;
in vec2 shade;
uniform vec4 field,motion;
uniform vec3 mouse,live;
uniform float tier;
out vec4 frag;
// Long rectangular stripboxes with rounded, imperfectly focused edges.
float softbox(vec3 r,vec3 c,vec3 axis,float l,float w,float aa) {
 vec3 dir=normalize(c);
 vec3 y=normalize(cross(dir,axis));
 vec3 x=cross(y,dir);
 vec2 pt=vec2(dot(r,x),dot(r,y));
 float d=pt.x*pt.x/(l*l);
 float face=smoothstep(.06,.64,dot(r,dir));
 float width=max(w,aa*.38);
 float k=pt.y/width;
 return face*exp2(-1.6*(d*d+k*k))*min(1.,w/width);
}
void main(){
 float t=field.x, energy=field.y, drag=field.z;
 float age=motion.x, impulse=motion.y;
 float dist=length(P.xz), y=P.y;
 vec3 v=normalize(vec3(-.28*P.x,.184-.28*y,1.-.28*P.z));
 vec3 n=normalize(N);
 float up=clamp(n.y,0.,1.);
 float edge=pow(1.-clamp(abs(dot(n,v)),0.,1.),4.);
 vec3 r=reflect(-v,n);
 float haze=smoothstep(.61,1.65,P.z)+.72*(1.-smoothstep(-.48,-.19,P.z));
 float aa=min(.45,length(fwidth(r)));
 float warp=sin(.72*t+.31)+.3*sin(t*.3);
 r.xy+=mouse.xy*mouse.z*vec2(.22,.17)+vec2(warp,.35*sin(t))*(.009+energy*.008);
 r=normalize(r);
 float p=shade.x;
 float cap=smoothstep(.16,.31,y);
 float distant=smoothstep(.27,.5,dist);
 float silk=softbox(r,vec3(-.18,.87,-.46),vec3(1.,.24,.24),.84,.042,aa)*1.21;
 silk+=softbox(r,vec3(.70,.58,.44),vec3(.09,.9,-.12),.62,.052,aa);
 silk+=softbox(r,vec3(-.916,.19,-.37),vec3(.12,.99,.18),.71,.023,aa)*1.09;
 silk+=softbox(r,vec3(.61,.28,-.87),vec3(-.7,-.38,.08),.44,.025,aa)*.7;
 float soft=softbox(r,vec3(-.28,.84,-.6),vec3(1.,.25,.24),.89,.166,aa)*.30+
        softbox(r,vec3(.60,.78,.37),vec3(.04,1.,-.16),.71,.095,aa)*.21+
        softbox(r,vec3(-.94,.04,-.33),vec3(.13,.86,.09),.88,.12,aa)*.16;
 if(tier>1.5) {
   silk+=softbox(r,vec3(.65,.28,.79),vec3(.1,.83,-.18),.33,.009,aa)*.41;
   soft+=softbox(r,vec3(.56,.25,-.88),vec3(-.7,-.38,.08),.47,.12,aa)*.12;
 }
 // An array of long flags and angled strip lights in the mirrored studio.
 float bands=softbox(r,vec3(-.67,-.37,-.65),vec3(.14,.94,.02),.83,.057,aa)
    +softbox(r,vec3(.9,-.13,-.49),vec3(-.2,.99,.08),.64,.046,aa)
    +softbox(r,vec3(.54,-.75,.46),vec3(.8,.52,-.22),.53,.067,aa)*.74;
 float high=smoothstep(.018,.20,y);
 float breakup=sin(8.*r.x+9.*P.x+4.*r.z)*sin(r.y*4.+.35+t*.09+P.x*17.);
 silk*=mix(.53,1.28,high);
 silk+=bands*(.27+.86*high);
 float shadeScale=(.43+.57*smoothstep(-.27,.51,n.y+.43*edge))*(.86+.14*up);
 float occlusion=mix(.69,1.,smoothstep(.08,.34,y))*(1.-.32*(1.-distant)*smoothstep(.15,.42,P.z));
 float back=1.-.73*haze;
 float rim=edge*(.04+.27*high)*(.52+.48*cos(P.x*25.+P.y*17.));
 float base=.004+.031*up*up*max(0.,r.y)+(.012+.022*cap)*edge;
 // The long strip reflections are cut by two flags to keep the troughs dark.
 float cuts=.5+.5*sin(P.x*23.+P.z*14.+4.1*r.z+2.6*r.x+t*.12);
 float maskLight=.12+.88*smoothstep(.21,.94,cuts);
 float total=base+(silk+soft*.49)*shadeScale*occlusion*(.85+.36*breakup)*mix(maskLight,1.,high)+rim;
 float lightBand=softbox(r,vec3(-.34,.12,-.95),vec3(.9,.24,-.41),.43,.068,aa);
 float glancing=softbox(r,vec3(.64,.23,-.79),vec3(.8,-.28,.76),.63,.051,aa);
 total+=(lightBand+glancing)*(.2+high*.88)*(.51+.49*cuts);
 float horizon=pow(max(0.,1.-abs(r.y-.22)),21.);
 total+=horizon*(.012+.19*cuts)*(.15+.85*(1.-smoothstep(-.77,-.38,r.z)));
 float tip=pow(max(0.,1.-abs(n.x*.6+n.y*.68+.09)),14.);
 total+=high*tip*(.12+.78*max(0.,n.y+.1))*(.23+.77*cuts);
 float accents=softbox(r,vec3(.32,.93,-.2),vec3(.92,-.1,.1),.32,.063,aa)
              +softbox(r,vec3(-.74,.19,.67),vec3(.17,.89,-.37),.56,.046,aa);
 total+=accents*(.15+.78*high);
 float cone=smoothstep(.13,.6,dist);
 float glint=exp(-14.*abs(dist-.32));
 float wave=exp(-43.*abs(dist-age*.69))*impulse;
 float running=.5+.5*sin(dist*23.-t*6.+4.*r.y-live.x*3.);
 float power=energy*(.56+.44*running)+drag*.33;
 float red=softbox(r,vec3(.795,-.39,-.35),vec3(.11,.9,.37),.57,.033,aa)+
 softbox(r,vec3(-.32,-.46,.91),vec3(.9,.11,.7),.51,.046,aa)*.8+
 softbox(r,vec3(-.71,-.4,-.56),vec3(-.12,.92,-.2),.45,.022,aa)*.8;
 red=red*(.58+1.02*power+1.15*impulse)+edge*(.012+.14*power)+.22*glint*red;
 float spots=pow(max(0.,cos(24.*P.x+19.*P.z+r.x*3.-t*.16)),8.);
 red+=glint*(.74+power)*spots*(.15+soft+silk+bands+edge);
 float emitter=exp(-28.*abs(dist-.28))*(1.-up*.44)*max(0.,n.z);
 red+=emitter*pow(max(0.,sin(38.*P.x+3.*r.x+.25*t)),12.)*(.87+power);
 red+=(.03+.21*power+.31*impulse)*glint*(1.-up*.68)*smoothstep(-.22,.15,P.z);
 red+=(.53*silk+.48)*wave+ .1*power*(1.-up)*(.32+.7*p);
 float transmitted=pow(max(0.,edge),2.)*(.14+.64*power+impulse*.55)*smoothstep(.2,.41,y);
 red+=transmitted;
 vec3 metal=vec3(.995,.987,1.035)*max(total,.011);
 metal+=vec3(1.,.022,.093)*red;
 float coverage=smoothstep(-.55,-.39,P.z);
 float floorFade=1.-.33*smoothstep(.21,.74,P.z)*smoothstep(.18,.92,dist);
 float dim=mix(.7,1.,smoothstep(-.38,.03,P.z));
 vec3 result=vec3(.004)+metal*back*dim*mix(floorFade,1.,cap);
 result+=vec3(.64,.02,.058)*pow(max(0.,cos(17.*P.x+8.*r.y-.35*t)),7.)*
    exp(-8.*abs(P.z-1.35))*smoothstep(.86,.96,r.z)*max(0.,1.-abs(P.x)*3.);
 frag=vec4(min(result,vec3(1.)),coverage)*vec4(vec3(coverage),1.);
}
`;
const FULL=`#version 300 es
out vec2 uv;
void main(){
 vec2 q=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));
 uv=q;
 gl_Position=vec4(q*2.-1.,0.,1.);
}
`;
const LENS=`#version 300 es
precision highp float;
in vec2 uv;
uniform sampler2D surface;
uniform vec2 texel;
uniform float tier;
uniform vec4 field;
out vec4 color;
void main(){
 vec2 q=vec2(abs(uv.x-.5),1.-uv.y);
 vec4 c=texture(surface,uv);
 // Subtle iron motes travel around the poles only at the highest tier.
 if(q.y<.53 && c.a<.001){
   color=vec4(0);
   if(tier>1.5&&q.x<.284&&q.y>.10){
      vec2 pos=(uv-vec2(.5,.54))*vec2(1.6,1.);
      float angle=atan(pos.y,pos.x);
      float drift=field.x*(.077+.21*field.y);
      vec2 coord=vec2((angle+drift)*8.,length(pos)*23.);
      vec2 cell=floor(coord);
      float h=fract(sin(dot(cell,vec2(45.29,76.331)))*314.17);
      float life=.5+.5*sin(h*129.+1.7*field.x+cell.y);
      vec2 m=fract(coord)-vec2(.16+.68*h,.5+.28*sin(9.*h+angle+field.x*.84));
      float a=exp2(-1600.*dot(m,m))*life*(1.-smoothstep(.24,.46,length(pos)))*
        smoothstep(.68,1.,h)*(.45+field.y*.64+field.z*.5);
      color=vec4(mix(vec3(.97,.13,.22),vec3(1.),step(.87,h))*a,a);
   }
   return;
 }
 float bokeh=.95*(1.-smoothstep(.485,.575,q.y))*smoothstep(.18,.38,q.x)
       +smoothstep(.59,.89,q.y)*(.77+.23*smoothstep(.12,.39,q.x));
 if(tier>0.5){
    float radius=(.41+bokeh*3.31)*max(.65,1./(880.*texel.y));
    vec2 d=texel*radius;
    vec4 neighbors=texture(surface,uv+d*vec2(.391,.821))+texture(surface,uv+d*vec2(-.391,-.821))
       +texture(surface,uv+d*vec2(-.821,.391))+texture(surface,uv+d*vec2(.821,-.391));
    vec4 near=(c*2.+neighbors)/6.;
    if(bokeh>.025||tier>1.5) {
     vec4 farSum=texture(surface,uv+d*vec2(1.5,.51))+texture(surface,uv+d*vec2(-1.5,-.51))
       +texture(surface,uv+d*vec2(-.51,1.5))+texture(surface,uv+d*vec2(.51,-1.5));
     near=mix(near,farSum*.25,bokeh*.40);
    }
    c=mix(c,near,.66+bokeh*.34);
 }
 color=c;
}
`;

// Pole centers at unequal azimuths avoid mechanical bilateral repetition.
// Derivatives travel with the mesh so a moving tip remains optically continuous.
function makeMesh(scale) {
 const poles=[];
 const center=[0,0,.002,.229,.002,.039,0.0]; poles.push(center);
 for(let ring=1;ring<=3;ring++){
  const n=ring*6;
  for(let i=0;i<n;i++){
    const phase=(i*2.4+ring*4.5)%6.283;
    const a=(i+[0,.065,.37,.12][ring])*2*Math.PI/n+.019*Math.sin(phase);
    const r=[0,.069,.132,.197][ring]+.0034*Math.sin(i*25.7+.47);
    const dx=[0,.017,.063,.087][ring]*(1.+.18*Math.sin(phase*6.));
    const h=[0,.107,.097,.081][ring]*(1.+.20*Math.cos(phase*2.7));
    const radius=[0,.038,.041,.043][ring];
    poles.push([Math.cos(a)*r,Math.sin(a)*r, Math.cos(a)*dx,h,Math.sin(a)*dx,radius,phase]);
  }
 }
 function series(start,end){
  const count=Math.max(74,Math.round(151*scale));
  const sides=Math.max(28,Math.round(51*scale));
  const one=limit=>Array.from({length:sides},(_,i)=>.258+.00245*(i+1)/scale+(limit-.258-.00245*sides/scale)*((i+1)/sides)**1.92);
  return [...one(-start).reverse().map(x=>-x), ...Array.from({length:2*count+1},(_,i)=>.258*(i-count)/count), ...one(end)];
 }
 const X=series(-1.05,1.05),Z=series(-.56,1.75);
 const w=X.length,h=Z.length;
 const vertices=new Float32Array(w*h*15), indices=new Uint32Array((w-1)*(h-1)*6);
 let n=0,m=0;
 for(let j=0;j<h;j++) for(let i=0;i<w;i++){
   const x=X[i],z=Z[j];
   const r2=x*x+z*z,r=Math.sqrt(r2);
   const k=Math.pow(r/.197,5.05),a=.234/(1+k),g=-5.05*a*k/((1+k)*(r2+1e-13));
   let nearest=center,best=9;
   if(r<.257)for(const p of poles){
    const d=(x-p[0])**2+(z-p[1])**2;
    if(d<best){best=d;nearest=p}
   }
   const [cx,cz,ax,ay,az,radius,seed]=nearest;
   const offset=0.095;
   const f=Math.sqrt(best/(radius*radius)+offset*offset);
   const u=Math.max(0,1.+offset-f);
   const y=u*u*(1+.54*(1-u));
   const grad=-(2*u*(1+.54*(1-u))-.54*u*u)/(f*radius*radius);
   vertices[n++]=x;vertices[n++]=a;vertices[n++]=z;
   vertices[n++]=g*x;vertices[n++]=g*z;vertices[n++]=Math.hypot(cx,cz);
   vertices[n++]=y;vertices[n++]=grad*(x-cx);vertices[n++]=grad*(z-cz);
   vertices[n++]=ax;vertices[n++]=ay;vertices[n++]=az;vertices[n++]=seed;
   vertices[n++]=cx+ax;vertices[n++]=a+ay-.184*(cz+az);
   if(i<w-1&&j<h-1){
     const b=i+j*w;
     indices[m++]=b;indices[m++]=b+w;indices[m++]=b+1;
     indices[m++]=b+1;indices[m++]=b+w;indices[m++]=b+w+1;
   }
 }
 return {vertices,indices};
}
function program(gl,v,f){
 const p=gl.createProgram();
 for(const [kind,source] of [[gl.VERTEX_SHADER,v],[gl.FRAGMENT_SHADER,f]]){
   const s=gl.createShader(kind);gl.shaderSource(s,source);gl.compileShader(s);
   if(!gl.getShaderParameter(s,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(s));
   gl.attachShader(p,s);gl.deleteShader(s);
 }
 gl.linkProgram(p);
 if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(p));
 const u={};
 for(const key of ['field','motion','mouse','live','tier','texel','surface'])u[key]=gl.getUniformLocation(p,key);
 return {p,u};
}
class LiquidGL {
 constructor(gl){
  this.gl=gl;
  this.main=program(gl,VERTEX,FRAGMENT);
  this.lens=program(gl,FULL,LENS);
  this.mesh=gl.createVertexArray();
  this.v=gl.createBuffer();this.i=gl.createBuffer();
  gl.bindVertexArray(this.mesh); gl.bindBuffer(gl.ARRAY_BUFFER,this.v);gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,this.i);
  let offset=0;
  [3,3,3,4,2].forEach((size,i)=>{gl.enableVertexAttribArray(i);gl.vertexAttribPointer(i,size,gl.FLOAT,false,60,4*offset);offset+=size});
  gl.bindVertexArray(null);
  this.tex=gl.createTexture();this.fb=gl.createFramebuffer();this.depth=gl.createRenderbuffer();
  gl.bindTexture(gl.TEXTURE_2D,this.tex);
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
 }
 configure(tier,w,h){
   const gl=this.gl;
   const density=tier===0?.50:tier===1?.86:1.16;
   if(this.density!==density) {
    this.density=density;
    const data=makeMesh(density);
    this.count=data.indices.length;
    gl.bindVertexArray(this.mesh);gl.bindBuffer(gl.ARRAY_BUFFER,this.v);
    gl.bufferData(gl.ARRAY_BUFFER,data.vertices,gl.STATIC_DRAW);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,data.indices,gl.STATIC_DRAW);
    gl.bindVertexArray(null);
   }
   if(this.w===w&&this.h===h)return;
   this.w=w;this.h=h;
   gl.canvas.width=w;gl.canvas.height=h;
   gl.bindTexture(gl.TEXTURE_2D,this.tex);
   gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,w,h,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
   gl.bindRenderbuffer(gl.RENDERBUFFER,this.depth);
   gl.renderbufferStorage(gl.RENDERBUFFER,gl.DEPTH_COMPONENT16,w,h);
   gl.bindFramebuffer(gl.FRAMEBUFFER,this.fb);
   gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,this.tex,0);
   gl.framebufferRenderbuffer(gl.FRAMEBUFFER,gl.DEPTH_ATTACHMENT,gl.RENDERBUFFER,this.depth);
   gl.bindFramebuffer(gl.FRAMEBUFFER,null);
   gl.viewport(0,0,w,h);
 }
 draw(tier,field,motion,mouse,live){
   const gl=this.gl;
   const {p,u}=this.main;
   gl.bindFramebuffer(gl.FRAMEBUFFER,this.fb);
   gl.enable(gl.DEPTH_TEST);gl.clearColor(0,0,0,0);gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
   gl.useProgram(p);
   gl.uniform4fv(u.field,field);gl.uniform4fv(u.motion,motion);gl.uniform3fv(u.mouse,mouse);gl.uniform3fv(u.live,live);
   gl.uniform1f(u.tier,tier);
   gl.bindVertexArray(this.mesh);gl.drawElements(gl.TRIANGLES,this.count,gl.UNSIGNED_INT,0);
   gl.bindVertexArray(null);
   gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.disable(gl.DEPTH_TEST);
   gl.useProgram(this.lens.p);
   gl.uniform1i(this.lens.u.surface,0);
   gl.uniform2f(this.lens.u.texel,1/this.w,1/this.h);
   gl.uniform1f(this.lens.u.tier,tier);
   gl.uniform4fv(this.lens.u.field,field);
   gl.drawArrays(gl.TRIANGLES,0,3);
 }
 dispose(){
   const gl=this.gl;
   gl.deleteProgram(this.main.p);gl.deleteProgram(this.lens.p);gl.deleteBuffer(this.v);gl.deleteBuffer(this.i);
   gl.deleteVertexArray(this.mesh);gl.deleteTexture(this.tex);gl.deleteRenderbuffer(this.depth);gl.deleteFramebuffer(this.fb);
 }
}
class FerroFluid {
 constructor(canvas){
   this.canvas=canvas;this.config={mode:'balanced',reduced:false,hidden:false,drag:false,busy:false,hover:false,progress:null};
   this.stats={fps:0,frames:0,mode:'balanced',tier:1,paused:false,renderer:'WebGL2',width:0,height:0};
   this.down=0;this.t=0;this.mood=0;this.turn=0;this.lastPointer=0;this.last=0;this.burst=0;
   this.a=[0,.17,0,0,0,0,0,0,0];this.v=this.a.map(()=>0);this.target=this.a.slice();
   this.onRestore=()=>{this.prepare();this.wake()};
   this.onLoss=e=>{e.preventDefault();this.lost=true;this.sleep()};
   this.onVisibility=()=>{if(this.hidden())this.sleep();else this.wake()};
   canvas.addEventListener('webglcontextlost',this.onLoss);
   canvas.addEventListener('webglcontextrestored',this.onRestore);
   document.addEventListener('visibilitychange',this.onVisibility);
   this.observer=new ResizeObserver(()=>this.wake());
   this.observer.observe(canvas);
   this.loop=t=>{this.id=0;this.frame(t)};
   this.prepare();this.wake();
 }
 prepare(){
   this.lost=false;
   const gl=this.canvas.getContext('webgl2',{alpha:true,antialias:false,premultipliedAlpha:true,depth:false,stencil:false,powerPreference:'low-power'});
   if(gl){
     try{this.gpu=new LiquidGL(gl)}catch(err){console.error(err);this.stats.error=String(err)}
   }
   if(!this.gpu){
     this.stats.renderer='Canvas2D';
     if(gl){
       const old=this.canvas;
       this.canvas=old.cloneNode(false);
       this.observer.unobserve(old);old.replaceWith(this.canvas);
       this.observer.observe(this.canvas);
     }
     this.cpu=this.canvas.getContext('2d');
   }
 }
 paint(w,h){
   if(this.canvas.width===w&&this.canvas.height===h&&this.painted)return;
   this.canvas.width=w;this.canvas.height=h;
   window.paintFerro(this.cpu,w,h);this.painted=true;
 }
 hidden(){return this.disposed||this.lost||this.config.hidden||document.hidden}
 set(updates){
   const was=this.config.mode;Object.assign(this.config,updates);
   if(was!==this.config.mode){this.down=0;this.slow=0}
   if(this.hidden()){this.sleep();return}
   this.wake();
 }
 pointer(x,y){
   if(this.config.reduced||this.config.mode==='minimal'||this.hidden())return;
   const valid=Number.isFinite(x)&&Number.isFinite(y)&&x>=0&&x<=1&&y>=0&&y<=1;
   if(valid){this.target[0]=(x-.5)*1.6;this.target[1]=.56-y}
   this.target[2]=valid?1:0;
   this.lastPointer=performance.now();this.wake();
 }
 pulse(name){
   if(this.config.reduced)return;
   const preset={add:[.64,-.9,1],remove:[.36,-.5,2],format:[.46,.35,3],start:[.95,-.7,4],complete:[1,1,5],error:[.64,-.9,6],cancel:[.4,-.65,7]}[name];
   if(!preset)return;
   if(name==='format')this.turn+=.85;
   this.burst=performance.now();this.impulse=preset;this.wake()
 }
 wake(){
   if(this.hidden())return;
   this.stats.paused=false;
   if(this.timer){clearTimeout(this.timer);this.timer=0}
   if(!this.id)this.id=requestAnimationFrame(this.loop);
 }
 sleep(){
   if(this.id)cancelAnimationFrame(this.id);
   if(this.timer)clearTimeout(this.timer);
   this.id=this.timer=0;this.last=0;this.stats.paused=true;
 }
 frame(now){
   if(this.hidden())return this.sleep();
   const c=this.config;
   const steady=c.reduced||c.mode==='minimal'||!this.gpu;
   let age=this.burst?Math.max(0,(now-this.burst)/1000):10;
   let [impact,sign,code]=this.impulse||[0,0,0];
   const excite=!steady&&(now-this.lastPointer<800||age<1.32||c.drag||c.busy);
   const dt=Math.max(1,now-(this.last||now-16));
   const frameMs=1000/(c.mode==='ultra'?144:c.busy?60:90);
   if(excite&&this.last&&dt<frameMs-.54){this.id=requestAnimationFrame(this.loop);return}
   this.last=now;
   let tier=c.mode==='ultra'?2:c.mode==='minimal'?0:1;
   if(!this.gpu)tier=0;
   if(excite&&this.prevExcite&&dt>28&&dt<250){
     this.slow=(this.slow||0)+1;
     if(this.slow>15&&this.down<3){this.down++;this.slow=0;this.lastDrop=now}
   }else if(dt<21&&excite){
     this.slow=Math.max(0,(this.slow||0)-.5);
     if(this.down&&now-(this.lastDrop||0)>12000){this.down--;this.lastDrop=now}
   }
   this.prevExcite=excite;
   const fps=1000/dt;this.stats.fps=Math.round((this.stats.fps||fps)*.85+fps*.15);
   const scale=[1,.8,.66,.52][this.down];
   if(this.down>=2)tier=Math.max(0,tier-1);
   const width=this.canvas.clientWidth||innerWidth,height=this.canvas.clientHeight||innerHeight;
   const budget=[850000,1740000,2780000][tier];
   const ratio=scale*Math.min(devicePixelRatio||1,Math.sqrt(budget/(width*height)));
   const w=Math.max(1,Math.round(width*ratio)),h=Math.max(1,Math.round(height*ratio));
   Object.assign(this.stats,{mode:c.mode,tier,width:w,height:h,scale,frames:this.stats.frames+1});
   const tgt=this.target;
   const f=c.progress==null?0:Math.min(1,Math.max(0,c.progress));
   tgt[3]=c.busy?(c.progress==null?.61:.36+.57*f):0;
   tgt[4]=c.drag?1:0;tgt[5]=c.hover?1:0;tgt[6]=f;tgt[7]=c.busy?1:0;tgt[8]=this.turn;
   const a=this.a,v=this.v;
   if(steady){for(let i=0;i<a.length;i++){a[i]=i<3?0:tgt[i];v[i]=0}impact=0}
   else{
    let left=Math.min(.116,dt*.001);
    this.t+=left*(1.+a[3]*.78+a[4]*.37);
    while(left>0){
     const step=Math.min(.009,left);
     for(let i=0;i<a.length;i++){
       const spring=i<3?156:122;
       v[i]+=((tgt[i]-a[i])*spring-v[i]*(i<3?19:16))*step;
       a[i]+=step*v[i];
     }
     left-=step;
    }
   }
   const weight=impact*Math.exp(-age*2.77)*Math.min(1,age*14.);
   if(this.gpu){
     this.gpu.configure(tier,w,h);
     this.gpu.draw(tier,[this.t,a[3],a[4],a[5]],[age,weight,sign,code],a.slice(0,3),a.slice(6,9))
   }else if(this.cpu)this.paint(w,h);
   if(steady)return;
   if(excite)this.id=requestAnimationFrame(this.loop);
   else this.timer=setTimeout(()=>this.wake(),55+this.down*16);
 }
 dispose(){
  this.disposed=true;this.sleep();this.observer.disconnect();
  document.removeEventListener('visibilitychange',this.onVisibility);
  this.canvas.removeEventListener('webglcontextlost',this.onLoss);
  this.canvas.removeEventListener('webglcontextrestored',this.onRestore);this.gpu?.dispose()
 }
}
window.FerroFluid=FerroFluid;
})();


