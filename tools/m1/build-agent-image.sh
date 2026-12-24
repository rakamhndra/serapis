#!/usr/bin/env bash
# Build an agent-injected `system_a` image, plus a re-signed `vbmeta_system`, on a Linux host.
#
# This is the Linux half of the Track A procedure. It deliberately stops before the GPT disk:
# that step needs no Linux tooling and is done on the Windows host by
# `tools/m1/assemble_agent_disk.py`, which keeps a 12 GiB artifact off the Codespace.
#
# Requirements (root): `mkfs.erofs` (erofs-utils >= 1.7), `avbtool`, `python3`, loop mounts.
# Nothing here downloads an image; point `--vendor` at an extracted AOSP image set.
#
# Usage:
#   sudo tools/m1/build-agent-image.sh \
#       --vendor /path/to/cf-img \
#       --apk serapis-agent-platform.apk \
#       --key external/avb/test/data/testkey_rsa4096.pem \
#       --out /path/to/artifacts \
#       --salt 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
#       --rollback 1780617600 \
#       --source-origin local-user-supplied
#
# Optional:
#   --work DIR          parent for the scratch tree (default $TMPDIR); needs several times the
#                       size of super.img, so point it at the roomiest volume
#   --keep-work         keep the scratch tree for inspection instead of deleting it
#   --overlay-apk APK   static framework RRO APK installed at
#                       /product/overlay/SerapisDesktopMode/SerapisDesktopMode.apk
#   --profile FILE      opt-in desktop profile JSON applied to the extracted trees before mkfs
#   --compression VALUE mkfs.erofs compression: lz4, lz4hc,9 (default), or lz4hc,12
#   --file-contexts F   SELinux plat_file_contexts; defaults to the one inside the extracted
#                       system_a and is copied into --out so its hash stays verifiable
#   --aosp-tag TAG      published AOSP tag; required with --source-origin self-built-aosp
#   --build-recipe REF  published build recipe commit; required with self-built-aosp
#   --aosp-target TGT   AOSP build target; recorded for aosp-ci-mirror
#   --upstream-url URL  upstream AOSP CI artifact URL; recorded for aosp-ci-mirror
#   --kernel-source URL published GPL-2.0 kernel source URL; recorded for aosp-ci-mirror
#   --build-id ID       AOSP CI build id; required with --source-origin aosp-ci-mirror
#   --ci-branch NAME    source branch of the cf-img set, recorded in artifacts.json
#   --kernel-version V  guest kernel banner, recorded in artifacts.json
#
# --source-origin is mandatory: self-built-aosp, local-user-supplied, aosp-ci-development-only,
# or aosp-ci-mirror. aosp-ci-mirror requires --build-id and is distribution_eligible only when
# --aosp-target, --upstream-url, and --kernel-source are complete and HTTPS-valid.
# The optional build-id, branch and kernel fields are recorded when supplied; --source-origin
# cannot be inferred from a local image set.
#
# The script always repacks product_a into product_new.img from the extracted tree and its
# product_file_contexts; --overlay-apk installs the RRO APK into that tree before the repack.
#
# The script leaves `system_new.img`, `vbmeta_system.img` and `artifacts.json` in --out.
# See tools/m1/README.md for the full procedure and the Windows checklist.
set -euo pipefail

# Every mode in the copied tree is part of the artifact, so the host umask must not decide it.
# A build host whose umask cleared the "other" bits produced a 0754 directory here, and
# system_server (uid 1000) could not traverse it to install the agent APK.
export LC_ALL=C
export TZ=UTC
umask 022

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
LP_TOOL="$REPO_ROOT/tools/m1/lp_tool.py"

VENDOR=""
APK=""
OVERLAY_APK=""
PROFILE=""
KEY=""
OUT=""
SALT=""
SELINUX_CONTEXTS=""
WORK=""
KEEP_WORK=0
# Provenance of the guest image set. Required; the manifest computes distribution_eligible
# only for self-built-aosp with a published AOSP tag and build recipe, or aosp-ci-mirror with
# complete HTTPS provenance fields.
SOURCE_ORIGIN=""
AOSP_TAG=""
BUILD_RECIPE=""
AOSP_TARGET=""
UPSTREAM_URL=""
KERNEL_SOURCE=""
BUILD_ID=""
CI_BRANCH=""
KERNEL_VERSION=""
# Reproducible-build constants. The same values must appear in artifacts.json.
FIXED_MTIME=0
FIXED_UUID="00000000-0000-0000-0000-000000000000"
# mkfs.erofs needs a label or the guest cannot find the partition by name.
VOLUME_LABEL="system"
BLOCK_SIZE=4096
COMPRESSION="lz4hc,9"
# Rollback index has no deterministic default; the caller must pass the value the stock
# image already carries, obtained with `avbtool info_image`.
ROLLBACK=""

die() { printf 'error: %s\n' "$*" >&2; exit 1; }
info() { printf '%s\n' "$*"; }

# Print only the comment header (lines starting with `#`, stopping at the first non-comment).
usage() {
    awk 'NR > 1 { if ($0 !~ /^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"
    # `--help` is not an error; only the unknown-argument path exits non-zero.
    exit 0
}

needs_value() {
    # Called as `needs_value "$@"`, so $1 is the flag and $2 the value.
    [ $# -ge 2 ] || die "$1 needs a value"
}

https_url() {
    case "$1" in
        [hH][tT][tT][pP][sS]://[!/?#]*)
            case "$1" in
                *[[:space:]]*) return 1 ;;
                *) return 0 ;;
            esac
            ;;
        *) return 1 ;;
    esac
}

while [ $# -gt 0 ]; do
    case "$1" in
        --vendor) needs_value "$@"; VENDOR="$2"; shift 2 ;;
        --apk) needs_value "$@"; APK="$2"; shift 2 ;;
        --overlay-apk) needs_value "$@"; OVERLAY_APK="$2"; shift 2 ;;
        --profile) needs_value "$@"; PROFILE="$2"; shift 2 ;;
        --key) needs_value "$@"; KEY="$2"; shift 2 ;;
        --out) needs_value "$@"; OUT="$2"; shift 2 ;;
        --salt) needs_value "$@"; SALT="$2"; shift 2 ;;
        --rollback) needs_value "$@"; ROLLBACK="$2"; shift 2 ;;
        --file-contexts) needs_value "$@"; SELINUX_CONTEXTS="$2"; shift 2 ;;
        --work) needs_value "$@"; WORK="$2"; shift 2 ;;
        --compression) needs_value "$@"; COMPRESSION="$2"; shift 2 ;;
        --source-origin) needs_value "$@"; SOURCE_ORIGIN="$2"; shift 2 ;;
        --aosp-tag) needs_value "$@"; AOSP_TAG="$2"; shift 2 ;;
        --build-recipe) needs_value "$@"; BUILD_RECIPE="$2"; shift 2 ;;
        --aosp-target) needs_value "$@"; AOSP_TARGET="$2"; shift 2 ;;
        --upstream-url) needs_value "$@"; UPSTREAM_URL="$2"; shift 2 ;;
        --kernel-source) needs_value "$@"; KERNEL_SOURCE="$2"; shift 2 ;;
        --build-id) needs_value "$@"; BUILD_ID="$2"; shift 2 ;;
        --ci-branch) needs_value "$@"; CI_BRANCH="$2"; shift 2 ;;
        --kernel-version) needs_value "$@"; KERNEL_VERSION="$2"; shift 2 ;;
        --keep-work) KEEP_WORK=1; shift ;;
        -h|--help) usage ;;
        *) die "unknown argument: $1" ;;
    esac
done

# `--help` was already handled in the option loop, so reaching here means a real run.
[ -n "$VENDOR" ] || die "--vendor is required"
[ -n "$APK" ] || die "--apk is required (the platform-signed agent APK)"
[ -n "$KEY" ] || die "--key is required (the AOSP test AVB key)"
[ -n "$OUT" ] || die "--out is required"
[ -n "$SALT" ] || die "--salt is required; a random salt makes the image non-reproducible"
[ -n "$ROLLBACK" ] || die "--rollback is required (see 'avbtool info_image')"
[ -n "$SOURCE_ORIGIN" ] || die "--source-origin is required (self-built-aosp, local-user-supplied, aosp-ci-development-only, or aosp-ci-mirror)"
case "$SOURCE_ORIGIN" in
    self-built-aosp)
        [ -n "$AOSP_TAG" ] || die "--source-origin self-built-aosp requires --aosp-tag"
        [ -n "$BUILD_RECIPE" ] || die "--source-origin self-built-aosp requires --build-recipe"
        ;;
    aosp-ci-mirror)
        [ -n "$BUILD_ID" ] || die "--source-origin aosp-ci-mirror requires --build-id"
        case "$BUILD_ID" in
            *[!0-9]*) die "--build-id must be numeric for --source-origin aosp-ci-mirror" ;;
        esac
        MIRROR_PROVENANCE_OK=1
        case "$AOSP_TARGET" in
            *[![:space:]]*) : ;;
            *) MIRROR_PROVENANCE_OK=0 ;;
        esac
        https_url "$UPSTREAM_URL" || MIRROR_PROVENANCE_OK=0
        https_url "$KERNEL_SOURCE" || MIRROR_PROVENANCE_OK=0
        if [ "$MIRROR_PROVENANCE_OK" -eq 0 ]; then
            printf 'warning: aosp-ci-mirror provenance is incomplete or not HTTPS; distribution_eligible will be false\n' >&2
        fi
        ;;
    local-user-supplied|aosp-ci-development-only) : ;;
    *) die "--source-origin must be self-built-aosp, local-user-supplied, aosp-ci-development-only, or aosp-ci-mirror" ;;
esac
case "$COMPRESSION" in
    lz4|lz4hc,9|lz4hc,12) : ;;
    *) die "--compression must be lz4, lz4hc,9, or lz4hc,12" ;;
esac
if [ -n "$PROFILE" ]; then
    [ -f "$PROFILE" ] || die "no profile at $PROFILE"
fi

[ "$(id -u)" -eq 0 ] || die "run as root: mkfs.erofs keeps file owners only then"
command -v mkfs.erofs >/dev/null || die "mkfs.erofs not found (install erofs-utils)"
command -v avbtool >/dev/null || die "avbtool not found"
command -v python3 >/dev/null || die "python3 not found"
[ -f "$VENDOR/super.img" ] || die "no super.img in $VENDOR"
[ -f "$APK" ] || die "no APK at $APK"
if [ -n "$OVERLAY_APK" ]; then
    [ -f "$OVERLAY_APK" ] || die "no overlay APK at $OVERLAY_APK"
fi
[ -f "$KEY" ] || die "no AVB key at $KEY"

# The script's own helpers: a partial checkout should fail here, not on an arbitrary later step.
for helper in "$LP_TOOL" "$REPO_ROOT/tools/m1/expand_super.py" \
              "$REPO_ROOT/tools/m1/write_manifest.py" "$REPO_ROOT/tools/m1/image_profile.py" \
              "$REPO_ROOT/tools/m1/serapis-hvc.rc" \
              "$REPO_ROOT/tools/m1/privapp-permissions-serapis.xml"; do
    [ -f "$helper" ] || die "missing helper: $helper"
done
if [ -n "$PROFILE" ]; then
    python3 "$REPO_ROOT/tools/m1/image_profile.py" validate --profile "$PROFILE" >/dev/null ||
        die "profile $PROFILE is invalid (run image_profile.py validate for details)"
fi

# `-T 0 --all-time -U clear` are the reproducibility contract; an older erofs-utils accepts the
# command line but does not honour it, so probe the flags before the expensive extraction.
MKFS_HELP="$(mkfs.erofs --help 2>&1 || true)"
case "$MKFS_HELP" in
    *--all-time*) : ;;
    *) die "mkfs.erofs has no --all-time; erofs-utils >= 1.7 is required for a reproducible image" ;;
esac
case "$MKFS_HELP" in
    *"-U"*) : ;;
    *) die "mkfs.erofs has no -U; erofs-utils >= 1.7 is required for a reproducible image" ;;
esac

# salt is hex; avbtool rejects anything else, so fail here with a clear message.
case "$SALT" in
    *[!0-9a-fA-F]*) die "--salt must be hexadecimal" ;;
esac
[ $(( ${#SALT} % 2 )) -eq 0 ] || die "--salt must have an even number of hex digits"
# With --hash_algorithm sha256 the descriptor carries 32 bytes of salt, which is the 64 hex
# characters the stock image and this repository's instructions use. Catching a short value here
# beats discovering it at step 6, after the extraction and the erofs build.
[ "${#SALT}" -eq 64 ] ||
    die "--salt must be 64 hex characters (32 bytes) for sha256; got ${#SALT}"

# The rollback index is a plain integer in both avbtool calls; validating it here beats a
# failure at the very last step of a multi-minute build.
case "$ROLLBACK" in
    ''|*[!0-9]*) die "--rollback must be a decimal integer (see 'avbtool info_image')" ;;
esac

# The AVB key size picks the algorithm, so a 2048-bit key must not wait until the last step.
# `openssl` is a probe only: an environment without it is a warning, not a blocked build.
if command -v openssl >/dev/null; then
    # A private PEM prints `Private-Key: (4096 bit, 2 primes)`, not `Public-Key:`, so the pattern
    # must accept both spellings. `</dev/null` stops a passphrase-protected key from prompting on
    # the terminal and hanging the build, and `|| true` keeps a failed pipeline from aborting
    # under `set -e`; the empty result is then "unknown, carry on".
    KEY_BITS="$(openssl rsa -in "$KEY" -noout -text </dev/null 2>/dev/null |
        sed -n 's/.*-Key: (\([0-9]*\) bit.*/\1/p' | head -n 1 || true)"
    case "$KEY_BITS" in
        4096) : ;;
        2048) die "$KEY is a 2048-bit key; this script signs with SHA256_RSA4096 (use an rsa4096 key)" ;;
        "") : ;;
        *) die "$KEY is $KEY_BITS bits; this script only supports 4096-bit AVB keys" ;;
    esac
else
    printf 'warning: openssl not found; cannot check that %s is a 4096-bit key\n' "$KEY" >&2
fi

[ -f "$VENDOR/vbmeta_system.img" ] ||
    die "no vbmeta_system.img in $VENDOR; it is needed to read the stock descriptors"

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
# Never clean up a directory the caller owns: every run gets its own child directory, so a
# mistyped `--work` cannot take unrelated files with it.
WORK_ROOT="${WORK:-${TMPDIR:-/tmp}}"
mkdir -p "$WORK_ROOT"
WORK_ROOT="$(cd "$WORK_ROOT" && pwd)"

# The vendor image set cannot be regenerated, so writing the outputs into it would destroy the
# only copy (and the later rollback probe would then read the freshly signed image). The Windows
# half refuses the same thing with `refuse_in_place`.
VENDOR_ABS="$(cd "$VENDOR" && pwd)"
for label in "$OUT" "$WORK_ROOT"; do
    case "$label/" in
        "$VENDOR_ABS"/*)
            die "refusing to write inside the vendor image set ($VENDOR_ABS); pick another path" ;;
    esac
done

# Size each volume for what it actually has to hold. `super.img` is sparse (1.8 GiB in the pinned
# set) but `expand_super.py` writes the raw image (~4.8x that), and the scratch volume also holds
# system_a/ext/product_a plus the cp -a tree. Reading the declared raw size from the sparse header
# is exact; falling back to a multiplier keeps a non-sparse input working.
# `tr` flattens the newlines `od` inserts every 16 bytes, so `read -a` sees all 28 numbers.
SPARSE_HEADER="$(od -An -tu1 -N28 "$VENDOR/super.img" 2>/dev/null | tr -s ' \n' ' ')"
RAW_BYTES=0
if [ -n "$SPARSE_HEADER" ]; then
    read -r -a HDR <<<"$SPARSE_HEADER"
    # Only trust the header when it is actually sparse. `expand_super.py` accepts a raw image by
    # copying it, so a raw `super.img` would otherwise have its LP geometry parsed as blk_sz and
    # total_blks, and the free-space check would fail with an astronomical bogus number.
    # 0xED26FF3A little-endian is bytes 58 255 38 237.
    if [ "${#HDR[@]}" -eq 28 ] &&
       [ "${HDR[0]}" -eq 58 ] && [ "${HDR[1]}" -eq 255 ] &&
       [ "${HDR[2]}" -eq 38 ] && [ "${HDR[3]}" -eq 237 ]; then
        # blk_sz is the u32 at offset 12, total_blks the u32 at offset 16 (little endian).
        RAW_BYTES=$(( (HDR[12] | HDR[13] << 8 | HDR[14] << 16 | HDR[15] << 24) *
                      (HDR[16] | HDR[17] << 8 | HDR[18] << 16 | HDR[19] << 24) ))
    fi
fi
[ "${RAW_BYTES:-0}" -gt 0 ] || RAW_BYTES=$(( $(stat -c %s "$VENDOR/super.img") * 5 ))
# Scratch: the raw image, the extracted partitions, and the copied tree, plus headroom.
SCRATCH_KB=$(( RAW_BYTES * 3 / 2 / 1024 ))
# Output: the new system image plus the 64 KiB vbmeta slot, with headroom.
OUTPUT_KB=$(( RAW_BYTES / 1024 + 65536 ))
for pair in "scratch:$WORK_ROOT:$SCRATCH_KB" "output:$OUT:$OUTPUT_KB"; do
    IFS=: read -r kind volume need <<<"$pair"
    AVAIL_KB="$(df -Pk "$volume" | awk 'NR == 2 {print $4}')"
    [ "${AVAIL_KB:-0}" -ge "$need" ] ||
        die "$volume ($kind) has ${AVAIL_KB:-0} KiB free; this run needs about $need KiB"
done
WORK="$(mktemp -d "$WORK_ROOT/serapis-agent.XXXXXX")"
cleanup() {
    for mnt in "$WORK/orig" "$WORK/product_orig"; do
        if mountpoint -q "$mnt" 2>/dev/null; then
            # Deleting a tree under a live loop mount walks the mounted filesystem and leaves the
            # loop device attached, so an unmount failure stops the removal instead.
            if ! umount "$mnt"; then
                printf 'warning: could not unmount %s; keeping the work dir\n' "$mnt" >&2
                printf '         resolve it, then remove %s by hand\n' "$WORK" >&2
                return
            fi
        fi
    done
    if [ "$KEEP_WORK" -eq 1 ]; then
        info "work dir kept: $WORK"
    else
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT
mkdir -p "$WORK/orig"

info "== 1/6 expand super.img to raw"
python3 "$REPO_ROOT/tools/m1/expand_super.py" "$VENDOR/super.img" "$WORK/super.raw"

info "== 2/6 locate the partitions the build needs"
python3 "$LP_TOOL" "$WORK/super.raw" --list > "$WORK/lp-list.txt"
SYSTEM_LINE="$(grep -E '^system_a[[:space:]]' "$WORK/lp-list.txt" || true)"
[ -n "$SYSTEM_LINE" ] || die "system_a not found in the LP metadata"
info "   $SYSTEM_LINE"
PARTITION_SIZE="$(awk '{print $2}' <<<"$SYSTEM_LINE")"
SECTOR="$(sed -n 's/.*first=(type=[0-9]*, sector=\([0-9]*\).*/\1/p' <<<"$SYSTEM_LINE")"
[ -n "$PARTITION_SIZE" ] && [ -n "$SECTOR" ] || die "cannot parse system_a geometry"
# The erofs image replaces the whole partition, so it must be one linear extent. Reject anything
# else here, in seconds, instead of after a multi-GiB build that the Windows half cannot assemble.
case "$SYSTEM_LINE" in
    *"extents=1 "*"type=0,"*) : ;;
    *) die "system_a is not a single linear extent: $SYSTEM_LINE" ;;
esac

PRODUCT_LINE="$(grep -E '^product_a[[:space:]]' "$WORK/lp-list.txt" || true)"
[ -n "$PRODUCT_LINE" ] || die "product_a not found in the LP metadata"
info "   $PRODUCT_LINE"
PRODUCT_SIZE="$(awk '{print $2}' <<<"$PRODUCT_LINE")"
PRODUCT_SECTOR="$(sed -n 's/.*first=(type=[0-9]*, sector=\([0-9]*\).*/\1/p' <<<"$PRODUCT_LINE")"
[ -n "$PRODUCT_SIZE" ] && [ -n "$PRODUCT_SECTOR" ] || die "cannot parse product_a geometry"
# The repacked product image replaces the whole partition, so product_a must be one linear extent.
case "$PRODUCT_LINE" in
    *"extents=1 "*"type=0,"*) : ;;
    *) die "product_a is not a single linear extent: $PRODUCT_LINE" ;;
esac

# `system_ext_a` is only read in step 6 for its AVB descriptor. Checking the list here turns a
# missing partition into a seconds-long failure instead of a wasted build.
grep -Eq '^system_ext_a[[:space:]]' "$WORK/lp-list.txt" ||
    die "system_ext_a not found in the LP metadata; this image set cannot be used"

info "== 3/6 extract system_a and product_a and copy the trees"
python3 "$LP_TOOL" "$WORK/super.raw" --extract system_a --out "$WORK/system_a.img"
mkdir -p "$WORK/orig" "$WORK/system_root"
mount -o loop,ro "$WORK/system_a.img" "$WORK/orig"
cp -a "$WORK/orig/." "$WORK/system_root/"
umount "$WORK/orig"
python3 "$LP_TOOL" "$WORK/super.raw" --extract product_a --out "$WORK/product_a.img"
mkdir -p "$WORK/product_orig" "$WORK/product_root"
mount -o loop,ro "$WORK/product_a.img" "$WORK/product_orig"
cp -a "$WORK/product_orig/." "$WORK/product_root/"
umount "$WORK/product_orig"

info "== 4/6 inject the agent and its device rule"
# Create the target directories explicitly. `install -D` derives a new directory's mode from the
# ambient umask, so relying on it lets the build host decide whether the guest can traverse the
# directory; a host umask that cleared the "other" bits produced 0754 and system_server could not
# read the APK, which silently stopped the agent from ever starting. See
# docs/evidence/2026-12-10-agent-image-build.md.
install -d -m 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
install -d -m 0755 "$WORK/system_root/system/etc/init"
# `install -d` only applies the mode to a directory it creates; an existing one keeps whatever it
# already had. Pin both modes so a preseeded or reused tree cannot reintroduce the 0754.
chmod 0755 "$WORK/system_root/system/priv-app/SerapisAgent" "$WORK/system_root/system/etc/init"
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
install -D -m 0644 "$REPO_ROOT/tools/m1/serapis-hvc.rc" \
    "$WORK/system_root/system/etc/init/serapis-hvc.rc"
install -d -m 0755 "$WORK/system_root/system/etc/permissions"
chmod 0755 "$WORK/system_root/system/etc/permissions"
install -D -m 0644 "$REPO_ROOT/tools/m1/privapp-permissions-serapis.xml" \
    "$WORK/system_root/system/etc/permissions/privapp-permissions-serapis.xml"

if [ -n "$OVERLAY_APK" ]; then
    # Android 17 only scans the vendor, odm, oem, product and system_ext overlay folders, so the
    # static RRO goes on product_a. Both modes are pinned so the overlay manager can traverse the
    # directory and read the APK regardless of the build host umask.
    install -d -m 0755 "$WORK/product_root/overlay"
    install -d -m 0755 "$WORK/product_root/overlay/SerapisDesktopMode"
    chmod 0755 "$WORK/product_root/overlay" "$WORK/product_root/overlay/SerapisDesktopMode"
    install -D -m 0644 "$OVERLAY_APK" "$WORK/product_root/overlay/SerapisDesktopMode/SerapisDesktopMode.apk"
fi

if [ -z "$SELINUX_CONTEXTS" ]; then
    # The extracted copy lives in the scratch tree, which is deleted at exit. Copy it into --out
    # so the hash recorded in artifacts.json can still be checked by an auditor later.
    DERIVED_CONTEXTS="$WORK/system_root/system/etc/selinux/plat_file_contexts"
    [ -f "$DERIVED_CONTEXTS" ] ||
        die "no plat_file_contexts inside the extracted system_a; pass --file-contexts"
    SELINUX_CONTEXTS="$OUT/plat_file_contexts"
    cp "$DERIVED_CONTEXTS" "$SELINUX_CONTEXTS"
fi
[ -f "$SELINUX_CONTEXTS" ] || die "no SELinux file contexts at $SELINUX_CONTEXTS"

PROFILE_ARGS=()
if [ -n "$PROFILE" ]; then
    info "== apply the desktop image profile"
    python3 "$REPO_ROOT/tools/m1/image_profile.py" apply \
        --profile "$PROFILE" \
        --system-root "$WORK/system_root" \
        --product-root "$WORK/product_root" \
        --report "$WORK/profile-report.json"
    PROFILE_ARGS+=(--profile "$PROFILE" --profile-report "$WORK/profile-report.json")
fi

info "== 5/6 build a deterministic erofs image"
# Reproducible flags, from erofs-utils `mkfs.erofs.1`:
#   -T 0          a fixed UNIX timestamp instead of each source file's mtime
#   --all-time    apply it to every file (the documented default with -T, stated explicitly)
#   -U clear      zero the filesystem UUID instead of a random one
#   -L system     keep the label: the guest looks the partition up by name
mkfs.erofs -b "$BLOCK_SIZE" -z "$COMPRESSION" \
    -T "$FIXED_MTIME" --all-time -U clear -L "$VOLUME_LABEL" \
    --file-contexts="$SELINUX_CONTEXTS" \
    "$OUT/system_new.img" "$WORK/system_root"

CUR_SIZE="$(stat -c %s "$OUT/system_new.img")"
info "   system_new.img is $CUR_SIZE bytes, partition holds $PARTITION_SIZE"
# The hashtree footer and the Windows exact-fit check would both reject an oversized image, but
# only after the AVB step and the hand-off; fail here, in seconds, with the number that matters.
[ "$CUR_SIZE" -le "$PARTITION_SIZE" ] ||
    die "system_new.img is $CUR_SIZE bytes and does not fit the $PARTITION_SIZE-byte partition"

# Stock product_a carries its own file contexts and an empty erofs volume name, so the product
# repack uses the extracted contexts and runs mkfs.erofs without -L.
PRODUCT_CONTEXTS="$WORK/product_root/etc/selinux/product_file_contexts"
[ -f "$PRODUCT_CONTEXTS" ] ||
    die "no product_file_contexts inside the extracted product_a"
mkfs.erofs -b "$BLOCK_SIZE" -z "$COMPRESSION" \
    -T "$FIXED_MTIME" --all-time -U clear \
    --file-contexts="$PRODUCT_CONTEXTS" \
    "$OUT/product_new.img" "$WORK/product_root"
PRODUCT_CUR_SIZE="$(stat -c %s "$OUT/product_new.img")"
info "   product_new.img is $PRODUCT_CUR_SIZE bytes, partition holds $PRODUCT_SIZE"
[ "$PRODUCT_CUR_SIZE" -le "$PRODUCT_SIZE" ] ||
    die "product_new.img is $PRODUCT_CUR_SIZE bytes and does not fit the $PRODUCT_SIZE-byte partition"

info "== 6/6 add the AVB hashtrees and re-sign vbmeta_system"
# --salt is mandatory here: avbtool's default is /dev/urandom (see `--salt` help and the
# `add_hashtree_footer` branch in avbtool.py), which would change the image every run.
avbtool add_hashtree_footer \
    --image "$OUT/system_new.img" \
    --partition_name system \
    --partition_size "$PARTITION_SIZE" \
    --hash_algorithm sha256 \
    --salt "$SALT" \
    --block_size "$BLOCK_SIZE" \
    --rollback_index "$ROLLBACK" \
    --do_not_generate_fec

avbtool add_hashtree_footer \
    --image "$OUT/product_new.img" \
    --partition_name product \
    --partition_size "$PRODUCT_SIZE" \
    --hash_algorithm sha256 \
    --salt "$SALT" \
    --block_size "$BLOCK_SIZE" \
    --rollback_index "$ROLLBACK" \
    --do_not_generate_fec

python3 "$LP_TOOL" "$WORK/super.raw" --extract system_ext_a --out "$WORK/system_ext_a.img" >/dev/null

avbtool make_vbmeta_image \
    --output "$OUT/vbmeta_system.img" \
    --algorithm SHA256_RSA4096 \
    --key "$KEY" \
    --rollback_index "$ROLLBACK" \
    --flags 0 \
    --include_descriptors_from_image "$WORK/system_ext_a.img" \
    --include_descriptors_from_image "$OUT/system_new.img" \
    --include_descriptors_from_image "$OUT/product_new.img"

# The GPT partition maps the whole 64 KiB slot; a short file makes reads fail. `truncate` would
# also silently cut a longer file, dropping descriptors or the signature, so refuse that first.
VBMETA_SIZE="$(stat -c %s "$OUT/vbmeta_system.img")"
[ "$VBMETA_SIZE" -le 65536 ] ||
    die "vbmeta_system.img is $VBMETA_SIZE bytes; the GPT slot holds 65536"
truncate -s 65536 "$OUT/vbmeta_system.img"

# Verify before hand-off: the Codespace is deleted by the README checklist, so a wrong key or a
# rollback index that disagrees with the stock image would only surface as a guest that will not
# boot, with nothing left to debug. Both checks are cheap. `avbtool verify_image` resolves the
# sibling partition images beside the vbmeta file, so stage aliases for the three descriptors.
mkdir -p "$WORK/verify"
ln -sf "$OUT/system_new.img" "$WORK/verify/system.img"
ln -sf "$OUT/product_new.img" "$WORK/verify/product.img"
ln -sf "$WORK/system_ext_a.img" "$WORK/verify/system_ext.img"
cp "$OUT/vbmeta_system.img" "$WORK/verify/vbmeta_system.img"
avbtool verify_image --image "$WORK/verify/vbmeta_system.img" >/dev/null ||
    die "avbtool verify_image rejected the new vbmeta_system.img"
STOCK_ROLLBACK="$(avbtool info_image --image "$VENDOR/vbmeta_system.img" 2>/dev/null |
    sed -n 's/^ *Rollback Index: *\([0-9]*\).*/\1/p' | head -n 1)"
# A higher rollback index is legitimate (it only forbids older images), so a mismatch is a
# warning, not a failure; a typo is what this surfaces.
if [ -n "$STOCK_ROLLBACK" ] && [ "$ROLLBACK" -lt "$STOCK_ROLLBACK" ]; then
    printf 'warning: --rollback %s is below the stock image rollback index %s\n' \
        "$ROLLBACK" "$STOCK_ROLLBACK" >&2
fi
info "   vbmeta_system.img verifies (rollback $ROLLBACK)"

info "== manifest"
# The optional provenance values can contain spaces (the kernel banner always does), so collect
# them in an array instead of `${VAR:+--flag "$VAR"}`, whose inner quotes are removed by the
# expansion and then word-split again.
PROVENANCE=()
[ -n "$AOSP_TAG" ] && PROVENANCE+=(--aosp-tag "$AOSP_TAG")
[ -n "$BUILD_RECIPE" ] && PROVENANCE+=(--build-recipe "$BUILD_RECIPE")
[ -n "$AOSP_TARGET" ] && PROVENANCE+=(--aosp-target "$AOSP_TARGET")
[ -n "$UPSTREAM_URL" ] && PROVENANCE+=(--upstream-url "$UPSTREAM_URL")
[ -n "$KERNEL_SOURCE" ] && PROVENANCE+=(--kernel-source "$KERNEL_SOURCE")
[ -n "$BUILD_ID" ] && PROVENANCE+=(--build-id "$BUILD_ID")
[ -n "$CI_BRANCH" ] && PROVENANCE+=(--ci-branch "$CI_BRANCH")
[ -n "$KERNEL_VERSION" ] && PROVENANCE+=(--kernel-version "$KERNEL_VERSION")
OVERLAY_ARGS=()
[ -n "$OVERLAY_APK" ] && OVERLAY_ARGS+=(--overlay-apk "$OVERLAY_APK")

python3 "$REPO_ROOT/tools/m1/write_manifest.py" \
    --out "$OUT/artifacts.json" \
    --vendor "$VENDOR" \
    --out-dir "$OUT" \
    --source-origin "$SOURCE_ORIGIN" \
    --salt "$SALT" \
    --rollback "$ROLLBACK" \
    --partition-size "$PARTITION_SIZE" \
    --partition-offset "$SECTOR" \
    --label "$VOLUME_LABEL" \
    --block-size "$BLOCK_SIZE" \
    --compression "$COMPRESSION" \
    --apk "$APK" \
    --file-contexts "$SELINUX_CONTEXTS" \
    --privapp-allowlist "$REPO_ROOT/tools/m1/privapp-permissions-serapis.xml" \
    --product-image "$OUT/product_new.img" \
    --product-size "$PRODUCT_SIZE" \
    --product-offset "$PRODUCT_SECTOR" \
    --mtime "$FIXED_MTIME" \
    --uuid "$FIXED_UUID" \
    "${PROVENANCE[@]}" \
    "${OVERLAY_ARGS[@]}" \
    "${PROFILE_ARGS[@]}"

info "done: $OUT"
ls -l "$OUT"
