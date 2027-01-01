/* 01.01.2027 Живые моменты: подключили наушники (капля с именем падает в мини-плеер) и Искра (капли двух друзей сливаются, загорается бенгальский огонь).
   Прозрачный холст поверх страницы, рисует отдельный поток — как заставка (launch.js). Картинки (имя, аватарки, знак) приходят готовыми. */
(function (G) {
  'use strict';
  const COM = `#version 300 es
precision highp float;
uniform vec2 uR,uS,uXs; uniform float uT,uPx,uL,uW,uY,uHas; uniform vec3 uC; uniform vec4 uTo,uM; uniform sampler2D uX,uK; out vec4 O;
#define PI 3.14159265
const vec2 LD=vec2(-.5547,-.8321);
float sat(float x){return clamp(x,0.,1.);}
float eo(float x){return 1.-pow(1.-sat(x),4.);}
float eio(float x){x=sat(x);return x<.5?4.*x*x*x:1.-pow(-2.*x+2.,3.)/2.;}
float ss(float x){x=sat(x);return x*x*(3.-2.*x);}
float spr(float t){return t<=0.?0.:1.-exp(-7.5*t)*(cos(11.*t)+.68*sin(11.*t));}
float h1(float n){return fract(sin(n*127.1)*43758.5453);}
float h3(vec3 p){p=fract(p*.1031);p+=dot(p,p.zyx+31.32);return fract((p.x+p.y)*p.z);}
float n3(vec3 p){vec3 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(mix(h3(i),h3(i+vec3(1,0,0)),f.x),mix(h3(i+vec3(0,1,0)),h3(i+vec3(1,1,0)),f.x),f.y),mix(mix(h3(i+vec3(0,0,1)),h3(i+vec3(1,0,1)),f.x),mix(h3(i+vec3(0,1,1)),h3(i+vec3(1,1,1)),f.x),f.y),f.z);}
float rb(vec2 p,vec2 b,float r){p=abs(p)-b+r;return length(max(p,0.))+min(max(p.x,p.y),0.)-r;}
float cv(float d){return sat(.5-d/uPx);}
float sm(float a,float b,float k){float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*k*.25;}
vec2 rot(vec2 p,float a){float c=cos(a),s=sin(a);return vec2(c*p.x+s*p.y,-s*p.x+c*p.y);}
// холст прозрачный: over — краска с плотностью, add — чистый свет
vec4 A=vec4(0.); void over(vec3 c,float a){A=vec4(c*a+A.rgb*(1.-a),a+A.a*(1.-a));} void add(vec3 c){A.rgb+=c;A.a=max(A.a,0.);}
vec4 X(vec2 p){p/=uXs;if(p.x<0.||p.y<0.||p.x>1.||p.y>1.)return vec4(0.);return texture(uX,p);}
vec3 edge(float d,vec2 n,float T){float v=1.-sat(-d/T),ln=exp(-pow((d+1.2)/1.,2.)),l=dot(n,LD);
 return vec3(.96,.98,1.)*(ln*(pow(sat(l),2.)+pow(sat(-l),3.)*.60+.14)+exp(-pow((d+T*.55)/(T*.22),2.))*pow(sat(-l),4.)*.16+v*v*v*.06);}
float D(vec2 p);
vec2 N(vec2 p){vec2 e=vec2(.9,0.);return normalize(vec2(D(p+e)-D(p-e),D(p+e.yx)-D(p-e.yx))+1e-5);}
`, END = `
void main(){vec2 p=vec2(gl_FragCoord.x,uR.y-gl_FragCoord.y)*uPx;scene(p);float z=(h3(vec3(gl_FragCoord.xy,fract(uT)*91.))-.5)/255.;O=vec4(clamp(A.rgb+z*A.a,0.,1.),clamp(A.a,0.,1.));}`;
  const M = {
    // uY — где стоит капля, uW — половина её ширины, uTo.xy — куда падает (uHas — есть ли куда), uM — мини-плеер: центр и половины
    head: { T: 5.0, cues: { drop: 3.15, land: 3.98 }, fs: `const float TC=3.15,TF=3.42,TL=3.98;
vec2 C(){float k=sat((uT-TF)/(TL-TF));return vec2(mix(uS.x*.5,uTo.x,ss(k*1.02)),mix(uY,uTo.y,k*k*.82+k*.18*k)-26.*sin(PI*k)*(1.-k));}
float D(vec2 p){float t=uT,cx=uS.x*.5;if(t>=(uHas>.5?TL:TC+.75))return 1e3;float dn=eio(t/.62);if(uHas<.5)dn*=1.-eio((t-TC-.12)/.6);vec2 c=t<TF||uHas<.5?vec2(cx,mix(-44.,uY,dn)):C();vec2 q=p-c;
 float op=spr((t-.52)*.92)*(1.-eio((t-TC)/.27));float k=uHas>.5?sat((t-TF)/(TL-TF)):0.,r0=mix(23.,19.,ss((t-TC)/.3));float hx=mix(r0,uW,op),hy=mix(r0,30.,sat(op));
 float fall=t<.62?sin(PI*sat(t/.62))*.22:sin(PI*min(k*1.05,1.))*.34;vec2 st=vec2(1.-.55*fall,1.+fall);float d=rb(q/st,vec2(hx,hy),min(hx,hy))*min(st.x,st.y);
 float nk=1.-ss((t-.30)/.36);if(uHas<.5)nk=max(nk,ss((t-TC-.25)/.3));if(nk>.01){float top=p.y+6.-16.*nk*exp(-pow((p.x-cx)/46.,2.))*sin(PI*sat(t/.5));d=sm(d,top,max(64.*nk,.5));}return d;}
void scene(vec2 p){float t=uT,cx=uS.x*.5,u=uHas>.5?t-TL:-1.;
 if(u>0.){vec2 c=uM.xy,h=uM.zw;float r=rb(p-c,h,min(h.y,32.)),in_=cv(r);vec3 w=mix(vec3(.80,.78,1.),uC,.35);float l=mix(1.,.55,uL);
  add(w*l*exp(-abs(r)/1.1)*exp(-u*3.4)*.5*exp(-pow((p.x-uTo.x-u*420.)/90.,2.)));float d=length((p-uTo.xy)*vec2(1.,1.5))-u*190.;add(w*l*in_*exp(-pow(d/9.,2.))*exp(-u*6.5)*.30);
  add(w*l*in_*exp(-pow((p.x-uTo.x-u*330.)/22.,2.))*exp(-pow((p.y-uTo.y)/15.,2.))*(1.-smoothstep(.5,.9,u))*.16);}
 float d=D(p);if(d>70.)return;float fl=ss((t-TC)/.3)*uHas,in_=ss((t-.05)/.3);over(vec3(0.),mix(.42,.24,fl)*mix(1.,.45,uL)*exp(-max(D(p-vec2(0.,mix(9.,4.,fl))),0.)/mix(18.,7.,fl))*in_);
 float ca=cv(d);if(ca<=0.)return;vec2 n=N(p);float v=1.-sat(-d/16.);
 vec3 g=mix(vec3(.082,.085,.094)+uC*(.045+.085*exp(-pow((p.y-uY-24.)/17.,2.))),vec3(.955,.96,.97)+uC*.03-vec3(.05)*exp(-pow((p.y-uY-26.)/14.,2.)),uL);g=mix(g,mix(g+.20,vec3(.90,.93,.97),uL),fl);
 vec2 ip=vec2(cx-uW+30.,uY),o=vec2(0.,uXs.y*.5-uY);float show=ss((t-.84)/.34)*(1.-ss((t-TC+.10)/.16)),ic=ss((t-.66)/.28)*(1.-ss((t-TC+.10)/.16));
 for(int i=0;i<2;i++){float z=t-.95-float(i)*.28;if(z>0.&&t<TC)g+=(uL>.5?-.6:1.)*vec3(.9)*exp(-pow((length(p-ip)-14.-z*58.)/3.2,2.))*exp(-z*3.2)*.34;}
 bool ir=p.x<cx-uW+50.;vec4 x=ir?X(ip+(p-ip)/mix(.55,1.,spr((t-.66)*1.2)+.0001)+o):X(p+vec2((1.-show)*9.,0.)+o);float wi=ir?ic:show*smoothstep(0.,40.,cx-uW+56.+ss((t-.84)/.5)*(uW*2.+50.)-p.x);
 g=mix(g,x.rgb/max(x.a,.001),x.a*wi);
 g+=exp(-pow((p.x+p.y*.5-(cx-uW)-(t-1.35)*420.)/26.,2.))*step(1.2,t)*mix(.11,.25,uL);
 vec3 e=edge(d,n,16.);g=uL>.5?g-exp(-pow((d+.8)/.9,2.))*.10+e*.5:g+e;over(g,ca*mix(mix(.93,.95,uL),.72,fl)+ca*.05*v);}` },

    // uY — центр встречи, uTo — куда улетает знак: центр, половина размера; uHas — есть ли куда
    spark: { T: 4.9, cues: { meet: 1.62, fire: 2.2, land: 4.09 }, fs: `const float TM=1.62,TG=3.45,S0=84.;
vec2 CC(){return vec2(uS.x*.5,uY);}
float sep(){return (uS.x*.5+144.)*(1.-pow(sat(uT/TM),1.7));}
vec2 P1(){float a=2.5-3.9*ss(uT/TM);float w=min(uS.x,440.);return CC()+sep()*vec2(-cos(a)*mix(1.,.50*w/412.,ss(uT/.62)),sin(a)*.62);} vec2 P2(){return 2.*CC()-P1();}
float go(){return uHas>.5?eio((uT-TG)/.62):0.;}
vec2 CM(){float k=go();vec2 a=CC();return mix(a,uTo.xy,k)+vec2(0.,-30.*sin(PI*k)*(1.-k));}
float SR(){return mix(1.,uTo.z/(S0*1.09),go())*(uHas>.5?1.:1.+.35*ss((uT-TG)/.5));}
float spin(float u){return -.75*exp(-3.4*max(u-.5,0.))+1.5708*go();}
// двенадцать лучей знака: каждый вылетает чуть в своё время
float rays(vec2 q,float u){float d=length(q)-.20*S0;for(int i=0;i<12;i++){float f=float(i),m=mod(f,3.),L=m<.5?1.02:m<1.5?.62:.78,a=f*PI/6.;vec2 e=vec2(sin(a),-cos(a));L*=S0*max(spr((u-.50-.05*h1(f+3.))*1.15),0.);float k=clamp(dot(q,e),0.,L);d=sm(d,length(q-e*k)-mix(.105,.035,k/max(L,1.))*S0*sat(L/20.),.09*S0);}return d;}
float D(vec2 p){float t=uT;if(t<TM+.004)return sm(length(p-P1())-44.,length(p-P2())-44.,74.);
 float u=t-TM;float s=SR();vec2 q=(p-CM())/s;float an=atan(q.y,q.x),w=exp(-3.4*u)*sin(u*17.);float m=ss((u-.46)/.20);
 float bl=length(q)-mix(mix(62.5,56.,ss(u/.4)),16.,m)*(1.-.30*w*cos(2.*(an-1.347))+.035*sin(an*3.+t*5.)*exp(-u*1.6)*ss(u/.3));return (u<.46?bl:sm(bl,rays(rot(q,spin(u)),u),22.*(1.-m)+.5))*s;}
vec3 hot(float r){r*=2.;vec3 a=vec3(1.,.78,.20),b=vec3(1.,.42,.20),c=vec3(1.,.20,.78);return r<1.?mix(a,b,ss(r)):mix(b,c,ss(r-1.));}
vec3 two(vec2 p){float t=uT;vec3 c1=vec3(1.,.36,.33),c2=vec3(.27,.50,1.);if(t<TM){vec2 e=normalize(P2()-P1()+1e-4);return mix(c1,c2,smoothstep(-30.,30.,dot(p-CC(),e)));}
 float u=t-TM;vec2 q=(p-CM())/SR();float r=length(q);vec2 z=rot(q,(1.-sat(r/80.))*2.9*u+u*.9);float s=dot(z,vec2(.222,.975))+26.*(n3(vec3(z*.022,t*.5))-.5)*ss(u/.4);return mix(mix(c1,c2,smoothstep(-30.,30.,s)),hot(r/S0),ss((u-.34)/.34));}
void scene(vec2 p){float t=uT,u=t-TM,dim=ss(t/.5)*(1.-ss((t-TG-.05)/.6));vec2 cc=CC();float rr=length(p-cc);
 float fr=u<=0.?-1.:u*780.*(1.+u*.4),fl=u<=0.?0.:smoothstep(fr+10.,fr-120.,rr);over(mix(vec3(0.),uC*.20,fl),dim*mix(.74,.88,fl));
 vec3 tc=two(p);float d=D(p),s=SR(),g1=go();
 if(u>0.){add(mix(tc,vec3(1.,.75,.5),.4)*exp(-pow((rr-fr+20.)/30.,2.))*exp(-u*2.4)*.50*dim);float f=u-.5;if(f>0.)add(vec3(1.,.55,.28)*(exp(-rr/(60.+f*260.))*exp(-f*3.2)*.85+exp(-rr/95.)*.20*ss(f/.4)*(.85+.15*sin(t*23.)*sin(t*7.))*(1.-ss(g1*3.)))*dim);}
 add(tc*exp(-max(d,0.)/(34.*s))*.22*(u>.5?.7:1.)*max(dim,.25*step(.001,g1)*(1.-g1)));
 // искры: летят от огня, тормозят, падают и гаснут
 if(u>.52){float vis=1.-ss((t-TG)/.35);for(int i=0;i<34;i++){float f=float(i),b=f<20.?0.:.16+(f-20.)*.085,w=u-.54-b;if(w<=0.||w>1.15)continue;float a=h1(f)*6.2832,v=(f<20.?250.:150.)*(.55+.75*h1(f+40.)),lf=.55+.5*h1(f+80.);if(w>lf)continue;
   float e=(1.-exp(-3.1*w))/3.1,e0=(1.-exp(-3.1*max(w-.055,0.)))/3.1;vec2 k=vec2(cos(a),sin(a));vec2 x1=cc+k*(26.+v*e)+vec2(0.,95.*w*w),x0=cc+k*(26.+v*e0)+vec2(0.,95.*max(w-.055,0.)*max(w-.055,0.));vec2 ba=x1-x0,pa=p-x0;float hh=sat(dot(pa,ba)/max(dot(ba,ba),.01)),q=length(pa-ba*hh),z=1.-w/lf;
   float tw=.7+.3*sin(t*40.+f*9.);vec3 c=mix(vec3(1.,.30,.55),vec3(1.,.90,.62),z);add(c*(exp(-pow(q/(.9+.5*hh),2.))*1.1+exp(-q/4.5)*.20)*z*tw*vis*(.3+.7*hh));}}
 float ta=ss((u-.95)/.45)*(1.-ss((t-TG+.12)/.2));if(ta>0.&&p.y>uY+112.){vec4 x=X(vec2(p.x,p.y-uY-2.-(1.-ta)*10.));over(x.rgb/max(x.a,.001),x.a*ta);}
 float a1=uHas>.5?1.-smoothstep(TG+.60,TG+.66,t):1.-ss((t-TG)/.45);float ca=cv(d)*a1;
 vec2 kq=rot((p-CM())/s,spin(u))/(S0*1.09);vec4 k=u>.7&&max(abs(kq.x),abs(kq.y))<1.?texture(uK,kq*.5+.5):vec4(0.);float kz=ss((u-.86)/.22);
 if(ca>0.&&kz<1.){vec2 n=N(p);float T=16.*mix(1.,.45,ss((u-.5)/.3)),v=1.-sat(-d/T);vec3 g=tc*mix(.50,.92,ss((u-.4)/.4))+tc*tc*.30*v+.03;g*=.78+.44*n3(vec3((p-n*v*v*18.)*.03,t*.7));
  for(int i=0;i<2;i++){vec2 c=i==0?P1():P2();float z=1.-ss((t-TM+.26)/.22);vec2 q=(p-c)/max(z,.01);if(length(q)<33.&&t<TM){vec4 y=X(vec2(i==0?36.:110.,36.)+q);g=mix(g,y.rgb/max(y.a,.001),y.a*ss(z*1.6));}}
  g+=edge(d,n,T)*1.1;g+=exp(-pow(length((p-CM())/s-vec2(-16.,-20.))/20.,2.))*.16*(1.-ss((u-.45)/.2));over(g,ca*(1.-kz*step(.001,kz)*k.a));}
 if(kz>0.){vec3 c=k.rgb/max(k.a,.001);float sw=exp(-pow((dot(kq,vec2(.75,.66))-(u-1.05)*2.4)/.20,2.));over(c*(1.+.08*sin(t*19.))+sw*.45,k.a*kz*a1);}
}` } };
  const VS = `#version 300 es
void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}`;
  function start(canvas, o, say) {
    const m = M[o.kind], U = {}; let gl, dead = false, t0 = 0, size = 1, last = 0, slow = 0, seen = 0; const left = Object.entries(m.cues);
    const raf = (f) => (G.requestAnimationFrame ? G.requestAnimationFrame(f) : setTimeout(() => f(G.performance.now()), 16));
    const fail = (e) => { if (!dead) { dead = true; say('fail', String((e && e.message) || e)); } };
    const fit = () => { const d = Math.min(o.dpr, 2.25) * size; canvas.width = Math.round(o.w * d); canvas.height = Math.round(o.h * d); gl.viewport(0, 0, canvas.width, canvas.height); gl.uniform2f(U.uR, canvas.width, canvas.height); gl.uniform1f(U.uPx, o.w / canvas.width); };
    const aim = () => { const a = o.to; gl.uniform1f(U.uHas, a ? 1 : 0); gl.uniform4fv(U.uTo, a ? [a[0], a[1], a[2] || 0, 0] : [0, 0, 0, 0]); gl.uniform4fv(U.uM, o.box || [0, 0, 1, 1]); };
    const draw = (t) => { gl.clear(gl.COLOR_BUFFER_BIT); gl.uniform1f(U.uT, t); gl.drawArrays(gl.TRIANGLES, 0, 3); };
    const tick = (n) => {
      if (dead) return; if (!t0) { t0 = n; say('go'); } const t = (n - t0) / 1000;
      if (last && seen < 40) { seen++; if (n - last > 24) slow++; if (slow > 6 && size > .6) { size *= .72; slow = 0; seen = 0; fit(); } } last = n;
      while (left.length && t >= left[0][1]) say(left.shift()[0]);
      draw(t); if (t >= m.T) { dead = true; say('done'); return; } raf(tick);
    };
    (() => {
      gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false, preserveDrawingBuffer: !!o.still, powerPreference: 'high-performance' }); if (!gl) throw new Error('нет webgl2');
      canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); fail('видеокарта забрала холст'); });
      const sh = (ty, s) => { const q = gl.createShader(ty); gl.shaderSource(q, s); gl.compileShader(q); return q; }, p = gl.createProgram(), b = sh(gl.FRAGMENT_SHADER, COM + m.fs + END); gl.attachShader(p, sh(gl.VERTEX_SHADER, VS)); gl.attachShader(p, b); gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error('шейдер: ' + (gl.getShaderInfoLog(b) || gl.getProgramInfoLog(p)));
      gl.useProgram(p); gl.clearColor(0, 0, 0, 0); for (const n of ['uR', 'uS', 'uXs', 'uT', 'uPx', 'uL', 'uW', 'uY', 'uHas', 'uC', 'uTo', 'uM', 'uX', 'uK']) U[n] = gl.getUniformLocation(p, n);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
      [['uX', o.pic], ['uK', o.mark]].forEach(([n, im], i) => { if (!im) return; gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, im); gl.generateMipmap(gl.TEXTURE_2D);
        for (const [x, y] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, x, y); gl.uniform1i(U[n], i); });
      gl.uniform2f(U.uS, o.w, o.h); gl.uniform2fv(U.uXs, o.picSize); gl.uniform1f(U.uL, o.light ? 1 : 0); gl.uniform1f(U.uW, o.half || 0); gl.uniform1f(U.uY, o.y); gl.uniform3fv(U.uC, o.tint); aim();
      fit(); draw(2.4); draw(0); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
      if (o.still) { say('still'); return; } raf(tick);
    })();
    return { at: draw, aim(a, b) { o.to = a; o.box = b; if (gl) aim(); }, stop() { dead = true; try { const e = gl && gl.getExtension('WEBGL_lose_context'); if (e) e.loseContext(); } catch {} } };
  }
  const safe = (c, o, say) => { try { return start(c, o, say); } catch (e) { say('fail', String((e && e.message) || e)); return null; } };
  G.PulseMoments = { start: safe };
  if (typeof G.importScripts === 'function' && typeof document === 'undefined') {
    let c = null; G.onmessage = (e) => { const m = e.data; if (m.canvas) c = safe(m.canvas, m.o, (k, v) => G.postMessage([k, v])); else if (c && m.aim !== undefined) c.aim(m.aim, m.box); };
  }
})(typeof self !== 'undefined' ? self : window);
