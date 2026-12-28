#!/bin/sh
# @file ledger.sh
# @brief Adds up the lines that fuzz/run.sh wrote, and prints a table.
# @details usage: ledger.sh FILE... . A line that is there more than once counts
#          once. The numbers are what the runs measured, and nothing else.
# @author Santiago Caicedo
# @date 2026-12-28
# @since 1.0.0
# @copyright Apache-2.0
set -eu

[ $# -gt 0 ] || {
    echo "usage: ledger.sh FILE..." >&2
    exit 2
}

echo '| Target | Processor hours | Executions | Runs | First | Last | Last failure |'
echo '| --- | ---: | ---: | ---: | --- | --- | --- |'
sort -u "$@" | awk -F '\t' '
    NF != 6 && NF != 7 { print "ledger.sh: not a line of the ledger: " $0 > "/dev/stderr"; exit 1 }
    {
        target = $2
        if (!(target in runs)) first[target] = $1
        last[target] = $1
        seconds[target] += $3
        executions[target] += $4
        runs[target]++
        if ($5 == "failed") failure[target] = $1 " (" substr($6, 1, 8) ")"
    }
    END {
        for (target in runs)
            printf "| `%s` | %.1f | %.0f | %d | %s | %s | %s |\n", target, seconds[target] / 3600,
                executions[target], runs[target], first[target], last[target],
                (target in failure) ? failure[target] : "none"
    }' | sort
