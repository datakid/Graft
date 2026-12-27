cargo test -p graft-cli --locked --features live-vhd --test live_cli_tests --no-run || exit 1
end=$(($(date +%s) + 3000))
i=0
while [ "$(date +%s)" -lt "$end" ]; do
    i=$((i + 1))
    echo "LOOP $i start $(date -u +%T)"
    if ! cargo test -p graft-cli --locked --features live-vhd --test live_cli_tests -- --test-threads=1 --nocapture > loop.log 2>&1; then
        echo "LOOP $i FAILED"
        grep -nE "PROBEB|BFSVC|BOOT-|aborted|panicked" loop.log | head -200
        echo "LOOP-TAIL"
        tail -60 loop.log
        exit 1
    fi
    if grep -q PROBEB loop.log; then
        echo "LOOP $i PROBEB"
        grep -E "PROBEB|BFSVC" loop.log
        exit 1
    fi
    rm -rf "$TEMP"/graft_cli_live_* "$TMP"/graft_run_* 2>/dev/null
done
echo "LOOP $i passes, no failure"
