cargo test -p graft-winf --locked --features live-vhd --no-run || exit 1
for i in 1 2 3; do
    echo "PASS $i start $(date -u +%T)"
    if ! timeout -k 30 1500 cargo test -p graft-winf --locked --features live-vhd --no-fail-fast -- --test-threads=1 --nocapture > loop.log 2>&1; then
        echo "PASS $i FAILED or hung at $(date -u +%T)"
        grep -nE "^test |^running |Running |panicked|has been running" loop.log | tail -40
        echo "TAIL"
        tail -30 loop.log
        exit 1
    fi
    echo "PASS $i done $(date -u +%T)"
done
