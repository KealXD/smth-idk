#!/bin/sh
# Tests the party client against the party server's own code, run here by wrangler (npx gets it when it isn't installed).
set -eu
cd "$(dirname "$0")/.."
port=${PORT:-8790}
state=$(mktemp -d)
hash=$(node --input-type=module -e "import { premiumHash } from './party-server/src/auth.js'; console.log(await premiumHash('BRTHRHD-TEST-TEST-TEST-TEST'))")
export NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost WRANGLER_SEND_METRICS=false
(cd party-server && exec ${WRANGLER:-npx wrangler} dev test/worker.js --port "$port" --ip 127.0.0.1 --var ALLOW_OFFLINE:true \
    --var "PREMIUM_CODES:$hash" --persist-to "$state" --log-level warn >"$state/log" 2>&1) &
server=$!
trap 'kill $server 2>/dev/null; wait $server 2>/dev/null; rm -rf "$state"' EXIT
tries=0
until curl -fs "http://127.0.0.1:$port/v1/info" >/dev/null; do
    tries=$((tries + 1))
    if [ $tries -gt 60 ]; then
        cat "$state/log"
        exit 1
    fi
    sleep 1
done
PARTY_TEST_URL="http://127.0.0.1:$port" cargo test -p brthrhd party::client -- --ignored "$@"
