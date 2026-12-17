# gcc and make: a small C project of two objects built in parallel (make -j2) twice, at -O0 and at
# -O2, each build checked by the answer of its program, fib(20) = 6765 (set -e).
set -euo pipefail
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"
printf 'int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }\n' > fib.c
printf '#include <stdio.h>\nint fib(int);\nint main(void) { printf("%%d\\n", fib(20)); return 0; }\n' > main.c
printf 'app: main.o fib.o\n\t$(CC) -o $@ $^\n%%.o: %%.c\n\t$(CC) $(CFLAGS) -c -o $@ $<\nclean:\n\trm -f app *.o\n' > Makefile
for o in -O0 -O2; do make -s clean; make -s -j2 CFLAGS="$o -Wall -Werror"; test "$(./app)" = 6765; done
