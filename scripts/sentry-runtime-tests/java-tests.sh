#!/usr/bin/env bash
# A build step of the Java image: the test tree of the installed JDK's own tag in place of gVisor's
# pinned one, the jtreg that tree requires built from source, and the tests' native libraries.
#
# jtreg finds java only through JTREG_JAVA or JAVA_HOME; the image's layer sets JTREG_JAVA. jtreg's
# build downloads its tools from CODE_TOOLS_URL_BASE (default https://github.com/openjdk), then from
# each mirror prefix put before that URL. Any native source that does not compile fails the image.
set -euo pipefail
export LC_ALL=C

usage() {
  echo "usage: java-tests.sh JDK_ARCHIVE JDK_TAG JTREG_ARCHIVE [MIRROR]..." >&2
  exit 2
}

die() {
  echo "java-tests: $*" >&2
  exit 1
}

(($# >= 3)) || usage
JDK_ARCHIVE=$1 JDK_TAG=$2 JTREG_ARCHIVE=$3
shift 3
MIRRORS=("$@")
[[ -f $JDK_ARCHIVE && -f $JTREG_ARCHIVE && $JDK_TAG == jdk-* ]] || usage

JHOME=$(ls -d /usr/lib/jvm/java-21-openjdk-* 2> /dev/null | head -n 1) || true
[[ -n $JHOME && -f $JHOME/release ]] || die "no JDK 21 under /usr/lib/jvm"
version=$(sed -n 's/^JAVA_RUNTIME_VERSION="\{0,1\}\([0-9.]*\(+[0-9]*\)\{0,1\}\).*/\1/p' "$JHOME/release")
[[ $JDK_TAG == "jdk-$version" ]] || die "the archive is $JDK_TAG and the installed JDK jdk-$version"

# The test tree of the installed JDK's tag.
rm -rf /root/jdk
mkdir -p /root/jdk
tar -xzf "$JDK_ARCHIVE" --strip-components=1 -C /root/jdk
echo "$JDK_TAG" > /root/jdk/TEST_TREE_TAG

# The JDK's own sources, of exactly the installed version: some tests read lib/src.zip.
export DEBIAN_FRONTEND=noninteractive
installed=$(dpkg-query -W -f='${Version}' openjdk-21-jdk-headless)
apt-get update
apt-get install -y --no-install-recommends "openjdk-21-source=$installed" gcc g++ make curl unzip zip
rm -rf /var/lib/apt/lists/*
[[ -f $JHOME/lib/src.zip ]] || die "openjdk-21-source=$installed left no $JHOME/lib/src.zip"

# jtreg, built against the installed JDK; the first source of its tools that serves them wins.
rm -rf /root/jtreg
mkdir -p /root/jtreg
tar -xzf "$JTREG_ARCHIVE" --strip-components=1 -C /root/jtreg
bases=("${CODE_TOOLS_URL_BASE:-https://github.com/openjdk}")
for m in "${MIRRORS[@]}"; do bases+=("${m}https://github.com/openjdk"); done
built=""
log=/tmp/jtreg-build.log
for base in "${bases[@]}"; do
  echo "java-tests: building jtreg with its tools from $base"
  rm -rf /root/jtreg/build
  if (cd /root/jtreg && CODE_TOOLS_URL_BASE=$base CURL_OPTIONS="-s -f -L --retry 3 --retry-all-errors" \
    bash make/build.sh --jdk "$JHOME") > "$log" 2>&1; then
    built=$base
    break
  fi
  echo "java-tests: jtreg did not build with the tools of $base; the end of its log:"
  tail -n 3 "$log"
done
rm -f "$log"
[[ -n $built ]] || die "jtreg did not build from any source of its tools"
JTREG=/root/jtreg/build/images/jtreg/bin/jtreg
[[ -x $JTREG ]] || die "the jtreg build left no $JTREG"
ln -sf "$JTREG" /usr/local/bin/jtreg
"$JTREG" -version

# The tests' native libraries and programs, as the JDK's own test build makes them on Linux.
OUT=/root/jdk-native
rm -rf "$OUT"
mkdir -p "$OUT"
TESTS=/root/jdk/test/jdk
SRC=/root/jdk/src/java.base
COMMON=(-O1 -fPIC -w -D_GNU_SOURCE -D_REENTRANT -DLINUX
  -I"$JHOME/include" -I"$JHOME/include/linux" -I/root/jdk/test/lib/native
  -I"$SRC/share/native/libjava" -I"$SRC/unix/native/libjava"
  -L"$JHOME/lib" -L"$JHOME/lib/server")

extra() { # the flags of one file beyond the common ones
  case $1 in
    libstringPlatformChars | libDirectIO | libNewDirectByteBuffer | libGetXSpace | libInheritedChannel)
      echo "-ljava" ;;
    libNativeThread | libImplicitAttach | libAsyncStackWalk | libAsyncInvokers | libLinkerInvoker* | \
      libLoaderLookupInvoker)
      echo "-pthread" ;;
    libExplicitAttach) echo "-ljvm -pthread" ;;
    libTracePinnedThreads) echo "-ljvm" ;;
    libCreationTimeHelper) echo "-ldl" ;;
    libFib) echo "-g" ;;
    exelauncher) echo "-ldl" ;;
    exeJliLaunchTest)
      echo "-I$SRC/share/native/libjli -I$SRC/unix/native/libjli -I$SRC/linux/native/libjli" \
        "-I/root/jdk/src/hotspot/share/include -I/root/jdk/src/hotspot/os/posix/include -ljli" ;;
    exeCallerAccessTest | exeNullCallerTest) echo "-ljvm" ;;
    *) ;;
  esac
}

count=0
failed=()
while IFS= read -r -d '' f; do
  file=$(basename "$f")
  stem=${file%.*}
  case $file in
    exerevokeall.c | exeJniInvocationTest.c | exeLibraryCache.c) continue ;; # Windows and macOS only
  esac
  cc=gcc
  [[ $file == *.cpp ]] && cc=g++
  read -r -a more <<< "$(extra "$stem")"
  if [[ $file == lib* ]]; then
    out=$OUT/$stem.so
    link=(-shared -Wl,-rpath,'$ORIGIN')
  else
    out=$OUT/${stem#exe}
    link=(-Wl,-rpath,"$JHOME/lib" -Wl,-rpath,"$JHOME/lib/server")
  fi
  if "$cc" "${COMMON[@]}" -I"$(dirname "$f")" -o "$out" "$f" "${more[@]}" "${link[@]}"; then
    count=$((count + 1))
  else
    failed+=("$f")
  fi
done < <(find "$TESTS" -type f \( -name 'lib*.c' -o -name 'lib*.cpp' -o -name 'exe*.c' -o -name 'exe*.cpp' \) -print0 | sort -z)
((${#failed[@]} == 0)) || die "native test sources that do not compile: ${failed[*]}"
echo "java-tests: tree $JDK_TAG, jtreg from $built, $count native files in $OUT"
