/* 01.01.2027 Заставка Пульса: стеклянный знак собирается светом, тяжелеет, капля падает и застывает нижней панелью.
   Работает в отдельном потоке (Worker + OffscreenCanvas): пока главный поток строит страницу, картинка не дёргается.
   Там, где так нельзя, файл подключается обычным скриптом — PulseLaunch.start(...) рисует в главном потоке.
   Контур знака — точные точки логотипа (mark.bin: расстояние до края и наклон поверхности, посчитаны заранее). */
(function (G) {
  'use strict';
  const FS = `#version 300 es
precision highp float;
uniform vec2 uR; uniform float uT,uX,uH,uPx,uL; uniform sampler2D uMono; uniform vec3 uC[4]; uniform vec4 uB,uTab;
out vec4 O;
#define PI 3.14159265
#define T0 1.50
const float XL=.40; const vec2 LD=vec2(-.5547,-.8321);
float sat(float x){return clamp(x,0.,1.);}
float eo(float x){return 1.-pow(1.-sat(x),4.);}
float eio(float x){x=sat(x);return x<.5?4.*x*x*x:1.-pow(-2.*x+2.,3.)/2.;}
float e2(float a,float b,float x){return eio((x-a)/(b-a));}
float spr(float t){return t<=0.?0.:1.-exp(-8.*t)*(cos(12.*t)+.667*sin(12.*t));}
float h3(vec3 p){p=fract(p*.1031);p+=dot(p,p.zyx+31.32);return fract((p.x+p.y)*p.z);}
float rbox(vec2 p,vec2 b,float r){p=abs(p)-b+r;return length(max(p,0.))+min(max(p.x,p.y),0.)-r;}
float covp(float d){return sat(.5-d/uPx);}
float beat(float t){if(t<0.)return 0.;float m=mod(t,1.15);return exp(-pow((m-.13)/.07,2.))+.58*exp(-pow((m-.38)/.085,2.));}
float sm(float a,float b,float k){float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*k*.25;}
vec2 rot(vec2 p,float a){float c=cos(a),s=sin(a);return vec2(c*p.x+s*p.y,-s*p.x+c*p.y);}
vec3 bg(){return mix(vec3(.0392),vec3(1.),uL);}
// ---------- цвет за стеклом: четыре пятна, цвета — с обложки последней песни. a — сколько цвета в точке
vec4 mesh(vec2 P){float t=uT*.55;vec2 p=P+vec2(34.*sin(P.y*.008+t*1.3),40.*sin(P.x*.009-t));vec2 a;float w;vec4 c=vec4(0.);
 a=p-vec2(-130.+40.*sin(t),-190.+30.*cos(t*1.2));w=exp(-dot(a,a)/30000.)*.95;c+=vec4(uC[0]*w,w);
 a=p-vec2(140.+30.*cos(t*1.1),-20.+60.*sin(t*.8));w=exp(-dot(a,a)/22000.)*.85;c+=vec4(uC[1]*w,w);
 a=p-vec2(-110.+50.*cos(t*.9),170.+40.*sin(t));w=exp(-dot(a,a)/36000.);c+=vec4(uC[2]*w,w);
 a=p-vec2(110.,290.+30.*sin(t*1.3));w=exp(-dot(a,a)/26000.)*.7;c+=vec4(uC[3]*w,w);return c;}
vec3 back(vec2 P){float i=smoothstep(.15,1.1,uT);vec4 m=mesh(P*1.9);float s=rot(P,-.75).y,a=exp(-pow((s+78.*sin(uT*.8))/13.,2.)),b=exp(-pow((s-74.+40.*sin(uT*.6))/5.,2.));
 if(uL>.5){vec3 c=m.rgb/max(m.a,.001);return mix(vec3(1.),mix(c,vec3(1.),sat(a*.80+b*.6)),(1.-exp(-m.a*3.2))*.95*i);}
 return bg()+(m.rgb*1.05+vec3(1.,.95,.9)*(a*.75+b*.45))*i;}
vec3 outer(vec2 P){float i=smoothstep(.40,1.75,uT),b=1.+.10*beat(uT-T0),g=(h3(vec3(floor(gl_FragCoord.xy/1.5),3.))-.5)*.022;vec4 m=mesh(P);
 if(uL>.5){vec3 c=m.rgb/max(m.a,.001);return mix(vec3(1.),mix(c,vec3(1.),.22)+g,(1.-exp(-m.a*.95))*.66*i*b);}
 return bg()+(m.rgb*.52+g*dot(m.rgb,vec3(.4)))*i*b;}
// ---------- знак: одна отливка
float SZ(){return 232.*(1.+.045*beat(uT-T0))*(1.+.055*pow(1.-sat(uT/2.1),3.));}
vec3 mono(vec2 P,float s){vec2 q=P/s*100.,c=clamp(q,-59.,59.);vec3 m=texture(uMono,c/120.+.5).rgb;m.r=(m.r+length(q-c))*s/100.;return m;}
float panel(vec2 P,float w,float sq){float hx=mix(26.,uB.z,w),hy=mix(24.,uB.w,sat(w*2.))*(1.-sq);return rbox(P-vec2(uB.x,uB.y+uB.w*sq*.9),vec2(hx,hy),hy);}
float D(vec2 P){float x=uX,s=SZ();float d=mono(P,s).r;if(x<=0.)return d;
 if(x<XL+.02){float g=eio(x/.22),up=e2(.16,.34,x);float core=mono(P,s*mix(1.,.34,g)).r-10.*g+40.*up;
  float dn=sat((x-.10)/(XL-.10)),k=dn*dn*.985;float v=dn*(1.-smoothstep(.97,1.,dn));vec2 st=vec2(1.-.22*v,1.+.42*v);float R=mix(-10.,27.,g);
  float dr=(length((P-vec2(uB.x*k,uB.y*k))/st)-R)*min(st.x,st.y);float d2=sat((x-.15)/(XL-.10)),k2=d2*d2*.985;float sa=length(P-vec2(uB.x*k2,uB.y*k2))-5.5*smoothstep(.2,.3,x);
  d=sm(core,dr,mix(.5,72.,g));if(x>.12)d=sm(d,sa,mix(.5,26.,smoothstep(.12,.24,x)));if(x<XL)return d;}
 float u=x-XL,w=u<=0.?0.:spr(u*1.9),q=u<=0.?0.:.34*exp(-16.*u)*cos(34.*u);float X=P.x-uB.x;
 return panel(P,w,q)+3.2*exp(-14.*u)*sin(X*.11+u*60.)*(1.-sat(abs(X)/uB.z))*step(P.y,uB.y);}
// настоящая панель: цвета сняты с неё самой
vec3 matte(vec2 P,float d,float act){vec2 p=P-uB.xy;vec3 c=mix(vec3(.067,.067,.075),vec3(.949),uL);float r=mix(.5,1.,act);
 float cap=rbox(p-vec2(uTab.x+uTab.y*uTab.w,0.),vec2(28.,22.)*r,22.*r);c=mix(c,mix(vec3(.204,.204,.212),vec3(.812),uL),covp(cap)*sat(act*1.6)*step(0.,uTab.w));
 float l=sat(1.-abs(d+.5)/.8);return c+l*mix(mix(.085,.17,sat(.5-p.y/56.)),-.05,uL);}
float ring(vec2 P){float k=sat((uX-XL)/(.97-XL));return -30.+(uH*1.3)*(1.-pow(1.-k,2.3))*smoothstep(0.,.16,k);}
vec4 scene(vec2 P){float t=uT,x=uX,d=D(P);
 float al=1.,gl=0.;if(x>XL){float F=ring(P),r=length(P-uB.xy);al=smoothstep(F-150.,F,r);gl=exp(-pow((r-F+40.)/36.,2.))*.12*(1.-sat((x-XL)/(.97-XL)))*(1.-uL);}
 float q=1.-smoothstep(.08,.74,x);float fr=mix(-150.,300.,smoothstep(0.,1.,(t-.06)/1.45)),k=fr-dot(P,vec2(.743,.669));
 float lit=x>0.?1.:smoothstep(0.,120.,k),hd=x>0.?0.:exp(-pow((k-34.)/30.,2.));
 vec3 B=bg()+(outer(P)-bg())*q;
 if(uL>.5){vec4 m=mesh(P*1.3);vec3 tc=mix(m.rgb/max(m.a,.001),vec3(.45,.5,.62),.35);B*=mix(vec3(1.),tc,(.20*exp(-max(d,0.)/11.)+.10*exp(-max(d,0.)/40.))*lit*(1.-sat(x*1.5)));}
 else B+=exp(-max(d,0.)/30.)*.020*lit*(1.-sat(x*1.6))+vec3(.9,.95,1.)*hd*exp(-max(d,0.)/24.)*.07;
 B+=gl;
 float X=(x-XL)*.6/(1.-XL)/.36;X=(x-XL)/((1.-XL)/.6);float mk=smoothstep(.04,.15,X),dk=smoothstep(.12,.31,X);
 // под каплей уже стоит настоящая панель: её не видно, пока стекло ею не стало
 float a=covp(d)*max(lit,sat(hd*1.4));
 if(X>0.&&a<1.)al=max(al,covp(rbox(P-uB.xy,uB.zw+1.,uB.w+1.))*(1.-dk)*(1.-step(.2,X)*a));
 if(a<=0.)return vec4(B*al,al);
 // ---------- стекло
 float s=SZ(),g=x<=0.?0.:eio(x/.22),u=sat(-d/17.);const float E=7.;vec2 S=vec2(0.);
 if(x>0.){vec2 w=vec2(D(P+vec2(E,0.))-D(P-vec2(E,0.)),D(P+vec2(0.,E))-D(P-vec2(0.,E)))/(2.*E);S=w*1.9*(1.-u)*(1.-u);}
 S=mix(S,mono(P,s*mix(1.,.34,g)).gb,1.-smoothstep(.02,.15,x));S*=1.-.93*exp(-dot(P,P)/(s*s*.030))*(1.-smoothstep(.05,.2,x));
 float L=length(S)+1e-4,gM=1.-smoothstep(.40,.46,x);vec2 n=vec2(D(P+vec2(.9,0.))-D(P-vec2(.9,0.)),D(P+vec2(0.,.9))-D(P-vec2(0.,.9)));n=normalize(n+1e-5);
 float ub=sat(-d/15.),v=1.-ub;vec2 o=mix(-n*88.*(1.-sqrt(max(1.-v*v,0.))),-S/L*96.*(1.-1./sqrt(1.+L*L)),gM),Q=P*.86;
 vec3 c=vec3(back(Q+o*.87).r,back(Q+o).g,back(Q+o*1.13).b)*(1.-.10*v*(1.-gM));
 float rim=exp(-pow((d+1.3)/1.05,2.)),gE=(1.-.55*exp(-dot(P,P)/110.)*gM)*lit,l=dot(n,LD);
 float sp=gE*rim*(pow(sat(l),2.)*1.05+pow(sat(-l),3.)*.7+.10)+(exp(-pow((d+8.25)/3.3,2.))*pow(sat(-l),4.)*.20+v*v*v*.05)*(1.-gM);
 vec3 N=normalize(vec3(S,1.)),H=normalize(vec3(-.42+.22*sin(t*1.3),-.62,.85));float hi=pow(sat(dot(N,H)),70.)*.50+pow(sat(dot(N,normalize(vec3(.5,.62,.7)))),26.)*.07;
 sp+=((hi*covp(d+2.)+rim*.24)*gE+hd*(rim*1.15+exp(-pow((d+4.)/5.,2.))*.20+.05*covp(d+1.)))*gM;
 vec3 K,SP;
 if(uL>.5){K=mix(c,c*c*.9+c*.1,.35);K=mix(K,K*K*.80,rim*(.35+.45*sat(.5-l*.5)));K=mix(K,vec3(1.),sat(hi*1.25+exp(-pow((d+3.9)/1.25,2.))*(.20+.75*sat(l))+exp(-pow((d+3.9)/1.25,2.))*.35*sat(-l)));SP=vec3(0.);}
 else{K=c*1.12+.020;SP=vec3(.95,.97,1.)*sp;}
 K=mix(K,mix(mix(K*.35+vec3(.17,.175,.19),vec3(.19,.195,.21),.5),vec3(.93,.935,.95),uL),mk*(1.-dk)*.85);K=mix(K,matte(P,d,X>0.?eo((X-.22)/.16):0.),dk);SP*=1.-dk;
 float ga=1.;if(X>.2){vec2 p=P-uB.xy;for(int i=0;i<6;i++){if(float(i)>=uTab.z)break;float z=eo((X-.25-float(i)*.06)/.15);if(z>0.)ga=min(ga,1.-smoothstep(0.,10.,34.*z-length(p-vec2(uTab.x+uTab.y*float(i),0.)))*smoothstep(0.,.5,z));}ga*=1.-smoothstep(.55,.6,X);}
 return vec4(mix(B*al,K,ga*a)+SP*a,min(1.,mix(al,1.,ga*a)+max(SP.r,SP.b)*a*.7));}
void main(){vec2 P=(vec2(gl_FragCoord.x,uR.y-gl_FragCoord.y)-.5*uR)*uPx;vec4 c=scene(P);c.rgb+=(h3(vec3(gl_FragCoord.xy,fract(uT)*91.))-.5)/255.*1.6*step(.002,c.a);O=clamp(c,0.,1.);}`;
  const VS = '#version 300 es\nvoid main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}';

  function start(canvas, o, say) {
    const raf = G.requestAnimationFrame ? G.requestAnimationFrame.bind(G) : (f) => setTimeout(() => f(performance.now()), 16);
    let gl, dead = false, U = {}, size = 1, t0 = 0, tx = 0, bar = [0, 410, 118, 28], tab = [-84, 56, 4, 0], last = 0, slow = 0, seen = 0, want = false, hurry = false;
    const k = 412 / Math.min(o.w, o.h * .60, 560), W = o.w * k, H = o.h * k;   // лёжа и на планшете знак не разрастается
    const MIN = o.short ? 0.74 : 2.55, DUR = o.short ? 1.08 : 1.3, ease = o.short ? 2.55 : 1;   // короткая: тот же свет, но в два с половиной раза быстрее
    const clock = (t) => (o.short ? (t < .66 ? t * ease : .66 * ease + (t - .66)) : t);
    const fit = () => { const d = Math.min(o.dpr, 2.25) * size; canvas.width = Math.round(o.w * d); canvas.height = Math.round(o.h * d); gl.viewport(0, 0, canvas.width, canvas.height); gl.uniform2f(U.uR, canvas.width, canvas.height); gl.uniform1f(U.uPx, W / canvas.width); };
    const draw = (t, x) => { gl.uniform1f(U.uT, t); gl.uniform1f(U.uX, x); gl.drawArrays(gl.TRIANGLES, 0, 3); };
    const fail = (e) => { if (!dead) { dead = true; say('fail', String((e && e.message) || e)); } };
    const tick = (n) => {
      if (dead) return; if (!t0) { t0 = n; say('go'); }
      const t = (n - t0) / 1000;
      // телефон не успевает — рисуем мельче: на мягком свете это не видно, а движение остаётся ровным
      if (last && seen < 40) { seen++; if (n - last > 24) slow++; if (slow > 6 && size > .6) { size *= .72; slow = 0; seen = 0; fit(); } } last = n;
      if (!tx && want && (t >= MIN || (hurry && clock(t) >= 1.45))) { tx = n; say('exit'); }
      const x = tx ? Math.min(1, (n - tx) / 1000 / DUR) : 0; draw(clock(t), x);
      if (x >= 1) { dead = true; say('done'); return; } raf(tick);
    };
    (async () => {
      const bin = new Float32Array(await (await fetch(o.base + 'mark.bin')).arrayBuffer().then((b) => { const i = new Int16Array(b), f = new Float32Array(i.length); for (let j = 0; j < i.length; j++) f[j] = i[j] / (j % 4 ? 8192 : 400); return f.buffer; }));
      gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false, powerPreference: 'high-performance' }); if (!gl) throw new Error('нет webgl2');
      canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); fail('видеокарта забрала холст'); });
      const sh = (ty, s) => { const q = gl.createShader(ty); gl.shaderSource(q, s); gl.compileShader(q); return q; }, p = gl.createProgram(), a = sh(gl.VERTEX_SHADER, VS), b = sh(gl.FRAGMENT_SHADER, FS);
      gl.attachShader(p, a); gl.attachShader(p, b); gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error('шейдер: ' + (gl.getShaderInfoLog(b) || gl.getProgramInfoLog(p)));
      gl.useProgram(p); for (const n of ['uR', 'uT', 'uX', 'uH', 'uPx', 'uL', 'uMono', 'uC', 'uB', 'uTab']) U[n] = gl.getUniformLocation(p, n);
      const N = Math.round(Math.sqrt(bin.length / 4)); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, N, N, 0, gl.RGBA, gl.FLOAT, bin);
      for (const [x, y] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, x, y);
      gl.uniform1i(U.uMono, 0); gl.uniform1f(U.uH, H); gl.uniform1f(U.uL, o.light ? 1 : 0); gl.uniform3fv(U.uC, new Float32Array(o.cols.flat())); gl.uniform4fv(U.uB, bar); gl.uniform4fv(U.uTab, tab);
      fit(); draw(.01, .3); draw(0, 0); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));   // первая отрисовка готовит программу — до начала, а не на первом кадре
      if (dead) return; if (o.still) { const q = o.still; gl.uniform4fv(U.uB, q.bar || bar); gl.uniform4fv(U.uTab, q.tab || tab); draw(q.t, q.x); say('still'); return; }
      raf(tick);
    })().catch(fail);
    return {
      // b: [центр x, центр y, половина ширины, половина высоты, x первой вкладки, шаг, сколько, какая открыта] — в точках экрана от центра
      exit(b, now) { if (now) hurry = true; if (b) { bar = [b[0] * k, b[1] * k, b[2] * k, b[3] * k]; tab = [b[4] * k, b[5] * k, b[6], b[7]]; if (gl && U.uB) { gl.uniform4fv(U.uB, bar); gl.uniform4fv(U.uTab, tab); } } want = true; },
      stop() { dead = true; try { const e = gl && gl.getExtension('WEBGL_lose_context'); if (e) e.loseContext(); } catch {} },
    };
  }
  G.PulseLaunch = { start };
  if (typeof G.importScripts === 'function' && typeof document === 'undefined') {
    let c = null;
    G.onmessage = (e) => { const m = e.data; if (m.canvas) c = start(m.canvas, m.o, (k, v) => G.postMessage([k, v])); else if (m.exit !== undefined && c) c.exit(m.exit, m.now); };
  }
})(typeof self !== 'undefined' ? self : window);
