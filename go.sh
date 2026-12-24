set +e
sysctl -n machdep.cpu.brand_string hw.ncpu; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
v(){ echo "== $1 [$2]"; CSS="$3" DSF=2 SHOT="$4" node run.cjs $2 perf.js; }
v "как есть" ui-a "" base
v "без фильтров" ui-a '.sh *{filter:none!important}'
v "без масок" ui-a '.sh *{-webkit-mask-image:none!important;mask-image:none!important}'
v "без подписей" ui-a '.sh-l{display:none!important}'
v "без will-change" ui-a '.sh *{will-change:auto!important}'
v "без нижней плашки и фона" ui-a '.sh-c{display:none!important}'
v "без обратных сторон" ui-a '.sh-f.bk,.cq.bk{display:none!important}'
v "без корешков" ui-a '.sh-sp{display:none!important}'
