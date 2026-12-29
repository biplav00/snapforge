#!/bin/bash
# Pack the source of the bundled ffmpeg (GPL) for one Snapforge version: the two
# upstream archives and the script that builds them. build_dmg.sh runs this. To
# answer a request for an older version, check out its tag and run it by hand.
#
# Usage: collect-sources.sh <version>
set -euo pipefail
VERSION="${1:?usage: collect-sources.sh <version>}"
cd "$(dirname "$0")/../.."
packaging/build_ffmpeg.sh
# Same folders as here, so the script also works from the unpacked archive.
tar -cf "dist/Snapforge-$VERSION-ffmpeg-sources.tar" packaging/build_ffmpeg.sh dist/ffmpeg/sources
