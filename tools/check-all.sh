#!/bin/sh
# Check the generated code and run the regression tests.
set -eu
unset CDPATH

print_usage() {
    cat <<'HELP'
Usage: tools/check-all.sh [--code-only | --list-versions | --repeat N] [project ...]

Check the specifications, generated code and repetition counts. By default,
also build and run the existing code in a temporary copy, even if it is out
of date. A code mismatch still makes the overall check fail.

Without project directories, check the repository containing this script.
Only visible *.ospec.txt files directly in testspecs/ are included.
Each test runs once per version, or RACE_RUNS times for "flags race"
(default 100). Use --repeat N to run every test N times per version.
Counts range from 1 to 100000.

--list-versions checks the code and lists the libraries to prepare, one
implementation and version per line. A dash selects the default version.

Requires cargo outlier. The full run also needs Rust, C and C++20 compilers,
usrsctp, cppdcsctp builds and free local ports 9898 to 9900. A test may
expect the local test process to crash.

SCTP_VERSIONS_DIR defaults to the parent of this repository. Set USRSCTP_PREFIX
to select the default usrsctp installation or CPPDCSCTP_DIR to override the
directory of WebRTC builds. See README.md for the directory layout.
HELP
}

# Keep a single set of visible inputs for the code check and all test series.
prepare_project() (
    local project="$1" destination="$2" spec
    cd "$project"

    set --
    for spec in testspecs/*.ospec.txt; do
        if [ -f "$spec" ]; then
            set -- "$@" "$spec"
        fi
    done
    if [ "$#" -eq 0 ]; then
        echo "No visible specifications found in $project/testspecs/" >&2
        exit 2
    fi

    mkdir -p "$destination/testspecs" "$destination/generated"
    cp "$@" "$destination/testspecs/"

    # Read-only checks can use the original code. Builds need their own copy.
    if [ "$mode" != run ]; then
        ln -s "$PWD/generated/testcode" "$destination/generated/testcode"
    elif [ -d generated/testcode ]; then
        cp -R generated/testcode "$destination/generated/"
    fi
)

# 'check --all' stops at the first mismatch. Generate a reference copy to
# list every file that differs, excluding build artifacts.
show_generated_code_differences() {
    local project="$1" destination="$2"
    local reference_dir="$destination/reference"

    mkdir -p "$reference_dir"
    ln -s "$destination/testspecs" "$reference_dir/testspecs"
    if (cd "$reference_dir" && cargo outlier generate --all >/dev/null); then
        diff -qr -x target -x diagtool -x testobject \
            "$project/generated/testcode" "$reference_dir/generated/testcode" || true
        echo "Regenerate the test code with cargo outlier generate --all." >&2
    fi
}

plan_test_series() (
    local destination="$1"
    local test_name implementation expectation runs version encoded_path
    cd "$destination"
    awk -v override="$repeat" -f "$tools_dir/testseries.awk" testspecs/*.ospec.txt > plan

    # A matching Cargo dependency needs no separate dcsctp checkout.
    while read -r test_name implementation expectation runs version encoded_path; do
        if [ "$implementation" = dcsctp ] &&
           grep -Fqx "dcsctp = \"=$version\"" "generated/testcode/dcsctp/$test_name/Cargo.toml"; then
            version=-
        fi
        printf '%s %s %s %s %s %s\n' \
            "$test_name" "$implementation" "$expectation" "$runs" "$version" "$encoded_path"
    done < plan > series
)

# Resolve configuration paths before switching to a temporary directory.
absolute_path() {
    local path="$1"
    case "$path" in
        ''|/*) printf '%s\n' "$path" ;;
        *) printf '%s/%s\n' "$PWD" "$path" ;;
    esac
}

# An empty path selects the system installation or Cargo.lock.
library_directory() {
    local implementation="$1" version="$2"
    local base="$versions_dir/$implementation" directory short

    case "$implementation:$version" in
        usrsctp:-) printf '%s\n' "$usrsctp_prefix"; return ;;
        dcsctp:-) return 0 ;;
        cppdcsctp:*)
            base=$cppdcsctp_dir
            if [ "$version" = - ]; then version=tested; fi
            ;;
    esac

    directory="$base/$version"

    # Existing local builds use the first seven digits of a commit.
    if [ "${#version}" -eq 40 ] && [ ! -d "$directory" ]; then
        short="$base/$(printf '%.7s' "$version")"
        if [ -d "$short" ]; then directory=$short; fi
    fi
    printf '%s\n' "$directory"
}

run_test_series() {
    local test_name="$1" implementation="$2" expectation="$3"
    local runs="$4" version="$5" spec="$6" directory

    printf '\n%s  (expected %s, runs=%s)\n' "$test_name" "$expectation" "$runs"
    directory=$(library_directory "$implementation" "$version") || return 1
    set --
    if [ -n "$directory" ]; then
        set -- "--$implementation" "$directory"
        printf '  Build options: %s\n' "$*"
    fi

    if cargo outlier build "$spec" "$@" >"$series_log" 2>&1 &&
       cargo outlier run "$spec" --expect "$expectation" --repeat "$runs" >>"$series_log" 2>&1
    then
        tail -n 1 "$series_log"
    else
        cat "$series_log" >&2
        return 1
    fi
}

mode=run
repeat=
case ${1-} in
    -h|--help) print_usage; exit 0 ;;
    --code-only) mode=check; shift ;;
    --list-versions) mode=versions; shift ;;
    --repeat)
        case ${2-} in ''|*[!0-9]*) print_usage >&2; exit 2 ;; esac
        repeat=$2
        shift 2 ;;
esac

tools_dir=$(cd -P "$(dirname "$0")" && pwd)
if [ "$#" -eq 0 ]; then
    set -- "$(dirname "$tools_dir")"
fi
work_dir=$(mktemp -d "${TMPDIR:-/tmp}/sctpoutlier-check.XXXXXXXX")
trap 'rm -rf "$work_dir"' EXIT
trap 'exit 1' HUP INT TERM
work_dir=$(cd "$work_dir" && pwd -P)
start_dir=$PWD

# Keep stdout machine-readable when listing the required libraries.
if [ "$mode" = versions ]; then
    exec 3>&1 1>&2
fi

# Check all projects before building anything.
code_status=0
index=0
for project do
    case "$project" in -*) print_usage >&2; exit 2 ;; esac
    index=$((index + 1))
    destination="$work_dir/$index"
    printf '\nChecking generated code in %s\n' "$project"
    prepare_project "$project" "$destination"
    if ! (cd "$destination" && cargo outlier check --all); then
        code_status=1
        show_generated_code_differences "$project" "$destination"
    fi
    plan_test_series "$destination"
done

case "$mode" in
    check) exit "$code_status" ;;
    versions)
        if [ "$code_status" -eq 0 ]; then
            awk '{print $2, $5}' "$work_dir"/*/series | LC_ALL=C sort -u >&3
        fi
        exit "$code_status" ;;
esac

versions_dir=$(absolute_path "${SCTP_VERSIONS_DIR:-$tools_dir/../..}")
cppdcsctp_dir=$(absolute_path "${CPPDCSCTP_DIR:-$versions_dir/cppdcsctp}")
usrsctp_prefix=$(absolute_path "${USRSCTP_PREFIX:-}")

# Some tests expect a crash. Keep core dumps out of the test directories.
ulimit -c 0
series_log="$work_dir/series.log"
failed_series=0

# All tests share the same local ports, so run one series at a time.
index=0
for project do
    index=$((index + 1))
    destination="$work_dir/$index"
    printf '\nRunning tests in %s\n' "$project"

    cd "$destination"
    while read -r test_name implementation expectation runs version encoded_path; do
        spec=$(printf '%b' "$encoded_path")
        if ! run_test_series "$test_name" "$implementation" "$expectation" \
                "$runs" "$version" "$spec" </dev/null; then
            failed_series=$((failed_series + 1))
        fi
    done < series
    cd "$start_dir"
done

if [ "$code_status" -eq 0 ] && [ "$failed_series" -eq 0 ]; then
    echo "All code checks and test series passed."
    exit 0
fi

if [ "$code_status" -ne 0 ]; then
    echo "The generated code or specification check failed." >&2
fi
if [ "$failed_series" -gt 0 ]; then
    echo "Failed test series: $failed_series" >&2
fi
exit 1
