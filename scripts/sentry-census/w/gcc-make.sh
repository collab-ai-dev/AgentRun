# gcc and make: a small C project of two objects, built in parallel (make -j2), then cleaned and
# built again serially, each build checked by the answer of its program, fib(20) = 6765.
set -euo pipefail
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"
printf '#include <stdio.h>\nint f(int);\nint main(void) { printf("%%d\\n", f(20)); return 0; }\n' > main.c
printf 'int f(int n) { return n < 2 ? n : f(n - 1) + f(n - 2); }\n' > f.c
printf 'all: app\napp: main.o f.o\n\t$(CC) -O2 -o app main.o f.o\n%%.o: %%.c\n\t$(CC) -O2 -Wall -Werror -c $<\nclean:\n\trm -f app main.o f.o\n' > Makefile
make -j2 -s && test "$(./app)" = 6765 && make -s clean && make -s && test "$(./app)" = 6765 &&
  echo "fib(20) of both builds: 6765"
