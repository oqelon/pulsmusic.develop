// Сайт Пульса: складывающиеся слова, полосы, меню, выбор экранов. Без библиотек и куки. Счётчик посещений обезличенный: +1 к числу за день.
(()=>{
const D=document,$=(s,r=D)=>r.querySelector(s),$$=(s,r=D)=>[...r.querySelectorAll(s)],still=matchMedia('(prefers-reduced-motion:reduce)').matches;
// шапка прячется, когда читают вниз, и возвращается, как только листают вверх
const hds=$$('.hd');let last=scrollY;addEventListener('scroll',()=>{const y=scrollY,d=y-last;if(Math.abs(d)<6&&y>90)return;hds.forEach(h=>h.classList.toggle('up',d>0&&y>90));last=y},{passive:true});
// меню на узких экранах
$$('.mn').forEach(b=>{const m=D.getElementById(b.getAttribute('aria-controls'));b.onclick=()=>{m.showModal();b.setAttribute('aria-expanded','true')};m.addEventListener('close',()=>b.setAttribute('aria-expanded','false'));$('.x',m).onclick=()=>m.close();m.addEventListener('click',e=>{if(e.target.closest('a'))m.close()})});
matchMedia('(min-width:1081px)').addEventListener('change',e=>{if(e.matches)$$('.mm[open]').forEach(m=>m.close())});
// устройство посетителя: главная кнопка и метка «Ваше устройство». Определяется в браузере и никуда не отправляется
const ua=navigator.userAgent,os=/Android/i.test(ua)?'android':/iPhone|iPad|iPod/.test(ua)||(/Mac/.test(ua)&&navigator.maxTouchPoints>1)?'ios':/Windows/.test(ua)?'win':/Mac/.test(ua)?'mac':'';
const G='https://github.com/oqelon/pulsmusic.develop/releases/latest/download/',go={win:['Скачать для Windows',G+'Pulse-Windows-Setup.exe'],mac:['Скачать для Mac','/download/#mac'],android:['Скачать для Android',G+'Pulse-Android-arm64.apk'],ios:['Открыть в браузере','/web/']};
$$('[data-dl]').forEach(a=>{const k=a.dataset.dl==='pc'?(os==='mac'?'mac':'win'):a.dataset.dl==='phone'?(os==='ios'?'ios':'android'):os||'win';a.textContent=go[k][0];a.href=a.dataset.pre&&go[k][1][0]==='/'?a.dataset.pre+go[k][1]:go[k][1]});
$$('[data-other]').forEach(a=>{if(os&&os!=='win')a.textContent='Для других устройств'});
$$('.os').forEach(u=>{const li=$$('li',u).filter(e=>e.dataset.os===os);if(!li.length)return;li.slice().reverse().forEach(e=>u.prepend(e));if(os==='mac')return;li[0].querySelector('b').insertAdjacentHTML('beforeend',' <span class="y">Ваше устройство</span>')});
// слово, растянутое ровно по своим краям
const cx=D.createElement('canvas').getContext('2d');
const word=t=>{cx.font='800 100px Medeo,system-ui';const n=[...t].length-1,m=cx.measureText(t),l=-m.actualBoundingBoxLeft,u=-m.actualBoundingBoxAscent;return `<svg viewBox="${l} ${u} ${m.actualBoundingBoxRight-l-4*n} ${m.actualBoundingBoxDescent-u}" preserveAspectRatio="none" aria-hidden="true"><text font-family="Medeo,system-ui" font-weight="800" font-size="100" letter-spacing="-4">${t}</text></svg>`};
const rows=(f,H)=>{const o=[0,1,2,3].map(j=>Math.exp(-((j-f)**2)/.62)),w=o.map(v=>1+5.6*v),g=H*.035,k=(H-3*g)/w.reduce((a,b)=>a+b);let y=0;return w.map((v,j)=>{const h=v*k,r=[y,h,.34+.66*Math.min(1,o[j])];y+=h+g;return r})};
// складывание идёт только у слов, которые сейчас на экране
const eye=new IntersectionObserver(es=>es.forEach(e=>{e.target._see=e.isIntersecting;(e.target._an||[]).forEach(a=>e.isIntersecting?a.play():a.pause())}),{rootMargin:'80px'});
const fold=el=>{el.innerHTML=word(el.dataset.w).repeat(4);const s=[...el.children],F0=+el.dataset.f||0,p0=Math.acos(1-F0*2/3);el._an=[];let H0=0;
 const lay=()=>{const H=el.clientHeight;if(!H||H===H0)return;H0=H;el._an.forEach(a=>a.cancel());const M=rows(0,H)[0][1],css=r=>({transform:`translateY(${r[0]}px) scaleY(${r[1]/M})`,opacity:r[2]});
  rows(F0,H).forEach((r,i)=>{s[i].style.height=M+'px';Object.assign(s[i].style,css(r))});if(still)return;
  const fr=Array.from({length:89},(_,i)=>rows(1.5-1.5*Math.cos(p0+i/88*Math.PI*2),H));el._an=s.map((e,k)=>e.animate(fr.map(r=>css(r[k])),{duration:11000,iterations:Infinity}));if(!el._see)el._an.forEach(a=>a.pause())};
 new ResizeObserver(lay).observe(el);eye.observe(el)};
const run=()=>{$$('.fold').forEach(fold);$$('.ac button').forEach(b=>b.insertAdjacentHTML('afterbegin',word(b.dataset.w)))};
Promise.race([D.fonts.load('800 100px Medeo','Пульс FLAC'),new Promise(r=>setTimeout(r,4000))]).then(run,run);
$$('.ac button').forEach(b=>b.onclick=()=>b.setAttribute('aria-expanded',b.classList.toggle('on')));
// выбор кадра: проигрыватели Studio и экраны компьютера
$$('[data-pick]').forEach(w=>{const im=$$('[data-im] img,[data-im] video',w),bt=$$('button',w),p=$('[data-tx]',w);const set=i=>{im.forEach((e,j)=>e.classList.toggle('on',i===j));bt.forEach((e,j)=>{e.classList.toggle('on',i===j);e.setAttribute('aria-pressed',i===j)});if(p)p.textContent=bt[i].dataset.t;w._film&&w._film()};bt.forEach((e,i)=>e.onclick=()=>set(i))});
// записи экрана: играет только выбранная и только пока её видно; кто просил меньше движения, видит кадр и кнопки плеера
$$('.vd').forEach(b=>{const w=b.closest('[data-pick]'),v=$$('video',b);let see=false;if(still)v.forEach(e=>{e.controls=true});
 const go=w._film=()=>v.forEach(e=>{const on=see&&e.classList.contains('on');if(on&&!e.src)e.src=e.dataset.v+'.mp4';if(on&&!still)e.play().catch(()=>{});else if(e.src)e.pause()});new IntersectionObserver(x=>{see=x[0].isIntersecting;go()},{threshold:.2}).observe(b)});
// ссылка вида /help/#mac открывает нужный вопрос
const open=()=>{const e=location.hash.length>1&&D.getElementById(decodeURIComponent(location.hash.slice(1)));if(e&&e.tagName==='DETAILS'){e.open=true;e.scrollIntoView({block:'center'})}};addEventListener('hashchange',open);open();
// счётчик: «сайт открыли» и «нажали скачать» — без номера посетителя, без куки, ничего не сохраняется в браузере
if(location.hostname==='pulsmusic.ru'){const hit=o=>{try{fetch('https://pulse-online.pulsmusic.workers.dev/st/hit',{method:'POST',headers:{'content-type':'text/plain'},body:JSON.stringify(o),keepalive:true,credentials:'omit'}).catch(()=>{})}catch{}};
 let h='';try{h=D.referrer?new URL(D.referrer).hostname:''}catch{}const tag=(new URLSearchParams(location.search).get('from')||'').toLowerCase().replace(/[^a-z0-9-]/g,'').slice(0,24);
 if(h!==location.hostname)hit({e:'open',src:/(^|\.)(t\.me|telegram\.(org|me))$/.test(h)||/^tg/.test(tag)?'tg':/(^|\.)github\.(com|io)$/.test(h)?'gh':/(^|\.)(google|yandex|ya|bing|duckduckgo)\.[a-z.]+$/.test(h)?'find':h?'other':tag?'other':'direct',tag});
 D.addEventListener('click',e=>{const a=e.target.closest&&e.target.closest('a[href*="/releases/"]');if(!a)return;const f=a.href;const pl=/Windows|\.exe/.test(f)?'win':/Mac|\.dmg/.test(f)?'mac':/Android|\.apk/.test(f)?'android':'';if(pl)hit({e:'dl',pl})},true)}
})();
