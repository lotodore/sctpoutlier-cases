# Usage: awk -f tools/testseries.awk testspecs/*.ospec.txt
# cargo outlier check validates the headers. Each output row describes one
# series: test, implementation, expectation, runs, version (- for default), path.
# Keep the path last so the shell can read it even if it contains spaces.
function count(value, option) {
    if (value !~ /^[0-9]+$/ || value + 0 < 1 || value + 0 > 100000) {
        print option " must be an integer from 1 to 100000" > "/dev/stderr"
        exit 2
    }
    return value + 0
}

BEGIN {
    race_runs = ENVIRON["RACE_RUNS"]
    race_runs = race_runs == "" ? 100 : count(race_runs, "RACE_RUNS")
    if (override != "")
        override = count(override, "--repeat")
}

FNR == 1 {
    name = fixed = ""
    affected = "-"
    runs = 1
}
$1 == "test"     { name = $2 }
$1 == "affected" { affected = $2 }
$1 == "fixed"    { fixed = $2 }
$1 == "flags" {
    for (i = 2; i <= NF; i++)
        if ($i == "race")
            runs = race_runs
}
$1 == "testobj" {
    if (override)
        runs = override
    # Keep one row per series. The shell decodes these escapes with printf %b.
    path = FILENAME
    gsub(/\\/, "\\0134", path)
    gsub(/\n/, "\\n", path)
    print name, $2, "reproduced", runs, affected, path
    if (fixed != "")
        print name, $2, "fixed", runs, fixed, path
    nextfile
}
