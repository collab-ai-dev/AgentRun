// No-op definitions of the Google Benchmark interface that shim/benchmark/benchmark.h declares.
#include "benchmark/benchmark.h"

namespace benchmark {

bool FLAGS_benchmark_list_tests = false;

void Initialize(int*, char**) {}

size_t RunSpecifiedBenchmarks() { return 0; }

}  // namespace benchmark
