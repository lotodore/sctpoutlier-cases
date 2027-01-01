#!/bin/sh
# Prepare the library versions listed by check-all.sh --list-versions.
set -eu
unset CDPATH

checkout_git_revision() {
    local target="$1" repository="$2" revision="$3"
    git init -q "$target"
    git -C "$target" fetch -q --depth 1 "$repository" "$revision"
    git -C "$target" checkout -q --detach FETCH_HEAD
}

prepare_cppdcsctp() {
    local target="$1" version="$2" revision
    local builder="$source_dir/tools/build-cppdcsctp.sh"

    # Fetch the pinned build script once for all WebRTC versions.
    if [ ! -f "$builder" ]; then
        revision=$(cat "$tools_dir/sctpoutlier.rev")
        checkout_git_revision "$source_dir" https://github.com/lotodore/sctpoutlier.git "$revision"
    fi

    if [ "$version" = tested ]; then
        sh "$builder" "$target"
    else
        sh "$builder" "$target" "$version"
    fi
}

prepare_dcsctp() {
    local target="$1" revision="$2"
    case "$revision" in
        *.*) revision="refs/tags/v$revision" ;;
    esac
    checkout_git_revision "$target" https://github.com/webrtc/dcsctp.git "$revision"
}

prepare_usrsctp() {
    local target="$1" revision="$2"
    case "$revision" in
        *.*) revision="refs/tags/$revision" ;;
    esac
    checkout_git_revision "$target/src" https://github.com/sctplab/usrsctp.git "$revision"
    cmake -S "$target/src" -B "$target/build" -DCMAKE_BUILD_TYPE=Release \
        -Dsctp_build_programs=OFF -Dsctp_werror=OFF -DCMAKE_INSTALL_LIBDIR=lib
    cmake --build "$target/build" --parallel
    cmake --install "$target/build" --prefix "$target"
}

prepare_library_version() {
    local implementation="$1" version="$2" target

    case "$implementation:$version" in
        usrsctp:-|dcsctp:-) return 0 ;;  # System installation or Cargo.lock.
        cppdcsctp:-) version=tested ;;
    esac

    target="$SCTP_VERSIONS_DIR/$implementation/$version"
    if [ -e "$target" ]; then
        echo "Version directory already exists: $target" >&2
        return 1
    fi

    case "$implementation" in
        cppdcsctp) prepare_cppdcsctp "$target" "$version" ;;
        dcsctp)    prepare_dcsctp "$target" "$version" ;;
        usrsctp)   prepare_usrsctp "$target" "$version" ;;
        *)
            echo "Unknown implementation: $implementation" >&2
            return 1
            ;;
    esac
}

if [ "$#" -ne 0 ]; then
    echo "Usage: tools/prepare-versions.sh < versions" >&2
    exit 2
fi
: "${SCTP_VERSIONS_DIR:?Set SCTP_VERSIONS_DIR to the destination directory}"

tools_dir=$(cd -P "$(dirname "$0")" && pwd)
source_dir=$(mktemp -d "${TMPDIR:-/tmp}/sctpoutlier.XXXXXXXX")
trap 'rm -rf "$source_dir"' EXIT
trap 'exit 1' HUP INT TERM

# Keep git and build tools from reading subsequent entries in the list.
while read -r implementation version; do
    prepare_library_version "$implementation" "$version" </dev/null
done
