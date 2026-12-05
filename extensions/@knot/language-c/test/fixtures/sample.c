#include <stdio.h>
// <- keyword.import
//       ^ string

#define MAX_SIZE 1024
// <- keyword.directive.define
//      ^ constant.macro

#define SQUARE(x) ((x) * (x))
// <- keyword.directive.define
//      ^ function.macro
//             ^ variable.parameter

typedef unsigned long ulong;
// <- keyword.type
//      ^ type.builtin
//               ^ type.builtin
//                    ^ type.definition

/** A documented struct. */
// <- comment.documentation
struct Point {
// <- keyword.type
//     ^ type
  int x;
//^ type.builtin
//    ^ property
  int y;
//    ^ property
};

enum Color {
// <- keyword.type
//   ^ type
  RED,
//^ constant
  GREEN = 2,
//^ constant
//        ^ number
  BLUE,
};

static int add(int a, int b) {
// <- keyword.modifier
//         ^ function
//                 ^ variable.parameter
//                        ^ variable.parameter
  if (a > 0) {
//^ keyword.conditional
//      ^ operator
    return a + b;
//  ^ keyword.return
//           ^ operator
  } else {
//  ^ keyword.conditional
    return b;
  }
}

int main(void) {
//  ^ function
  struct Point p = { .x = 1, .y = 2 };
//       ^ type
//             ^ variable
//                    ^ property
//                            ^ property
  p.x += 2;
//^ variable
//  ^ property
//       ^ number
  char c = 'a';
//^ type.builtin
//         ^ character
  int *ptr = NULL;
//^ type.builtin
//           ^ constant.builtin
  for (int i = 0; i < 10; i++) {
//^ keyword.repeat
//         ^ variable
    printf("%d\n", i);
//  ^ function.call
//         ^ string
//            ^ string.escape
//                 ^ variable
  }
  while (0) {
//^ keyword.repeat
    break;
//  ^ keyword.repeat
  }
  return 0;
//       ^ number
}
