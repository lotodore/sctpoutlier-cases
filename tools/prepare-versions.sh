#!/bin/sh
# Read the validated output of check-all.sh --list-versions and prepare a
# fresh directory for the versions that need a separate build or checkout.
set -eu

: "${SCTP_VERSIONS_DIR:?Set SCTP_VERSIONS_DIR to the destination directory}"
builder=${1:?Pass the path to build-cppdcsctp.sh}

checkout() {
    git init -q "$1"
    git -C "$1" fetch -q --depth 1 "$2" "$3"
    git -C "$1" checkout -q --detach FETCH_HEAD
}

prepare_version() {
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
            if [ "$version" = tested ]; then
                sh "$builder" "$target"
            else
                sh "$builder" "$target" "$version"
            fi ;;
        dcsctp)
            ref=$version
            case "$version" in *.*) ref="refs/tags/v$version" ;; esac
            checkout "$target" https://github.com/webrtc/dcsctp.git "$ref" ;;
        usrsctp)
            ref=$version
            case "$version" in *.*) ref="refs/tags/$version" ;; esac
            checkout "$target/src" https://github.com/sctplab/usrsctp.git "$ref"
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
    prepare_version </dev/null
done
