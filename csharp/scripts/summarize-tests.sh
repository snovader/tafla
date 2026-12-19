#!/usr/bin/env bash
#
# Reports how many tests a run of Tafla.Tests executed, from the CTRF report
# that the xUnit runner writes with -result-ctrf, so that a check that passed
# says what ran: a notice with the counts, and in the job's summary, the counts
# and the tests that were skipped. CI runs it after the tests that run in a
# container, on a big-endian host and on 32-bit Arm, where the runner's own
# output is the only record of them. It fails if the report is missing or no
# test ran.
#
#   dotnet artifacts/bin/Tafla.Tests/debug/Tafla.Tests.dll -result-ctrf tests.json
#   scripts/summarize-tests.sh "Tests on s390x" tests.json

set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "usage: $0 <title> <report.json>" >&2
    exit 2
fi
title=$1
report=$2
summary=${GITHUB_STEP_SUMMARY:-/dev/stdout}

if [[ ! -s "$report" ]]; then
    echo "::error::$title: the tests wrote no report to $report"
    exit 1
fi

read -r tests passed failed skipped < <(
    jq -r '.results.summary | "\(.tests) \(.passed) \(.failed) \(.skipped + .pending + .other)"' "$report"
)
ran=$((passed + failed))
counts="$ran of $tests tests ran: $passed passed, $failed failed; $skipped skipped"

echo "::notice::$title: $counts"
{
    echo "### $title"
    echo
    echo "$counts."
    if ((skipped > 0)); then
        echo
        jq -r '.results.tests[] | select(.status != "passed" and .status != "failed")
            | "- \(.name)\(if .message then ": \(.message)" else "" end)"' "$report"
    fi
    echo
} >> "$summary"

if ((ran == 0)); then
    echo "::error::$title: no test ran"
    exit 1
fi
