#!/usr/bin/env bash
# Vercel build step: the web version of EV3 Studio -> app/dist.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd app
npm run build
