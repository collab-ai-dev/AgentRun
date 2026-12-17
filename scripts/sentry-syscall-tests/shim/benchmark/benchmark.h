// The part of Google Benchmark's interface that the syscall tests' main names, as no-ops: the
// regression runs the tests, never their benchmarks.
#ifndef SENTRY_SYSCALL_TESTS_SHIM_BENCHMARK_H_
#define SENTRY_SYSCALL_TESTS_SHIM_BENCHMARK_H_

#include <cstddef>

namespace benchmark {

extern bool FLAGS_benchmark_list_tests;

void Initialize(int* argc, char** argv);
size_t RunSpecifiedBenchmarks();

template <class T>
inline void DoNotOptimize(T const&) {}

}  // namespace benchmark

#endif  // SENTRY_SYSCALL_TESTS_SHIM_BENCHMARK_H_
