set +e
for z in ui-b.zip; do n=${z%.zip}; mkdir -p $n; unzip -qo $z -d $n; done
for i in 1 2; do echo "== $i"; DSF=2 FLAT=1 node run.cjs ui-b lib.js; done
