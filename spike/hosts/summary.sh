#!/bin/sh
# @file summary.sh
# @brief Turns the RESULT lines of the spike into a table for the job summary.
# @author Santiago Caicedo
# @date 2026-12-29
# @copyright Apache-2.0
#
# @arg $1 the output of the program
# @exitcode 1 there is no RESULT line
set -eu

if [ ! -f "$1" ]; then
    echo 'The program printed nothing: see the log.'
    exit 0
fi

awk '
    { sub(/\r$/, "") }
    /^RESULT / {
        id = $2; status = $3
        detail = $0
        sub(/^RESULT [^ ]+ [^ ]+ ?/, "", detail)
        gsub(/\\/, "\\\\", detail)
        gsub(/\|/, "\\|", detail)
        gsub(/</, "\\&lt;", detail)
        count[status]++
        rows[++n] = "| " id " | " status " | " substr(detail, 1, 400) " |"
    }
    END {
        if (!n) { print "No RESULT line."; exit 1 }
        printf "pass %d, fail %d, n/a %d\n\n", count["pass"], count["fail"], count["n/a"]
        print "| Question | Result | Detail |\n| --- | --- | --- |"
        for (i = 1; i <= n; i++) print rows[i]
    }
' "$1"
