package a.b;
// <- keyword.import
//        ^ variable

import java.util.List;
// <- keyword.import

/// A documented class.
// <- comment.documentation
public class A {
       // <- keyword.type
//           ^ type
    private int x = 1;
//          ^ type.builtin
//              ^ variable.member
//                  ^ number
    private String name = "hi";
//          ^ type
//                 ^ variable.member
//                        ^ string

    A(int x) {
//  ^ type
//        ^ variable.parameter
        this.x = x;
//      ^ variable.builtin
//           ^ variable.member
    }

    @Override
//  ^ attribute
    public boolean isEmpty() {
//         ^ type.builtin
//                 ^ function.method
        if (name == null) {
//      ^ keyword.conditional
//                   ^ constant.builtin
            return true;
//          ^ keyword.return
//                 ^ boolean
        }
        for (int i = 0; i < x; i++) {
//      ^ keyword.repeat
//           ^ type.builtin
//                   ^ number
            name += 'a';
//                  ^ character
        }
        switch (x) {
//      ^ keyword.conditional
            case 1:
//          ^ keyword.conditional
//               ^ number
                break;
//              ^ keyword.repeat
            default:
//          ^ keyword
                return false;
//                       ^ boolean
        }
    }

    public static void main(String[] args) {
//                  ^ type.builtin
//                       ^ function.method
//                            ^ type
        List<String> items = new ArrayList<>();
//      ^ type
//           ^ type
//                           ^ keyword.operator
        int total = items.size() + 1;
//      ^ type.builtin
//                        ^ function.method.call
        while (total > 0) {
//      ^ keyword.repeat
//                   ^ operator
            total--;
//               ^ operator
        }
    }
}
