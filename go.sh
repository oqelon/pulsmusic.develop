set +e
sysctl -n machdep.cpu.brand_string; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
for u in b a; do echo "== замер $u"; DSF=2 FLAT=$([ $u = b ] && echo 1) node run.cjs ui-$u perf.js; done
