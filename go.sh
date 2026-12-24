set +e
sysctl -n machdep.cpu.brand_string hw.ncpu; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
for k in 1 2; do for u in v901 vnew; do echo "== замер $u $k"; ENG=chromium SHOT=1 TAG=$u$k DSF=2 node run.cjs ui-$u int.js; done; done
