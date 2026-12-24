set +e
sysctl -n machdep.cpu.brand_string hw.ncpu; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
ws(){ ps -Ao rss,comm | grep -E "WindowServer|WebKit.GPU|WebContent" | sort -rn | head -4 | awk '{printf "   память %s МБ %s\n",$1/1024,$2}'; }
v(){ echo "== $1 [$2]"; (sleep 14; ws) & CSS="$3" DSF=2 SHOT="$4" FLAT="$5" node run.cjs $2 perf.js; wait; }
v "было" ui-a "" base ""
v "стало (один холст)" ui-b "" flat 1
v "было, без фильтров" ui-a '.sh *{filter:none!important}' "" ""
