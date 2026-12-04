package main
// <- keyword.import
//        ^ module

import "fmt"
// <- keyword.import
//     ^ string

// NewPoint returns a Point at the given coordinates.
// <- comment.documentation
const defaultSize = 8
// <- keyword
//    ^ constant
//                  ^ number

var label = "tab\there"
// <- keyword
//  ^ variable
//             ^ string
//              ^ string.escape

type Point struct {
// <- keyword.type
//    ^ type.definition
	X int
//   ^ type.builtin
	Y int
}

type Shape interface {
// <- keyword.type
//    ^ type.definition
	Area() float64
//  ^ function.method
//         ^ type.builtin
}

func (p Point) Dist() float64 {
// <- keyword.function
//             ^ function.method
//       ^ type
//                    ^ type.builtin
	return float64(p.X)
//  ^ keyword.return
//         ^ function.call
//                ^ property
}

func main() {
//    ^ function
	fmt.Println("hi")
// ^ variable
//     ^ function.method.call
//              ^ string
	s := []int{1, 2}
	pt := Point{X: 1, Y: 2}
//       ^ type
//           ^ variable.member
//              ^ number
	if len(s) > 0 {
//    ^ function.builtin
//           ^ number
		for i, v := range s {
//  ^ keyword.repeat
//                ^ keyword
			println(i, v, true, nil, 'a', `raw`)
//       ^ function.builtin
//                  ^ boolean
//                     ^ constant.builtin
//                           ^ character
//                                 ^ string
		}
	}
	switch s[0] {
//  ^ keyword.conditional
	case 1:
//  ^ keyword.conditional
//    ^ number
		fallthrough
//      ^ keyword
	default:
//     ^ keyword
		break
//    ^ keyword
	}
	select {
//  ^ keyword
	default:
//  ^ keyword
	}
}
