cargo test -p graft-cli --locked --features live-vhd --test live_cli_tests --no-run || exit 1
end=$(($(date +%s) + 5400))
i=0
seen=0
while [ "$(date +%s)" -lt "$end" ]; do
    i=$((i + 1))
    if ! timeout -k 30 600 cargo test -p graft-cli --locked --features live-vhd --test live_cli_tests -- --test-threads=1 --nocapture > loop.log 2>&1; then
        echo "LOOP $i FAILED $(date -u +%T)"
        grep -nE "PROBE|BFSVC|BOOT-|aborted|panicked" loop.log | head -60
        echo "LOOP-TAIL"
        tail -50 loop.log
        exit 1
    fi
    if grep -q PROBE loop.log; then
        seen=$((seen + 1))
        echo "LOOP $i SEEN $(date -u +%T)"
        grep PROBE loop.log | head -12
    fi
    rm -rf "$TEMP"/graft_cli_live_* "$TMP"/graft_run_* 2>/dev/null
done
echo "LOOP $i passes, $seen passes saw a refusal, no failure"
