# census: net=yes
# go: a module with one dependency (github.com/google/uuid v1.6.0) fetched through the module proxy
# that the guest names (GOPROXY, GOSUMDB, GOTOOLCHAIN=local), into a fresh module cache; built, vetted,
# tested and run, its output checked (set -e).
set -euo pipefail
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"
export GOPATH="$d/gopath" GOCACHE="$d/cache" GOFLAGS=-modcacherw
go mod init example.com/census
printf '%s\n' 'package main' 'import ("fmt"; "github.com/google/uuid")' \
  'func Canonical(s string) string { return uuid.MustParse(s).String() }' \
  'func main() { fmt.Println(Canonical("6BA7B810-9DAD-11D1-80B4-00C04FD430C8"), uuid.NewSHA1(uuid.NameSpaceDNS, []byte("census")).Version()) }' > main.go
printf '%s\n' 'package main' 'import "testing"' \
  'func TestCanonical(t *testing.T) { if got := Canonical("{6ba7b810-9dad-11d1-80b4-00c04fd430c8}"); got != "6ba7b810-9dad-11d1-80b4-00c04fd430c8" { t.Fatalf("got %q", got) } }' > main_test.go
go get github.com/google/uuid@v1.6.0; go build -o app .; go vet ./...; go test -count=1 ./...
test "$(./app)" = "6ba7b810-9dad-11d1-80b4-00c04fd430c8 VERSION_5"
