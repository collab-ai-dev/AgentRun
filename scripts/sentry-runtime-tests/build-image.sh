#!/usr/bin/env bash
# Build one runtime suite's guest image: gVisor's own runtime image at its pin, the additions of the
# runner (and for Java, PHP and Python the steps that complete the suite), exported as an ext4 image.
#
# The image's working directory and environment, which Docker would give each test, are written to
# /etc/sentry-runtime/{workdir,env}, with the runtime's name in /etc/sentry-runtime/name, for the
# guest's runner. A manifest beside the image records where each part came from. Each docker build's
# output also goes to NAME.build.log in the work directory; a failed build prints the log's last 30
# lines.
#
# Docker Hub may reset a connection while it resolves a base image: run the build again.
set -euo pipefail
export LC_ALL=C

HERE=$(cd "$(dirname "$0")" && pwd)
RUNTIMES="java21 go1.22 nodejs22.2.0 php8.5.11 python3.12.3"

usage() {
  cat >&2 <<'EOF'
usage: build-image.sh --gvisor DIR --runtime NAME --work-dir DIR [options]

  --gvisor DIR        a gVisor checkout at the runtime images' pin (images/runtimes/NAME)
  --runtime NAME      java21, go1.22, nodejs22.2.0, php8.5.11 or python3.12.3
  --work-dir DIR      where NAME.ext4 and NAME.manifest go; NAME.ext4 must not exist
  --env KEY=VALUE     an ENV line after the first FROM of the runtime's Dockerfile (repeatable),
                      for example CODE_TOOLS_URL_BASE=https://github.com/openjdk
  --mirror PREFIX     a prefix put before a github.com URL, tried after github.com (repeatable)
  --cache-dir DIR     archives and test data kept between builds
                      (default ${XDG_CACHE_HOME:-~/.cache}/sentry-runtime-tests)

The proxy variables (http_proxy, https_proxy, no_proxy and their upper-case forms) are passed to
each docker build as build arguments.
EOF
  exit 2
}

die() {
  echo "build-image: $*" >&2
  exit 1
}

GVISOR="" RT="" WORK="" CACHE="${XDG_CACHE_HOME:-${HOME:-/root}/.cache}/sentry-runtime-tests"
ENVS=() MIRRORS=()
while (($#)); do
  case $1 in
    --gvisor) GVISOR=${2:-}; shift 2 || usage ;;
    --runtime) RT=${2:-}; shift 2 || usage ;;
    --work-dir) WORK=${2:-}; shift 2 || usage ;;
    --env)
      [[ ${2:-} == [A-Za-z_]*=* ]] || usage
      ENVS+=("$2"); shift 2 ;;
    --mirror) [[ -n ${2:-} ]] || usage; MIRRORS+=("$2"); shift 2 ;;
    --cache-dir) CACHE=${2:-}; shift 2 || usage ;;
    -h | --help) usage ;;
    *) echo "build-image: unknown argument $1" >&2; usage ;;
  esac
done
[[ -n $GVISOR && -n $RT && -n $WORK && -n $CACHE ]] || usage
[[ " $RUNTIMES " == *" $RT "* ]] || { echo "build-image: no runtime $RT (one of $RUNTIMES)" >&2; usage; }
SRC=$GVISOR/images/runtimes/$RT
[[ -d $SRC ]] || die "$SRC is not a directory: is $GVISOR a gVisor checkout?"
mkdir -p "$WORK" "$CACHE"
WORK=$(realpath -e "$WORK")
CACHE=$(realpath -e "$CACHE")
IMAGE=$WORK/$RT.ext4
[[ ! -e $IMAGE ]] || { echo "build-image: $IMAGE exists; remove it to build again" >&2; exit 2; }
for tool in docker git curl tar gzip mkfs.ext4 truncate sha256sum; do
  command -v "$tool" > /dev/null || die "$tool is not installed"
done

BUILD_ARGS=()
for v in http_proxy https_proxy no_proxy HTTP_PROXY HTTPS_PROXY NO_PROXY; do
  [[ -z ${!v:-} ]] || BUILD_ARGS+=(--build-arg "$v=${!v}")
done
TAG=sentry-runtime-$RT
STEPS=()
EXTRA=()
BUILD_LOG=$WORK/$RT.build.log
: > "$BUILD_LOG"

# docker_build ARGS...: one docker build, its output teed into the build log.
docker_build() {
  if ! docker build --network host "${BUILD_ARGS[@]}" "$@" 2>&1 | tee -a "$BUILD_LOG"; then
    echo "build-image: a docker build failed; the last lines of $BUILD_LOG:" >&2
    tail -n 30 "$BUILD_LOG" >&2
    exit 1
  fi
}

# A layer over the current image, from a Dockerfile written into its own directory.
layer() { # layer DIR
  docker_build -t "$TAG" "$1"
}

# The commit an archive of `git archive` names. git reads the tar's first header and leaves, so gzip
# may die of SIGPIPE: the pipeline's status says nothing.
tar_commit() {
  gzip -dc "$1" 2> /dev/null | git get-tar-commit-id 2> /dev/null || true
}

# fetch_github_archive REPO TAG DEST: the tag's archive, whose tar names the commit the tag names.
# The cache keeps it as <repository's name>-<tag>.tar.gz with the commit in <...>.commit.
fetch_github_archive() {
  local repo=$1 tag=$2 dest=$3 key commit="" base got url
  key=$CACHE/${repo##*/}-$tag.tar.gz
  if [[ -f $key && -f $key.commit ]] && gzip -t "$key" 2> /dev/null &&
    [[ $(tar_commit "$key") == "$(cat "$key.commit")" ]]; then
    cp "$key" "$dest"
    SOURCE="cache $key"
    return 0
  fi
  for base in https://github.com "${MIRRORS[@]/%/https://github.com}"; do
    commit=$(timeout 120 git ls-remote "$base/$repo" "refs/tags/$tag" "refs/tags/$tag^{}" 2> /dev/null |
      awk -v peeled="refs/tags/$tag^{}" -v plain="refs/tags/$tag" \
        '$2 == peeled { p = $1 } $2 == plain { t = $1 } END { print (p != "" ? p : t) }') || commit=""
    [[ -z $commit ]] || break
  done
  [[ -n $commit ]] || die "no source names the tag $tag of $repo"
  for base in https://github.com "${MIRRORS[@]/%/https://github.com}"; do
    url=$base/$repo/archive/refs/tags/$tag.tar.gz
    rm -f "$key.part"
    curl -fsSL --retry 2 --retry-all-errors --connect-timeout 30 --speed-limit 262144 --speed-time 60 \
      -o "$key.part" "$url" || continue
    gzip -t "$key.part" 2> /dev/null || { echo "build-image: $url is no gzip file" >&2; continue; }
    got=$(tar_commit "$key.part")
    if [[ $got != "$commit" ]]; then
      echo "build-image: $url holds commit ${got:-none}, not $commit of $tag" >&2
      continue
    fi
    mv "$key.part" "$key"
    echo "$commit" > "$key.commit"
    cp "$key" "$dest"
    SOURCE=$url
    return 0
  done
  rm -f "$key.part"
  die "no source gave the archive of $repo $tag at $commit"
}

# The base: gVisor's Dockerfile, with each --env after its first FROM.
CTX=$WORK/$RT.context
rm -rf "$CTX"
mkdir -p "$CTX"
cp -a "$SRC/." "$CTX/"
DOCKERFILE=Dockerfile.x86_64
[[ -f $CTX/$DOCKERFILE ]] || DOCKERFILE=Dockerfile
[[ -f $CTX/$DOCKERFILE ]] || die "$SRC holds no Dockerfile"
if ((${#ENVS[@]})); then
  envs=$(printf 'ENV %s\n' "${ENVS[@]}")
  awk -v envs="$envs" '{ print } !done && /^FROM[ \t]/ { print envs; done = 1 }' "$CTX/$DOCKERFILE" > "$CTX/$DOCKERFILE.new"
  mv "$CTX/$DOCKERFILE.new" "$CTX/$DOCKERFILE"
fi
docker_build -f "$CTX/$DOCKERFILE" -t "$TAG:base" "$CTX"

# The runner's layer: what guest_runner.py and the guest's setup call.
L=$WORK/$RT.layer
rm -rf "$L"
mkdir -p "$L"
cat > "$L/Dockerfile" <<EOF
FROM $TAG:base
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \\
      python3 iproute2 util-linux procps && rm -rf /var/lib/apt/lists/*
EOF
layer "$L"

case $RT in
  java21)
    probe=$(docker run --rm --network none "$TAG" sh -c \
      'h=$(ls -d /usr/lib/jvm/java-21-openjdk-* | head -n 1); echo "$h"; grep "^JAVA_RUNTIME_VERSION=" "$h/release"')
    JHOME=$(sed -n 1p <<< "$probe")
    version=$(sed -n 's/^JAVA_RUNTIME_VERSION="\{0,1\}\([0-9.]*\(+[0-9]*\)\{0,1\}\).*/\1/p' <<< "$probe")
    [[ -n $JHOME && -n $version ]] || die "the image names no JDK 21 home and version: $probe"
    JDK_TAG=jdk-$version
    rm -rf "$L" && mkdir -p "$L"
    fetch_github_archive openjdk/jdk21u "$JDK_TAG" "$L/jdk.tgz"
    EXTRA+=("jdk-tests $JDK_TAG from $SOURCE")
    required=$(tar -xzOf "$L/jdk.tgz" --wildcards '*/test/jdk/TEST.ROOT' |
      sed -n 's/^requiredVersion[ \t]*=[ \t]*\([^ \t]*\).*/\1/p' | head -n 1)
    [[ -n $required ]] || die "the test tree of $JDK_TAG names no requiredVersion"
    fetch_github_archive openjdk/jtreg "jtreg-$required" "$L/jtreg.tgz"
    EXTRA+=("jtreg jtreg-$required from $SOURCE")
    cp "$HERE/java-tests.sh" "$L/"
    mirrors=""
    for m in "${MIRRORS[@]}"; do mirrors+=" '$m'"; done
    cat > "$L/Dockerfile" <<EOF
FROM $TAG
ENV JTREG_JAVA=$JHOME/bin/java
COPY jdk.tgz jtreg.tgz java-tests.sh /tmp/
RUN bash /tmp/java-tests.sh /tmp/jdk.tgz '$JDK_TAG' /tmp/jtreg.tgz$mirrors && \\
    rm -f /tmp/jdk.tgz /tmp/jtreg.tgz /tmp/java-tests.sh
EOF
    layer "$L"
    STEPS+=(java-tests.sh)
    ;;
  php8.5.11)
    rm -rf "$L" && mkdir -p "$L"
    cp "$HERE/php-extensions.sh" "$L/"
    cat > "$L/Dockerfile" <<EOF
FROM $TAG
COPY php-extensions.sh /tmp/
RUN bash /tmp/php-extensions.sh && rm -f /tmp/php-extensions.sh
EOF
    layer "$L"
    STEPS+=(php-extensions.sh)
    ;;
  python3.12.3)
    rm -rf "$L" && mkdir -p "$L"
    mirror_args=()
    for m in "${MIRRORS[@]}"; do mirror_args+=(--mirror "$m"); done
    bash "$HERE/python-test-data.sh" --cache-dir "$CACHE/python-test-data" "${mirror_args[@]}" \
      --into-dir "$L/python-test-data"
    cp "$HERE/python-modules.sh" "$L/"
    cat > "$L/Dockerfile" <<EOF
FROM $TAG
COPY python-test-data /tmp/python-test-data
COPY python-modules.sh /tmp/
RUN bash /tmp/python-modules.sh && rm -rf /tmp/python-test-data /tmp/python-modules.sh
EOF
    layer "$L"
    STEPS+=(python-modules.sh)
    EXTRA+=("test-data python-test-data.tsv $(sha256sum < "$HERE/python-test-data.tsv" | cut -c1-16)")
    ;;
esac

# The export: the image's files, its working directory and environment, as ext4.
ROOTFS=$WORK/$RT.rootfs
rm -rf "$ROOTFS"
mkdir -p "$ROOTFS"
id=$(docker create "$TAG")
trap 'docker rm -f "$id" > /dev/null 2>&1 || true' EXIT
docker export "$id" | tar --numeric-owner -xpf - -C "$ROOTFS"
IMAGE_ID=$(docker image inspect -f '{{.Id}}' "$TAG")
WORKDIR=$(docker image inspect -f '{{.Config.WorkingDir}}' "$TAG")
mkdir -p "$ROOTFS/etc/sentry-runtime"
docker image inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$TAG" | sed '/^$/d' > "$ROOTFS/etc/sentry-runtime/env"
echo "${WORKDIR:-/}" > "$ROOTFS/etc/sentry-runtime/workdir"
echo "$RT" > "$ROOTFS/etc/sentry-runtime/name"
mib=$(($(du -sm "$ROOTFS" | cut -f1) * 5 / 4 + 4096))
rm -f "$IMAGE.part"
truncate -s "${mib}M" "$IMAGE.part"
mkfs.ext4 -q -d "$ROOTFS" -L "$RT" "$IMAGE.part"
mv "$IMAGE.part" "$IMAGE"
rm -rf "$ROOTFS" "$CTX" "$L"

{
  echo "runtime $RT"
  echo "gvisor $(git -C "$GVISOR" rev-parse --short=9 HEAD 2> /dev/null || echo unknown)"
  echo "image $IMAGE_ID"
  echo "built $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "workdir ${WORKDIR:-/}"
  for e in "${ENVS[@]}"; do echo "env $e"; done
  for e in "${EXTRA[@]}"; do [[ $e == test-data* ]] || echo "$e"; done
  for s in "${STEPS[@]}"; do echo "step $s"; done
  for e in "${EXTRA[@]}"; do [[ $e != test-data* ]] || echo "$e"; done
} > "$WORK/$RT.manifest"
echo "image: $IMAGE (${mib} MiB); manifest: $WORK/$RT.manifest"
