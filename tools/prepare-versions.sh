#!/bin/sh
# Read the validated output of check-all.sh --list-versions and prepare a
# fresh directory for the versions that need a separate build or checkout.
set -eu

if [ "$#" -ne 0 ]; then
    echo "Usage: tools/prepare-versions.sh < versions" >&2
    exit 2
fi
: "${SCTP_VERSIONS_DIR:?Set SCTP_VERSIONS_DIR to the destination directory}"
builder=

checkout_git_revision() {
    git init -q "$1"
    git -C "$1" fetch -q --depth 1 "$2" "$3"
    git -C "$1" checkout -q --detach FETCH_HEAD
}

fetch_cppdcsctp_build_script() {
    rev=$(cat "$(dirname "$0")/sctpoutlier.rev")
    source_dir=$(mktemp -d "${TMPDIR:-/tmp}/sctpoutlier.XXXXXXXX")
    trap 'rm -rf "$source_dir"' EXIT
    trap 'exit 1' HUP INT TERM
    checkout_git_revision "$source_dir" https://github.com/lotodore/sctpoutlier.git "$rev"
    builder="$source_dir/tools/build-cppdcsctp.sh"
}

prepare_library_version() {
    case "$implementation:$version" in
        usrsctp:-|dcsctp:-) return ;;  # System installation or Cargo.lock.
        cppdcsctp:-) version=tested ;;
    esac
    target="$SCTP_VERSIONS_DIR/$implementation/$version"
    if [ -e "$target" ]; then
        echo "Version directory already exists: $target" >&2
        exit 1
    fi

    case "$implementation" in
        cppdcsctp)
            if [ -z "$builder" ]; then fetch_cppdcsctp_build_script; fi
            if [ "$version" = tested ]; then
                sh "$builder" "$target"
            else
                sh "$builder" "$target" "$version"
            fi ;;
        dcsctp)
            ref=$version
            case "$version" in *.*) ref="refs/tags/v$version" ;; esac
            checkout_git_revision "$target" https://github.com/webrtc/dcsctp.git "$ref" ;;
        usrsctp)
            ref=$version
            case "$version" in *.*) ref="refs/tags/$version" ;; esac
            checkout_git_revision "$target/src" https://github.com/sctplab/usrsctp.git "$ref"
            cmake -S "$target/src" -B "$target/build" -DCMAKE_BUILD_TYPE=Release \
                -Dsctp_build_programs=OFF -Dsctp_werror=OFF -DCMAKE_INSTALL_LIBDIR=lib
            cmake --build "$target/build" --parallel
            cmake --install "$target/build" --prefix "$target" ;;
        *)
            echo "Unknown implementation: $implementation" >&2
            exit 1 ;;
    esac
}

# Keep git and build tools from reading subsequent entries in the list.
while read -r implementation version; do
    prepare_library_version </dev/null
done
