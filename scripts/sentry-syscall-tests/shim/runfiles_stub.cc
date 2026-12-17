// Outside Bazel there are no runfiles: the helper binaries of the tests sit beside them in
// /gv/bin of the test image, so a runfile path maps to that directory by its last component.
#include <string>

namespace gvisor {
namespace testing {

std::string RunfilePath(std::string path) {
  std::string::size_type slash = path.rfind('/');
  std::string base = slash == std::string::npos ? path : path.substr(slash + 1);
  return "/gv/bin/" + base;
}

}  // namespace testing
}  // namespace gvisor
