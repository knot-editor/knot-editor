#!/usr/bin/swift
// <- keyword.directive
import Foundation
// <- keyword.import
//     ^ variable

/// A documented struct.
// <- comment.documentation
struct Point {
// <- keyword.type
//     ^ type
    var x: Double
//  ^ keyword
//      ^ variable.member
//         ^ type
    var y: Double

    init(x: Double, y: Double) {
//  ^ constructor
//       ^ variable.parameter
//          ^ type
        self.x = x
//      ^ variable.builtin
//           ^ variable.member
//             ^ operator
//               ^ variable
    }

    func moved(dx: Double) -> Point {
//  ^ keyword.function
//       ^ function.method
//             ^ variable.parameter
//                         ^ operator
//                               ^ type
        Point(x: x + dx, y: y)
//      ^ function.call
//            ^ variable.member
//               ^ variable
//                 ^ operator
        return "hi \(name)"
//      ^ keyword.return
//             ^ string
//                 ^ punctuation.special
    }
}

enum Color {
// <- keyword.type
//   ^ type
    case red
//  ^ keyword
//       ^ variable
    case green
}

@discardableResult
// <- attribute
func greet(name: String) -> String {
// <- keyword.function
//   ^ function.method
//         ^ variable.parameter
    guard !name.isEmpty else { return "?" }
//  ^ keyword.conditional
//              ^ variable.member
//                       ^ keyword
    let label = name.isEmpty ? "empty" : name
//  ^ keyword
//      ^ variable
//                           ^ keyword.conditional.ternary
//                              ^ string
//                                        ^ variable
    for i in 0..<3 {
//  ^ keyword.repeat
//        ^ keyword.repeat
//           ^ number
//            ^ operator
//               ^ number
        print("\(i)")
//      ^ function.call
//             ^ punctuation.special
    }
    while false {
//  ^ keyword.repeat
//        ^ boolean
    }
    do {
//  ^ keyword.exception
        try run()
//      ^ keyword.exception
//          ^ function.call
    } catch {
//    ^ keyword.exception
    }
    switch label {
//  ^ keyword.conditional
//         ^ variable
    case "empty":
//  ^ keyword
//       ^ string
        fallthrough
//      ^ keyword
    default:
//  ^ keyword
        break
//      ^ keyword.repeat
    }
    let pi = 3.14
//             ^ number.float
    let mask = 0xFF
//             ^ number
    let nothing = nil
//                ^ constant.builtin
    let text = """
//             ^ string
    hello
//  ^ string
    """
    let raw = #"a\b"#
//              ^ string
    let re = /[a-z]+/
//           ^ string.regexp
    let pair = (1, 2)
//              ^ number
//                 ^ number
    refresh()
//  ^ function.call
    return label
}
