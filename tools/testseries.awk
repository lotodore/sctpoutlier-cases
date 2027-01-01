# Usage: awk -f tools/testseries.awk testspecs/*.ospec.txt
# cargo outlier check validates the headers. Emit one row per test series.
# Fields: test, implementation, expectation, runs, version (- for default), path.

function checked_count(value, option) {
    if (value !~ /^[0-9]+$/ || value + 0 < 1 || value + 0 > 100000) {
        print option " must be an integer from 1 to 100000" > "/dev/stderr"
        exit 2
    }
    return value + 0
}

# The last field may contain spaces. Escape backslashes and newlines to keep
# each row on one line. The shell reads it with read -r and decodes it with printf %b.
function encode_path(path) {
    gsub(/\\/, "\\0134", path)
    gsub(/\n/, "\\n", path)
    return path
}

BEGIN {
    race_runs = ENVIRON["RACE_RUNS"]
    race_runs = race_runs == "" ? 100 : checked_count(race_runs, "RACE_RUNS")
    if (override != "")
        override = checked_count(override, "--repeat")
}

FNR == 1 {
    test_name = ""
    affected = "-"
    fixed = ""
    runs = 1
}

$1 == "test"     { test_name = $2 }
$1 == "affected" { affected = $2 }
$1 == "fixed"    { fixed = $2 }
$1 == "flags" {
    for (i = 2; i <= NF; i++) {
        if ($i == "race")
            runs = race_runs
    }
}

# testobj ends the header. The same run count applies to both versions.
$1 == "testobj" {
    implementation = $2
    path = encode_path(FILENAME)
    if (override != "")
        runs = override

    print test_name, implementation, "reproduced", runs, affected, path
    if (fixed != "")
        print test_name, implementation, "fixed", runs, fixed, path
    nextfile
}
