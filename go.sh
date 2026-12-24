set +e
sysctl -n machdep.cpu.brand_string; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
for k in 1 2 3; do for u in b; do echo "== замер $u $k"; DSF=2 FLAT=1 node run.cjs ui-$u perf.js; done; done
