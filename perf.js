if(E.FLAT)await page.evaluate(()=>{window.__flat=1});
const base=E.CSS||'';if(base)await page.addStyleTag({content:base});
await page.evaluate(()=>{const R=window.requestAnimationFrame.bind(window);window.__js=[];window.requestAnimationFrame=(f)=>R((t)=>{const a=performance.now();try{f(t)}finally{window.__js.push(performance.now()-a)}});
 window.__rec=()=>{let on=true,last=0;const d=[];window.__js.length=0;const s=(t)=>{if(last)d.push(t-last);last=t;on&&R(s)};R(s);return()=>{on=false;d.sort((a,b)=>a-b);const n=d.length,q=(p)=>+(d[Math.min(n-1,Math.floor(n*p))]||0).toFixed(1),sum=d.reduce((a,b)=>a+b,0);const j=[...window.__js].sort((a,b)=>a-b);return{fps:+(n/sum*1000).toFixed(1),p50:q(.5),p95:q(.95),p99:q(.99),max:q(.9999),slow25:d.filter(x=>x>25).length,slow50:d.filter(x=>x>50).length,js95:+(j[Math.floor(j.length*.95)]||0).toFixed(1),jsmax:+(j[j.length-1]||0).toFixed(1)}}}});
const run=async(n,f)=>{await page.evaluate(()=>{window.__stop=window.__rec()});await f();const r=await page.evaluate(()=>window.__stop());console.log('  '+n.padEnd(22),JSON.stringify(r))};
await W(3500);await page.evaluate(()=>window.__tset(x=>({...x,studioShelf:true})));await W(400);await page.evaluate(()=>window.__tnav('studio'));await W(2500);
for(const [k,nm] of [[true,'винил'],['cd','CD']]){await page.evaluate(k=>window.__tset(x=>({...x,studioShelf:k})),k);await W(700);await page.locator('.sn-t button').nth(2).click();await W(4500);
 const wheel=async(ms,dy,gap)=>{const t0=Date.now();const b=await page.locator('.sh-st').boundingBox();await page.mouse.move(b.x+b.width*.35,b.y+b.height*.6);while(Date.now()-t0<ms){await page.mouse.wheel(0,dy);await W(gap)}};
 await run(nm+': покой',()=>W(1500));await run(nm+': листаем вперёд',()=>wheel(4500,100,90));await run(nm+': назад (готовое)',()=>wheel(4000,-100,90));
 await run(nm+': окно→большое',async()=>{await page.setViewportSize({width:1900,height:1040});await W(1800)});await run(nm+': обратно',async()=>{await page.setViewportSize({width:1440,height:900});await W(1800)});
 if(E.SHOT)await page.screenshot({path:`shot-${E.SHOT}-${nm==='CD'?'cd':'lp'}.png`});}
console.log('  слоёв DOM в полке',await page.evaluate(()=>document.querySelectorAll('.sh-st *').length));
