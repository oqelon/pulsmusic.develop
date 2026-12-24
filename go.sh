set +e
sysctl -n machdep.cpu.brand_string; for z in ui-*.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
for k in 1 2; do for u in v80 v901 vnew; do echo "== замер $u $k"; [ $u = v80 ] && ST= || ST=1; ST=$ST DSF=2 node run.cjs ui-$u pulse.js; done; done
