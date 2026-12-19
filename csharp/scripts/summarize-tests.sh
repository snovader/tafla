#!/usr/bin/env bash
#
# Reports how many tests a run of Tafla.Tests executed, from the CTRF report
# that the xUnit runner writes with -result-ctrf, so that a check that passed
# says what ran: a notice with the counts, and in the job's summary, the counts
# and the tests that were skipped. A test that failed is in the summary with
# its message, where CsCheck names the seed that reproduces it and the value
# that it shrank to, and in an error, of which GitHub shows the first ten. CI
# runs it after the tests that run in a container, on a big-endian host and on
# 32-bit Arm, where the runner's own output is the only record of them. It
# fails if the report is missing or no test ran.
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
    jq -r '.results.tests[] | select(.status == "failed")
        | "#### \(.name)\n\n~~~text\n\(.message // "" | .[:4000])\n~~~\n"' "$report"
} >> "$summary"

# A workflow command's message escapes %, CR and LF
jq -r --arg title "$title" 'limit(10; .results.tests[] | select(.status == "failed"))
    | "\($title): \(.name)\n\(.message // "" | .[:1000])"
    | "::error::" + (gsub("%"; "%25") | gsub("\r"; "%0D") | gsub("\n"; "%0A"))' "$report"

if ((ran == 0)); then
    echo "::error::$title: no test ran"
    exit 1
fi
