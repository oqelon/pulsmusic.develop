set +e
sysctl -n machdep.cpu.brand_string; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
for u in a b; do echo "== вход $u"; SHOT=$u FLAT=$([ $u = b ] && echo 1) DSF=2 node run.cjs ui-$u why.js; done
for u in a b; do echo "== замер $u"; DSF=2 SHOT=$u FLAT=$([ $u = b ] && echo 1) node run.cjs ui-$u perf.js; done
