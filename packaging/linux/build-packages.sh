#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Installs what a build needs on Ubuntu besides Rust and a C compiler. For the workflows.

set -euo pipefail

sudo apt-get update -q
sudo apt-get install -qy --no-install-recommends \
    libfontconfig-dev \
    libfreetype-dev \
    libxcb1-dev \
    libxkbcommon-dev \
    libxkbcommon-x11-dev \
    pkg-config
