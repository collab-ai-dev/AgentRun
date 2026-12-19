# The shell and the tools a script calls, over a small tree: bash, coreutils, util-linux and procps
# commands, grep, sed, find, tar, gzip, rg and busybox. The status alone is compared: set -e ends the
# run at the first command that fails (the last of a pipeline counts), and the tar and gzip round
# trips are checked byte for byte (md5sum -c and cmp). shell-root runs this same script as root.
export LC_ALL=C
set -e
d=$(mktemp -d)
cd "$d"
mkdir -p src/a src/b
for i in $(seq 1 200); do printf 'line %s alpha beta\nfoo=%s\n' "$i" "$i" > "src/a/f$i.txt"; done
cp -r src/a/. src/b/
mv src/b/f1.txt src/b/moved.txt
ln -s ../a/f2.txt src/b/link.txt
chmod 640 src/a/f3.txt
touch -d '2020-01-01' src/a/f4.txt
grep -r "alpha" src | wc -l
grep -rl "foo=17" src
sed -i 's/beta/gamma/' src/a/f5.txt
sed -n '1p' src/a/f5.txt
find src -name '*.txt' -newer src/a/f4.txt | sort | head -3
find src -type l
find src -size -1k | wc -l
(cd src && find . -type f | sort | xargs md5sum) > sums
tar czf out.tgz src
mkdir x
tar xzf out.tgz -C x
gzip -k src/a/f6.txt
gunzip -c src/a/f6.txt.gz | head -1
(cd x/src && md5sum -c --quiet ../../sums)
gunzip -c src/a/f6.txt.gz | cmp - src/a/f6.txt
rg -n "foo=1[0-9]$" src | head -3
rg --files src | wc -l
busybox sh -c 'busybox ls src/a | busybox wc -l'
busybox sed 's/a/b/' src/a/f7.txt > /dev/null
cat src/a/f8.txt | sort | uniq -c | sort -rn | head -2
head -c 100 /dev/urandom | base64 | wc -c
stat src/a/f9.txt > /dev/null
du -sh src
df -h .
readlink -f src/b/link.txt
realpath src/a
ps aux | head -3
env | sort | head -3
id
uname -r
date +%s
sleep 0.1
nproc
free -m | head -2
xargs -n 50 echo < <(ls src/a) | wc -l
wc -l src/a/*.txt | tail -1
tee /dev/null < src/a/f10.txt
diff src/a/f11.txt src/a/f12.txt || true
cmp src/a/f13.txt src/b/f13.txt
md5sum src/a/f14.txt
sha256sum src/a/f15.txt
cd /
rm -rf "$d"
