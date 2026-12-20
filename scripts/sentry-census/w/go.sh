# census: net=yes
# go: a module with one dependency (golang.org/x/text v0.14.0) fetched through the module proxy that
# the guest names (GOPROXY, GOSUMDB, GOTOOLCHAIN=local); built, vetted, run, tested and run again with
# go run. The module and build caches stay at their defaults under the home, so the native run fills
# them and the sentry run reads them (set -e).
set -e
d=$(mktemp -d); trap 'cd /; rm -rf "$d"' EXIT; cd "$d"
go mod init example.com/hello >/dev/null 2>&1
cat > main.go <<'GO'
package main

import (
	"fmt"

	"golang.org/x/text/cases"
	"golang.org/x/text/language"
)

func main() {
	fmt.Println(cases.Title(language.English).String("hello"))
}
GO
cat > main_test.go <<'GO'
package main

import "testing"

func TestT(t *testing.T) {
	if 1+1 != 2 {
		t.Fatal("1+1 is not 2")
	}
}
GO
go get golang.org/x/text@v0.14.0 >/dev/null 2>&1
go build -o hello .
go vet ./...
./hello
go test ./...
go run .
