#!/bin/bash
set -Eeuo pipefail

hurl --unix-socket /unknown tests_unix_socket/unix_socket.hurl
