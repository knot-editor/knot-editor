#include <vector>
// <- keyword.import
//       ^ string

#define MAX_SIZE 1024
// <- keyword.directive.define
//      ^ constant.macro

namespace shapes {
// <- keyword.type
//        ^ module
using namespace std;
// <- keyword
//              ^ module
class Greeter : public Base {
// <- keyword.type
//    ^ type
//                ^ keyword.modifier
//                       ^ type
public:
// <- keyword.modifier
  explicit Greeter(const std::string& name);
//  ^ keyword
//           ^ function
//                 ^ keyword.modifier
//                         ^ module
//                              ^ type
//                                     ^ variable.parameter
  int value() const override;
//    ^ function.method
//                      ^ keyword
  virtual ~Greeter();
//  ^ keyword.modifier
//          ^ function.method
  int m_count = 0;
//      ^ variable.member
//              ^ number
private:
// <- keyword.modifier
  static const int kMax = 3;
//  ^ keyword.modifier
//                 ^ variable.member
//                        ^ number
};

Greeter::Greeter() : Base(1), m_count(0) {}
// ^ type
//         ^ constructor
//                   ^ constructor
//                              ^ property
//                        ^ number

template <typename T>
// <- keyword.type
//        ^ keyword.type
//                 ^ type
T add(T a, T b) { return a + b; }
//^ function
//      ^ variable.parameter
//                ^ keyword.return
//                         ^ operator

using Vec = std::vector<int>;
// <- keyword
//    ^ type.definition
//          ^ module
//               ^ type
//                     ^ punctuation.bracket

concept Hashable = requires { true; };
// <- keyword.type
//      ^ type.definition
//                   ^ keyword
//                            ^ boolean

enum class Color { Red, Blue = 2 };
// <- keyword.type
//         ^ type
//                 ^ constant
//                      ^ constant
//                             ^ number

int operator+(int a, int b) { return a + b; }
//  ^ function
//                ^ variable.parameter

static_assert(sizeof(int) > 0);
// <- function.builtin
//              ^ keyword.operator
//                          ^ number

int main() {
//  ^ function
  std::vector<int> v = {1, 2, 3};
//^ module
//     ^ type
//                 ^ variable
//                      ^ number
  auto x = R"(raw \n)";
//  ^ type.builtin
//         ^ string
  auto d = 12_km;
//  ^ type.builtin
//          ^ number
//            ^ operator
  auto q = Greeter("x");
//  ^ type.builtin
//         ^ constructor
//                 ^ string
  Greeter g("hi");
//  ^ type
//        ^ variable
//             ^ string
  g.value();
//^ variable
//  ^ function.method.call
  ns::run(1);
//^ module
//    ^ function.call
//        ^ number
  if constexpr (v.size() > 0) {
//^ keyword.conditional
//     ^ keyword
//                 ^ function.method.call
//                         ^ number
    v.push_back(1);
//    ^ function.method.call
  }
  try {
//  ^ keyword.exception
    risky();
//  ^ function.call
  } catch (const std::exception& e) {
//  ^ keyword.exception
//                ^ module
//                     ^ type
//                               ^ variable.parameter
    throw;
//  ^ keyword.exception
  }
  for (auto& e : v) {
//  ^ keyword.repeat
//       ^ type.builtin
//           ^ variable
//               ^ variable
    use(e);
//  ^ function.call
//      ^ variable
  }
  int* p = new int(1);
//  ^ type.builtin
//         ^ keyword.operator
  delete p;
//  ^ keyword.operator
//       ^ variable
  bool small = (a <=> b) == 0;
//  ^ type.builtin
//      ^ variable
//                ^ operator
//                          ^ number
  this->reset();
//  ^ variable.builtin
//        ^ function.method.call
  int m_total = m_count + kMax;
//  ^ type.builtin
//      ^ variable.member
//                ^ variable.member
//                          ^ variable
  Greeter* r = nullptr;
//  ^ type
//             ^ constant.builtin
  return 0;
//       ^ number
}
