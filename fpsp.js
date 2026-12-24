(() => {
  // ../../../../../mnt/user-data/outputs/pulse-desktop/src/services/fps.js
  var fpsInfo = { gl: null };
  var box = null;
  var raf = 0;
  var off = null;
  var EV = ["pointerdown", "pointermove", "wheel", "keydown"];
  function toggleFps() {
    if (box) {
      cancelAnimationFrame(raf);
      box.remove();
      box = null;
      off && off();
      off = null;
      return;
    }
    box = document.createElement("div");
    box.className = "pulse-fps";
    box.setAttribute("aria-hidden", "true");
    box.style.cssText = "position:fixed;left:16px;bottom:16px;z-index:9999;padding:10px 14px;border-radius:14px;background:#111;color:#fff;font:600 14px/20px monospace;white-space:pre;pointer-events:none;contain:content";
    document.body.appendChild(box);
    let last = 0, d = [], at = 0, worst = 0, ask = 0, lat = [], shown = null, peak = 0;
    const ch = new MessageChannel();
    ch.port1.onmessage = (e) => {
      const v = performance.now() - e.data;
      if (v >= 0 && v < 5e3) lat.push(v);
    };
    const ev = (e) => {
      if (!ask) {
        const n = performance.now(), t = e.timeStamp;
        ask = t > 0 && t <= n && n - t < 5e3 ? t : n;
      }
    };
    EV.forEach((x) => window.addEventListener(x, ev, { capture: true, passive: true }));
    off = () => {
      EV.forEach((x) => window.removeEventListener(x, ev, true));
      ch.port1.close();
    };
    const f = (now) => {
      if (last) d.push(now - last);
      last = now;
      if (ask) {
        ch.port2.postMessage(ask);
        ask = 0;
      }
      if (now - at > 1e3 && d.length) {
        const sum = d.reduce((a, b) => a + b, 0), max = Math.max(...d);
        worst = Math.max(worst * 0.7, max);
        if (lat.length) {
          lat.sort((a, b) => a - b);
          shown = lat[lat.length >> 1];
          peak = lat[lat.length - 1];
          lat = [];
        }
        const g = fpsInfo.gl;
        box.textContent = Math.round(1e3 * d.length / sum) + " \u043A\u0430\u0434\u0440\u043E\u0432/\u0441, \u0441\u0430\u043C\u044B\u0439 \u0434\u043E\u043B\u0433\u0438\u0439 " + Math.round(max) + " \u043C\u0441 (\u043D\u0435\u0434\u0430\u0432\u043D\u043E " + Math.round(worst) + ")\n\u043E\u0442\u043A\u043B\u0438\u043A " + (shown == null ? "\u043F\u043E\u043A\u0430 \u043D\u0435\u0442: \u043D\u0430\u0436\u043C\u0438\u0442\u0435 \u0438\u043B\u0438 \u043F\u0440\u043E\u043A\u0440\u0443\u0442\u0438\u0442\u0435" : Math.round(shown) + " \u043C\u0441, \u0445\u0443\u0434\u0448\u0438\u0439 " + Math.round(peak)) + "\n\u0434\u043E\u043B\u044C\u0448\u0435 25 \u043C\u0441: " + d.filter((x) => x > 25).length + (g ? "\n\u043F\u043E\u043B\u043A\u0430 " + g.info + ", \u0447\u0451\u0442\u043A\u043E\u0441\u0442\u044C " + Math.round(g.q * 100) + "%" : "");
        d = [];
        at = now;
      }
      raf = requestAnimationFrame(f);
    };
    raf = requestAnimationFrame(f);
  }
  if (typeof window !== "undefined") window.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.code === "KeyF" && !e.repeat) {
      e.preventDefault();
      e.stopPropagation();
      toggleFps();
    }
  }, true);

  // ../../../../../tmp/fpsent.js
  window.__fps = toggleFps;
})();
