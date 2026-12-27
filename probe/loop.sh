cargo test -p graft-cli --locked --features live-vhd --test live_cli_tests --no-run || exit 1
end=$(($(date +%s) + 2400))
i=0
while [ "$(date +%s)" -lt "$end" ]; do
    i=$((i + 1))
    echo "LOOP $i start $(date -u +%T)"
    if ! cargo test -p graft-cli --locked --features live-vhd --test live_cli_tests -- --test-threads=1 --nocapture > loop.log 2>&1; then
        echo "LOOP $i FAILED"
        grep -nE "PROBE87|code [1-9]|aborted|panicked|error|WinRE|unique GUID|^graft " loop.log | head -80
        echo "LOOP-TAIL"
        tail -60 loop.log
        exit 1
    fi
    grep -E "PROBE87|^aborted|^PROBEV .* code [1-9]" loop.log | sed "s/^/P$i /" | sort -k3 -u | head -12
    rm -rf "$TEMP"/graft_cli_live_* "$TMP"/graft_run_* 2>/dev/null
done
echo "LOOP $i passes, no failure"
